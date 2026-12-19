//! The hover fan and the stroke use exactly the same projected directions.
//! Public interaction references: lazynezumi.com/news2023 and
//! help.clip-studio.com/en-us/manual_en/510_ruler/Perspective_Rulers.htm.
use super::{CanvasView, PerspectiveState, Point, Vec2, point};
use craft::behavior::geometry::geom::clip_segment;
use craft::behavior::kurbo::{BezPath, Circle, Shape as _};
use craft::theme::variant::Tone;
use craft::ui::canvas_controls::SelectionOutline;
use craft::ui::contract::Show as _;
use photocraft_engine::drawing_cmds;
use photocraft_geom::drawing::Track;
use photocraft_geom::perspective::Vanishing;

pub(super) fn tone(i: usize) -> Tone {
    [Tone::Warn, Tone::Good, Tone::Info][i]
}

// Draw upright axis letters in screen units, including on rotated/flipped views.
pub(super) fn letter(view: &CanvasView, at: Point, i: usize) -> BezPath {
    let p = |x, y| at + view.unmap_vec(egui::vec2(x, y));
    let mut glyph = BezPath::new();
    glyph.move_to(p(-3.5, -5.));
    match i {
        0 => {
            glyph.line_to(p(3.5, 5.));
            glyph.move_to(p(3.5, -5.));
            glyph.line_to(p(-3.5, 5.));
        }
        1 => {
            glyph.line_to(p(0., 0.));
            glyph.line_to(p(3.5, -5.));
            glyph.move_to(p(0., 0.));
            glyph.line_to(p(0., 5.));
        }
        _ => {
            glyph.line_to(p(3.5, -5.));
            glyph.line_to(p(-3.5, 5.));
            glyph.line_to(p(3.5, 5.));
        }
    }
    glyph
}

pub(super) fn segment(view: &CanvasView, origin: [f64; 2], axis: Vanishing) -> Option<(Point, Point)> {
    let [x, y] = axis.direction(origin)?;
    let at = point(origin);
    let bounds = view.visible();
    let length = bounds.width().hypot(bounds.height()) + at.distance(bounds.center());
    let d = Vec2::new(x, y) * length;
    clip_segment(at - d, at + d, bounds)
}

fn highlighted(axes: &[Vanishing; 3], origin: [f64; 2], at: [f64; 2]) -> Option<usize> {
    let delta = point(at) - point(origin);
    if delta.hypot() < 1e-8 {
        return None;
    }
    axes.iter()
        .enumerate()
        .filter_map(|(index, axis)| {
            let [x, y] = axis.direction(origin)?;
            Some((index, (x * delta.y - y * delta.x).abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|p| p.0)
}

pub(in crate::canvas) fn preview_axes(ui: &mut egui::Ui, view: &CanvasView, state: &PerspectiveState, origin: [f64; 2], pointer: [f64; 2], track: &Track) {
    let Some(axes) = drawing_cmds::perspective_axes(state) else { return };
    let active = state.axis.index().or_else(|| {
        if track.aiming() {
            (view.map_vec(point(pointer) - point(origin)).length() >= 2.).then(|| highlighted(&axes, origin, pointer)).flatten()
        } else {
            highlighted(&axes, origin, *track.guide().points.first()?)
        }
    });
    let labels = [tl!("X axis guide"), tl!("Y axis guide"), tl!("Z axis guide")];
    // Draw the chosen line last, even when two families coincide at eye level.
    for i in (0..3).filter(|&i| Some(i) != active).chain(active) {
        let Some((a, b)) = segment(view, origin, axes[i]) else { continue };
        let mut path = BezPath::new();
        path.move_to(a);
        path.line_to(b);
        let paths = [path];
        let line = if active == Some(i) && track.aiming() {
            SelectionOutline::dashed(labels[i], &paths)
        } else {
            if active == Some(i) {
                // A contrasting halo distinguishes the locked guide on any artwork.
                SelectionOutline::solid(tl!("Locked direction"), &paths).show_at(ui, view.rect);
            }
            SelectionOutline::solid(labels[i], &paths)
        };
        line.color(tone(i)).show_at(ui, view.rect);
        let at = point(origin);
        let mut ray = view.map_vec(b - at);
        let opposite = view.map_vec(a - at);
        let distance = [54., 76., 98.][i];
        if ray.length() <= distance + 15. && opposite.length() > ray.length() {
            ray = opposite
        }
        if ray.length() > distance + 15. {
            let v = ray.normalized();
            let marker = at + view.unmap_vec(v * distance + egui::vec2(-v.y, v.x) * 11.);
            let mut symbol = letter(view, marker, i);
            if active == Some(i) {
                symbol.extend(Circle::new(marker, view.doc_len(9.)).path_elements(0.05));
            }
            SelectionOutline::solid([tl!("X direction"), tl!("Y direction"), tl!("Z direction")][i], &[symbol]).color(tone(i)).show_at(ui, view.rect);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use photocraft_geom::perspective::{Camera, Preset};

    #[test]
    fn all_three_hover_lines_cross_the_press_and_match_the_snapped_trajectory() {
        let view = CanvasView::new(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(700., 500.)), Point::new(140., 120.), 1.5);
        for kind in Preset::ALL {
            let camera = Camera::preset(kind, [140., 120.], 400.);
            let at = [90., 168.];
            for direction in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] {
                let axis = camera.vanishing(direction).unwrap();
                let (a, b) = segment(&view, at, axis).unwrap();
                let normal = (b - a).normalize();
                let mut track = Track::begin_axes(at, &[axis], 1.).unwrap();
                let end = point(track.project([145., 144.]));
                for p in [point(at), end] {
                    let d = p - a;
                    assert!((d.x * normal.y - d.y * normal.x).abs() < 1e-5);
                }
            }
        }
    }
}
