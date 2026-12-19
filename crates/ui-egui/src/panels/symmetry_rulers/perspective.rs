//! Shared views and working planes. Choosing a panel page never changes the
//! drawing constraint; selecting a setup or plane is an explicit document edit.
use super::{
    Bind, Button, Checkbox, Document, Entry, Field, IconButton, IconId, NumberField, PhotocraftApp, Row, Section, SplitButton, Text, TextField, Value, json,
    picker, report, with_env,
};
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use photocraft_doc::{
    drawing::DrawingRuler,
    perspective::{MAX_PLANES, MAX_SETUPS, PerspectiveState},
};
use photocraft_geom::{
    Affine, Point,
    perspective::{Camera, PlaneKind, Preset, Vanishing},
};

mod controls;
#[cfg(test)]
mod tests;
use controls::{NumericEdit, number, text_input};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Setup(u64),
    Plane(u64),
    Settings,
}

impl Target {
    fn command(self) -> &'static str {
        match self {
            Self::Setup(_) => "perspective.set",
            Self::Plane(_) => "perspective.plane.set",
            Self::Settings => "perspective.settings",
        }
    }

    fn params(self, value: Value, coalesce: Option<String>) -> Value {
        let mut params = json!({"value":value});
        if let Self::Setup(id) | Self::Plane(id) = self {
            params["id"] = json!(id);
        }
        if let Some(key) = coalesce {
            params["coalesce"] = json!(key);
        }
        params
    }

    fn value(self, state: &PerspectiveState) -> Option<Value> {
        match self {
            Self::Setup(id) => state.setup(id).map(|s| json!({"name":s.name,"camera":s.camera,"visible":s.visible})),
            Self::Plane(id) => state.plane(id).map(|p| json!({"name":p.name,"pose":p.pose})),
            Self::Settings => Some(settings_value(state)),
        }
    }
}

#[derive(Clone, PartialEq)]
struct Gesture {
    key: String,
    target: Target,
    before: Value,
    after: Value,
}

#[derive(Clone, Default, PartialEq)]
struct Editor {
    gesture: Option<Gesture>,
}

enum Action {
    Command(&'static str, Value),
    Adjust,
}

fn revision_id(app: &PhotocraftApp) -> egui::Id {
    super::tab_id(app).with("perspective-state")
}

pub(super) fn version(app: &PhotocraftApp) -> u64 {
    app.ctx().data(|d| d.get_temp::<u64>(revision_id(app))).unwrap_or(0)
}

fn presets() -> [Entry<Preset>; 3] {
    [Entry::new(Preset::OnePoint, tl!("One point")), Entry::new(Preset::TwoPoint, tl!("Two point")), Entry::new(Preset::ThreePoint, tl!("Three point"))]
}

fn preset(camera: &Camera) -> Preset {
    // A type describes the current camera, so editing its angles never leaves
    // a stale preset label. Roll does not change how many directions converge.
    let converging = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].into_iter().filter(|&axis| matches!(camera.vanishing(axis), Some(Vanishing::Point(_)))).count();
    match converging {
        0 | 1 => Preset::OnePoint,
        2 => Preset::TwoPoint,
        _ => Preset::ThreePoint,
    }
}

fn plane_kinds() -> [Entry<PlaneKind>; 3] {
    [Entry::new(PlaneKind::Front, tl!("Front")), Entry::new(PlaneKind::Ground, tl!("Ground")), Entry::new(PlaneKind::Side, tl!("Side"))]
}

fn settings_value(state: &PerspectiveState) -> Value {
    json!({
        "activeSetup":state.active_setup,"activePlane":state.active_plane,"autoAttach":state.auto_attach,
        "drawAxes":state.draw_axes,"axis":state.axis,"allGrids":state.all_grids,"strength":state.strength
    })
}

