//! Shared perspective is editable through the same commands as the panels.
use photocraft_engine::Session;
use serde_json::json;

fn session() -> Session {
    let mut session = Session::new();
    session.execute("file.new", json!({"width":640,"height":480,"background":"white"})).unwrap();
    session.execute("layer.new.layer", json!({"name":"Ink"})).unwrap();
    session
}

fn setup(session: &mut Session) -> (u64, u64) {
    let created = session.execute("perspective.set", json!({"preset":"twoPoint"})).unwrap();
    (created["id"].as_u64().unwrap(), created["plane"].as_u64().unwrap())
}

fn outlines(session: &Session) -> Vec<photocraft_geom::drawing::Outline> {
    let doc = &session.active().unwrap().doc;
    doc.drawing_rulers.iter().map(|r| r.projected_outline(&doc.perspectives).unwrap()).collect()
}

#[test]
fn shared_camera_changes_all_children_without_replacing_their_recipes_and_undo_restores_them() {
    let mut session = session();
    let (camera, plane) = setup(&mut session);
    for (name, shape, width) in [("Gear", "gear", 170.), ("Hub", "circle", 60.)] {
        session.execute("ruler.set", json!({"value":{"name":name,"geometry":{"shape":shape,"width":width,"height":width}}})).unwrap();
    }
    let recipes = session.active().unwrap().doc.drawing_rulers.clone();
    assert!(recipes.iter().all(|r| r.perspective.as_ref().unwrap().plane == plane));
    let before = outlines(&session);
    session.execute("perspective.set", json!({"id":camera,"value":{"camera":{"yaw":55.,"pitch":18.}}})).unwrap();
    let after = outlines(&session);
    assert!(before.iter().zip(&after).all(|(a, b)| a != b));
    assert_eq!(session.active().unwrap().doc.drawing_rulers, recipes, "camera edits leave every source recipe and link intact");
    assert!(session.undo());
    assert_eq!(outlines(&session), before);
    assert!(session.redo());
    assert_eq!(outlines(&session), after);

    session.execute("perspective.set", json!({"id":camera,"value":{"name":"Machine view"}})).unwrap();
    session.execute("perspective.plane.set", json!({"id":plane,"value":{"name":"Gear face"}})).unwrap();
    assert_eq!(outlines(&session), after, "renaming a setup or plane cannot break identity-based links");
    session.execute("perspective.set", json!({"id":camera,"preset":"threePoint"})).unwrap();
    assert_eq!(session.active().unwrap().doc.drawing_rulers, recipes);
    assert_ne!(outlines(&session), after);
}

#[test]
fn new_ground_and_side_rulers_can_start_when_the_canvas_center_is_on_the_horizon() {
    let mut session = session();
    session.execute("perspective.set", json!({"preset":"onePoint"})).unwrap();
    let planes = session.active().unwrap().doc.perspectives.planes.clone();
    for plane in planes.iter().filter(|p| p.name != "Front") {
        session.execute("perspective.settings", json!({"value":{"activePlane":plane.id}})).unwrap();
        session.execute("ruler.set", json!({"value":{"name":plane.name,"geometry":{"shape":"gear","width":150.,"height":150.}}})).unwrap();
        let doc = &session.active().unwrap().doc;
        let ruler = doc.drawing_rulers.last().unwrap();
        assert_eq!(ruler.perspective.as_ref().unwrap().plane, plane.id);
        assert_eq!(ruler.geometry.center, [320., 240.], "automatic placement does not replace the source recipe");
        let projection = ruler.projection(&doc.perspectives).unwrap().unwrap();
        let projected = projection.project(ruler.geometry.center).unwrap();
        let camera = &doc.perspectives.setup(plane.setup).unwrap().camera;
        let origin = camera.project(plane.pose.origin).unwrap();
        assert!((projected[0] - origin[0]).hypot(projected[1] - origin[1]) < 1e-6);
        assert!(ruler.projected_outline(&doc.perspectives).is_ok());
    }
}

