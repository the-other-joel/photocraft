//! Shared cameras and working planes. Drawing recipes stay in their own source
//! coordinates; a binding places them on a plane without replacing their shape.
use crate::drawing::DrawingRuler;
use photocraft_geom::{
    Affine,
    perspective::{Camera, PlanePose, Projection},
};
use serde::{Deserialize, Serialize};

pub const MAX_SETUPS: usize = 16;
pub const MAX_PLANES: usize = 64;

/// Coordinates of the working plane. Its local Z is the surface normal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase")]
pub enum AxisChoice {
    #[default]
    Auto,
    X,
    Y,
    Z,
}

impl AxisChoice {
    pub fn index(self) -> Option<usize> {
        match self {
            Self::Auto => None,
            Self::X => Some(0),
            Self::Y => Some(1),
            Self::Z => Some(2),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerspectiveSetup {
    pub id: u64,
    pub name: String,
    pub camera: Camera,
    pub visible: bool,
    /// Whole-document crop, resize or rotation. Kept outside the camera model
    /// so non-uniform canvas transforms retain their exact perspective view.
    #[serde(default = "identity")]
    pub canvas: Affine,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkingPlane {
    pub id: u64,
    pub name: String,
    pub setup: u64,
    pub pose: PlanePose,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerspectiveBinding {
    pub plane: u64,
    /// Source anchor before the recipe is placed in a working plane.
    pub source_origin: [f64; 2],
    /// Placement in the plane. Its normal displacement belongs to the plane's
    /// pose, independently of the source recipe and its in-plane offsets.
    pub anchor: [f64; 2],
    pub scale: f64,
    /// Canvas transforms inherited from an owning layer. Moving one layer must
    /// not move a shared camera or the rulers attached to other layers.
    pub canvas: Affine,
}

impl PerspectiveBinding {
    pub fn check(&self) -> Result<(), String> {
        if self.plane == 0
            || !valid_point(self.source_origin)
            || !valid_point(self.anchor)
            || !(1e-4..=1e4).contains(&self.scale)
            || self.canvas.m.iter().any(|v| !v.is_finite() || v.abs() > 1e6)
            || self.canvas.inverse().is_none()
        {
            return Err("Invalid drawing ruler perspective placement".into());
        }
        Ok(())
    }

    pub fn projection(&self, state: &PerspectiveState) -> Result<Projection, String> {
        self.check()?;
        let plane = state.plane(self.plane).ok_or("The drawing ruler's working plane no longer exists")?;
        let setup = state.setup(plane.setup).ok_or("The working plane's perspective setup no longer exists")?;
        Projection::new(&setup.camera, &plane.pose, self.source_origin, self.anchor, self.scale, setup.canvas.then(&self.canvas))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, craft_ui_macros::PlainData)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct PerspectiveState {
    pub setups: Vec<PerspectiveSetup>,
    pub planes: Vec<WorkingPlane>,
    pub active_setup: Option<u64>,
    pub active_plane: Option<u64>,
    pub auto_attach: bool,
    /// Explicit stroke target: true selects the active perspective's axes;
    /// false leaves strokes to eligible drawing rulers.
    pub draw_axes: bool,
    pub axis: AxisChoice,
    pub all_grids: bool,
    pub strength: f64,
}

impl Default for PerspectiveState {
    fn default() -> Self {
        Self {
            setups: vec![],
            planes: vec![],
            active_setup: None,
            active_plane: None,
            auto_attach: true,
            draw_axes: false,
            axis: AxisChoice::Auto,
            all_grids: false,
            strength: 1.,
        }
    }
}

impl PerspectiveState {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub fn setup(&self, id: u64) -> Option<&PerspectiveSetup> {
        self.setups.iter().find(|s| s.id == id)
    }

    pub fn plane(&self, id: u64) -> Option<&WorkingPlane> {
        self.planes.iter().find(|p| p.id == id)
    }

    /// Ids are local to a document, independent of names, and are never reused
    /// while a setup or plane can still refer to them.
    pub fn next_id(&self) -> Result<u64, String> {
        self.setups
            .iter()
            .map(|s| s.id)
            .chain(self.planes.iter().map(|p| p.id))
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| "No more perspective identities are available in this document".into())
    }

    pub fn check(&self, rulers: &[DrawingRuler]) -> Result<(), String> {
        if self.setups.len() > MAX_SETUPS || self.planes.len() > MAX_PLANES {
            return Err(format!("A document can have up to {MAX_SETUPS} perspective setups and {MAX_PLANES} working planes"));
        }
        if !(0.0..=1.0).contains(&self.strength) {
            return Err("Invalid perspective stroke strength".into());
        }
        let mut identities = std::collections::HashSet::new();
        for setup in &self.setups {
            if setup.id == 0 || !identities.insert(setup.id) {
                return Err("Perspective setup and plane identities must be unique".into());
            }
            check_name(&setup.name)?;
            setup.camera.check()?;
            if setup.canvas.m.iter().any(|v| !v.is_finite() || v.abs() > 1e6) || setup.canvas.inverse().is_none() {
                return Err("Invalid perspective setup canvas transform".into());
            }
        }
        for (index, setup) in self.setups.iter().enumerate() {
            if self.setups[..index].iter().any(|other| other.name == setup.name) {
                return Err("Choose a unique perspective setup name".into());
            }
        }
        for (index, plane) in self.planes.iter().enumerate() {
            if plane.id == 0 || !identities.insert(plane.id) {
                return Err("Perspective setup and plane identities must be unique".into());
            }
            check_name(&plane.name)?;
            plane.pose.check()?;
            if self.setup(plane.setup).is_none() {
                return Err("A working plane refers to a missing perspective setup".into());
            }
            if self.planes[..index].iter().any(|other| other.setup == plane.setup && other.name == plane.name) {
                return Err("Choose a unique working plane name in this perspective setup".into());
            }
        }
        if self.active_setup.is_some_and(|id| self.setup(id).is_none()) {
            return Err("The active perspective setup no longer exists".into());
        }
        if let Some(id) = self.active_plane
            && self.plane(id).is_none_or(|p| Some(p.setup) != self.active_setup)
        {
            return Err("Choose an active working plane in the active perspective setup".into());
        }
        if self.draw_axes && (self.active_setup.is_none() || self.active_plane.is_none()) {
            return Err("Choose a perspective setup and working plane before drawing its axes".into());
        }
        for ruler in rulers.iter().filter(|r| r.perspective.is_some()) {
            ruler.projected_outline(self).map_err(|error| format!("{}: {error}", ruler.name))?;
        }
        Ok(())
    }
}

fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
        return Err("Choose a perspective or plane name between 1 and 256 bytes without control characters".into());
    }
    Ok(())
}

fn valid_point(point: [f64; 2]) -> bool {
    point.into_iter().all(|v| v.is_finite() && v.abs() <= 1e6)
}

fn identity() -> Affine {
    Affine::IDENTITY
}

#[cfg(test)]
mod tests {
    use super::*;
    use photocraft_geom::{
        drawing::{Geometry, Shape},
        perspective::{PlaneKind, Preset},
    };

    fn state() -> PerspectiveState {
        PerspectiveState {
            setups: vec![PerspectiveSetup {
                id: 1,
                name: "Room".into(),
                camera: Camera::preset(Preset::TwoPoint, [400., 300.], 800.),
                visible: true,
                canvas: Affine::rotate(0.2).then(&Affine::translate(70., -20.)),
            }],
            planes: vec![
                WorkingPlane { id: 2, name: "Face".into(), setup: 1, pose: PlanePose::preset(PlaneKind::Front) },
                WorkingPlane { id: 3, name: "Tilted".into(), setup: 1, pose: PlanePose { origin: [40., 0., 60.], rotation: [15., -20., 8.] } },
            ],
            active_setup: Some(1),
            active_plane: Some(2),
            ..Default::default()
        }
    }

    fn near(a: [f64; 2], b: [f64; 2]) {
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6, "{a:?} != {b:?}");
    }

    #[test]
    fn attachment_and_reassignment_keep_the_recipe_and_screen_anchor() {
        let state = state();
        let mut ruler = DrawingRuler { geometry: Geometry::preset(Shape::Gear, [330., 360.], 140.), ..Default::default() };
        let source = ruler.geometry.clone();
        ruler.attach(&state, 2).unwrap();
        assert_eq!(ruler.geometry, source);
        near(ruler.projection(&state).unwrap().unwrap().project(source.center).unwrap(), source.center);
        let original = ruler.projected_outline(&state).unwrap();
        ruler.transform(Affine::translate(45., -30.)).unwrap();
        let moved = ruler.projected_outline(&state).unwrap();
        for (&before, &after) in original.points.iter().zip(&moved.points) {
            near(after, [before[0] + 45., before[1] - 30.]);
        }
        let center = [source.center[0] + 45., source.center[1] - 30.];
        ruler.attach(&state, 3).unwrap();
        assert_eq!(ruler.geometry, source);
        near(ruler.projection(&state).unwrap().unwrap().project(source.center).unwrap(), center);
        assert_ne!(ruler.projected_outline(&state).unwrap(), moved);
        ruler.detach(&state).unwrap();
        assert!(ruler.perspective.is_none());
        assert_eq!(ruler.geometry.shape, Shape::Gear);
        assert_eq!(ruler.geometry.count, source.count);
        near(ruler.geometry.center, center);
    }

    #[test]
    fn broken_links_and_singular_placement_do_not_fall_back_to_flat_shapes() {
        let mut state = state();
        let mut ruler = DrawingRuler { geometry: Geometry::preset(Shape::Ellipse, [400., 300.], 100.), ..Default::default() };
        ruler.attach(&state, 2).unwrap();
        let before = ruler.clone();
        assert!(ruler.attach(&state, 900).is_err());
        assert_eq!(ruler, before, "a failed reassignment is atomic");
        state.planes.retain(|p| p.id != 2);
        assert!(ruler.projected_outline(&state).is_err());
        assert!(state.check(std::slice::from_ref(&ruler)).is_err());
        let mut invalid = before;
        invalid.perspective.as_mut().unwrap().canvas.m = [0.; 6];
        assert!(invalid.check().is_err());
    }
}
