//! A layer transform carries every attached axis once, including hidden and disabled
//! axes. Ruler parentage only comes into play when drawing or editing a ruler itself.
use super::{Affine, Document, Homography, LayerId, Result, Session, moves_whole};
use crate::symmetry_cmds::{PaintingSymmetry, active_in, local_ruler_map, preset_of_path, remember_step, ruler_pose};
use photocraft_doc::{NamedPath, Path, layer_tree::LayerTree, live_symmetry};
use photocraft_paint::symmetry::PresetSymmetry;
use std::collections::HashMap;

fn owner(named: &NamedPath) -> Option<LayerId> {
    named.symmetry.as_ref()?.ruler.as_ref()?.owner
}

/// A moving folder carries its whole subtree. Walk the layer tree, never the
/// symmetry tree, so moving a child cannot move an inherited guide.
fn carried_by<T>(layers: &LayerTree, named: &NamedPath, target: impl FnMut(LayerId) -> Option<T>) -> Option<T> {
    carried_drawing(layers, owner(named)?, target)
}

fn mapped(named: &NamedPath, h: &Homography) -> Result<(Path, Option<PresetSymmetry>)> {
    // A disabled path can already be degenerate. Never lose a previously valid
    // axis by taking its center outside the coordinates supported by the brush.
    let Some(old) = live_symmetry::preset(named) else {
        return Ok((crate::vector_cmds::map_path(&named.path, Some(h), None)?, None));
    };
    let invalid = || crate::EngineError::Other(format!("the transform would collapse ruler \"{}\" or move it outside the supported range", named.name));
    let regular;
    let map = if old.axes > 1 {
        // Take the turn at the actual center even for perspective edits. A circle
        // stays a circle, using a uniform scale with the same local area change.
        let local = local_ruler_map(h, old.center).ok_or_else(invalid)?;
        let new = PaintingSymmetry::Preset(old, None).transform(&local).and_then(|s| s.preset()).ok_or_else(invalid)?;
        let scale = local.determinant().abs().sqrt();
        regular = crate::smart_cmds::affine_homography(&ruler_pose(old, new, scale));
        &regular
    } else {
        h
    };
    let path = crate::vector_cmds::map_path(&named.path, Some(map), None)?;
    let after = preset_of_path(old.mode, &path).ok_or_else(invalid)?;
    Ok((path, Some(after)))
}

