//! #17383: a Paths row's menu ends with Make Symmetry Path and Disable Symmetry Path after a
//! separator; Make is greyed on the row that is already the active symmetry, Disable while no
//! symmetry is on, and both run their engine command on that row's path.

use craft::draw::ui::paths::PathsEvent;
use craft::ui::menu::MenuRow;

use super::paths_panel::{ADD_SYMMETRY_PATH, DISABLE_SYMMETRY_PATH, MAKE_SYMMETRY_PATH, NEW_RULER, TRANSFORM_RULER, apply, symmetry_entries};
use super::*;
use crate::direct_select::PathRef;

/// A document with two saved paths, "Path 1" and "Path 2".
fn app() -> Box<PhotocraftApp> {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.session.execute("file.new", json!({"width": 200, "height": 200})).unwrap();
    for name in ["Path 1", "Path 2"] {
        app.session.execute("path.set", json!({"name": name, "path": {"subpaths": [{"knots": [[20, 20], [120, 160]]}]}})).unwrap();
    }
    app.sync_views();
    app
}

/// The row menu's app entries for `key`: each entry's command and whether it is enabled; a
/// separator is `("-", false)`.
fn entries(app: &PhotocraftApp, key: &PathRef) -> Vec<(String, bool)> {
    symmetry_entries(app, key)
        .into_iter()
        .map(|row| match row {
            MenuRow::Entry(entry) if entry.is_separator() => ("-".to_owned(), false),
            MenuRow::Entry(entry) => (entry.value().cloned().unwrap_or_default(), entry.is_enabled()),
            other => panic!("only plain entries: {other:?}"),
        })
        .collect()
}

fn source(app: &PhotocraftApp) -> Option<String> {
    app.session.active()?.symmetry.as_ref()?.path_source().map(str::to_owned)
}

#[test]
fn the_entries_follow_a_separator_and_grey_as_the_symmetry_stands() {
    let mut app = app();
    let make = |on: bool| (MAKE_SYMMETRY_PATH.to_owned(), on);
    let disable = |on: bool| (DISABLE_SYMMETRY_PATH.to_owned(), on);
    let separator = ("-".to_owned(), false);
    assert_eq!(entries(&app, &PathRef::Saved(0)), [separator.clone(), make(true), disable(false)], "no symmetry: Disable is grey");

    app.run(MAKE_SYMMETRY_PATH, json!({"name": "Path 1"})).unwrap();
    assert_eq!(entries(&app, &PathRef::Saved(0)), [separator.clone(), make(false), disable(true)], "the active symmetry path greys Make");
    assert_eq!(entries(&app, &PathRef::Saved(1)), [separator.clone(), make(true), disable(true)], "a plain path offers both");

    // An inactive symmetry path offers both too.
    app.run(MAKE_SYMMETRY_PATH, json!({"name": "Path 2"})).unwrap();
    assert_eq!(entries(&app, &PathRef::Saved(0)), [separator, make(true), disable(true)]);
}

#[test]
fn the_entries_run_their_commands_on_the_rows_path() {
    let mut app = app();
    apply(&mut app, PathsEvent::menu(PathRef::Saved(1), MAKE_SYMMETRY_PATH));
    assert_eq!(source(&app).as_deref(), Some("Path 2"), "Make Symmetry Path takes the row the menu was opened on");
    let doc = &app.session.active().unwrap().doc;
    assert!(doc.paths[1].symmetry.as_ref().is_some_and(|sym| sym.active) && doc.paths[1].name == "Path 2", "the path keeps its name and is the active one");

    apply(&mut app, PathsEvent::menu(PathRef::Saved(0), DISABLE_SYMMETRY_PATH));
    assert!(app.session.active().unwrap().symmetry.is_none(), "Disable Symmetry Path turns symmetry off");
    assert_eq!(app.session.active().unwrap().history.undo_label(), Some("Symmetry Path"));
}

