use super::{PhotocraftApp, Tool, begin_edit, editing};
use crate::canvas::{ToolEvent, display_doc, paint_tool::stroking, testing, tool_event};
use egui::{Key, Modifiers};
use serde_json::{Value, json};

const M: Modifiers = Modifiers::NONE;

fn setup(tool: Tool, shape: &str) -> Box<PhotocraftApp> {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
    testing::still_clock(&mut app);
    app.run("file.new", json!({"width": 200, "height": 120, "background":"transparent"})).unwrap();
    app.run("tools.setBrush", json!({"brush":{"size":6,"hardness":1.0,"smoothing":{"amount":0.7}}})).unwrap();
    app.ui.tool = tool;
    app.run("ruler.set", json!({"value":{"name":"Outline","geometry":{"shape":shape,"width":100,"height":60,"center":[100,60]}}})).unwrap();
    app
}

fn last_stroke(app: &PhotocraftApp) -> &Value {
    &app.session.journal.iter().rev().find(|(id, _)| matches!(id.as_str(), "paint.stroke" | "paint.pencil")).unwrap().1
}

#[test]
fn sparse_drag_preserves_corners_pressure_pose_and_live_pixels() {
    let mut app = setup(Tool::Brush, "rectangle");
    let before = app.session.active().unwrap().history.past_len();
    app.stylus.feed.set(Some(crate::stylus::PenSample { pressure: 0.25, tilt_x: 25., ..Default::default() }));
    tool_event(&mut app, ToolEvent::Down { x: 104., y: 26., pressure: 0.25 }, M);
    tool_event(&mut app, ToolEvent::Move { x: 151., y: 67., pressure: 0.75 }, M);
    let points = &stroking(&app).unwrap().points;
    assert_eq!(points.first().unwrap()[1], 30.);
    assert!(points.iter().any(|p| p[0] == 150. && p[1] == 30. && (0.25..0.75).contains(&p[2])), "{points:?}");
    let (live, key) = display_doc(&mut app, 0);
    assert_ne!(key, 0);
    tool_event(&mut app, ToolEvent::Up { x: 151., y: 67. }, M);
    let params = last_stroke(&app);
    assert_eq!(params["drawingRuler"], false);
    assert_eq!(params["smoothing"], false);
    let points = params["points"].as_array().unwrap();
    assert_eq!(points[0][2], 0.25);
    assert_eq!(points[0][3], 25.);
    let corner = points.iter().find(|p| p[0] == 150. && p[1] == 30.).unwrap();
    assert!((0.0..25.0).contains(&corner[3].as_f64().unwrap()));
    assert_eq!(points.last().unwrap()[2], 0.75);
    let st = app.session.active().unwrap();
    assert_eq!(st.history.past_len(), before + 1);
    let a = live.layers[0].surface().unwrap();
    let b = st.doc.layers[0].surface().unwrap();
    assert!(a.rgba(150, 48)[3] > 0.);
    assert_eq!(a.rgba(124, 47)[3], 0.);
    assert!((0..120).all(|y| (0..200).all(|x| a.rgba(x, y) == b.rgba(x, y))));
    app.run("edit.undo", json!({})).unwrap();
    let doc = &app.session.active().unwrap().doc;
    assert_eq!(doc.layers[0].surface().unwrap().rgba(150, 48)[3], 0.);
    assert_eq!(doc.drawing_rulers.len(), 1);
}

#[test]
fn pencil_and_eraser_hold_the_first_track_across_a_closer_guide() {
    for tool in [Tool::Pencil, Tool::Eraser] {
        let mut app = setup(tool, "line");
        app.run("ruler.set", json!({"value":{"name":"Second","geometry":{"center":[100,86],"width":120}}})).unwrap();
        testing::press(&mut app, [68., 64.], M);
        testing::move_to(&mut app, [112., 85.], M);
        let stroke = stroking(&app).unwrap();
        assert!(stroke.drawing.is_some());
        assert!(stroke.points.iter().all(|p| (p[1] - 60.).abs() <= 0.5), "{:?}", stroke.points);
        testing::release(&mut app, [138., 87.], M);
        let params = last_stroke(&app);
        let points = params["points"].as_array().unwrap();
        let end = points.last().unwrap();
        assert!((end[1].as_f64().unwrap() - 60.).abs() <= 0.5, "{params}");
        assert!((end[0].as_f64().unwrap() - 138.).abs() <= 1.0);
        assert_eq!(params["drawingRuler"], false);
    }
}

#[test]
fn shift_and_distance_are_decided_only_on_press() {
    let mut app = setup(Tool::Brush, "line");
    app.run("ruler.set", json!({"name":"Outline","value":{"constraint":{"distance":12}}})).unwrap();
    testing::press(&mut app, [60., 90.], M);
    testing::move_to(&mut app, [110., 66.], M);
    assert!(stroking(&app).unwrap().drawing.is_none());
    testing::release(&mut app, [120., 66.], M);
    let params = last_stroke(&app);
    assert_eq!(params["drawingRuler"], false);
    assert!(params.get("smoothing").is_none());
    testing::press(&mut app, [130., 68.], Modifiers::SHIFT);
    let stroke = stroking(&app).unwrap();
    assert!(stroke.drawing.is_none() && stroke.line);
    testing::release(&mut app, [130., 68.], Modifiers::SHIFT);
    assert_eq!(last_stroke(&app)["points"].as_array().unwrap().len(), 2);
}

#[test]
fn adjust_is_one_undoable_command_and_escape_discards_the_draft() {
    let mut app = setup(Tool::Brush, "line");
    testing::shown(&mut app);
    let before = app.session.active().unwrap().history.past_len();
    begin_edit(&mut app, "Outline").unwrap();
    testing::press(&mut app, [100., 60.], M);
    testing::move_to(&mut app, [116., 72.], M);
    testing::release(&mut app, [116., 72.], M);
    assert!(editing(&app));
    assert!(stroking(&app).is_none());
    assert_eq!(app.session.active().unwrap().history.past_len(), before);
    testing::key(&mut app, Key::ArrowRight, M);
    testing::key(&mut app, Key::Enter, M);
    assert!(!editing(&app));
    let st = app.session.active().unwrap();
    assert_eq!(st.history.past_len(), before + 1);
    let ruler = st.doc.drawing_rulers[0].clone();
    let [x, y] = ruler.geometry.center;
    assert!((x - 117.).abs() < 0.1 && (y - 72.).abs() < 0.1, "{x},{y}");
    begin_edit(&mut app, "Outline").unwrap();
    testing::press(&mut app, [x + 50., y], M);
    testing::release(&mut app, [x + 70., y], M);
    assert!(app.canvas_tools.drawing.as_ref().unwrap().draft.geometry.width > 130.);
    testing::key(&mut app, Key::Escape, M);
    assert!(!editing(&app));
    assert_eq!(app.session.active().unwrap().doc.drawing_rulers[0], ruler);
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(app.session.active().unwrap().doc.drawing_rulers[0].geometry.center, [100., 60.]);
}
