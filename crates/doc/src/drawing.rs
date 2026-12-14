//! Persistent drawing guides. A ruler owns its parameter values, even if the
//! preset it was created from later changes. Coordinates are document pixels.
use crate::{
    LayerId, Subpath,
    perspective::{PerspectiveBinding, PerspectiveState},
};
use photocraft_geom::{
    Affine, Point,
    drawing::{Constraint, Geometry, Outline, Shape},
    perspective::Projection,
};
use serde::{Deserialize, Serialize};

pub const MAX_RULERS: usize = 64;

/// The starting recipe is descriptive only. Rendering never requires a preset library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase")]
pub enum DrawingPreset {
    Shape(Shape),
    Parallel,
    Concentric,
    Rays,
    Curves,
    User(String),
}

impl Default for DrawingPreset {
    fn default() -> Self {
        Self::Shape(Shape::Line)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(deny_unknown_fields)]
pub struct PresetOrigin {
    pub recipe: DrawingPreset,
    /// Original scale for comparing pixel-valued settings after a resize.
    pub size: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct DrawingRuler {
    pub name: String,
    pub owner: Option<LayerId>,
    pub enabled: bool,
    pub visible: bool,
    pub locked: bool,
    pub geometry: Geometry,
    pub constraint: Constraint,
    pub pivot: Option<[f64; 2]>,
    pub color: [u8; 3],
    pub opacity: f64,
    pub pins: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<PresetOrigin>,
    /// Normalized editable source for a captured Bézier or freehand path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Subpath>,
    /// Linear part of transformations inherited from the owner, about center.
    pub basis: [f64; 4],
    /// A live reference to a shared working plane. The recipe above remains in
    /// source coordinates, including captured curves and their editable handles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub perspective: Option<PerspectiveBinding>,
}

impl Default for DrawingRuler {
    fn default() -> Self {
        Self {
            name: "Drawing Ruler".into(),
            owner: None,
            enabled: true,
            visible: true,
            locked: false,
            geometry: Geometry::default(),
            constraint: Constraint::default(),
            pivot: None,
            color: [49, 141, 245],
            opacity: 0.9,
            pins: vec![],
            preset: None,
            source: None,
            basis: [1., 0., 0., 1.],
            perspective: None,
        }
    }
}

impl DrawingRuler {
    pub fn check(&self) -> Result<(), String> {
        if let Some(origin) = &self.preset
            && (!(0.01..=1e6).contains(&origin.size)
                || matches!(&origin.recipe, DrawingPreset::User(name) if name.trim().is_empty() || name.len() > 128 || name.chars().any(char::is_control)))
        {
            return Err("Invalid drawing preset origin".into());
        }
        if self.name.trim().is_empty() || self.name.len() > 256 || self.name.chars().any(char::is_control) {
            return Err("Choose a ruler name between 1 and 256 bytes without control characters".into());
        }
        if !(0.0..=1.0).contains(&self.opacity) || self.pins.len() > 64 || self.pins.iter().any(|s| s.len() > 96) {
            return Err("Invalid ruler appearance or pinned settings".into());
        }
        if self.pivot.is_some_and(|p| !valid(p)) || self.basis.iter().any(|v| !v.is_finite() || v.abs() > 1e6) || self.frame().inverse().is_none() {
            return Err("Invalid drawing ruler pivot or transform".into());
        }
        if let Some(s) = &self.source
            && (!(2..=4096).contains(&s.knots.len()) || s.knots.iter().any(|k| [k.anchor, k.in_ctrl, k.out_ctrl].iter().any(|p| !valid([p.x, p.y]))))
        {
            return Err("Invalid drawing ruler source curve".into());
        }
        self.geometry.check()?;
        self.constraint.check()?;
        if let Some(binding) = &self.perspective {
            binding.check()?;
        }
        self.outline().map(|_| ())
    }

    fn frame(&self) -> Affine {
        let [x, y] = self.geometry.center;
        let [a, b, c, d] = self.basis;
        Affine { m: [a, b, c, d, x - a * x - c * y, y - b * x - d * y] }
    }

