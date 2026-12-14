//! Shared linear perspective cameras and working planes. Shapes stay in their
//! editable two-dimensional coordinates; projection is a separate final step.
use crate::symmetry::MAX_COORDINATE;
use serde::{Deserialize, Serialize};

mod projection;
pub use projection::Projection;
#[cfg(test)]
mod tests;

type Point2 = [f64; 2];
type Point3 = [f64; 3];
const EPS: f64 = 1e-10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase")]
pub enum Preset {
    OnePoint,
    #[default]
    TwoPoint,
    ThreePoint,
}

impl Preset {
    pub const ALL: [Self; 3] = [Self::OnePoint, Self::TwoPoint, Self::ThreePoint];

    pub fn label(self) -> &'static str {
        match self {
            Self::OnePoint => "One Point",
            Self::TwoPoint => "Two Point",
            Self::ThreePoint => "Three Point",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::OnePoint => "onePoint",
            Self::TwoPoint => "twoPoint",
            Self::ThreePoint => "threePoint",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// World axes are x right, y down and z forward. The camera rotates the world
/// by yaw, pitch, then roll, and translates it forward by `distance`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Camera {
    pub center: Point2,
    pub focal: f64,
    pub distance: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self::preset(Preset::TwoPoint, [0.; 2], 1000.)
    }
}

impl Camera {
    pub fn preset(preset: Preset, center: Point2, size: f64) -> Self {
        let focal = size.clamp(100., MAX_COORDINATE);
        let mut camera = Self { center, focal, distance: focal, yaw: 0., pitch: 0., roll: 0. };
        camera.apply_preset(preset);
        camera
    }

    /// Change the view without moving the camera's canvas origin or changing scale.
    pub fn apply_preset(&mut self, preset: Preset) {
        self.yaw = if preset == Preset::OnePoint { 0. } else { 35. };
        self.pitch = if preset == Preset::ThreePoint { 25. } else { 0. };
        self.roll = 0.;
    }

    pub fn check(&self) -> Result<(), String> {
        if !bounded(self.center)
            || !(1.0..=MAX_COORDINATE).contains(&self.focal)
            || !(1.0..=MAX_COORDINATE).contains(&self.distance)
            || !angles([self.yaw, self.pitch, self.roll])
        {
            return Err("Invalid perspective camera position, distance, focal length or rotation".into());
        }
        Ok(())
    }

    pub fn project(&self, point: Point3) -> Option<Point2> {
        self.check().ok()?;
        if !bounded(point) {
            return None;
        }
        let [x, y, z] = self.view(point);
        if z < self.near() {
            return None;
        }
        let p = [self.center[0] + self.focal * x / z, self.center[1] + self.focal * y / z];
        bounded(p).then_some(p)
    }

    /// A direction parallel to the image plane has its vanishing point at
    /// infinity. Retain it as a direction instead of inventing a distant point.
    pub fn vanishing(&self, direction: Point3) -> Option<Vanishing> {
        self.check().ok()?;
        if !bounded(direction) || norm(direction) < EPS {
            return None;
        }
        let [x, y, z] = self.direction(direction);
        if z.abs() <= EPS * norm(direction) {
            let length = x.hypot(y);
            return (length > EPS).then_some(Vanishing::Direction([x / length, y / length]));
        }
        let point = [self.center[0] + self.focal * x / z, self.center[1] + self.focal * y / z];
        point.iter().all(|v| v.is_finite()).then_some(Vanishing::Point(point))
    }

    fn direction(&self, p: Point3) -> Point3 {
        // Camera yaw precedes pitch so two-point perspective retains verticals.
        rotate_z(rotate_x(rotate_y(p, self.yaw), self.pitch), self.roll)
    }

    fn view(&self, p: Point3) -> Point3 {
        let mut p = self.direction(p);
        p[2] += self.distance;
        p
    }

    fn near(&self) -> f64 {
        (self.distance * 1e-6).max(0.001)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Vanishing {
    Point(Point2),
    Direction(Point2),
}

impl Vanishing {
    /// Unit image direction of a line through `point` in this axis family.
    pub fn direction(self, point: Point2) -> Option<Point2> {
        let d = match self {
            Self::Point(p) => [p[0] - point[0], p[1] - point[1]],
            Self::Direction(d) => d,
        };
        let length = d[0].hypot(d[1]);
        (length.is_finite() && length > EPS).then_some([d[0] / length, d[1] / length])
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase")]
pub enum PlaneKind {
    #[default]
    Front,
    Ground,
    Side,
}

impl PlaneKind {
    pub const ALL: [Self; 3] = [Self::Front, Self::Ground, Self::Side];

    pub fn label(self) -> &'static str {
        match self {
            Self::Front => "Front",
            Self::Ground => "Ground",
            Self::Side => "Side",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Ground => "ground",
            Self::Side => "side",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// A plane's position belongs to the shared surface, not to any shape on it.
/// Rotation is in degrees, applied around local x, then y, then z.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanePose {
    pub origin: Point3,
    pub rotation: Point3,
}

impl PlanePose {
    /// Orientation only. The caller places side and ground planes away from
    /// the camera position when their default orientation would be edge-on.
    pub fn preset(kind: PlaneKind) -> Self {
        let rotation = match kind {
            PlaneKind::Front => [0.; 3],
            PlaneKind::Ground => [90., 0., 0.],
            PlaneKind::Side => [0., 90., 0.],
        };
        Self { origin: [0.; 3], rotation }
    }

    pub fn check(&self) -> Result<(), String> {
        if !bounded(self.origin) || !angles(self.rotation) {
            return Err("Invalid working-plane position or rotation".into());
        }
        Ok(())
    }

    /// Local u, v, or surface normal, in world space. Invalid indices return zero.
    pub fn axis(&self, index: usize) -> Point3 {
        let mut axis = [0.; 3];
        if let Some(value) = axis.get_mut(index) {
            *value = 1.;
        }
        self.direction(axis)
    }

    pub fn point(&self, p: Point2) -> Point3 {
        let q = self.direction([p[0], p[1], 0.]);
        [q[0] + self.origin[0], q[1] + self.origin[1], q[2] + self.origin[2]]
    }

    fn direction(&self, p: Point3) -> Point3 {
        rotate_z(rotate_y(rotate_x(p, self.rotation[0]), self.rotation[1]), self.rotation[2])
    }
}

fn bounded<const N: usize>(p: [f64; N]) -> bool {
    p.into_iter().all(|v| v.abs() <= MAX_COORDINATE)
}

fn angles(p: Point3) -> bool {
    p.into_iter().all(|v| v.abs() <= 3600.)
}

fn norm(p: Point3) -> f64 {
    p[0].hypot(p[1]).hypot(p[2])
}

fn rotate_x([x, y, z]: Point3, angle: f64) -> Point3 {
    let (s, c) = angle.to_radians().sin_cos();
    [x, c * y - s * z, s * y + c * z]
}

fn rotate_y([x, y, z]: Point3, angle: f64) -> Point3 {
    let (s, c) = angle.to_radians().sin_cos();
    [c * x + s * z, y, -s * x + c * z]
}

fn rotate_z([x, y, z]: Point3, angle: f64) -> Point3 {
    let (s, c) = angle.to_radians().sin_cos();
    [c * x - s * y, s * x + c * y, z]
}
