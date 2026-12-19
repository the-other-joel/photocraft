use super::*;
use crate::{
    Affine, Point,
    drawing::{Constraint, Geometry, Mode, Outline, Shape, Track},
};

fn close(a: Point2, b: Point2) {
    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6, "{a:?} differs from {b:?}");
}

fn projection(camera: Camera, plane: PlanePose) -> Projection {
    Projection::new(&camera, &plane, [0.; 2], [0.; 2], 1., Affine::IDENTITY).unwrap()
}

fn cross(a: Point2, b: Point2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn delta(a: Point2, b: Point2) -> Point2 {
    [a[0] - b[0], a[1] - b[1]]
}

#[test]
fn linear_presets_share_consistent_vanishing_families_including_infinity() {
    for (preset, finite_count) in [(Preset::OnePoint, 1), (Preset::TwoPoint, 2), (Preset::ThreePoint, 3)] {
        let camera = Camera::preset(preset, [400., 300.], 800.);
        let mut finite = 0;
        for axis in 0..3 {
            let mut direction = [0.; 3];
            direction[axis] = 1.;
            let vanishing = camera.vanishing(direction).unwrap();
            finite += usize::from(matches!(vanishing, Vanishing::Point(_)));
            for origin in [[100., 80., 300.], [-130., -120., -100.]] {
                let other = std::array::from_fn(|i| origin[i] + 100. * direction[i]);
                let a = camera.project(origin).unwrap();
                let b = camera.project(other).unwrap();
                let line = delta(b, a);
                let target = vanishing.direction(a).unwrap();
                assert!(cross(line, target).abs() < 1e-6);
            }
        }
        assert_eq!(finite, finite_count);
    }
}

#[test]
fn arbitrary_plane_placement_and_owner_transform_round_trip() {
    let camera = Camera { roll: 12., ..Camera::preset(Preset::ThreePoint, [500., 400.], 1000.) };
    let plane = PlanePose { origin: [-100., 150., 200.], rotation: [25., 30., 8.] };
    let canvas = Affine::rotate(0.1).then(&Affine::translate(-100., 40.));
    let map = Projection::new(&camera, &plane, [120., 200.], [-30., 70.], 1.5, canvas).unwrap();
    for p in [[110., 180.], [165., 290.], [70., 212.]] {
        let local = [-30. + (p[0] - 120.) * 1.5, 70. + (p[1] - 200.) * 1.5];
        let projected = camera.project(plane.point(local)).unwrap();
        let expected = canvas.apply(Point::new(projected[0], projected[1]));
        let screen = map.project(p).unwrap();
        close(screen, [expected.x, expected.y]);
        close(map.unproject(screen).unwrap(), p);
    }
    let edge_on = PlanePose::preset(PlaneKind::Ground);
    assert!(Projection::new(&Camera::preset(Preset::OnePoint, [0.; 2], 1000.), &edge_on, [0.; 2], [0.; 2], 1., Affine::IDENTITY).is_err());
}

#[test]
fn parallel_and_perpendicular_are_constructed_on_the_surface() {
    let map = projection(Camera::preset(Preset::ThreePoint, [400., 300.], 800.), PlanePose { rotation: [15., -20., 12.], ..Default::default() });
    let line = Outline { points: vec![[-100., 0.], [100., 0.]], closed: false };
    let start = map.project([20., 30.]).unwrap();
    let parallel = Track::begin_projected(&line, [0.; 2], &Constraint { parallel: true, ..Default::default() }, start, &map).unwrap().guide();
    for p in parallel.points {
        let source = map.unproject(p).unwrap();
        assert!((source[1] - 30.).abs() < 1e-6);
    }
    let normal = Track::begin_projected(&line, [0.; 2], &Constraint { mode: Mode::Perpendicular, ..Default::default() }, start, &map).unwrap().guide();
    for &p in &normal.points {
        let source = map.unproject(p).unwrap();
        assert!((source[0] - 20.).abs() < 1e-5);
    }
    let projected_line = map.outline(&line).unwrap();
    let u = delta(projected_line.points[1], projected_line.points[0]);
    let v = delta(normal.points[1], normal.points[0]);
    let dot = (u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1]));
    assert!(dot.abs() > 0.05, "a right angle on this tilted surface is not a right angle on the canvas");
}

