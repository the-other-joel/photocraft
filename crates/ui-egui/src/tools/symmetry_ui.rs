//! Painting symmetry on the framework: the menu, the Radial and Mandala Segment Count dialogs, the guides, the
//! transform session and its tool.
use crate::{PhotocraftApp, state::Tool};
use craft::behavior::kurbo::{BezPath, Circle, Line, Point, Rect, Shape as _, Size};
use craft::draw::ui::symmetry::{
    Symmetry, SymmetryChoice, SymmetryCommand, SymmetryEvent, SymmetryHandles, SymmetryMenu, SymmetryMode as FwMode, SymmetryOverlay, SymmetryPathRow,
    SymmetryTool, SymmetryTransform, SymmetryWords,
};
use craft::ui::canvas_controls::SelectionOutline;
use craft::ui::contract::{Bind, Show as _};
use craft::ui::dialog::DialogId;
use craft::ui::display::{Divider, Shade, Text};
use craft::ui::patterns::form_dialogs::{DialogFields, Param, ParamDialog, ParamKind, ParamLayout, ParamResult};
use craft::ui::runtime::env::Env;
use craft::ui::value_drag::SliderScale;
use photocraft_doc::{Document, LayerId};
use photocraft_engine::symmetry_cmds::PaintingSymmetry;
use photocraft_paint::symmetry::{PresetSymmetry, SymmetryMode};
use serde::{Serialize, Serializer, ser::SerializeStruct};
use serde_json::json;
use std::sync::Arc;

/// An open Transform Symmetry: the framework session, and what ties it to the document and tool it began on.
#[derive(Clone, Debug)]
pub struct Transform {
    session: SymmetryTransform,
    document: usize,
    tool: Tool,
    source: Arc<Document>,
}

impl PartialEq for Transform {
    fn eq(&self, other: &Self) -> bool {
        self.session.original() == other.session.original()
            && self.session.preview() == other.session.preview()
            && self.document == other.document
            && self.tool == other.tool
            && Arc::ptr_eq(&self.source, &other.source)
    }
}

impl Serialize for Transform {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("Transform", 4)?;
        s.serialize_field("original", &from_framework(self.session.original()))?;
        s.serialize_field("preview", &from_framework(self.session.preview()))?;
        s.serialize_field("document", &self.document)?;
        s.serialize_field("tool", &self.tool)?;
        s.end()
    }
}

fn mode_to_framework(mode: SymmetryMode) -> FwMode {
    match mode {
        SymmetryMode::Vertical => FwMode::Vertical,
        SymmetryMode::Horizontal => FwMode::Horizontal,
        SymmetryMode::Dual => FwMode::Dual,
        SymmetryMode::Diagonal => FwMode::Diagonal,
        SymmetryMode::Radial => FwMode::Radial,
        SymmetryMode::Mandala => FwMode::Mandala,
    }
}

fn mode_from_framework(mode: FwMode) -> Option<SymmetryMode> {
    match mode {
        FwMode::Vertical => Some(SymmetryMode::Vertical),
        FwMode::Horizontal => Some(SymmetryMode::Horizontal),
        FwMode::Dual => Some(SymmetryMode::Dual),
        FwMode::Diagonal => Some(SymmetryMode::Diagonal),
        FwMode::Radial => Some(SymmetryMode::Radial),
        FwMode::Mandala => Some(SymmetryMode::Mandala),
        _ => None,
    }
}

fn to_framework(p: PresetSymmetry) -> Option<Symmetry> {
    // The framework limits its spoke rendering to the old dialog ranges. Handles
    // only use the first spoke and preserve the count through moves and turns.
    let mut axis = Symmetry::new(mode_to_framework(p.mode), Point::new(p.center[0], p.center[1]), p.rotation)?;
    if p.has_axes() {
        axis.count = p.axes;
    }
    Some(axis)
}

fn from_framework(s: Symmetry) -> Option<PresetSymmetry> {
    PresetSymmetry::new(mode_from_framework(s.mode)?, [s.center.x, s.center.y], s.rotation)?.with_ruler_axes(s.count)
}

