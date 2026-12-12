use super::*;
use crate::state::Tool;

fn app() -> Box<PhotocraftApp> {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 100, "height": 80})).unwrap();
    app.run("layer.new.layer", json!({"name": "Details"})).unwrap();
    app.sync_views();
    app
}

#[test]
fn adding_a_ruler_uses_the_active_owner_and_opens_its_own_transform() {
    let mut app = app();
    let layer = app.session.active().unwrap().active_layer.unwrap();
    app.run("layer.groupLayers", json!({"name": "Arm"})).unwrap();
    apply(&mut app, Action::Add("vertical")).unwrap();
    let first = app.ui.selected_path.clone().unwrap();
    crate::transform_tool::cancel(&mut app);
    app.run("layer.select", json!({"layer": layer.0, "mode":"replace"})).unwrap();
    apply(&mut app, Action::Add("vertical")).unwrap();
    let second = app.ui.selected_path.clone().unwrap();
    let doc = &app.session.active().unwrap().doc;
    assert_eq!(ruler_parent(doc, &second), Some(first));
    assert_eq!(app.ui.transform.as_ref().unwrap().path.as_ref().unwrap()["ruler"], second);
}

#[test]
fn first_ruler_from_layers_and_explicit_document_ruler_keep_distinct_scopes() {
    use crate::panels::layers_panel_ui::{LayersMenuCommand, run_fired};

    let mut app = app();
    let ctx = app.ctx().clone();
    let owner = app.session.active().unwrap().active_layer;
    let command = LayersMenuCommand::AddHorizontalRuler.into();
    assert!(run_fired(&mut app, &ctx, &command));
    let local = app.ui.selected_path.clone().unwrap();
    crate::transform_tool::commit(&mut app);
    apply(&mut app, Action::AddDocument("vertical")).unwrap();
    let global = app.ui.selected_path.clone().unwrap();
    crate::transform_tool::commit(&mut app);
    let st = app.session.active().unwrap();
    let rule = |name: &str| {
        let path = st.doc.paths.iter().find(|p| p.name == name).unwrap();
        assert!(is_symmetry_of(st.symmetry.as_ref(), path));
        settings(path)
    };
    assert_eq!(rule(&local).owner, owner);
    assert_ne!(rule(&local).scope, RulerScope::Document);
    assert_eq!(rule(&global).owner, None);
    assert_eq!(rule(&global).scope, RulerScope::Document);
    assert_eq!(ruler_parent(&st.doc, &global), None);
}

#[test]
fn enabling_live_symmetry_without_a_ruler_shows_setup_and_follows_the_first_smart_layer_ruler() {
    use crate::panels::layers_panel_ui::{LayersMenuCommand, run_fired};

    let mut app = app();
    app.run("edit.fill", json!({"contents":"black"})).unwrap();
    app.run("layer.smartObjects.convertToSmartObject", json!({})).unwrap();
    let id = app.session.active().unwrap().active_layer.unwrap();
    let ctx = app.ctx().clone();
    let toggle = LayersMenuCommand::ToggleLiveSymmetry.into();
    assert!(run_fired(&mut app, &ctx, &toggle));
    assert!(crate::panel_docking::is_shown(&app, "symmetryRulers"));
    let doc = &app.session.active().unwrap().doc;
    assert!(doc.layer(id).unwrap().live_symmetry.is_some());
    assert!(photocraft_doc::live_symmetry::placements(doc, id).unwrap().is_empty());
    app.run("paint.setSymmetry", json!({"mode":"horizontal","owner":id.0,"history":true})).unwrap();
    let doc = &app.session.active().unwrap().doc;
    assert_eq!(photocraft_doc::live_symmetry::placements(doc, id).unwrap().len(), 2);
}

#[test]
fn layer_badge_opens_the_tree_and_keyboard_lock_protects_the_selected_ruler() {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width":100,"height":80})).unwrap();
    let layer = session.execute("layer.new.layer", json!({"name":"Details"})).unwrap()["layer"].as_u64().unwrap();
    let reply = session.execute("paint.setSymmetry", json!({"mode":"vertical","history":true,"owner":layer})).unwrap();
    let name = reply["path"].as_str().unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        PhotocraftApp::with_context(cc.egui_ctx.clone(), session, crate::Services::default())
    });
    crate::tool_memory::select(h.state_mut(), Tool::Brush);
    h.run_steps(8);
    h.get_by_role_and_label(Role::Button, &format!("Symmetry rulers on Details — {name}")).click();
    h.run_steps(6);
    assert!(crate::panel_docking::is_shown(h.state(), "symmetryRulers"));
    assert_eq!(h.state().ui.selected_path.as_deref(), Some(name));
    assert!(h.query_by_role_and_label(Role::TreeItem, name).is_some());
    h.get_by_role_and_label(Role::CheckBox, "Locked").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(4);
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, "Locked").accesskit_node().toggled(), Some(Toggled::True));
    assert!(h.get_by_role_and_label(Role::Button, "Transform ruler").accesskit_node().is_disabled());
    assert!(!symmetry_ui::can_transform(h.state()));
}
