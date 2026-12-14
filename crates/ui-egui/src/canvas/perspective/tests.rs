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