#[test]
fn owned_ruler_movement_exports_and_native_save_use_the_projected_geometry() {
    let mut session = session();
    let (camera, plane) = setup(&mut session);
    session.execute("perspective.settings", json!({"value":{"axis":"z","allGrids":true}})).unwrap();
    let owner = session.active().unwrap().active_layer.unwrap();
    for (name, attached) in [("Owned", Some(owner.0)), ("Independent", None)] {
        session.execute("ruler.set", json!({"value":{"name":name,"owner":attached,"geometry":{"shape":"gear","width":150.,"height":150.}}})).unwrap();
    }
    let before = outlines(&session);
    let cameras = session.active().unwrap().doc.perspectives.clone();
    session.execute("layer.translate", json!({"layer":owner.0,"dx":25,"dy":-15})).unwrap();
    let moved = outlines(&session);
    for (a, b) in before[0].points.iter().zip(&moved[0].points) {
        assert!((b[0] - a[0] - 25.).abs() < 1e-6 && (b[1] - a[1] + 15.).abs() < 1e-6);
    }
    assert_eq!(before[1], moved[1], "another ruler on the shared plane must stay put");
    assert_eq!(session.active().unwrap().doc.perspectives, cameras);
    session.execute("ruler.set", json!({"name":"Owned","value":{"geometry":{"shape":"star"}}})).unwrap();
    assert_eq!(session.active().unwrap().doc.drawing_rulers[0].perspective.as_ref().unwrap().plane, plane);
    session.execute("ruler.toPath", json!({"name":"Owned","target":"Projected"})).unwrap();
    let doc = &session.active().unwrap().doc;
    let outline = doc.drawing_rulers[0].projected_outline(&doc.perspectives).unwrap();
    let knots = &doc.paths.iter().find(|p| p.name == "Projected").unwrap().path.subpaths[0].knots;
    assert_eq!(outline.points.len(), knots.len());
    for (point, knot) in outline.points.iter().zip(knots) {
        assert!((point[0] - knot.anchor.x).abs() < 1e-6 && (point[1] - knot.anchor.y).abs() < 1e-6);
    }
    let bytes = photocraft_format::save_to_bytes(doc, &Default::default()).unwrap();
    let loaded = photocraft_format::load_from_bytes(&bytes).unwrap();
    assert_eq!(loaded.perspectives, doc.perspectives);
    assert_eq!(loaded.perspectives.active_setup, Some(camera));
    assert_eq!(loaded.drawing_rulers[0].perspective, doc.drawing_rulers[0].perspective);
    assert!(loaded.layer(loaded.drawing_rulers[0].owner.unwrap()).is_some());
    assert_eq!(loaded.drawing_rulers[0].projected_outline(&loaded.perspectives).unwrap(), outline);
}

#[test]
fn linked_surfaces_cannot_be_deleted_and_bad_view_changes_are_atomic() {
    let mut session = session();
    let (camera, plane) = setup(&mut session);
    session.execute("ruler.set", json!({"value":{"name":"Gear","geometry":{"shape":"gear","width":150.,"height":150.}}})).unwrap();
    let before = session.active().unwrap().doc.clone();
    let history = session.active().unwrap().history.past_len();
    for (command, params) in [
        ("perspective.remove", json!({"id":camera})),
        ("perspective.plane.remove", json!({"id":plane})),
        ("perspective.set", json!({"id":camera,"value":{"camera":{"focal":0.}}})),
        ("perspective.plane.set", json!({"id":plane,"value":{"pose":{"origin":[0.,0.,-10000.]}}})),
        ("perspective.attach", json!({"name":"Gear","plane":999999})),
        ("perspective.settings", json!({"value":{"activeSetup":999999}})),
        ("perspective.settings", json!({"value":{"axis":"bad","drawAxes":true}})),
    ] {
        assert!(session.execute(command, params).is_err(), "{command}");
        assert_eq!(session.active().unwrap().doc, before);
        assert_eq!(session.active().unwrap().history.past_len(), history);
    }
    session.execute("perspective.detach", json!({"name":"Gear"})).unwrap();
    let ruler = &session.active().unwrap().doc.drawing_rulers[0];
    assert!(ruler.perspective.is_none());
    assert_eq!(ruler.geometry.shape, photocraft_geom::drawing::Shape::Gear);
    session.execute("perspective.plane.remove", json!({"id":plane})).unwrap();
    session.execute("perspective.remove", json!({"id":camera})).unwrap();
    assert!(session.active().unwrap().doc.perspectives.setups.is_empty());
    assert!(session.undo());
    assert!(session.undo());
    assert!(session.undo());
    assert_eq!(session.active().unwrap().doc, before);
}