fn offer_edit(editor: &mut Editor, target: Target, before: Value, mut after: Value, edit: NumericEdit, action: &mut Option<Action>) {
    if action.is_some() {
        return;
    }
    if edit.cancelled
        && let Some(g) = &editor.gesture
        && g.target == target
        && edit.coalesce.as_ref() == Some(&g.key)
    {
        after.clone_from(&g.before);
    }
    if edit.ended {
        editor.gesture = None;
    } else if let Some(key) = &edit.coalesce {
        if let Some(g) = &mut editor.gesture
            && g.target == target
            && g.key == *key
        {
            g.after.clone_from(&after);
        } else {
            editor.gesture = Some(Gesture { key: key.clone(), target, before: before.clone(), after: after.clone() });
        }
    } else if before != after {
        editor.gesture = None;
    }
    if before != after {
        *action = Some(Action::Command(target.command(), target.params(after, edit.coalesce)));
    }
}

fn drawing(ui: &mut egui::Ui, state: &PerspectiveState, editor: &mut Editor, action: &mut Option<Action>) {
    let before = settings_value(state);
    let mut axes = state.draw_axes;
    let mut axis = state.axis;
    let mut all_grids = state.all_grids;
    let mut auto = state.auto_attach;
    let mut strength = state.strength * 100.;
    let mut edit = NumericEdit::default();
    Section::new(tl!("Drawing")).initially_open(true).show(ui, |ui, _| {
        Checkbox::new(Bind::bound(&mut axes)).label(tl!("Draw perspective axes")).enabled(state.active_plane.is_some()).show(ui);
        if axes {
            axis = crate::canvas::perspective::axis_picker(ui, axis, true);
            Text::new(tl!("X and Y follow the plane. Z follows its normal. Auto uses your stroke direction.")).show(ui);
            number(ui, tl!("Strength (%)"), &mut strength, 0., 100., &mut edit);
        }
        Checkbox::new(Bind::bound(&mut all_grids)).label(tl!("Show all plane grids")).show(ui);
        Checkbox::new(Bind::bound(&mut auto)).label(tl!("Use perspective for new rulers")).show(ui);
    });
    let mut after = before.clone();
    after["drawAxes"] = json!(axes);
    after["axis"] = json!(axis);
    after["allGrids"] = json!(all_grids);
    after["autoAttach"] = json!(auto);
    if strength != state.strength * 100. {
        after["strength"] = json!(strength / 100.);
    }
    offer_edit(editor, Target::Settings, before, after, edit, action);
}

fn image_half_width(doc: &Document, canvas: Affine) -> f64 {
    let width = f64::from(doc.size.width).max(1.);
    let height = f64::from(doc.size.height).max(1.);
    let Some(inverse) = canvas.inverse() else { return width * 0.5 };
    let x = [[0., 0.], [width, 0.], [0., height], [width, height]].map(|[x, y]| inverse.apply(Point::new(x, y)).x);
    ((x.into_iter().fold(f64::NEG_INFINITY, f64::max) - x.into_iter().fold(f64::INFINITY, f64::min)) * 0.5).max(0.5)
}

