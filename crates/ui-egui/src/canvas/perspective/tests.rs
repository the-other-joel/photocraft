use super::{PhotocraftApp, Tool, begin_edit, editing, preview_state};
use crate::canvas::{drawing, paint_tool::stroking, testing};
use egui::{Key, Modifiers};
use serde_json::json;

const M: Modifiers = Modifiers::NONE;

fn setup() -> Box<PhotocraftApp> {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
    testing::still_clock(&mut app);
    app.run("file.new", json!({"width":200,"height":120,"background":"transparent"})).unwrap();
    app.run("perspective.set", json!({"preset":"twoPoint"})).unwrap();
    app.run("ruler.set", json!({"value":{"name":"Gear","geometry":{"shape":"gear","width":60,"height":60,"center":[100,60]}}})).unwrap();
    app.run("ruler.set", json!({"value":{"name":"Hub","geometry":{"shape":"circle","width":18,"center":[100,60]}}})).unwrap();
    app.ui.tool = Tool::Brush;
    testing::shown(&mut app);
    app
}

#[test]
fn camera_drag_previews_all_links_then_commits_once_or_cancels() {
    let mut app = setup();
    let original = app.session.active().unwrap().doc.clone();
    let before = app.session.active().unwrap().history.past_len();
    begin_edit(&mut app).unwrap();
    testing::press(&mut app, [100., 60.], M);
    testing::move_to(&mut app, [116., 69.], M);
    let preview = preview_state(&app).unwrap();
    assert!(stroking(&app).is_none());
    for ruler in &original.drawing_rulers {
        assert_ne!(ruler.projected_outline(&preview).unwrap(), ruler.projected_outline(&original.perspectives).unwrap());
    }
    assert_eq!(app.session.active().unwrap().doc.perspectives, original.perspectives);
    assert_eq!(app.session.active().unwrap().history.past_len(), before);
    testing::release(&mut app, [116., 69.], M);
    testing::key(&mut app, Key::ArrowRight, M);
    testing::key(&mut app, Key::Enter, M);
    assert!(!editing(&app));
    let st = app.session.active().unwrap();
    assert_eq!(st.history.past_len(), before + 1);
    assert_ne!(st.doc.perspectives, original.perspectives);
    assert_eq!(st.doc.drawing_rulers, original.drawing_rulers);
    let applied = st.doc.perspectives.clone();
    begin_edit(&mut app).unwrap();
    testing::key(&mut app, Key::ArrowDown, M);
    testing::key(&mut app, Key::Escape, M);
    assert!(!editing(&app));
    assert_eq!(app.session.active().unwrap().doc.perspectives, applied);
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(app.session.active().unwrap().doc.perspectives, original.perspectives);
}

#[test]
fn linked_shape_canvas_move_stays_on_plane_and_preserves_shared_camera() {
    let mut app = setup();
    let original = app.session.active().unwrap().doc.clone();
    let ruler = &original.drawing_rulers[0];
    let projection = ruler.projection(&original.perspectives).unwrap().unwrap();
    let from = projection.project(ruler.geometry.center).unwrap();
    let to = [from[0] + 13., from[1] + 9.];
    drawing::begin_edit(&mut app, "Gear").unwrap();
    testing::press(&mut app, from, M);
    testing::release(&mut app, to, M);
    testing::key(&mut app, Key::Enter, M);
    let doc = &app.session.active().unwrap().doc;
    assert_eq!(doc.perspectives, original.perspectives);
    assert_eq!(doc.drawing_rulers[1], original.drawing_rulers[1]);
    let moved = &doc.drawing_rulers[0];
    let center = moved.projection(&doc.perspectives).unwrap().unwrap().project(moved.geometry.center).unwrap();
    assert!((center[0] - to[0]).hypot(center[1] - to[1]) < 0.1, "{center:?}, {to:?}");
    assert_eq!(moved.geometry.width, ruler.geometry.width);
    assert_eq!(moved.perspective, ruler.perspective);
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(app.session.active().unwrap().doc.drawing_rulers, original.drawing_rulers);
}

