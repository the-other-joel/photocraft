//! End-to-end coverage of painted, rendered and extracted symmetry.
use photocraft_doc::{LayerContent, LayerId};
use photocraft_engine::{DocState, Session};
use photocraft_geom::Rect;
use serde_json::json;

fn active(s: &Session) -> LayerId {
    s.active().unwrap().active_layer.unwrap()
}
fn blank() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width":128,"height":80,"background":"white"})).unwrap();
    s.execute("layer.new.layer", json!({"name":"Ink"})).unwrap();
    s
}
fn mirror(s: &mut Session, owner: LayerId, x: i32, add: bool) -> String {
    let p = s.execute("paint.setSymmetry", json!({"mode":"vertical","owner":owner.0,"history":true,"center":[x,40],"parent":"auto","add":add})).unwrap();
    p["path"].as_str().unwrap().to_owned()
}
fn dab(s: &mut Session) {
    s.execute("paint.stroke", json!({"points":[[20,40]],"size":7,"hardness":1.0,"color":"#000000"})).unwrap();
}
fn ink(s: &Session, x: i32) -> bool {
    let st = s.active().unwrap();
    photocraft_compose::render(&st.doc, Rect::from_xywh(x, 40, 1, 1)).get(x, 40)[0] < 0.2
}
fn smart(s: &mut Session) -> LayerId {
    s.execute("layer.smartObjects.convertToSmartObject", json!({})).unwrap();
    active(s)
}
fn enable(s: &mut Session, id: LayerId) {
    s.execute("layer.liveSymmetry", json!({"layer":id.0,"enabled":true})).unwrap();
}
#[test]
fn folder_repeats_the_local_pair_without_writing_extra_pixels() {
    let mut s = blank();
    let child = active(&s);
    assert!(s.execute("layer.liveSymmetry", json!({"enabled":true})).is_err());
    s.execute("layer.groupLayers", json!({"name":"Live"})).unwrap();
    let folder = active(&s);
    mirror(&mut s, folder, 64, false);
    mirror(&mut s, child, 40, true);
    enable(&mut s, folder);
    s.execute("layer.select", json!({"layer":child.0,"mode":"replace"})).unwrap();
    dab(&mut s);
    let raw = s.active().unwrap().doc.layer(child).unwrap().surface().unwrap();
    for x in [20, 60, 68, 108] {
        assert_eq!(raw.rgba(x, 40)[3] > 0.5, x < 64, "raw x={x}");
        assert!(ink(&s, x), "rendered x={x}");
    }
    for (x, owner) in [(20, child), (108, folder)] {
        let hit = s.execute("layer.pickAt", json!({"x":x,"y":40,"select":false})).unwrap();
        assert_eq!(hit["layer"], owner.0);
    }
    assert!(s.undo());
    assert!(!ink(&s, 108));
    assert!(s.redo());
    s.execute("layer.liveSymmetry", json!({"layer":folder.0,"enabled":false})).unwrap();
    assert!(!ink(&s, 108));
    assert!(ink(&s, 60));
}
#[test]
fn nested_live_placements_reopen_and_drag_through_a_fixed_parent() {
    let mut s = blank();
    dab(&mut s);
    let placed = smart(&mut s);
    s.execute("layer.groupLayers", json!({"name":"Assembly"})).unwrap();
    let folder = active(&s);
    mirror(&mut s, folder, 64, false);
    mirror(&mut s, placed, 40, true);
    enable(&mut s, placed);
    let bytes = photocraft_format::save_to_bytes(&s.active().unwrap().doc, &Default::default()).unwrap();
    let doc = photocraft_format::load_from_bytes(&bytes).unwrap();
    let placed = doc.walk().into_iter().find(|(_, _, l)| matches!(l.content, LayerContent::Smart(_))).unwrap().2.id;
    *s.active_mut().unwrap() = DocState::new(doc, None);
    for x in [20, 60, 68, 108] {
        assert!(ink(&s, x), "missing {x} after reopen")
    }
    let hit = s.execute("layer.pickAt", json!({"x":108,"y":40})).unwrap();
    assert_eq!(hit["layer"], placed.0);
    s.execute("layer.transformReflection", json!({"layer":placed.0,"instance":hit["instance"],"matrix":[1,0,0,1,8,0]})).unwrap();
    for x in [12, 52, 76, 116] {
        assert!(ink(&s, x), "missing {x} after drag")
    }
    assert!(!ink(&s, 108));
    assert!(s.undo());
    assert!(ink(&s, 108));
    s.execute("layer.liveSymmetry", json!({"layer":placed.0,"selectable":false})).unwrap();
    let hit = s.execute("layer.pickAt", json!({"x":108,"y":40,"select":false})).unwrap();
    assert_ne!(hit["layer"], placed.0);
}
#[test]
fn extracted_smart_layers_can_share_or_fork_the_same_source() {
    for independent in [false, true] {
        let mut s = blank();
        dab(&mut s);
        let id = smart(&mut s);
        mirror(&mut s, id, 64, false);
        enable(&mut s, id);
        let result = s.execute("layer.expandSymmetry", json!({"independent":independent})).unwrap();
        let copy = LayerId(result["created"][0].as_u64().unwrap());
        let doc = &s.active().unwrap().doc;
        let contents = |id| match &doc.layer(id).unwrap().content {
            LayerContent::Smart(sm) => sm.contents_id,
            _ => panic!("extraction rasterized the source"),
        };
        assert_eq!(contents(copy) != contents(id), independent);
        assert!(doc.layer(id).unwrap().live_symmetry.is_none());
        assert!(ink(&s, 108));
        assert!(s.undo());
        assert!(s.active().unwrap().doc.layer(copy).is_none());
        assert!(ink(&s, 108));
    }
}

