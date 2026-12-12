//! A layer transform carries every attached axis once, including hidden and disabled
//! axes. Ruler parentage only comes into play when drawing or editing a ruler itself.
use super::{Affine, Document, Homography, LayerId, Result, Session, moves_whole};
use crate::symmetry_cmds::{active_in, preset_of_path, remember_step};
use photocraft_doc::{NamedPath, Path, layer_tree::LayerTree};
use photocraft_paint::symmetry::{PresetSymmetry, SymmetryMode};
use std::collections::HashMap;

fn owner(named: &NamedPath) -> Option<LayerId> {
    named.symmetry.as_ref()?.ruler.as_ref()?.owner
}

/// A moving folder carries its whole subtree. Walk the layer tree, never the
/// symmetry tree, so moving a child cannot move an inherited guide.
fn carried_by<T>(layers: &LayerTree, named: &NamedPath, target: impl FnMut(LayerId) -> Option<T>) -> Option<T> {
    let owner = owner(named)?;
    let index = layers.index();
    std::iter::successors(Some(owner), |&id| index.parent(id)).take(photocraft_doc::MAX_GROUP_DEPTH + 1).find_map(target)
}

fn mapped(named: &NamedPath, h: &Homography) -> Result<(Path, Option<PresetSymmetry>)> {
    let path = crate::vector_cmds::map_path(&named.path, Some(h), None)?;
    let preset = |p: &Path| {
        let mode = SymmetryMode::from_id(named.symmetry.as_ref()?.preset.as_deref()?)?;
        preset_of_path(mode, p)
    };
    let after = preset(&path);
    // A disabled path can already be degenerate. Never lose a previously valid
    // axis by taking its centre outside the coordinates supported by the brush.
    if after.is_none() && preset(&named.path).is_some() {
        return Err(crate::EngineError::Other(format!("the transform would move ruler \"{}\" outside the supported range", named.name)));
    }
    Ok((path, after))
}

pub(crate) fn replace(named: &mut NamedPath, h: &Homography) -> Result<()> {
    named.path = mapped(named, h)?.0;
    named.psd_raw = None;
    Ok(())
}

/// A partial pixel transform moves the selection. Groups always move as a unit.
fn whole(doc: &Document, id: LayerId) -> bool {
    doc.selection.is_none() || doc.layer(id).is_some_and(moves_whole)
}

pub(crate) fn transform(doc: &mut Document, ids: &[LayerId], h: &Homography) -> Result<()> {
    if !doc.paths.iter().any(|p| owner(p).is_some()) {
        return Ok(());
    }
    let roots: std::collections::HashSet<_> = ids.iter().copied().filter(|&id| whole(doc, id)).collect();
    for named in &mut doc.paths {
        if carried_by(&doc.layers, named, |id| roots.contains(&id).then_some(())).is_some() {
            replace(named, h)?;
        }
    }
    Ok(())
}

/// The Free Transform overlay and the committed transform use the same mapped
/// path, including the change in direction under non-uniform scaling or a flip.
/// Pass `None` for a Move preview known to carry this ruler's owner as a whole.
pub fn preview_ruler(doc: &Document, named: &NamedPath, ids: Option<&[LayerId]>, h: &Homography) -> Option<PresetSymmetry> {
    if let Some(ids) = ids {
        carried_by(&doc.layers, named, |id| (ids.contains(&id) && whole(doc, id)).then_some(()))?;
    }
    mapped(named, h).ok()?.1
}

pub(crate) fn translates_any(doc: &Document, ids: &[LayerId]) -> bool {
    doc.paths.iter().any(|p| carried_by(&doc.layers, p, |id| ids.contains(&id).then_some(())).is_some())
}

pub(crate) fn translate(doc: &mut Document, moves: &[(LayerId, i32, i32)]) -> Result<()> {
    if !doc.paths.iter().any(|p| owner(p).is_some()) {
        return Ok(());
    }
    // Alignment and distribution can give each moving root a different delta.
    let shifts: HashMap<_, _> = moves.iter().map(|&(id, dx, dy)| (id, (dx, dy))).collect();
    for named in &mut doc.paths {
        if let Some(&(dx, dy)) = carried_by(&doc.layers, named, |id| shifts.get(&id))
            && (dx, dy) != (0, 0)
        {
            let a = Affine::translate(f64::from(dx), f64::from(dy));
            replace(named, &crate::smart_cmds::affine_homography(&a))?;
        }
    }
    Ok(())
}