#[test]
fn projected_acquisition_distance_and_strength_remain_canvas_values() {
    let camera = Camera { distance: 2000., ..Camera::preset(Preset::OnePoint, [200., 150.], 1000.) };
    let map = projection(camera, PlanePose::default());
    let line = Outline { points: vec![[-100., 0.], [100., 0.]], closed: false };
    let constraint = Constraint { distance: 10., strength: 0.5, ..Default::default() };
    let mut track = Track::begin_projected(&line, [0.; 2], &constraint, map.project([0., 16.]).unwrap(), &map).unwrap();
    let raw = map.project([40., 40.]).unwrap();
    let snapped = map.project([40., 0.]).unwrap();
    close(track.project(raw), [(raw[0] + snapped[0]) * 0.5, (raw[1] + snapped[1]) * 0.5]);
    assert!(Track::begin_projected(&line, [0.; 2], &constraint, map.project([0., 24.]).unwrap(), &map).is_none());
}

#[test]
fn extended_guide_ranking_respects_its_visible_vanishing_halfline() {
    let map = projection(Camera { yaw: 45., pitch: 30., ..Camera::preset(Preset::OnePoint, [0.; 2], 1000.) }, PlanePose::default());
    let line = Outline { points: vec![[-100., 0.], [100., 0.]], closed: false };
    let constraint = Constraint { extend: true, ..Default::default() };
    let press = [-1500., -2000.];
    assert!(map.unproject(press).is_some(), "the pen is in the visible half of the working plane");
    let false_extension = map.outline(&line).unwrap().acquisition_distance(press, &constraint);
    let distance = line.projected_acquisition_distance(&map, press, &constraint);
    assert!(distance > false_extension + 100., "ranking must not extend past a finite vanishing point into the camera's back half-space");
    let gated = Constraint { distance: (distance + false_extension) * 0.5, ..constraint };
    assert!(Track::begin_projected(&line, [0.; 2], &gated, press, &map).is_none());
}

#[test]
fn local_scale_remains_defined_at_the_canvas_boundary() {
    let map = projection(Camera::preset(Preset::OnePoint, [MAX_COORDINATE - 0.1, 0.], 1000.), PlanePose::default());
    assert!(map.project([1., 0.]).is_none());
    assert!((map.local_scale([0.; 2]).unwrap() - 1.).abs() < 1e-9);
    let base = projection(Camera::preset(Preset::ThreePoint, [200., 100.], 900.), PlanePose::default());
    let stretch = base.then(Affine { m: [2., 0., 0., -3., 50., 70.] }).unwrap();
    let at = [40., 90.];
    assert!((stretch.local_scale(at).unwrap() / base.local_scale(at).unwrap() - 6f64.sqrt()).abs() < 1e-9);
}

#[test]
fn magnified_curves_refine_the_source_without_losing_straight_corners() {
    let map = projection(Camera { focal: 1_000_000., ..Camera::preset(Preset::OnePoint, [0.; 2], 1000.) }, PlanePose::default());
    let geometry = Geometry::preset(Shape::Circle, [0.; 2], 100.);
    let original = geometry.outline().unwrap();
    let quality = map.local_max_scale([0.; 2]).unwrap();
    let refined = geometry.outline_with_quality(quality).unwrap();
    assert!(refined.points.len() > original.points.len());
    assert!(refined.points.len() <= 8192);
    let image = map.outline(&refined).unwrap();
    // Probe the analytic circle between vertices, where mere subdivision of
    // the old polyline would leave the magnified chord error unchanged.
    let worst = (0..5000)
        .map(|i| {
            let angle = (f64::from(i) + 0.37) * std::f64::consts::TAU / 5000.;
            let point = map.project([50. * angle.cos(), 50. * angle.sin()]).unwrap();
            image.distance(point)
        })
        .fold(0., f64::max);
    assert!(worst < 0.15, "projected circle error was {worst} px");
    let star = Geometry::preset(Shape::Star, [0.; 2], 100.);
    assert_eq!(star.outline().unwrap(), star.outline_with_quality(quality).unwrap());
    assert!(geometry.outline_with_quality(1e12).is_err(), "quality must not allocate beyond the shared point budget");
    let anisotropic =
        projection(Camera::preset(Preset::OnePoint, [0.; 2], 1000.), PlanePose::default()).then(Affine { m: [20., 0., 0., 0.05, 0., 0.] }).unwrap();
    assert!((anisotropic.local_scale([0.; 2]).unwrap() - 1.).abs() < 1e-9);
    assert!(anisotropic.local_max_scale([0.; 2]).unwrap() > 19., "area-preserving stretch still needs finer curve samples");
}

