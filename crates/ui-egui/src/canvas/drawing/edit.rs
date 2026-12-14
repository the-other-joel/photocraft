//! A ruler adjustment owns the canvas until Apply or Cancel. Keep the draft
//! separate from the document so dragging and nudging make a single undo step.
use super::{DrawingRuler, PhotocraftApp, Tool, clipped};
use craft::behavior::kurbo::{Affine, Circle, Line, Point, Rect, Shape as _, Size, Vec2};
use craft::behavior::{CancelReason, CanvasView, Cursor, CursorIcon};
use craft::keymap::{Chord, Key};
use craft::ui::canvas::{CanvasTool, ToolAccess, ToolAction, ToolAnchor, ToolClaims, ToolContext, ToolKey, ToolPath, ToolPointer};
use craft::ui::canvas_controls::SelectionOutline;
use craft::ui::contract::Show as _;
use craft::ui::primitives::Draw;
use craft::ui::runtime::{env::Env, frame::request_repaint};
use photocraft_geom::drawing::Shape;
use photocraft_geom::perspective::Projection;
use serde_json::json;
use std::sync::Arc;

const EDIT_KEYS: &[Chord] = &[Chord::plain(Key::Enter), Chord::plain(Key::Escape)];

pub(crate) struct Edit {
    source: Arc<photocraft_doc::Document>,
    tool: Tool,
    pub(super) draft: DrawingRuler,
    drag: Option<Drag>,
    done: Option<bool>,
}

pub(crate) fn begin_edit(app: &mut PhotocraftApp, name: &str) -> Result<(), String> {
    if app.ui.transform.is_some() || app.ui.symmetry_transform.is_some() || super::super::perspective::editing(app) || super::super::tools::in_gesture(app) {
        return Err(tl!("Finish the current gesture or transform before adjusting a drawing ruler.").to_owned());
    }
    let Some(st) = app.session.active() else { return Err(tl!("Open a document to adjust a drawing ruler.").to_owned()) };
    let Some(ruler) = st.doc.drawing_rulers.iter().find(|r| r.name == name) else { return Err(tl!("Choose a drawing ruler to adjust.").to_owned()) };
    if ruler.locked {
        return Err(tl!("Unlock the drawing ruler before adjusting it.").to_owned());
    }
    let source = Arc::clone(&st.doc);
    let draft = ruler.clone();
    if !crate::symmetry_ui::supports_symmetry(app.ui.tool) {
        crate::tool_memory::select(app, Tool::Brush);
    }
    app.canvas_tools.drawing = Some(Edit { source, tool: app.ui.tool, draft, drag: None, done: None });
    request_repaint(app.ctx());
    Ok(())
}

pub(crate) fn editing(app: &PhotocraftApp) -> bool {
    app.canvas_tools.drawing.as_ref().is_some_and(|e| e.valid(app))
}

pub(crate) fn finish_edit(app: &mut PhotocraftApp, apply: bool) {
    let edit = app.canvas_tools.drawing.take();
    complete(app, edit, apply);
}

pub(crate) fn finish_tool(app: &mut PhotocraftApp, edit: &mut Option<Edit>) {
    if let Some(apply) = edit.as_ref().and_then(|e| e.done) {
        complete(app, edit.take(), apply);
    }
}

fn complete(app: &mut PhotocraftApp, edit: Option<Edit>, apply: bool) {
    if apply
        && let Some(edit) = edit.filter(|e| e.valid(app))
        && !edit.source.drawing_rulers.contains(&edit.draft)
    {
        let result = app.run("ruler.set", json!({"name":edit.draft.name, "value":edit.draft}));
        crate::dialogs::alerts::report(app, result);
    }
    request_repaint(app.ctx());
}

#[derive(Clone, Copy)]
enum Handle {
    Move,
    Resize(Vec2),
    Rotate,
}

struct Drag {
    handle: Handle,
    start: Point,
    center: [f64; 2],
    pivot: Option<[f64; 2]>,
    frame: Affine,
    rotation: f64,
    size: Size,
}

struct Handles {
    center: Point,
    top: Point,
    knob: Point,
    corners: Vec<Point>,
}

/// The ruler may already have inherited a layer transform, including a flip.
/// Pick and resize in the same local space used by the geometry generator.
fn frame(ruler: &DrawingRuler) -> Affine {
    let [x, y] = ruler.geometry.center;
    let [a, b, c, d] = ruler.basis;
    Affine::new([a, b, c, d, x, y]) * Affine::rotate(ruler.geometry.rotation.to_radians())
}

