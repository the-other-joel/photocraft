//! Live reflections belong to a layer. Their ruler can differ from the path
//! selected for editing, so changing the tree selection never rebinds them.
use craft::ui::contract::{Props as _, Show as _};
use photocraft_doc::live_symmetry::{Placement, Step, sector_count, walk_live};
use photocraft_doc::{Layer, LayerId, LiveRegion, LiveSymmetry, SmartSource};

use super::{Action, Button, Document, Entry, LayerContent, NamedPath, Text, is_ruler, json, picker, toggle};

pub(super) struct Resolved<'a> {
    settings: &'a LiveSymmetry,
    pub axis: Option<&'a NamedPath>,
    pub placements: Vec<Placement>,
    pub error: Option<String>,
}

/// Show the same axis and count in both panels. An explicit binding stays
/// editable even when the ruler is off or an enclosing folder uses it.
pub(super) fn resolve(doc: &Document, id: LayerId) -> Option<Resolved<'_>> {
    let settings = doc.layer(id)?.live_symmetry.as_ref()?;
    let mut axis = settings.ruler.as_ref().and_then(|name| doc.paths.iter().find(|p| &p.name == name));
    let mut placements = Vec::new();
    let result = walk_live(doc, id, |owner, branch, maps| {
        if owner.id == id {
            axis = branch.first().copied().or(axis);
            placements = maps;
        }
    });
    Some(Resolved { settings, axis, placements, error: result.err() })
}

pub(super) fn show(ui: &mut egui::Ui, doc: &Document, layer: &Layer, action: &mut Option<Action>) {
    let mut patch = json!({});
    use craft::ui::contract::Outcome as _;
    let control = super::Checkbox::new(super::Bind::given(layer.live_symmetry.is_some())).label(tl!("Live symmetry")).show(ui);
    ui.data_mut(|d| d.insert_temp(egui::Id::new("live-symmetry-toggle"), (doc.id, layer.id, control.response().id)));
    if let Some(enabled) = control.events.committed() {
        patch["enabled"] = json!(enabled);
    }
    if let Some(Resolved { settings: live, axis, placements, error }) = resolve(doc, layer.id) {
        let automatic = if let Some(path) = axis.filter(|_| live.ruler.is_none()) {
            crate::i18n::fmt(tl!("Automatic — {ruler}"), &[("ruler", &path.name)])
        } else {
            tl!("Automatic").to_owned()
        };
        let mut paths = vec![Entry::new(None, automatic)];
        paths.extend(doc.paths.iter().filter(|p| is_ruler(p)).map(|p| Entry::new(Some(p.name.clone()), p.name.clone())));
        if let Some(ruler) = picker(ui, tl!("Ruler"), live.ruler.clone(), &paths) {
            patch["ruler"] = json!(ruler);
        }
        toggle(ui, tl!("Inherit parent rulers"), live.inherit, "inherit", &mut patch);
        toggle(ui, tl!("Select reflections"), live.selectable, "selectable", &mut patch);
        let mut regions = vec![Entry::new(LiveRegion::Entire, tl!("Entire source"))];
        if let Some(count) = axis.and_then(sector_count) {
            let label = if axis.and_then(|p| p.symmetry.as_ref()?.preset.as_deref()) == Some("dual") { tl!("Quadrant {index}") } else { tl!("Sector {index}") };
            regions.extend((1..=count).map(|n| Entry::new(LiveRegion::Sector(n), crate::i18n::fmt(label, &[("index", &n.to_string())]))));
        } else if axis.is_some() {
            let (left, right) = region_labels(axis);
            regions.push(Entry::new(LiveRegion::Left, left));
            regions.push(Entry::new(LiveRegion::Right, right));
        }
        let current = if regions.iter().any(|r| r.value() == Some(&live.region)) { live.region } else { LiveRegion::Entire };
        if let Some(region) = picker(ui, tl!("Source region"), current, &regions) {
            patch["region"] = json!(region);
        }
        if matches!(current, LiveRegion::Sector(_)) {
            Text::new(tl!("Numbered clockwise from the first spoke.")).show(ui);
        }
        if let Some(err) = error {
            Text::new(tl!(&err).to_owned()).show(ui);
        } else if placements.is_empty() {
            let tip = if paths.len() == 1 {
                tl!("Add a ruler to start live symmetry.")
            } else {
                tl!("Choose an active ruler. A live folder already reflects its contents across its own rulers.")
            };
            Text::new(tip).show(ui);
        } else if placements.len() == 1 {
            Text::new(tl!("All reflections have been separated.")).show(ui);
        } else {
            let count = (placements.len() - 1).to_string();
            Text::new(crate::i18n::fmt(tl!("Live reflections of {layer} ({count})"), &[("count", &count), ("layer", &layer.name)])).show(ui);
            if current == LiveRegion::Entire {
                convert(ui, doc, layer, &placements, action);
            } else {
                Text::new(tl!("Choose Entire source to convert reflections to layers.")).show(ui);
            }
        }
    }
    if patch.as_object().is_some_and(|p| !p.is_empty()) {
        patch["layer"] = json!(layer.id.0);
        *action = Some(Action::Live(patch));
    }
}

