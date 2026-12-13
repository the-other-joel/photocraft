//! Drawing and symmetry share the dock but select independent document objects.
//! All document edits, including conversions from ordinary paths, go through commands.
use super::{
    Bind, Button, Checkbox, Document, Entry, Field, IconButton, IconId, LayerContent, LayerId, NumberField, PhotocraftApp, Row, Section, Select, Text,
    TextField, Value, json, picker, report, with_env,
};
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use photocraft_doc::drawing::{DrawingRuler, MAX_RULERS};
use photocraft_geom::drawing::{Geometry, Shape};

mod controls;
mod presets;
#[cfg(test)]
mod tests;

use presets::{Library, Pick};
const PREFS: &str = "photocraft.drawing-presets";

/// Only transient choices. The authoritative geometry remains in the document.
#[derive(Clone, Default, PartialEq)]
struct Editor {
    selected: String,
    preset: Pick,
    target: Option<LayerId>,
    document: bool,
    path: String,
    contour: usize,
    pen_pending: bool,
    advanced: bool,
    ratio: bool,
    library: presets::Editor,
}

fn revision_id(app: &PhotocraftApp) -> egui::Id {
    super::tab_id(app).with("drawing-state")
}

pub(super) fn version(app: &PhotocraftApp) -> (u64, u64) {
    let id = revision_id(app);
    (app.ctx().data(|d| d.get_temp::<u64>(id)).unwrap_or(0), app.session.section_rev(PREFS))
}