#[test]
fn perspective_axis_stroke_locks_direction_even_without_shape_guides() {
    let mut app = setup();
    app.run("ruler.remove", json!({"name":"Gear"})).unwrap();
    app.run("ruler.remove", json!({"name":"Hub"})).unwrap();
    app.run("perspective.set", json!({"id":1,"preset":"onePoint"})).unwrap();
    app.run("perspective.settings", json!({"value":{"drawAxes":true}})).unwrap();
    testing::press(&mut app, [45., 88.], M);
    testing::move_to(&mut app, [63., 89.], M);
    testing::move_to(&mut app, [95., 70.], M);
    let stroke = stroking(&app).unwrap();
    assert!(stroke.drawing.is_some());
    assert!(stroke.points.iter().all(|p| (p[1] - 88.).abs() < 0.1), "{:?}", stroke.points);
    testing::release(&mut app, [120., 64.], M);
    let params = &app.session.journal.iter().rev().find(|(id, _)| id == "paint.stroke").unwrap().1;
    assert_eq!(params["drawingRuler"], false);
    assert_eq!(params["smoothing"], false);
    // Partial strength must be applied once. Applying the same constraint
    // again in the commit command would move the final pixels off the preview.
    app.run("perspective.settings", json!({"value":{"strength":0.4}})).unwrap();
    testing::press(&mut app, [45., 50.], M);
    testing::move_to(&mut app, [65., 51.], M);
    testing::move_to(&mut app, [96., 67.], M);
    let (live, _) = crate::canvas::display_doc(&mut app, 0);
    testing::release(&mut app, [96., 67.], M);
    let a = live.layers[0].surface().unwrap();
    let b = app.session.active().unwrap().doc.layers[0].surface().unwrap();
    assert!((0..120).all(|y| (0..200).all(|x| a.rgba(x, y) == b.rgba(x, y))), "the committed stroke must match its live preview");
}

#[test]
fn a_wobbly_start_can_recover_and_a_fixed_axis_ignores_the_first_move() {
    let mut app = setup();
    app.run("perspective.set", json!({"id":1,"preset":"onePoint"})).unwrap();
    app.run("perspective.settings", json!({"value":{"drawAxes":true}})).unwrap();
    let wobble = 3. / f64::from(app.point_zoom());
    testing::press(&mut app, [45., 88.], M);
    testing::move_to(&mut app, [45., 88. + wobble], M);
    assert!(stroking(&app).unwrap().drawing.as_ref().unwrap().track.aiming());
    testing::move_to(&mut app, [80., 88.], M);
    testing::move_to(&mut app, [95., 63.], M);
    let stroke = stroking(&app).unwrap();
    assert!(stroke.points.last().unwrap()[0] > 90.);
    assert!(stroke.points.iter().all(|p| (p[1] - 88.).abs() < 0.1));
    testing::release(&mut app, [95., 63.], M);
    app.run("perspective.settings", json!({"value":{"axis":"y"}})).unwrap();
    testing::press(&mut app, [45., 88.], M);
    testing::move_to(&mut app, [80., 88.], M);
    testing::move_to(&mut app, [110., 69.], M);
    let stroke = stroking(&app).unwrap();
    assert!(stroke.points.last().unwrap()[1] < 75.);
    assert!(stroke.points.iter().all(|p| (p[0] - 45.).abs() < 0.1));
    testing::release(&mut app, [110., 69.], M);
}

