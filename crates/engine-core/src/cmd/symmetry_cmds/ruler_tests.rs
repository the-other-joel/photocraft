//! Saved rulers can move and leave the active set independently.
use super::{DocState, Session, StrokePoint, json};

fn pair() -> (Session, String, String) {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": 100, "height": 80})).unwrap();
    let first = s.execute("paint.setSymmetry", json!({"mode": "vertical", "center": [40, 40], "history": true})).unwrap();
    let second = s.execute("paint.setSymmetry", json!({"mode": "horizontal", "center": [50, 35], "history": true, "add": true})).unwrap();
    (s, first["path"].as_str().unwrap().to_owned(), second["path"].as_str().unwrap().to_owned())
}

/// Every expected copy of a dab at (30, 20), regardless of pass order.
fn mirrors(st: &DocState, expected: &[[f64; 2]]) {
    let sym = st.symmetry.as_ref().unwrap();
    let passes = sym.reflected_passes(&[StrokePoint::new(30.0, 20.0, 1.0)]);
    assert_eq!(sym.mirror_count(), passes.len(), "the live brush needs one buffer per pass");
    assert_eq!(passes.len(), expected.len());
    for &[x, y] in expected {
        assert!(passes.iter().any(|pass| (pass[0].x - x).abs() < 1e-6 && (pass[0].y - y).abs() < 1e-6), "missing ({x}, {y}) in {passes:?}");
    }
}

#[test]
fn turning_one_ruler_survives_history_and_reopening_and_a_crop_moves_both() {
    let (mut s, _, second) = pair();
    let original = [[50., 20.], [30., 50.]];
    mirrors(s.active().unwrap(), &original);
    // Turn y = 35 into x = 60, leaving the first ruler at x = 40.
    s.execute("paint.transformSymmetry", json!({"ruler": second, "matrix": [0, 1, -1, 0, 95, -15]})).unwrap();
    let turned = [[50., 20.], [90., 20.]];
    mirrors(s.active().unwrap(), &turned);
    assert!(s.undo());
    mirrors(s.active().unwrap(), &original);
    assert!(s.redo());
    mirrors(s.active().unwrap(), &turned);
    s.execute("image.crop", json!({"x": 5, "y": 0, "width": 95, "height": 80})).unwrap();
    let cropped = [[40., 20.], [80., 20.]];
    mirrors(s.active().unwrap(), &cropped);
    let bytes = photocraft_format::save_to_bytes(&s.active().unwrap().doc, &Default::default()).unwrap();
    let reopened = DocState::new(photocraft_format::load_from_bytes(&bytes).unwrap(), None);
    mirrors(&reopened, &cropped);
}

#[test]
fn disabling_or_deleting_a_ruler_leaves_the_other_in_force() {
    let (mut s, first, second) = pair();
    s.execute("paint.symmetryDisable", json!({"name": first})).unwrap();
    mirrors(s.active().unwrap(), &[[30., 50.]]);
    s.execute("paint.symmetryFromPath", json!({"name": first, "add": true})).unwrap();
    mirrors(s.active().unwrap(), &[[50., 20.], [30., 50.]]);
    s.execute("path.delete", json!({"name": second})).unwrap();
    mirrors(s.active().unwrap(), &[[50., 20.]]);
    assert!(s.undo());
    mirrors(s.active().unwrap(), &[[50., 20.], [30., 50.]]);
    assert!(s.redo());
    mirrors(s.active().unwrap(), &[[50., 20.]]);
}

#[test]
fn last_used_follows_the_rulers_saved_names_and_current_geometry() {
    let (mut s, first, second) = pair();
    s.execute("path.rename", json!({"name": first, "to": "Left"})).unwrap();
    s.execute("paint.symmetryDisable", json!({})).unwrap();
    assert!(s.active().unwrap().symmetry.is_none());
    s.execute("path.rename", json!({"name": second, "to": "Across"})).unwrap();
    s.execute("path.set", json!({"name": "Across", "path": {"subpaths": [{"knots": [[0, 45], [100, 45]]}]}})).unwrap();
    s.execute("paint.symmetryLastUsed", json!({})).unwrap();
    mirrors(s.active().unwrap(), &[[50., 20.], [30., 70.]]);
    s.execute("path.set", json!({"name": "Left", "path": {"subpaths": [{"knots": [[45, 0], [45, 80]]}]}})).unwrap();
    mirrors(s.active().unwrap(), &[[60., 20.], [30., 70.]]);
}

