//! Drawing guides travel with the owning layer, even when it becomes a smart object.
use photocraft_doc::{LayerId, drawing};
use photocraft_engine::Session;
use serde_json::json;

fn painted() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width":128,"height":80,"background":"white"})).unwrap();
    s.execute("layer.new.layer", json!({"name":"Ink"})).unwrap();
    s.execute("paint.stroke", json!({"points":[[36,40]],"size":7,"hardness":1.0,"color":"#000000"})).unwrap();
    s
}

fn active(s: &Session) -> LayerId {
    s.active().unwrap().active_layer.unwrap()
}

#[test]
fn smart_wrapper_and_its_copies_have_independent_owners() {
    let mut s = painted();
    let ink = active(&s);
    let long_name = "λ".repeat(128);
    s.execute("ruler.set", json!({"value":{"name":long_name,"owner":ink.0,"locked":true}})).unwrap();
    s.execute("ruler.set", json!({"value":{"name":"Global"}})).unwrap();
    s.execute("layer.smartObjects.convertToSmartObject", json!({})).unwrap();
    let smart = active(&s);
    for cmd in ["layer.duplicate", "layer.smartObjects.newSmartObjectViaCopy"] {
        s.execute(cmd, json!({"layer":smart.0})).unwrap();
        let rulers = &s.active().unwrap().doc.drawing_rulers;
        assert_eq!(rulers.len(), 3);
        assert_eq!(rulers[0].owner, Some(smart));
        assert_eq!(rulers[1].owner, None);
        assert_eq!(rulers[2].owner, Some(active(&s)));
        assert!(rulers[2].name.ends_with(" copy") && rulers[2].locked);
        drawing::check_set(rulers).unwrap();
        assert!(s.undo());
    }
    s.execute("layer.smartObjects.convertToLayers", json!({"layer":smart.0})).unwrap();
    let rulers = &s.active().unwrap().doc.drawing_rulers;
    assert_eq!(rulers.len(), 2);
    assert_eq!(rulers[0].name, long_name);
    assert_eq!(rulers[0].owner, Some(active(&s)));
}

#[test]
fn embedded_child_follows_crop_placement_and_name_collision() {
    let mut s = painted();
    let ink = active(&s);
    s.execute("ruler.set", json!({"value":{"name":"Curve","owner":ink.0,"geometry":{"shape":"ellipse","center":[32,45]},"pivot":[30,44]}})).unwrap();
    s.execute("layer.groupLayers", json!({"name":"Folder"})).unwrap();
    s.execute("layer.smartObjects.convertToSmartObject", json!({})).unwrap();
    assert!(s.active().unwrap().doc.drawing_rulers.is_empty());
    let smart = active(&s);
    s.execute("layer.translate", json!({"layer":smart.0,"dx":10,"dy":-5})).unwrap();
    s.execute("ruler.set", json!({"value":{"name":"Curve"}})).unwrap();
    s.execute("layer.smartObjects.convertToLayers", json!({"layer":smart.0})).unwrap();
    let doc = &s.active().unwrap().doc;
    let child = doc.layer(active(&s)).unwrap().children().unwrap()[0].id;
    assert_eq!(doc.drawing_rulers.len(), 2);
    let restored = &doc.drawing_rulers[1];
    assert_eq!(restored.name, "Curve copy");
    assert_eq!(restored.owner, Some(child));
    assert_eq!(restored.geometry.center, [42., 40.]);
    assert_eq!(restored.pivot, Some([40., 39.]));
    assert!(s.undo());
    assert_eq!(s.active().unwrap().doc.drawing_rulers.len(), 1);
    assert!(s.redo());
    assert_eq!(s.active().unwrap().doc.drawing_rulers[1].owner, Some(child));
}

#[test]
fn copy_refuses_to_exceed_the_limit_without_leaving_a_layer() {
    let mut s = painted();
    let id = active(&s);
    for i in 0..drawing::MAX_RULERS {
        s.execute("ruler.set", json!({"value":{"name":i.to_string(),"owner":id.0}})).unwrap();
    }
    let before = s.active().unwrap().doc.clone();
    assert!(s.execute("layer.duplicate", json!({"layer":id.0})).is_err());
    assert!(s.active().unwrap().doc == before);
}
