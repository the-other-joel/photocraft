use super::*;

const CENTER: Pt = [0.0, 0.0];
fn basic(shape: Shape) -> Outline {
    Geometry::preset(shape, CENTER, 200.0).outline().unwrap()
}
fn begin(outline: &Outline, constraint: Constraint, start: Pt) -> Track {
    Track::begin(outline, CENTER, &constraint, start).unwrap()
}
fn near(a: Pt, b: Pt) {
    assert!(len(sub(a, b)) < 0.05, "{a:?} differs from {b:?}");
}

#[test]
fn editing_tooth_parameters_moves_inner_points_without_changing_the_bounding_ring() {
    let mut gear = Geometry::preset(Shape::Gear, CENTER, 200.0);
    gear.count = 12;
    let orig = gear.outline().unwrap();
    gear.inner = 0.35;
    gear.skew = 0.6;
    let edit = gear.outline().unwrap();
    assert!(edit.closed);
    let radii = |o: &Outline| o.points.iter().copied().map(len).fold((f64::INFINITY, 0.0_f64), |(lo, hi), r| (lo.min(r), hi.max(r)));
    let (a, b) = radii(&orig);
    let (c, d) = radii(&edit);
    assert!(c < a && (d - b).abs() < EPS);
    assert!(edit.distance(orig.points[0]) > 0.1);
    gear.corner = 4.0;
    let rounded = gear.outline().unwrap();
    assert!(rounded.distance(edit.points[0]) > 0.01);
}

#[test]
fn a_closed_arc_adds_its_chord_and_a_full_turn_has_no_seam() {
    let mut arc = Geometry::preset(Shape::Arc, CENTER, 200.0);
    let open = arc.outline().unwrap();
    assert!(open.distance(CENTER) > 99.0);
    arc.closed = true;
    assert!(arc.outline().unwrap().distance(CENTER) < EPS);
    arc.sweep = -360.0;
    let ring = arc.outline().unwrap();
    assert!(ring.distance(CENTER) > 99.0);
    assert!(ring.points.first() != ring.points.last());
}

#[test]
fn disabling_and_reordering_a_stack_preserves_the_source() {
    let mut g = Geometry::preset(Shape::Line, [35.0, 47.0], 128.0);
    g.custom = vec![[-0.5, 0.0], [0.0, 0.5], [0.5, 0.0]];
    let original = g.outline().unwrap();
    g.modifiers = vec![Modifier::new(ModifierKind::Taper), Modifier::new(ModifierKind::Twist)];
    let first = g.outline().unwrap();
    g.modifiers.reverse();
    let second = g.outline().unwrap();
    assert!(second.distance(first.points[0]) > 1.0);
    for m in &mut g.modifiers {
        m.enabled = false
    }
    assert_eq!(g.outline().unwrap(), original);
}

#[test]
fn malformed_and_heavy_recipes_remain_bounded() {
    let mut g = Geometry::preset(Shape::Wave, CENTER, 1000.0);
    g.frequency = 128.0;
    g.modifiers = vec![Modifier::default(); MAX_MODIFIERS];
    let path = g.outline().unwrap();
    assert!(path.points.len() <= MAX_POINTS && path.points.iter().copied().all(valid));
    g.modifiers.push(Modifier::default());
    assert!(g.outline().is_err());
    g.modifiers.clear();
    g.frequency = f64::NAN;
    assert!(g.outline().is_err());
    g.frequency = 1.0;
    g.custom = vec![CENTER; MAX_CUSTOM_POINTS];
    assert!(g.outline().is_err());
}

#[test]
fn drag_locks_at_pen_down_and_crosses_a_closed_seam_in_either_direction() {
    let o = Outline { points: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]], closed: true };
    let mut t = begin(&o, Constraint::default(), [1.0, 15.0]);
    let a = t.trace([20.0, 2.0]);
    near(a[0], CENTER);
    near(*a.last().unwrap(), [20.0, 0.0]);
    let b = t.trace([-1.0, 13.0]);
    near(b[0], CENTER);
    near(*b.last().unwrap(), [0.0, 13.0]);
    assert_eq!(a.len(), b.len());
}

#[test]
fn sparse_brush_samples_follow_the_curve_instead_of_cutting_the_corner() {
    let o = basic(Shape::Circle);
    let mut t = begin(&o, Constraint::default(), [100.0, 0.0]);
    let segment = t.trace([0.0, 104.0]);
    assert!(segment.len() > 5);
    assert!(segment.iter().all(|p| (len(*p) - 100.0).abs() < 0.05));
    near(*segment.last().unwrap(), [0.0, 100.0]);
}

#[test]
fn self_intersections_keep_the_acquired_branch() {
    let o = Outline { points: vec![[-80.0, -80.0], [80.0, 80.0], [-80.0, 80.0], [80.0, -80.0]], closed: false };
    let mut t = begin(&o, Constraint::default(), [-5.0, -5.0]);
    near(t.project([-1.0, 3.0]), [1.0, 1.0]);
    near(t.project([5.0, 5.0]), [5.0, 5.0]);
}

#[test]
fn small_pointer_steps_can_catch_up_after_a_corner() {
    for reverse in [false, true] {
        let mut o = Outline { points: vec![[-100.0, 0.0], CENTER, [0.0, 100.0]], closed: false };
        if reverse {
            o.points.reverse();
        }
        let start = [-20.0, 19.0];
        let mut t = begin(&o, Constraint::default(), start);
        let mut previous = t.project(start);
        // The hand crosses the corner's bisector a little away from the guide.
        // Its nearest projection jumps onto the outgoing edge, farther along
        // the contour than one input sample is allowed to advance.
        for i in 1..=20 {
            previous = t.project([-20.0 + f64::from(i), 19.0 + f64::from(i)]);
        }
        for y in 40..=50 {
            let next = t.project([0.0, f64::from(y)]);
            assert!(next[1] > previous[1], "small continued motion must leave the corner: {previous:?} -> {next:?}");
            previous = next;
        }
        near(previous, [0.0, 50.0]);
    }
}

