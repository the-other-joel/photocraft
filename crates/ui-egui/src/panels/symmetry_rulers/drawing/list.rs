//! Owner headings and selectable guides. Ordering here never changes the
//! document order used to break ties when snapping a stroke.
use super::*;
use craft::behavior::{ColumnKey, ColumnWidth, DisplayOrder, ItemSource, Selection};
use craft::ui::contract::{CollectionEvent, ColumnSpec, SelectMode, ShowCollection as _, ToggleColumn};
use craft::ui::list::{List, ListRow, RowInk, ToggleCell};
use std::{borrow::Cow, cmp::Reverse};

const EYE: ColumnKey = ColumnKey::new("eye");
const LOCK: ColumnKey = ColumnKey::new("lock");
const NAME: ColumnKey = ColumnKey::new("name");

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Owner(Option<LayerId>),
    Guide(String),
}

struct Rows<'a> {
    doc: &'a Document,
    keys: Vec<Key>,
}

impl<'a> Rows<'a> {
    fn new(doc: &'a Document) -> Self {
        // Root first, then the Layers panel order (upper layers first, each
        // folder before its contents). Only visit owners that have guides.
        let mut guides: Vec<_> = doc.drawing_rulers.iter().collect();
        guides.sort_by_cached_key(|r| r.owner.and_then(|id| doc.layers.index().path(id)).map(|path| path.iter().copied().map(Reverse).collect::<Vec<_>>()));
        let mut keys = Vec::new();
        for group in guides.chunk_by(|a, b| a.owner == b.owner) {
            keys.push(Key::Owner(group[0].owner));
            keys.extend(group.iter().map(|r| Key::Guide(r.name.clone())));
        }
        Self { doc, keys }
    }

    fn guide(&self, key: &Key) -> Option<&'a DrawingRuler> {
        let Key::Guide(name) = key else { return None };
        self.doc.drawing_rulers.iter().find(|r| &r.name == name)
    }

    fn heading(&self, owner: Option<LayerId>) -> String {
        let Some(path) = owner.and_then(|id| self.doc.layers.index().path(id)) else { return tl!("Entire document").into() };
        (1..=path.len()).filter_map(|n| self.doc.layer_at(&path[..n])).map(|layer| layer.name.as_str()).collect::<Vec<_>>().join(" / ")
    }
}

impl DisplayOrder<Key> for Rows<'_> {
    fn len(&self) -> usize {
        self.keys.len()
    }
    fn key(&self, at: usize) -> Key {
        self.keys[at].clone()
    }
    fn index_of(&self, key: &Key) -> Option<usize> {
        self.keys.iter().position(|k| k == key)
    }
    fn is_section(&self, at: usize) -> bool {
        matches!(self.keys[at], Key::Owner(_))
    }
    fn text(&self, at: usize) -> Option<Cow<'_, str>> {
        Some(match &self.keys[at] {
            Key::Owner(owner) => Cow::Owned(self.heading(*owner)),
            Key::Guide(name) => Cow::Borrowed(name),
        })
    }
}

impl ItemSource<Key> for Rows<'_> {
    fn toggled(&self, at: usize, column: &ColumnKey) -> bool {
        self.guide(&self.keys[at]).is_some_and(|r| if *column == EYE { r.visible } else { r.locked })
    }
}

pub(super) fn show<'a>(ui: &mut egui::Ui, doc: &'a Document, editor: &mut Editor, action: &mut Option<Action>) -> Option<&'a DrawingRuler> {
    let current = doc.drawing_rulers.iter().find(|r| r.name == editor.selected).or_else(|| doc.drawing_rulers.last())?;
    let rows = Rows::new(doc);
    let current_key = Key::Guide(current.name.clone());
    let mut selection = Selection::single(current_key.clone());
    let columns = vec![
        ColumnSpec::toggle(EYE, tl!("Visibility"), ToggleColumn::default()),
        ColumnSpec::toggle(LOCK, tl!("Lock"), ToggleColumn::default()),
        ColumnSpec::new(NAME, tl!("Name"), ColumnWidth::fill(1.0)),
    ];
    let mut list = List::new(tl!("Drawing rulers"))
        .header(false)
        .columns(columns)
        .max_rows(6)
        .select(SelectMode::Single)
        .allow_empty(false)
        .selection(Bind::bound(&mut selection));
    // Reveal a newly created guide once, leaving the list free to scroll.
    let id = egui::Id::unique(("drawing-list-selection", doc.id.0));
    if ui.data(|d| d.get_temp::<String>(id)).as_ref() != Some(&current.name) {
        ui.data_mut(|d| d.insert_temp(id, current.name.clone()));
        list = list.reveal(current_key);
    }
    let shown = list.show_items(ui, &rows, &mut |key, cx| {
        if let Key::Owner(owner) = key {
            return ListRow::new(rows.heading(*owner)).caption_head();
        }
        let Some(r) = rows.guide(key) else { return ListRow::spacer() };
        let kind = if r.geometry.custom.is_empty() { tl!(r.geometry.shape.label()) } else { tl!("Custom path") };
        ListRow::new(r.name.clone())
            .layer(true)
            .cells(cx.cells())
            .ink(if r.visible { RowInk::Normal } else { RowInk::Dimmed })
            .toggle(ToggleCell::eye(EYE, r.visible).always_visible().tooltip(tl!("Show or hide this ruler")))
            .toggle(ToggleCell::lock(LOCK, r.locked).always_visible().tooltip(tl!("Lock or unlock this ruler")))
            .optional(kind)
    });
    for event in shown.events {
        if let CollectionEvent::Toggle(edit) = event
            && let Some(cell) = edit.landed()
            && let Some(r) = rows.guide(&cell.key)
        {
            let mut next = r.clone();
            if cell.column == EYE {
                next.visible = cell.on;
            } else {
                next.locked = cell.on;
            }
            *action = Some(Action::Set(Some(r.name.clone()), Box::new(next), None));
        }
    }
    let selected = selection.items.first().and_then(|k| rows.guide(k)).unwrap_or(current);
    if editor.selected != selected.name {
        editor.selected.clone_from(&selected.name);
        editor.ratio = false;
    }
    Some(selected)
}

#[test]
fn grouping_keeps_folder_ancestry_and_targets_the_named_guide_after_sorting() {
    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width":80,"height":80})).unwrap();
    session.execute("layer.new.layer", json!({"name":"Ink"})).unwrap();
    let ink = session.active().unwrap().active_layer.unwrap();
    let folder = session.execute("layer.groupLayers", json!({"name":"Sketch"})).unwrap()["layer"].as_u64().unwrap();
    for (name, owner) in [("Outline", Some(ink.0)), ("Page", None), ("Draft", Some(folder)), ("Detail", Some(ink.0))] {
        session.execute("ruler.set", json!({"value":{"name":name,"owner":owner,"locked":name=="Outline"}})).unwrap();
    }
    let doc = &session.active().unwrap().doc;
    let rows = Rows::new(doc);
    let labels: Vec<_> = (0..rows.len()).map(|i| rows.text(i).unwrap()).collect();
    assert_eq!(labels, ["Entire document", "Page", "Sketch", "Draft", "Sketch / Ink", "Outline", "Detail"]);
    let at = rows.index_of(&Key::Guide("Outline".into())).unwrap();
    assert!(rows.toggled(at, &LOCK));
    assert!(!rows.toggled(at + 1, &LOCK));
    assert_eq!(doc.drawing_rulers[0].name, "Outline");
}
