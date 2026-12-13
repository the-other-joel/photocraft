//! Direct ruler edits move linked guides within the same history step. Whole
//! layer transforms use ownership instead and never enter this path.
use super::{
    DocState, Document, EngineError, PaintingSymmetry, PresetSymmetry, Result, Ruler, RulerGuide, hierarchy::settings, json, preset_map, ruler_guides_with,
    ruler_parent, rulers,
};
use photocraft_doc::Affine;
use std::collections::{HashMap, HashSet};

pub fn before_ruler_edit(doc: &Document, name: &str) -> Result<Option<Ruler>> {
    if matches!(name, "work" | "layer") {
        return Ok(None);
    }
    let Some(path) = doc.paths.iter().find(|p| p.name == name) else { return Ok(None) };
    if settings(path).is_some_and(|s| s.locked) {
        return Err(EngineError::Other("Unlock the ruler before moving it".into()));
    }
    Ok(rulers::saved(path))
}

pub fn carry_ruler_children(doc: &mut Document, before: Option<Ruler>) -> Result<()> {
    let Some(before) = before else { return Ok(()) };
    let Some(after) = doc.paths.iter().find(|p| p.name == before.name).and_then(rulers::saved) else { return Ok(()) };
    for (index, map, _) in child_moves(doc, before, after)? {
        let path = &mut doc.paths[index];
        path.path = path.path.transform(&map);
        path.psd_raw = None;
    }
    Ok(())
}

/// A display-only document for a pending ruler edit. The saved paths are the
/// compositor's inputs, including linked children whose guides may be hidden.
pub fn preview_live_ruler(doc: &Document, name: &str, params: &serde_json::Value) -> Option<Document> {
    if super::settings::has_geometry(params) {
        let mut preview = doc.clone();
        let index = preview.paths.iter().position(|p| p.name == name)?;
        super::settings::edit_geometry(&mut preview, index, params).ok()?;
        return Some(preview);
    }
    let before = before_ruler_edit(doc, name).ok()??;
    let map = preset_map(params, before.preset.center).ok()?;
    let moved = PaintingSymmetry::Preset(before.preset, None).transform(&map)?.preset()?;
    let mut preview = doc.clone();
    let named = preview.paths.iter_mut().find(|p| p.name == name)?;
    named.path = named.path.transform(&map);
    if !super::draws(&moved, named) {
        named.path = super::preset_path(&moved, [doc.size.width, doc.size.height])?;
    }
    named.psd_raw = None;
    carry_ruler_children(&mut preview, Some(before)).ok()?;
    Some(preview)
}

/// Preview a moving ruler and its descendants without cloning the document or
/// writing new paths on each frame of a drag.
pub fn preview_ruler_edit(st: &DocState, name: &str, rect: [f64; 4], quad: [[f64; 2]; 4]) -> Option<Vec<RulerGuide>> {
    let root = before_ruler_edit(&st.doc, name).ok()??;
    let map = preset_map(&json!({"rect":rect,"quad":quad}), root.preset.center).ok()?;
    let moved = PaintingSymmetry::Preset(root.preset, None).transform(&map)?.preset()?;
    let after = Ruler { name: name.to_owned(), preset: moved };
    let changes = child_moves(&st.doc, root, after).ok()?;
    Some(ruler_guides_with(st, st.active_layer, |target, preset| {
        if name == target {
            return moved;
        }
        changes.iter().find(|(i, _, _)| st.doc.paths[*i].name == target).map_or(preset, |(_, _, p)| *p)
    }))
}

/// Apply the parent's center displacement and turn independently. Rotate around
/// its original center, so a rotation keeps the child's offset in local space.
fn child_moves(doc: &Document, before: Ruler, after: Ruler) -> Result<Vec<(usize, Affine, PresetSymmetry)>> {
    let mut changes = Vec::new();
    if after.preset == before.preset {
        return Ok(changes);
    }
    let mut children: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, path) in doc.paths.iter().enumerate() {
        if settings(path).is_some()
            && let Some(parent) = ruler_parent(doc, &path.name)
        {
            children.entry(parent).or_default().push(idx);
        }
    }
    let mut seen = HashSet::new();
    let mut pending = vec![(before, after)];
    while let Some((old, new)) = pending.pop() {
        if !seen.insert(old.name.clone()) {
            return Err(EngineError::Other("Circular symmetry ruler relationship".into()));
        }
        let Some(indices) = children.remove(&old.name) else { continue };
        for index in indices {
            let path = &doc.paths[index];
            let (Some(r), Some(prev)) = (settings(path), rulers::saved(path)) else { continue };
            if !r.follow_position && !r.follow_rotation {
                continue;
            }
            let [x, y] = old.preset.center;
            let [u, v] = if r.follow_position { new.preset.center } else { [x, y] };
            let angle = if r.follow_rotation { (new.preset.rotation - old.preset.rotation).to_radians() } else { 0. };
            let map = Affine::translate(-x, -y).then(&Affine::rotate(angle)).then(&Affine::translate(u, v));
            let preset = PaintingSymmetry::Preset(prev.preset, None)
                .transform(&map)
                .and_then(|s| s.preset())
                .ok_or_else(|| EngineError::Other("A child ruler would leave the coordinate limits".into()))?;
            let next = Ruler { name: prev.name.clone(), preset };
            changes.push((index, map, preset));
            pending.push((prev, next));
        }
    }
    Ok(changes)
}
