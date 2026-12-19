//! Shared perspective guides and a reversible camera adjustment on the canvas.
//! The draft is evaluated by every linked ruler; only Apply creates a history step.
use super::{PhotocraftApp, drawing::clipped};
use crate::state::Tool;
use craft::behavior::kurbo::{Circle, Line, Point, Rect, Shape as _, Size, Vec2};
use craft::behavior::{CancelReason, CanvasView, Cursor, CursorIcon};
use craft::keymap::{Chord, Key};
use craft::ui::canvas::{CanvasTool, ToolAccess, ToolAction, ToolAnchor, ToolClaims, ToolContext, ToolKey, ToolPath, ToolPointer};
use craft::ui::canvas_controls::SelectionOutline;
use craft::ui::contract::Show as _;
use craft::ui::primitives::Draw;
use craft::ui::runtime::{env::Env, frame::request_repaint};
use photocraft_doc::perspective::{PerspectiveSetup, PerspectiveState};
use photocraft_geom::{
    Affine,
    drawing::Outline,
    perspective::{Projection, Vanishing},
};
use serde_json::json;
use std::sync::Arc;

const EDIT_KEYS: &[Chord] = &[Chord::plain(Key::Enter), Chord::plain(Key::Escape)];

mod bar;
mod guides;
mod handles;
pub(crate) use bar::{axis_picker, bar_eligible, task_bar};
pub(super) use guides::preview_axes;
#[cfg(test)]
mod tests;

pub(crate) struct Edit {
    source: Arc<photocraft_doc::Document>,
    tool: Tool,
    draft: PerspectiveSetup,
    drag: Option<Drag>,
    done: Option<bool>,
}

#[derive(Clone, Copy)]
enum Handle {
    Center,
    Roll,
    Direction,
    Focal,
    Horizon,
    Convergence(usize, bool),
}

struct Drag {
    handle: Handle,
    start: Point,
    setup: PerspectiveSetup,
}

fn mapped(a: Affine, point: Point) -> Point {
    let p = a.apply(photocraft_geom::Point::new(point.x, point.y));
    Point::new(p.x, p.y)
}

fn point([x, y]: [f64; 2]) -> Point {
    Point::new(x, y)
}

pub(crate) fn begin_edit(app: &mut PhotocraftApp) -> Result<(), String> {
    if app.ui.transform.is_some() || app.ui.symmetry_transform.is_some() || super::drawing::editing(app) || super::tools::in_gesture(app) {
        return Err(tl!("Finish the current gesture or transform before adjusting perspective.").to_owned());
    }
    let st = app.session.active().ok_or_else(|| tl!("Open a document to adjust perspective.").to_owned())?;
    let id = st.doc.perspectives.active_setup.ok_or_else(|| tl!("Choose a perspective setup to adjust.").to_owned())?;
    let draft = st.doc.perspectives.setup(id).ok_or_else(|| tl!("The perspective setup no longer exists.").to_owned())?.clone();
    let source = Arc::clone(&st.doc);
    if !crate::symmetry_ui::supports_symmetry(app.ui.tool) {
        crate::tool_memory::select(app, Tool::Brush);
    }
    app.canvas_tools.perspective_ruler = Some(Edit { source, tool: app.ui.tool, draft, drag: None, done: None });
    request_repaint(app.ctx());
    Ok(())
}

pub(crate) fn editing(app: &PhotocraftApp) -> bool {
    app.canvas_tools.perspective_ruler.as_ref().is_some_and(|edit| edit.valid(app))
}

pub(crate) fn canvas_key(app: &PhotocraftApp) -> Option<u64> {
    app.canvas_tools.perspective_ruler.as_ref().filter(|edit| edit.valid(app)).map(|edit| crate::panels::region_versions::serialized(&edit.draft))
}

pub(crate) fn finish_edit(app: &mut PhotocraftApp, apply: bool) {
    let edit = app.canvas_tools.perspective_ruler.take();
    complete(app, edit, apply);
}

pub(super) fn finish_tool(app: &mut PhotocraftApp, edit: &mut Option<Edit>) {
    if let Some(apply) = edit.as_ref().and_then(|e| e.done) {
        complete(app, edit.take(), apply);
    }
}

fn complete(app: &mut PhotocraftApp, edit: Option<Edit>, apply: bool) {
    if apply
        && let Some(edit) = edit.filter(|e| e.valid(app))
        && edit.source.perspectives.setup(edit.draft.id) != Some(&edit.draft)
    {
        let result = app.run("perspective.set", json!({"id":edit.draft.id,"value":{"camera":edit.draft.camera}}));
        crate::dialogs::alerts::report(app, result);
    }
    request_repaint(app.ctx());
}

