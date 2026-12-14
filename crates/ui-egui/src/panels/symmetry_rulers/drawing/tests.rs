use super::*;
use egui::accesskit::Role;
use egui_kittest::{Harness, kittest::Queryable as _};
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
    run(&mut app, &mut editor, Action::Set(None, Box::new(r), None)).unwrap();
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
    lock_selected_ruler_from_keyboard(&mut h);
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

type DrawingHarness = Harness<'static, Box<PhotocraftApp>>;

fn lock_selected_ruler_from_keyboard(h: &mut DrawingHarness) {
    use egui_kittest::kittest::NodeT as _;

    h.get_by_role_and_label(Role::CheckBox, "Lock").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(4);
    assert!(h.state().session.active().unwrap().doc.drawing_rulers[0].locked);
    assert!(h.get_by_role_and_label(Role::ComboBox, "Type").accesskit_node().is_disabled());
    assert!(h.get_by_role_and_label(Role::ComboBox, "Preset").accesskit_node().is_disabled());
}

fn numeric_harness() -> DrawingHarness {
    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width":300,"height":240})).unwrap();
    session.execute("layer.new.layer", json!({"name":"Details"})).unwrap();
    let ruler = Library::default().make(&Pick::Shape(Shape::Line), &session.active().unwrap().doc, None);
    session.execute("ruler.set", json!({"value":ruler})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(1440., 1350.)).with_step_dt(1. / 60.).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        PhotocraftApp::with_context(cc.egui_ctx.clone(), session, crate::Services::default())
    });
    h.run_steps(4);
    super::super::set_drawing_tab(h.state(), true);
    crate::panel_docking::show_panel(h.state_mut(), "symmetryRulers", Some(true)).unwrap();
    h.run_steps(8);
    h
}

fn ruler(h: &DrawingHarness) -> &DrawingRuler {
    &h.state().session.active().unwrap().doc.drawing_rulers[0]
}

fn guide(h: &DrawingHarness) -> Vec<[f64; 2]> {
    photocraft_engine::drawing_cmds::guides(h.state().session.active().unwrap()).remove(0).1.points
}

fn history(h: &DrawingHarness) -> usize {
    h.state().session.active().unwrap().history.past_len()
}

fn pointer(h: &mut DrawingHarness, at: egui::Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    h.run_steps(2);
}

#[test]
fn numeric_drags_update_the_ruler_guide_before_release_and_undo_per_gesture() {
    let mut h = numeric_harness();
    let original = ruler(&h).clone();
    let original_guide = guide(&h);
    let before = history(&h);
    let mut finished = Vec::new();
    for gesture in 0..2 {
        let from = h.get_by_role_and_label(Role::SpinButton, "Length (px)").rect().center();
        h.hover_at(from);
        h.run_steps(1);
        pointer(&mut h, from, true);
        let mut previous = ruler(&h).geometry.width;
        let mut previous_guide = guide(&h);
        let mut to = from;
        for distance in [14., 28., 42.] {
            to = from + egui::vec2(distance, 0.);
            h.hover_at(to);
            h.run_steps(2);
            assert!(h.ctx.input(|i| i.pointer.primary_down()), "the adjustment is still held");
            assert!(ruler(&h).geometry.width > previous, "each movement updates the document before release");
            let next_guide = guide(&h);
            assert_ne!(next_guide, previous_guide, "the visible guide follows each value before release");
            assert_eq!(history(&h), before + gesture + 1, "all updates of the drag share one history step");
            previous = ruler(&h).geometry.width;
            previous_guide = next_guide;
        }
        let previewed = ruler(&h).clone();
        pointer(&mut h, to, false);
        assert_eq!(ruler(&h), &previewed, "release keeps the value that was previewed");
        assert_eq!(history(&h), before + gesture + 1, "release does not add another step");
        finished.push(previewed);
    }
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(ruler(&h), &finished[0], "Undo restores the start of the second drag");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(ruler(&h), &original, "the first drag is one complete Undo step");
    assert_eq!(guide(&h), original_guide);
    h.state_mut().run("edit.redo", json!({})).unwrap();
    assert_eq!(ruler(&h), &finished[0]);
    h.state_mut().run("edit.redo", json!({})).unwrap();
    assert_eq!(ruler(&h), &finished[1]);
}

fn select_number(h: &mut DrawingHarness, label: &str) {
    let at = h.get_by_role_and_label(Role::SpinButton, label).rect().center();
    h.hover_at(at);
    h.run_steps(1);
    pointer(h, at, true);
    pointer(h, at, false);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
}

#[test]
fn typed_numbers_preview_live_and_escape_restores_the_ruler() {
    let mut h = numeric_harness();
    let original = ruler(&h).clone();
    let original_guide = guide(&h);
    let before = history(&h);
    select_number(&mut h, "Length (px)");
    h.event(egui::Event::Text("3".into()));
    h.run_steps(3);
    assert_eq!(ruler(&h).geometry.width, 3., "a valid number previews without Enter");
    let first_guide = guide(&h);
    assert_ne!(first_guide, original_guide);
    h.event(egui::Event::Text("7".into()));
    h.run_steps(3);
    assert_eq!(ruler(&h).geometry.width, 37., "the next keystroke previews in the same edit");
    assert_ne!(guide(&h), first_guide);
    assert_eq!(history(&h), before + 1, "typing does not add a step for every digit");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert_eq!(ruler(&h), &original, "Escape restores the ruler from before typing");
    assert_eq!(guide(&h), original_guide);

    let before_commit = history(&h);
    select_number(&mut h, "Length (px)");
    h.event(egui::Event::Text("125".into()));
    h.run_steps(3);
    let previewed = ruler(&h).clone();
    assert_eq!(previewed.geometry.width, 125.);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(ruler(&h), &previewed, "Enter keeps the live value");
    assert_eq!(history(&h), before_commit + 1, "committing a typed edit retains one history step");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(ruler(&h), &original);
    h.state_mut().run("edit.redo", json!({})).unwrap();
    assert_eq!(ruler(&h), &previewed);
}

#[test]
fn linked_dimensions_keep_the_original_ratio_through_a_clamp_and_cancel_together() {
    let mut h = numeric_harness();
    let name = ruler(&h).name.clone();
    h.state_mut().run("ruler.set", json!({"name":name,"value":{"geometry":{"shape":"rectangle","width":100.,"height":200.}}})).unwrap();
    h.run_steps(4);
    h.get_by_role_and_label(Role::CheckBox, "Keep proportions").click();
    h.run_steps(3);
    let original = ruler(&h).clone();
    let original_guide = guide(&h);
    let before = history(&h);

    select_number(&mut h, "Height (px)");
    h.event(egui::Event::Text("0.01".into()));
    h.run_steps(3);
    assert_eq!(ruler(&h).geometry.height, 0.01, "the typed height previews immediately");
    assert_eq!(ruler(&h).geometry.width, 0.01, "the proportional width reaches its lower bound");

    // Replace the draft while staying in the same gesture. The temporarily
    // clamped dimensions must not become the ratio for its next proposal.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.event(egui::Event::Text("0.02".into()));
    h.run_steps(3);
    assert_eq!(ruler(&h).geometry.height, 0.02);
    assert_eq!(ruler(&h).geometry.width, 0.01, "the original width-to-height ratio survives the clamp");
    assert_eq!(history(&h), before + 1, "both live proposals belong to the same edit");

    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert_eq!(ruler(&h), &original, "Escape restores both dimensions exactly after clamping");
    assert_eq!(guide(&h), original_guide);
}
