//! Use the same direction control on the movable task bar and in Rulers.
use super::{PhotocraftApp, Point, begin_edit, editing, finish_edit};
use crate::state::TaskBarContext;
use craft::ui::buttons::Button;
use craft::ui::canvas_controls::TaskBar;
use craft::ui::choice::Segmented;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, Sizing};
use photocraft_doc::perspective::AxisChoice;
use serde_json::json;

pub(crate) fn axis_picker(ui: &mut egui::Ui, current: AxisChoice, fill: bool) -> AxisChoice {
    let entries = [
        Entry::new(AxisChoice::Auto, tl!("Auto")).description(tl!("Choose a direction from each stroke.")),
        Entry::new(AxisChoice::X, tl!("X")).description(tl!("First direction on the working plane")),
        Entry::new(AxisChoice::Y, tl!("Y")).description(tl!("Second direction on the working plane")),
        Entry::new(AxisChoice::Z, tl!("Z")).description(tl!("Perpendicular to the working plane")),
    ];
    let picker = Segmented::new(tl!("Perspective axis"), Bind::given(current), &entries);
    let picker = if fill { picker.sizing(Sizing::FillWidth) } else { picker };
    picker.show(ui).value().copied().unwrap_or(current)
}

pub(crate) fn bar_eligible(app: &PhotocraftApp) -> bool {
    app.ui.panels.context_task_bar
        && !app.dialog_open()
        && !crate::view_cmds::chrome_hiding(app)
        && crate::symmetry_ui::supports_symmetry(app.ui.tool)
        && app.ui.transform.is_none()
        && app.ui.symmetry_transform.is_none()
        && !super::super::drawing::editing(app)
        && app.session.active().is_some_and(|st| {
            let state = &st.doc.perspectives;
            editing(app) || (state.active_plane.is_some() && (state.draw_axes || state.active_setup.and_then(|id| state.setup(id)).is_some_and(|s| s.visible)))
        })
}

enum Action {
    Axis(AxisChoice),
    Axes(bool),
    Adjust,
    Finish(bool),
}

fn controls(ui: &mut egui::Ui, adjusting: bool, axes: bool, current: AxisChoice) -> Option<Action> {
    if adjusting {
        if Button::new(tl!("Cancel")).show(ui).clicked() {
            return Some(Action::Finish(false));
        }
        if Button::new(tl!("Apply")).show(ui).clicked() {
            return Some(Action::Finish(true));
        }
        return None;
    }
    let mut action = None;
    if axes {
        let axis = axis_picker(ui, current, false);
        if axis != current {
            action = Some(Action::Axis(axis))
        }
        if Button::new(tl!("Outlines")).tooltip(tl!("Return to drawing ruler outlines")).show(ui).clicked() {
            action = Some(Action::Axes(false));
        }
    } else if Button::new(tl!("Draw axes")).show(ui).clicked() {
        action = Some(Action::Axes(true));
    }
    if Button::new(tl!("Edit view")).tooltip(tl!("Adjust the perspective on the canvas")).show(ui).clicked() {
        action = Some(Action::Adjust);
    }
    action
}

pub(crate) fn task_bar(app: &mut PhotocraftApp, ui: &mut egui::Ui, area: egui::Rect) -> bool {
    if !bar_eligible(app) {
        return false;
    }
    let Some(st) = app.session.active() else { return false };
    let context = TaskBarContext::Perspective { doc: st.doc.id.0 };
    let state = &st.doc.perspectives;
    let (axes, current) = (state.draw_axes, state.axis);
    let adjusting = editing(app);
    let b = st.doc.bounds();
    let (x, y, right, bottom) = (f64::from(b.x0), f64::from(b.y0), f64::from(b.x1), f64::from(b.y1));
    let corners = [Point::new(x, y), Point::new(right, y), Point::new(right, bottom), Point::new(x, bottom)];
    app.ui.enter_task_bar_context(context);
    let mut place = app.ui.panels.task_bar;
    let shown = TaskBar::new(tl!("Contextual Task Bar"), &corners, Bind::bound(&mut place)).show(ui, area, |ui, cx| {
        let action = controls(ui, adjusting, axes, current);
        cx.more_menu(ui);
        action
    });
    app.ui.panels.task_bar = place;
    if shown.output.hide {
        app.ui.panels.context_task_bar = false;
    } else {
        let r = shown.output.rect;
        app.ui.task_bar_shown = Some([r.min.x, r.min.y, r.max.x, r.max.y]);
    }
    match shown.inner.flatten() {
        Some(Action::Finish(apply)) => finish_edit(app, apply),
        Some(Action::Adjust) => {
            if let Err(message) = begin_edit(app) {
                crate::dialogs::alerts::report_error(app, message);
            }
        }
        Some(action) => {
            let changes = if let Action::Axis(axis) = action { json!({"axis":axis}) } else { json!({"drawAxes":matches!(action,Action::Axes(true))}) };
            let result = app.run("perspective.settings", json!({"value":changes}));
            crate::dialogs::alerts::report(app, result);
        }
        None => {}
    }
    true
}
