//! Resolve attachment and reflection once at pen-down. Each additional axis doubles
//! a branch, so bound the work before allocating live stroke renderers.
use super::{DocState, Document, EngineError, LayerId, NamedPath, PaintingSymmetry, PresetSymmetry, Result, StrokePoint, rulers};
use photocraft_doc::{Affine, RulerParent, RulerScope, RulerSettings};
use photocraft_geom::Point;

#[derive(Clone, Debug, Default, PartialEq, Eq, craft_ui_macros::PlainData)]
pub enum RulerBranch {
    #[default]
    Nearest,
    Manual(String),
    All,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, craft_ui_macros::PlainData)]
pub enum RulerSuspend {
    #[default]
    None,
    Parents,
    Local,
    All,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, craft_ui_macros::PlainData)]
pub struct RulerOptions {
    pub branch: RulerBranch,
    pub suspend: RulerSuspend,
}

#[derive(Clone, Debug)]
pub struct RulerGuide {
    pub name: String,
    pub preset: PresetSymmetry,
    pub reflected: bool,
}

#[derive(Clone, Debug, PartialEq, craft_ui_macros::PlainData)]
pub enum StrokeSymmetry {
    Plain(PaintingSymmetry),
    Mirrors(Vec<Affine>),
}

impl StrokeSymmetry {
    pub fn mirror_count(&self) -> usize {
        match self {
            Self::Plain(sym) => sym.mirror_count(),
            Self::Mirrors(maps) => maps.len(),
        }
    }

    pub fn reflected_passes(&self, points: &[StrokePoint]) -> Vec<Vec<StrokePoint>> {
        match self {
            Self::Plain(sym) => sym.reflected_passes(points),
            Self::Mirrors(maps) => maps
                .iter()
                .map(|map| {
                    points
                        .iter()
                        .map(|p| {
                            let q = map.apply(Point::new(p.x, p.y));
                            StrokePoint { x: q.x, y: q.y, ..*p }
                        })
                        .collect()
                })
                .collect(),
        }
    }
}

pub(super) fn settings(path: &NamedPath) -> Option<&RulerSettings> {
    path.symmetry.as_ref()?.ruler.as_ref()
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

/// Depth of the owner for this target, or None when the target is out of scope.
fn depth(doc: &Document, path: &NamedPath, target: Option<LayerId>) -> Option<usize> {
    let Some(rule) = settings(path) else { return Some(0) };
    if rule.owner.is_some_and(|id| doc.layer(id).is_none()) {
        return None;
    }
    if rule.scope == RulerScope::Document {
        return Some(0);
    }
    let owner = rule.owner?;
    let path = doc.path_of(owner)?;
    let layer = target?;
    (owner == layer || rule.scope == RulerScope::Folder && doc.path_of(layer)?.starts_with(&path)).then_some(path.len())
}

struct Axis {
    name: String,
    preset: PresetSymmetry,
    parent: Option<String>,
    visible: bool,
    depth: usize,
    ignore: bool,
}

fn axes(st: &DocState, layer: Option<LayerId>) -> Vec<Axis> {
    let mut axes = Vec::new();
    let mut add = |name: &str, preset: PresetSymmetry| {
        if !rulers::straight(preset.mode) {
            return;
        }
        let Some(path) = st.doc.paths.iter().find(|p| p.name == name) else { return };
        let Some(depth) = depth(&st.doc, path, layer) else { return };
        axes.push(Axis {
            name: name.to_owned(),
            preset,
            depth,
            parent: ruler_parent(&st.doc, name),
            visible: settings(path).is_none_or(|s| s.visible),
            ignore: settings(path).is_some_and(|s| s.parent == RulerParent::IgnoreInherited),
        });
    };
    match &st.symmetry {
        Some(PaintingSymmetry::Preset(p, Some(name))) => add(name, *p),
        Some(PaintingSymmetry::Rulers(rulers)) => {
            for ruler in rulers {
                add(&ruler.name, ruler.preset);
            }
        }
        _ => {}
    }
    if let Some(limit) = axes.iter().filter(|a| a.ignore).map(|a| a.depth).max() {
        axes.retain(|a| a.depth >= limit);
    }
    axes
}

fn too_many() -> EngineError {
    EngineError::Other(format!("Symmetry exceeds {} reflections. Select a single branch or disable some rulers.", rulers::MAX_RULERS))
}

fn reflection(preset: PresetSymmetry) -> Affine {
    let [x, y] = preset.center;
    let [dx, dy] = preset.directions()[0];
    let a = dx * dx - dy * dy;
    let b = 2. * dx * dy;
    Affine { m: [a, b, b, -a, x - a * x - b * y, y - b * x + a * y] }
}

fn add_distinct(maps: &mut Vec<Affine>, map: Affine) -> Result<()> {
    if !maps.iter().any(|m| m.m.iter().zip(map.m).enumerate().all(|(i, (a, b))| (a - b).abs() < if i < 4 { 1e-12 } else { 1e-7 })) {
        if maps.len() > rulers::MAX_RULERS {
            return Err(too_many());
        }
        maps.push(map);
    }
    Ok(())
}

fn expand(maps: &mut Vec<Affine>, preset: PresetSymmetry) -> Result<()> {
    let mirror = reflection(preset);
    for i in 0..maps.len() {
        add_distinct(maps, maps[i].mul(&mirror))?;
    }
    Ok(())
}

// A child can be reached via any combination of its ancestors' reflections.
// Generate each placement once, in outermost-to-innermost order.
fn placements<'a>(axes: &'a [Axis], leaf: &'a Axis) -> Result<(&'a Axis, Vec<Affine>)> {
    let mut chain = Vec::new();
    let mut node = leaf;
    while let Some(parent) = node.parent.as_ref().and_then(|name| axes.iter().find(|a| a.name == *name)) {
        if chain.len() >= axes.len() {
            return Err(EngineError::Other("Circular symmetry ruler relationship".into()));
        }
        chain.push(parent);
        node = parent;
    }
    let mut maps = vec![Affine::IDENTITY];
    for parent in chain.iter().rev() {
        expand(&mut maps, parent.preset)?;
    }
    Ok((node, maps))
}

