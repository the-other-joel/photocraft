//! A freehand fill uses the Lasso gesture, including its normal cancel path, but never edits a selection.

use egui::accesskit::{Role, Toggled};
use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use photocraft_geom::Rect;
use serde_json::json;

use crate::PhotocraftApp;
use crate::canvas::testing;
use crate::state::Tool;

fn app() -> Box<PhotocraftApp> {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 320, "height": 240})).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
    app.run("select.rect", json!({"x": 40, "y": 40, "width": 120, "height": 160})).unwrap();
    app.sync_views();
    app.ui.extras.snap = false;
    app.ui.tool = Tool::Lasso;
    app.ui.tool_options.lasso_fill_on_release = true;
    app
}

fn alpha(app: &PhotocraftApp, x: i32) -> f32 {
    let st = app.session.active().unwrap();
    st.doc.layer(st.active_layer.unwrap()).unwrap().surface().unwrap().rgba(x, 120)[3]
}

fn selection(app: &PhotocraftApp) -> Rect {
    app.session.active().unwrap().doc.selection.as_ref().unwrap().content_bounds()
}

/// Start inside the selection and trace three sides of a rectangle that extends beyond it.
fn outline(app: &mut PhotocraftApp) {
    testing::press(app, [80.0, 80.0], Modifiers::NONE);
    for at in [[240.0, 80.0], [240.0, 160.0], [80.0, 160.0]] {
        testing::move_to(app, at, Modifiers::NONE);
    }
}

#[test]
fn release_closes_and_fills_inside_the_existing_selection_in_one_undo() {
    let mut app = app();
    let original = selection(&app);
    let before = app.session.active().unwrap().history.past_len();
    app.ui.tool_options.fill_opacity = 50.0;
    outline(&mut app);
    assert_eq!(alpha(&app, 120), 0.0, "no paint until release");
    assert_eq!(selection(&app), original);
    testing::release(&mut app, [80.0, 160.0], Modifiers::NONE);
    assert!((alpha(&app, 120) - 0.5).abs() < 0.01, "{}", app.ui.status);
    assert_eq!(alpha(&app, 200), 0.0, "the selection clips the fill");
    assert_eq!(alpha(&app, 60), 0.0, "the outline limits the fill");
    assert_eq!(selection(&app), original);
    assert_eq!(app.session.active().unwrap().history.past_len(), before + 1);
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(alpha(&app, 120), 0.0);
    assert_eq!(selection(&app), original);
}

#[test]
fn lasso_fill_uses_outline_options_and_keeps_its_clipping_selection() {
    let mut app = app();
    let original = selection(&app);
    let ink = app.session.active().unwrap().active_layer;
    app.ui.tool_options.outline_fill_new_layer = true;
    app.ui.tool_options.outline_fill_feather = 2.0;
    app.ui.tool_options.fill_opacity = 50.0;
    outline(&mut app);
    testing::release(&mut app, [80.0, 160.0], Modifiers::NONE);
    assert_ne!(app.session.active().unwrap().active_layer, ink, "{}", app.ui.status);
    assert!((alpha(&app, 120) - 0.5).abs() < 0.01);
    assert_eq!(alpha(&app, 200), 0.0);
    assert_eq!(selection(&app), original);
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(app.session.active().unwrap().active_layer, ink);
    assert_eq!(alpha(&app, 120), 0.0);
}

#[test]
fn sparse_moves_in_one_frame_preview_and_fill_an_arc_with_a_straight_closure() {
    let mut app = app();
    testing::press(&mut app, [40., 140.], Modifiers::NONE);
    testing::moves_in_one_pass(&mut app, &[[52., 104.], [80., 83.], [120., 83.], [148., 104.], [160., 140.]]);
    // The sampled chord lies at y=83. The circular arc goes above it.
    let path = app.canvas_tools.selection.fill_curve.as_ref().unwrap().points();
    assert!(path.iter().any(|&[x, y]| (x - 100.).abs() < 2. && y < 81.));
    testing::release(&mut app, [160., 140.], Modifiers::NONE);
    let st = app.session.active().unwrap();
    let pixels = st.doc.layer(st.active_layer.unwrap()).unwrap().surface().unwrap();
    assert!(pixels.rgba(100, 81)[3] > 0.9, "the filled arc should match the preview");
    assert_eq!(pixels.rgba(100, 76)[3], 0.0, "the curve stays close to the samples");
    assert!(pixels.rgba(100, 139)[3] > 0.9);
    assert_eq!(pixels.rgba(100, 141)[3], 0.0, "the automatic closure stays straight");
}