#[test]
fn slow_offset_strokes_follow_tight_gear_teeth_in_both_directions() {
    let mut gear = Geometry::preset(Shape::Gear, CENTER, 200.0);
    gear.count = 32;
    for reverse in [false, true] {
        let mut o = gear.outline().unwrap();
        if reverse {
            o.points.reverse();
        }
        let offset = [1.5, 0.5];
        let mut t = begin(&o, Constraint::default(), add(o.points[0], offset));
        // Two laps also cross the closing seam while the stroke stays held.
        for _ in 0..2 {
            for edge in 0..o.edges() {
                let (a, b) = o.edge(edge);
                let steps = 2 * (len(sub(b, a)) / 0.5).ceil() as usize;
                for step in 1..=steps {
                    let raw = add(add(a, scale(sub(b, a), step as f64 / steps as f64)), offset);
                    let stroke = t.trace(raw);
                    if step == steps / 2 {
                        let end = *stroke.last().unwrap();
                        assert!(
                            len(sub(end, raw)) <= o.distance(raw) + 0.05,
                            "the stroke must catch up between consecutive teeth (edge {edge}, reverse {reverse}): {end:?} for {raw:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn snap_distance_is_only_for_acquisition_and_strength_keeps_freehand_variation() {
    let line = basic(Shape::Line);
    let mut c = Constraint { distance: 10.0, strength: 0.5, ..Default::default() };
    assert!(Track::begin(&line, CENTER, &c, [2.0, 20.0]).is_none());
    let mut track = begin(&line, c, [0.0, 3.0]);
    near(track.project([12.0, -32.0]), [12.0, -16.0]);
    assert!(Track::begin(&line, CENTER, &c, [120.0, 2.0]).is_none());
    c.extend = true;
    let mut extended = begin(&line, c, [120.0, 2.0]);
    near(extended.project([225.0, 4.0]), [225.0, 2.0]);
}

#[test]
fn proportional_ellipse_and_uniform_offset_have_distinct_minor_axes() {
    let ellipse = basic(Shape::Ellipse);
    let mut c = Constraint { parallel: true, ..Default::default() };
    let start = [120.0, 0.0];
    let uniform = begin(&ellipse, c, start).guide();
    c.proportional = true;
    let scaled = begin(&ellipse, c, start).guide();
    assert!(uniform.distance(start) < 0.1 && scaled.distance(start) < 0.1);
    assert!(uniform.distance([0.0, 85.0]) < 0.1);
    assert!(scaled.distance([0.0, 78.0]) < 0.1);
    assert!(scaled.distance([0.0, 85.0]) > 5.0);
}

#[test]
fn perpendicular_and_radial_coincide_on_circles_but_differ_on_ellipses() {
    let normal = Constraint { mode: Mode::Perpendicular, ..Default::default() };
    let radial = Constraint { mode: Mode::Radial, ..Default::default() };
    for (shape, p) in [(Shape::Circle, [60.0, 80.0]), (Shape::Ellipse, [60.0, 52.0])] {
        let o = basic(shape);
        let n = begin(&o, normal, p).guide().distance(CENTER);
        let r = begin(&o, radial, p).guide().distance(CENTER);
        assert!(r < EPS && if shape == Shape::Circle { n < 0.1 } else { n > 20.0 });
    }
}

#[test]
fn first_motion_selects_the_radial_spoke_and_curves_rotate_as_a_unit() {
    let circle = basic(Shape::Circle);
    let mut c = Constraint { mode: Mode::Radial, ..Default::default() };
    let mut track = begin(&circle, c, CENTER);
    near(track.project(CENTER), CENTER);
    near(track.project([0.0, 25.0]), [0.0, 25.0]);
    near(track.project([9.0, 50.0]), [0.0, 50.0]);
    c.bend = 90.0;
    let guide = begin(&circle, c, [100.0, 0.0]).guide();
    let at_half = rotate([50.0, 0.0], -std::f64::consts::FRAC_PI_4);
    assert!(guide.distance(at_half) < 0.05);
    let rotated = begin(&circle, c, normal(at_half)).guide();
    assert!(rotated.distance([0.0, 100.0]) < 0.05);
    assert!(rotated.distance(CENTER) < EPS);
}

#[test]
fn a_deep_ellipse_inset_loses_folded_ends_and_keeps_equal_wall_thickness() {
    let ellipse = basic(Shape::Ellipse);
    let parallel = Constraint { parallel: true, ..Default::default() };
    let mut reversed = ellipse.clone();
    reversed.points.reverse();
    for ring in [&ellipse, &reversed] {
        let guide = begin(ring, parallel, [0.0, 10.0]).guide();
        assert!(guide.closed);
        assert!(guide.points.iter().all(|&p| (ring.distance(p) - 55.0).abs() < 0.1));
    }
}

#[test]
fn extended_parallel_acquires_at_a_pen_down_beyond_the_original_segment() {
    let line = basic(Shape::Line);
    let c = Constraint { distance: 6.0, extend: true, parallel: true, ..Default::default() };
    let start = [500.0, 5.0];
    assert!(line.acquisition_distance(start, &c) < c.distance);
    let mut t = begin(&line, c, start);
    near(t.project([400.0, 125.0]), [400.0, 5.0]);
}
