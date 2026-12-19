//! Secondary brush tips use the same ruler branch and brush geometry as the primary tip.
use craft::behavior::kurbo::{BezPath, Circle, Point, Rect, Shape as _};
use craft::behavior::{CanvasView, Cursor, PaintedCursor};
use craft::ui::canvas_controls::SelectionOutline;
use craft::ui::contract::Show as _;
use photocraft_doc::live_symmetry::walk_live;
use photocraft_engine::DocState;
use photocraft_engine::mask_view_cmds::{self, MaskViewMode};
use photocraft_engine::symmetry_cmds::{StrokeSymmetry, resolve_stroke};
use photocraft_geom::{Affine, Point as DocPoint};
use photocraft_paint::StrokePoint;

use super::{PhotocraftApp, paint_tool::stroking, strokes};
use crate::state::Tool;

/// Paint passes move brush centres. Live folders then transform the painted
/// shape too, so a sampled tip or snapped Pencil cell needs its source geometry.
struct Tip {
    source: Point,
    center: Point,
    map: Affine,
}

impl Tip {
    fn painted(source: Point) -> Self {
        Self { source, center: source, map: Affine::IDENTITY }
    }
}

fn copies(app: &PhotocraftApp, st: &DocState, symmetry: Option<&StrokeSymmetry>, at: Point) -> Vec<Tip> {
    let mut tips = vec![Tip::painted(at)];
    if let Some(symmetry) = symmetry {
        for pass in symmetry.reflected_passes(&[StrokePoint::without_pressure(at.x, at.y)]) {
            if let Some(p) = pass.first() {
                tips.push(Tip::painted(Point::new(p.x, p.y)));
            }
        }
    }
    // Channels and an isolated mask are viewed outside the layer composite.
    if let Some(id) = st.active_layer
        && !photocraft_engine::channel_cmds::edits_channel(&app.session)
        && mask_view_cmds::current(st).is_none_or(|view| view.mode != MaskViewMode::Gray)
    {
        let mut levels = Vec::new();
        let result = walk_live(&st.doc, id, |owner, _, maps| {
            // The owner's mask is applied after its reflections. Editing it
            // still changes the source of any enclosing live folder.
            if !maps.is_empty() && (owner.id != id || strokes::paint_target_for_document(app, st) != "mask") {
                levels.push((owner, maps));
            }
        });
        if result.is_err() {
            return Vec::new();
        }
        for (owner, maps) in levels.into_iter().rev() {
            let mask = photocraft_compose::masks::combined_mask(owner, st.doc.bounds());
            let mut reflected = Vec::with_capacity(tips.len() * maps.len());
            for tip in tips {
                let source = DocPoint::new(tip.center.x, tip.center.y);
                for placement in &maps {
                    if !placement.includes(source) {
                        continue;
                    }
                    let p = placement.map.apply(source);
                    let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
                    let coverage = mask.as_ref().map_or_else(|| owner.mask.as_ref().map_or(1., |m| m.value(x, y)), |m| m.sample_channel(x, y, 0));
                    if coverage > 0. {
                        reflected.push(Tip { source: tip.source, center: Point::new(p.x, p.y), map: placement.map.mul(&tip.map) });
                    }
                }
            }
            tips = reflected;
        }
    }
    // Deduplicate only after clipping. A later copy can still be visible when
    // an earlier one was hidden by an inner folder.
    let mut unique: Vec<Tip> = Vec::new();
    for tip in tips {
        if tip.center.is_finite() && at.distance(tip.center) > 1e-6 && !unique.iter().any(|other| other.center.distance(tip.center) <= 1e-6) {
            unique.push(tip);
        }
    }
    unique
}

/// Outline copies use the same pen-down branch as the eventual Lasso fill.
/// Stream one curve at a time so dense freehand samples never need a point
/// array per spoke. A live ancestor can clip the curve to a single sector.
pub(super) fn fill_outlines(app: &PhotocraftApp, points: &[[f64; 2]], draw: impl FnMut(&[Point])) {
    let Some(&start) = points.first() else { return };
    let mut budget = usize::MAX;
    reflected_outlines(app, start, points, &mut budget, draw);
}