/// `paint.setSymmetry` params that recreate `p` exactly, with Radial's and Mandala's segment count.
fn params(p: PresetSymmetry) -> serde_json::Value {
    let mut v = json!({"mode": p.mode.id(), "center": p.center, "rotation": p.rotation});
    if p.has_axes() {
        v["axes"] = json!(p.axes);
    }
    v
}

fn preset(app: &PhotocraftApp) -> Option<PresetSymmetry> {
    // The centre/rotation handles write a single preset. Groups use the named transform box.
    match app.session.active()?.symmetry.as_ref()? {
        PaintingSymmetry::Preset(p, _) => Some(*p),
        _ => None,
    }
}

pub(crate) fn supports_symmetry(tool: Tool) -> bool {
    matches!(tool, Tool::Brush | Tool::Pencil | Tool::Eraser)
}

pub(crate) fn shows_guides(app: &PhotocraftApp) -> bool {
    supports_symmetry(app.ui.tool) || app.ui.tool == Tool::OutlineFill || app.ui.tool == Tool::Lasso && app.ui.tool_options.lasso_fill_on_release
}

/// Whether symmetry owns this path's visibility, including while its guides are hidden.
pub(crate) fn has_ruler_guide(app: &PhotocraftApp, path: &photocraft_doc::NamedPath) -> bool {
    let Some(st) = app.session.active() else { return false };
    // The ruler panel shares the Paths selection. It may still point to an
    // inactive or out-of-scope ruler, which must not leak a second raw path.
    if path.symmetry.as_ref().is_some_and(|s| s.ruler.is_some()) {
        return shows_guides(app) || layer_preview::active(app);
    }
    shows_guides(app)
        && st.symmetry.as_ref().is_some_and(|sym| sym.bound_path().is_some())
        && photocraft_engine::symmetry_cmds::is_symmetry_of(st.symmetry.as_ref(), path)
}

/// A Paths panel selection chooses an individual ruler only when it belongs to the active group.
pub(crate) fn selected_ruler(app: &PhotocraftApp) -> Option<&str> {
    let selected = app.ui.selected_path.as_deref()?;
    let PaintingSymmetry::Rulers(rulers) = app.session.active()?.symmetry.as_ref()? else { return None };
    rulers.iter().any(|r| r.name == selected).then_some(selected)
}

/// The Rulers panel can switch to a brush, but must not interrupt an in-progress canvas edit.
pub(crate) fn can_edit(app: &PhotocraftApp) -> bool {
    !crate::canvas::tools::in_gesture(app)
        && app.ui.transform.is_none()
        && app.ui.text_edit.is_none()
        && !app.dialog_open()
        && app.distort.puppet.is_none()
        && app.distort.perspective.is_none()
        && crate::jobs_ui::job_in_view(app).is_none()
}

/// The Paths menu may target a different ruler from the current selection.
pub(crate) fn can_transform_path(app: &PhotocraftApp, target: Option<&str>) -> bool {
    shows_guides(app)
        && can_edit(app)
        && app.session.active().is_some_and(|st| {
            st.symmetry.is_some()
                && !target
                    .and_then(|name| st.doc.paths.iter().find(|p| p.name == name))
                    .and_then(|p| p.symmetry.as_ref()?.ruler.as_ref())
                    .is_some_and(|r| r.locked)
        })
}

/// Transform Symmetry edits the selected ruler or the first active one.
pub fn can_transform(app: &PhotocraftApp) -> bool {
    let target = selected_ruler(app).or_else(|| app.session.active()?.symmetry.as_ref()?.bound_path());
    can_transform_path(app, target)
}

/// The reference application's alert on the first stroke of a tool that paints without symmetry (#17385).
pub(crate) const UNSUPPORTED_TOOL_ALERT: &str = "Symmetry and Pattern Preview are not supported with this tool. The symmetry path is hidden with unsupported tools. Pattern Preview mode does not perform wrap-around with unsupported tools.";
/// Where that alert's "Don't show again" is kept, with the app's other dialog preferences.
pub(crate) const UNSUPPORTED_TOOL_PREF: &str = "symmetry.unsupportedTool";

/// Whether a stroke of `tool` warns that symmetry is not applied. Only the Mixer Brush was measured; the other tools
/// that paint without symmetry stay silent.
fn warns_unsupported(tool: Tool) -> bool {
    tool == Tool::MixerBrush
}

