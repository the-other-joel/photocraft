//! Secondary brush tips use the same ruler branch and brush geometry as the primary tip.
use craft::behavior::kurbo::{BezPath, Circle, Point, Rect, Shape as _};
use craft::behavior::{CanvasView, Cursor, PaintedCursor};
use craft::ui::canvas_controls::SelectionOutline;
use craft::ui::contract::Show as _;
use photocraft_engine::symmetry_cmds::{StrokeSymmetry, resolve_stroke};
use photocraft_paint::StrokePoint;

use super::{PhotocraftApp, paint_tool::stroking, strokes};
use crate::state::Tool;

/// The original location already has the pointer. Each coincident copy needs only one outline.
fn copies(symmetry: &StrokeSymmetry, at: Point) -> Vec<Point> {
    let mut points: Vec<Point> = Vec::with_capacity(symmetry.mirror_count());
    for pass in symmetry.reflected_passes(&[StrokePoint::without_pressure(at.x, at.y)]) {
        if let Some(p) = pass.first() {
            let q = Point::new(p.x, p.y);
            if q.is_finite() && at.distance(q) > 1e-6 && !points.iter().any(|&p| p.distance(q) <= 1e-6) {
                points.push(q);
            }
        }
    }
    points
}

/// A channel has no owning layer. Layer and folder masks keep their owner.
pub(super) fn at_press(app: &PhotocraftApp, st: &photocraft_engine::DocState, point: [f64; 2]) -> Option<StrokeSymmetry> {
    let layer = if photocraft_engine::channel_cmds::edits_channel(&app.session) { None } else { st.active_layer };
    resolve_stroke(st, layer, point).ok().flatten()
}

fn positions(app: &PhotocraftApp, pointer: [f64; 2], shift: bool) -> Vec<Point> {
    let Some(st) = app.session.active().filter(|st| st.symmetry.is_some()) else { return Vec::new() };
    let stroke = stroking(app);
    let tool = app.ui.tool;
    let snap = |[x, y]: [f64; 2]| strokes::snap_aliased_tip(app, tool, x, y);
    let (x, y) = snap(stroke.and_then(|s| s.pointer_at).unwrap_or(pointer));
    let at = Point::new(x, y);
    if let Some(live) = app.session.active_index().and_then(|idx| strokes::live_stroke(app, idx)) {
        return live.symmetry.as_ref().map_or_else(Vec::new, |sym| copies(sym, at));
    }
    // A Shift-click connects to an existing mark. Its first point determines the branch.
    let (sx, sy) = snap(stroke.map(|s| s.start).or_else(|| crate::stroke_constraint::line_preview_start(app, tool, shift)).unwrap_or(pointer));
    at_press(app, st, [sx, sy]).map_or_else(Vec::new, |sym| copies(&sym, at))
}

/// A Pencil or Block tip snaps independently at each reflected location.
fn cell(app: &PhotocraftApp, at: Point) -> Option<BezPath> {
    let tool = app.ui.tool;
    let block = crate::eraser_ui::block_mode(app, tool);
    let (bounds, round) = if block {
        (photocraft_engine::paint::block_square(at.x, at.y, crate::eraser_ui::block_size(app)), false)
    } else if tool == Tool::Pencil || crate::eraser_ui::pencil_mode(app, tool) {
        let size = app.session.tools.brush.size;
        (photocraft_engine::paint::grid_square(at.x, at.y, size), super::cursor_policy::pencil_tip_is_round(size))
    } else {
        return None;
    };
    let [x0, y0, x1, y1] = bounds;
    let rect = Rect::new(x0, y0, x1, y1);
    Some(if round { Circle::new(rect.center(), rect.width() / 2.0).to_path(0.01) } else { rect.to_path(0.0) })
}

/// Cursor rings already account for sampled shapes, pen pose and normal/full-size preferences.
/// Convert their screen offsets back into document vectors for the canvas overlay.
fn outline(app: &PhotocraftApp, view: &CanvasView, cursor: &PaintedCursor, at: Point) -> Option<BezPath> {
    if let Some(cell) = cell(app, at) {
        return Some(cell);
    }
    match cursor {
        PaintedCursor::Circle { radius, .. } => Some(Circle::new(at, view.doc_len(*radius)).to_path(0.01)),
        PaintedCursor::Outline { rings, .. } | PaintedCursor::SmallTip { rings, .. } => {
            let mut path = BezPath::new();
            for ring in rings {
                let mut points = ring.iter().map(|p| at + view.unmap_vec(p.to_vec2()));
                if let Some(first) = points.next() {
                    path.move_to(first);
                    for p in points {
                        path.line_to(p);
                    }
                    path.close_path();
                }
            }
            Some(path)
        }
        PaintedCursor::Crosshair | PaintedCursor::PreciseCrosshair | PaintedCursor::Tool { .. } => {
            let mut path = BezPath::new();
            for unit in [egui::Vec2::X, egui::Vec2::Y] {
                let arm = view.unmap_vec(unit * PaintedCursor::CENTRE_ARM);
                path.move_to(at - arm);
                path.line_to(at + arm);
            }
            Some(path)
        }
        _ => None,
    }
}

