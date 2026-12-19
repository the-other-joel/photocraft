//! Drawing rulers are vector guides. Only the pen samples they constrain enter
//! the paint pipeline; the guide, preview and transform handles stay on canvas.
use craft::behavior::CanvasView;
use craft::behavior::geometry::geom::clip_segment;
use craft::behavior::kurbo::{BezPath, Point};
use craft::ui::canvas_controls::SelectionOutline;
use craft::ui::contract::Show as _;
use craft::ui::style::DataColor;
use photocraft_doc::drawing::DrawingRuler;
use photocraft_engine::drawing_cmds;
use photocraft_geom::drawing::{Outline, Track};

use super::PhotocraftApp;
use crate::state::Tool;

mod edit;
pub(super) use edit::{Edit, finish_tool};
pub(crate) use edit::{begin_edit, editing, finish_edit};
#[cfg(test)]
mod tests;

pub(crate) fn canvas_key(app: &PhotocraftApp) -> Option<u64> {
    app.canvas_tools.drawing.as_ref().filter(|edit| edit.valid(app)).map(|edit| crate::panels::region_versions::serialized(&edit.draft))
}

#[derive(Clone, Debug)]
pub(super) struct Active {
    pub(super) track: Track,
    origin: [f64; 2],
    preview: bool,
    color: Option<egui::Color32>,
}

fn color(ruler: &DrawingRuler) -> egui::Color32 {
    let [r, g, b] = ruler.color;
    egui::Color32::from_rgba_unmultiplied(r, g, b, (255.0 * ruler.opacity).round() as u8)
}

/// Select once per stroke. In particular a miss stays free all the way to pen-up.
pub(super) fn track(app: &PhotocraftApp, tool: Tool, at: [f64; 2], shift: bool) -> Option<Active> {
    if shift || !crate::symmetry_ui::supports_symmetry(tool) {
        return None;
    }
    let st = app.session.active()?;
    if st.doc.drawing_rulers.is_empty() && !st.doc.perspectives.draw_axes {
        return None;
    }
    let layer = if photocraft_engine::channel_cmds::edits_channel(&app.session) { None } else { st.active_layer };
    let (ruler, mut track) = drawing_cmds::stroke_for_layer(st, layer, at)?;
    track.set_axis_zoom(f64::from(app.point_zoom()));
    let (preview, color) = if let Some(ruler) = ruler {
        (ruler.visible && ruler.opacity > 0., Some(color(ruler)))
    } else {
        (st.doc.perspectives.active_setup.and_then(|id| st.doc.perspectives.setup(id)).is_some_and(|s| s.visible), None)
    };
    Some(Active { track, origin: at, preview, color })
}

/// Clip before building screen-space dashes. Infinite lines can be much longer
/// than a canvas, especially when zoomed in. Keep joins across visible edges.
pub(super) fn clipped(outline: &Outline, view: &CanvasView) -> (BezPath, f64) {
    let points = &outline.points;
    let close = points.first().filter(|_| outline.closed);
    let chain = points.iter().chain(close).map(|&[x, y]| Point::new(x, y));
    clipped_run(chain, view)
}

fn clipped_run(mut points: impl Iterator<Item = Point>, view: &CanvasView) -> (BezPath, f64) {
    let mut path = BezPath::new();
    let mut length = 0.;
    let mut last = None;
    let bounds = view.visible();
    let Some(mut previous) = points.next() else { return (path, length) };
    for point in points {
        if let Some((a, b)) = clip_segment(previous, point, bounds)
            && a != b
        {
            if last != Some(a) {
                path.move_to(a);
            }
            path.line_to(b);
            length += a.distance(b);
            last = Some(b);
        }
        previous = point;
    }
    (path, length * view.zoom)
}

/// Bound the total number of generated dash fragments at extreme zoom or when
/// many mirrors overlap. Beyond this budget draw the full guide as a thin line.
fn guide(ui: &mut egui::Ui, view: &CanvasView, ruler: &DrawingRuler, paths: &[BezPath], length: f64, reflected: bool, dash_budget: &mut f64) {
    if paths.is_empty() || length <= 0.0 {
        return;
    }
    let color = DataColor::new(color(ruler));
    let label = if reflected { tl!("Reflected drawing ruler") } else { tl!("Drawing ruler") };
    let label = format!("{label} – {}", ruler.name);
    let line = if (reflected || !ruler.enabled) && length <= *dash_budget {
        *dash_budget -= length;
        SelectionOutline::dashed(label, paths)
    } else {
        SelectionOutline::faint(label, paths)
    };
    line.color(color).show_at(ui, view.rect);
}