fn camera(ui: &mut egui::Ui, doc: &Document, id: u64, editor: &mut Editor, action: &mut Option<Action>) {
    let Some(setup) = doc.perspectives.setup(id) else { return };
    let before = json!({"name":setup.name,"camera":setup.camera,"visible":setup.visible});
    let mut name = setup.name.clone();
    let mut visible = setup.visible;
    let mut camera = setup.camera;
    let mut edit = NumericEdit::default();
    Section::new(tl!("Perspective properties")).initially_open(true).show(ui, |ui, _| {
        text_input(ui, tl!("Name"), &mut name);
        if let Some(kind) = picker(ui, tl!("Type"), preset(&camera), &presets()) {
            *action = Some(Action::Command("perspective.set", json!({"id":id,"preset":kind})));
        }
        Checkbox::new(Bind::bound(&mut visible)).label(tl!("Show guides")).show(ui);
        Row::new().show(ui, |ui, _| {
            if Button::new(tl!("Adjust on canvas")).show(ui).clicked() {
                *action = Some(Action::Adjust);
            }
            let linked = doc
                .perspectives
                .planes
                .iter()
                .filter(|p| p.setup == id)
                .any(|p| doc.drawing_rulers.iter().any(|r| r.perspective.as_ref().is_some_and(|b| b.plane == p.id)));
            if IconButton::new(IconId::new("trash"))
                .label(tl!("Remove perspective"))
                .enabled(!linked)
                .tooltip(if linked { tl!("Detach its drawing rulers before removing this perspective.") } else { tl!("Remove perspective") })
                .show(ui)
                .clicked()
            {
                *action = Some(Action::Command("perspective.remove", json!({"id":id})));
            }
        });
        number(ui, tl!("View turn (°)"), &mut camera.yaw, -180., 180., &mut edit);
        number(ui, tl!("View tilt (°)"), &mut camera.pitch, -89.9, 89.9, &mut edit);
        number(ui, tl!("Horizon tilt (°)"), &mut camera.roll, -180., 180., &mut edit);
        let half_width = image_half_width(doc, setup.canvas);
        let mut fov = (half_width / camera.focal).atan().to_degrees() * 2.;
        let lo = ((half_width / 1e6).atan().to_degrees() * 2.).max(0.1);
        let hi = (half_width.atan().to_degrees() * 2.).min(175.);
        if number(ui, tl!("Field of view (°)"), &mut fov, lo, hi, &mut edit) {
            camera.focal = half_width / (fov.to_radians() * 0.5).tan();
        }
        Section::new(tl!("View position")).initially_open(false).show(ui, |ui, _| {
            let at = setup.canvas.apply(Point::new(camera.center[0], camera.center[1]));
            let mut center = [at.x, at.y];
            let x = number(ui, tl!("Center X (px)"), &mut center[0], -1e6, 1e6, &mut edit);
            let y = number(ui, tl!("Center Y (px)"), &mut center[1], -1e6, 1e6, &mut edit);
            if (x || y)
                && let Some(inverse) = setup.canvas.inverse()
            {
                let at = inverse.apply(Point::new(center[0], center[1]));
                camera.center = [at.x, at.y];
            }
            number(ui, tl!("View distance"), &mut camera.distance, 1., 1e6, &mut edit);
        });
    });
    offer_edit(editor, Target::Setup(id), before, json!({"name":name,"camera":camera,"visible":visible}), edit, action);
}

fn plane(ui: &mut egui::Ui, doc: &Document, setup: u64, editor: &mut Editor, action: &mut Option<Action>) {
    let state = &doc.perspectives;
    Section::new(tl!("Working plane")).initially_open(true).show(ui, |ui, _| {
        let mut choices = vec![Entry::new(None, tl!("Choose a working plane")).enabled(false)];
        choices.extend(state.planes.iter().filter(|p| p.setup == setup).map(|p| Entry::new(Some(p.id), p.name.clone())));
        let current = state.active_plane.and_then(|id| state.plane(id)).filter(|p| p.setup == setup);
        if let Some(Some(id)) = picker(ui, tl!("Plane"), current.map(|p| p.id), &choices) {
            *action = Some(Action::Command("perspective.settings", json!({"value":{"activePlane":id}})));
        }
        if let Some(current) = current {
            let before = json!({"name":current.name,"pose":current.pose});
            let mut name = current.name.clone();
            let mut pose = current.pose;
            let mut edit = NumericEdit::default();
            text_input(ui, tl!("Plane name"), &mut name);
            Section::new(tl!("Plane position and rotation")).initially_open(false).show(ui, |ui, _| {
                for (label, value) in [tl!("Position X"), tl!("Position Y"), tl!("Position Z")].into_iter().zip(&mut pose.origin) {
                    number(ui, label, value, -1e6, 1e6, &mut edit);
                }
                for (label, value) in [tl!("Rotation X (°)"), tl!("Rotation Y (°)"), tl!("Rotation Z (°)")].into_iter().zip(&mut pose.rotation) {
                    number(ui, label, value, -180., 180., &mut edit);
                }
                Text::new(tl!("Every ruler linked to this plane follows these changes.")).show(ui);
            });
            offer_edit(editor, Target::Plane(current.id), before, json!({"name":name,"pose":pose}), edit, action);
        }
        Row::new().show(ui, |ui, _| {
            let kinds = plane_kinds();
            let add =
                SplitButton::new(tl!("Add plane"), &kinds).arrow_label(tl!("Add plane from orientation")).enabled(state.planes.len() < MAX_PLANES).show(ui);
            if let Some(kind) = add.chosen.or_else(|| add.activated.then_some(PlaneKind::Front)) {
                *action = Some(Action::Command("perspective.plane.set", json!({"setup":setup,"kind":kind})));
            }
            if let Some(current) = current {
                let linked = doc.drawing_rulers.iter().any(|r| r.perspective.as_ref().is_some_and(|b| b.plane == current.id));
                if IconButton::new(IconId::new("trash"))
                    .label(tl!("Remove plane"))
                    .enabled(!linked)
                    .tooltip(if linked { tl!("Detach its drawing rulers before removing this plane.") } else { tl!("Remove plane") })
                    .show(ui)
                    .clicked()
                {
                    *action = Some(Action::Command("perspective.plane.remove", json!({"id":current.id})));
                }
            }
        });
    });
}