/// A guide picks its branch at its center, a Lasso fill at the first point.
/// Share the same live ancestor transforms, region clipping and deduplication.
pub(super) fn reflected_outlines(app: &PhotocraftApp, start: [f64; 2], points: &[[f64; 2]], budget: &mut usize, mut draw: impl FnMut(&[Point])) {
    use photocraft_doc::live_symmetry::Placement;
    use photocraft_engine::symmetry_cmds::PaintingSymmetry;
    let Some(st) = app.session.active().filter(|s| s.symmetry.is_some()) else { return };
    if points.len() > *budget {
        return;
    }
    let channel = photocraft_engine::channel_cmds::edits_channel(&app.session);
    let layer = if channel { None } else { st.active_layer };
    let Ok(symmetry) = resolve_stroke(st, layer, start) else { return };
    let mut levels = Vec::new();
    if let Some(id) = layer
        && mask_view_cmds::current(st).is_none_or(|view| view.mode != MaskViewMode::Gray)
        && walk_live(&st.doc, id, |owner, _, maps| {
            if !maps.is_empty() && (owner.id != id || strokes::paint_target_for_document(app, st) != "mask") {
                levels.push(maps);
            }
        })
        .is_err()
    {
        return;
    }
    let mut transforms = match symmetry {
        Some(StrokeSymmetry::Mirrors(maps)) => maps,
        Some(StrokeSymmetry::Plain(PaintingSymmetry::Preset(p, _))) => p.transforms(),
        _ => Vec::new(),
    };
    if levels.is_empty() && transforms.is_empty() {
        return;
    }
    transforms.push(Affine::IDENTITY);
    type Outline<'a> = (Affine, Vec<(Affine, &'a Placement)>);
    let mut copies: Vec<Outline<'_>> = transforms.into_iter().map(|m| (m, vec![])).collect();
    for placements in levels.iter().rev() {
        let mut next = Vec::new();
        for (map, clips) in copies {
            for p in placements {
                let composed = p.map.mul(&map);
                if next.iter().any(|(m, _)| photocraft_geom::symmetry::same_transform(m, &composed)) {
                    continue;
                }
                let mut checks = clips.clone();
                if p.region != photocraft_doc::LiveRegion::Entire {
                    checks.push((map, p));
                }
                next.push((composed, checks));
            }
        }
        copies = next;
    }
    let mut path = Vec::with_capacity(points.len());
    for (map, clips) in copies {
        if photocraft_geom::symmetry::same_transform(&map, &Affine::IDENTITY) {
            continue;
        }
        let Some(left) = budget.checked_sub(points.len()) else { return };
        *budget = left;
        for &[x, y] in points {
            let point = DocPoint::new(x, y);
            if clips.iter().all(|(before, p)| p.includes(before.apply(point))) {
                let q = map.apply(point);
                path.push(Point::new(q.x, q.y));
            } else {
                if path.len() > 1 {
                    draw(&path);
                }
                path.clear();
            }
        }
        if path.len() > 1 {
            draw(&path);
        }
        path.clear();
    }
}

/// A channel has no owning layer. Layer and folder masks keep their owner.
pub(super) fn at_press(app: &PhotocraftApp, st: &photocraft_engine::DocState, point: [f64; 2]) -> Option<StrokeSymmetry> {
    let layer = if photocraft_engine::channel_cmds::edits_channel(&app.session) { None } else { st.active_layer };
    resolve_stroke(st, layer, point).ok().flatten()
}

