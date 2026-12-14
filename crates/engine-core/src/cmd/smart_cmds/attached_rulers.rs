//! Rulers live in the document, while their owners and live bindings live in the
//! layer tree. Transfer both in the same history step as the owning layers.
use std::collections::{HashMap, HashSet};

use super::{Document, EngineError, Layer, LayerId, Result, other};
use crate::transform_cmds::owned_rulers;
use photocraft_doc::drawing::{DrawingRuler, MAX_RULERS};
use photocraft_doc::{NamedPath, RulerParent, RulerScope, RulerSettings, live_symmetry};

fn rule(path: &NamedPath) -> Option<&RulerSettings> {
    path.symmetry.as_ref()?.ruler.as_ref()
}

fn rule_mut(path: &mut NamedPath) -> Option<&mut RulerSettings> {
    path.symmetry.as_mut()?.ruler.as_mut()
}

fn rename(name: &mut String, names: &HashMap<String, String>) {
    if let Some(new) = names.get(name) {
        name.clone_from(new);
    }
}

/// Reserve every incoming name first. An existing "Axis" must not take over an
/// incoming "Axis copy", even when the paths arrive in the opposite order.
fn insert(doc: &mut Document, mut paths: Vec<NamedPath>, roots: &[LayerId]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut enabled = doc.paths.iter().chain(&paths).filter(|p| p.symmetry.as_ref().is_some_and(|s| s.active));
    let count = enabled.clone().count();
    if count > crate::symmetry_cmds::MAX_RULERS {
        return Err(other("Too many active rulers. Disable some rulers before copying these layers."));
    }
    if count > 1 && enabled.any(|p| !live_symmetry::is_ruler(p)) {
        return Err(other("Disable the other painting symmetry before adding these rulers."));
    }
    let mut taken: HashSet<_> = doc.paths.iter().map(|p| p.name.clone()).collect();
    let mut conflicts = Vec::new();
    for p in &paths {
        if !taken.insert(p.name.clone()) {
            conflicts.push(p.name.clone());
        }
    }
    let mut names = HashMap::new();
    for name in conflicts {
        let mut candidate = format!("{name} copy");
        let mut n = 2;
        while !taken.insert(candidate.clone()) {
            candidate = format!("{name} copy {n}");
            n += 1;
        }
        names.insert(name, candidate);
    }
    for p in &mut paths {
        rename(&mut p.name, &names);
        if let Some(RulerSettings { parent: RulerParent::Explicit(parent), .. }) = rule_mut(p) {
            rename(parent, &names);
        }
        p.psd_raw = None;
    }
    if !names.is_empty() && live_symmetry::any(doc) {
        for &id in roots {
            let root = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
            crate::image_cmds::for_each_layer(std::slice::from_mut(root), &mut |l| {
                if let Some(live) = &mut l.live_symmetry {
                    for name in live.ruler.iter_mut().chain(live.excluded.iter_mut().flatten().map(live_symmetry::Step::name_mut)) {
                        rename(name, &names);
                    }
                }
            });
        }
    }
    doc.paths.extend(paths);
    Ok(())
}

/// Drawing rulers have their own namespace. Keep the names of non-conflicting
/// imports and reserve enough space for a copy suffix on long UTF-8 names.
fn insert_drawing(doc: &mut Document, mut incoming: Vec<DrawingRuler>) -> Result<()> {
    if incoming.is_empty() {
        return Ok(());
    }
    if doc.drawing_rulers.len() + incoming.len() > MAX_RULERS {
        return Err(other(format!("A document can have up to {MAX_RULERS} drawing rulers")));
    }
    let mut taken: HashSet<_> = doc.drawing_rulers.iter().chain(&incoming).map(|r| r.name.clone()).collect();
    for r in &mut incoming {
        if !doc.drawing_rulers.iter().any(|other| other.name == r.name) {
            continue;
        }
        let mut n = 1;
        loop {
            let suffix = if n == 1 { " copy".to_owned() } else { format!(" copy {n}") };
            let prefix = &r.name[..r.name.floor_char_boundary(256 - suffix.len())];
            let candidate = format!("{prefix}{suffix}");
            if taken.insert(candidate.clone()) {
                r.name = candidate;
                break;
            }
            n += 1;
        }
    }
    doc.drawing_rulers.extend(incoming);
    Ok(())
}