fn handles(ruler: &DrawingRuler, view: &CanvasView, projection: Option<&Projection>) -> Option<Handles> {
    let local = frame(ruler);
    let g = &ruler.geometry;
    let x = g.width / 2.;
    let y = match g.shape {
        Shape::Line if g.custom.is_empty() => 0.,
        Shape::Wave if g.custom.is_empty() => g.amplitude.abs(),
        Shape::Circle if g.custom.is_empty() => x,
        _ => g.height / 2.,
    };
    let project = |p: Point| match projection {
        Some(projection) => projection.project([p.x, p.y]).map(|p| Point::new(p[0], p[1])),
        None => Some(p),
    };
    let center = project(local * Point::ORIGIN)?;
    let top = project(local * Point::new(0., -y))?;
    let direction = project(local * Point::new(0., -y - 1.))? - top;
    if direction.hypot() <= 1e-10 {
        return None;
    }
    let knob = top + direction.normalize() * view.doc_len(28.);
    let mut corners = vec![project(local * Point::new(-x, -y))?, project(local * Point::new(x, -y))?];
    if y > 0. {
        corners.extend([project(local * Point::new(x, y))?, project(local * Point::new(-x, y))?]);
    }
    Some(Handles { center, top, knob, corners })
}

impl Handles {
    fn hit(&self, at: Point, reach: f64) -> Handle {
        if at.distance(self.knob) <= reach {
            return Handle::Rotate;
        }
        let nearest = self.corners.iter().min_by(|a, b| at.distance(**a).total_cmp(&at.distance(**b)));
        if let Some(&corner) = nearest
            && at.distance(corner) <= reach
            && at.distance(corner) < at.distance(self.center)
        {
            return Handle::Resize(corner - self.center);
        }
        Handle::Move
    }
}

fn translated([x, y]: [f64; 2], delta: Vec2) -> [f64; 2] {
    [x + delta.x, y + delta.y]
}

impl Edit {
    fn source_point(&self, point: Point) -> Option<Point> {
        match self.draft.projection(&self.source.perspectives).ok()? {
            Some(projection) => projection.unproject([point.x, point.y]).map(|p| Point::new(p[0], p[1])),
            None => Some(point),
        }
    }

    fn handles(&self, view: &CanvasView) -> Option<Handles> {
        let projection = self.draft.projection(&self.source.perspectives).ok()?;
        handles(&self.draft, view, projection.as_ref())
    }
    pub(crate) fn valid(&self, app: &PhotocraftApp) -> bool {
        self.tool == app.ui.tool
            && app.ui.transform.is_none()
            && app.ui.symmetry_transform.is_none()
            && app.session.active().is_some_and(|st| Arc::ptr_eq(&self.source, &st.doc))
    }

    pub(super) fn show(&self, ui: &mut egui::Ui, view: &CanvasView) {
        let Some(handles) = self.handles(view) else { return };
        let side = view.doc_len(Env::of(ui).tokens.tokens().size.handle.md);
        let mut lines = vec![Line::new(handles.top, handles.knob).to_path(0.), Circle::new(handles.knob, side * 0.65).to_path(0.01)];
        for p in handles.corners {
            lines.push(Rect::from_center_size(p, Size::new(side, side)).to_path(0.));
        }
        lines.push(Circle::new(handles.center, side * 0.4).to_path(0.01));
        if let Ok(outline) = self.draft.projected_outline(&self.source.perspectives) {
            lines.push(clipped(&outline, view).0);
        }
        SelectionOutline::solid(tl!("Adjust drawing ruler"), &lines).show_at(ui, view.rect);
    }

    fn move_to(&mut self, to: Point) {
        let Some(to) = self.source_point(to) else { return };
        let Some(drag) = &self.drag else { return };
        let previous = self.draft.clone();
        let g = &mut self.draft.geometry;
        match drag.handle {
            Handle::Move => {
                let delta = to - drag.start;
                g.center = translated(drag.center, delta);
                self.draft.pivot = drag.pivot.map(|p| translated(p, delta));
            }
            Handle::Rotate => {
                let inv = drag.frame.inverse();
                let local = inv * to;
                let start = inv * drag.start;
                let delta = local.y.atan2(local.x) - start.y.atan2(start.x);
                g.rotation = (drag.rotation + delta.to_degrees() + 180.).rem_euclid(360.) - 180.;
            }
            Handle::Resize(_) => {
                let inv = drag.frame.inverse();
                let start = inv * drag.start;
                let delta = inv * to - start;
                let resize = |base: f64, sign: f64, d: f64| (base + 2. * sign.signum() * d).clamp(0.01, 1_000_000.);
                let width = resize(drag.size.width, start.x, delta.x);
                let height = resize(drag.size.height, start.y, delta.y);
                g.width = width;
                match g.shape {
                    Shape::Line if g.custom.is_empty() => {}
                    Shape::Circle if g.custom.is_empty() => {
                        g.width = (width + height) * 0.5;
                        g.height = g.width;
                    }
                    Shape::Wave if g.custom.is_empty() => g.amplitude = (height * 0.5).min(100_000.),
                    _ => g.height = height,
                }
            }
        }
        if self.draft.check().is_err() || self.draft.projected_outline(&self.source.perspectives).is_err() {
            self.draft = previous;
        }
    }
}

