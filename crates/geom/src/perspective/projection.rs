use super::{Camera, EPS, MAX_COORDINATE, PlanePose, Point2, Point3, bounded, norm};
use crate::{Affine, drawing::Outline};

/// An invertible planar mapping. The homogeneous denominator retains camera
/// depth so clipping cannot accidentally draw through the back of the camera.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    matrix: [Point3; 3],
    inverse: [Point3; 3],
    near: f64,
}

impl Projection {
    pub fn new(camera: &Camera, plane: &PlanePose, source_origin: Point2, anchor: Point2, scale: f64, canvas: Affine) -> Result<Self, String> {
        camera.check()?;
        plane.check()?;
        if !bounded(source_origin) || !bounded(anchor) || !(1e-6..=MAX_COORDINATE).contains(&scale) {
            return Err("Invalid perspective ruler placement or scale".into());
        }
        let u = camera.direction(plane.axis(0)).map(|v| v * scale);
        let v = camera.direction(plane.axis(1)).map(|v| v * scale);
        let origin = plane.point([anchor[0] - source_origin[0] * scale, anchor[1] - source_origin[1] * scale]);
        let w = camera.view(origin);
        let row = |index: usize| {
            let f = camera.focal;
            let c = camera.center[index];
            [f * u[index] + c * u[2], f * v[index] + c * v[2], f * w[index] + c * w[2]]
        };
        Self::from_matrix([row(0), row(1), [u[2], v[2], w[2]]], camera.near())?.then(canvas)
    }

    fn from_matrix(matrix: [Point3; 3], near: f64) -> Result<Self, String> {
        let inverse = invert(matrix).ok_or_else(|| "The working plane is edge-on to the camera; move or rotate the plane".to_owned())?;
        Ok(Self { matrix, inverse, near })
    }

    /// Append an owner transform or a drawing-symmetry reflection in canvas space.
    pub fn then(&self, canvas: Affine) -> Result<Self, String> {
        if canvas.m.iter().any(|v| !v.is_finite()) || canvas.inverse().is_none() {
            return Err("Invalid perspective canvas transform".into());
        }
        let [a, b, c, d, e, f] = canvas.m;
        let mut matrix = self.matrix;
        for i in 0..3 {
            matrix[0][i] = a * self.matrix[0][i] + c * self.matrix[1][i] + e * self.matrix[2][i];
            matrix[1][i] = b * self.matrix[0][i] + d * self.matrix[1][i] + f * self.matrix[2][i];
        }
        Self::from_matrix(matrix, self.near)
    }

    pub fn project(&self, point: Point2) -> Option<Point2> {
        if point.iter().any(|v| !v.is_finite() || v.abs() > 8. * MAX_COORDINATE) {
            return None;
        }
        let [x, y, z] = mul(self.matrix, [point[0], point[1], 1.]);
        if z < self.near {
            return None;
        }
        let p = [x / z, y / z];
        bounded(p).then_some(p)
    }

    pub fn unproject(&self, point: Point2) -> Option<Point2> {
        if !bounded(point) {
            return None;
        }
        let [x, y, z] = mul(self.inverse, [point[0], point[1], 1.]);
        if !z.is_finite() || z.abs() <= f64::MIN_POSITIVE {
            return None;
        }
        let p = [x / z, y / z];
        if p.iter().any(|v| !v.is_finite() || v.abs() > 8. * MAX_COORDINATE) || self.project(p).is_none() {
            return None;
        }
        Some(p)
    }

    /// Uniform scale with the same local area change. Differentiate the
    /// homography at the anchor instead of sampling a unit step that might
    /// cross the horizon or the supported canvas bounds.
    pub fn local_scale(&self, point: Point2) -> Option<f64> {
        let [u, v] = self.jacobian(point)?;
        let scale = (u[0] * v[1] - u[1] * v[0]).abs().sqrt();
        (scale.is_finite() && scale > 0.).then_some(scale)
    }

    /// Largest local stretch, including non-uniform owner transforms. Curve
    /// sampling needs this bound rather than the geometric mean area scale.
    pub fn local_max_scale(&self, point: Point2) -> Option<f64> {
        let [u, v] = self.jacobian(point)?;
        let uu = u[0] * u[0] + u[1] * u[1];
        let vv = v[0] * v[0] + v[1] * v[1];
        let uv = u[0] * v[0] + u[1] * v[1];
        let scale = ((uu + vv + (uu - vv).hypot(2. * uv)) * 0.5).sqrt();
        (scale.is_finite() && scale > 0.).then_some(scale)
    }

    fn jacobian(&self, point: Point2) -> Option<[Point2; 2]> {
        let p = self.project(point)?;
        let z = mul(self.matrix, [point[0], point[1], 1.])[2];
        Some([
            [(self.matrix[0][0] - p[0] * self.matrix[2][0]) / z, (self.matrix[1][0] - p[1] * self.matrix[2][0]) / z],
            [(self.matrix[0][1] - p[0] * self.matrix[2][1]) / z, (self.matrix[1][1] - p[1] * self.matrix[2][1]) / z],
        ])
    }