/// The first stroke press of a tool that cannot paint with the active symmetry, once per session: opens
/// [`UNSUPPORTED_TOOL_ALERT`] with OK and "Don't show again". The press still paints, without symmetry, as before the
/// alert: whether the reference's first stroke paints was not measured (#21614). Later presses, or a box ticked before,
/// paint without symmetry and say nothing. An Alt press that loads the Mixer Brush is not a stroke. Reset All Warning
/// Dialogs after a ticked box brings it back in the same session.
pub(crate) fn unsupported_tool_alert(app: &mut PhotocraftApp, tool: Tool, mods: craft::keymap::Mods) {
    if !warns_unsupported(tool)
        || crate::canvas::cursor_policy::alt_loads_mixer(tool, mods)
        || (app.ui.symmetry_unsupported_warned && !crate::dialogs::alerts::restored(app, UNSUPPORTED_TOOL_PREF))
        || app.session.active().is_none_or(|st| st.symmetry.is_none())
    {
        return;
    }
    app.ui.symmetry_unsupported_warned = true;
    crate::dialogs::alerts::alert_once(app, tl!(UNSUPPORTED_TOOL_ALERT), UNSUPPORTED_TOOL_PREF);
}

/// Opens Transform Symmetry: the Free Transform box over the active document's symmetry, with the
/// transform options bar; OK commits it as one Transform Path state (#17381).
pub fn begin(app: &mut PhotocraftApp) -> Result<(), String> {
    if !can_transform(app) {
        return Err("no painting symmetry available to transform".into());
    }
    crate::transform_tool::begin_symmetry(app)?;
    // The box now owns Enter. A context menu restores focus to its opener,
    // so leaving the Layers list focused would also open Layer Style.
    app.ctx().memory_mut(|memory| {
        if let Some(opener) = memory.focused() {
            memory.surrender_focus(opener);
        }
    });
    Ok(())
}

/// Whether the open Free Transform box is Transform Symmetry's.
pub fn in_box(app: &PhotocraftApp) -> bool {
    app.ui.transform.as_ref().and_then(|t| t.path.as_ref()).is_some_and(|p| p.get("symmetry").is_some())
}

/// Opens the centre and rotation handles on the active document's straight symmetry, without the box.
pub fn begin_handles(app: &mut PhotocraftApp) -> Result<(), String> {
    if !can_transform(app) || preset(app).is_none() {
        return Err("no preset symmetry available to transform".into());
    }
    let original = preset(app).and_then(to_framework).ok_or("no preset symmetry")?;
    let document = app.session.active_index().ok_or("no document")?;
    let source = app.session.active().ok_or("no document")?.doc.clone();
    app.ui.symmetry_transform = Some(Transform { session: SymmetryTransform::begin(original), document, tool: app.ui.tool, source });
    Ok(())
}

/// Whether the document or its symmetry changed under the open handles (an Image Size, a stroke,
/// an Undo): their centre and turn were taken before it and would put an old symmetry back.
fn outdated(app: &PhotocraftApp, t: &Transform) -> bool {
    preset(app) != from_framework(t.session.original()) || app.session.active().is_none_or(|s| !Arc::ptr_eq(&s.doc, &t.source))
}

fn handle_map(t: &Transform, p: PresetSymmetry) -> Option<photocraft_geom::Affine> {
    use photocraft_geom::Affine;
    let before = t.session.original();
    (before != t.session.preview()).then(|| {
        Affine::translate(-before.center.x, -before.center.y)
            .then(&Affine::rotate((p.rotation - before.rotation).to_radians()))
            .then(&Affine::translate(p.center[0], p.center[1]))
    })
}

/// A field scrub previews a document revision, never the next document or edit.
#[derive(Clone)]
struct SegmentPreview {
    revision: u64,
    name: String,
    axes: u8,
}

fn preview_id(st: &photocraft_engine::DocState) -> egui::Id {
    egui::Id::unique(("ruler-segment-count", st.doc.id.0))
}

