//! The dockable Rulers panel. A symmetry ruler's saved path is the shared
//! selection in this panel, Layers and Paths, including its transform handles.
use craft::behavior::{IconId, Value as Choice};
use craft::ui::buttons::{Button, IconButton, SplitButton};
use craft::ui::choice::{Checkbox, Segmented};
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::Text;
use craft::ui::form::Field;
use craft::ui::layout_components::Row;
use craft::ui::pickers::Select;
use craft::ui::runtime::env::with_env;
use craft::ui::sections::Section;
use craft::ui::text::{NumberField, TextField};
use photocraft_doc::{Document, LayerContent, LayerId, NamedPath, RulerParent, RulerScope, RulerSettings};
use photocraft_engine::symmetry_cmds::{RulerBranch, RulerOptions, RulerSuspend, can_extend_rulers, is_symmetry_of, ruler_parent};
use photocraft_paint::symmetry::{MAX_COORDINATE, MAX_PLACEMENTS, PresetSymmetry, SymmetryMode};
use serde_json::{Value, json};

use crate::{PhotocraftApp, symmetry_ui};

mod drawing;
mod indicators;
mod live;
mod perspective;
mod tree;
pub(super) use indicators::Indicators;
#[cfg(test)]
mod tests;

use photocraft_doc::live_symmetry::is_ruler;

fn settings(path: &NamedPath) -> RulerSettings {
    path.symmetry.as_ref().and_then(|s| s.ruler.clone()).unwrap_or_else(|| RulerSettings { parent: RulerParent::Independent, ..Default::default() })
}

