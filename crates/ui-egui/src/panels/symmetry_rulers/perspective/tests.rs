use super::*;
use egui::accesskit::Role;
use egui_kittest::{Harness, kittest::Queryable as _};
use photocraft_geom::drawing::{Geometry, Shape};

type PerspectiveHarness = Harness<'static, Box<PhotocraftApp>>;

fn session() -> photocraft_engine::Session {
    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width":300,"height":240})).unwrap();
    session.execute("layer.new.layer", json!({"name":"Details"})).unwrap();
    let gear = DrawingRuler { name: "Gear".into(), geometry: Geometry::preset(Shape::Gear, [150., 120.], 120.), ..Default::default() };
    session.execute("ruler.set", json!({"value":gear})).unwrap();
    session
}

fn harness(session: photocraft_engine::Session) -> PerspectiveHarness {
    let mut h = Harness::builder().with_size(egui::vec2(1440., 1350.)).with_step_dt(1. / 60.).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        PhotocraftApp::with_context(cc.egui_ctx.clone(), session, crate::Services::default())
    });
    h.run_steps(4);
    super::super::set_view(h.state(), 2);
    crate::panel_docking::show_panel(h.state_mut(), "symmetryRulers", Some(true)).unwrap();
    h.run_steps(8);
    h
}

fn doc(h: &PerspectiveHarness) -> &Document {
    &h.state().session.active().unwrap().doc
}

fn guides(h: &PerspectiveHarness) -> Vec<photocraft_geom::drawing::Outline> {
    let d = doc(h);
    d.drawing_rulers.iter().map(|r| r.projected_outline(&d.perspectives).unwrap()).collect()
}

#[test]
fn keyboard_setup_and_type_changes_keep_existing_rulers_linked_without_changing_their_recipes() {
    let mut h = harness(session());
    let original = doc(&h).drawing_rulers[0].geometry.clone();
    h.get_by_role_and_label(Role::Button, "Add perspective").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(5);
    assert_eq!(doc(&h).perspectives.setups.len(), 1);
    assert!(doc(&h).drawing_rulers[0].perspective.is_none(), "creation does not silently move an existing ruler");
    let setup = doc(&h).perspectives.setups[0].clone();
    h.get_by_role_and_label(Role::RadioButton, "Drawing").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(5);
    assert!(!doc(&h).perspectives.draw_axes, "changing the visible page does not change the drawing constraint");
    h.get_by_role_and_label(Role::ComboBox, "Perspective setup").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(3);
    h.key_press(egui::Key::ArrowDown);
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    let link = doc(&h).drawing_rulers[0].perspective.clone().expect("keyboard selection attaches the ruler");
    assert_eq!(doc(&h).drawing_rulers[0].geometry, original);
    let attached = guides(&h);
    h.get_by_role_and_label(Role::RadioButton, "Perspective").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::ComboBox, "Type").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(3);
    h.key_press(egui::Key::ArrowDown);
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    assert_eq!(doc(&h).perspectives.setups.len(), 1);
    assert_eq!(doc(&h).perspectives.setups[0].id, setup.id);
    assert_eq!(preset(&doc(&h).perspectives.setups[0].camera), Preset::ThreePoint);
    assert_ne!(guides(&h), attached, "the existing shape is reprojected live");
    assert_eq!(doc(&h).drawing_rulers[0].geometry, original);
    assert_eq!(doc(&h).drawing_rulers[0].perspective.as_ref(), Some(&link));
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(5);
    assert_eq!(guides(&h), attached);
    h.get_by_role_and_label(Role::CheckBox, "Draw perspective axes").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(4);
    assert!(doc(&h).perspectives.draw_axes);
    h.get_by_role_and_label(Role::RadioButton, "Drawing").click();
    h.run_steps(4);
    assert!(doc(&h).perspectives.draw_axes);
    h.get_by_role_and_label(Role::Button, "Draw along rulers").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(4);
    assert!(!doc(&h).perspectives.draw_axes);
    h.get_by_role_and_label(Role::ComboBox, "Type").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::ListBoxOption, "Circle").click();
    h.run_steps(5);
    assert_eq!(doc(&h).drawing_rulers[0].geometry.shape, Shape::Circle);
    assert_eq!(doc(&h).drawing_rulers[0].perspective.as_ref(), Some(&link), "retyping a shape keeps its working plane");
    let linked = doc(&h).drawing_rulers[0].clone();
    h.get_by_role_and_label(Role::ComboBox, "Perspective setup").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::ListBoxOption, "None").click();
    h.run_steps(5);
    let detached = &doc(&h).drawing_rulers[0];
    assert!(detached.perspective.is_none());
    assert_eq!(detached.name, linked.name);
    assert_eq!(detached.geometry.shape, linked.geometry.shape);
    assert!(detached.geometry.custom.is_empty(), "detaching preserves the editable circle recipe");
    assert_eq!(detached.constraint, linked.constraint);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(doc(&h).drawing_rulers[0], linked, "detachment is one reversible edit");
}