pub fn ruler_guides(st: &DocState, layer: Option<LayerId>) -> Vec<RulerGuide> {
    ruler_guides_with(st, layer, |_, p| p)
}

/// Map the real guides through a pending layer transform before deriving virtual ones.
pub fn ruler_guides_with(st: &DocState, layer: Option<LayerId>, map: impl Fn(&str, PresetSymmetry) -> PresetSymmetry) -> Vec<RulerGuide> {
    if st.symmetry_hidden {
        return Vec::new();
    }
    let mut axes = axes(st, layer);
    for axis in &mut axes {
        axis.preset = map(&axis.name, axis.preset);
    }
    let mut guides = Vec::new();
    for axis in axes.iter().filter(|a| a.visible) {
        guides.push(RulerGuide { name: axis.name.clone(), preset: axis.preset, reflected: false });
        if let Ok((_, maps)) = placements(&axes, axis) {
            for placement in maps.iter().skip(1) {
                if let Some(preset) = PaintingSymmetry::Preset(axis.preset, None).transform(placement).and_then(|s| s.preset()) {
                    guides.push(RulerGuide { name: axis.name.clone(), preset, reflected: true });
                }
            }
        }
    }
    guides
}

struct Branch<'a> {
    root: &'a str,
    leaf: &'a Axis,
    distance: f64,
    to_local: Affine,
    placements: Vec<Affine>,
}

impl<'a> Branch<'a> {
    fn at(axes: &'a [Axis], leaf: &'a Axis, point: Point) -> Result<Self> {
        let (root, placements) = placements(axes, leaf)?;
        let [dx, dy] = leaf.preset.directions()[0];
        let [cx, cy] = leaf.preset.center;
        let mut distance = f64::INFINITY;
        let mut to_local = Affine::IDENTITY;
        for placement in &placements {
            if let Some(inverse) = placement.inverse() {
                let p = inverse.apply(point);
                let d = ((p.x - cx) * dy - (p.y - cy) * dx).abs();
                if d < distance {
                    distance = d;
                    to_local = inverse;
                }
            }
        }
        Ok(Self { root: &root.name, leaf, distance, to_local, placements })
    }

    fn append(mut self, suspend: RulerSuspend, maps: &mut Vec<Affine>) -> Result<()> {
        // From a reflected guide, undo its ancestors to obtain local coordinates
        // before mirroring. In particular the right-hand child is a valid input.
        if suspend == RulerSuspend::Parents {
            if let Some(to_world) = self.to_local.inverse() {
                add_distinct(maps, to_world.mul(&reflection(self.leaf.preset)).mul(&self.to_local))?;
            }
        } else {
            if suspend != RulerSuspend::Local {
                expand(&mut self.placements, self.leaf.preset)?;
            }
            for placement in self.placements {
                add_distinct(maps, placement.mul(&self.to_local))?;
            }
        }
        Ok(())
    }
}

/// Freeze the branch and the input side at pen-down. The same maps are used for
/// hover, every live stroke chunk, and the final raster operation.
pub fn resolve_stroke(st: &DocState, layer: Option<LayerId>, point: [f64; 2]) -> Result<Option<StrokeSymmetry>> {
    let Some(sym) = &st.symmetry else { return Ok(None) };
    let options = &st.ruler_options;
    if options.suspend == RulerSuspend::All {
        return Ok(None);
    }
    if sym.bound_path().is_none() || !sym.preset().is_some_and(|p| rulers::straight(p.mode)) {
        return Ok(Some(StrokeSymmetry::Plain(sym.clone())));
    }
    let axes = axes(st, layer);
    let mut branches: Vec<Branch<'_>> = Vec::new();
    for leaf in &axes {
        match &options.branch {
            RulerBranch::Manual(name) if name != &leaf.name => continue,
            RulerBranch::Manual(_) => {}
            _ if axes.iter().any(|a| a.parent.as_ref() == Some(&leaf.name)) => continue,
            _ => {}
        }
        let branch = Branch::at(&axes, leaf, Point::new(point[0], point[1]))?;
        if options.branch == RulerBranch::Nearest
            && let Some(existing) = branches.iter_mut().find(|b| b.root == branch.root)
        {
            if branch.distance < existing.distance {
                *existing = branch;
            }
        } else {
            branches.push(branch);
        }
    }
    if !axes.is_empty() && branches.is_empty() && !matches!(&options.branch, RulerBranch::Manual(_)) {
        return Err(EngineError::Other("Circular symmetry ruler relationship".into()));
    }
    let mut maps = vec![Affine::IDENTITY];
    for branch in branches {
        branch.append(options.suspend, &mut maps)?;
    }
    maps.remove(0);
    Ok((!maps.is_empty()).then_some(StrokeSymmetry::Mirrors(maps)))
}
