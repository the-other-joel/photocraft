//! Live symmetry is saved on a placed layer. Shared smart contents and their
//! independent placement transforms remain the only editable sources.
use super::{CommandSpec, Document, EngineError, LayerId, Result, Session, Value, json};
use crate::{smart_cmds, transform_cmds};
use photocraft_algo::transform::Interp;
use photocraft_doc::{
    Layer, LayerContent, LiveRegion,
    live_symmetry::{self, Placement},
};
use photocraft_geom::Affine;

fn bad(message: &str) -> EngineError {
    EngineError::Other(message.to_owned())
}
fn open(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "No document".to_owned())
}

pub(super) fn configure_spec() -> CommandSpec {
    CommandSpec {
        id: "layer.liveSymmetry",
        label: "Live Symmetry",
        menu: &[],
        shortcut: None,
        params: r#"{"layer":id?,"enabled":bool?,"ruler":name|null?,"inherit":bool?,"selectable":bool?,"region":"entire|left|right"|{"sector":n}?} Set live folder or Smart Object reflections. A quadrant or sector is numbered clockwise from 1. Omit settings to inspect. A null ruler selects automatically. The response lists source-first document transforms."#,
        run: configure,
        enabled: open,
        journal: true,
    }
}
pub(super) fn expand_spec() -> CommandSpec {
    CommandSpec {
        id: "layer.expandSymmetry",
        label: "Convert Reflections to Layers",
        menu: &[],
        shortcut: None,
        params: r#"{"layer":id?,"instance":index?,"independent":bool?} Extract the selected reflection (1-based) or all as layers. Shared Smart Object contents are preserved unless independent is true."#,
        run: expand,
        enabled: open,
        journal: true,
    }
}
pub(super) fn transform_spec() -> CommandSpec {
    CommandSpec {
        id: "layer.transformReflection",
        label: "Transform Reflection",
        menu: &[],
        shortcut: None,
        params: r#"{"layer":id?,"instance":index,"matrix":[a,b,c,d,x,y]} Transform through a selectable reflection (1-based) using a document-space affine map."#,
        run: transform,
        enabled: open,
        journal: true,
    }
}

fn target(s: &Session, p: &Value) -> Result<LayerId> {
    let st = s.active().ok_or(EngineError::NoDocument)?;
    let id = crate::commands::explicit_layer(s, p)?.or(st.active_layer).ok_or_else(|| bad("Select a folder or Smart Object"))?;
    let layer = st.doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    if !live_symmetry::supported(layer) {
        return Err(bad("Live symmetry requires a folder or Smart Object"));
    }
    Ok(id)
}

fn describe(doc: &Document, id: LayerId) -> Result<Value> {
    let layer = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let maps = live_symmetry::placements(doc, id).map_err(EngineError::Other)?;
    let placements: Vec<Value> = maps.iter().enumerate().map(|(n, p)| json!({"instance":n,"matrix":p.map.m,"axes":p.key})).collect();
    Ok(json!({"layer":id.0,"enabled":layer.live_symmetry.is_some(),"settings":layer.live_symmetry,
              "waitingForRuler":layer.live_symmetry.is_some() && maps.is_empty(),"placements":placements}))
}

fn flag(p: &Value, key: &str, fallback: bool) -> Result<bool> {
    p.get(key).map_or(Ok(fallback), |v| v.as_bool().ok_or_else(|| bad(&format!("{key} must be true or false"))))
}