fn pointer(h: &mut PerspectiveHarness, at: egui::Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    h.run_steps(2);
}

#[test]
fn panel_adjust_and_cancel_refresh_canvas_handles_without_moving_over_the_canvas() {
    use egui_kittest::kittest::NodeT as _;

    let mut session = session();
    session.execute("perspective.set", json!({"preset":"twoPoint"})).unwrap();
    let mut h = harness(session);
    crate::tool_memory::select(h.state_mut(), crate::state::Tool::Brush);
    let button = h.get_by_role_and_label(Role::Button, "Adjust on canvas").rect().center();
    h.hover_at(button);
    h.run_steps(6);
    let before = doc(&h).perspectives.clone();
    let history = h.state().session.active().unwrap().history.past_len();
    assert!(h.query_all_by_label("Adjust perspective").next().is_none());
    h.get_by_role_and_label(Role::Button, "Adjust on canvas").click();
    h.run_steps(6);
    assert!(crate::canvas::perspective::editing(h.state()));
    assert!(
        h.query_all_by_label("Adjust perspective").any(|node| node.accesskit_node().role() == Role::GraphicsObject),
        "panel input refreshes the canvas tool's accessible object"
    );
    assert!(h.query_by_role_and_label(Role::GraphicsObject, "Perspective center").is_some(), "the camera handles appear without a canvas hover");
    h.get_by_role_and_label(Role::Button, "Cancel (Esc)").click();
    h.run_steps(6);
    assert!(!crate::canvas::perspective::editing(h.state()));
    assert!(h.query_all_by_label("Adjust perspective").next().is_none());
    assert!(h.query_by_role_and_label(Role::GraphicsObject, "Perspective center").is_none());
    assert_eq!(doc(&h).perspectives, before);
    assert_eq!(h.state().session.active().unwrap().history.past_len(), history);
}

#[test]
fn camera_fields_update_all_linked_guides_during_a_drag_and_cancel_a_typed_edit() {
    use egui_kittest::kittest::NodeT as _;

    let mut session = session();
    let setup = session.execute("perspective.set", json!({"preset":"twoPoint"})).unwrap();
    session.execute("perspective.attach", json!({"name":"Gear","plane":setup["plane"]})).unwrap();
    let hub = DrawingRuler { name: "Hub".into(), geometry: Geometry::preset(Shape::Circle, [150., 120.], 40.), ..Default::default() };
    session.execute("ruler.set", json!({"value":hub})).unwrap();
    session.execute("perspective.attach", json!({"name":"Hub","plane":setup["plane"]})).unwrap();
    let mut h = harness(session);
    let field_of_view = h.get_by_role_and_label(Role::SpinButton, "Field of view (°)").accesskit_node().numeric_value().unwrap();
    h.state_mut().run("image.imageSize", json!({"width":600,"height":480,"resample":"nearest"})).unwrap();
    h.run_steps(5);
    let resized_field_of_view = h.get_by_role_and_label(Role::SpinButton, "Field of view (°)").accesskit_node().numeric_value().unwrap();
    assert!((resized_field_of_view - field_of_view).abs() < 1e-8, "resizing the image preserves its camera's field of view");
    let original = doc(&h).perspectives.clone();
    let original_guides = guides(&h);
    let history = h.state().session.active().unwrap().history.past_len();
    let from = h.get_by_role_and_label(Role::SpinButton, "View turn (°)").rect().center();
    h.hover_at(from);
    h.run_steps(1);
    pointer(&mut h, from, true);
    let mut previous = original_guides.clone();
    let mut to = from;
    for distance in [8., 16., 24.] {
        to = from + egui::vec2(distance, 0.);
        h.hover_at(to);
        h.run_steps(3);
        assert!(h.ctx.input(|i| i.pointer.primary_down()));
        let next = guides(&h);
        for (before, after) in previous.iter().zip(&next) {
            assert_ne!(before, after, "each linked guide moves before release");
        }
        assert_eq!(h.state().session.active().unwrap().history.past_len(), history + 1);
        previous = next;
    }
    pointer(&mut h, to, false);
    assert_eq!(guides(&h), previous);
    assert_eq!(h.state().session.active().unwrap().history.past_len(), history + 1);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(4);
    assert_eq!(doc(&h).perspectives, original);
    assert_eq!(guides(&h), original_guides);

    let at = h.get_by_role_and_label(Role::SpinButton, "Field of view (°)").rect().center();
    h.hover_at(at);
    h.run_steps(1);
    pointer(&mut h, at, true);
    pointer(&mut h, at, false);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.event(egui::Event::Text("75".into()));
    h.run_steps(4);
    assert_ne!(guides(&h), original_guides, "a typed field of view updates before Enter");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert_eq!(doc(&h).perspectives, original, "Escape restores the camera exactly, including the derived focal length");
    assert_eq!(guides(&h), original_guides);
}
