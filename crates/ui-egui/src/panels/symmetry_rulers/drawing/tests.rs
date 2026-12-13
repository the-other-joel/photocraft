use super::*;
use photocraft_geom::drawing::Mode;

#[test]
fn geometry_presets_and_stroke_shortcuts_use_the_same_ruler() {
    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width":100,"height":80})).unwrap();
    let doc = &session.active().unwrap().doc;
    let library = Library::default();
    for shape in Shape::ALL {
        let r = library.make(&Pick::Shape(shape), doc, None);
        assert_eq!(shape, r.geometry.shape);
        assert_eq!(r.geometry.center, [50., 40.]);
        r.check().unwrap();
    }
    let line = library.make(&Pick::Parallel, doc, None);
    assert!(line.constraint.parallel && line.constraint.extend);
    let circle = library.make(&Pick::Concentric, doc, Some(&line));
    assert_eq!(circle.geometry.shape, Shape::Circle);
    assert!(circle.constraint.parallel && circle.constraint.proportional);
    assert_eq!(circle.name, line.name);
    let radial = library.make(&Pick::Rays, doc, None);
    let bent = library.make(&Pick::Curves, doc, None);
    assert_eq!(radial.geometry, bent.geometry);
    assert_eq!(bent.constraint.mode, Mode::Radial);
    assert_ne!(radial.constraint.bend, bent.constraint.bend);
}

#[test]
fn custom_tools_share_the_path_editor_and_restore_the_guide_after_edits() {
    use crate::state::Tool;
    use craft::draw::ui::VectorMode;
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width":100,"height":80})).unwrap();
    app.run("layer.new.layer", json!({"name":"Details"})).unwrap();
    app.sync_views();
    let mut editor = Editor::default();
    for (id, expected) in [("tools.select.curvaturePen", Tool::CurvaturePen), ("tools.select.freeformPen", Tool::FreeformPen)] {
        run(&mut app, &mut editor, Action::Pen(id)).unwrap();
        assert_eq!(app.ui.tool, expected);
        assert_eq!(app.ui.tool_options.vector_mode, VectorMode::Path);
        assert_eq!(editor.path, "work");
    }
    let r = Library::default().make(&Pick::Shape(Shape::Polygon), &app.session.active().unwrap().doc, None);
    let name = r.name.clone();
    run(&mut app, &mut editor, Action::Set(None, Box::new(r))).unwrap();
    assert_eq!(app.ui.tool, Tool::Brush);
    run(&mut app, &mut editor, Action::Path(name.clone())).unwrap();
    assert_eq!(app.ui.tool, Tool::DirectSelection);
    assert_eq!(app.ui.selected_path.as_ref(), Some(&editor.path));
    assert!(!app.session.active().unwrap().doc.drawing_rulers[0].enabled);
    let p = json!({"name":name, "replace":name,"path":editor.path,"subpath":0});
    run(&mut app, &mut editor, Action::Capture(p, name.clone())).unwrap();
    let doc = &app.session.active().unwrap().doc;
    let updated = &doc.drawing_rulers[0];
    assert_eq!(updated.name, name);
    assert!(updated.enabled && updated.visible && updated.source.is_some());
    assert_eq!(doc.drawing_rulers.len(), 1);
    assert_eq!(app.ui.tool, Tool::Brush);
}