pub(super) fn preview_state(app: &PhotocraftApp) -> Option<PerspectiveState> {
    let edit = app.canvas_tools.perspective_ruler.as_ref().filter(|e| e.valid(app))?;
    Some(edit.state(&edit.draft))
}

/// The grid is a set of plane-space lines. Each one is clipped independently
/// before drawing, so no line can bridge across the camera plane.
fn grid(state: &PerspectiveState, view: &CanvasView) -> Vec<craft::behavior::kurbo::BezPath> {
    let Some(plane) = state.active_plane.and_then(|id| state.plane(id)) else { return vec![] };
    let Some(setup) = state.setup(plane.setup).filter(|s| s.visible) else { return vec![] };
    let mut paths = vec![];
    for surface in state.planes.iter().filter(|s| s.setup == setup.id && (state.all_grids || s.id == plane.id)) {
        let steps = if surface.id == plane.id { 8 } else { 3 };
        let Ok(projection) = Projection::new(&setup.camera, &surface.pose, [0., 0.], [0., 0.], 1., setup.canvas) else { continue };
        let extent = setup.camera.distance.min(1e5);
        let near = [view.visible().center().x, view.visible().center().y];
        for i in -steps..=steps {
            let p = f64::from(i) * extent / f64::from(steps);
            for points in [vec![[-extent, p], [extent, p]], vec![[p, -extent], [p, extent]]] {
                if let Some(outline) = projection.clip(&Outline { points, closed: false }, near) {
                    let (path, length) = clipped(&outline, view);
                    if length > 0. {
                        paths.push(path)
                    }
                }
            }
        }
    }
    paths
}

pub(super) fn show(ui: &mut egui::Ui, app: &PhotocraftApp, view: &CanvasView) {
    let Some(st) = app.session.active() else { return };
    let preview = preview_state(app);
    let state = preview.as_ref().unwrap_or(&st.doc.perspectives);
    let paths = grid(state, view);
    if !paths.is_empty() {
        SelectionOutline::faint(tl!("Perspective working planes"), &paths).show_at(ui, view.rect);
    }
    let edit = app.canvas_tools.perspective_ruler.as_ref().filter(|e| e.valid(app));
    if let Some(setup) = state.active_setup.and_then(|id| state.setup(id)).filter(|s| s.visible || edit.is_some()) {
        let (at, dir) = handles::horizon_frame(setup);
        if let Some((a, b)) = guides::segment(view, [at.x, at.y], Vanishing::Direction([dir.x, dir.y])) {
            let paths = [Line::new(a, b).to_path(0.)];
            let label = tl!("Perspective horizon");
            let horizon = if edit.is_some() { SelectionOutline::solid(label, &paths) } else { SelectionOutline::dashed(label, &paths) };
            horizon.show_at(ui, view.rect);
        }
    }
    if let Some(edit) = edit {
        let side = view.doc_len(Env::of(ui).tokens.tokens().size.handle.md);
        let handles = handles::controls(&edit.draft, view);
        let center = handles[0].1;
        let mut paths = vec![];
        for (handle, p, _) in handles {
            if let Handle::Convergence(i, proxy) = handle {
                handles::show_axis(ui, view, &edit.draft, i, proxy, p);
                continue;
            }
            if !matches!(handle, Handle::Horizon | Handle::Center) {
                paths.push(Line::new(center, p).to_path(0.));
            }
            paths.push(match handle {
                Handle::Center | Handle::Roll => Circle::new(p, side * 0.65).to_path(0.01),
                _ => Rect::from_center_size(p, Size::new(side, side)).to_path(0.),
            });
        }
        SelectionOutline::solid(tl!("Adjust perspective"), &paths).show_at(ui, view.rect);
    }
}

impl Edit {
    pub(crate) fn valid(&self, app: &PhotocraftApp) -> bool {
        self.tool == app.ui.tool
            && app.ui.transform.is_none()
            && app.ui.symmetry_transform.is_none()
            && app.session.active().is_some_and(|st| Arc::ptr_eq(&self.source, &st.doc))
    }

    fn state(&self, draft: &PerspectiveSetup) -> PerspectiveState {
        let mut state = self.source.perspectives.clone();
        if let Some(setup) = state.setups.iter_mut().find(|s| s.id == draft.id) {
            *setup = draft.clone()
        }
        state
    }