enum Action {
    Add(&'static str),
    AddDocument(&'static str),
    Select(String),
    Transform(String),
    Configure(String, Value),
    Options(Value),
    Live(Value),
    Expand(Value),
    Remove(String),
}

fn select_paint_tool(app: &mut PhotocraftApp) -> Result<(), String> {
    if !symmetry_ui::shows_guides(app) {
        let ctx = app.ctx().clone();
        crate::menus::invoke(app, &ctx, "tools.select.brush", json!({}))?;
    }
    Ok(())
}

pub(super) fn can_edit(app: &PhotocraftApp) -> bool {
    symmetry_ui::can_edit(app) && app.ui.symmetry_transform.is_none()
}

pub(super) fn can_add(app: &PhotocraftApp) -> bool {
    can_edit(app) && app.session.active().is_some_and(|st| st.symmetry.is_none() || can_extend_rulers(st))
}

/// Both Layers menus use the actual row as the owner, even if another row was active.
pub(crate) fn add_for_layer(app: &mut PhotocraftApp, layer: LayerId, mode: &'static str) -> Result<(), String> {
    if !can_add(app) {
        return Err(tl!("Finish the current edit or disable the current symmetry before adding a ruler.").to_owned());
    }
    if app.session.active().and_then(|st| st.active_layer) != Some(layer) {
        app.run("layer.select", json!({"layer":layer.0,"mode":"replace"}))?;
    }
    apply(app, Action::Add(mode))?;
    set_drawing_tab(app, false);
    Ok(())
}

fn start_transform(app: &mut PhotocraftApp, name: String) -> Result<(), String> {
    select_paint_tool(app)?;
    app.ui.selected_path = Some(name);
    symmetry_ui::begin(app)
}

fn apply(app: &mut PhotocraftApp, action: Action) -> Result<(), String> {
    match action {
        Action::Add(mode) | Action::AddDocument(mode) => {
            let st = app.session.active().ok_or_else(|| tl!("No document").to_owned())?;
            let owner = if matches!(action, Action::AddDocument(_)) { None } else { st.active_layer };
            let add = st.symmetry.is_some();
            select_paint_tool(app)?;
            symmetry_ui::place_ruler(app, mode, owner, add)?;
        }
        Action::Select(name) => app.ui.selected_path = Some(name),
        Action::Transform(name) => start_transform(app, name)?,
        Action::Configure(name, mut params) => {
            params["ruler"] = json!(name);
            let saved = app.run("paint.configureRuler", params)?;
            app.ui.selected_path = Some(saved["ruler"].as_str().unwrap_or(&name).to_owned());
        }
        Action::Options(params) => {
            app.run("paint.rulerOptions", params)?;
        }
        Action::Live(params) => {
            app.run("layer.liveSymmetry", params)?;
        }
        Action::Expand(params) => {
            app.run("layer.expandSymmetry", params)?;
        }
        Action::Remove(name) => {
            app.run("path.delete", json!({"name":name}))?;
            app.ui.selected_path = None;
        }
    }
    Ok(())
}

fn report(app: &mut PhotocraftApp, result: Result<(), String>) {
    if let Err(error) = result {
        app.ui.status = error;
        app.ui.status_error = true;
    }
}

/// Pick an existing owner separately from scope. Attaching to a different
/// owner initially takes its natural scope (folder tree or just the layer).
fn attachment(ui: &mut egui::Ui, doc: &Document, rule: &RulerSettings, patch: &mut Value) {
    let mut owners = vec![Entry::new(None, tl!("Unattached"))];
    owners.extend(doc.walk().into_iter().map(|(_, depth, layer)| {
        let icon = if matches!(layer.content, LayerContent::Group(_)) { "folder" } else { "layers" };
        Entry::new(Some(layer.id), format!("{}{}", "  ".repeat(depth.min(10)), layer.name)).icon(IconId::new(icon))
    }));
    if let Some(owner) = picker(ui, tl!("Owner"), rule.owner, &owners) {
        patch["owner"] = json!(owner.map(|id| id.0));
    }
    let mut scopes = vec![Entry::new(RulerScope::Document, tl!("Entire document"))];
    if let Some(owner) = rule.owner.and_then(|id| doc.layer(id)) {
        if matches!(owner.content, LayerContent::Group(_)) {
            scopes.push(Entry::new(RulerScope::Folder, tl!("Folder and contents")));
        } else {
            scopes.push(Entry::new(RulerScope::Layer, tl!("Owner only")));
        }
    }
    if let Some(scope) = picker(ui, tl!("Scope"), rule.scope, &scopes) {
        patch["scope"] = json!(scope);
    }
}

fn picker<T: Choice>(ui: &mut egui::Ui, label: &'static str, current: T, entries: &[Entry<T>]) -> Option<T> {
    Field::new(label)
        .show(ui, |ui, _| {
            let select = Select::new(label, Bind::given(current.clone()), entries);
            let select = if entries.len() > 10 { select.searchable() } else { select };
            select.enabled(entries.len() > 1).show(ui).events.committed().cloned()
        })
        .inner
        .flatten()
}

/// Route Space to the focused button before the layer list or the temporary
/// Hand tool can take the key. Nested controls share the list's egui focus id.
pub(crate) fn ruler_key(app: &mut PhotocraftApp, ctx: &egui::Context, raw: &mut egui::RawInput) {
    let Some(at) = raw
        .events
        .iter()
        .position(|event| matches!(event, egui::Event::Key { key: egui::Key::Space, pressed: true, repeat: false, modifiers, .. } if modifiers.is_none()))
    else {
        return;
    };
    if app.dialog_open() || ctx.text_edit_focused() || craft::ui::runtime::focus::keyboard_in_menu(ctx) {
        return;
    }
    let Some(st) = app.session.active() else { return };
    let node = craft::ui::runtime::access::focused_node(ctx);
    let focused = |id| Some(id) == node || craft::ui::runtime::focus::is_focused(ctx, id);
    type Buttons = (photocraft_doc::DocId, Vec<(egui::Id, LayerId)>);
    if crate::panel_docking::is_front(app, "layers")
        && let Some((doc, buttons)) = ctx.data(|d| d.get_temp::<Buttons>(egui::Id::new("layer-ruler-buttons")))
        && st.doc.id == doc
        && let Some((_, id)) = buttons.into_iter().find(|(button, _)| focused(*button))
        && st.doc.layer(id).is_some()
    {
        raw.events.remove(at);
        Indicators::clicked(app, id, false);
        return;
    }
    type LiveButton = (photocraft_doc::DocId, LayerId, egui::Id);
    if crate::panel_docking::is_front(app, "symmetryRulers")
        && let Some((doc, id, button)) = ctx.data(|d| d.get_temp::<LiveButton>(egui::Id::new("live-symmetry-toggle")))
        && focused(button)
        && doc == st.doc.id
        && Some(id) == st.active_layer
        && let Some(layer) = st.doc.layer(id)
        && photocraft_doc::live_symmetry::supported(layer)
        && can_edit(app)
        && panel_key(app).0 == 0
    {
        let params = json!({"layer":id.0,"enabled":layer.live_symmetry.is_none()});
        raw.events.remove(at);
        let result = apply(app, Action::Live(params));
        report(app, result);
    }
}

fn toggle(ui: &mut egui::Ui, label: &'static str, value: bool, key: &str, patch: &mut Value) {
    if let Some(on) = Checkbox::new(Bind::given(value)).label(label).show(ui).events.committed() {
        patch[key] = json!(on);
    }
}

fn parent_value(parent: &RulerParent) -> Value {
    match parent {
        RulerParent::Explicit(name) => json!({"parent":"explicit","parentRuler":name}),
        _ => json!({"parent":parent}),
    }
}

fn mode_name(mode: SymmetryMode) -> &'static str {
    match mode {
        SymmetryMode::Vertical => tl!("Vertical"),
        SymmetryMode::Horizontal => tl!("Horizontal"),
        SymmetryMode::Dual => tl!("Dual Axis"),
        SymmetryMode::Diagonal => tl!("Diagonal"),
        SymmetryMode::Radial => tl!("Radial"),
        SymmetryMode::Mandala => tl!("Mandala"),
    }
}

fn geometry(ui: &mut egui::Ui, st: &photocraft_engine::DocState, name: &str, p: PresetSymmetry, locked: bool, patch: &mut Value) {
    let choices = SymmetryMode::ALL.map(|mode| Entry::new(mode, mode_name(mode)));
    if !locked {
        if let Some(mode) = picker(ui, tl!("Type"), p.mode, &choices) {
            patch["mode"] = json!(mode.id());
            return;
        }
    } else {
        Text::new(mode_name(p.mode)).show(ui);
    }
    if let Some(range) = p.mode.ruler_axes_range() {
        let label = tl!("Segments");
        let bounds = f64::from(*range.start())..=f64::from(*range.end());
        Field::new(label).enabled(!locked).show(ui, |ui, _| {
            let shown = NumberField::new(label, Bind::given(Some(f64::from(p.axes))))
                .edit_target((st.doc.id.0, name, label))
                .range(bounds.clone())
                .step(1.0)
                .commit_decimals(0)
                .popup_slider(bounds.clone())
                .show(ui);
            let events = &shown.edit.events;
            if !events.is_empty() {
                let next = events.value().copied().flatten().map(|n| n.round() as u8).filter(|n| range.contains(n));
                if events.ended().is_some() {
                    symmetry_ui::preview_segments(ui.ctx(), st, name, None);
                    if events.committed().is_some()
                        && let Some(count) = next.filter(|n| *n != p.axes)
                    {
                        patch["axes"] = json!(count);
                    }
                } else if let Some(n) = next {
                    symmetry_ui::preview_segments(ui.ctx(), st, name, Some(n));
                }
            }
        });
    }
    let number = |ui: &mut egui::Ui, label: &'static str, value: f64, lo: f64, hi: f64| {
        Field::new(label)
            .enabled(!locked)
            .show(ui, |ui, _| {
                let shown = NumberField::new(label, Bind::given(Some(value))).edit_target((st.doc.id.0, name, label)).range(lo..=hi).show(ui);
                shown.edit.events.committed().copied().flatten().filter(|v| (*v - value).abs() > 1e-8)
            })
            .inner
            .flatten()
    };
    if let Some(turn) = number(ui, tl!("Rotation"), p.rotation, -360., 360.) {
        patch["rotation"] = json!(turn);
    }
    let x = number(ui, tl!("Center X"), p.center[0], -MAX_COORDINATE, MAX_COORDINATE);
    let y = number(ui, tl!("Center Y"), p.center[1], -MAX_COORDINATE, MAX_COORDINATE);
    if x.is_some() || y.is_some() {
        patch["center"] = json!([x.unwrap_or(p.center[0]), y.unwrap_or(p.center[1])]);
    }
}

