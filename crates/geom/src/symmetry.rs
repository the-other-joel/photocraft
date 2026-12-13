//! Painting symmetry presets: straight axes, and Radial and Mandala with their segment count.
//! Geometry is independent of pixels and the UI.

use crate::Affine;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

/// Bound the same total in both the live compositor and the stroke resolver.
pub const MAX_PLACEMENTS: usize = 64;
const MAX_RULER_SEGMENTS: u8 = 32;

/// Matrix products accumulated in different orders may differ by roundoff.
/// Translation is in document pixels, unlike the dimensionless linear part.
pub fn same_transform(a: &Affine, b: &Affine) -> bool {
    a.m.iter().zip(b.m).enumerate().all(|(i, (a, b))| (a - b).abs() < if i < 4 { 1e-12 } else { 1e-7 })
}

/// Map positions while letting the caller retain any stylus-specific data.
pub trait SymmetryPoint {
    fn mapped(&self, transform: &Affine) -> Self;
}

pub const MAX_COORDINATE: f64 = 1_000_000.0;
/// Mandala's segment count bounds and default, as measured in the reference application.
pub const MANDALA_AXES: RangeInclusive<u8> = 3..=10;
pub const MANDALA_DEFAULT_AXES: u8 = 3;
/// Radial's segment count bounds and default, as measured in the reference application.
pub const RADIAL_SEGMENTS: RangeInclusive<u8> = 2..=12;
pub const RADIAL_DEFAULT_SEGMENTS: u8 = 5;

/// The Diagonal preset's starting direction, in clockwise degrees over +x (document Y points
/// down). The centred 75 % box has the canvas' own aspect, so its diagonal runs at
/// `atan2(height, width)`: 45° only on a square canvas. `None` when a dimension is zero, which
/// leaves no diagonal to follow.
#[must_use = "the Diagonal preset needs the canvas angle to start on the canvas diagonal"]
pub fn diagonal_start_angle(canvas: [u32; 2]) -> Option<f64> {
    let (width, height) = (f64::from(canvas[0]), f64::from(canvas[1]));
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    Some(height.atan2(width).to_degrees())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "lowercase")]
pub enum SymmetryMode {
    Vertical,
    Horizontal,
    Dual,
    Diagonal,
    /// `axes` copies turned 360°/axes apart about the centre, with no reflection (the cyclic
    /// group C_axes). The guides are rays from the centre.
    Radial,
    /// `axes` mirror lines through the centre, 180°/axes apart (the dihedral group D_axes): the
    /// `axes` turns of the stroke, each also mirrored.
    Mandala,
}

impl SymmetryMode {
    pub const ALL: [Self; 6] = [Self::Vertical, Self::Horizontal, Self::Dual, Self::Diagonal, Self::Radial, Self::Mandala];
    pub fn id(self) -> &'static str {
        match self {
            Self::Vertical => "vertical",
            Self::Horizontal => "horizontal",
            Self::Dual => "dual",
            Self::Diagonal => "diagonal",
            Self::Radial => "radial",
            Self::Mandala => "mandala",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == id)
    }
    /// The Mandala or Radial segment counts the user may pick; `None` for a fixed count.
    pub fn axes_range(self) -> Option<RangeInclusive<u8>> {
        match self {
            Self::Mandala => Some(MANDALA_AXES),
            Self::Radial => Some(RADIAL_SEGMENTS),
            _ => None,
        }
    }
    /// Attached rulers can use more segments than the standard preset dialog.
    pub fn ruler_axes_range(self) -> Option<RangeInclusive<u8>> {
        self.axes_range().map(|range| *range.start()..=MAX_RULER_SEGMENTS)
    }
    /// The segment count a new Radial or Mandala symmetry starts with; the fixed axis count of the others.
    pub fn default_axes(self) -> u8 {
        match self {
            Self::Dual => 2,
            Self::Mandala => MANDALA_DEFAULT_AXES,
            Self::Radial => RADIAL_DEFAULT_SEGMENTS,
            _ => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, craft_ui_macros::PlainData)]
pub struct PresetSymmetry {
    pub mode: SymmetryMode,
    pub center: [f64; 2],
    /// Clockwise degrees relative to the mode's initial direction (document Y points down).
    pub rotation: f64,
    /// Axis count, fixed by the mode except for Mandala ([`MANDALA_AXES`]) and Radial's segment
    /// count ([`RADIAL_SEGMENTS`]).
    pub axes: u8,
}