/// A regular duplicate shares the smart source but needs independent ruler
/// owners, just like an independent duplicate. Pair descendants by tree order.
pub(crate) fn copy_rulers(doc: &mut Document, sources: &[LayerId], copies: &[LayerId]) -> Result<()> {
    if !doc.drawing_rulers.iter().any(|r| r.owner.is_some()) && !doc.paths.iter().any(|p| rule(p).and_then(|r| r.owner).is_some()) {
        return Ok(());
    }
    let mut owners = HashMap::new();
    let mut shifts = Vec::new();
    let mut pending = Vec::new();
    for (&from, &to) in sources.iter().zip(copies) {
        let source = doc.layer(from).ok_or(EngineError::NoLayer(from))?;
        let copy = doc.layer(to).ok_or(EngineError::NoLayer(to))?;
        if let (Some(a), Some(b)) = (source.artboard(), copy.artboard()) {
            shifts.push((to, b.rect.x0.saturating_sub(a.rect.x0), b.rect.y0.saturating_sub(a.rect.y0)));
        }
        pending.push((source, copy));
    }
    while let Some((a, b)) = pending.pop() {
        owners.insert(a.id, b.id);
        pending.extend(a.children().unwrap_or_default().iter().zip(b.children().unwrap_or_default()));
    }
    let paths = doc
        .paths
        .iter()
        .filter_map(|path| {
            let to = owners.get(&rule(path)?.owner?)?;
            let mut p = path.clone();
            rule_mut(&mut p)?.owner = Some(*to);
            Some(p)
        })
        .collect();
    let drawings = doc
        .drawing_rulers
        .iter()
        .filter_map(|r| {
            let owner = *owners.get(&r.owner?)?;
            Some(DrawingRuler { owner: Some(owner), ..r.clone() })
        })
        .collect();
    insert_drawing(doc, drawings)?;
    insert(doc, paths, copies)?;
    if !shifts.is_empty() {
        owned_rulers::translate(doc, &shifts)?;
    }
    Ok(())
}

/// A single ordinary layer keeps its axis on its replacement. A live folder
/// also keeps the branch that composites it. Other folder axes travel with
/// the children they govern. Document-wide axes always stay on this canvas.
fn stays(rule: &RulerSettings, outer: Option<LayerId>) -> bool {
    rule.scope == RulerScope::Document || rule.owner == outer
}

pub(super) fn outer_owner(layer: &Layer) -> Option<LayerId> {
    (!layer.is_group() || layer.live_symmetry.is_some()).then_some(layer.id)
}