fn panel(ui: &mut egui::Ui, doc: &Document, editor: &mut Editor, action: &mut Option<Action>) {
    let state = &doc.perspectives;
    // Undo or a command from another surface ends the old field's gesture.
    if editor.gesture.as_ref().is_some_and(|g| g.target.value(state).as_ref() != Some(&g.after)) {
        editor.gesture = None;
    }
    let kinds = presets();
    let add = SplitButton::new(tl!("Add perspective"), &kinds)
        .arrow_label(tl!("Add perspective from preset"))
        .enabled(state.setups.len() < MAX_SETUPS && state.planes.len() + 3 <= MAX_PLANES)
        .show(ui);
    if let Some(kind) = add.chosen.or_else(|| add.activated.then_some(Preset::TwoPoint)) {
        *action = Some(Action::Command("perspective.set", json!({"preset":kind})));
    }
    if state.setups.is_empty() {
        Text::new(tl!("Add a perspective, then choose the working plane for your drawing rulers.")).show(ui);
        return;
    }
    let current = state.active_setup.and_then(|id| state.setup(id));
    let mut choices = vec![Entry::new(None, tl!("Choose a perspective")).enabled(false)];
    choices.extend(state.setups.iter().map(|s| Entry::new(Some(s.id), s.name.clone())));
    if let Some(Some(id)) = picker(ui, tl!("Perspective setup"), current.map(|s| s.id), &choices) {
        *action = Some(Action::Command("perspective.settings", json!({"value":{"activeSetup":id}})));
    }
    let Some(current) = current else { return };
    drawing(ui, state, editor, action);
    with_env(
        ui,
        |env| env.id_salt = Some(egui::Id::unique(("perspective-properties", doc.id.0, current.id))),
        |ui| {
            camera(ui, doc, current.id, editor, action);
            let plane_id = state.active_plane.unwrap_or(0);
            with_env(
                ui,
                |env| env.id_salt = Some(egui::Id::unique(("working-plane", doc.id.0, plane_id))),
                |ui| {
                    plane(ui, doc, current.id, editor, action);
                },
            );
        },
    );
}