/// Called after the tool host, while its tip cell and resolved cursor still describe this pass.
pub(super) fn show(ui: &mut egui::Ui, app: &PhotocraftApp, view: &CanvasView, cursor: Option<&Cursor>) {
    let (Some(Cursor::Painted(cursor)), Some(pointer)) = (cursor, app.hover_doc) else { return };
    let mods = craft::ui::runtime::pointer::mods(ui.ctx());
    let tool = crate::eraser_ui::drag_tool(app, app.ui.tool, mods.alt);
    if !crate::symmetry_ui::supports_symmetry(tool)
        || (stroking(app).is_none() && (mods.cmd || super::cursor_policy::alt_samples(tool, mods)))
        || app.ui.transform.is_some()
        || app.ui.symmetry_transform.is_some()
        || app.brush_resize.active()
        || (matches!(cursor, PaintedCursor::Hidden) && app.tip_cell.is_none())
    {
        return;
    }
    let paths: Vec<_> = positions(app, pointer, mods.shift).into_iter().filter_map(|at| outline(app, view, cursor, at)).collect();
    if !paths.is_empty() {
        SelectionOutline::solid(tl!("Mirrored brush tips"), &paths).show_at(ui, view.rect);
    }
}

#[cfg(test)]
mod tests {
    use crate::guide_cursor_tests::{harness, hover, screen};
    use crate::state::Tool;
    use egui::{Modifiers, PointerButton, Pos2, Shape};
    use serde_json::json;

    // Inspect the actual canvas, including retained display chunks. A guide passing
    // through the position is insufficient: look for a closed tip around the point.
    fn surrounds(shape: &Shape, at: Pos2) -> bool {
        match shape {
            Shape::Vec(shapes) => shapes.iter().any(|s| surrounds(s, at)),
            Shape::PaintChunk(chunk) => chunk.iter().any(|s| surrounds(&s.shape, at)),
            Shape::Path(path) if path.closed && path.fill.a() == 0 => {
                let bounds = egui::Rect::from_points(&path.points);
                bounds.contains(at) && bounds.center().distance(at) < 2.0 && bounds.width() < 30.0
            }
            _ => false,
        }
    }

    #[test]
    fn reflected_tip_previews_keep_the_branch_until_release() {
        let mut h = harness(Tool::Brush);
        let app = h.state_mut();
        app.session.tools.brush.size = 18.0;
        let parent = app.run("paint.setSymmetry", json!({"mode":"vertical","center":[200,150],"history":true})).unwrap();
        let [inner, _] = [120, 50].map(|x| {
            app.run(
                "paint.setSymmetry",
                json!({"mode":"vertical","center":[x,150],"history":true,"add":true,
                "parent":"explicit","parentRuler":parent["path"]}),
            )
            .unwrap()
        });
        h.run_steps(2);
        let check = |h: &egui_kittest::Harness<'static, Box<crate::PhotocraftApp>>, x: f32, expected: bool| {
            let at = screen(h, x, 150.0);
            assert_eq!(h.output().shapes.iter().any(|s| surrounds(&s.shape, at)), expected, "tip at x={x}");
        };
        hover(&mut h, 180.0, 150.0, Modifiers::NONE);
        for x in [60.0, 220.0, 340.0] {
            check(&h, x, true);
        }
        let start = screen(&h, 180.0, 150.0);
        h.event(egui::Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(1);
        hover(&mut h, 60.0, 150.0, Modifiers::NONE);
        check(&h, 180.0, true);
        check(&h, 40.0, false);
        let end = screen(&h, 60.0, 150.0);
        h.event(egui::Event::PointerButton { pos: end, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
        hover(&mut h, 60.0, 150.0, Modifiers::NONE);
        check(&h, 40.0, true);
        check(&h, 180.0, false);
        h.state_mut().run("paint.rulerOptions", json!({"branch":"manual","ruler":inner["path"]})).unwrap();
        h.run_steps(2);
        check(&h, 180.0, true);
        check(&h, 40.0, false);
        h.state_mut().run("paint.rulerOptions", json!({"branch":"all"})).unwrap();
        h.run_steps(2);
        check(&h, 180.0, true);
        check(&h, 40.0, true);
    }
}