/// Install source-local rulers before rendering the cache. Layer ids are still
/// identical here. The native decoder remaps owners when it allocates fresh ids.
pub(super) fn embed(doc: &Document, sub: &mut Document) -> Result<()> {
    let outer = match sub.layers.as_slice() {
        [only] => doc.layer(only.id).and_then(outer_owner),
        _ => None,
    };
    sub.drawing_rulers = doc.drawing_rulers.iter().filter(|r| r.owner != outer && r.owner.is_some_and(|id| sub.layer(id).is_some())).cloned().collect();
    sub.perspectives = doc.perspectives.clone();
    sub.paths =
        doc.paths.iter().filter(|path| rule(path).is_some_and(|r| !stays(r, outer) && r.owner.is_some_and(|id| sub.layer(id).is_some()))).cloned().collect();
    let moving: HashSet<_> = sub.paths.iter().map(|p| p.name.clone()).collect();
    if !moving.is_empty() {
        if doc.clipping_path.as_ref().is_some_and(|p| moving.contains(&p.name)) {
            return Err(other("Remove the clipping path assignment before moving its ruler into the smart object."));
        }
        for p in doc.paths.iter().filter(|p| !moving.contains(&p.name)) {
            if let Some(RulerSettings { parent: RulerParent::Explicit(parent), .. }) = rule(p)
                && moving.contains(parent)
            {
                return Err(other(format!("Reassign the parent of ruler \"{}\" before moving its parent into a smart object.", p.name)));
            }
        }
        for p in &mut sub.paths {
            if let Some(r) = rule_mut(p)
                && let RulerParent::Explicit(parent) = &r.parent
                && !moving.contains(parent)
            {
                // A source cannot reference a remote name. A child of the live
                // wrapper can inherit its ruler again when unpacked.
                let wrapper = outer.is_some() && doc.paths.iter().any(|p| p.name == *parent && rule(p).is_some_and(|r| r.owner == outer));
                r.parent = if wrapper { RulerParent::Auto } else { RulerParent::Independent };
            }
        }
    }
    if live_symmetry::any(doc) {
        for (_, _, layer) in doc.walk() {
            let Some(live) = &layer.live_symmetry else { continue };
            let inside = sub.layer(layer.id).is_some_and(|l| l.live_symmetry.is_some());
            let crosses = live
                .ruler
                .iter()
                .map(String::as_str)
                .chain(live.excluded.iter().flatten().map(live_symmetry::Step::name))
                .any(|name| moving.contains(name) != inside);
            let keys = |d| live_symmetry::placements(d, layer.id).map(|maps| maps.into_iter().map(|m| m.key).collect::<Vec<_>>()).map_err(other);
            if crosses || (inside && keys(doc)? != keys(sub)?) {
                return Err(other(format!(
                    "Include the live rulers for \"{}\" in the same selection, or change its live symmetry before converting.",
                    layer.name
                )));
            }
        }
    }
    Ok(())
}

/// The caller has copied the selected roots into a source. Remove only the
/// matching paths, leaving unrelated dormant axes (e.g. a deleted owner) alone.
pub(super) fn finish_embed(doc: &mut Document, ids: &[LayerId], replacement: LayerId, outer: Option<LayerId>) -> bool {
    let roots: HashSet<_> = ids.iter().copied().collect();
    let mut changed = false;
    let index = doc.layers.index();
    let selected = |owner| std::iter::successors(Some(owner), |&id| index.parent(id)).take(photocraft_doc::MAX_GROUP_DEPTH + 1).any(|id| roots.contains(&id));
    doc.drawing_rulers.retain_mut(|r| {
        if r.owner.is_some_and(selected) {
            if r.owner != outer {
                return false;
            }
            r.owner = Some(replacement);
        }
        true
    });
    doc.paths.retain_mut(|path| {
        let Some(r) = rule_mut(path) else { return true };
        let Some(owner) = r.owner else { return true };
        if !selected(owner) {
            return true;
        }
        changed = true;
        if !stays(r, outer) {
            return false;
        }
        r.owner = Some(replacement);
        if r.scope == RulerScope::Folder {
            r.scope = RulerScope::Layer;
        }
        true
    });
    changed
}

/// The wrapper's guides are already in canvas space. Only apply the object's
/// placement to guides imported from inside its source.
pub(super) fn unpack_drawing(
    doc: &mut Document,
    old: LayerId,
    replacement: LayerId,
    mut drawings: Vec<DrawingRuler>,
    perspectives: &photocraft_doc::perspective::PerspectiveState,
    placement: &super::Homography,
) -> Result<()> {
    import_perspectives(&mut doc.perspectives, perspectives, &mut drawings)?;
    for r in &mut doc.drawing_rulers {
        if r.owner == Some(old) {
            r.owner = Some(replacement);
        }
    }
    for r in &mut drawings {
        r.owner.get_or_insert(replacement);
        let center = r.projection(&doc.perspectives).map_err(other)?.and_then(|p| p.project(r.geometry.center)).unwrap_or(r.geometry.center);
        let map = crate::symmetry_cmds::local_ruler_map(placement, center).ok_or_else(|| other("Drawing ruler transform is singular"))?;
        r.transform(map).map_err(other)?;
        r.projected_outline(&doc.perspectives).map_err(other)?;
    }
    insert_drawing(doc, drawings)
}