    pub fn outline(&self) -> Result<Outline, String> {
        self.frame_outline(self.geometry.outline()?)
    }

    fn frame_outline(&self, mut out: Outline) -> Result<Outline, String> {
        let frame = self.frame();
        for p in &mut out.points {
            *p = map(frame, *p);
            if !valid(*p) {
                return Err("Drawing ruler extends beyond supported coordinates".into());
            }
        }
        Ok(out)
    }

    pub fn projection(&self, perspectives: &PerspectiveState) -> Result<Option<Projection>, String> {
        self.perspective.as_ref().map(|binding| binding.projection(perspectives)).transpose()
    }

    /// Every screen-space consumer uses this resolver so the preview, brush,
    /// export and selection all observe the same live camera and plane.
    pub fn projected_outline(&self, perspectives: &PerspectiveState) -> Result<Outline, String> {
        let source = self.resolved_source_outline(perspectives)?;
        match self.projection(perspectives)? {
            Some(projection) => projection.outline(&source),
            None => Ok(source),
        }
    }

    /// Sample curved source geometry finely enough for its projected scale.
    /// The same contour feeds both the guide display and brush constraints.
    pub fn resolved_source_outline(&self, perspectives: &PerspectiveState) -> Result<Outline, String> {
        let source = self.outline()?;
        let Some(projection) = self.projection(perspectives)? else { return Ok(source) };
        // Validate visibility before estimating quality. A contour crossing the
        // camera plane must not request an unbounded number of samples.
        projection.outline(&source)?;
        let magnification =
            source.points.iter().copied().chain(std::iter::once(self.geometry.center)).filter_map(|point| projection.local_max_scale(point)).fold(1., f64::max);
        // The source frame may already have a non-uniform owner transform.
        // The row/column norm bound is one for an unscaled identity frame.
        let [a, b, c, d] = self.basis.map(f64::abs);
        let frame_scale = ((a + b).max(c + d) * (a + c).max(b + d)).sqrt().max(1.);
        let quality = magnification * frame_scale;
        if quality <= 1. {
            return Ok(source);
        }
        self.frame_outline(self.geometry.outline_with_quality(quality * 1.5)?)
    }

    /// Retain the recipe, apparent centre and approximate size when assigning
    /// a different working plane. Foreshortening comes from the chosen plane.
    pub fn attach(&mut self, perspectives: &PerspectiveState, plane: u64) -> Result<(), String> {
        self.attach_at(perspectives, plane, false)
    }

    /// A new ruler normally starts at the canvas centre. When that point is on
    /// the plane's horizon, use the plane origin so choosing Ground or Side can
    /// still create a usable ruler without an impossible screen-space anchor.
    pub fn attach_new(&mut self, perspectives: &PerspectiveState, plane: u64) -> Result<(), String> {
        self.attach_at(perspectives, plane, self.perspective.is_none())
    }

    fn attach_at(&mut self, perspectives: &PerspectiveState, plane: u64, new_ruler: bool) -> Result<(), String> {
        let previous = self.projection(perspectives)?;
        let source_origin = self.geometry.center;
        let (center, magnification) = match previous {
            Some(projection) => {
                (projection.project(source_origin).ok_or("The ruler's centre is outside the perspective view")?, projection_scale(&projection, source_origin)?)
            }
            None => (source_origin, 1.),
        };
        let mut binding = PerspectiveBinding { plane, source_origin, anchor: [0., 0.], scale: 1., canvas: Affine::IDENTITY };
        let initial = binding.projection(perspectives)?;
        // This projection interprets source_origin as plane (0,0), so subtract
        // that source origin to recover the actual plane-local position.
        if let Some(anchor) = initial.unproject(center) {
            binding.anchor = [anchor[0] - source_origin[0], anchor[1] - source_origin[1]];
        } else if !new_ruler {
            return Err(
                "Move the ruler onto the visible part of this working plane before attaching it; its centre cannot lie on or beyond the plane's horizon".into(),
            );
        }
        let placed = binding.projection(perspectives)?;
        binding.scale = magnification / projection_scale(&placed, source_origin)?;
        binding.check()?;
        let mut candidate = self.clone();
        candidate.perspective = Some(binding);
        candidate.projected_outline(perspectives)?;
        *self = candidate;
        Ok(())
    }