impl CanvasTool for Edit {
    fn press(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) -> ToolAction {
        let Some(space) = cx.space() else { return ToolAction::Ignored };
        let canvas_start = space.view.to_doc(pointer.pos);
        let Some(start) = self.source_point(canvas_start) else { return ToolAction::Ignored };
        let Some(handles) = self.handles(&space.view) else { return ToolAction::Ignored };
        let reach = space.view.doc_len(cx.slop.max(10.));
        let handle = handles.hit(canvas_start, reach);
        let g = &self.draft.geometry;
        let height = match g.shape {
            Shape::Wave if g.custom.is_empty() => 2. * g.amplitude.abs(),
            Shape::Circle if g.custom.is_empty() => g.width,
            _ => g.height,
        };
        self.drag = Some(Drag {
            handle,
            start,
            center: g.center,
            pivot: self.draft.pivot,
            frame: frame(&self.draft),
            rotation: g.rotation,
            size: Size::new(g.width, height),
        });
        ToolAction::Claimed
    }

    fn drag(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) {
        if let Some(space) = cx.space() {
            self.move_to(space.view.to_doc(pointer.pos));
        }
    }

    fn release(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) {
        self.drag(pointer, cx);
        self.drag = None;
    }

    fn cancel(&mut self, _reason: CancelReason, _cx: &mut ToolContext<'_>) {
        self.done = Some(false);
    }

    fn claims(&self) -> ToolClaims {
        ToolClaims::NONE.keys(EDIT_KEYS).nudges()
    }

    fn key(&mut self, key: &ToolKey, _cx: &mut ToolContext<'_>) -> bool {
        match key {
            ToolKey::Submit => self.done = Some(true),
            ToolKey::Cancel => self.done = Some(false),
            ToolKey::Kept(chord) if *chord == EDIT_KEYS[0] => self.done = Some(true),
            ToolKey::Kept(chord) if *chord == EDIT_KEYS[1] => self.done = Some(false),
            ToolKey::Nudge { direction, mods, .. } => {
                if self.drag.is_none() {
                    let mut delta = Vec2::new(f64::from(direction.x), f64::from(direction.y)) * if mods.shift { 10. } else { 1. };
                    if let Ok(Some(projection)) = self.draft.projection(&self.source.perspectives) {
                        let Some(at) = projection.project(self.draft.geometry.center) else { return true };
                        let Some(next) = projection.unproject([at[0] + delta.x, at[1] + delta.y]) else { return true };
                        delta = Vec2::new(next[0] - self.draft.geometry.center[0], next[1] - self.draft.geometry.center[1]);
                    }
                    let previous = self.draft.clone();
                    self.draft.geometry.center = translated(self.draft.geometry.center, delta);
                    self.draft.pivot = self.draft.pivot.map(|p| translated(p, delta));
                    if self.draft.check().is_err() || self.draft.projected_outline(&self.source.perspectives).is_err() {
                        self.draft = previous;
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn paint(&self, _draw: &Draw<'_>, _cx: &ToolContext<'_>) {}

    fn cursor(&self, cx: &ToolContext<'_>) -> Cursor {
        let (Some(space), Some(pointer)) = (cx.space(), cx.pointer) else { return Cursor::System(CursorIcon::Move) };
        let view = &space.view;
        let Some(handles) = self.handles(view) else { return Cursor::System(CursorIcon::Move) };
        let handle = self.drag.as_ref().map_or_else(|| handles.hit(view.to_doc(pointer.pos), view.doc_len(cx.slop.max(10.))), |drag| drag.handle);
        Cursor::System(match handle {
            Handle::Move => CursorIcon::Move,
            Handle::Rotate if self.drag.is_some() => CursorIcon::Grabbing,
            Handle::Rotate => CursorIcon::Grab,
            Handle::Resize(direction) => craft::behavior::resize_cursor(view, direction),
        })
    }

    fn access(&self, cx: &ToolContext<'_>) -> Option<ToolAccess> {
        let handles = self.handles(&cx.space()?.view)?;
        let mut access = ToolAccess::new(self.draft.name.clone())
            .description(tl!("Arrow keys move the ruler. Enter applies the change. Escape cancels it.").to_owned())
            .value(format!("{:.1}, {:.1} px", handles.center.x, handles.center.y))
            .anchor(ToolAnchor::new(tl!("Center").to_owned(), handles.center))
            .anchor(ToolAnchor::new(tl!("Rotate").to_owned(), handles.knob));
        for p in handles.corners {
            access = access.anchor(ToolAnchor::new(tl!("Resize").to_owned(), p));
        }
        Some(access)
    }

    fn command_form(&self) -> ToolPath {
        ToolPath::Command("ruler.set")
    }
}
