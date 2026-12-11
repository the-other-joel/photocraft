//! Check positions, layer ownership and history through the same commands as the panel.
use super::{DocState, Session, StrokePoint, json, resolve_stroke, ruler_guides, ruler_parent};
use photocraft_doc::{Layer, LayerId};

fn drawing() -> (Session, LayerId, String, String) {
    let mut s = crate::session();
    s.execute("file.new", json!({"width":1000,"height":300})).unwrap();
    let (folder, ink) = s
        .edit("Draw", |doc, active| {
            let ink = Layer::raster("Ink", doc.pixel_format());
            let id = ink.id;
            let group = Layer::group("Arm", vec![ink]);
            *active = Some(id);
            Ok((doc.insert_above(None, group), id))
        })
        .unwrap();
    let mut add = |owner: LayerId, x: i32, add: bool| {
        let p = s.execute("paint.setSymmetry", json!({"owner":owner.0,"history":true,"mode":"vertical","center":[x,150],"add":add})).unwrap();
        p["path"].as_str().unwrap().to_string()
    };
    let root = add(folder, 500, false);
    let child = add(ink, 300, true);
    (s, ink, root, child)
}

fn xs(st: &DocState, id: LayerId, x: f64) -> Vec<i32> {
    let mut out = vec![x as i32];
    if let Some(sym) = resolve_stroke(st, Some(id), [x, 150.]).unwrap() {
        for copy in sym.reflected_passes(&[StrokePoint::new(x, 150., 1.)]) {
            out.push(copy[0].x.round() as i32);
        }
    }
    out.sort_unstable();
    out
}

#[test]
fn replacing_a_folder_mirror_uses_the_active_axis_without_retargeting_manual_links() {
    let (mut s, ink, old, child) = drawing();
    let folder = s.active().unwrap().doc.layers.index().parent(ink).unwrap();
    s.execute("paint.configureRuler", json!({"ruler":old,"active":false})).unwrap();
    assert_eq!(ruler_parent(&s.active().unwrap().doc, &child).as_deref(), Some(old.as_str()));
    let next = s.execute("paint.setSymmetry", json!({"owner":folder.0,"history":true,"mode":"vertical","center":[480,150],"add":true})).unwrap();
    let st = s.active().unwrap();
    assert_eq!(ruler_parent(&st.doc, &child).as_deref(), next["path"].as_str());
    assert_eq!(xs(st, ink, 150.), [150, 450, 510, 810]);
    s.execute("paint.configureRuler", json!({"ruler":child,"parent":"explicit","parentRuler":old})).unwrap();
    assert_eq!(ruler_parent(&s.active().unwrap().doc, &child), Some(old));
}

#[test]
fn implicit_ancestors_survive_native_save_and_reopen() {
    let (s, _, root, child) = drawing();
    let bytes = photocraft_format::save_to_bytes(&s.active().unwrap().doc, &Default::default()).unwrap();
    let st = DocState::new(photocraft_format::load_from_bytes(&bytes).unwrap(), None);
    let ink = st.doc.walk().into_iter().find(|(_, _, l)| l.name == "Ink").unwrap().2.id;
    assert_eq!(ruler_parent(&st.doc, &child), Some(root));
    for x in [150., 450., 550., 850.] {
        assert_eq!(xs(&st, ink, x), [150, 450, 550, 850]);
    }
    let guides = ruler_guides(&st, Some(ink));
    assert!(guides.iter().any(|r| r.reflected && r.name == child && (r.preset.center[0] - 700.).abs() < 1e-6));
}