#[test]
fn canvas_resize_maps_shared_views_and_layer_offsets_once() {
    let mut session = session();
    setup(&mut session);
    let owner = session.active().unwrap().active_layer.unwrap();
    for (name, attached) in [("Owned", Some(owner.0)), ("Global", None)] {
        session.execute("ruler.set", json!({"value":{"name":name,"owner":attached,"geometry":{"shape":"gear","width":150.,"height":150.}}})).unwrap();
    }
    session.execute("layer.translate", json!({"layer":owner.0,"dx":25,"dy":-15})).unwrap();
    let before = outlines(&session);
    let before_doc = session.active().unwrap().doc.clone();
    session.execute("image.imageSize", json!({"width":1280,"height":240,"resample":"nearest"})).unwrap();
    let after = outlines(&session);
    for (original, resized) in before.iter().zip(&after) {
        assert_eq!(original.points.len(), resized.points.len());
        for (a, b) in original.points.iter().zip(&resized.points) {
            assert!((b[0] - 2. * a[0]).hypot(b[1] - 0.5 * a[1]) < 1e-6);
        }
    }
    session.execute("ruler.set", json!({"value":{"name":"After resize","geometry":{"center":[640.,120.],"width":80.}}})).unwrap();
    let doc = &session.active().unwrap().doc;
    let added = doc.drawing_rulers.last().unwrap();
    let center = added.projection(&doc.perspectives).unwrap().unwrap().project(added.geometry.center).unwrap();
    assert!((center[0] - 640.).hypot(center[1] - 120.) < 1e-6, "a new attachment accounts for the resized camera frame");
    assert!(session.undo());
    assert!(session.undo());
    assert_eq!(session.active().unwrap().doc, before_doc);
}

#[test]
fn smart_contents_keep_the_shared_view_and_unpack_with_independent_plane_ids() {
    let mut session = session();
    let (camera, plane) = setup(&mut session);
    let owner = session.active().unwrap().active_layer.unwrap();
    session.execute("paint.stroke", json!({"points":[[320.,240.]],"size":12.,"hardness":1.,"color":"#000000"})).unwrap();
    for (name, shape, width) in [("Gear", "gear", 150.), ("Hub", "circle", 60.)] {
        session.execute("ruler.set", json!({"value":{"name":name,"owner":owner.0,"geometry":{"shape":shape,"width":width,"height":width}}})).unwrap();
    }
    let before = outlines(&session);
    session.execute("layer.groupLayers", json!({"name":"Machine"})).unwrap();
    session.execute("layer.smartObjects.convertToSmartObject", json!({})).unwrap();
    assert!(session.active().unwrap().doc.drawing_rulers.is_empty());
    let smart = session.active().unwrap().active_layer.unwrap();
    let doc = &session.active().unwrap().doc;
    let photocraft_doc::LayerContent::Smart(smart_object) = &doc.layer(smart).unwrap().content else { panic!("expected a smart object") };
    let photocraft_doc::SmartSource::Embedded { bytes, .. } = &smart_object.source else { panic!("expected embedded native contents") };
    let embedded = photocraft_format::load_from_bytes(bytes).unwrap();
    embedded.perspectives.check(&embedded.drawing_rulers).unwrap();
    assert_eq!(embedded.drawing_rulers[0].perspective.as_ref().unwrap().plane, embedded.drawing_rulers[1].perspective.as_ref().unwrap().plane);
    let center = embedded.drawing_rulers[0].geometry.center;
    let placed = embedded.drawing_rulers[0].projection(&embedded.perspectives).unwrap().unwrap().project(center).unwrap();
    let embedded_setup = embedded.perspectives.setup(camera).unwrap();
    let plane_origin = embedded_setup.canvas.apply(photocraft_geom::Point::new(embedded_setup.camera.center[0], embedded_setup.camera.center[1]));
    assert!((placed[0] - plane_origin.x).hypot(placed[1] - plane_origin.y) < 1e-6, "the source's view and attached centre move through the crop together");

    session.execute("layer.translate", json!({"layer":smart.0,"dx":25,"dy":-15})).unwrap();
    session.execute("layer.smartObjects.convertToLayers", json!({"layer":smart.0})).unwrap();
    let doc = &session.active().unwrap().doc;
    assert_eq!(doc.drawing_rulers.len(), 2);
    let imported = doc.drawing_rulers[0].perspective.as_ref().unwrap().plane;
    assert_ne!(imported, plane);
    assert_eq!(doc.drawing_rulers[1].perspective.as_ref().unwrap().plane, imported);
    assert_ne!(doc.perspectives.plane(imported).unwrap().setup, camera, "unpacked contents cannot bind to an unrelated destination view");
    for (original, restored) in before.iter().zip(outlines(&session)) {
        for (a, b) in original.points.iter().zip(&restored.points) {
            assert!((b[0] - a[0] - 25.).hypot(b[1] - a[1] + 15.) < 1e-6);
        }
    }
    let imported_before = outlines(&session);
    session.execute("perspective.set", json!({"id":camera,"value":{"camera":{"yaw":50.}}})).unwrap();
    assert_eq!(outlines(&session), imported_before, "the old outer view no longer drives unpacked children");
}