#[test]
fn freehand_fill_includes_a_pen_up_position_without_a_matching_move() {
    let mut app = app();
    testing::press(&mut app, [70., 70.], Modifiers::NONE);
    testing::move_to(&mut app, [140., 70.], Modifiers::NONE);
    testing::release_without_move(&mut app, [140., 160.]);
    assert!(alpha(&app, 130) > 0.9, "pen-up supplies the triangle's last vertex");
    assert_eq!(alpha(&app, 80), 0.0);
}

#[test]
fn c_switches_between_painting_and_erasing_without_leaving_the_lasso() {
    let mut app = app();
    app.run("tools.setPaintColor", json!({"color":"secondary"})).unwrap();
    outline(&mut app);
    testing::release(&mut app, [80.0, 160.0], Modifiers::NONE);
    assert!(alpha(&app, 120) > 0.99);
    testing::key(&mut app, Key::C, Modifiers::NONE);
    outline(&mut app);
    testing::release(&mut app, [80.0, 160.0], Modifiers::NONE);
    assert_eq!(alpha(&app, 120), 0.0);
    testing::key(&mut app, Key::C, Modifiers::NONE);
    assert_eq!(app.ui.tool, Tool::Lasso);
    assert!(app.session.tools.secondary_active && !app.session.tools.transparent_paint);
}

#[test]
fn click_and_escape_leave_pixels_selection_and_history_alone() {
    let mut app = app();
    let original = selection(&app);
    let before = app.session.active().unwrap().history.past_len();
    testing::click(&mut app, [240.0, 80.0], Modifiers::NONE);
    outline(&mut app);
    testing::key(&mut app, Key::Escape, Modifiers::NONE);
    testing::release(&mut app, [80.0, 160.0], Modifiers::NONE);
    assert_eq!(alpha(&app, 120), 0.0);
    assert_eq!(selection(&app), original);
    assert_eq!(app.session.active().unwrap().history.past_len(), before);
}

#[test]
fn fill_is_opt_in_and_its_checkbox_works_from_the_keyboard() {
    let _language = crate::i18n::language_scope(crate::i18n::Lang::EN);
    let mut h = crate::options_bar_mode_wheel_tests::harness(Tool::Lasso);
    let toggle = h.get_by_role_and_label(Role::CheckBox, "Fill on release");
    assert_eq!(toggle.accesskit_node().toggled(), Some(Toggled::False));
    toggle.focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(4);
    assert!(h.state().ui.tool_options.lasso_fill_on_release);
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, "Fill on release").accesskit_node().toggled(), Some(Toggled::True));
}

#[test]
fn radial_fill_previews_the_other_quadrants_then_commits_them_in_one_step() {
    let mut app = app();
    let layer = app.session.active().unwrap().active_layer.unwrap();
    app.run("paint.setSymmetry", json!({"mode":"radial","center":[100,120],"axes":4,"owner":layer.0,"history":true})).unwrap();
    assert!(crate::symmetry_ui::shown_guides(&app).unwrap().next().is_some());
    let before = app.session.active().unwrap().history.past_len();
    testing::press(&mut app, [120., 112.], Modifiers::NONE);
    for at in [[138., 112.], [138., 128.], [120., 128.]] {
        testing::move_to(&mut app, at, Modifiers::NONE);
    }
    let curve = app.canvas_tools.selection.fill_curve.as_ref().unwrap().points();
    let mut projected = Vec::new();
    crate::canvas::symmetry_tips::fill_outlines(&app, curve, |line| projected.push(line[0]));
    assert_eq!(projected.len(), 3);
    assert!(projected.iter().any(|p| (p.x - 80.).abs() < 1. && (p.y - 128.).abs() < 1.));
    assert_eq!(alpha(&app, 70), 0.);
    testing::release(&mut app, [120., 128.], Modifiers::NONE);
    assert!(alpha(&app, 70) > 0.9 && alpha(&app, 130) > 0.9);
    assert_eq!(app.session.active().unwrap().history.past_len(), before + 1);
    app.ui.tool_options.lasso_fill_on_release = false;
    assert!(crate::symmetry_ui::shown_guides(&app).is_none());
}