#[test]
fn coincident_lines_give_one_copy_until_separated() {
    let (mut s, _, _) = pair();
    // The same line x = 40 with a different centre and reversed direction.
    let third = s.execute("paint.setSymmetry", json!({"mode": "vertical", "center": [40, 50], "rotation": 180, "history": true, "add": true})).unwrap();
    mirrors(s.active().unwrap(), &[[50., 20.], [30., 50.]]);
    s.execute("paint.transformSymmetry", json!({"ruler": third["path"], "matrix": [1, 0, 0, 1, 10, 0]})).unwrap();
    mirrors(s.active().unwrap(), &[[50., 20.], [30., 50.], [70., 20.]]);
}

#[test]
fn stale_targets_and_incompatible_additions_leave_the_active_ruler_and_history_alone() {
    let (mut s, first, second) = pair();
    s.execute("paint.symmetryDisable", json!({"name": second})).unwrap();
    let before = s.active().unwrap();
    let (doc, symmetry, steps) = (before.doc.clone(), before.symmetry.clone(), before.history.past_len());
    for (cmd, params) in [
        ("paint.transformSymmetry", json!({"ruler": second, "matrix": [1, 0, 0, 1, 10, 0]})),
        ("paint.symmetryDisable", json!({"name": second})),
        ("paint.symmetryFromPath", json!({"name": first, "add": true})),
        ("paint.setSymmetry", json!({"mode": "vertical", "add": true})),
        ("paint.setSymmetry", json!({"mode": "dual", "history": true, "add": true})),
        ("paint.setSymmetry", json!({"mode": "radial", "history": true, "add": true})),
        ("paint.setSymmetry", json!({"mode": "mandala", "history": true, "add": true})),
    ] {
        assert!(s.execute(cmd, params).is_err(), "{cmd} should refuse an invalid target or mode");
        let st = s.active().unwrap();
        assert_eq!((&st.doc, &st.symmetry, st.history.past_len()), (&doc, &symmetry, steps));
    }
}

#[test]
fn free_transform_path_updates_only_the_edited_ruler() {
    let (mut s, first, _) = pair();
    s.execute("path.transform", json!({"name":first, "translateX":5})).unwrap();
    mirrors(s.active().unwrap(), &[[60., 20.], [30., 50.]]);
    assert!(s.undo());
    mirrors(s.active().unwrap(), &[[50., 20.], [30., 50.]]);
    assert!(s.redo());
    mirrors(s.active().unwrap(), &[[60., 20.], [30., 50.]]);
}

#[test]
fn the_ruler_limit_does_not_create_an_extra_path_or_history_step() {
    let (mut s, first, _) = pair();
    let add = json!({"mode":"diagonal", "history":true, "add":true});
    for _ in 2..19 {
        s.execute("paint.setSymmetry", add.clone()).unwrap();
    }
    let st = s.active().unwrap();
    assert!(!super::can_extend_rulers(st));
    let before = (st.doc.clone(), st.history.past_len());
    assert!(s.execute("paint.setSymmetry", add.clone()).is_err());
    let st = s.active().unwrap();
    assert_eq!((st.doc.clone(), st.history.past_len()), before);
    s.execute("paint.symmetryDisable", json!({"name":first})).unwrap();
    assert!(super::can_extend_rulers(s.active().unwrap()));
    s.execute("paint.setSymmetry", add).unwrap();
}

#[test]
fn last_used_follows_an_undone_rename_while_the_group_was_off() {
    let (mut s, first, _) = pair();
    s.execute("paint.symmetryDisable", json!({})).unwrap();
    s.execute("path.rename", json!({"name":first, "to":"Across"})).unwrap();
    assert!(s.undo());
    s.execute("paint.symmetryLastUsed", json!({})).unwrap();
    mirrors(s.active().unwrap(), &[[50., 20.], [30., 50.]]);
}

#[test]
fn a_ruler_edited_into_a_loop_does_not_reappear_as_an_active_path() {
    let (mut s, first, second) = pair();
    s.execute("path.set", json!({"name":first, "path":{"subpaths":[{"knots":[[10,20],[50,30],[10,20]]}]}})).unwrap();
    mirrors(s.active().unwrap(), &[[30., 50.]]);
    s.execute("path.delete", json!({"name":second})).unwrap();
    let st = s.active().unwrap();
    assert!(st.symmetry.is_none());
    assert!(super::active_in(&st.doc).is_none());
}
