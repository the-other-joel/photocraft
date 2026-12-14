//! Drawing and symmetry share the dock but select independent document objects.
//! All document edits, including conversions from ordinary paths, go through commands.
use super::{
    Bind, Button, Checkbox, Document, Entry, Field, IconButton, IconId, LayerContent, LayerId, NumberField, PhotocraftApp, Row, Section, Select, SplitButton,
    Text, TextField, Value, json, picker, report, with_env,
};
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use photocraft_doc::drawing::{DrawingRuler, MAX_RULERS};
use photocraft_geom::drawing::{Geometry, Shape};

mod controls;
mod list;
mod presets;
#[cfg(test)]
mod tests;
mod workflow;

use presets::{Label as _, Library, Pick};
const PREFS: &str = "photocraft.drawing-presets";

/// Only transient choices. The authoritative geometry remains in the document.
#[derive(Clone, Default, PartialEq)]
struct Editor {
    selected: String,
    // Library management, creation and the selected guide are independent.
    preset: Pick,
    last: Pick,
    pending: Option<Box<workflow::Pending>>,
    target: Option<LayerId>,
    document: bool,
    path: String,
    contour: usize,
    pen_pending: bool,
    advanced: bool,
    ratio: bool,
    gesture: Option<NumericGesture>,
    library: presets::Editor,
}

#[derive(Clone, PartialEq)]
struct NumericGesture {
    key: String,
    before: Box<DrawingRuler>,
    after: Box<DrawingRuler>,
}

#[derive(Default)]
struct NumericEdit {
    coalesce: Option<String>,
    seen: bool,
    ended: bool,
    cancelled: bool,
}

impl NumericEdit {
    fn finish(&self, editor: &mut Editor, old: &DrawingRuler, next: &mut DrawingRuler) {
        if self.cancelled
            && let Some(gesture) = &editor.gesture
            && self.coalesce.as_ref() == Some(&gesture.key)
        {
            // Linked dimensions can reach a bound during the edit. Restore
            // both of them, together with any other dependent parameters.
            *next = (*gesture.before).clone();
        }
        if self.ended {
            editor.gesture = None;
        } else if let Some(key) = &self.coalesce {
            if let Some(gesture) = &mut editor.gesture
                && gesture.key == *key
            {
                *gesture.after = next.clone();
            } else {
                editor.gesture = Some(NumericGesture { key: key.clone(), before: Box::new(old.clone()), after: Box::new(next.clone()) });
            }
        } else if next != old {
            editor.gesture = None;
        }
    }
}

fn revision_id(app: &PhotocraftApp) -> egui::Id {
    super::tab_id(app).with("drawing-state")
}

pub(super) fn version(app: &PhotocraftApp) -> (u64, u64) {
    let id = revision_id(app);
    (app.ctx().data(|d| d.get_temp::<u64>(id)).unwrap_or(0), app.session.section_rev(PREFS))
}

enum Action {
    Set(Option<String>, Box<DrawingRuler>, Option<String>),
    Preset(Option<String>, Box<DrawingRuler>),
    ChangeType(String, Shape),
    Remove(String),
    Adjust(String),
    Pen(&'static str),
    Capture(Value, String),
    Path(String),
    Selection(String),
    Symmetry(String),
    Perspective(&'static str, Value),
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
        Action::Set(old, value, coalesce) => {
            let mut p = json!({"value":value});
            if let Some(key) = coalesce {
                p["coalesce"] = json!(key);
            }
            if let Some(name) = old {
                p["name"] = json!(name);
            } else {
                paint_tool(app)?;
            }
            app.run("ruler.set", p)?;
            if editor.selected != value.name {
                editor.ratio = false;
                editor.selected = value.name;
            }
        }
        Action::Preset(old, value) => {
            let origin = value.preset.clone();
            run(app, editor, Action::Set(old, value, None))?;
            if let Some(origin) = origin {
                editor.last = origin.recipe;
                if matches!(editor.last, Pick::User(_)) {
                    editor.preset = editor.last.clone();
                    editor.library.pick(&presets::read(app), &editor.preset);
                }
            }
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
        Action::Perspective(command, params) => {
            app.run(command, params)?;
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
        editor.contour = controls::integer(ui, tl!("Contour"), (editor.contour + 1) as f64, 1., count as f64, &mut NumericEdit::default()) as usize - 1;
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

fn panel(ui: &mut egui::Ui, st: &photocraft_engine::DocState, editor: &mut Editor, library: &Library, action: &mut Option<Action>) -> Option<presets::Change> {
    let doc = &st.doc;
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
    let choices = library.choices();
    workflow::add(ui, st, editor, library, &choices, action);
    super::perspective::creation_note(ui, doc);
    let selected = list::show(ui, doc, editor, action);
    if editor.pending.as_ref().is_some_and(|p| selected != Some(&p.original) || !library.available(&p.pick)) {
        editor.pending = None;
    }
    if let Some(old) = selected {
        // A different guide, undo or an external command ends our baseline.
        if editor.gesture.as_ref().is_some_and(|g| g.after.as_ref() != old) {
            editor.gesture = None;
        }
        let mut next = old.clone();
        let mut edit = NumericEdit::default();
        with_env(
            ui,
            |env| env.id_salt = Some(egui::Id::unique(("drawing-ruler-properties", doc.id.0, &old.name))),
            |ui| {
                Section::new(tl!("Ruler properties")).initially_open(true).show(ui, |ui, _| {
                    controls::identity(ui, &mut next);
                    workflow::edit(ui, doc, old, editor, library, &choices, action);
                    if !old.locked {
                        controls::actions(ui, doc, &mut next, action);
                    }
                });
                if let Some((command, params)) = super::perspective::attachment(ui, doc, old) {
                    *action = Some(Action::Perspective(command, params));
                }
                controls::properties(ui, &mut next, editor, &mut edit);
                convert(ui, old, action);
            },
        );
        if action.is_some() {
            editor.gesture = None;
        } else {
            edit.finish(editor, old, &mut next);
            if next != *old {
                *action = Some(Action::Set(Some(old.name.clone()), Box::new(next), edit.coalesce));
            }
        }
    } else {
        editor.gesture = None;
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
        state.pending = None;
        let result = run(app, &mut state, action);
        if result.is_err() {
            state.gesture = None;
        }
        report(app, result);
    }
    if !busy && let Some(change) = change {
        state.pending = None;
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