#[test]
fn projection_clips_disconnected_runs_without_bridging_the_camera_plane() {
    let camera = Camera::preset(Preset::OnePoint, [0.; 2], 100.);
    let plane = PlanePose { rotation: [60., 0., 0.], ..Default::default() };
    let map = projection(camera, plane);
    let path = Outline { points: vec![[-80., 20.], [-80., -200.], [80., -200.], [80., 20.]], closed: false };
    assert!(map.outline(&path).is_err());
    assert!(map.project([0., -1000.]).is_none());
    let left = map.clip(&path, map.project(path.points[0]).unwrap()).unwrap();
    assert!(!left.closed);
    assert!(left.points.iter().all(|&p| bounded(p) && p[0] < 0.));
    let right = map.clip(&path, map.project(path.points[3]).unwrap()).unwrap();
    assert!(right.points.iter().all(|p| p[0] > 0.));
}

#[test]
fn radial_start_at_pivot_waits_for_motion_then_uses_the_projected_spoke() {
    let base = projection(Camera::preset(Preset::ThreePoint, [300., 250.], 700.), PlanePose::default());
    let map = base.then(Affine { m: [-1., 0., 0., 1., 800., 0.] }).unwrap();
    let circle = Geometry::preset(Shape::Circle, [0.; 2], 200.).outline().unwrap();
    let constraint = Constraint { mode: Mode::Radial, bend: 55., ..Default::default() };
    let center = map.project([0.; 2]).unwrap();
    let mut track = Track::begin_projected(&circle, [0.; 2], &constraint, center, &map).unwrap();
    assert!(track.guide().points.is_empty());
    close(track.project(center), center);
    let raw = map.project([40., 60.]).unwrap();
    close(track.project(raw), raw);
    let guide = track.guide();
    assert!(!guide.points.is_empty() && guide.distance(center) < 1e-6 && guide.distance(raw) < 1e-6);
    assert!(guide.points.iter().all(|&p| bounded(p)));
}

#[test]
fn perspective_axis_choice_waits_for_movement_and_stays_locked() {
    let axes = [Vanishing::Point([400., 100.]), Vanishing::Direction([0., 1.])];
    let mut track = Track::begin_axes([0.; 2], &axes, 1.).unwrap();
    close(track.project([0.2, 0.4]), [0.; 2]);
    assert!(track.guide().points.is_empty());
    close(track.project([20., 5.]), [20., 5.]);
    let other = track.project([10., 100.]);
    assert!(cross(other, [400., 100.]).abs() < 1e-5, "later movement must not switch the chosen axis");
    close(track.project([-20., -5.]), [-20., -5.]);
}

#[test]
fn initial_wobble_and_ambiguous_motion_do_not_commit_ink_at_any_zoom() {
    let axes = [Vanishing::Direction([1., 0.]), Vanishing::Direction([0., 1.])];
    for zoom in [0.125, 1., 12.] {
        let mut track = Track::begin_axes([0.; 2], &axes, 1.).unwrap();
        track.set_axis_zoom(zoom);
        assert!(track.trace([0., 4. / zoom]).is_empty());
        assert!(track.trace([8. / zoom, 8.1 / zoom]).is_empty());
        close(track.trace([16. / zoom, 4. / zoom])[0], [16. / zoom, 0.]);
        close(track.trace_end([19. / zoom, 40. / zoom])[0], [19. / zoom, 0.]);
        let mut short = Track::begin_axes([0.; 2], &axes, 1.).unwrap();
        short.set_axis_zoom(zoom);
        close(short.trace_end([1. / zoom, -3. / zoom])[0], [0., -3. / zoom]);
        let mut fixed = Track::begin_axes([0.; 2], &axes[..1], 1.).unwrap();
        close(fixed.trace([1., 6.])[0], [1., 0.]);
    }
}