fn configure(s: &mut Session, p: &Value) -> Result<Value> {
    let id = target(s, p)?;
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let layer = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    if !["enabled", "ruler", "inherit", "selectable", "region"].iter().any(|key| p.get(*key).is_some()) {
        return describe(doc, id);
    }
    let mut options = layer.live_symmetry.clone().unwrap_or_default();
    if let Some(v) = p.get("ruler") {
        let choice = if v.is_null() {
            None
        } else {
            let name = v.as_str().ok_or_else(|| bad("Select a ruler or Automatic"))?;
            if !doc.paths.iter().any(|p| p.name == name && live_symmetry::is_ruler(p)) {
                return Err(bad("Select an existing ruler"));
            }
            Some(name.to_owned())
        };
        if options.ruler != choice {
            options.excluded.clear()
        }
        options.ruler = choice;
    }
    if let Some(region) = p.get("region") {
        options.region = serde_json::from_value(region.clone()).map_err(|_| bad("Choose entire, left, right or a numbered sector"))?;
    }
    options.inherit = flag(p, "inherit", options.inherit)?;
    options.selectable = flag(p, "selectable", options.selectable)?;
    let requested = p.get("region").map(|_| options.region);
    let next = flag(p, "enabled", true)?.then_some(options);
    if next == layer.live_symmetry {
        return describe(doc, id);
    }
    if layer.locks.all {
        return Err(bad("Unlock this layer before changing live symmetry"));
    }
    s.edit("Live Symmetry", |doc, _| {
        doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?.live_symmetry = next;
        if let Some(region) = requested {
            let maps = live_symmetry::placements(doc, id).map_err(EngineError::Other)?;
            if maps.first().is_some_and(|m| m.region != region) || (matches!(region, LiveRegion::Sector(_)) && maps.is_empty()) {
                return Err(bad("Choose a valid source region for the active live ruler"));
            }
        } else {
            live_symmetry::reset_invalid_regions(doc);
        }
        describe(doc, id)
    })
}

fn number(v: &Value) -> Result<usize> {
    v.as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| *n > 0).ok_or_else(|| bad("Choose a reflection by its positive instance number"))
}

/// Resolve the source-first instance number advertised by the live settings.
pub fn instance_map(doc: &Document, id: LayerId, index: usize) -> Result<Placement> {
    live_symmetry::placements(doc, id).map_err(EngineError::Other)?.into_iter().nth(index).ok_or_else(|| bad("This reflection is no longer available"))
}

/// Map a transform on the reflection back to the source. A guide owned by
/// the moved subtree is itself carried along and therefore cancels out.
pub fn source_transform(doc: &Document, id: LayerId, placement: &Placement, change: Affine) -> Result<Affine> {
    let mut fixed = Affine::IDENTITY;
    for step in &placement.key {
        let p = doc.paths.iter().find(|p| p.name == step.name()).ok_or_else(|| bad("The reflection's ruler is missing"))?;
        if let Some(owner) = p.symmetry.as_ref().and_then(|s| s.ruler.as_ref()).and_then(|r| r.owner)
            && std::iter::successors(Some(owner), |&i| doc.layers.index().parent(i)).take(photocraft_doc::MAX_GROUP_DEPTH + 1).any(|i| i == id)
        {
            continue;
        }
        fixed = step.transform(p).ok_or_else(|| bad("Invalid reflection axis"))?.mul(&fixed);
    }
    let inv = fixed.inverse().ok_or_else(|| bad("Invalid reflection"))?;
    Ok(inv.mul(&change).mul(&fixed))
}

fn move_layer(doc: &mut Document, id: LayerId, m: Affine) -> Result<()> {
    if transform_cmds::locked_for_transform(doc, id) {
        return Err(bad("Unlock the layer before transforming it"));
    }
    if !m.m.iter().all(|x| x.is_finite() && x.abs() <= 1e9) || m.inverse().is_none() {
        return Err(bad("Invalid transform matrix"));
    }
    transform_cmds::transform_by(doc, id, m, Interp::Bicubic)?;
    transform_cmds::owned_rulers::transform(doc, &[id], &smart_cmds::affine_homography(&m))
}

fn transform(s: &mut Session, p: &Value) -> Result<Value> {
    let id = target(s, p)?;
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let place = instance_map(doc, id, number(&p["instance"])?)?;
    if !doc.layer(id).and_then(|l| l.live_symmetry.as_ref()).is_some_and(|o| o.selectable) {
        return Err(bad("Turn on Select reflections before editing a reflection"));
    }
    let m = serde_json::from_value::<[f64; 6]>(p["matrix"].clone()).map_err(|_| bad("Provide a six-number affine matrix"))?;
    let map = source_transform(doc, id, &place, Affine { m })?;
    let reply = s.edit("Transform Reflection", |doc, _| {
        move_layer(doc, id, map)?;
        describe(doc, id)
    })?;
    transform_cmds::owned_rulers::refresh(s);
    Ok(reply)
}