impl PresetSymmetry {
    pub fn new(mode: SymmetryMode, center: [f64; 2], rotation: f64) -> Option<Self> {
        if !rotation.is_finite() || !center.iter().all(|x| x.is_finite() && x.abs() <= MAX_COORDINATE) {
            return None;
        }
        Some(Self { mode, center, rotation: rotation.rem_euclid(360.0), axes: mode.default_axes() })
    }
    /// Whether the segment count is the user's choice (Mandala, Radial).
    pub fn has_axes(self) -> bool {
        self.mode.axes_range().is_some()
    }
    /// Set the Mandala or Radial segment count; `None` when out of range. Other modes keep their
    /// fixed count.
    pub fn with_axes(self, axes: u8) -> Option<Self> {
        self.checked_count(axes, self.mode.axes_range())
    }
    /// Accept the full count saved on a document, folder or layer ruler.
    pub fn with_ruler_axes(self, axes: u8) -> Option<Self> {
        self.checked_count(axes, self.mode.ruler_axes_range())
    }
    fn checked_count(self, axes: u8, range: Option<RangeInclusive<u8>>) -> Option<Self> {
        match range {
            Some(range) if range.contains(&axes) => Some(Self { axes, ..self }),
            Some(_) => None,
            None => Some(self),
        }
    }
    /// The preset for a canvas of `canvas` pixels. Diagonal starts along that canvas' diagonal
    /// instead of the fixed 45° line [`Self::directions`] gives it, so the canvas angle is folded
    /// into `rotation`, which still means "turned away from the mode's start". Every other mode,
    /// and every `canvas` other than a degenerate one, is [`Self::new`].
    pub fn for_canvas(mode: SymmetryMode, center: [f64; 2], rotation: f64, canvas: [u32; 2]) -> Option<Self> {
        let start = match mode {
            SymmetryMode::Diagonal => diagonal_start_angle(canvas)? - 45.0,
            _ => 0.0,
        };
        Self::new(mode, center, rotation + start)
    }
    /// Axis directions; for Radial, the spokes' directions from the centre, the first pointing up;
    /// for Mandala, its mirror lines, the first vertical.
    pub fn directions(self) -> Vec<[f64; 2]> {
        let initial: f64 = match self.mode {
            SymmetryMode::Horizontal => 0.0,
            SymmetryMode::Diagonal => 45.0,
            SymmetryMode::Radial => 270.0,
            _ => 90.0,
        };
        let a = (initial + self.rotation).to_radians();
        let first = [a.cos(), a.sin()];
        match self.mode {
            SymmetryMode::Dual => vec![first, [-first[1], first[0]]],
            SymmetryMode::Mandala | SymmetryMode::Radial => {
                let turn = if self.mode == SymmetryMode::Radial { 360.0 } else { 180.0 };
                let step = turn / f64::from(self.axes.max(1));
                (0..self.axes).map(|k| (initial + self.rotation + step * f64::from(k)).to_radians()).map(|a| [a.cos(), a.sin()]).collect()
            }
            _ => vec![first],
        }
    }
    /// Copies painted besides the original stroke: Dual and Mandala add the rotations that
    /// composing two reflections produces (N reflections + N-1 rotations for N lines).
    pub fn mirror_count(self) -> usize {
        match self.mode {
            SymmetryMode::Dual => 3,
            SymmetryMode::Mandala => 2 * usize::from(self.axes.max(1)) - 1,
            SymmetryMode::Radial => usize::from(self.axes.max(1)) - 1,
            _ => 1,
        }
    }
    /// All non-identity placements, ordered by mirror line and then by turn.
    /// Keep this order stable for live copy selection and paint pass buffers.
    pub fn transforms(self) -> Vec<Affine> {
        let [x, y] = self.center;
        // A residual cos(90°) can move an exact pixel boundary to the
        // adjacent cell. Stabilize quadrants before translating the center.
        let clean = |v: f64| if (v - v.round()).abs() < 1e-14 { v.round() } else { v };
        let mut copies = Vec::with_capacity(self.mirror_count());
        if self.mode != SymmetryMode::Radial {
            for [dx, dy] in self.directions() {
                let a = clean(dx * dx - dy * dy);
                let b = clean(2.0 * dx * dy);
                copies.push(Affine { m: [a, b, b, -a, x - a * x - b * y, y - b * x + a * y] });
            }
        }
        if self.mode == SymmetryMode::Dual || self.has_axes() {
            for k in 1..self.axes {
                let turn = Affine::rotate(std::f64::consts::TAU * f64::from(k) / f64::from(self.axes));
                let turn = Affine { m: turn.m.map(clean) };
                copies.push(Affine::translate(x, y).mul(&turn).mul(&Affine::translate(-x, -y)));
            }
        }
        copies
    }

    pub fn reflected_passes<T: SymmetryPoint>(self, points: &[T]) -> Vec<Vec<T>> {
        self.transforms().into_iter().map(|map| points.iter().map(|p| p.mapped(&map)).collect()).collect()
    }
    /// Clip infinite axes (Radial: rays from the centre) to document bounds without assuming that
    /// their centre is inside.
    pub fn segments(self, size: [f64; 2]) -> Vec<[[f64; 2]; 2]> {
        self.directions()
            .into_iter()
            .filter_map(|d| {
                let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
                for ((origin, direction), extent) in self.center.into_iter().zip(d).zip(size) {
                    if direction.abs() < 1e-12 {
                        if origin < 0.0 || origin > extent {
                            return None;
                        }
                    } else {
                        let (a, b) = (-origin / direction, (extent - origin) / direction);
                        lo = lo.max(a.min(b));
                        hi = hi.min(a.max(b));
                    }
                }
                if self.mode == SymmetryMode::Radial {
                    lo = lo.max(0.0);
                }
                if !lo.is_finite() || !hi.is_finite() || hi < lo {
                    return None;
                }
                Some([[self.center[0] + lo * d[0], self.center[1] + lo * d[1]], [self.center[0] + hi * d[0], self.center[1] + hi * d[1]]])
            })
            .collect()
    }
}
