//! Persistent drawing guides. A ruler owns its parameter values, even if the
//! preset it was created from later changes. Coordinates are document pixels.
use crate::{LayerId, Subpath};
use photocraft_geom::{
    Affine, Point,
    drawing::{Constraint, Geometry, Outline, Shape},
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
        self.outline().map(|_| ())
    }

    fn frame(&self) -> Affine {
        let [x, y] = self.geometry.center;
        let [a, b, c, d] = self.basis;
        Affine { m: [a, b, c, d, x - a * x - c * y, y - b * x - d * y] }
    }

    pub fn outline(&self) -> Result<Outline, String> {
        let mut out = self.geometry.outline()?;
        let frame = self.frame();
        for p in &mut out.points {
            *p = map(frame, *p);
            if !valid(*p) {
                return Err("Drawing ruler extends beyond supported coordinates".into());
            }
        }
        Ok(out)
    }

    /// Recover handles when exporting an unmodified captured curve. A
    /// deformed curve instead uses its evaluated outline.
    pub fn editable_curve(&self) -> Option<Subpath> {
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
