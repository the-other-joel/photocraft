use super::*;
use photocraft_doc::{NamedPath, RulerParent, RulerScope, live_symmetry};

fn add(s: &mut Session, id: LayerId, x: i32, add: bool) -> String {
    let p = s.execute("paint.setSymmetry", json!({"owner":id.0, "mode":"vertical", "center":[x,24], "history":true, "add":add})).unwrap();
    p["path"].as_str().unwrap().to_owned()
}

fn owned(doc: &Document, id: LayerId) -> &NamedPath {
    doc.paths.iter().find(|p| p.symmetry.as_ref().and_then(|sym| sym.ruler.as_ref()).and_then(|r| r.owner) == Some(id)).unwrap()
}

fn folder() -> (Session, LayerId, LayerId, String, String) {
    let mut s = session(8);
    paint(&mut s);
    let ink = active_layer(&s).id;
    let group = s
        .edit("Group", |doc, active| {
            let layer = doc.remove(ink).unwrap();
            let group = doc.insert_above(None, Layer::group("Folder", vec![layer]));
            *active = Some(group);
            Ok(group)
        })
        .unwrap();
    let root = add(&mut s, group, 32, false);
    let child = add(&mut s, ink, 14, true);
    s.execute("paint.configureRuler", json!({"ruler":child, "parent":"explicit", "parentRuler":root})).unwrap();
    (s, group, ink, root, child)
}

fn source(s: &Session) -> Document {
    let SmartSource::Embedded { file_name, bytes } = active_smart(s).source else { panic!("not embedded") };
    decode_source(&file_name, &bytes).unwrap()
}

fn live(s: &mut Session, id: LayerId, name: &str) {
    s.execute("layer.liveSymmetry", json!({"layer":id.0,"enabled":true,"ruler":name})).unwrap();
}

#[test]
fn ordinary_and_independent_copies_get_their_own_ruler_and_binding() {
    let mut s = session(8);
    paint(&mut s);
    let ink = active_layer(&s).id;
    let axis = add(&mut s, ink, 32, false);
    let smart = LayerId(convert(&mut s));
    let original = active_smart(&s).contents_id;
    assert_eq!(owned(&s.active().unwrap().doc, smart).name, axis);
    assert!(source(&s).paths.is_empty());
    live(&mut s, smart, &axis);
    for (cmd, shared) in [("layer.duplicate", true), ("layer.smartObjects.newSmartObjectViaCopy", false)] {
        s.execute(cmd, json!({"layer":smart.0})).unwrap();
        let copy = active_layer(&s);
        assert_eq!(active_smart(&s).contents_id == original, shared);
        let doc = &s.active().unwrap().doc;
        let copy_axis = &owned(doc, copy.id).name;
        assert_ne!(copy_axis, &axis);
        assert_eq!(copy.live_symmetry.unwrap().ruler.as_ref(), Some(copy_axis));
        assert_eq!(owned(doc, smart).name, axis);
        s.execute("edit.undo", json!({})).unwrap();
        assert!(s.active().unwrap().doc.layer(copy.id).is_none());
        assert_eq!(s.active().unwrap().doc.paths.len(), 1);
    }
}

#[test]
fn embedded_folder_axes_follow_the_crop_and_return_with_links_despite_name_conflicts() {
    let (mut s, folder, ink, root, child) = folder();
    let before = owned(&s.active().unwrap().doc, folder).clone();
    let nested = owned(&s.active().unwrap().doc, ink).clone();
    convert(&mut s);
    let sub = source(&s);
    let parent = &sub.layers[0];
    let inner = parent.children().unwrap()[0].id;
    let placed = active_smart(&s).transform;
    assert_eq!(owned(&sub, parent.id).path.transform(&placed), before.path);
    assert_eq!(owned(&sub, inner).path.transform(&placed), nested.path);
    assert_eq!(live_symmetry::ruler_parent(&sub, &child), Some(root.clone()));
    assert!(s.active().unwrap().doc.paths.is_empty());
    assert!(s.active().unwrap().symmetry.is_none());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(owned(&s.active().unwrap().doc, folder), &before);
    assert!(s.active().unwrap().symmetry.is_some());
    s.execute("edit.redo", json!({})).unwrap();
    assert!(s.active().unwrap().symmetry.is_none());
    s.edit("Create unrelated path", |doc, _| {
        let mut other = before.clone();
        other.symmetry = None;
        doc.paths.push(other);
        Ok(())
    })
    .unwrap();
    convert_to_layers(&mut s);
    let doc = &s.active().unwrap().doc;
    let group = active_layer(&s);
    let restored = owned(doc, group.id);
    assert_ne!(restored.name, root);
    assert_eq!(restored.path, before.path);
    assert_eq!(owned(doc, group.children().unwrap()[0].id).path, nested.path);
    assert_eq!(live_symmetry::ruler_parent(doc, &child).as_ref(), Some(&restored.name));
}