fn properties(
    ui: &mut egui::Ui,
    st: &photocraft_engine::DocState,
    path: &NamedPath,
    subtree: &std::collections::HashSet<&str>,
    active: bool,
    action: &mut Option<Action>,
) {
    let doc = &st.doc;
    let rule = settings(path);
    let mut patch = json!({});
    let name = &path.name;
    Section::new(tl!("Ruler properties")).show(ui, |ui, _| {
        let label = tl!("Name");
        Field::new(label).show(ui, |ui, _| {
            let field = TextField::new(label, Bind::given(name.clone())).edit_target((doc.id.0, name)).select_on_focus().submits().show(ui);
            if let Some(next) = field.events.committed().filter(|next| *next != name) {
                patch["rename"] = json!(next);
            }
        });
        Row::new().show(ui, |ui, _| {
            toggle(ui, tl!("Active"), active, "active", &mut patch);
            toggle(ui, tl!("Visible"), rule.visible, "visible", &mut patch);
            toggle(ui, tl!("Locked"), rule.locked, "locked", &mut patch);
        });
        if let Some(preset) = photocraft_doc::live_symmetry::preset(path) {
            geometry(ui, st, name, preset, rule.locked, &mut patch);
            if active {
                let message = match photocraft_engine::symmetry_cmds::ruler_positions(st, name) {
                    Ok(count) => {
                        crate::i18n::fmt(tl!("Branch positions  {count} / {limit}"), &[("count", &count.to_string()), ("limit", &MAX_PLACEMENTS.to_string())])
                    }
                    Err(err) => tl!(&err.to_string()).to_owned(),
                };
                Text::new(message).show(ui);
            }
        }
        attachment(ui, doc, &rule, &mut patch);
        let mut parents = vec![
            Entry::new(RulerParent::Auto, tl!("Automatic")),
            Entry::new(RulerParent::Independent, tl!("Independent")),
            Entry::new(RulerParent::IgnoreInherited, tl!("Ignore inherited rulers")),
        ];
        for p in doc.paths.iter().filter(|p| is_ruler(p) && !subtree.contains(p.name.as_str())) {
            parents.push(Entry::new(RulerParent::Explicit(p.name.clone()), p.name.clone()));
        }
        if let Some(parent) = picker(ui, tl!("Parent"), rule.parent.clone(), &parents)
            && let Some(fields) = parent_value(&parent).as_object()
        {
            for (k, v) in fields {
                patch[k] = v.clone();
            }
        }
        if ruler_parent(doc, name).is_some() {
            toggle(ui, tl!("Follow parent position"), rule.follow_position, "followPosition", &mut patch);
            toggle(ui, tl!("Follow parent rotation"), rule.follow_rotation, "followRotation", &mut patch);
        }
        Row::new().show(ui, |ui, _| {
            if Button::new(tl!("Transform ruler")).enabled(active && !rule.locked).show(ui).clicked() {
                *action = Some(Action::Transform(name.clone()));
            }
            if IconButton::new(IconId::new("trash")).label(tl!("Delete ruler")).tooltip(tl!("Delete ruler")).enabled(!rule.locked).show(ui).clicked() {
                *action = Some(Action::Remove(name.clone()));
            }
        });
    });
    if patch != json!({}) {
        *action = Some(Action::Configure(name.clone(), patch));
    }
}