#[test]
fn paths_can_add_position_disable_and_reactivate_an_individual_ruler() {
    let mut app = app();
    app.ui.tool = Tool::Brush;
    let first = app.run("paint.setSymmetry", json!({"mode": "horizontal", "history": true})).unwrap();
    let row = |app: &PhotocraftApp, name: &str| PathRef::Saved(app.session.active().unwrap().doc.paths.iter().position(|p| p.name == name).unwrap());
    let horizontal = row(&app, first["path"].as_str().unwrap());
    let offers = |app: &PhotocraftApp, row: &PathRef, id: &str| entries(app, row).contains(&(id.to_owned(), true));
    assert!(offers(&app, &horizontal, NEW_RULER));
    apply(&mut app, PathsEvent::menu(horizontal, NEW_RULER));
    let new_name = app.ui.selected_path.clone().expect("the new ruler is selected");
    let vertical = row(&app, &new_name);
    assert_ne!(horizontal, vertical);
    let visible = |app: &PhotocraftApp| crate::symmetry_ui::shown_guides(app).unwrap().map(|(name, _)| name.unwrap().to_owned()).collect::<Vec<_>>();
    assert!(crate::symmetry_ui::in_box(&app));
    assert_eq!(visible(&app), [first["path"].as_str().unwrap()], "the box draws the new ruler");
    crate::transform_tool::cancel(&mut app);
    assert_eq!(visible(&app).len(), 2);

    assert!(!offers(&app, &PathRef::Saved(0), DISABLE_SYMMETRY_PATH), "an unrelated path cannot turn the group off");
    assert!(offers(&app, &horizontal, TRANSFORM_RULER));
    apply(&mut app, PathsEvent::menu(horizontal, TRANSFORM_RULER));
    assert_eq!(visible(&app), [new_name.as_str()], "the box frames the row that opened the menu");
    crate::transform_tool::cancel(&mut app);

    apply(&mut app, PathsEvent::menu(horizontal, DISABLE_SYMMETRY_PATH));
    assert_eq!(app.session.active().unwrap().symmetry.as_ref().unwrap().bound_path(), Some(new_name.as_str()));
    assert!(offers(&app, &horizontal, ADD_SYMMETRY_PATH));
    apply(&mut app, PathsEvent::menu(horizontal, ADD_SYMMETRY_PATH));
    assert_eq!(visible(&app).len(), 2);
    assert!(!crate::symmetry_ui::in_box(&app));

    app.run("paint.symmetryHide", json!({"hidden": true})).unwrap();
    assert!(crate::symmetry_ui::shown_guides(&app).is_none());
    let doc = app.session.active().unwrap().doc.id;
    assert!(overlay::overlay_paths(&app, doc).is_empty(), "no selected path left over the hidden guides");
    app.run("paint.symmetryHide", json!({"hidden": false})).unwrap();
    assert_eq!(visible(&app).len(), 2);

    app.ui.selected_path = Some(new_name.clone());
    apply(&mut app, PathsEvent::menu(horizontal, DISABLE_SYMMETRY_PATH));
    app.run("paint.symmetryHide", json!({"hidden": true})).unwrap();
    assert!(overlay::overlay_paths(&app, doc).is_empty(), "the last remaining ruler can be hidden too");
    apply(&mut app, PathsEvent::menu(horizontal, ADD_SYMMETRY_PATH));
    apply(&mut app, PathsEvent::menu(vertical, DISABLE_SYMMETRY_PATH));
    assert!(overlay::overlay_paths(&app, doc).is_empty(), "the disabled ruler is no longer targeted");
}

/// A layer's path is the symmetry only on the layer it was taken from: with another layer's vector
/// mask active, that row offers Make Symmetry Path.
#[test]
fn a_layer_row_is_the_symmetry_only_for_the_layer_it_was_taken_from() {
    let mut app = app();
    let mask = json!({"subpaths": [{"knots": [[30, 0], [30, 80]]}]});
    let layer = |app: &mut PhotocraftApp, name: &str| {
        app.session.execute("layer.new.layer", json!({"name": name})).unwrap();
        app.session.execute("layer.vectorMask.add", json!({"path": mask.clone()})).unwrap();
        app.session.active().unwrap().active_layer.unwrap()
    };
    let a = layer(&mut app, "A");
    app.run(MAKE_SYMMETRY_PATH, json!({"name": "layer"})).unwrap();
    let b = layer(&mut app, "B");
    let make = |app: &PhotocraftApp, id: photocraft_doc::LayerId| entries(app, &PathRef::Layer(id.0))[1].1;
    assert!(make(&app, b), "layer B's path is not the symmetry");
    app.session.execute("layer.select", json!({"layer": a.0, "mode": "replace"})).unwrap();
    assert!(!make(&app, a), "layer A's path is");
}