#[test]
fn saving_a_single_embedded_source_updates_both_live_owners_and_undo_restores_them() {
    let mut s = blank();
    dab(&mut s);
    let placed = smart(&mut s);
    s.execute("layer.groupLayers", json!({"name":"Assembly"})).unwrap();
    let folder = active(&s);
    mirror(&mut s, folder, 64, false);
    mirror(&mut s, placed, 40, true);
    enable(&mut s, folder);
    enable(&mut s, placed);
    let marks = [20, 60, 68, 108];
    assert!(marks.iter().all(|&x| ink(&s, x)));
    s.execute("layer.smartObjects.editContents", json!({"layer":placed.0})).unwrap();
    s.edit("Repaint source", |doc, _| {
        let area = doc.bounds();
        doc.layers[0].surface_mut().unwrap().fill_rect(area, &[1., 0., 0., 1.]);
        Ok(())
    })
    .unwrap();
    s.execute("layer.smartObjects.saveContents", json!({})).unwrap();
    s.set_active(0);
    let rendered = photocraft_compose::render(&s.active().unwrap().doc, Rect::from_xywh(0, 40, 128, 1));
    for x in marks {
        let c = rendered.get(x, 40);
        assert!(c[0] > 0.9 && c[1] < 0.1, "stale mark at {x}");
    }
    assert!(s.undo());
    assert!(marks.iter().all(|&x| ink(&s, x)));
}

#[test]
fn separating_a_live_folder_keeps_its_inner_live_ruler_in_the_new_placement() {
    let mut s = blank();
    dab(&mut s);
    let placed = smart(&mut s);
    s.execute("layer.groupLayers", json!({"name":"Assembly"})).unwrap();
    let folder = active(&s);
    mirror(&mut s, folder, 64, false);
    mirror(&mut s, placed, 40, true);
    enable(&mut s, folder);
    enable(&mut s, placed);
    let result = s.execute("layer.expandSymmetry", json!({"layer":folder.0})).unwrap();
    let new_id = LayerId(result["created"][0].as_u64().unwrap());
    let doc = &s.active().unwrap().doc;
    let inner = &doc.layer(new_id).unwrap().children().unwrap()[0];
    assert!(inner.live_symmetry.is_some());
    assert!(doc.paths.iter().any(|p| p.symmetry.as_ref().and_then(|s| s.ruler.as_ref()).and_then(|r| r.owner) == Some(inner.id)));
    for x in [20, 60, 68, 108] {
        assert!(ink(&s, x), "missing mark at {x}")
    }
    s.execute("layer.translate", json!({"layer":new_id.0,"dx":10,"dy":0})).unwrap();
    for x in [20, 60, 78, 118] {
        assert!(ink(&s, x), "missing moved mark at {x}")
    }
    assert!(!ink(&s, 108));
}

#[test]
fn separating_one_copy_leaves_the_others_live_and_survives_renaming_their_axes() {
    let mut s = blank();
    dab(&mut s);
    let placed = smart(&mut s);
    s.execute("layer.groupLayers", json!({"name":"Assembly"})).unwrap();
    let folder = active(&s);
    mirror(&mut s, folder, 64, false);
    let leaf = mirror(&mut s, placed, 40, true);
    enable(&mut s, placed);
    let hit = s.execute("layer.pickAt", json!({"x":68,"y":40})).unwrap();
    let copy = s.execute("layer.expandSymmetry", json!({"layer":placed.0,"instance":hit["instance"]})).unwrap();
    s.execute("layer.translate", json!({"layer":copy["created"][0],"dx":10,"dy":0})).unwrap();
    s.execute("paint.configureRuler", json!({"ruler":leaf,"rename":"Hinge"})).unwrap();
    assert!(!ink(&s, 68));
    for x in [20, 60, 78, 108] {
        assert!(ink(&s, x), "missing mark at {x}")
    }
}