fn positions(app: &PhotocraftApp, pointer: [f64; 2], shift: bool, projected: Option<[f64; 2]>) -> Vec<Tip> {
    let Some(st) = app.session.active().filter(|st| projected.is_some() || st.symmetry.is_some() || !st.doc.paths.is_empty()) else { return Vec::new() };
    let stroke = stroking(app);
    let tool = app.ui.tool;
    let snap = |[x, y]: [f64; 2]| strokes::snap_aliased_tip(app, tool, x, y);
    let tip = projected.unwrap_or(pointer);
    let (x, y) = snap(stroke.and_then(|s| s.pointer_at).unwrap_or(tip));
    let at = Point::new(x, y);
    let mut copies = if let Some(live) = app.session.active_index().and_then(|idx| strokes::live_stroke(app, idx)) {
        copies(app, st, live.symmetry.as_ref(), at)
    } else {
        // A Shift-click connects to an existing mark. Its first point determines the branch.
        let (sx, sy) = snap(stroke.map(|s| s.start).or_else(|| crate::stroke_constraint::line_preview_start(app, tool, shift)).unwrap_or(tip));
        copies(app, st, at_press(app, st, [sx, sy]).as_ref(), at)
    };
    if projected.is_some() && snap(pointer) != (x, y) {
        copies.push(Tip::painted(at));
    }
    copies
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
    let Some(pointer) = app.hover_doc else { return };
    // System and hidden brush cursors still need the perspective fan.
    let brush = match cursor {
        Some(Cursor::Painted(PaintedCursor::Hidden)) if app.tip_cell.is_none() => None,
        Some(Cursor::Painted(cursor)) => Some(cursor),
        _ => None,
    };
    if brush.is_none() && !app.session.active().is_some_and(|st| st.doc.perspectives.draw_axes) {
        return;
    }
    let mods = craft::ui::runtime::pointer::mods(ui.ctx());
    let Some(tool) = crate::eraser_ui::planned_drag_tool(app, app.ui.tool, mods.alt, false) else { return };
    if !crate::symmetry_ui::supports_symmetry(tool)
        || (stroking(app).is_none() && (mods.cmd || super::cursor_policy::alt_samples(tool, mods)))
        || app.ui.transform.is_some()
        || app.ui.symmetry_transform.is_some()
        || super::drawing::editing(app)
        || super::perspective::editing(app)
        || app.brush_resize.active()
    {
        return;
    }
    let projected = super::drawing::preview(ui, app, view, pointer, mods.shift);
    let Some(cursor) = brush else { return };
    let paths: Vec<_> = positions(app, pointer, mods.shift, projected)
        .into_iter()
        .filter_map(|tip| {
            let mut path = outline(app, view, cursor, tip.source)?;
            path.apply_affine(craft::behavior::kurbo::Affine::new(tip.map.m));
            Some(path)
        })
        .collect();
    if !paths.is_empty() {
        let label = if projected.is_some() { tl!("Constrained brush tips") } else { tl!("Mirrored brush tips") };
        SelectionOutline::solid(label, &paths).show_at(ui, view.rect);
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
    fn live_folder_reflects_the_painted_branch_but_not_its_own_mask_or_clipped_tips() {
        let mut h = harness(Tool::Brush);
        let app = h.state_mut();
        let layer = app.run("layer.new.layer", json!({"name":"Details"})).unwrap()["layer"].clone();
        app.run("layer.groupLayers", json!({"name":"Arm"})).unwrap();
        let folder = app.session.active().unwrap().active_layer.unwrap().0;
        app.run("paint.setSymmetry", json!({"mode":"vertical","center":[200,150],"history":true,"owner":folder})).unwrap();
        app.run("paint.setSymmetry", json!({"mode":"vertical","center":[120,150],"history":true,"owner":layer,"add":true})).unwrap();
        app.run("layer.liveSymmetry", json!({"layer":folder,"enabled":true})).unwrap();
        app.run("layer.select", json!({"layer":layer,"mode":"replace"})).unwrap();
        let xs = |app: &crate::PhotocraftApp| {
            let mut xs: Vec<_> = super::positions(app, [180., 150.], false, None).into_iter().map(|p| p.center.x.round() as i32).collect();
            xs.sort_unstable();
            xs
        };
        // One painted reflection at 60. The live folder reflects both centres.
        assert_eq!(xs(app), [60, 220, 340]);
        app.run("layer.liveSymmetry", json!({"layer":folder,"region":"right"})).unwrap();
        assert!(xs(app).is_empty());
        app.run("layer.liveSymmetry", json!({"layer":folder,"region":"entire"})).unwrap();
        app.run("layer.select", json!({"layer":folder,"mode":"replace"})).unwrap();
        app.run("layer.layerMask.revealAll", json!({})).unwrap();
        app.ui.mask_target = true;
        assert!(xs(app).is_empty());
    }

    #[test]
    fn drawing_ruler_projects_the_hover_tip_before_reflection() {
        let mut h = harness(Tool::Brush);
        let app = h.state_mut();
        app.session.tools.brush.size = 18.;
        app.run("paint.setSymmetry", json!({"mode":"vertical","center":[200,150],"history":true})).unwrap();
        app.run("ruler.set", json!({"value":{"name":"Baseline","geometry":{"width":160,"center":[100,100]}}})).unwrap();
        h.run_steps(2);
        hover(&mut h, 120., 145., Modifiers::NONE);
        let tip = |x, y| h.output().shapes.iter().any(|s| surrounds(&s.shape, screen(&h, x, y)));
        assert!(tip(120., 100.));
        assert!(tip(280., 100.));
        assert!(!tip(280., 145.));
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
