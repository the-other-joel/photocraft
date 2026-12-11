//! The dockable Symmetry Rulers panel. A ruler's saved path is the shared
//! selection in this panel, Layers and Paths, including its transform handles.
use craft::behavior::{IconId, Value as Choice};
use craft::ui::buttons::{Button, IconButton};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Text;
use craft::ui::form::Field;
use craft::ui::layout_components::Row;
use craft::ui::pickers::Select;
use craft::ui::runtime::env::with_env;
use craft::ui::sections::Section;
use craft::ui::text::TextField;
use photocraft_doc::{Document, LayerContent, NamedPath, RulerParent, RulerScope, RulerSettings};
use photocraft_engine::symmetry_cmds::{RulerBranch, RulerOptions, RulerSuspend, can_extend_rulers, is_symmetry_of, ruler_parent};
use serde_json::{Value, json};

use crate::{PhotocraftApp, symmetry_ui};

mod indicators;
mod tree;
pub(super) use indicators::Indicators;
#[cfg(test)]
mod tests;

fn is_straight(path: &NamedPath) -> bool {
    matches!(path.symmetry.as_ref().and_then(|s| s.preset.as_deref()), Some("vertical" | "horizontal" | "diagonal"))
}

fn settings(path: &NamedPath) -> RulerSettings {
    path.symmetry.as_ref().and_then(|s| s.ruler.clone()).unwrap_or_else(|| RulerSettings { parent: RulerParent::Independent, ..Default::default() })
}

enum Action {
    Add(&'static str),
    Select(String),
    Transform(String),
    Configure(String, Value),
    Options(Value),
    Remove(String),
}

fn start_transform(app: &mut PhotocraftApp, name: String) -> Result<(), String> {
    if !symmetry_ui::supports_symmetry(app.ui.tool) {
        let ctx = app.ctx().clone();
        crate::menus::invoke(app, &ctx, "tools.select.brush", json!({}))?;
    }
    app.ui.selected_path = Some(name);
    symmetry_ui::begin(app)
}

fn apply(app: &mut PhotocraftApp, action: Action) -> Result<(), String> {
    match action {
        Action::Add(mode) => {
            let st = app.session.active().ok_or_else(|| tl!("No document").to_owned())?;
            let owner = st.active_layer.map(|id| id.0);
            let params = json!({"mode":mode, "history":true, "add":st.symmetry.is_some(), "owner":owner, "parent":"auto"});
            let result = app.run("paint.setSymmetry", params)?;
            let name = result["path"].as_str().ok_or_else(|| tl!("No symmetry path was created.").to_owned())?;
            start_transform(app, name.to_owned())?;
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

fn properties(ui: &mut egui::Ui, doc: &Document, path: &NamedPath, subtree: &std::collections::HashSet<&str>, active: bool, action: &mut Option<Action>) {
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
        attachment(ui, doc, &rule, &mut patch);
        let mut parents = vec![
            Entry::new(RulerParent::Auto, tl!("Automatic")),
            Entry::new(RulerParent::Independent, tl!("Independent")),
            Entry::new(RulerParent::IgnoreInherited, tl!("Ignore inherited rulers")),
        ];
        for p in doc.paths.iter().filter(|p| is_straight(p) && !subtree.contains(p.name.as_str())) {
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
                    is_straight(p) && (p.symmetry.as_ref().is_some_and(|s| s.active) || matches!(&options.branch, RulerBranch::Manual(name) if *name == p.name))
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

pub(super) fn body(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let Some(st) = app.session.active() else {
        Text::new(tl!("No document")).show(ui);
        return;
    };
    let busy = !symmetry_ui::can_edit(app) || app.ui.symmetry_transform.is_some();
    let mut action = None;
    let doc = &st.doc;
    let can_add = st.symmetry.is_none() || can_extend_rulers(st);
    let owner = st.active_layer.and_then(|id| doc.layer(id)).map_or(tl!("Entire document"), |l| l.name.as_str());
    with_env(
        ui,
        |env| {
            env.id_salt = Some(egui::Id::unique(("rulers", doc.id.0)));
            if busy {
                env.enabled = Some(false);
            }
        },
        |ui| {
            Row::new().show(ui, |ui, _| {
                for (mode, icon, label) in [
                    ("vertical", "symmetry_vertical", tl!("Add vertical ruler")),
                    ("horizontal", "symmetry_horizontal", tl!("Add horizontal ruler")),
                    ("diagonal", "symmetry_diagonal", tl!("Add diagonal ruler")),
                ] {
                    if IconButton::new(IconId::new(icon)).label(label).tooltip(label).enabled(can_add).show(ui).clicked() {
                        action = Some(Action::Add(mode));
                    }
                }
                Text::new(crate::i18n::fmt(tl!("Add to {owner}"), &[("owner", owner)])).show(ui);
            });
            if !can_add {
                Text::new(tl!("Disable the current symmetry before adding another ruler.")).show(ui);
            }
            if symmetry_ui::in_box(app) {
                Text::new(tl!("Press Enter to apply the transform or Esc to cancel.")).show(ui);
            }
            if let Some((path, subtree)) = tree::show(ui, doc, app.ui.selected_path.as_deref(), st.active_layer, &mut action) {
                properties(ui, doc, path, &subtree, is_symmetry_of(st.symmetry.as_ref(), path), &mut action);
            }
            painting(ui, doc, &st.ruler_options, &mut action);
        },
    );
    if !busy && let Some(action) = action {
        let result = apply(app, action);
        report(app, result);
    }
}