fn painting(ui: &mut egui::Ui, doc: &Document, options: &RulerOptions, action: &mut Option<Action>) {
    Section::new(tl!("Painting")).show(ui, |ui, _| {
        let mut branches = vec![Entry::new(RulerBranch::Nearest, tl!("Nearest branch")), Entry::new(RulerBranch::All, tl!("All branches"))];
        branches.extend(
            doc.paths
                .iter()
                .filter(|p| {
                    is_ruler(p) && (p.symmetry.as_ref().is_some_and(|s| s.active) || matches!(&options.branch, RulerBranch::Manual(name) if *name == p.name))
                })
                .map(|p| Entry::new(RulerBranch::Manual(p.name.clone()), p.name.clone())),
        );
        if let Some(branch) = picker(ui, tl!("Branch"), options.branch.clone(), &branches) {
            *action = Some(Action::Options(match branch {
                RulerBranch::Manual(name) => json!({"branch":"manual","ruler":name}),
                RulerBranch::All => json!({"branch":"all"}),
                RulerBranch::Nearest => json!({"branch":"nearest"}),
            }));
        }
        let suspend = [
            Entry::new(RulerSuspend::None, tl!("None")),
            Entry::new(RulerSuspend::Parents, tl!("Parent rulers")),
            Entry::new(RulerSuspend::Local, tl!("Local rulers")),
            Entry::new(RulerSuspend::All, tl!("All symmetry")),
        ];
        if let Some(value) = picker(ui, tl!("Suspend"), options.suspend, &suspend) {
            let key = match value {
                RulerSuspend::None => "none",
                RulerSuspend::Parents => "parents",
                RulerSuspend::Local => "local",
                RulerSuspend::All => "all",
            };
            *action = Some(Action::Options(json!({"suspend":key})));
        }
    });
}

fn tab_id(app: &PhotocraftApp) -> egui::Id {
    egui::Id::unique(("ruler-panel-drawing", app.session.active().map(|st| st.doc.id.0)))
}

