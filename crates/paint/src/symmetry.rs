//! The document and brush share ruler geometry. A pass only moves the pen
//! position, preserving pressure, tilt and every other input channel.
use crate::StrokePoint;
pub use photocraft_geom::symmetry::*;
use photocraft_geom::{Affine, Point};

impl SymmetryPoint for StrokePoint {
    fn mapped(&self, transform: &Affine) -> Self {
        let p = transform.apply(Point::new(self.x, self.y));
        Self { x: p.x, y: p.y, ..*self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_reflect_about_their_centre_and_keep_stylus_data() {
        let p = StrokePoint { x: 12.0, y: 25.0, pressure: 0.4, tilt_x: 18.0, ..Default::default() };
        for (mode, expected) in [(SymmetryMode::Vertical, [28.0, 25.0]), (SymmetryMode::Horizontal, [12.0, 35.0]), (SymmetryMode::Diagonal, [15.0, 22.0])] {
            let s = PresetSymmetry::new(mode, [20.0, 30.0], 0.0).unwrap();
            let r = s.reflected_passes(&[p])[0][0];
            assert!((r.x - expected[0]).abs() < 1e-9 && (r.y - expected[1]).abs() < 1e-9);
            assert_eq!((r.pressure, r.tilt_x), (p.pressure, p.tilt_x));
        }
        let s = PresetSymmetry::new(SymmetryMode::Dual, [20.0, 30.0], 0.0).unwrap();
        let copies = s.reflected_passes(&[p]);
        assert_eq!(copies.len(), 3);
        for (p, e) in copies.iter().zip([[28.0, 25.0], [12.0, 35.0], [28.0, 35.0]]) {
            assert!((p[0].x - e[0]).abs() < 1e-9 && (p[0].y - e[1]).abs() < 1e-9);
        }
    }
    #[test]
    fn rotated_axes_clip_on_rectangles_and_accept_half_pixel_centres() {
        for size in [[100.0, 100.0], [101.0, 53.0]] {
            for mode in SymmetryMode::ALL {
                let s = PresetSymmetry::new(mode, [size[0] / 2.0, size[1] / 2.0], 0.0).unwrap();
                let segments = s.segments(size);
                assert_eq!(segments.len(), usize::from(s.axes));
                for [a, b] in segments {
                    for p in [a, b] {
                        assert!(p[0] >= -1e-9 && p[0] <= size[0] + 1e-9 && p[1] >= -1e-9 && p[1] <= size[1] + 1e-9);
                    }
                }
                if mode == SymmetryMode::Diagonal {
                    let d = s.directions()[0];
                    assert!((d[0] - d[1]).abs() < 1e-9);
                }
            }
        }
        let s = PresetSymmetry::new(SymmetryMode::Vertical, [20.0, 30.0], 90.0).unwrap();
        let p = s.reflected_passes(&[StrokePoint::new(12.0, 25.0, 1.0)])[0][0];
        assert!((p.x - 12.0).abs() < 1e-9 && (p.y - 35.0).abs() < 1e-9);
        assert!(PresetSymmetry::new(SymmetryMode::Dual, [f64::NAN, 0.0], 0.0).is_none());
        assert!(PresetSymmetry::new(SymmetryMode::Dual, [0.0, 0.0], f64::INFINITY).is_none());
        assert!(PresetSymmetry::new(SymmetryMode::Dual, [MAX_COORDINATE + 1.0, 0.0], 0.0).is_none());
        assert!(PresetSymmetry::new(SymmetryMode::Horizontal, [20.0, -5.0], 0.0).unwrap().segments([100.0, 60.0]).is_empty());
    }

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }
    #[test]
    fn five_axis_mandala_paints_the_dihedral_group_and_keeps_stylus_data() {
        let c = [20.0, 30.0];
        let s = PresetSymmetry::new(SymmetryMode::Mandala, c, 0.0).unwrap().with_axes(5).unwrap();
        assert_eq!((s.axes, s.mirror_count()), (5, 9));
        let p = StrokePoint { x: 27.0, y: 21.0, pressure: 0.3, tilt_y: -12.0, ..Default::default() };
        let copies = s.reflected_passes(&[p]);
        assert_eq!(copies.len() + 1, 10, "5 axes give 10 copies including the original");
        let (r, theta) = ((p.x - c[0]).hypot(p.y - c[1]), (p.y - c[1]).atan2(p.x - c[0]));
        let mut positions = vec![[p.x, p.y]];
        for copy in &copies {
            let q = copy[0];
            assert_eq!((q.pressure, q.tilt_y), (p.pressure, p.tilt_y));
            assert!(((q.x - c[0]).hypot(q.y - c[1]) - r).abs() < 1e-9, "copies stay on the circle about the centre");
            assert!(positions.iter().all(|&o| !close(o, [q.x, q.y])), "every copy is distinct");
            positions.push([q.x, q.y]);
        }
        // Reflection across the line at angle a sends theta to 2a - theta; rotations add 72° steps.
        let at = |a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
        for (k, copy) in copies.iter().enumerate().take(5) {
            let a = (90.0 + 36.0 * k as f64).to_radians();
            assert!(close([copy[0].x, copy[0].y], at(2.0 * a - theta)), "reflection {k}");
        }
        for (k, copy) in copies.iter().skip(5).enumerate() {
            assert!(close([copy[0].x, copy[0].y], at(theta + (72.0 * (k + 1) as f64).to_radians())), "rotation {}", k + 1);
        }
    }
    #[test]
    fn mandala_axes_are_validated_and_rotation_turns_every_line() {
        let base = PresetSymmetry::new(SymmetryMode::Mandala, [50.0, 40.0], 0.0).unwrap();
        assert_eq!(base.axes, 3, "the measured default");
        for bad in [0, 1, 2, 11, u8::MAX] {
            assert!(base.with_axes(bad).is_none());
        }
        for n in 3..=10 {
            let s = base.with_axes(n).unwrap();
            assert_eq!((s.directions().len(), s.reflected_passes(&[StrokePoint::new(1.0, 2.0, 1.0)]).len()), (usize::from(n), 2 * usize::from(n) - 1));
        }
        assert_eq!(PresetSymmetry::new(SymmetryMode::Vertical, [0.0, 0.0], 0.0).unwrap().with_axes(9).unwrap().axes, 1);
        let turned = PresetSymmetry::new(SymmetryMode::Mandala, [50.0, 40.0], 10.0).unwrap().with_axes(5).unwrap();
        for (a, b) in base.with_axes(5).unwrap().directions().into_iter().zip(turned.directions()) {
            let angle = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).to_degrees();
            assert!((angle - 10.0).abs() < 1e-9, "rotation turns each line by the same angle: {angle}");
        }
        for (k, d) in turned.directions().into_iter().enumerate() {
            let expected = (100.0 + 36.0 * k as f64).to_radians();
            assert!(close(d, [expected.cos(), expected.sin()]));
        }
    }
    #[test]
    fn rotated_mandala_lines_clip_to_the_document_through_the_centre() {
        let size = [120.0, 70.0];
        for rotation in [0.0, 17.0, 33.3, 90.0, 271.0] {
            let s = PresetSymmetry::new(SymmetryMode::Mandala, [60.0, 35.0], rotation).unwrap().with_axes(5).unwrap();
            let segments = s.segments(size);
            assert_eq!(segments.len(), 5);
            for ([a, b], d) in segments.into_iter().zip(s.directions()) {
                let on_edge = |p: [f64; 2]| p[0].abs() < 1e-6 || (p[0] - size[0]).abs() < 1e-6 || p[1].abs() < 1e-6 || (p[1] - size[1]).abs() < 1e-6;
                assert!(on_edge(a) && on_edge(b), "lines run edge to edge: {a:?} {b:?}");
                for p in [a, b] {
                    assert!(p[0] >= -1e-9 && p[0] <= size[0] + 1e-9 && p[1] >= -1e-9 && p[1] <= size[1] + 1e-9);
                    let [dx, dy] = [p[0] - 60.0, p[1] - 35.0];
                    assert!((dx * d[1] - dy * d[0]).abs() < 1e-6, "endpoints lie on the rotated line");
                }
            }
        }
        let outside = PresetSymmetry::new(SymmetryMode::Mandala, [-500.0, 35.0], 0.0).unwrap().with_axes(5).unwrap();
        assert!(outside.segments(size).len() < 5, "lines missing the document are dropped");
    }
    #[test]
    fn radial_turns_copies_without_reflecting_and_draws_rays() {
        let c = [20.0, 30.0];
        let s = PresetSymmetry::new(SymmetryMode::Radial, c, 0.0).unwrap();
        assert_eq!((s.axes, s.mirror_count()), (5, 4), "the measured default");
        let p = StrokePoint { x: 27.0, y: 21.0, pressure: 0.6, tilt_x: 9.0, ..Default::default() };
        let (r, theta) = ((p.x - c[0]).hypot(p.y - c[1]), (p.y - c[1]).atan2(p.x - c[0]));
        let copies = s.reflected_passes(&[p]);
        assert_eq!(copies.len() + 1, 5, "5 segments give 5 copies including the original");
        for (k, copy) in copies.iter().enumerate() {
            let a = theta + (72.0 * (k + 1) as f64).to_radians();
            assert!(close([copy[0].x, copy[0].y], [c[0] + r * a.cos(), c[1] + r * a.sin()]), "rotation {}", k + 1);
            assert_eq!((copy[0].pressure, copy[0].tilt_x), (p.pressure, p.tilt_x));
        }
        // A stroke keeps its handedness: a pair of points turns, never mirrors.
        let pair = [p, StrokePoint::new(30.0, 25.0, 1.0)];
        let cross = |a: &StrokePoint, b: &StrokePoint| (a.x - c[0]) * (b.y - c[1]) - (a.y - c[1]) * (b.x - c[0]);
        for copy in s.with_axes(7).unwrap().reflected_passes(&pair) {
            assert!((cross(&copy[0], &copy[1]) - cross(&pair[0], &pair[1])).abs() < 1e-9);
        }
        assert!(s.with_axes(1).is_none() && s.with_axes(13).is_none());
        assert_eq!((s.with_axes(2).unwrap().axes, s.with_axes(12).unwrap().axes), (2, 12));
        let size = [100.0, 80.0];
        for rotation in [0.0, 25.0, 300.0] {
            let s = PresetSymmetry::new(SymmetryMode::Radial, [50.0, 40.0], rotation).unwrap().with_axes(6).unwrap();
            let rays = s.segments(size);
            assert_eq!(rays.len(), 6);
            for ([a, b], d) in rays.into_iter().zip(s.directions()) {
                assert!(close(a, [50.0, 40.0]), "rays start at the centre");
                assert!((b[0] - 50.0) * d[0] + (b[1] - 40.0) * d[1] > 0.0, "rays point along their direction");
            }
        }
        let up = PresetSymmetry::new(SymmetryMode::Radial, [50.0, 40.0], 0.0).unwrap().directions()[0];
        assert!(close(up, [0.0, -1.0]), "the first spoke points up: {up:?}");
    }
}