#[test]
fn updating_a_linked_ruler_from_its_exported_path_does_not_project_it_twice() {
    let mut session = session();
    setup(&mut session);
    session
        .execute(
            "ruler.set",
            json!({"value":{"name":"Curve","geometry":{"shape":"ellipse","width":140.,"height":80.,"rotation":25.},"basis":[1.2,0.1,0.,0.8]}}),
        )
        .unwrap();
    let original = session.active().unwrap().doc.drawing_rulers[0].clone();
    let before = outlines(&session).remove(0);
    session.execute("ruler.toPath", json!({"name":"Curve","target":"Editable outline"})).unwrap();
    session.execute("ruler.fromPath", json!({"replace":"Curve","path":"Editable outline"})).unwrap();
    let after = outlines(&session).remove(0);
    assert_eq!(session.active().unwrap().doc.drawing_rulers[0].perspective, original.perspective);
    assert!(before.points.iter().all(|&point| after.distance(point) < 1e-5));
    assert!(after.points.iter().all(|&point| before.distance(point) < 1e-5));
    assert!(session.undo());
    assert_eq!(session.active().unwrap().doc.drawing_rulers[0], original);
}

#[test]
fn short_automatic_and_fixed_axis_strokes_use_the_same_perspective_setup() {
    let mut session = session();
    session.execute("perspective.set", json!({"preset":"onePoint"})).unwrap();
    session.execute("perspective.settings", json!({"value":{"drawAxes":true}})).unwrap();
    session.execute("paint.stroke", json!({"points":[[53,90],[53,86],[59,91]],"size":3,"hardness":1.0})).unwrap();
    session.execute("perspective.settings", json!({"value":{"axis":"y"}})).unwrap();
    session.execute("paint.stroke", json!({"points":[[70,100],[100,105],[100,125]],"size":3,"hardness":1.0})).unwrap();
    let st = session.active().unwrap();
    let ink = st.doc.layer(st.active_layer.unwrap()).unwrap().surface().unwrap();
    assert!(ink.rgba(58, 90)[3] > 0.5, "a short stroke resolves at pen-up");
    assert!(ink.rgba(53, 86)[3] < 0.01, "initial jitter must not leave a spur");
    assert!(ink.rgba(70, 120)[3] > 0.5 && ink.rgba(95, 100)[3] < 0.01, "fixed Y ignores horizontal motion");
}