#[test]
fn converting_a_live_folder_applies_its_axis_once_outside_the_source() {
    let (mut s, group, _, root, child) = folder();
    live(&mut s, group, &root);
    let before = flat(&s);
    let smart = LayerId(convert(&mut s));
    let sub = source(&s);
    let outer = &s.active().unwrap().doc;
    assert_eq!(owned(outer, smart).name, root);
    assert_eq!(owned(outer, smart).symmetry.as_ref().unwrap().ruler.as_ref().unwrap().scope, RulerScope::Layer);
    assert!(!live_symmetry::any(&sub));
    assert_eq!(sub.paths[0].name, child);
    assert_eq!(sub.paths[0].symmetry.as_ref().unwrap().ruler.as_ref().unwrap().parent, RulerParent::Auto);
    assert!(max_diff(&before, &flat(&s)) <= 1.0 / 255.0 + 1e-6);
    convert_to_layers(&mut s);
    let unpacked = active_layer(&s);
    assert!(unpacked.is_group());
    assert_eq!(live_symmetry::ruler_parent(&s.active().unwrap().doc, &child), Some(root.clone()));
    assert_eq!(unpacked.live_symmetry.unwrap().ruler, Some(root));
    assert_eq!(owned(&s.active().unwrap().doc, unpacked.id).symmetry.as_ref().unwrap().ruler.as_ref().unwrap().scope, RulerScope::Folder);
}

#[test]
fn unpacking_two_instances_keeps_each_child_linked_to_its_own_ruler() {
    let (mut s, _, _, _, _) = folder();
    let first = LayerId(convert(&mut s));
    s.execute("layer.duplicate", json!({})).unwrap();
    let second = active_layer(&s).id;
    crate::layer_multi_cmds::set_selection(&mut s, vec![first, second], Some(second), None).unwrap();
    let before = s.active().unwrap().doc.clone();
    let out = convert_to_layers(&mut s);
    let doc = &s.active().unwrap().doc;
    let groups = out["layers"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    let mut parents = Vec::new();
    for item in groups {
        let group = doc.layer(LayerId(item.as_u64().unwrap())).unwrap();
        let parent = &owned(doc, group.id).name;
        let child = &owned(doc, group.children().unwrap()[0].id).name;
        assert_eq!(live_symmetry::ruler_parent(doc, child).as_ref(), Some(parent));
        parents.push(parent);
    }
    assert_ne!(parents[0], parents[1]);
    assert!(s.active().unwrap().symmetry.is_some());
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.active().unwrap().doc == before);
    assert!(s.active().unwrap().symmetry.is_none());
}

#[test]
fn retaining_filters_keeps_the_live_ruler_on_a_folder_around_the_baked_pixels() {
    let mut s = session(8);
    paint(&mut s);
    let smart = LayerId(convert(&mut s));
    s.execute("filter.blur.gaussianBlur", json!({"radius": 3})).unwrap();
    let root = add(&mut s, smart, 32, false);
    live(&mut s, smart, &root);
    let before = flat(&s);
    let out = s.execute("layer.smartObjects.convertToLayers", json!({"retainFilters": true})).unwrap();
    assert_eq!(out["discardedSmartFilters"], 0);
    let group = active_layer(&s);
    let child = &group.children().unwrap()[0];
    assert!(matches!(child.content, LayerContent::Raster(_)) && child.live_symmetry.is_none());
    assert_eq!(owned(&s.active().unwrap().doc, group.id).name, root);
    assert_eq!(group.live_symmetry.unwrap().ruler, Some(root));
    assert!(max_diff(&before, &flat(&s)) < 2.0 / 255.0);
}

#[test]
fn duplicating_a_folder_keeps_the_child_link_with_its_copy() {
    let (mut s, group, _, root, child) = folder();
    s.execute("layer.duplicate", json!({"layer":group.0})).unwrap();
    let copy = active_layer(&s);
    let doc = &s.active().unwrap().doc;
    let parent_copy = &owned(doc, copy.id).name;
    let child_copy = &owned(doc, copy.children().unwrap()[0].id).name;
    assert_ne!(parent_copy, &root);
    assert_ne!(child_copy, &child);
    assert_eq!(live_symmetry::ruler_parent(doc, child_copy).as_ref(), Some(parent_copy));
    assert_eq!(live_symmetry::ruler_parent(doc, &child), Some(root));
}

#[test]
fn reset_transform_carries_the_axis_and_undo_restores_its_rotation() {
    let mut s = session(8);
    paint(&mut s);
    let id = LayerId(convert(&mut s));
    add(&mut s, id, 32, false);
    let axis_dx = |s: &Session| {
        let path = &owned(&s.active().unwrap().doc, id).path;
        let knots = &path.subpaths[0].knots;
        (knots[0].anchor.x - knots[1].anchor.x).abs()
    };
    s.execute("edit.transform", json!({"layer":id.0,"rotate":30})).unwrap();
    let turned = axis_dx(&s);
    assert!(turned > 1.);
    s.execute("layer.smartObjects.resetTransform", json!({})).unwrap();
    assert!(axis_dx(&s) < 1e-8);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(axis_dx(&s), turned);
}

#[test]
fn conversion_preserves_an_external_live_dependency_by_refusing_to_split_it() {
    let (mut s, group, _, root, _) = folder();
    let outside = s.edit("Another folder", |doc, _| Ok(doc.insert_above(Some(group), Layer::group("Outside", vec![])))).unwrap();
    live(&mut s, outside, &root);
    let before = s.active().unwrap().history.past_len();
    let error = s.execute("layer.smartObjects.convertToSmartObject", json!({"layer":group.0})).unwrap_err();
    assert!(error.to_string().contains("Outside"));
    let state = s.active().unwrap();
    assert_eq!(state.history.past_len(), before);
    assert_eq!(owned(&state.doc, group).name, root);
    assert!(live_symmetry::placements(&state.doc, outside).unwrap().len() > 1);
}
