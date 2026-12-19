//! Rulers follow the pixels on screen without editing the saved paths until commit.
use crate::{PhotocraftApp, state::FreeTransform};
use photocraft_algo::transform::Homography;
use photocraft_doc::LayerId;
use photocraft_engine::{
    DocState,
    symmetry_cmds::{RulerGuide, ruler_guides, ruler_guides_with},
    transform_cmds::{box_targets, preview_ruler},
};

fn layer_box(app: &PhotocraftApp) -> Option<&FreeTransform> {
    app.ui.transform.as_ref().filter(|t| !t.selection && t.path.is_none() && t.target.is_none() && t.content_aware.is_none() && t.session.warp().is_none())
}

pub(super) fn active(app: &PhotocraftApp) -> bool {
    (layer_box(app).is_some() || crate::move_ui::showing(app))
        && app
            .session
            .active()
            .is_some_and(|st| st.doc.paths.iter().any(|p| p.symmetry.as_ref().is_some_and(|s| s.active && s.ruler.as_ref().is_some_and(|r| r.owner.is_some()))))
}

fn transform(app: &PhotocraftApp, st: &DocState) -> Option<(Vec<LayerId>, Homography)> {
    let t = layer_box(app)?;
    let ids = crate::transform_tool::moving_layers(t);
    let ids = if t.layers.is_empty() { box_targets(&st.doc, &ids) } else { ids };
    let h = Homography::rect_to_quad(t.rect_array(), t.quad_array())?;
    // A placed smart object's box starts in source coordinates.
    Some((ids, t.placed.map_or(h, |placed| h.mul(&placed.inverse))))
}

pub(super) fn guides(app: &PhotocraftApp, st: &DocState) -> Vec<RulerGuide> {
    if !active(app) {
        return ruler_guides(st, st.active_layer);
    }
    let transform = transform(app, st);
    let mut moving = Vec::new();
    for path in &st.doc.paths {
        let Some(sym) = path.symmetry.as_ref().filter(|s| s.active) else { continue };
        let Some(owner) = sym.ruler.as_ref().and_then(|r| r.owner) else { continue };
        let preset = if let Some((ids, h)) = &transform {
            preview_ruler(&st.doc, path, Some(ids), h)
        } else {
            use photocraft_engine::layer_multi_cmds::{MoveAim, moves_mask_alone};
            let aim = if app.vector_mask_targeted() { MoveAim::VectorMask } else { MoveAim::from(app.layer_mask_targeted()) };
            if st.doc.layer(owner).is_some_and(|l| moves_mask_alone(l, aim)) {
                continue;
            }
            let Some((dx, dy)) = crate::move_ui::shown_layer_offset(app, st.doc.id, st.revision, owner) else { continue };
            let h = Homography([1., 0., f64::from(dx), 0., 1., f64::from(dy), 0., 0., 1.]);
            // A whole-layer Move translates all pixels even when carrying a selection.
            preview_ruler(&st.doc, path, None, &h)
        };
        if let Some(preset) = preset {
            moving.push((path.name.as_str(), owner, preset));
        }
    }
    let map = |name: &str, preset| moving.iter().find(|m| m.0 == name).map_or(preset, |m| m.2);
    let mut guides = ruler_guides_with(st, st.active_layer, map);
    // A folder can be selected instead of the layer owning a local ruler. Include
    // that layer's moving guides too, without repeating the folder guides.
    for &(name, owner, _) in &moving {
        if !guides.iter().any(|g| g.name == name) {
            guides.extend(ruler_guides_with(st, Some(owner), map).into_iter().filter(|g| g.name == name));
        }
    }
    guides
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform_tool;
    use craft::behavior::kurbo::Vec2;
    use serde_json::json;

    #[test]
    fn a_folder_box_previews_the_child_and_reflection_without_committing_them() {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.session.execute("file.new", json!({"width":100,"height":100})).unwrap();
        app.sync_views();
        app.ui.tool = crate::state::Tool::Move;
        let layer = app.session.execute("layer.new.layer", json!({})).unwrap()["layer"].as_u64().unwrap();
        app.session
            .edit("Paint", |doc, _| {
                doc.layer_mut(LayerId(layer)).unwrap().surface_mut().unwrap().fill_rect(photocraft_geom::Rect::new(10, 10, 30, 30), &[1., 0., 0., 1.]);
                Ok(())
            })
            .unwrap();
        let group = app.session.execute("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap();
        for (owner, x, add) in [(group, 50, false), (layer, 30, true)] {
            app.session.execute("paint.setSymmetry", json!({"history":true,"mode":"vertical","center":[x,50],"owner":owner,"add":add})).unwrap();
        }
        let before = app.session.active().unwrap().doc.clone();
        let ctx = app.ctx().clone();
        transform_tool::begin(&mut app, &ctx).unwrap();
        app.ui.transform.as_mut().unwrap().edit_box(|b| *b = b.moved(Vec2::new(2., 0.)));
        assert!(active(&app));
        let moving = guides(&app, app.session.active().unwrap());
        for x in [32., 52., 72.] {
            assert!(moving.iter().any(|g| (g.preset.center[0] - x).abs() < 1e-7), "missing {x} in {moving:?}");
        }
        transform_tool::cancel(&mut app);
        assert!(!active(&app));
        assert_eq!(app.session.active().unwrap().doc.paths, before.paths);
    }
}