enum Action {
    Set(Option<String>, Box<DrawingRuler>),
    ChangeType(String, Shape),
    Remove(String),
    Adjust(String),
    Pen(&'static str),
    Capture(Value, String),
    Path(String),
    Selection(String),
    Symmetry(String),
}

fn tool(app: &mut PhotocraftApp, id: &str) -> Result<(), String> {
    let ctx = app.ctx().clone();
    crate::menus::invoke(app, &ctx, id, json!({}))?;
    Ok(())
}

fn paint_tool(app: &mut PhotocraftApp) -> Result<(), String> {
    if !crate::symmetry_ui::supports_symmetry(app.ui.tool) {
        tool(app, "tools.select.brush")?;
    }
    Ok(())
}

fn run(app: &mut PhotocraftApp, editor: &mut Editor, action: Action) -> Result<(), String> {
    match action {
        Action::Set(old, value) => {
            let mut p = json!({"value":value});
            if let Some(name) = old {
                p["name"] = json!(name);
            } else {
                paint_tool(app)?;
            }
            app.run("ruler.set", p)?;
            editor.selected = value.name;
        }
        Action::ChangeType(name, shape) => {
            app.run("ruler.set", json!({"name":name,"value":{"geometry":{"shape":shape}}}))?;
        }
        Action::Remove(name) => {
            app.run("ruler.remove", json!({"name":name}))?;
            editor.selected.clear();
        }
        Action::Adjust(name) => {
            crate::canvas::drawing::begin_edit(app, &name)?;
        }
        Action::Pen(id) => {
            tool(app, id)?;
            app.ui.tool_options.vector_mode = craft::draw::ui::VectorMode::Path;
            app.ui.selected_path = None;
            app.ui.vector_mask_target = false;
            editor.path = "work".to_owned();
            editor.contour = 0;
            editor.pen_pending = true;
        }
        Action::Capture(p, name) => {
            app.run("ruler.fromPath", p)?;
            editor.selected = name;
            app.ui.selected_path = None;
            paint_tool(app)?;
        }
        Action::Path(name) => {
            let out = app.run("ruler.toPath", json!({"name":name,"hide":true}))?;
            let path = out["path"].as_str().ok_or_else(|| tl!("Missing exported path").to_string())?;
            editor.path = path.to_owned();
            editor.contour = 0;
            editor.pen_pending = false;
            app.ui.selected_path = Some(path.to_owned());
            tool(app, "tools.select.directSelection")?;
        }
        Action::Selection(name) => {
            app.run("ruler.toSelection", json!({"name":name}))?;
        }
        Action::Symmetry(name) => {
            app.run("ruler.toSymmetry", json!({"name":name}))?;
            super::set_drawing_tab(app, false);
        }
    }
    Ok(())
}

fn free_name(doc: &Document, label: &str) -> String {
    let mut i = 1;
    loop {
        let name = format!("{label} {i}");
        if !doc.drawing_rulers.iter().any(|r| r.name == name) {
            return name;
        }
        i += 1;
    }
}

fn button(ui: &mut egui::Ui, label: &'static str, enabled: bool) -> bool {
    Button::new(label).enabled(enabled).show(ui).clicked()
}

fn check(ui: &mut egui::Ui, label: &'static str, value: &mut bool) {
    Checkbox::new(Bind::bound(value)).label(label).show(ui);
}

fn text_input(ui: &mut egui::Ui, label: &'static str, value: &mut String, limit: usize) {
    Field::new(label).show(ui, |ui, _| {
        if let Some(next) = TextField::new(label, Bind::given(value.clone())).select_on_focus().submits().limit(limit).show(ui).events.committed() {
            value.clone_from(next);
        }
    });
}

fn owner(editor: &Editor, st: &photocraft_engine::DocState) -> Option<LayerId> {
    if editor.document { None } else { st.active_layer }
}

fn select_source(ui: &mut egui::Ui, st: &photocraft_engine::DocState, editor: &mut Editor) -> bool {
    let mut choices = vec![];
    if st.doc.work_path.is_some() || editor.pen_pending {
        choices.push(("work", tl!("Work Path"), st.doc.work_path.as_ref().map_or(0, |p| p.subpaths.len())));
    }
    if let Some(layer) = st.active_layer.and_then(|id| st.doc.layer(id)) {
        let path = match &layer.content {
            LayerContent::Shape(shape) => Some(&shape.path),
            _ => layer.vector_mask.as_ref().map(|mask| &mask.path),
        };
        if let Some(path) = path {
            choices.push(("layer", tl!("Active layer path"), path.subpaths.len()));
        }
    }
    choices.extend(st.doc.paths.iter().map(|p| (p.name.as_str(), p.name.as_str(), p.path.subpaths.len())));
    let Some(first) = choices.first() else {
        return false;
    };
    if !choices.iter().any(|(path, _, _)| *path == editor.path) {
        editor.path = first.0.to_owned();
        editor.contour = 0;
    }
    let paths: Vec<_> = choices.iter().map(|&(path, label, _)| Entry::new(path.to_owned(), label.to_owned())).collect();
    if let Some(next) = picker(ui, tl!("Source"), editor.path.clone(), &paths) {
        editor.path = next;
        editor.contour = 0;
        editor.pen_pending = false;
    }
    let count = choices.iter().find(|(path, _, _)| *path == editor.path).map_or(0, |(_, _, n)| *n);
    if count == 0 {
        return false;
    }
    if editor.pen_pending {
        editor.contour = count - 1;
        editor.pen_pending = false;
    }
    editor.contour = editor.contour.min(count - 1);
    if count > 1 {
        editor.contour = controls::integer(ui, tl!("Contour"), (editor.contour + 1) as f64, 1., count as f64) as usize - 1;
    }
    true
}

fn custom_paths(ui: &mut egui::Ui, st: &photocraft_engine::DocState, editor: &mut Editor, selected: Option<&DrawingRuler>, action: &mut Option<Action>) {
    Section::new(tl!("Custom paths")).initially_open(false).show(ui, |ui, _| {
        Row::new().show(ui, |ui, _| {
            if button(ui, tl!("Curve"), true) {
                *action = Some(Action::Pen("tools.select.curvaturePen"));
            }
            if button(ui, tl!("Pen"), true) {
                *action = Some(Action::Pen("tools.select.freeformPen"));
            }
        });
        Text::new(tl!("Finish your path with Enter, then choose From path.")).show(ui);
        if select_source(ui, st, editor) {
            Row::new().show(ui, |ui, _| {
                if button(ui, tl!("From path"), st.doc.drawing_rulers.len() < MAX_RULERS) {
                    let name = free_name(&st.doc, tl!("Custom"));
                    *action = Some(Action::Capture(json!({"name":name, "path":editor.path, "subpath":editor.contour, "owner":owner(editor,st)}), name));
                }
                if let Some(r) = selected
                    && button(ui, tl!("Update ruler"), !r.locked)
                {
                    *action = Some(Action::Capture(json!({"replace":r.name, "name":r.name, "path":editor.path, "subpath":editor.contour}), r.name.clone()));
                }
            });
        }
    });
}

fn closed(g: &Geometry) -> bool {
    g.closed || g.custom.is_empty() && matches!(g.shape, Shape::Circle | Shape::Ellipse | Shape::Arc) && g.sweep.abs() == 360.
}

fn convert(ui: &mut egui::Ui, r: &DrawingRuler, action: &mut Option<Action>) {
    Section::new(tl!("Convert")).initially_open(false).show(ui, |ui, _| {
        if button(ui, tl!("Edit as path"), !r.locked) {
            *action = Some(Action::Path(r.name.clone()))
        }
        Text::new(tl!("Keeps the original ruler hidden. Use Update ruler to apply path edits.")).show(ui);
        if button(ui, tl!("Make selection"), closed(&r.geometry)) {
            *action = Some(Action::Selection(r.name.clone()));
        }
        if button(ui, tl!("Make symmetry path"), !r.locked) {
            *action = Some(Action::Symmetry(r.name.clone()));
        }
    });
}

/// Only show an object selector when there is a choice of objects. The
/// Type field always describes the selected guide, independent of Preset.
fn current_ruler<'a>(ui: &mut egui::Ui, doc: &'a Document, editor: &mut Editor, action: &mut Option<Action>) -> Option<&'a DrawingRuler> {
    let mut r = doc.drawing_rulers.iter().find(|r| r.name == editor.selected).or_else(|| doc.drawing_rulers.last())?;
    if doc.drawing_rulers.len() > 1 {
        let choices: Vec<_> = doc.drawing_rulers.iter().map(|r| Entry::new(r.name.clone(), r.name.clone())).collect();
        if let Some(next) = picker(ui, tl!("Ruler"), r.name.clone(), &choices)
            && let Some(selected) = doc.drawing_rulers.iter().find(|x| x.name == next)
        {
            r = selected;
        }
    }
    if editor.selected != r.name {
        editor.selected.clone_from(&r.name);
        editor.ratio = false;
    }
    if r.geometry.custom.is_empty() {
        let shapes = Shape::ALL.map(|s| Entry::new(s, tl!(s.label())));
        Field::new(tl!("Type")).enabled(!r.locked).show(ui, |ui, _| {
            let selected = Select::new(tl!("Type"), Bind::given(r.geometry.shape), &shapes).searchable().enabled(!r.locked).show(ui);
            if let Some(&next) = selected.events.committed()
                && next != r.geometry.shape
            {
                *action = Some(Action::ChangeType(r.name.clone(), next));
            }
        });
    } else {
        Field::new(tl!("Type")).show(ui, |ui, _| Text::new(tl!("Custom path")).show(ui));
    }
    Some(r)
}

