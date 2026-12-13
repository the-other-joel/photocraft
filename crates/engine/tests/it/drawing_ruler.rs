//! Drawing rulers through the same commands used by the editor and automation.
use photocraft_engine::{Session, drawing_cmds};
use serde_json::json;
fn session() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width":128,"height":80,"background":"white"})).unwrap();
    s.execute("layer.new.layer", json!({"name":"Ink"})).unwrap();
    s
}
fn line(s: &mut Session) {
    s.execute("ruler.set", json!({"value":{"name":"Line","geometry":{"center":[30,40],"width":40}}})).unwrap();
}
fn alpha(s: &Session, x: i32, y: i32) -> f32 {
    let st = s.active().unwrap();
    st.doc.layer(st.active_layer.unwrap()).unwrap().surface().unwrap().rgba(x, y)[3]
}
#[test]
fn brush_pencil_eraser_and_bypass() {
    let mut s = session();
    line(&mut s);
    let mut params = json!({"points":[[20,23],[40,60]],"size":5,"hardness":1.0,"color":"#000000"});
    for cmd in ["paint.stroke", "paint.pencil"] {
        s.execute(cmd, params.clone()).unwrap();
        assert!(alpha(&s, 20, 40) > 0.5 && alpha(&s, 39, 40) > 0.5);
        assert!(alpha(&s, 20, 23) < 0.01);
        params["erase"] = json!(true);
        s.execute(cmd, params.clone()).unwrap();
        assert!(alpha(&s, 25, 40) < 0.1);
        params["erase"] = json!(false);
        assert!(s.undo() && s.undo());
    }
    params["drawingRuler"] = json!(false);
    s.execute("paint.stroke", params).unwrap();
    assert!(alpha(&s, 20, 23) > 0.5 && alpha(&s, 20, 40) < 0.01);
}
#[test]
fn owner_scope_move_and_round_trip() {
    let mut s = session();
    let id = s.active().unwrap().active_layer.unwrap();
    let group = s.execute("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap();
    line(&mut s);
    s.execute(
        "ruler.set",
        json!({"name":"Line","value":{"owner":group,"pivot":[15,5],"constraint":{"parallel":true},
        "preset":{"recipe":{"user":"Ribs"},"size":40},"geometry":{"modifiers":[{"kind":"twist","amount":45.0}]}}}),
    )
    .unwrap();
    let st = s.active().unwrap();
    assert!(drawing_cmds::start_for_layer(st, Some(id), [20., 40.]).is_some());
    assert!(drawing_cmds::start_for_layer(st, None, [20., 40.]).is_none());
    s.execute("layer.translate", json!({"layer":group,"dx":10,"dy":-5})).unwrap();
    let doc = &s.active().unwrap().doc;
    let r = &doc.drawing_rulers[0];
    assert!(r.preset.is_some());
    assert_eq!(r.geometry.center, [40., 35.]);
    assert_eq!(r.pivot, Some([25., 0.]));
    let bytes = photocraft_format::save_to_bytes(doc, &Default::default()).unwrap();
    let back = photocraft_format::load_from_bytes(&bytes).unwrap();
    let mut expected = r.clone();
    expected.owner = back.drawing_rulers[0].owner;
    assert!(back.layer(expected.owner.unwrap()).unwrap().is_group());
    assert_eq!(back.drawing_rulers, [expected]);
    assert!(s.undo());
    assert_eq!(s.active().unwrap().doc.drawing_rulers[0].geometry.center, [30., 40.]);
}
#[test]
fn nearest_hidden_locked_and_reflected() {
    let mut s = session();
    line(&mut s);
    s.execute("ruler.set", json!({"name":"Line","value":{"constraint":{"distance":10},"locked":true}})).unwrap();
    assert!(s.execute("ruler.remove", json!({"name":"Line"})).is_err());
    assert!(s.execute("ruler.set", json!({"name":"Line","value":{"geometry":{"width":80}}})).is_err());
    let id = s.active().unwrap().active_layer.unwrap();
    s.execute("paint.setSymmetry", json!({"mode":"vertical","center":[64,40],"history":true,"owner":id.0})).unwrap();
    let st = s.active().unwrap();
    assert_eq!(drawing_cmds::reflected(st).len(), 1);
    assert!(drawing_cmds::start(st, [90., 18.]).is_none());
    let mut t = drawing_cmds::start(st, [90., 42.]).unwrap();
    assert_eq!(t.project([95., 65.]), [95., 40.]);
    s.execute("ruler.set", json!({"name":"Line","value":{"visible":false}})).unwrap();
    s.execute("ruler.set", json!({"value":{"name":"Two","geometry":{"center":[30,46],"width":40}}})).unwrap();
    let st = s.active().unwrap();
    assert_eq!(drawing_cmds::guides(st).len(), 1);
    assert_eq!(drawing_cmds::start_with_ruler(st, [25., 41.]).unwrap().0.name, "Line");
    assert_eq!(drawing_cmds::start_with_ruler(st, [25., 43.]).unwrap().0.name, "Two");
}
#[test]
fn editable_bezier_round_trip_and_undo() {
    let mut s = session();
    s.execute(
        "path.set",
        json!({"name":"work","path":{"subpaths":[{"closed":false,"knots":[{"anchor":[16,16],"out":[48,48]},{"anchor":[80,48],"in":[64,16]}]}]}}),
    )
    .unwrap();
    s.execute("ruler.fromPath", json!({"name":"Curve","path":"work"})).unwrap();
    assert!(s.execute("ruler.toSelection", json!({"name":"Curve"})).is_err());
    assert!(s.execute("ruler.toPath", json!({"name":"Curve","target":"work"})).is_err());
    s.execute("ruler.toPath", json!({"name":"Curve","target":"Saved"})).unwrap();
    let doc = &s.active().unwrap().doc;
    assert_eq!(doc.paths[0].path.subpaths, doc.work_path.as_ref().unwrap().subpaths);
    s.execute("ruler.toSymmetry", json!({"name":"Curve"})).unwrap();
    let st = s.active().unwrap();
    assert!(!st.doc.drawing_rulers[0].enabled && st.symmetry.is_some());
    assert!(s.undo());
    let st = s.active().unwrap();
    assert!(st.doc.drawing_rulers[0].enabled && st.symmetry.is_none());
    assert_eq!(st.doc.paths.len(), 1);
}
#[test]
fn presets_selection_and_validation() {
    let mut s = session();
    let shapes = s.execute("ruler.list", json!({})).unwrap()["shapes"].clone();
    for shape in shapes.as_array().unwrap() {
        s.execute("ruler.set", json!({"value":{"name":shape,"geometry":{"shape":shape}}})).unwrap();
    }
    let prev = s.active().unwrap().doc.drawing_rulers.clone();
    for bad in [json!({"geometry":{"width":0}}), json!({"owner":9999}), json!({"constraint":{"strength":1.01}}), json!({"geometry":{"shap":"star"}})] {
        assert!(s.execute("ruler.set", json!({"name":"gear","value":bad})).is_err());
    }
    assert_eq!(s.active().unwrap().doc.drawing_rulers, prev);
    s.execute("ruler.toSelection", json!({"name":"gear"})).unwrap();
    assert!(s.active().unwrap().doc.selection.is_some());
    assert!(s.undo());
    assert!(s.active().unwrap().doc.selection.is_none());
}

#[test]
fn snapped_dab_follows_the_child_and_folder_mirrors_then_undo() {
    let mut s = session();
    let id = s.active().unwrap().active_layer.unwrap();
    let group = s.execute("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.select", json!({"layer":id.0})).unwrap();
    s.execute("paint.setSymmetry", json!({"mode":"vertical","center":[64,40],"history":true,"owner":group,"scope":"folder"})).unwrap();
    s.execute("paint.setSymmetry", json!({"mode":"vertical","center":[30,40],"history":true,"owner":id.0,"scope":"layer","add":true})).unwrap();
    s.execute("ruler.set", json!({"value":{"name":"Guide","owner":id.0,"geometry":{"center":[15,40],"width":10},"constraint":{"distance":8}}})).unwrap();
    let st = s.active().unwrap();
    assert_eq!(drawing_cmds::reflected(st).len(), 3);
    for x in [15, 45, 83, 113] {
        s.execute("paint.stroke", json!({"points":[[x,34]],"size":4,"hardness":1.0})).unwrap();
        for other in [15, 45, 83, 113] {
            assert!(alpha(&s, other, 40) > 0.5 && alpha(&s, other, 34) < 0.01, "from {x} to {other}");
        }
        assert!(s.undo());
        assert!(alpha(&s, x, 40) < 0.01);
    }
    s.execute("layer.delete", json!({"layer":group})).unwrap();
    assert!(s.active().unwrap().doc.drawing_rulers.is_empty());
    assert!(s.undo());
    assert_eq!(s.active().unwrap().doc.drawing_rulers[0].owner, Some(id));
}
#[test]
fn canvas_resize_keeps_a_circular_guide_aligned_under_nonuniform_scaling() {
    let mut s = session();
    s.execute("ruler.set", json!({"value":{"name":"Guide","geometry":{"shape":"circle","center":[30,25],"width":20,"height":20}}})).unwrap();
    let before = s.active().unwrap().doc.drawing_rulers[0].outline().unwrap().points;
    s.execute("image.imageSize", json!({"width":256,"height":40,"resample":"nearest"})).unwrap();
    let after = s.active().unwrap().doc.drawing_rulers[0].outline().unwrap().points;
    assert_eq!(before.len(), after.len());
    for (p, q) in before.iter().zip(after) {
        assert!((q[0] - 2. * p[0]).hypot(q[1] - 0.5 * p[1]) < 1e-6);
    }
}

#[test]
fn changing_type_preserves_the_guide_and_undo_restores_the_original_arc() {
    let mut s = session();
    let id = s.active().unwrap().active_layer.unwrap();
    s.execute(
        "ruler.set",
        json!({"value":{"name":"Canopy","owner":id.0,"pivot":[38,28],
        "geometry":{"shape":"arc","center":[40,32],"width":60,"height":30,"rotation":35,"sweep":210,
                    "modifiers":[{"kind":"twist","amount":25}]},
        "constraint":{"parallel":true,"strength":0.7}}}),
    )
    .unwrap();
    let before = s.active().unwrap().doc.drawing_rulers[0].clone();
    let set_type = |s: &mut Session, shape: &str| {
        s.execute("ruler.set", json!({"name":"Canopy","value":{"geometry":{"shape":shape}}})).unwrap();
        let rulers = &s.active().unwrap().doc.drawing_rulers;
        assert_eq!(rulers.len(), 1);
        rulers[0].clone()
    };
    let star = set_type(&mut s, "star");
    assert_eq!(star.name, before.name);
    assert_eq!(star.owner, before.owner);
    assert_eq!(star.constraint, before.constraint);
    assert_eq!(star.pivot, before.pivot);
    assert_eq!(star.geometry.center, before.geometry.center);
    assert_eq!(star.geometry.width, before.geometry.width);
    assert_eq!(star.geometry.height, before.geometry.height);
    assert_eq!(star.geometry.rotation, before.geometry.rotation);
    assert_eq!(star.geometry.modifiers, before.geometry.modifiers);
    assert!(star.geometry.closed);
    assert_ne!(star.outline().unwrap(), before.outline().unwrap());
    assert!(s.undo());
    assert_eq!(s.active().unwrap().doc.drawing_rulers, [before]);
    assert!(s.redo());
    let gear = set_type(&mut s, "gear");
    assert_ne!(star.outline().unwrap(), gear.outline().unwrap());
    assert_eq!(star.outline().unwrap(), set_type(&mut s, "star").outline().unwrap());
    let rounded = set_type(&mut s, "roundedRectangle");
    assert_ne!(rounded.outline().unwrap(), set_type(&mut s, "rectangle").outline().unwrap());
}