pub(crate) fn preview_segments(ctx: &egui::Context, st: &photocraft_engine::DocState, name: &str, axes: Option<u8>) {
    ctx.data_mut(|d| match axes {
        Some(axes) => {
            d.insert_temp(preview_id(st), SegmentPreview { revision: st.revision, name: name.to_owned(), axes });
        }
        None => d.remove::<SegmentPreview>(preview_id(st)),
    });
    ctx.request_repaint();
}

fn scrub(app: &PhotocraftApp, st: &photocraft_engine::DocState) -> Option<SegmentPreview> {
    let pending = app.ctx().data(|d| d.get_temp::<SegmentPreview>(preview_id(st)))?;
    if pending.revision == st.revision && app.ctx().input(|i| i.focused && i.pointer.primary_down()) {
        Some(pending)
    } else {
        app.ctx().data_mut(|d| d.remove::<SegmentPreview>(preview_id(st)));
        None
    }
}

/// Read the pending movement from either ruler control, without committing the session.
pub(crate) fn pending_ruler(app: &PhotocraftApp, idx: usize) -> Option<(String, serde_json::Value)> {
    if app.session.active_index() != Some(idx) {
        return None;
    }
    if let Some(pending) = scrub(app, app.session.active()?) {
        return Some((pending.name, json!({"axes":pending.axes})));
    }
    let bound = || app.session.active()?.symmetry.as_ref()?.bound_path();
    if let Some(t) = &app.ui.symmetry_transform {
        if t.document != idx || outdated(app, t) {
            return None;
        }
        let map = handle_map(t, from_framework(t.session.preview())?)?;
        return Some((bound()?.to_owned(), json!({"matrix":map.m})));
    }
    let t = app.ui.transform.as_ref()?;
    if !in_box(app) || t.untouched() || t.session.warp().is_some() {
        return None;
    }
    let name = t.path.as_ref()?.get("ruler").and_then(serde_json::Value::as_str).or_else(bound)?;
    Some((name.to_owned(), json!({"rect":t.rect_array(),"quad":t.quad_array()})))
}

/// Stores the previewed symmetry as one command and closes the session. Handles the document or its
/// symmetry changed under close without storing anything.
pub fn commit(app: &mut PhotocraftApp) {
    if let Some(t) = app.ui.symmetry_transform.take()
        && !outdated(app, &t)
        && let Some(p) = from_framework(t.session.preview())
    {
        if let Some(name) = app.session.active().and_then(|st| st.symmetry.as_ref()?.bound_path()) {
            // A saved axis must move in place so its layer, links and undo step stay with it.
            let Some(map) = handle_map(&t, p) else { return };
            let params = json!({"ruler": name, "matrix": map.m});
            let _ = app.run("paint.transformSymmetry", params);
        } else {
            let _ = app.run("paint.setSymmetry", params(p));
        }
    }
}

/// Drops the session; the stored symmetry stays as it was.
pub fn cancel(app: &mut PhotocraftApp) {
    app.ui.symmetry_transform = None;
}

/// Whether Transform Symmetry is open (the options bar shows its commit and cancel buttons).
pub fn is_open(app: &PhotocraftApp) -> bool {
    app.ui.symmetry_transform.is_some()
}

/// The options bar's members while the transform is open, before the bar's commit and cancel buttons.
pub fn bar_members(ui: &mut egui::Ui) {
    let words = Env::of(ui).words::<SymmetryWords>();
    Text::new(words.transform.clone()).shade(Shade::Muted).show(ui);
    Divider::vertical().show(ui);
}

fn valid(app: &PhotocraftApp, t: &Transform) -> bool {
    app.session.active_index() == Some(t.document)
        && app.ui.tool == t.tool
        && can_transform(app)
        && preset(app) == from_framework(t.session.original())
        && app.session.active().is_some_and(|s| Arc::ptr_eq(&s.doc, &t.source))
}

/// What the painting symmetry button and its menu show: the current symmetry, the paths it can follow (for the
/// button's description), whether a path is targeted in the Paths panel, whether the axis is hidden and which commands
/// are open.
#[derive(Clone, Debug, PartialEq, craft::ui::contract::MemoProps)]
pub(crate) struct MenuInput {
    current: SymmetryChoice,
    rows: Vec<SymmetryPathRow>,
    targeted: bool,
    last_used: bool,
    hidden: bool,
    can_transform: bool,
    can_set: bool,
}