    /// Return to an ordinary parametric ruler without losing its editable
    /// recipe. Keep its apparent centre and local scale; its contour becomes
    /// the unprojected shape again.
    pub fn detach(&mut self, perspectives: &PerspectiveState) -> Result<(), String> {
        let Some(projection) = self.projection(perspectives)? else { return Ok(()) };
        let origin = self.geometry.center;
        let center = projection.project(origin).ok_or("The ruler's centre is outside the perspective view")?;
        let scale = projection_scale(&projection, origin)?;
        let mut candidate = self.clone();
        candidate.perspective = None;
        // Apply one affine to the source frame rather than rewriting individual
        // dimensions: modifier distances and custom Bézier data stay coherent.
        candidate.transform(Affine { m: [scale, 0., 0., scale, center[0] - scale * origin[0], center[1] - scale * origin[1]] })?;
        *self = candidate;
        Ok(())
    }

    /// Recover handles when exporting an unmodified captured curve. A
    /// deformed curve instead uses its evaluated outline.
    pub fn editable_curve(&self) -> Option<Subpath> {
        if self.perspective.is_some() {
            // A projective curve is not generally a polynomial cubic. Export
            // the resolved outline instead of silently dropping perspective.
            return None;
        }
        let g = &self.geometry;
        if g.custom.is_empty() || g.corner > 0. || g.modifiers.iter().any(|m| m.enabled) {
            return None;
        }
        let mut path = self.source.clone()?;
        let [x, y] = g.center;
        let a =
            Affine { m: [g.width, 0., 0., g.height, 0., 0.] }.then(&Affine::rotate(g.rotation.to_radians())).then(&Affine::translate(x, y)).then(&self.frame());
        for k in &mut path.knots {
            *k = k.transform(&a);
            if [k.anchor, k.in_ctrl, k.out_ctrl].iter().any(|p| !valid([p.x, p.y])) {
                return None;
            }
        }
        path.closed = g.closed;
        Some(path)
    }

    pub fn transform(&mut self, a: Affine) -> Result<(), String> {
        let mut result = self.clone();
        if let Some(binding) = &mut result.perspective {
            binding.canvas = binding.canvas.then(&a);
            result.check()?;
            *self = result;
            return Ok(());
        }
        let [xx, xy, yx, yy, _, _] = self.frame().then(&a).m;
        result.basis = [xx, xy, yx, yy];
        result.geometry.center = map(a, self.geometry.center);
        result.pivot = self.pivot.map(|p| map(a, p));
        if a.determinant() < 0.0 {
            result.constraint.bend = -result.constraint.bend;
        }
        result.check()?;
        *self = result;
        Ok(())
    }
}

fn projection_scale(projection: &Projection, point: [f64; 2]) -> Result<f64, String> {
    projection.local_scale(point).filter(|scale| *scale >= 1e-6).ok_or_else(|| "This working plane is too close to edge-on at the ruler's centre".into())
}

fn valid(p: [f64; 2]) -> bool {
    p.into_iter().all(|v| v.is_finite() && v.abs() <= 1e6)
}
fn map(a: Affine, p: [f64; 2]) -> [f64; 2] {
    let p = a.apply(Point::new(p[0], p[1]));
    [p.x, p.y]
}

pub fn check_set(rulers: &[DrawingRuler]) -> Result<(), String> {
    if rulers.len() > MAX_RULERS {
        return Err(format!("A document can have up to {MAX_RULERS} drawing rulers"));
    }
    for (i, r) in rulers.iter().enumerate() {
        if rulers[..i].iter().any(|x| x.name == r.name) {
            return Err("Choose a unique drawing ruler name".into());
        }
        r.check()?
    }
    Ok(())
}