/// The drawing page uses these same shared objects, rather than maintaining
/// a second creation preset that looks like the selected ruler's properties.
pub(super) fn attachment(ui: &mut egui::Ui, doc: &Document, ruler: &DrawingRuler) -> Option<(&'static str, Value)> {
    let state = &doc.perspectives;
    if state.setups.is_empty() && ruler.perspective.is_none() {
        return None;
    }
    let mut action = None;
    Section::new(tl!("Perspective")).initially_open(true).enabled(!ruler.locked).show(ui, |ui, _| {
        let current = ruler.perspective.as_ref().and_then(|b| state.plane(b.plane));
        let mut setups = vec![Entry::new(None, tl!("None")).description(tl!("Remove foreshortening and keep the editable ruler shape."))];
        setups.extend(state.setups.iter().map(|s| {
            let entry = Entry::new(Some(s.id), s.name.clone());
            if state.planes.iter().any(|p| p.setup == s.id) { entry } else { entry.disabled_reason(tl!("Add a working plane to this perspective first.")) }
        }));
        if let Some(next) = picker(ui, tl!("Perspective setup"), current.map(|p| p.setup), &setups) {
            if let Some(id) = next {
                let target =
                    state.active_plane.and_then(|id| state.plane(id)).filter(|p| p.setup == id).or_else(|| state.planes.iter().find(|p| p.setup == id));
                if let Some(plane) = target {
                    action = Some(("perspective.attach", json!({"name":ruler.name,"plane":plane.id})));
                }
            } else {
                action = Some(("perspective.detach", json!({"name":ruler.name})));
            }
        }
        if let Some(current) = current {
            let planes: Vec<_> = state.planes.iter().filter(|p| p.setup == current.setup).map(|p| Entry::new(p.id, p.name.clone())).collect();
            if let Some(id) = picker(ui, tl!("Working plane"), current.id, &planes) {
                action = Some(("perspective.attach", json!({"name":ruler.name,"plane":id})));
            }
        }
        if state.draw_axes {
            Text::new(tl!("Perspective axes are selected for drawing.")).show(ui);
            if Button::new(tl!("Draw along rulers")).show(ui).clicked() {
                action = Some(("perspective.settings", json!({"value":{"drawAxes":false}})));
            }
        }
    });
    action
}

pub(super) fn creation_note(ui: &mut egui::Ui, doc: &Document) {
    let state = &doc.perspectives;
    if state.auto_attach
        && let Some(plane) = state.active_plane.and_then(|id| state.plane(id))
        && let Some(setup) = state.setup(plane.setup)
    {
        Text::new(crate::i18n::fmt(tl!("New rulers use {perspective} / {plane}"), &[("perspective", &setup.name), ("plane", &plane.name)])).show(ui);
    }
}

pub(super) fn show(app: &mut PhotocraftApp, ui: &mut egui::Ui, busy: bool, editing: bool) {
    if editing {
        Text::new(tl!(
            "Drag X or Z sideways to turn, Y or the horizon up and down to tilt. Diamonds control distant or overlapping points. Drag the center to move the view, the round handle to roll, or the lower square to zoom."
        ))
        .show(ui);
        Row::new().show(ui, |ui, _| {
            if Button::new(tl!("Apply (Enter)")).show(ui).clicked() {
                crate::canvas::perspective::finish_edit(app, true);
            }
            if Button::new(tl!("Cancel (Esc)")).show(ui).clicked() {
                crate::canvas::perspective::finish_edit(app, false);
            }
        });
        return;
    }
    let Some(st) = app.session.active() else { return };
    let key = super::tab_id(app).with("perspective-editor");
    let revision = revision_id(app);
    let saved = ui.data(|d| d.get_temp::<Editor>(key)).unwrap_or_default();
    let mut editor = saved.clone();
    let mut action = None;
    with_env(
        ui,
        |env| {
            env.id_salt = Some(key);
            if busy {
                env.enabled = Some(false);
            }
        },
        |ui| panel(ui, &st.doc, &mut editor, &mut action),
    );
    if !busy && let Some(action) = action {
        let result = match action {
            Action::Command(id, params) => app.run(id, params).map(|_| ()),
            Action::Adjust => crate::canvas::perspective::begin_edit(app),
        };
        if result.is_err() {
            editor.gesture = None;
        }
        report(app, result);
    }
    if editor != saved {
        ui.data_mut(|d| {
            d.insert_temp(key, editor);
            let value = d.get_temp_mut_or_default::<u64>(revision);
            *value = value.wrapping_add(1);
        });
        ui.ctx().request_repaint();
    }
}