#[test]
fn drawing_rulers_can_be_created_retyped_and_locked_in_place() {
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width":100,"height":80})).unwrap();
    session.execute("layer.new.layer", json!({"name":"Details"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(1440., 1350.)).with_step_dt(1. / 60.).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        PhotocraftApp::with_context(cc.egui_ctx.clone(), session, crate::Services::default())
    });
    h.run_steps(4);
    super::super::set_drawing_tab(h.state(), true);
    crate::panel_docking::show_panel(h.state_mut(), "symmetryRulers", Some(true)).unwrap();
    h.run_steps(8);
    let symmetry = h.get_by_role_and_label(Role::RadioButton, "Symmetry").rect();
    let drawing = h.get_by_role_and_label(Role::RadioButton, "Drawing").rect();
    assert!((symmetry.width() - drawing.width()).abs() <= 1.);
    h.get_by_role_and_label(Role::Button, "Add ruler").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(4);
    let st = h.state().session.active().unwrap();
    assert_eq!(st.doc.drawing_rulers.len(), 1);
    assert_eq!(st.doc.drawing_rulers[0].owner, st.active_layer);
    let original = st.doc.drawing_rulers[0].clone();
    assert!(h.query_by_role_and_label(Role::ComboBox, "Ruler").is_none());
    let ty = h.get_by_role_and_label(Role::ComboBox, "Type");
    assert!(!ty.accesskit_node().is_disabled());
    ty.click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::ListBoxOption, "Arc").click();
    h.run_steps(5);
    let rulers = &h.state().session.active().unwrap().doc.drawing_rulers;
    assert_eq!(rulers.len(), 1);
    assert_eq!(rulers[0].name, original.name);
    assert_eq!(rulers[0].geometry.shape, Shape::Arc);
    let edited = rulers[0].clone();
    let preset = |h: &mut Harness<'_, Box<PhotocraftApp>>, name: &str| {
        h.get_by_role_and_label(Role::ComboBox, "Preset").click();
        h.run_steps(4);
        h.get_by_role_and_label(Role::ListBoxOption, name).click();
        h.run_steps(5);
    };
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Preset").accesskit_node().value().as_deref(), Some("Line (modified)"));
    preset(&mut h, "Circle");
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(4);
    assert_eq!(h.state().session.active().unwrap().doc.drawing_rulers.as_slice(), std::slice::from_ref(&edited));
    preset(&mut h, "Circle");
    h.get_by_role_and_label(Role::Button, "Replace").click();
    h.run_steps(5);
    assert_eq!(h.state().session.active().unwrap().doc.drawing_rulers[0].geometry.shape, Shape::Circle);
    assert!(h.state_mut().session.undo());
    h.run_steps(5);
    assert_eq!(h.state().session.active().unwrap().doc.drawing_rulers.as_slice(), std::slice::from_ref(&edited));
    h.get_by_role_and_label(Role::CheckBox, "Lock").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(4);
    assert!(h.state().session.active().unwrap().doc.drawing_rulers[0].locked);
    assert!(h.get_by_role_and_label(Role::ComboBox, "Type").accesskit_node().is_disabled());
    assert!(h.get_by_role_and_label(Role::ComboBox, "Preset").accesskit_node().is_disabled());
    h.get_by_role_and_label(Role::Button, "Add ruler").click();
    h.run_steps(5);
    assert_eq!(h.state().session.active().unwrap().doc.drawing_rulers.len(), 2);
    let rulers = &h.state().session.active().unwrap().doc.drawing_rulers;
    assert_eq!(rulers[1].geometry.shape, Shape::Circle);
    assert!(!h.get_by_role_and_label(Role::ComboBox, "Preset").accesskit_node().is_disabled());
    preset(&mut h, "Arc");
    assert_eq!(h.state().session.active().unwrap().doc.drawing_rulers[1].geometry.shape, Shape::Arc);
    h.query_all_by_label(original.name.as_str())
        .find(|n| matches!(n.accesskit_node().role(), Role::ListItem | Role::TreeItem | Role::ListBoxOption))
        .unwrap()
        .click();
    h.run_steps(4);
    assert!(h.get_by_role_and_label(Role::ComboBox, "Type").accesskit_node().is_disabled());
    h.get_by_label(format!("Lock {}", original.name).as_str()).click();
    h.run_steps(4);
    assert!(!h.state().session.active().unwrap().doc.drawing_rulers[0].locked);
    preset(&mut h, "Line");
    h.get_by_role_and_label(Role::Button, "Add as new ruler").click();
    h.run_steps(5);
    let rulers = &h.state().session.active().unwrap().doc.drawing_rulers;
    assert_eq!(rulers.len(), 3);
    assert_eq!(rulers[0], edited);
    assert_eq!(rulers[2].geometry.shape, Shape::Line);
    assert_eq!(rulers[2].owner, original.owner);
    assert_ne!(rulers[2].name, original.name);
    h.get_by_role_and_label(Role::Button, "Add ruler from preset").click();
    h.run_steps(4);
    h.query_all_by_label("Arc").find(|n| matches!(n.accesskit_node().role(), Role::MenuItem | Role::MenuItemRadio)).unwrap().click();
    h.run_steps(5);
    let rulers = &h.state().session.active().unwrap().doc.drawing_rulers;
    assert_eq!(rulers.len(), 4);
    assert_eq!(rulers[2].geometry.shape, Shape::Line);
    assert_eq!(rulers[3].geometry.shape, Shape::Arc);
    h.get_by_label(format!("Visibility {}", original.name).as_str()).click();
    h.run_steps(4);
    assert!(!h.state().session.active().unwrap().doc.drawing_rulers[0].visible);
}