#[test]
fn all_grids_and_camera_controls_leave_working_plane_and_paint_untouched() {
    use super::{Handle, handles};
    let mut app = setup();
    let view = testing::view(&app).unwrap();
    let original = app.session.active().unwrap().doc.perspectives.clone();
    app.run("perspective.settings", json!({"value":{"allGrids":true}})).unwrap();
    let state = app.session.active().unwrap().doc.perspectives.clone();
    assert_eq!(state.active_plane, original.active_plane);
    assert!(super::grid(&state, &view).len() > super::grid(&original, &view).len());
    let setup = &state.setups[0];
    let controls = handles::controls(setup, &view);
    assert_eq!(controls.iter().filter(|h| matches!(h.0, Handle::Convergence(..))).count(), 3);
    for (handle, p, _) in controls {
        let delta = match handle {
            Handle::Horizon => [0., 10.],
            Handle::Convergence(0, _) => [12., 0.],
            _ => continue,
        };
        begin_edit(&mut app).unwrap();
        testing::press(&mut app, [p.x, p.y], M);
        testing::release(&mut app, [p.x + delta[0], p.y + delta[1]], M);
        let changed = preview_state(&app).unwrap().setups[0].camera;
        assert_eq!(changed.center, setup.camera.center);
        if matches!(handle, Handle::Horizon) {
            assert_ne!(changed.pitch, setup.camera.pitch)
        } else {
            assert_ne!(changed.yaw, setup.camera.yaw)
        }
        testing::key(&mut app, Key::Escape, M);
        assert_eq!(app.session.active().unwrap().doc.perspectives, state);
    }
    assert!(!app.session.journal.iter().any(|(id, _)| id == "paint.stroke"));
}

#[test]
fn canvas_bar_shows_hover_guides_and_switches_axis_without_changing_planes() {
    use crate::guide_cursor_tests::{harness, hover, screen};
    use egui::{Pos2, Shape, Vec2};

    // Inspect actual, long strokes passing through the brush. A static grid
    // elsewhere in the same direction is insufficient.
    fn passes(shape: &Shape, at: Pos2, direction: Vec2) -> bool {
        let aligned = |a: Pos2, b: Pos2| {
            let d = (b - a).normalized();
            (a - at).dot(b - at) < 0. && a.distance(b) > 150. && d.dot(direction).abs() > 0.9999 && (a - at).dot(d.rot90()).abs() < 1.5
        };
        match shape {
            Shape::Vec(shapes) => shapes.iter().any(|s| passes(s, at, direction)),
            Shape::PaintChunk(chunk) => chunk.iter().any(|s| passes(&s.shape, at, direction)),
            Shape::Path(path) if path.points.len() == 2 => aligned(path.points[0], path.points[1]),
            Shape::LineSegment { points, .. } => aligned(points[0], points[1]),
            _ => false,
        }
    }
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_doc::perspective::AxisChoice;
    let mut h = harness(Tool::Brush);
    h.state_mut().ui.panels.context_task_bar = true;
    h.state_mut().run("perspective.set", json!({"preset":"threePoint"})).unwrap();
    h.run_steps(5);
    let before = h.state().session.active().unwrap().doc.perspectives.active_plane;
    h.get_by_role_and_label(Role::Button, "Draw axes").click();
    h.run_steps(5);
    hover(&mut h, 125., 185., M);
    let view = testing::view(h.state()).unwrap();
    let axes = photocraft_engine::drawing_cmds::perspective_axes(&h.state().session.active().unwrap().doc.perspectives).unwrap();
    let at = screen(&h, 125., 185.);
    for axis in axes {
        let [x, y] = axis.direction([125., 185.]).unwrap();
        let d = view.map_vec(super::Vec2::new(x, y)).normalized();
        assert!(h.output().shapes.iter().any(|s| passes(&s.shape, at, d)), "missing preview for {axis:?}");
    }
    h.get_by_role_and_label(Role::RadioButton, "Z").click();
    h.run_steps(4);
    let state = &h.state().session.active().unwrap().doc.perspectives;
    assert_eq!(state.axis, AxisChoice::Z);
    assert_eq!(state.active_plane, before);
    h.get_by_role_and_label(Role::Button, "Edit view").click();
    h.run_steps(4);
    assert!(editing(h.state()));
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(4);
    assert!(!editing(h.state()));
}