pub(super) fn show(ui: &mut egui::Ui, app: &PhotocraftApp, view: &CanvasView) {
    let Some(st) = app.session.active().filter(|st| !st.doc.drawing_rulers.is_empty()) else { return };
    let edit = app.canvas_tools.drawing.as_ref();
    let mut dash_budget = 100_000.0;
    let mut copy_budget = 262_144;
    let channel = photocraft_engine::channel_cmds::edits_channel(&app.session);
    let preview = super::perspective::preview_state(app);
    let perspectives = preview.as_ref().unwrap_or(&st.doc.perspectives);
    for (ruler, mut outline) in drawing_cmds::guides_with(st, perspectives) {
        if edit.is_some_and(|e| e.draft.name == ruler.name) || (channel && ruler.owner.is_some()) {
            continue;
        }
        let (path, length) = clipped(&outline, view);
        guide(ui, view, ruler, &[path], length, false, &mut dash_budget);
        if st.symmetry.is_none() || copy_budget == 0 {
            continue;
        }
        if outline.closed
            && let Some(&first) = outline.points.first()
        {
            outline.points.push(first);
        }
        // A live region can cut across a straight edge. Include intermediate
        // points for sparse paths so the remaining part can still be shown.
        let points = if outline.points.len() < 64 {
            let mut samples = Vec::new();
            let steps = 128 / outline.points.len().max(1);
            for edge in outline.points.windows(2) {
                for i in 0..steps {
                    let f = i as f64 / steps as f64;
                    samples.push(std::array::from_fn(|d| edge[0][d] + (edge[1][d] - edge[0][d]) * f));
                }
            }
            samples.extend(outline.points.last());
            samples
        } else {
            outline.points
        };
        let mut paths = Vec::new();
        let mut length = 0.;
        let center = ruler.projection(perspectives).ok().flatten().and_then(|p| p.project(ruler.geometry.center)).unwrap_or(ruler.geometry.center);
        super::symmetry_tips::reflected_outlines(app, center, &points, &mut copy_budget, |line| {
            let (path, len) = clipped_run(line.iter().copied(), view);
            if len > 0. {
                length += len;
                paths.push(path);
            }
        });
        guide(ui, view, ruler, &paths, length, true, &mut dash_budget);
    }
    if let Some(edit) = edit {
        edit.show(ui, view);
    }
}

/// Resolve the same branch that a press here would acquire. Once drawing, use
/// the actual track and projected endpoint, even if the pointer crosses a branch.
pub(super) fn preview(ui: &mut egui::Ui, app: &PhotocraftApp, view: &CanvasView, pointer: [f64; 2], shift: bool) -> Option<[f64; 2]> {
    let hover;
    let (track, tip) = if let Some(stroke) = super::paint_tool::stroking(app) {
        (stroke.drawing.as_ref()?, stroke.pointer_at?)
    } else {
        let mut candidate = track(app, app.ui.tool, pointer, shift)?;
        let tip = candidate.track.project(pointer);
        hover = candidate;
        (&hover, tip)
    };
    if !track.preview {
        return Some(tip);
    };
    if track.color.is_none() {
        if let Some(st) = app.session.active() {
            super::perspective::preview_axes(ui, view, &st.doc.perspectives, track.origin, pointer, &track.track);
        }
        return Some(tip);
    }
    let (path, length) = clipped(&track.track.guide(), view);
    if !path.is_empty() {
        let paths = [path];
        let label = tl!("Constrained brush path");
        let line = if length < 50_000. { SelectionOutline::dashed(label, &paths) } else { SelectionOutline::faint(label, &paths) };
        let line = if let Some(color) = track.color { line.color(DataColor::new(color)) } else { line };
        line.show_at(ui, view.rect);
    }
    Some(tip)
}
