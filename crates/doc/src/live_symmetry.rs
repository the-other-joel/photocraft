//! Document-space reflections shared by the brush, compositor, hit testing and extraction.
//! There are no generated layers in the document until a reflection is extracted.
use crate::{Document, Layer, LayerContent, LayerId, NamedPath, RulerParent, RulerScope, RulerSettings};
use photocraft_geom::{Affine, Point};
use serde::{Deserialize, Serialize};

pub const MAX_PLACEMENTS: usize = 20;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase")]
pub enum LiveRegion {
    #[default]
    Entire,
    Left,
    Right,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(default, rename_all = "camelCase")]
pub struct LiveSymmetry {
    /// None follows the closest active ruler on this layer or an enclosing folder.
    pub ruler: Option<String>,
    pub inherit: bool,
    pub region: LiveRegion,
    pub selectable: bool,
    /// A path through the hierarchy identifies a detached copy even after moving its axes.
    pub excluded: Vec<Vec<String>>,
}

impl Default for LiveSymmetry {
    fn default() -> Self {
        Self { ruler: None, inherit: true, region: LiveRegion::Entire, selectable: true, excluded: Vec::new() }
    }
}

#[derive(Clone, Debug)]
pub struct Placement {
    pub map: Affine,
    pub axis: Option<[f64; 4]>,
    pub region: LiveRegion,
    pub key: Vec<String>,
    owns_edge: bool,
}

impl Placement {
    /// Test a point in the unreflected source. On the line itself only one side contributes.
    pub fn includes(&self, point: Point) -> bool {
        let Some([x, y, u, v]) = self.axis else { return true };
        let cross = (u - x) * (point.y - y) - (v - y) * (point.x - x);
        if cross.abs() < 1e-8 {
            return self.owns_edge;
        }
        match self.region {
            LiveRegion::Entire => true,
            LiveRegion::Left => cross > 0.,
            LiveRegion::Right => cross < 0.,
        }
    }
}

pub fn supported(layer: &Layer) -> bool {
    layer.frame.is_none() && layer.artboard().is_none() && matches!(layer.content, LayerContent::Smart(_) | LayerContent::Group(_))
}

pub fn any(doc: &Document) -> bool {
    fn has(layers: &[Layer], depth: usize) -> bool {
        depth <= crate::MAX_GROUP_DEPTH && layers.iter().any(|l| l.live_symmetry.is_some() || l.children().is_some_and(|c| has(c, depth + 1)))
    }
    has(&doc.layers, 0)
}

fn settings(path: &NamedPath) -> Option<&RulerSettings> {
    path.symmetry.as_ref()?.ruler.as_ref()
}

pub fn straight(path: &NamedPath) -> bool {
    matches!(path.symmetry.as_ref().and_then(|s| s.preset.as_deref()), Some("vertical" | "horizontal" | "diagonal"))
}

fn active(path: &NamedPath) -> bool {
    path.symmetry.as_ref().is_some_and(|s| s.active) && straight(path)
}

/// Inheritance follows the layer tree, so moving a layer between folders never
/// needs to rewrite an automatic link. Manually chosen links survive the move.
pub fn ruler_parent(doc: &Document, name: &str) -> Option<String> {
    let own = settings(doc.paths.iter().find(|p| p.name == name)?)?;
    match &own.parent {
        RulerParent::Independent | RulerParent::IgnoreInherited => None,
        RulerParent::Explicit(target) => Some(target.clone()),
        RulerParent::Auto => {
            let mut path = doc.path_of(own.owner?)?;
            path.pop();
            while !path.is_empty() {
                let id = doc.layer_at(&path)?.id;
                // A replaced mirror is still a saved path. Prefer the first active mirror
                // in this folder, keeping the link when all of its mirrors are paused.
                let mut candidates = doc.paths.iter().filter(|p| settings(p).is_some_and(|r| r.owner == Some(id) && r.scope != RulerScope::Layer));
                if let Some(p) = candidates.clone().find(|p| p.symmetry.as_ref().is_some_and(|s| s.active)).or_else(|| candidates.next()) {
                    return Some(p.name.clone());
                }
                path.pop();
            }
            None
        }
    }
}

