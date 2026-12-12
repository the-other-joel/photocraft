//! A path edit of the saved path or Work Path the painting symmetry is taken from moves the symmetry
//! with it, as `path.set` does: Path Selection's ⌥-drag duplicate (#13280, CodeRabbit on #22587) goes
//! through `path.moveAnchors`.

use photocraft_engine_core::symmetry_cmds::{PaintingSymmetry, SymmetryAxis};
use serde_json::json;

use crate::Session;

fn session(name: &str) -> Session {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": 400, "height": 300, "background": "white"})).unwrap();
    s.execute("path.set", json!({"name": name, "path": {"subpaths": [{"knots": [[200, 50], [200, 250]]}]}})).unwrap();
    s
}

fn symmetry(s: &Session) -> Option<PaintingSymmetry> {
    s.active().unwrap().symmetry.clone()
}

fn path(s: &Session, name: &str) -> photocraft_doc::Path {
    let d = &s.active().unwrap().doc;
    if name == "work" { d.work_path.clone().unwrap() } else { d.paths.iter().find(|p| p.name == name).unwrap().path.clone() }
}

#[test]
fn an_alt_drag_duplicate_of_the_symmetry_path_moves_the_symmetry() {
    for name in ["Axis", "work"] {
        let mut s = session(name);
        s.execute("paint.symmetryFromPath", json!({"name": name})).unwrap();
        let before = symmetry(&s).expect("the path gives a symmetry");
        s.execute("path.moveAnchors", json!({"name": name, "anchors": [[0, 0], [0, 1]], "move": [50, 0], "duplicate": true})).unwrap();
        let edited = path(&s, name);
        assert_eq!(edited.subpaths.len(), 2, "{name}: the copy was appended");
        let want = PaintingSymmetry::Path(SymmetryAxis::from_path(name.into(), &edited).unwrap());
        assert_eq!(symmetry(&s), Some(want), "{name}: the symmetry follows the edited path");
        assert!(s.undo());
        assert_eq!(symmetry(&s), Some(before), "{name}: Undo puts the old axis back");
    }
}

#[test]
fn a_refused_duplicate_leaves_the_symmetry_and_history() {
    let mut s = session("Axis");
    s.execute("paint.symmetryFromPath", json!({"name": "Axis"})).unwrap();
    let (before, steps) = (symmetry(&s), s.active().unwrap().history.entries().len());
    // Half a subpath: `duplicate` takes every anchor of each subpath it copies.
    assert!(s.execute("path.moveAnchors", json!({"name": "Axis", "anchors": [[0, 0]], "move": [50, 0], "duplicate": true})).is_err());
    assert_eq!(symmetry(&s), before);
    assert_eq!(s.active().unwrap().history.entries().len(), steps);
}

fn flagged_active(s: &Session, name: &str) -> bool {
    s.active().unwrap().doc.paths.iter().find(|p| p.name == name).and_then(|p| p.symmetry.as_ref()).is_some_and(|sym| sym.active)
}

/// An edit that leaves the symmetry path with no axis ends the symmetry and clears the path's active flag in the same
/// step, as `path.set` does, so a reopened document does not turn it on again; Undo brings both back (CodeRabbit on
/// #22587).
#[test]
fn an_edit_that_leaves_no_axis_clears_the_paths_active_flag() {
    let mut s = session("Axis");
    s.execute("paint.symmetryFromPath", json!({"name": "Axis"})).unwrap();
    let before = symmetry(&s);
    assert!(before.is_some() && flagged_active(&s, "Axis"));
    s.execute("path.deleteAnchor", json!({"name": "Axis", "subpath": 0, "knot": 1})).unwrap();
    assert_eq!(symmetry(&s), None, "the path gives no axis any more");
    assert!(!flagged_active(&s, "Axis"), "the saved path is no longer the active symmetry path");
    assert!(s.undo());
    assert_eq!(symmetry(&s), before);
    assert!(flagged_active(&s, "Axis"), "Undo restores the flag with the geometry");
}

#[test]
fn anchor_edits_keep_the_parent_and_child_reflections_through_undo_and_reopen() {
    use photocraft_engine_core::{DocState, symmetry_cmds::resolve_stroke};
    use photocraft_paint::StrokePoint;

    fn copies(st: &DocState) -> Vec<i32> {
        let symmetry = resolve_stroke(st, st.active_layer, [40., 150.]).unwrap().unwrap();
        let passes = symmetry.reflected_passes(&[StrokePoint::new(40., 150., 1.)]);
        let mut xs: Vec<_> = passes.iter().map(|pass| pass[0].x.round() as i32).collect();
        xs.sort_unstable();
        xs
    }

    let mut s = crate::session();
    s.execute("file.new", json!({"width":400,"height":300})).unwrap();
    let parent = s.execute("paint.setSymmetry", json!({"mode":"vertical","center":[180,150],"history":true})).unwrap();
    let child = s
        .execute("paint.setSymmetry", json!({"mode":"vertical","center":[90,150],"history":true,"add":true,"parent":"explicit","parentRuler":parent["path"]}))
        .unwrap();
    // Moving both anchors of the parent carries the child to x=100. Editing the child alone leaves the parent at x=190.
    s.execute("path.moveAnchors", json!({"name":parent["path"],"anchors":[[0,0],[0,1]],"move":[10,0]})).unwrap();
    assert_eq!(copies(s.active().unwrap()), [160, 220, 340]);
    s.execute("path.moveAnchors", json!({"name":child["path"],"anchors":[[0,0],[0,1]],"move":[-5,0]})).unwrap();
    let nested = [150, 230, 340];
    assert_eq!(copies(s.active().unwrap()), nested);
    s.execute("path.deleteAnchor", json!({"name":child["path"],"subpath":0,"knot":1})).unwrap();
    assert_eq!(copies(s.active().unwrap()), [340]);
    assert!(s.undo());
    assert_eq!(copies(s.active().unwrap()), nested);
    let bytes = photocraft_format::save_to_bytes(&s.active().unwrap().doc, &Default::default()).unwrap();
    let reopened = DocState::new(photocraft_format::load_from_bytes(&bytes).unwrap(), None);
    assert_eq!(copies(&reopened), nested);
}