/// Imported sources have their own identity space. Share each imported plane
/// among its rulers, while keeping it independent of another smart instance.
fn import_perspectives(
    destination: &mut photocraft_doc::perspective::PerspectiveState,
    source: &photocraft_doc::perspective::PerspectiveState,
    drawings: &mut [DrawingRuler],
) -> Result<()> {
    let mut planes = HashMap::new();
    let mut setups = HashMap::new();
    for ruler in drawings {
        let Some(binding) = &mut ruler.perspective else { continue };
        if let Some(&id) = planes.get(&binding.plane) {
            binding.plane = id;
            continue;
        }
        let old = source.plane(binding.plane).ok_or_else(|| other("The imported working plane is missing"))?;
        let setup = if let Some(&id) = setups.get(&old.setup) {
            id
        } else {
            let mut setup = source.setup(old.setup).ok_or_else(|| other("The imported perspective setup is missing"))?.clone();
            setup.id = destination.next_id().map_err(other)?;
            let mut count = 1;
            let original = setup.name.clone();
            while destination.setups.iter().any(|s| s.name == setup.name) {
                let suffix = format!(" copy {count}");
                setup.name = format!("{}{}", &original[..original.floor_char_boundary(256 - suffix.len())], suffix);
                count += 1;
            }
            let id = setup.id;
            destination.setups.push(setup);
            setups.insert(old.setup, id);
            id
        };
        let mut plane = old.clone();
        plane.id = destination.next_id().map_err(other)?;
        plane.setup = setup;
        planes.insert(old.id, plane.id);
        binding.plane = plane.id;
        destination.planes.push(plane);
    }
    destination.check(&[]).map_err(other)
}

/// Put the source's rulers back in destination pixel space. A document-wide
/// source ruler must be limited to the unpacked tree, not the entire canvas.
pub(super) fn unpack(
    doc: &mut Document,
    old: LayerId,
    replacement: LayerId,
    group: bool,
    roots: &[LayerId],
    mut paths: Vec<NamedPath>,
    placement: &super::Homography,
) -> Result<bool> {
    let scope = if group { RulerScope::Folder } else { RulerScope::Layer };
    let mut changed = !paths.is_empty();
    for path in &mut doc.paths {
        if let Some(r) = rule_mut(path).filter(|r| r.owner == Some(old)) {
            r.owner = Some(replacement);
            if r.scope != RulerScope::Document {
                r.scope = scope;
            }
            changed = true;
        }
    }
    // Resolve names after insertion, which may rename incoming paths
    // that collide with a ruler in the destination document.
    let mut flips = Vec::new();
    for (i, p) in paths.iter_mut().enumerate() {
        if owned_rulers::reversed(p, placement) {
            flips.push(doc.paths.len() + i);
        }
        if let Some(sym) = &mut p.symmetry {
            let r = sym.ruler.get_or_insert_with(Default::default);
            if r.scope == RulerScope::Document {
                r.scope = scope;
                r.owner = Some(replacement);
            }
        }
        owned_rulers::replace(p, placement)?;
    }
    insert(doc, paths, roots)?;
    let names: Vec<_> = flips.into_iter().filter_map(|i| doc.paths.get(i).map(|p| p.name.clone())).collect();
    live_symmetry::flip_regions(doc, &names);
    Ok(changed)
}

pub(super) fn refresh(s: &mut super::Session, changed: bool) {
    if changed && let Some(st) = s.active_mut() {
        crate::symmetry_cmds::follow_restored_document(st);
    }
}