/// A reflected owner reverses which side of a directed line contains its
/// source pixels, and the order of the sectors around a wheel.
pub(crate) fn reversed(named: &NamedPath, h: &Homography) -> bool {
    live_symmetry::preset(named).and_then(|p| local_ruler_map(h, p.center)).is_some_and(|a| a.determinant() < 0.0)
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
    if doc.drawing_rulers.is_empty() && !doc.paths.iter().any(|p| owner(p).is_some()) {
        return Ok(());
    }
    let roots: std::collections::HashSet<_> = ids.iter().copied().filter(|&id| whole(doc, id)).collect();
    for r in &mut doc.drawing_rulers {
        if r.owner.is_some_and(|owner| carried_drawing(&doc.layers, owner, |i| roots.contains(&i).then_some(())).is_some()) {
            let center =
                r.projection(&doc.perspectives).map_err(crate::EngineError::Other)?.and_then(|p| p.project(r.geometry.center)).unwrap_or(r.geometry.center);
            let a = local_ruler_map(h, center).ok_or_else(|| crate::EngineError::Other("Drawing ruler transform is singular".into()))?;
            r.transform(a).map_err(crate::EngineError::Other)?;
            r.projected_outline(&doc.perspectives).map_err(crate::EngineError::Other)?;
        }
    }
    let mut flips = Vec::new();
    for named in &mut doc.paths {
        if carried_by(&doc.layers, named, |id| roots.contains(&id).then_some(())).is_some() {
            if reversed(named, h) {
                flips.push(named.name.clone());
            }
            replace(named, h)?;
        }
    }
    live_symmetry::flip_regions(doc, &flips);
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

fn carried_drawing<T>(layers: &LayerTree, owner: LayerId, mut f: impl FnMut(LayerId) -> Option<T>) -> Option<T> {
    let index = layers.index();
    std::iter::successors(Some(owner), |&id| index.parent(id)).take(photocraft_doc::MAX_GROUP_DEPTH + 1).find_map(&mut f)
}

pub(crate) fn translates_any(doc: &Document, ids: &[LayerId]) -> bool {
    if doc.drawing_rulers.iter().any(|r| r.owner.is_some_and(|owner| carried_drawing(&doc.layers, owner, |id| ids.contains(&id).then_some(())).is_some())) {
        return true;
    }
    doc.paths.iter().any(|p| carried_by(&doc.layers, p, |id| ids.contains(&id).then_some(())).is_some())
}

pub(crate) fn translate(doc: &mut Document, moves: &[(LayerId, i32, i32)]) -> Result<()> {
    if doc.drawing_rulers.is_empty() && !doc.paths.iter().any(|p| owner(p).is_some()) {
        return Ok(());
    }
    // Alignment and distribution can give each moving root a different delta.
    let shifts: HashMap<_, _> = moves.iter().map(|&(id, dx, dy)| (id, (dx, dy))).collect();
    for r in &mut doc.drawing_rulers {
        if let Some(&(dx, dy)) = r.owner.and_then(|owner| carried_drawing(&doc.layers, owner, |id| shifts.get(&id))) {
            r.transform(Affine::translate(dx.into(), dy.into())).map_err(crate::EngineError::Other)?;
            r.projected_outline(&doc.perspectives).map_err(crate::EngineError::Other)?;
        }
    }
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

    #[test]
    fn stretching_the_owner_keeps_a_regular_ruler_in_preview_and_on_the_saved_path() {
        for mode in ["dual", "radial", "mandala"] {
            let (mut s, group, _) = drawing();
            let name = s.active().unwrap().doc.paths[1].name.clone();
            s.execute("paint.configureRuler", json!({"ruler":name, "mode":mode, "rotation":33})).unwrap();
            let a = Affine { m: [1.5, 0.0, 0.2, 0.5, 0., 10.] };
            let before = s.active().unwrap().doc.clone();
            let preview = preview_ruler(&before, &before.paths[1], Some(&[group]), &crate::smart_cmds::affine_homography(&a)).unwrap();
            s.execute("edit.transform", json!({"layer":group.0,"matrix":a.m})).unwrap();
            let st = s.active().unwrap();
            let named = &st.doc.paths[1];
            let after = live_symmetry::preset(named).unwrap();
            assert_eq!(preview, after);
            // The child's own center at (30,50) must follow the full affine transform.
            assert!((after.center[0] - 55.).hypot(after.center[1] - 35.) < 1e-7);
            assert!(crate::symmetry_cmds::draws(&after, named), "{mode} must stay evenly spaced after stretching a folder");
            assert_eq!(st.symmetry, active_in(&st.doc));
            assert!(s.undo());
            assert_eq!(s.active().unwrap().doc, before);
        }
    }

    #[test]
    fn a_live_wedge_follows_a_flipped_folder_and_whole_canvas() {
        let (mut s, group, _) = drawing();
        let name = s.active().unwrap().doc.paths[0].name.clone();
        s.execute("paint.configureRuler", json!({"ruler": name,"mode":"radial","axes":4})).unwrap();
        s.execute("layer.liveSymmetry", json!({"layer":group.0, "region":{"sector":1}})).unwrap();
        let source = |s: &Session, x: f64| {
            let maps = live_symmetry::placements(&s.active().unwrap().doc, group).unwrap();
            maps[0].includes(photocraft_geom::Point::new(x, 30.))
        };
        assert!(source(&s, 60.) && !source(&s, 40.));
        s.execute("edit.transform", json!({"layer":group.0, "matrix":[-1,0,0,1,100,0]})).unwrap();
        assert!(source(&s, 40.) && !source(&s, 60.));
        s.execute("image.imageRotation.flipCanvasHorizontal", json!({})).unwrap();
        assert!(source(&s, 60.) && !source(&s, 40.));
        assert!(s.undo());
        assert!(source(&s, 40.) && !source(&s, 60.));
    }
}