fn independent(layer: &mut Layer) -> Result<()> {
    if matches!(layer.content, LayerContent::Smart(_)) {
        smart_cmds::make_independent(layer)?
    }
    if let Some(children) = layer.children_mut() {
        for child in children {
            independent(child)?
        }
    }
    Ok(())
}

// After removing a live wrapper its children may start inheriting its
// rulers. Mark the already separated placements on the inner bindings too.
fn preserve_inner_copies(doc: &mut Document, root: LayerId, outer: &[live_symmetry::Step]) -> Result<()> {
    if !doc.layer(root).is_some_and(Layer::is_group) {
        return Ok(());
    }
    let path = doc.path_of(root).ok_or(EngineError::NoLayer(root))?;
    let inner: Vec<_> =
        doc.walk().into_iter().filter(|(p, _, l)| p.starts_with(&path) && l.id != root && l.live_symmetry.is_some()).map(|(_, _, l)| l.id).collect();
    for id in inner {
        let maps = live_symmetry::placements(doc, id).map_err(EngineError::Other)?;
        if let Some(binding) = doc.layer_mut(id).and_then(|l| l.live_symmetry.as_mut()) {
            binding.excluded.extend(maps.into_iter().filter(|p| p.key.iter().any(|name| outer.contains(name))).map(|p| p.key));
        }
    }
    Ok(())
}

fn expand(s: &mut Session, p: &Value) -> Result<Value> {
    let id = target(s, p)?;
    let index = p.get("instance").map(number).transpose()?;
    let separate = flag(p, "independent", false)?;
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let layer = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let options = layer.live_symmetry.as_ref().ok_or_else(|| bad("Enable live symmetry first"))?;
    if options.region != LiveRegion::Entire {
        return Err(bad("Choose the entire source before converting reflections to layers"));
    }
    if layer.mask.is_some()
        || layer.vector_mask.is_some()
        || layer.clipped
        || layer.opacity != 1.
        || layer.fill_opacity != 1.
        || !layer.effects.items.is_empty()
    {
        return Err(bad("Move the mask, clipping, opacity or layer effects to a containing folder before extracting reflections"));
    }
    let placements = live_symmetry::placements(doc, id).map_err(EngineError::Other)?;
    let outer: Vec<_> = placements.iter().flat_map(|p| &p.key).chain(options.excluded.iter().flatten()).cloned().collect();
    let copies: Vec<_> = placements.into_iter().enumerate().skip(1).filter(|(i, _)| index.is_none_or(|n| *i == n)).map(|(_, p)| p).collect();
    if copies.is_empty() {
        return Err(bad("No matching active reflection to extract"));
    }
    let reply = s.edit("Convert Reflections to Layers", |doc, active| {
        let mut made = vec![];
        let mut below = id;
        for placement in &copies {
            let mut copy = doc.layer(id).ok_or(EngineError::NoLayer(id))?.duplicate();
            copy.live_symmetry = None;
            copy.link_group = None;
            copy.name = doc.copy_name(&copy.name);
            if separate {
                independent(&mut copy)?
            }
            // The compositor gives the original and earlier copies priority at overlaps.
            let child = doc.insert_below(Some(below), copy);
            // Retain internal ruler attachments of an extracted folder, without
            // adding another active guide for its outer reflection.
            if let Some(children) = doc.layer(id).and_then(Layer::children) {
                let src: Vec<_> = children.iter().map(|l| l.id).collect();
                let dst: Vec<_> = doc.layer(child).and_then(Layer::children).unwrap_or_default().iter().map(|l| l.id).collect();
                smart_cmds::copy_rulers(doc, &src, &dst)?;
            }
            move_layer(doc, child, placement.map)?;
            preserve_inner_copies(doc, child, &outer)?;
            made.push(child.0);
            below = child;
        }
        let source = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
        if index.is_none() {
            source.live_symmetry = None;
            preserve_inner_copies(doc, id, &outer)?;
        } else if let Some(binding) = &mut source.live_symmetry {
            binding.excluded.extend(copies.iter().map(|p| p.key.clone()));
        }
        *active = Some(below);
        Ok(json!({"layer":id.0,"created":made,"independent":separate}))
    })?;
    transform_cmds::owned_rulers::refresh(s);
    Ok(reply)
}
