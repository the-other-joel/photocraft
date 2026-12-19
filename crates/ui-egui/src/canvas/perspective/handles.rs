//! Camera edits operate on world axes. The drawing guides separately use the
//! active plane's local axes, which may have been rotated by the artist.
use super::{CanvasView, Handle, PerspectiveSetup, Point, Vanishing, Vec2, mapped, point};
use craft::behavior::kurbo::{BezPath, Circle, Shape as _};
use craft::ui::{canvas_controls::SelectionOutline, contract::Show as _};
use photocraft_geom::perspective::Camera;

type Control = (Handle, Point, &'static str);

pub(super) fn horizon_frame(setup: &PerspectiveSetup) -> (Point, Vec2) {
    let c = setup.camera;
    let (sin, cos) = c.roll.to_radians().sin_cos();
    let delta = -c.focal * c.pitch.to_radians().tan();
    let origin = mapped(setup.canvas, point(c.center) + Vec2::new(-sin, cos) * delta);
    let [a, b, x, y, ..] = setup.canvas.m;
    (origin, Vec2::new(a * cos + x * sin, b * cos + y * sin).normalize())
}

pub(super) fn hit(setup: &PerspectiveSetup, view: &CanvasView, at: Point, slop: f32) -> Option<Control> {
    let distance = |p| view.map_vec(at - p).length();
    if let Some(control) =
        controls(setup, view).into_iter().filter(|(_, p, _)| distance(*p) <= slop.max(12.)).min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
    {
        return Some(control);
    }
    let (origin, dir) = horizon_frame(setup);
    let foot = origin + dir * (at - origin).dot(dir);
    (distance(foot) <= 5.).then_some((Handle::Horizon, foot, tl!("Slide the horizon to tilt the view")))
}

fn world(i: usize) -> [f64; 3] {
    let mut axis = [0.; 3];
    axis[i] = 1.;
    axis
}

pub(super) fn controls(setup: &PerspectiveSetup, view: &CanvasView) -> Vec<Control> {
    let center = mapped(setup.canvas, point(setup.camera.center));
    let (origin, dir) = horizon_frame(setup);
    let v = view.map_vec(dir).normalized();
    let normal = egui::vec2(-v.y, v.x);
    let mut controls = vec![
        (Handle::Center, center, tl!("Perspective center")),
        (Handle::Roll, center + view.unmap_vec(v * 85.), tl!("Horizon rotation")),
        (Handle::Direction, center - view.unmap_vec(normal * 70.), tl!("View direction")),
        (Handle::Focal, center + view.unmap_vec(normal * 70.), tl!("Perspective focal length")),
    ];
    let safe = view.rect.shrink(18.);
    if safe.width() < 90. || safe.height() < 90. {
        return controls;
    }
    let middle = view.visible().center();
    let foot = origin + dir * (middle - origin).dot(dir);
    let h = view.to_screen(foot);
    let clear = |p: egui::Pos2, list: &[Control]| safe.contains(p) && list.iter().all(|(_, q, _)| view.to_screen(*q).distance(p) > 28.);
    if let Some(p) = [-85., 0., -135., 135.].into_iter().map(|d| h + v * d).find(|p| clear(*p, &controls)) {
        controls.push((Handle::Horizon, view.to_doc(p), tl!("Slide the horizon to tilt the view")));
    }
    for (i, label) in [tl!("X convergence — turn the view"), tl!("Y convergence — tilt the view"), tl!("Z convergence — turn the view")].into_iter().enumerate()
    {
        let Some(axis) = setup.camera.vanishing(world(i)) else { continue };
        let target = match axis {
            Vanishing::Point(p) => Some(view.to_screen(mapped(setup.canvas, point(p)))),
            Vanishing::Direction(_) => None,
        };
        if let Some(p) = target.filter(|p| clear(*p, &controls)) {
            controls.push((Handle::Convergence(i, false), view.to_doc(p), label));
            continue;
        }
        // A hollow diamond controls an off-canvas or coincident point. Do not
        // pretend the clamped button is the actual point of convergence.
        let fallback = [-v, -normal, v][i];
        let ray = target.map(|p| p - safe.center()).filter(|v| v.length() > 14.).map_or(fallback, |d| d.normalized());
        let edge = |d: egui::Vec2| safe.center() + d * (0.5 * (safe.width() / d.x.abs()).min(safe.height() / d.y.abs()) - 1.);
        if let Some(p) = [ray, fallback, -fallback, v, -v, normal, -normal].into_iter().map(edge).find(|p| clear(*p, &controls)) {
            controls.push((Handle::Convergence(i, true), view.to_doc(p), label));
        }
    }
    controls
}

fn wrap(angle: f64) -> f64 {
    (angle + 180.).rem_euclid(360.) - 180.
}

/// Solve the dragged projection on the camera's unrolled horizon. X and Z
/// remain orthogonal. A proxy changes angle continuously through infinity.
pub(super) fn slide(camera: &mut Camera, handle: Handle, delta: Vec2) {
    let (s, c) = camera.roll.to_radians().sin_cos();
    let dx = (c * delta.x + s * delta.y) / camera.focal;
    let dy = (c * delta.y - s * delta.x) / camera.focal;
    let pitch = camera.pitch.to_radians();
    match handle {
        Handle::Horizon => camera.pitch = (pitch.tan() - dy).atan().to_degrees().clamp(-89.9, 89.9),
        Handle::Convergence(1, proxy) => {
            let (sin, cos) = pitch.sin_cos();
            let change = if proxy { -dy.atan() } else { (-dy * sin * sin).atan2(1. + dy * sin * cos) };
            camera.pitch = (camera.pitch + change.to_degrees()).clamp(-89.9, 89.9);
        }
        Handle::Convergence(i, proxy) => {
            let angle = camera.yaw.to_radians() - if i == 0 { std::f64::consts::FRAC_PI_2 } else { 0. };
            let (sin, cos) = angle.sin_cos();
            let movement = dx * pitch.cos();
            let change = if proxy { dx.atan() } else { (movement * cos * cos).atan2(1. + movement * sin * cos) };
            camera.yaw = wrap(camera.yaw + change.to_degrees());
        }
        _ => {}
    }
}

pub(super) fn show_axis(ui: &mut egui::Ui, view: &CanvasView, setup: &PerspectiveSetup, i: usize, proxy: bool, at: Point) {
    let label = [tl!("World X guides"), tl!("World Y guides"), tl!("World Z guides")][i];
    let mut paths = Vec::new();
    if let Some(vp) = setup.camera.vanishing(world(i)) {
        let vp = match vp {
            Vanishing::Point(p) => {
                let p = mapped(setup.canvas, point(p));
                Vanishing::Point([p.x, p.y])
            }
            Vanishing::Direction([x, y]) => {
                let [a, b, c, d, ..] = setup.canvas.m;
                Vanishing::Direction([a * x + c * y, b * x + d * y])
            }
        };
        let center = view.visible().center();
        let [x, y] = vp.direction([center.x, center.y]).unwrap_or([1., 0.]);
        let offset = Vec2::new(-y, x) * view.doc_len(48.);
        for p in [center + offset, center - offset] {
            if let Some((a, b)) = super::guides::segment(view, [p.x, p.y], vp) {
                let mut path = BezPath::new();
                path.move_to(a);
                path.line_to(b);
                paths.push(path);
            }
        }
    }
    let tone = super::guides::tone(i);
    SelectionOutline::faint(label, &paths).color(tone).show_at(ui, view.rect);
    let border = if proxy {
        let mut path = BezPath::new();
        for (j, offset) in [egui::Vec2::X, egui::Vec2::Y, -egui::Vec2::X, -egui::Vec2::Y].into_iter().enumerate() {
            let p = at + view.unmap_vec(offset * 14.);
            if j == 0 { path.move_to(p) } else { path.line_to(p) }
        }
        path.close_path();
        path
    } else {
        Circle::new(at, view.doc_len(11.)).to_path(0.01)
    };
    let name = [tl!("World X control"), tl!("World Y control"), tl!("World Z control")][i];
    SelectionOutline::solid(name, &[border, super::guides::letter(view, at, i)]).color(tone).show_at(ui, view.rect);
}

#[cfg(test)]
mod tests {
    use super::*;
    use photocraft_geom::perspective::Preset;

    #[test]
    fn finite_handles_follow_the_drag_even_on_a_rolled_horizon() {
        let mut initial = Camera::preset(Preset::ThreePoint, [400., 300.], 300.);
        initial.roll = 27.;
        let (s, c) = initial.roll.to_radians().sin_cos();
        for i in 0..3 {
            let mut camera = initial;
            let delta = if i == 1 { Vec2::new(-s, c) } else { Vec2::new(c, s) } * 28.;
            let position = |camera: Camera| {
                let Some(Vanishing::Point(at)) = camera.vanishing(world(i)) else { panic!("expected finite point") };
                point(at)
            };
            slide(&mut camera, Handle::Convergence(i, false), delta);
            assert!((position(initial) + delta).distance(position(camera)) < 1e-6);
        }
    }
}