    fn accept(&mut self, draft: PerspectiveSetup) {
        if self.state(&draft).check(&self.source.drawing_rulers).is_ok() {
            self.draft = draft
        }
    }

    fn move_to(&mut self, point: Point) {
        let Some(drag) = &self.drag else { return };
        let Some(inverse) = drag.setup.canvas.inverse() else { return };
        let to = mapped(inverse, point);
        let start = mapped(inverse, drag.start);
        let delta = to - start;
        let mut next = drag.setup.clone();
        let camera = &mut next.camera;
        match drag.handle {
            Handle::Horizon | Handle::Convergence(..) => handles::slide(camera, drag.handle, delta),
            Handle::Center => {
                camera.center[0] += delta.x;
                camera.center[1] += delta.y;
            }
            Handle::Roll => {
                let center = point_from_camera(&drag.setup);
                let from = start - center;
                let to = to - center;
                camera.roll = (camera.roll + (to.y.atan2(to.x) - from.y.atan2(from.x)).to_degrees() + 180.).rem_euclid(360.) - 180.;
            }
            Handle::Direction => {
                camera.yaw = (camera.yaw + (delta.x / camera.focal).to_degrees()).clamp(-89., 89.);
                camera.pitch = (camera.pitch - (delta.y / camera.focal).to_degrees()).clamp(-89., 89.);
            }
            Handle::Focal => {
                camera.focal = (camera.focal * (delta.y / camera.focal).exp()).clamp(1., 1e6);
            }
        }
        self.accept(next);
    }
}

fn point_from_camera(setup: &PerspectiveSetup) -> Point {
    point(setup.camera.center)
}

impl CanvasTool for Edit {
    fn press(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) -> ToolAction {
        let Some(space) = cx.space() else { return ToolAction::Ignored };
        let at = space.view.to_doc(pointer.pos);
        let handle = handles::hit(&self.draft, &space.view, at, cx.slop).map_or(Handle::Center, |h| h.0);
        self.drag = Some(Drag { handle, start: at, setup: self.draft.clone() });
        ToolAction::Claimed
    }
    fn drag(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) {
        if let Some(space) = cx.space() {
            self.move_to(space.view.to_doc(pointer.pos))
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
            ToolKey::Nudge { direction, mods, .. } if self.drag.is_none() => {
                let amount = if mods.shift { 10. } else { 1. };
                let delta = Vec2::new(f64::from(direction.x), f64::from(direction.y)) * amount;
                if let Some(inverse) = self.draft.canvas.inverse() {
                    let center = mapped(self.draft.canvas, point(self.draft.camera.center));
                    let next = mapped(inverse, center + delta);
                    let mut draft = self.draft.clone();
                    draft.camera.center = [next.x, next.y];
                    self.accept(draft);
                }
            }
            _ => return false,
        }
        true
    }
    fn paint(&self, _draw: &Draw<'_>, _cx: &ToolContext<'_>) {}
    fn hover(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) {
        if let Some(space) = cx.space()
            && let Some((_, _, label)) = handles::hit(&self.draft, &space.view, space.view.to_doc(pointer.pos), cx.slop)
        {
            cx.tip(label);
        }
    }
    fn cursor(&self, cx: &ToolContext<'_>) -> Cursor {
        if self.drag.is_some() {
            return Cursor::System(CursorIcon::Grabbing);
        }
        if let (Some(space), Some(pointer)) = (cx.space(), cx.pointer)
            && handles::hit(&self.draft, &space.view, space.view.to_doc(pointer.pos), cx.slop).is_some()
        {
            return Cursor::System(CursorIcon::Grab);
        }
        Cursor::System(CursorIcon::Move)
    }
    fn access(&self, cx: &ToolContext<'_>) -> Option<ToolAccess> {
        let mut access = ToolAccess::new(tl!("Adjust perspective").to_owned())
            .description(tl!("Drag the horizon or X, Y and Z controls to change convergence. Arrow keys move the perspective center. Enter applies the change. Escape cancels it. All camera parameters are also available in the Rulers panel.").to_owned())
            .value(self.draft.name.clone());
        for (_, at, label) in handles::controls(&self.draft, &cx.space()?.view) {
            access = access.anchor(ToolAnchor::new(label.to_owned(), at));
        }
        Some(access)
    }
    fn command_form(&self) -> ToolPath {
        ToolPath::Command("perspective.set")
    }
}