/// Stored sides are relative to the direction of the line. Name them as the
/// artist sees them, including after rotating or flipping the owner.
fn region_labels(path: Option<&NamedPath>) -> (&'static str, &'static str) {
    let direction = path.and_then(|p| {
        let knots = &p.path.subpaths.first()?.knots;
        let a = knots.first()?.anchor;
        let b = knots.last()?.anchor;
        Some((b.x - a.x, b.y - a.y))
    });
    let (dx, dy) = direction.unwrap_or((0., 1.));
    if dx.abs() > dy.abs() {
        if dx > 0. { (tl!("Below ruler"), tl!("Above ruler")) } else { (tl!("Above ruler"), tl!("Below ruler")) }
    } else if dy >= 0. {
        (tl!("Left of ruler"), tl!("Right of ruler"))
    } else {
        (tl!("Right of ruler"), tl!("Left of ruler"))
    }
}

/// Remember the chosen path through the hierarchy rather than an index, since
/// separating one copy or moving a ruler can change the order of the others.
fn convert(ui: &mut egui::Ui, doc: &Document, layer: &Layer, placements: &[Placement], action: &mut Option<Action>) {
    let key = egui::Id::unique(("live-reflection", doc.id.0, layer.id.0));
    let selected = ui.data(|d| d.get_temp::<Vec<Step>>(key)).unwrap_or_default();
    let mut index = placements.iter().position(|p| p.key == selected).unwrap_or_default();
    if placements.len() > 2 {
        let mut entries = vec![Entry::new(0, tl!("All reflections"))];
        entries.extend(
            placements
                .iter()
                .enumerate()
                .skip(1)
                .map(|(i, p)| Entry::new(i, format!("{i} · {}", p.key.iter().map(Step::label).collect::<Vec<_>>().join(" → ")))),
        );
        if let Some(next) = picker(ui, tl!("Convert"), index, &entries) {
            index = next;
        }
    }
    if selected != placements[index].key {
        ui.data_mut(|d| d.insert_temp(key, placements[index].key.clone()));
    }
    let mut params = json!({"layer":layer.id.0});
    if index != 0 {
        params["instance"] = json!(index);
    }
    let label = if index == 0 { tl!("Convert reflections to layers") } else { tl!("Convert reflection to layer") };
    if Button::new(label).show(ui).clicked() {
        *action = Some(Action::Expand(params.clone()));
    }
    let linked = matches!(&layer.content, LayerContent::Smart(sm) if matches!(sm.source, SmartSource::Linked { .. }));
    let tip = if linked { tl!("Embed the linked file first.") } else { tl!("Convert and give each copy its own embedded contents.") };
    if Button::new(tl!("Make independent")).tooltip(tip).enabled(!linked).show(ui).clicked() {
        params["independent"] = json!(true);
        *action = Some(Action::Expand(params));
    }
}
