//! Document-space copies shared by the brush, compositor, hit testing and extraction.
//! There are no generated layers in the document until a copy is extracted.
use crate::{Document, Layer, LayerContent, LayerId, NamedPath, Path, RulerParent, RulerScope, RulerSettings};
pub use photocraft_geom::symmetry::MAX_PLACEMENTS;
use photocraft_geom::{
    Affine, Point,
    symmetry::{PresetSymmetry, SymmetryMode, same_transform},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase")]
pub enum LiveRegion {
    #[default]
    Entire,
    Left,
    Right,
    /// One-based, clockwise from the first upward ray of an unturned ruler.
    Sector(u8),
}

impl LiveRegion {
    pub fn accepts(self, path: &NamedPath) -> bool {
        match self {
            Self::Entire => true,
            Self::Left | Self::Right => straight(path),
            Self::Sector(i) => sector_count(path).is_some_and(|n| (1..=n).contains(&i)),
        }
    }
}

/// Preserve a detached copy by the operation it used, even after renaming or
/// moving the ruler. Store a turn as a reduced fraction so a 90° copy keeps
/// its identity when, for example, a four-segment ruler grows to eight.
/// Old files store the single reflection of a straight ruler as a bare name.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(untagged)]
pub enum Step {
    Mirror(String),
    Repeat { ruler: String, turn: [u8; 2], mirrored: bool },
}

impl Step {
    fn new(path: &NamedPath, preset: PresetSymmetry, index: usize) -> Self {
        if straight(path) {
            return Self::Mirror(path.name.clone());
        }
        let n = preset.axes;
        // transforms() gives the N mirrors first, then all N-1 nonzero turns.
        let mirrors = if preset.mode == SymmetryMode::Radial { 0 } else { usize::from(n) };
        let mirrored = index < mirrors;
        let k = if mirrored { index } else { index - mirrors + 1 } as u8;
        let (mut a, mut b) = (n, k);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self::Repeat { ruler: path.name.clone(), turn: [k / a, n / a], mirrored }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Mirror(name) | Self::Repeat { ruler: name, .. } => name,
        }
    }

    pub fn name_mut(&mut self) -> &mut String {
        match self {
            Self::Mirror(name) | Self::Repeat { ruler: name, .. } => name,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Mirror(name) => name.clone(),
            Self::Repeat { ruler, turn: [k, n], mirrored } => {
                let symbol = if *mirrored { "↔" } else { "↻" };
                format!("{ruler} {symbol} {k}/{n}")
            }
        }
    }

    pub fn transform(&self, path: &NamedPath) -> Option<Affine> {
        let preset = preset(path)?;
        preset.transforms().into_iter().enumerate().find_map(|(i, m)| (Self::new(path, preset, i) == *self).then_some(m))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(default, rename_all = "camelCase")]
pub struct LiveSymmetry {
    /// None follows the closest active ruler on this layer or an enclosing folder.
    pub ruler: Option<String>,
    pub inherit: bool,
    pub region: LiveRegion,
    pub selectable: bool,
    pub excluded: Vec<Vec<Step>>,
}

impl Default for LiveSymmetry {
    fn default() -> Self {
        Self { ruler: None, inherit: true, region: LiveRegion::Entire, selectable: true, excluded: Vec::new() }
    }
}

/// Two inward-facing unit normals at the sector origin. In screen space
/// clockwise increases the angle. Each sector spans at most half a turn.
#[derive(Clone, Copy, Debug)]
struct Sector {
    center: [f64; 2],
    normals: [[f64; 2]; 2],
    radial: bool,
    half: bool,
}

impl Sector {
    fn new(p: PresetSymmetry, index: u8, count: u8) -> Self {
        let width = std::f64::consts::TAU / f64::from(count);
        let angle = p.rotation.to_radians() + width * f64::from(index - 1);
        let (y, x) = angle.sin_cos();
        let (v, u) = (angle + width).sin_cos();
        Self { center: p.center, normals: [[x, y], [-u, -v]], radial: p.mode == SymmetryMode::Radial, half: count == 2 }
    }

    fn distances(&self, point: Point) -> [f64; 2] {
        self.normals.map(|[x, y]| x * (point.x - self.center[0]) + y * (point.y - self.center[1]))
    }
}

#[derive(Clone, Debug)]
pub struct Placement {
    pub map: Affine,
    pub axis: Option<[f64; 4]>,
    pub region: LiveRegion,
    pub key: Vec<Step>,
    sector: Option<Sector>,
    owns_edge: bool,
    owns_center: bool,
}

impl Placement {
    /// Test a point in the untransformed source. Reflected wedges share
    /// boundaries with unreflected ones. Pure rotations own their starting
    /// ray but delegate the far edge to the next rotation.
    pub fn includes(&self, point: Point) -> bool {
        if let Some(wedge) = self.sector {
            let [a, b] = wedge.distances(point);
            if a < -1e-8 || b < -1e-8 {
                return false;
            }
            if a > 1e-8 && b > 1e-8 {
                return true;
            }
            let (dx, dy) = (point.x - wedge.center[0], point.y - wedge.center[1]);
            if dx.abs() < 1e-8 && dy.abs() < 1e-8 {
                return self.owns_center;
            }
            if !wedge.radial {
                return self.owns_edge;
            }
            // For a half turn the two cut lines coincide. The start ray
            // and the end ray face in opposite directions along that line.
            if wedge.half {
                let [x, y] = wedge.normals[0];
                return y * dx - x * dy > 0.;
            }
            return b > 1e-8;
        }
        let Some([x, y, u, v]) = self.axis else { return true };
        let cross = (u - x) * (point.y - y) - (v - y) * (point.x - x);
        if cross.abs() < 1e-8 {
            return self.owns_edge;
        }
        match self.region {
            LiveRegion::Entire | LiveRegion::Sector(_) => true,
            LiveRegion::Left => cross > 0.,
            LiveRegion::Right => cross < 0.,
        }
    }

    /// A thin wedge can cut the middle of a tile while missing every corner.
    /// Cull only if every corner is outside the same half-plane.
    pub fn may_intersect(&self, corners: [Point; 4]) -> bool {
        if let Some(wedge) = self.sector {
            let distances = corners.map(|p| wedge.distances(p));
            (0..2).all(|i| distances.iter().any(|d| d[i] >= -1e-8))
        } else {
            corners.iter().any(|p| self.includes(*p))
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

/// A saved ruler encodes its center, rotation and count in the path geometry.
/// Radial spokes start at the center. All other axes pass through it.
pub fn preset_of_path(mode: SymmetryMode, path: &Path) -> Option<PresetSymmetry> {
    from_geometry(mode, path, None)
}
fn from_geometry(mode: SymmetryMode, path: &Path, stored: Option<i32>) -> Option<PresetSymmetry> {
    let knots = &path.subpaths.first()?.knots;
    let (a, b) = (knots.first()?.anchor, knots.last()?.anchor);
    if a == b {
        return None;
    }
    let initial = match mode {
        SymmetryMode::Horizontal => 0.0,
        SymmetryMode::Diagonal => 45.0,
        SymmetryMode::Radial => 270.0,
        SymmetryMode::Vertical | SymmetryMode::Dual | SymmetryMode::Mandala => 90.0,
    };
    let center = if mode == SymmetryMode::Radial { [a.x, a.y] } else { [(a.x + b.x) / 2.0, (a.y + b.y) / 2.0] };
    let preset = PresetSymmetry::new(mode, center, (b.y - a.y).atan2(b.x - a.x).to_degrees() - initial)?;
    // Imported PSD paths can encode a segment count independently of the geometry.
    if let (Some(n), Some(range)) = (stored, mode.axes_range()) {
        let (min, max) = (i32::from(*range.start()), i32::from(*range.end()));
        if mode == SymmetryMode::Radial || (min..=max).contains(&n) {
            return preset.with_axes(n.clamp(min, max) as u8);
        }
    }
    match preset.has_axes() {
        true => preset.with_ruler_axes(u8::try_from(path.subpaths.len()).ok()?),
        false => Some(preset),
    }
}

pub fn preset(path: &NamedPath) -> Option<PresetSymmetry> {
    let mode = SymmetryMode::from_id(path.symmetry.as_ref()?.preset.as_deref()?)?;
    from_geometry(mode, &path.path, path.symmetry.as_ref()?.stored_count)
}

pub fn is_ruler(path: &NamedPath) -> bool {
    preset(path).is_some()
}

pub fn sector_count(path: &NamedPath) -> Option<u8> {
    let p = preset(path)?;
    match p.mode {
        SymmetryMode::Dual | SymmetryMode::Mandala => Some(2 * p.axes),
        SymmetryMode::Radial => Some(p.axes),
        _ => None,
    }
}

fn active(path: &NamedPath) -> bool {
    path.symmetry.as_ref().is_some_and(|s| s.active) && is_ruler(path)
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

fn source_ruler<'a>(doc: &'a Document, id: LayerId, options: &LiveSymmetry) -> Option<&'a NamedPath> {
    match options.ruler.as_deref() {
        Some(name) => doc.paths.iter().find(|p| p.name == name),
        None => branch(doc, id, options, &[]).ok()?.first().copied(),
    }
}

/// A ruler can change between a single line and a multi-axis preset. A
/// region that no longer exists must not make artwork disappear.
pub fn reset_invalid_regions(doc: &mut Document) {
    let mut reset = Vec::new();
    for (_, _, layer) in doc.walk() {
        let Some(options) = layer.live_symmetry.as_ref().filter(|o| o.region != LiveRegion::Entire) else { continue };
        if source_ruler(doc, layer.id, options).is_some_and(|path| !options.region.accepts(path)) {
            reset.push(layer.id);
        }
    }
    for id in reset {
        if let Some(options) = doc.layer_mut(id).and_then(|l| l.live_symmetry.as_mut()) {
            options.region = LiveRegion::Entire;
        }
    }
}

/// The first axis follows the transformed owner. A flip reverses the order
/// of all its sectors and turns, including the ones previously detached.
pub fn flip_regions(doc: &mut Document, reversed: &[String]) {
    if reversed.is_empty() {
        return;
    }
    let mut updates = Vec::new();
    for (_, _, layer) in doc.walk() {
        let Some(options) = &layer.live_symmetry else { continue };
        let mut next = options.clone();
        if let Some(path) = source_ruler(doc, layer.id, options).filter(|p| reversed.contains(&p.name)) {
            next.region = match options.region {
                LiveRegion::Left => LiveRegion::Right,
                LiveRegion::Right => LiveRegion::Left,
                LiveRegion::Sector(i) if options.region.accepts(path) => LiveRegion::Sector(sector_count(path).unwrap_or(i) + 1 - i),
                other => other,
            };
        }
        for step in next.excluded.iter_mut().flatten() {
            if let Step::Repeat { ruler, turn: [k, n], .. } = step
                && reversed.contains(ruler)
                && *k > 0
                && *k < *n
            {
                *k = *n - *k;
            }
        }
        if next != *options {
            updates.push((layer.id, next));
        }
    }
    for (id, options) in updates {
        if let Some(layer) = doc.layer_mut(id) {
            layer.live_symmetry = Some(options);
        }
    }
}

fn maps(chain: &[&NamedPath], options: &LiveSymmetry) -> Result<Vec<Placement>, String> {
    let Some(&first) = chain.first() else {
        return Ok(vec![]);
    };
    // Automatic can move to a different kind of ruler when layers are
    // regrouped or their active guides change.
    let region = if options.region.accepts(first) { options.region } else { LiveRegion::Entire };
    let axis = if region == LiveRegion::Entire { None } else { line(first) };
    let sector = match (region, preset(first), sector_count(first)) {
        (LiveRegion::Sector(i), Some(p), Some(count)) => Some(Sector::new(p, i, count)),
        _ => None,
    };
    let mut out = vec![Placement { map: Affine::IDENTITY, axis, region, key: vec![], sector, owns_edge: true, owns_center: true }];
    for (level, path) in chain.iter().enumerate() {
        let ruler = preset(path).ok_or_else(|| "Invalid live symmetry ruler".to_owned())?;
        // Compose the complete child pattern with each parent operation once.
        let child_count = out.len();
        for (index, transform) in ruler.transforms().into_iter().enumerate() {
            let step = Step::new(path, ruler, index);
            for i in 0..child_count {
                let map = transform.mul(&out[i].map);
                if out.iter().any(|p| same_transform(&p.map, &map)) {
                    continue;
                }
                if out.len() >= MAX_PLACEMENTS {
                    return Err(format!("Live symmetry exceeds {MAX_PLACEMENTS} placements"));
                }
                let mut next = out[i].clone();
                next.map = map;
                next.key.push(step.clone());
                if level == 0 {
                    next.owns_edge = transform.determinant() > 0.;
                    next.owns_center = false;
                }
                out.push(next);
            }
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
            return Err(format!("Nested live symmetry exceeds {MAX_PLACEMENTS} placements"));
        }
        visit(layer, &chain, maps);
        used.extend(chain);
    }
    Ok(())
}