/// Update the current history entry after the edit, including background jobs.
/// The previous entry already holds the pre-edit geometry, even where moving an
/// artboard also shifted the document origin.
pub(crate) fn refresh(s: &mut Session) {
    let Some(st) = s.active() else { return };
    if st.symmetry.as_ref().and_then(|sym| sym.bound_path()).is_none()
        || !st.doc.paths.iter().any(|p| owner(p).is_some() && p.symmetry.as_ref().is_some_and(|sym| sym.active))
    {
        return;
    }
    let after = active_in(&st.doc);
    if st.symmetry != after
        && let Some(st) = s.active_mut()
    {
        st.symmetry = after.clone();
        remember_step(st, None, None, after);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symmetry_cmds::ruler_guides;
    use photocraft_geom::Rect;
    use serde_json::json;

    fn drawing() -> (Session, LayerId, LayerId) {
        let mut s = crate::session();
        s.execute("file.new", json!({"width": 100, "height": 100})).unwrap();
        let paint = LayerId(s.execute("layer.new.layer", json!({})).unwrap()["layer"].as_u64().unwrap());
        s.edit("Paint", |doc, _| {
            doc.layer_mut(paint).unwrap().surface_mut().unwrap().fill_rect(Rect::new(10, 20, 30, 40), &[1., 0., 0., 1.]);
            Ok(())
        })
        .unwrap();
        let group = LayerId(s.execute("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap());
        for (owner, x, add) in [(group, 50, false), (paint, 30, true)] {
            s.execute("paint.setSymmetry", json!({"history":true,"mode":"vertical","center":[x,50],"owner":owner.0,"add":add})).unwrap();
        }
        (s, group, paint)
    }

    fn check(s: &Session, layer: LayerId, centers: [[f64; 2]; 3]) {
        let st = s.active().unwrap();
        let guides = ruler_guides(st, Some(layer));
        assert_eq!(guides.len(), centers.len());
        for [x, y] in centers {
            assert!(guides.iter().any(|g| (g.preset.center[0] - x).hypot(g.preset.center[1] - y) < 1e-7), "missing ({x}, {y}) in {guides:?}");
        }
        assert_eq!(st.symmetry, active_in(&st.doc), "active axes must agree with what reopening the saved paths gives");
    }

    #[test]
    fn moving_a_folder_or_just_its_paint_updates_virtual_guides_and_history() {
        let (mut s, group, paint) = drawing();
        let before = s.active().unwrap().doc.clone();
        let preview = crate::layer_multi_cmds::moved(&before, &[group], 2, 0).unwrap();
        s.execute("layer.translate", json!({"layer":group.0,"dx":2})).unwrap();
        let moved = [[52., 50.], [32., 50.], [72., 50.]];
        check(&s, paint, moved);
        assert_eq!(preview.paths, s.active().unwrap().doc.paths);
        assert!(s.undo());
        assert_eq!(s.active().unwrap().doc, before);
        check(&s, paint, [[50., 50.], [30., 50.], [70., 50.]]);
        assert!(s.redo());
        check(&s, paint, moved);
        assert!(s.undo());
        s.execute("layer.translate", json!({"layer":paint.0,"dx":2})).unwrap();
        check(&s, paint, [[50., 50.], [32., 50.], [68., 50.]]);
    }

    #[test]
    fn a_selected_fragment_leaves_rulers_but_a_folder_and_its_child_transform_them_once() {
        let (mut s, group, paint) = drawing();
        s.execute("select.rect", json!({"x":0,"y":0,"width":20,"height":40})).unwrap();
        s.execute("edit.transform", json!({"layer":paint.0, "dx": 5})).unwrap();
        check(&s, paint, [[50., 50.], [30., 50.], [70., 50.]]);
        // Swap axes, scale and translate. The reflected ruler must now be horizontal too.
        s.execute("edit.transform", json!({"layers":[group.0,paint.0],"matrix":[0,0.5,1,0,10,20]})).unwrap();
        check(&s, paint, [[60., 45.], [60., 35.], [60., 55.]]);
        assert!(ruler_guides(s.active().unwrap(), Some(paint)).iter().all(|g| g.preset.directions()[0][1].abs() < 1e-7));
        assert!(s.undo());
        check(&s, paint, [[50., 50.], [30., 50.], [70., 50.]]);
    }

    #[test]
    fn a_board_move_and_a_canvas_origin_shift_share_one_history_step() {
        let mut s = crate::session();
        s.execute("file.new", json!({"width":100,"height":100})).unwrap();
        let board = LayerId(s.execute("layer.new.artboard", json!({"rect":[10,10,40,40]})).unwrap()["layer"].as_u64().unwrap());
        s.execute("paint.setSymmetry", json!({"mode":"vertical","center":[30,30],"owner":board.0,"history":true})).unwrap();
        let axis = |s: &Session| ruler_guides(s.active().unwrap(), Some(board))[0].preset.center;
        let initial = axis(&s);
        s.execute("layer.artboard.set", json!({"layer":board.0, "x":-15})).unwrap();
        // Move left 25, then fit the canvas by shifting everything right 15.
        assert!((axis(&s)[0] - initial[0] + 10.).abs() < 1e-7);
        assert!(s.undo());
        assert_eq!(axis(&s), initial);
    }
}