fn panel(ui: &mut egui::Ui, st: &photocraft_engine::DocState, editor: &mut Editor, library: &Library, action: &mut Option<Action>) -> Option<presets::Change> {
    let doc = &st.doc;
    let selected = current_ruler(ui, doc, editor, action);
    if let Some(next) = library.picker(ui, &editor.preset) {
        editor.preset = next;
        editor.library.pick(library, &editor.preset);
    }
    let layer = st.active_layer.and_then(|id| doc.layer(id));
    // A shape's path can be the source of a ruler, but the brush needs
    // a pixel layer. Keep it available after the user changes layers.
    if editor.target != st.active_layer {
        editor.target = st.active_layer;
        editor.document = layer.is_none_or(|l| !matches!(l.content, LayerContent::Raster(_) | LayerContent::Group(_)));
    }
    if let Some(layer) = layer {
        let choices = [Entry::new(false, layer.name.clone()), Entry::new(true, tl!("Entire document"))];
        if let Some(document) = picker(ui, tl!("Add to"), editor.document, &choices) {
            editor.document = document;
        }
    }
    Row::new().show(ui, |ui, _| {
        if button(ui, tl!("Add ruler"), doc.drawing_rulers.len() < MAX_RULERS) {
            let mut r = library.make(&editor.preset, doc, None);
            r.name = free_name(doc, &r.name);
            r.owner = owner(editor, st);
            *action = Some(Action::Set(None, Box::new(r)));
        }
        if let Some(old) = selected
            && button(ui, tl!("Apply preset"), !old.locked)
        {
            let r = library.make(&editor.preset, doc, Some(old));
            *action = Some(Action::Set(Some(old.name.clone()), Box::new(r)));
        }
    });
    if let Some(old) = selected {
        let mut next = old.clone();
        with_env(
            ui,
            |env| env.id_salt = Some(egui::Id::unique(("drawing-ruler-properties", doc.id.0, &old.name))),
            |ui| {
                controls::properties(ui, doc, &mut next, editor, action);
                convert(ui, old, action);
            },
        );
        if next != *old && action.is_none() {
            *action = Some(Action::Set(Some(old.name.clone()), Box::new(next)));
        }
    } else {
        Text::new(tl!("Add a ruler or start with a custom path.")).show(ui);
    }
    custom_paths(ui, st, editor, selected, action);
    presets::manage(ui, library, editor, selected)
}

pub(super) fn show(app: &mut PhotocraftApp, ui: &mut egui::Ui, busy: bool, editing: bool) {
    if editing {
        Text::new(tl!("Drag a square to resize, the round handle to rotate, or the center to move.")).show(ui);
        Row::new().show(ui, |ui, _| {
            if button(ui, tl!("Apply (Enter)"), true) {
                crate::canvas::drawing::finish_edit(app, true);
            }
            if button(ui, tl!("Cancel (Esc)"), true) {
                crate::canvas::drawing::finish_edit(app, false);
            }
        });
        return;
    }
    let Some(st) = app.session.active() else { return };
    let key = super::tab_id(app).with("drawing-editor");
    let rev = revision_id(app);
    let saved = ui.data(|d| d.get_temp::<Editor>(key)).unwrap_or_default();
    let mut state = saved.clone();
    let presets = presets::read(app);
    let mut action = None;
    let mut change = None;
    with_env(
        ui,
        |env| {
            env.id_salt = Some(key);
            if busy {
                env.enabled = Some(false);
            }
        },
        |ui| {
            change = panel(ui, st, &mut state, &presets, &mut action);
        },
    );
    if !busy && let Some(action) = action {
        let result = run(app, &mut state, action);
        report(app, result);
    }
    if !busy && let Some(change) = change {
        let result = presets::apply(app, &mut state, &presets, change);
        report(app, result);
    }
    if state != saved {
        ui.data_mut(|d| {
            d.insert_temp(key, state);
            let n = d.get_temp_mut_or_default::<u64>(rev);
            *n = n.wrapping_add(1);
        });
        ui.ctx().request_repaint();
    }
}