pub(crate) fn set_drawing_tab(app: &PhotocraftApp, drawing: bool) {
    set_view(app, u8::from(drawing));
}

fn set_view(app: &PhotocraftApp, view: u8) {
    let id = tab_id(app);
    app.ctx().data_mut(|d| d.insert_temp(id, view));
    app.ctx().request_repaint();
}

pub(super) fn panel_key(app: &PhotocraftApp) -> (u8, u64, u64, bool, u64, bool) {
    let id = tab_id(app);
    let view = app.ctx().data(|d| d.get_temp::<u8>(id)).unwrap_or(0);
    let (revision, presets) = drawing::version(app);
    (view, revision, presets, crate::canvas::drawing::editing(app), perspective::version(app), crate::canvas::perspective::editing(app))
}

pub(super) fn body(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let Some(st) = app.session.active() else {
        Text::new(tl!("No document")).show(ui);
        return;
    };
    let busy = !can_edit(app);
    let (mut view, _, _, editing, _, perspective_editing) = panel_key(app);
    let tabs = [Entry::new(0_u8, tl!("Symmetry")), Entry::new(1, tl!("Drawing")), Entry::new(2, tl!("Perspective"))];
    if let Some(next) = Segmented::new(tl!("Ruler view"), Bind::given(view), &tabs)
        .sizing(Sizing::FillWidth)
        .enabled(!editing && !perspective_editing)
        .show(ui)
        .value()
        .copied()
        && view != next
    {
        view = next;
        set_view(app, next);
    }
    if perspective_editing || (view == 2 && !editing) {
        perspective::show(app, ui, busy, perspective_editing);
        return;
    }
    if view == 1 || editing {
        drawing::show(app, ui, busy, editing);
        return;
    }
    let mut action = None;
    let doc = &st.doc;
    let can_add = st.symmetry.is_none() || can_extend_rulers(st);
    let layer = st.active_layer.and_then(|id| doc.layer(id));
    with_env(
        ui,
        |env| {
            env.id_salt = Some(egui::Id::unique(("rulers", doc.id.0)));
            if busy {
                env.enabled = Some(false);
            }
        },
        |ui| {
            // This choice belongs to this panel alone. Changing layers resets the target.
            let key = egui::Id::unique(("ruler-add-to-document", doc.id.0));
            let saved = ui.data(|d| d.get_temp::<LayerId>(key));
            let mut entire = layer.is_none() || saved.is_some_and(|id| Some(id) == st.active_layer);
            if let Some(layer) = layer {
                let targets = [Entry::new(false, layer.name.clone()), Entry::new(true, tl!("Entire document"))];
                if let Some(next) = picker(ui, tl!("Add to"), entire, &targets) {
                    entire = next;
                }
            }
            let target = layer.filter(|_| entire).map(|l| l.id);
            if target != saved {
                ui.data_mut(|d| match target {
                    Some(id) => {
                        d.insert_temp(key, id);
                    }
                    None => d.remove::<LayerId>(key),
                });
            }
            // Keep the common vertical action one keystroke away. The arrow opens the
            // same six choices as the layer menu (also available with Down).
            let actions = super::layers_panel_ui::ruler_modes().map(|(_, mode, title)| Entry::new(mode, title));
            let add = SplitButton::new(tl!("Add vertical ruler"), &actions).arrow_label(tl!("Add Ruler")).enabled(can_add).show(ui);
            if let Some(mode) = add.chosen.or_else(|| add.activated.then_some("vertical")) {
                action = Some(if entire { Action::AddDocument(mode) } else { Action::Add(mode) });
            }
            if layer.is_none() {
                Text::new(tl!("Entire document")).show(ui);
            }
            if !can_add {
                Text::new(tl!("Disable the current symmetry before adding another ruler.")).show(ui);
            }
            if symmetry_ui::in_box(app) {
                Text::new(tl!("Press Enter to apply the transform or Esc to cancel.")).show(ui);
            }
            if let Some(layer) = layer.filter(|l| photocraft_doc::live_symmetry::supported(l)) {
                live::show(ui, doc, layer, &mut action);
            }
            if let Some((path, subtree)) = tree::show(ui, doc, app.ui.selected_path.as_deref(), st.active_layer, &mut action) {
                properties(ui, st, path, &subtree, is_symmetry_of(st.symmetry.as_ref(), path), &mut action);
            }
            painting(ui, doc, &st.ruler_options, &mut action);
        },
    );
    if !busy && let Some(action) = action {
        let result = apply(app, action);
        report(app, result);
    }
}