#[test]
fn three_levels_support_input_at_each_of_eight_positions() {
    let (mut s, ink, _, child) = drawing();
    let link = s
        .execute(
            "paint.setSymmetry",
            json!({"owner":ink.0,"history":true,"mode":"vertical","center":[200,150],"add":true,"parent":"explicit","parentRuler":child}),
        )
        .unwrap();
    let st = s.active().unwrap();
    let expected = [150, 250, 350, 450, 550, 650, 750, 850];
    for x in expected {
        assert_eq!(xs(st, ink, f64::from(x)), expected);
    }
    let original = st.doc.clone();
    assert!(s.execute("paint.configureRuler", json!({"ruler":child,"parent":"explicit","parentRuler":link["path"]})).is_err());
    assert_eq!(s.active().unwrap().doc, original);
    s.execute("path.rename", json!({"name":child,"to":"Shoulder"})).unwrap();
    let parent = || ruler_parent(&s.active().unwrap().doc, link["path"].as_str().unwrap());
    assert_eq!(parent().as_deref(), Some("Shoulder"));
    s.execute("path.delete", json!({"name":"Shoulder"})).unwrap();
    assert!(ruler_parent(&s.active().unwrap().doc, link["path"].as_str().unwrap()).is_none());
    assert!(s.undo());
    assert_eq!(xs(s.active().unwrap(), ink, 850.), expected);
}

#[test]
fn all_branches_share_the_parent_without_cross_multiplying_siblings() {
    let (mut s, id, _, child) = drawing();
    s.execute("paint.setSymmetry", json!({"owner":id.0,"history":true,"mode":"vertical","center":[400,150],"add":true})).unwrap();
    let before = s.active().unwrap().doc.clone();
    let mut select = |params| {
        s.execute("paint.rulerOptions", params).unwrap();
        xs(s.active().unwrap(), id, 550.)
    };
    assert_eq!(select(json!({"branch":"nearest"})), [350, 450, 550, 650]);
    assert_eq!(select(json!({"branch":"all"})), [150, 350, 450, 550, 650, 850]);
    assert_eq!(select(json!({"branch":"manual","ruler":child})), [150, 450, 550, 850]);
    assert_eq!(select(json!({"suspend":"parents"})), [550, 850]);
    assert_eq!(select(json!({"suspend":"local"})), [450, 550]);
    assert_eq!(select(json!({"suspend":"all"})), [550]);
    assert_eq!(s.active().unwrap().doc, before);
}

#[test]
fn direct_edits_carry_children_and_lock_protects_both_edit_routes() {
    let (mut s, id, root, child) = drawing();
    let move_root = json!({"ruler":root,"matrix":[1,0,0,1,20,0]});
    s.execute("paint.transformSymmetry", move_root.clone()).unwrap();
    assert_eq!(xs(s.active().unwrap(), id, 470.), [170, 470, 570, 870]);
    assert!(s.undo());
    assert_eq!(xs(s.active().unwrap(), id, 450.), [150, 450, 550, 850]);
    s.execute("paint.configureRuler", json!({"ruler":child,"followPosition":false,"visible":false})).unwrap();
    s.execute("paint.transformSymmetry", move_root.clone()).unwrap();
    assert_eq!(xs(s.active().unwrap(), id, 470.), [130, 470, 570, 910]);
    assert_eq!(ruler_guides(s.active().unwrap(), Some(id)).len(), 1);
    s.execute("paint.configureRuler", json!({"ruler":root,"locked":true})).unwrap();
    let before = s.active().unwrap().doc.clone();
    assert!(s.execute("paint.transformSymmetry", move_root).is_err());
    assert!(s.execute("path.transform", json!({"name":root,"matrix":[1,0,0,1,20,0]})).is_err());
    assert_eq!(s.active().unwrap().doc, before);
}

#[test]
fn suppressing_inheritance_keeps_local_symmetry_when_toggling_the_parent() {
    let (mut s, id, root, child) = drawing();
    s.execute("paint.configureRuler", json!({"ruler":child,"parent":"ignoreInherited"})).unwrap();
    assert_eq!(xs(s.active().unwrap(), id, 450.), [150, 450]);
    s.execute("paint.configureRuler", json!({"ruler":root,"active":false})).unwrap();
    assert_eq!(xs(s.active().unwrap(), id, 450.), [150, 450]);
    s.execute("paint.configureRuler", json!({"ruler":root,"active":true})).unwrap();
    s.execute("paint.configureRuler", json!({"ruler":child,"parent":"independent"})).unwrap();
    assert_eq!(xs(s.active().unwrap(), id, 450.), [150, 450, 550]);
}