/// The symmetry menu's input as the app holds it now.
pub(crate) fn menu_input(app: &PhotocraftApp, ui: &egui::Ui) -> MenuInput {
    let words = Env::of(ui).words::<SymmetryWords>();
    let current = match app.session.active().and_then(|s| s.symmetry.as_ref()) {
        None => SymmetryChoice::Off,
        // With selection marks off the framework uses this solely for the button description.
        Some(PaintingSymmetry::Rulers(rulers)) => SymmetryChoice::Path(rulers.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ")),
        Some(s) => match (s.preset(), s.path_source()) {
            (Some(p), _) => SymmetryChoice::Mode(mode_to_framework(p.mode)),
            (None, Some(key)) => SymmetryChoice::Path(key.to_owned()),
            (None, None) => SymmetryChoice::Off,
        },
    };
    let rows: Vec<SymmetryPathRow> = app
        .session
        .active()
        .map(|st| {
            crate::vector_ui::path_rows(&st.doc, st.active_layer)
                .into_iter()
                .map(|row| match row.kind {
                    crate::vector_ui::PathRow::Saved => SymmetryPathRow::new(row.name.clone(), row.name),
                    crate::vector_ui::PathRow::Work => SymmetryPathRow::new("work", words.work_path.as_str().to_owned()),
                    crate::vector_ui::PathRow::Layer => SymmetryPathRow::new("layer", row.name),
                })
                .collect()
        })
        .unwrap_or_default();
    let targeted = targeted_path(app).is_some_and(|key| rows.iter().any(|row| row.key == key));
    MenuInput {
        current,
        rows,
        targeted,
        last_used: crate::menus::is_enabled(app, "paint.symmetryLastUsed"),
        hidden: axis_hidden(app),
        can_transform: can_transform(app),
        can_set: crate::menus::is_enabled(app, "paint.setSymmetry"),
    }
}

/// The path targeted in the Paths panel, keyed as `paint.symmetryFromPath` names it ("work", "layer" or a saved
/// path's name): what Selected Path makes the symmetry.
fn targeted_path(app: &PhotocraftApp) -> Option<&str> {
    app.ui.selected_path.as_deref()
}

/// Whether the canvas leaves the active document's symmetry axis out (Hide Symmetry).
fn axis_hidden(app: &PhotocraftApp) -> bool {
    app.session.active().is_some_and(|st| st.symmetry_hidden)
}

/// The painting symmetry button and its menu over `input`, shown in the options bar of the painting tools. Returns
/// what the menu picked; [`pick`] runs it.
pub(crate) fn show_menu(input: &MenuInput, ui: &mut egui::Ui) -> Option<SymmetryCommand> {
    let words = Env::of(ui).words::<SymmetryWords>();
    // The reference layout: no marks, Last Used after Off, one Selected Path entry in place of a row per path, Hide
    // Symmetry last (#17378, #17379, #17380).
    SymmetryMenu::new(words.group.clone(), &input.current)
        .paths(&input.rows)
        .selection_marks(false)
        .last_used(input.last_used)
        .selected_path(input.targeted)
        .hidden(input.hidden)
        .can_transform(input.can_transform)
        .can_set(input.can_set)
        .show(ui)
        .command
}

/// Runs what the menu picked. The one place a symmetry command is mapped to the app's commands.
pub(crate) fn pick(app: &mut PhotocraftApp, ctx: &egui::Context, command: SymmetryCommand) {
    // A box still over the symmetry being replaced frames what is no longer there.
    let placing = in_box(app);
    if placing && command != SymmetryCommand::Transform {
        crate::transform_tool::cancel(app);
    }
    let result = match command {
        SymmetryCommand::Off => {
            let selected = selected_ruler(app).is_some();
            let result = app.run("paint.symmetryDisable", json!({}));
            if selected && result.is_ok() {
                app.ui.selected_path = None;
            }
            result
        }
        // A chosen type is placed as a New Symmetry Path state and opens in the transform box at once; Enter and
        // Escape both leave it where it was placed (#17381).
        SymmetryCommand::Mode(m) => match mode_from_framework(m) {
            Some(mode) => {
                // A type change during initial placement replaces that single preset. Once
                // placed, keep the existing axes, including the owner's enclosing folders.
                let owner = app.session.active().and_then(|st| st.active_layer);
                let add = app.session.active().is_some_and(|st| {
                    matches!(st.symmetry, Some(PaintingSymmetry::Rulers(_))) || (!placing && photocraft_engine::symmetry_cmds::can_extend_rulers(st))
                });
                choose_ruler(app, mode, owner, add, false)
            }
            None => return,
        },
        SymmetryCommand::FromPath(key) => app.run("paint.symmetryFromPath", json!({"name": key})),
        SymmetryCommand::SelectedPath => match targeted_path(app).map(str::to_owned) {
            Some(key) => app.run("paint.symmetryFromPath", json!({"name": key})),
            None => Err("no path is targeted in the Paths panel".into()),
        },
        SymmetryCommand::LastUsed => app.run("paint.symmetryLastUsed", json!({})),
        SymmetryCommand::ToggleHidden => app.run("paint.symmetryHide", json!({})),
        SymmetryCommand::Transform => crate::menus::invoke(app, ctx, "ui.symmetryTransform", json!({})),
        _ => return,
    };
    if let Err(e) = result {
        app.ui.status = e;
    }
}

/// The butterfly, Layers and Rulers all target the newly created axis.
/// An explicit document ruler has no owner and never inherits a folder axis.
pub(crate) fn place_ruler(app: &mut PhotocraftApp, mode: &str, owner: Option<LayerId>, add: bool) -> Result<serde_json::Value, String> {
    let mode = SymmetryMode::from_id(mode).ok_or_else(|| tl!("Choose a ruler type.").to_owned())?;
    choose_ruler(app, mode, owner, add, true)
}

fn choose_ruler(app: &mut PhotocraftApp, mode: SymmetryMode, owner: Option<LayerId>, add: bool, extended: bool) -> Result<serde_json::Value, String> {
    let parent = if owner.is_some() { "auto" } else { "independent" };
    let params = json!({"mode":mode.id(),"owner":owner.map(|id| id.0),"parent":parent,"add":add});
    let range = if extended { mode.ruler_axes_range() } else { mode.axes_range() };
    if let Some(range) = range {
        open_segments(app, mode, range, params);
        Ok(serde_json::Value::Null)
    } else {
        place(app, params)
    }
}

/// Places a chosen type (`paint.setSymmetry` params without `history`) as a New Symmetry Path state and opens it in
/// the transform box.
fn place(app: &mut PhotocraftApp, mut params: serde_json::Value) -> Result<serde_json::Value, String> {
    params["history"] = json!(true);
    let select_ruler = params.get("owner").is_some();
    app.run("paint.setSymmetry", params).and_then(|v| {
        if select_ruler {
            app.ui.selected_path = v["path"].as_str().map(str::to_owned);
        }
        if can_transform(app) {
            begin(app)?;
        }
        Ok(v)
    })
}

/// The Radial Symmetry dialog's key.
pub(crate) const RADIAL_DIALOG: &str = "paint.symmetryRadial";
/// The Mandala Symmetry dialog's key.
pub(crate) const MANDALA_DIALOG: &str = "paint.symmetryMandala";
/// The Segment Count row's key.
const SEGMENTS: &str = "segments";

/// Whether the hosted dialog with `key` is the Radial or Mandala Symmetry dialog.
pub(crate) fn owns_segments(key: &str) -> bool {
    matches!(key, RADIAL_DIALOG | MANDALA_DIALOG)
}

/// The butterfly retains the standard preset ranges. Explicit ruler creation
/// in Layers and Rulers offers the full document range.
fn open_segments(app: &mut PhotocraftApp, mode: SymmetryMode, range: std::ops::RangeInclusive<u8>, params: serde_json::Value) -> DialogId {
    let (key, title) = match mode {
        SymmetryMode::Radial => (RADIAL_DIALOG, tl!("Radial Symmetry")),
        _ => (MANDALA_DIALOG, tl!("Mandala Symmetry")),
    };
    let (low, high, default) = (f64::from(*range.start()), f64::from(*range.end()), f64::from(mode.default_axes()));
    let captured = json!({"document":app.session.active().map(|st| st.doc.id.0),"params":params});
    crate::dialogs::params::open_param_unsaved(app, key, DialogFields::new(), captured, move |fields: &mut DialogFields| {
        let row = Param::new(SEGMENTS, tl!("Segment Count:"), ParamKind::range(low, high, default, SliderScale::Linear))
            .decimals(0)
            .opens_with(default)
            .tooltip(tl!("Use the Rulers panel to edit up to 32 segments."));
        ParamDialog::command(key, title, vec![row]).values(Bind::bound(fields)).layout(ParamLayout::Stacked)
    })
}

/// OK in a Segment Count dialog: places the dialog's mode with the count, as a chosen straight type is placed; an
/// engine refusal goes to the status line.
pub(crate) fn run_segments(app: &mut PhotocraftApp, _ctx: &egui::Context, result: ParamResult) {
    let mut captured = crate::dialogs::params::captured(app, &result.key);
    let outcome = if captured["document"].as_u64().is_some_and(|id| app.session.active().is_some_and(|st| st.doc.id.0 == id)) {
        let mut params = captured["params"].take();
        params["axes"] = json!(result.fields.int(SEGMENTS));
        place(app, params)
    } else {
        Err(tl!("Return to the original document to add this ruler.").to_owned())
    };
    crate::dialogs::alerts::report(app, outcome);
}

mod layer_preview;

/// The guides and, in a session, the handles, inside the canvas body at `at`. A session whose window lost focus is
/// dropped; a second pass in the frame repeats that and applies only its own input.
pub fn canvas_controls(ui: &mut egui::Ui, app: &mut PhotocraftApp, at: egui::Rect, view: &craft::behavior::CanvasView) {
    if !ui.ctx().input(|i| i.focused) {
        cancel(app);
    }
    let words = Env::of(ui).words::<SymmetryWords>();
    let Some(st) = app.session.active() else {
        return;
    };
    let page = Size::new(f64::from(st.doc.size.width), f64::from(st.doc.size.height));
    if app.ui.symmetry_transform.as_ref().is_some_and(|t| app.session.active_index() == Some(t.document) && outdated(app, t)) {
        cancel(app);
    }
    let session = app.ui.symmetry_transform.as_ref().filter(|t| app.session.active_index() == Some(t.document)).map(|t| t.session.preview());
    if let Some(mut preview) = session {
        // An open session shows its axis and handles even while Hide Symmetry is on: the overlay draws the handles the
        // drag moves. Once it ends, the hidden axis stays hidden.
        if preview.mode.count_range().is_some() {
            let mut lines = guide_paths(preview, page, view);
            let side = view.doc_len(Env::of(ui).tokens.tokens().size.handle.md);
            lines.push(Rect::from_center_size(preview.center, Size::new(side, side)).to_path(0.0));
            lines.push(Circle::new(preview.rotation_handle(page, 0.35), side * 0.5).to_path(0.01));
            SelectionOutline::solid(words.group.clone(), &lines).show_at(ui, at);
        } else {
            SymmetryOverlay::new(words.group.clone(), &preview, page).editing(true).show_at(ui, at);
        }
        let out = SymmetryHandles::new(words.center.clone(), Bind::bound(&mut preview), page).session().show_at(ui, at);
        if let Some(t) = &mut app.ui.symmetry_transform {
            for event in out.edit.events.iter() {
                t.session.apply(event);
            }
        }
        if out.apply {
            commit(app);
        } else if out.discard {
            cancel(app);
        }
    } else if let Some(guides) = shown_guides(app) {
        let mut reflections = Vec::new();
        for (name, guide) in guides {
            if guide.reflected {
                reflections.extend(guide_paths(guide.axis, page, view));
                continue;
            }
            let label = name.map_or_else(|| words.group.clone(), |name| format!("{} – {name}", words.group.as_str()).into());
            if guide.axis.mode.count_range().is_some() {
                let lines = guide_paths(guide.axis, page, view);
                SelectionOutline::solid(label, &lines).show_at(ui, at);
            } else {
                SymmetryOverlay::new(label, &guide.axis, page).show_at(ui, at);
            }
        }
        if !reflections.is_empty() {
            craft::ui::canvas_controls::SelectionOutline::dashed(tl!("Reflected ruler guides"), &reflections).show_at(ui, at);
        }
    }
}

/// Show radial rays and both halves of every Mandala mirror. The engine's
/// segments include every sector boundary, even above the preset dialog range.
/// Clip before generating screen-space dashes, including at extreme zoom.
fn guide_paths(axis: Symmetry, page: Size, view: &craft::behavior::CanvasView) -> Vec<BezPath> {
    use craft::behavior::geometry::geom::clip_segment;
    let Some(p) = from_framework(axis) else { return Vec::new() };
    p.segments([page.width, page.height])
        .into_iter()
        .filter_map(|[[x, y], [u, v]]| {
            let (a, b) = clip_segment(Point::new(x, y), Point::new(u, v), view.visible())?;
            Some(Line::new(a, b).to_path(0.0))
        })
        .collect()
}

pub(crate) struct ShownGuide {
    axis: Symmetry,
    reflected: bool,
}

/// The box draws its own moving guide. Keep the other rulers visible unless Hide Symmetry is on.
pub(crate) fn shown_guides(app: &PhotocraftApp) -> Option<impl Iterator<Item = (Option<String>, ShownGuide)>> {
    if !(shows_guides(app) || layer_preview::active(app)) || axis_hidden(app) {
        return None;
    }
    let st = app.session.active()?;
    let editing = app.ui.transform.as_ref().and_then(|t| t.path.as_ref()).and_then(|p| p.get("ruler")).and_then(serde_json::Value::as_str);
    let guides = match st.symmetry.as_ref()? {
        PaintingSymmetry::Path(_) => return None,
        PaintingSymmetry::Preset(_, _) if in_box(app) => return None,
        PaintingSymmetry::Preset(p, None) => {
            vec![(None, ShownGuide { axis: to_framework(*p)?, reflected: false })]
        }
        _ => {
            let moving = editing
                .zip(app.ui.transform.as_ref())
                .and_then(|(name, t)| photocraft_engine::symmetry_cmds::preview_ruler_edit(st, name, t.rect_array(), t.quad_array()))
                .or_else(|| {
                    scrub(app, st).map(|pending| {
                        photocraft_engine::symmetry_cmds::ruler_guides_with(st, st.active_layer, |name, p| {
                            if name == pending.name { p.with_ruler_axes(pending.axes).unwrap_or(p) } else { p }
                        })
                    })
                });
            moving
                .unwrap_or_else(|| layer_preview::guides(app, st))
                .into_iter()
                .filter(|r| r.reflected || Some(r.name.as_str()) != editing)
                .filter_map(|r| Some((Some(r.name), ShownGuide { axis: to_framework(r.preset)?, reflected: r.reflected })))
                .collect()
        }
    };
    Some(guides.into_iter())
}

/// The canvas tool over a session taken out of the app for the pass, while it belongs to the active document. The
/// canvas runs it ahead of the painting tool, so a press away from the handles never paints. The tool borrows the
/// session only, so the pass can take the app.
pub fn session_tool<'a>(app: &PhotocraftApp, t: &'a Transform) -> Option<SymmetryTool<'a>> {
    (app.session.active_index() == Some(t.document)).then(|| SymmetryTool::new(&t.session, valid(app, t)))
}

/// Applies what the session's tool reported: `Apply` stores the symmetry, `Discard` drops the session.
pub fn finish_tool(app: &mut PhotocraftApp, events: Vec<SymmetryEvent>) {
    for event in events {
        match event {
            SymmetryEvent::Apply(_) => commit(app),
            _ => cancel(app),
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "symmetry_segment_dialog_tests.rs"]
mod segment_dialog_tests;

#[cfg(test)]
#[path = "symmetry_transform_box_tests.rs"]
mod transform_box_tests;

#[cfg(test)]
#[path = "symmetry_menu_layout_tests.rs"]
mod menu_layout_tests;

#[cfg(test)]
#[path = "symmetry_hide_tests.rs"]
mod hide_tests;