    /// Stored shapes must lie wholly in the supported visible half-space. Do
    /// not silently replace a closed shape with an unrelated clipped polygon.
    pub fn outline(&self, outline: &Outline) -> Result<Outline, String> {
        if !(2..=8192).contains(&outline.points.len()) {
            return Err("Invalid perspective ruler outline".into());
        }
        let points =
            outline.points.iter().map(|&p| self.project(p)).collect::<Option<Vec<_>>>().ok_or_else(|| {
                "The ruler crosses the camera plane or supported canvas bounds; move it farther from the camera or reduce its size".to_owned()
            })?;
        Ok(Outline { points, closed: outline.closed })
    }

    /// Long construction guides may cross the camera plane. Clip each edge in
    /// homogeneous coordinates, then return the connected visible part nearest
    /// the pen. Separate pieces are never joined across a projection singularity.
    pub fn clip(&self, outline: &Outline, near: Point2) -> Option<Outline> {
        if !(2..=8194).contains(&outline.points.len()) || !bounded(near) {
            return None;
        }
        if let Ok(outline) = self.outline(outline) {
            return Some(outline);
        }
        let mut pieces = Vec::<Outline>::new();
        let mut current = Outline::default();
        let edges = outline.points.len() - usize::from(!outline.closed);
        for i in 0..edges {
            let a = outline.points[i];
            let b = outline.points[(i + 1) % outline.points.len()];
            if let Some([a, b]) = self.segment(a, b) {
                if current.points.last().is_some_and(|&last| gap(last, a) > 1e-5) {
                    pieces.push(std::mem::take(&mut current));
                }
                if current.points.is_empty() {
                    current.points.push(a);
                }
                current.points.push(b);
            } else if !current.points.is_empty() {
                pieces.push(std::mem::take(&mut current));
            }
        }
        if !current.points.is_empty() {
            pieces.push(current);
        }
        // A closed outline's final visible run can join its first run through
        // the ordinary seam. Keep the other clipped ends open.
        if outline.closed && pieces.len() > 1 {
            let first = pieces.first()?.points.first().copied()?;
            let last = pieces.last()?.points.last().copied()?;
            if gap(first, last) <= 1e-5 {
                let mut tail = pieces.pop()?;
                tail.points.pop();
                tail.points.append(&mut pieces[0].points);
                pieces[0] = tail;
            }
        }
        pieces.into_iter().filter(|p| p.points.len() > 1).min_by(|a, b| a.distance(near).total_cmp(&b.distance(near)))
    }

    fn segment(&self, a: Point2, b: Point2) -> Option<[Point2; 2]> {
        let a = mul(self.matrix, [a[0], a[1], 1.]);
        let b = mul(self.matrix, [b[0], b[1], 1.]);
        if a.iter().chain(&b).any(|v| !v.is_finite()) {
            return None;
        }
        let limit = MAX_COORDINATE * (1. - 1e-6);
        let planes = |[x, y, z]: Point3| [z - self.near * (1. + 1e-6), x + limit * z, limit * z - x, y + limit * z, limit * z - y];
        let mut lo = 0.0f64;
        let mut hi = 1.0f64;
        for (a, b) in planes(a).into_iter().zip(planes(b)) {
            if a < 0. && b < 0. {
                return None;
            }
            if a < 0. {
                lo = lo.max(a / (a - b));
            } else if b < 0. {
                hi = hi.min(a / (a - b));
            }
        }
        if lo > hi {
            return None;
        }
        let point = |t: f64| {
            let q = std::array::from_fn::<_, 3, _>(|i| a[i] + (b[i] - a[i]) * t);
            [q[0] / q[2], q[1] / q[2]]
        };
        let points = [point(lo), point(hi)];
        (points.into_iter().all(bounded) && gap(points[0], points[1]) > EPS).then_some(points)
    }
}

fn gap(a: Point2, b: Point2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn mul(m: [Point3; 3], p: Point3) -> Point3 {
    m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2])
}

fn invert(m: [Point3; 3]) -> Option<[Point3; 3]> {
    if m.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    let adj = [[e * i - f * h, c * h - b * i, b * f - c * e], [f * g - d * i, a * i - c * g, c * d - a * f], [d * h - e * g, b * g - a * h, a * e - b * d]];
    let determinant = a * adj[0][0] + b * adj[1][0] + c * adj[2][0];
    let size = norm([a, d, g]) * norm([b, e, h]) * norm([c, f, i]);
    if !determinant.is_finite() || determinant.abs() <= size * 1e-12 {
        return None;
    }
    let inverse = adj.map(|row| row.map(|v| v / determinant));
    inverse.iter().flatten().all(|v| v.is_finite()).then_some(inverse)
}