#[test]
fn a_detached_radial_turn_stays_detached_when_renamed_subdivided_and_reopened() {
    let mut s = blank();
    dab(&mut s);
    let placed = smart(&mut s);
    let axis = s.execute("paint.setSymmetry", json!({"mode":"radial","axes":4,"owner":placed.0,"history":true,"center":[40,40]})).unwrap();
    enable(&mut s, placed);
    assert!(ink(&s, 60));
    let half_turn = s.execute("layer.pickAt", json!({"x":60,"y":40,"select":false})).unwrap();
    let copy = s.execute("layer.expandSymmetry", json!({"layer":placed.0,"instance":half_turn["instance"]})).unwrap();
    s.execute("layer.translate", json!({"layer":copy["created"][0],"dx":10,"dy":0})).unwrap();
    s.execute("paint.configureRuler", json!({"ruler":axis["path"],"rename":"Wheel","axes":8})).unwrap();
    let bytes = photocraft_format::save_to_bytes(&s.active().unwrap().doc, &Default::default()).unwrap();
    let doc = photocraft_format::load_from_bytes(&bytes).unwrap();
    let placed = doc.walk().into_iter().find(|(_, _, l)| l.live_symmetry.is_some()).unwrap().2.id;
    *s.active_mut().unwrap() = DocState::new(doc, None);
    assert!(!ink(&s, 60), "the extracted half-turn must not grow back next to its moved layer");
    assert!(ink(&s, 70));
    let info = s.execute("layer.liveSymmetry", json!({"layer":placed.0})).unwrap();
    assert_eq!(info["placements"].as_array().unwrap().len(), 7, "all other angles still appear");
    s.execute("layer.duplicate", json!({"layer":placed.0})).unwrap();
    let dup = s.execute("layer.liveSymmetry", json!({})).unwrap();
    assert_eq!(dup["placements"].as_array().unwrap().len(), 7, "the copy uses its own renamed exclusions");
}

#[test]
fn dragging_a_live_turn_uses_its_inverse_and_editing_the_source_sector_is_reversible() {
    let mut s = blank();
    dab(&mut s);
    let placed = smart(&mut s);
    let axis = s.execute("paint.setSymmetry", json!({"mode":"radial","axes":4,"history":true,"center":[40,40]})).unwrap();
    enable(&mut s, placed);
    let turn = s.execute("layer.pickAt", json!({"x":40,"y":20,"select":false})).unwrap();
    s.execute("layer.transformReflection", json!({"layer":placed.0,"instance":turn["instance"],"matrix":[1,0,0,1,8,0]})).unwrap();
    let st = s.active().unwrap();
    let render = photocraft_compose::render(&st.doc, st.doc.bounds());
    assert!(render.get(48, 20)[0] < 0.2 && render.get(20, 32)[0] < 0.2);
    assert!(!ink(&s, 20));
    assert!(s.undo());
    let patch = |i| json!({"layer":placed.0,"region":{"sector":i}});
    assert!(s.execute("layer.liveSymmetry", patch(5)).is_err());
    s.execute("layer.liveSymmetry", patch(1)).unwrap();
    assert!(!ink(&s, 20), "the source is outside the top-right sector");
    s.execute("paint.configureRuler", json!({"ruler":axis["path"],"mode":"vertical"})).unwrap();
    assert!(ink(&s, 20), "changing to a line restores the entire source");
    assert!(s.undo());
    assert!(!ink(&s, 20));
}

#[test]
fn a_live_mandala_under_an_offset_folder_mirror_rejects_partial_results() {
    let mut s = blank();
    dab(&mut s);
    let placed = smart(&mut s);
    s.execute("layer.groupLayers", json!({})).unwrap();
    let folder = active(&s);
    mirror(&mut s, folder, 64, false);
    let axis = s
        .execute("paint.setSymmetry", json!({"mode":"mandala","owner":placed.0,"axes":16,"center":[40,40],"history":true,"parent":"auto","add":true}))
        .unwrap();
    enable(&mut s, folder);
    enable(&mut s, placed);
    assert!(ink(&s, 60) && ink(&s, 68));
    let before = s.active().unwrap().doc.clone();
    assert!(s.execute("paint.configureRuler", json!({"ruler":axis["path"],"axes":17})).is_err());
    assert_eq!(s.active().unwrap().doc, before);
}
