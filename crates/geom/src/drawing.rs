//! Parametric drawing rulers. The editable recipe is small and independent of a canvas.
//! Painting, guide display and path export share its sampled outline in document pixels.
//! Positive angles turn clockwise, as document y increases down the page.
use crate::symmetry::MAX_COORDINATE;
use serde::{Deserialize, Serialize};

mod generate;
mod track;
pub use track::Track;
#[cfg(test)]
mod tests;

/// Upper bounds also apply when recipes come from a preset file or a saved document.
pub const MAX_CUSTOM_POINTS: usize = 4096;
pub const MAX_MODIFIERS: usize = 16;
const MAX_POINTS: usize = 8192;
const EPS: f64 = 1e-8;
type Pt = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    Line,
    Arc,
    Circle,
    Ellipse,
    Rectangle,
    RoundedRectangle,
    Polygon,
    Star,
    Gear,
    Spiral,
    Wave,
    Flower,
}

impl Shape {
    pub const ALL: [Self; 12] = [
        Self::Line,
        Self::Arc,
        Self::Circle,
        Self::Ellipse,
        Self::Rectangle,
        Self::RoundedRectangle,
        Self::Polygon,
        Self::Star,
        Self::Gear,
        Self::Spiral,
        Self::Wave,
        Self::Flower,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Line => "Line",
            Self::Arc => "Arc",
            Self::Circle => "Circle",
            Self::Ellipse => "Ellipse",
            Self::Rectangle => "Rectangle",
            Self::RoundedRectangle => "Rounded Rectangle",
            Self::Polygon => "Polygon",
            Self::Star => "Star",
            Self::Gear => "Gear",
            Self::Spiral => "Spiral",
            Self::Wave => "Wave",
            Self::Flower => "Flower",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Arc => "arc",
            Self::Circle => "circle",
            Self::Ellipse => "ellipse",
            Self::Rectangle => "rectangle",
            Self::RoundedRectangle => "roundedRectangle",
            Self::Polygon => "polygon",
            Self::Star => "star",
            Self::Gear => "gear",
            Self::Spiral => "spiral",
            Self::Wave => "wave",
            Self::Flower => "flower",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase")]
pub enum ModifierKind {
    Wave,
    Twist,
    Taper,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(default, rename_all = "camelCase")]
pub struct Modifier {
    pub enabled: bool,
    pub kind: ModifierKind,
    /// Wave height in px, twist in degrees at the reference radius, or signed taper fraction.
    pub amount: f64,
    pub frequency: f64,
    pub phase: f64,
}

impl Modifier {
    pub fn new(kind: ModifierKind) -> Self {
        let amount = match kind {
            ModifierKind::Wave => 10.0,
            ModifierKind::Twist => 45.0,
            ModifierKind::Taper => 0.4,
        };
        Self { kind, enabled: true, amount, frequency: 6.0, phase: 0.0 }
    }

    fn check(&self) -> Result<(), String> {
        let limit = match self.kind {
            ModifierKind::Wave => 100_000.0,
            ModifierKind::Twist => 3600.0,
            ModifierKind::Taper => 1.0,
        };
        range("Modifier amount", self.amount, -limit, limit)?;
        range("Modifier frequency", self.frequency, 0.1, 128.0)?;
        range("Modifier phase", self.phase, -360.0, 360.0)
    }
}

impl Default for Modifier {
    fn default() -> Self {
        Self::new(ModifierKind::Wave)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(default, rename_all = "camelCase")]
pub struct Geometry {
    pub shape: Shape,
    pub center: Pt,
    pub width: f64,
    pub height: f64,
    pub rotation: f64,
    /// Angles in degrees, measured from the positive x axis for an arc or spiral.
    pub start: f64,
    pub sweep: f64,
    pub count: u32,
    /// Inner / outer radius and fractions of one period occupied by tip and root.
    pub inner: f64,
    pub tip: f64,
    pub root: f64,
    /// Signed fraction of the available side spacing to lean towards either neighbour.
    pub skew: f64,
    pub corner: f64,
    pub turns: f64,
    /// Spiral radius is proportional to elapsed turns raised to this exponent.
    pub growth: f64,
    pub amplitude: f64,
    pub frequency: f64,
    pub phase: f64,
    pub closed: bool,
    /// A sampled path in local bounding-box coordinates, centred on zero. A nonempty
    /// path replaces the preset generator, keeping the same modifiers and placement.
    pub custom: Vec<Pt>,
    pub modifiers: Vec<Modifier>,
}

impl Default for Geometry {
    fn default() -> Self {
        Self::preset(Shape::Line, [0.0; 2], 256.0)
    }
}

impl Geometry {
    pub fn preset(shape: Shape, center: Pt, size: f64) -> Self {
        let mut g = Self {
            shape,
            center,
            width: size,
            height: size,
            rotation: 0.0,
            start: 0.0,
            sweep: 360.0,
            count: 6,
            inner: 0.5,
            tip: 0.0,
            root: 0.0,
            skew: 0.0,
            corner: 0.0,
            turns: 3.0,
            growth: 1.0,
            amplitude: size * 0.08,
            frequency: 3.0,
            phase: 0.0,
            closed: true,
            custom: Vec::new(),
            modifiers: Vec::new(),
        };
        match shape {
            Shape::Line | Shape::Wave | Shape::Spiral => g.closed = false,
            Shape::Arc => {
                g.closed = false;
                g.sweep = 180.0;
                g.start = -180.0;
            }
            Shape::Ellipse | Shape::Rectangle | Shape::RoundedRectangle => {
                g.height *= 0.65;
                if shape == Shape::RoundedRectangle {
                    g.corner = size * 0.1;
                }
            }
            Shape::Star => g.count = 5,
            Shape::Gear => {
                g.count = 16;
                g.inner = 0.8;
                g.tip = 0.35;
                g.root = 0.35;
            }
            Shape::Flower => g.inner = 0.7,
            Shape::Circle | Shape::Polygon => {}
        }
        g
    }

    pub fn check(&self) -> Result<(), String> {
        for (name, value, min, max) in [
            ("Center X", self.center[0], -MAX_COORDINATE, MAX_COORDINATE),
            ("Center Y", self.center[1], -MAX_COORDINATE, MAX_COORDINATE),
            ("Width", self.width, 0.01, MAX_COORDINATE),
            ("Height", self.height, 0.01, MAX_COORDINATE),
            ("Rotation", self.rotation, -MAX_COORDINATE, MAX_COORDINATE),
            ("Start angle", self.start, -360.0, 360.0),
            ("Sweep angle", self.sweep, -360.0, 360.0),
            ("Repetitions", self.count as f64, 3.0, 128.0),
            ("Inner radius", self.inner, 0.01, 1.0),
            ("Tip width", self.tip, 0.0, 1.0),
            ("Root width", self.root, 0.0, 1.0),
            ("Skew", self.skew, -1.0, 1.0),
            ("Corner radius", self.corner, 0.0, 100_000.0),
            ("Turns", self.turns, 0.1, 64.0),
            ("Growth", self.growth, 0.1, 8.0),
            ("Amplitude", self.amplitude, 0.0, 100_000.0),
            ("Frequency", self.frequency, 0.1, 128.0),
            ("Phase", self.phase, -360.0, 360.0),
        ] {
            range(name, value, min, max)?;
        }
        if self.tip + self.root > 1.0 + EPS {
            return Err("Tip and root widths together cannot exceed one repeat.".into());
        }
        if self.custom.is_empty() && matches!(self.shape, Shape::Circle | Shape::Ellipse | Shape::Arc) && self.sweep.abs() < EPS {
            return Err("Sweep angle must be nonzero.".into());
        }
        if self.custom.len() == 1 || self.custom.len() > MAX_CUSTOM_POINTS {
            return Err(format!("Custom rulers need 2 to {MAX_CUSTOM_POINTS} points."));
        }
        if self.custom.iter().flatten().any(|v| !(-1.0..=1.0).contains(v)) {
            return Err("Custom points are outside the local ruler bounds.".into());
        }
        if self.modifiers.len() > MAX_MODIFIERS {
            return Err(format!("At most {MAX_MODIFIERS} modifiers can be attached to a ruler."));
        }
        self.modifiers.iter().try_for_each(Modifier::check)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Along,
    Perpendicular,
    Radial,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(default, rename_all = "camelCase")]
pub struct Constraint {
    pub mode: Mode,
    pub parallel: bool,
    pub proportional: bool,
    /// Clockwise degrees of turn at the ruler's outer radius.
    pub bend: f64,
    pub strength: f64,
    /// Acquisition distance in document pixels. Zero means anywhere.
    pub distance: f64,
    pub extend: bool,
}

impl Default for Constraint {
    fn default() -> Self {
        Self { mode: Mode::Along, parallel: false, proportional: false, bend: 0.0, strength: 1.0, distance: 0.0, extend: false }
    }
}

impl Constraint {
    pub fn check(&self) -> Result<(), String> {
        range("Bend", self.bend, -360.0, 360.0)?;
        range("Strength", self.strength, 0.0, 1.0)?;
        range("Snap distance", self.distance, 0.0, MAX_COORDINATE)
    }
}

/// Polyline without a repeated end point. Closing segment runs from last to first.
#[derive(Clone, Debug, Default, PartialEq, craft_ui_macros::PlainData)]
pub struct Outline {
    pub points: Vec<Pt>,
    pub closed: bool,
}

impl Outline {
    fn edges(&self) -> usize {
        self.points.len().saturating_sub(usize::from(!self.closed))
    }

    fn edge(&self, i: usize) -> (Pt, Pt) {
        (self.points[i], self.points[(i + 1) % self.points.len()])
    }

    fn clean(&mut self) {
        self.points.dedup_by(|a, b| len(sub(*a, *b)) <= EPS);
        if self.closed && self.points.len() > 1 && len(sub(self.points[0], self.points[self.points.len() - 1])) <= EPS {
            self.points.pop();
        }
    }
}

fn range(name: &str, v: f64, min: f64, max: f64) -> Result<(), String> {
    if (min..=max).contains(&v) { Ok(()) } else { Err(format!("{name} must be between {min} and {max}.")) }
}

fn valid(p: Pt) -> bool {
    p.into_iter().all(|v| v.abs() <= 8.0 * MAX_COORDINATE)
}
fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn scale(p: Pt, s: f64) -> Pt {
    [p[0] * s, p[1] * s]
}
fn len(p: Pt) -> f64 {
    p[0].hypot(p[1])
}
fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: Pt, b: Pt) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn unit(p: Pt) -> Pt {
    let d = len(p);
    if d < EPS { [0.0; 2] } else { scale(p, d.recip()) }
}
fn normal(p: Pt) -> Pt {
    [-p[1], p[0]]
}
fn rotate(p: Pt, a: f64) -> Pt {
    let (s, c) = a.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}