/// First axis and its ancestors in source-to-outer order. A live parent composites
/// its subtree itself, so its axes must never be applied again inside that subtree.
fn branch<'a>(doc: &'a Document, id: LayerId, options: &LiveSymmetry, used: &[&NamedPath]) -> Result<Vec<&'a NamedPath>, String> {
    let index = doc.layers.index();
    let mut current = if let Some(name) = &options.ruler {
        doc.paths.iter().find(|p| p.name == *name && active(p))
    } else {
        std::iter::successors(Some(id), |&owner| index.parent(owner))
            .take(if options.inherit { crate::MAX_GROUP_DEPTH + 1 } else { 1 })
            .find_map(|owner| {
                doc.paths.iter().find(|p| active(p) && settings(p).is_some_and(|r| r.owner == Some(owner) && (owner == id || r.scope != RulerScope::Layer)))
            })
            .or_else(|| {
                options
                    .inherit
                    .then(|| doc.paths.iter().find(|p| active(p) && settings(p).is_none_or(|r| r.owner.is_none() && r.scope == RulerScope::Document)))
                    .flatten()
            })
    };
    let mut chain: Vec<&NamedPath> = vec![];
    while let Some(path) = current {
        if used.iter().any(|p| p.name == path.name) {
            break;
        }
        if chain.len() >= MAX_PLACEMENTS || chain.iter().any(|p| p.name == path.name) {
            return Err("Invalid or circular live symmetry hierarchy".to_owned());
        }
        chain.push(path);
        if !options.inherit {
            break;
        }
        current = ruler_parent(doc, &path.name).and_then(|name| doc.paths.iter().find(|p| p.name == name && active(p)));
    }
    Ok(chain)
}

fn line(p: &NamedPath) -> Option<[f64; 4]> {
    let knots = &p.path.subpaths.first()?.knots;
    let a = knots.first()?.anchor;
    let b = knots.last()?.anchor;
    let length = (b.x - a.x).hypot(b.y - a.y);
    if !length.is_finite() || length < 1e-10 {
        return None;
    }
    Some([a.x, a.y, b.x, b.y])
}

/// Reflect across a non-degenerate straight ruler.
pub fn ruler_map(path: &NamedPath) -> Option<Affine> {
    line(path).map(reflection)
}

fn reflection([x, y, u, v]: [f64; 4]) -> Affine {
    let d = (u - x).hypot(v - y);
    let (dx, dy) = ((u - x) / d, (v - y) / d);
    let (a, b) = (dx * dx - dy * dy, 2. * dx * dy);
    Affine { m: [a, b, b, -a, x - a * x - b * y, y - b * x + a * y] }
}

fn maps(chain: &[&NamedPath], options: &LiveSymmetry) -> Result<Vec<Placement>, String> {
    if chain.is_empty() {
        return Ok(vec![]);
    }
    let axis = if options.region == LiveRegion::Entire { None } else { line(chain[0]) };
    let mut out = vec![Placement { map: Affine::IDENTITY, axis, region: options.region, key: vec![], owns_edge: true }];
    for (level, path) in chain.iter().enumerate() {
        let mirror = reflection(line(path).ok_or_else(|| "A live ruler must be a finite line".to_owned())?);
        for i in 0..out.len() {
            let map = mirror.mul(&out[i].map);
            if out.iter().any(|p| p.map.m.iter().zip(map.m).all(|(x, y)| (x - y).abs() < 1e-8)) {
                continue;
            }
            if out.len() >= MAX_PLACEMENTS {
                return Err("Live symmetry exceeds 20 placements".to_owned());
            }
            let mut next = out[i].clone();
            next.map = map;
            next.key.push(path.name.clone());
            if level == 0 {
                next.owns_edge = false
            }
            out.push(next);
        }
    }
    out.retain(|p| p.key.is_empty() || !options.excluded.contains(&p.key));
    Ok(out)
}

/// The identity is first when there is a live source. For an unbound layer return
/// an empty list, preserving ordinary rendering (including pass-through folders).
pub fn placements(doc: &Document, id: LayerId) -> Result<Vec<Placement>, String> {
    let Some(layer) = doc.layer(id) else { return Ok(vec![]) };
    if layer.live_symmetry.is_none() || !supported(layer) {
        return Ok(vec![]);
    }
    let mut result = vec![];
    walk_live(doc, id, |layer, _, maps| {
        if layer.id == id {
            result = maps;
        }
    })?;
    Ok(result)
}

/// Walk the hierarchy outside-in to charge the full number of rendered instances
/// and to avoid applying a shared ruler twice when live folders are nested.
pub fn walk_live<'a>(doc: &'a Document, id: LayerId, mut visit: impl FnMut(&'a Layer, &[&'a NamedPath], Vec<Placement>)) -> Result<(), String> {
    let index = doc.layers.index();
    let owners: Vec<_> = std::iter::successors(Some(id), |&owner| index.parent(owner)).take(crate::MAX_GROUP_DEPTH + 1).collect();
    let mut used = vec![];
    let mut total = 1;
    for owner in owners.into_iter().rev() {
        let Some(layer) = doc.layer(owner).filter(|l| supported(l)) else { continue };
        let Some(options) = &layer.live_symmetry else { continue };
        let chain = branch(doc, owner, options, &used)?;
        let maps = maps(&chain, options)?;
        total *= maps.len().max(1);
        if total > MAX_PLACEMENTS {
            return Err("Nested live symmetry exceeds 20 placements".to_owned());
        }
        visit(layer, &chain, maps);
        used.extend(chain);
    }
    Ok(())
}
