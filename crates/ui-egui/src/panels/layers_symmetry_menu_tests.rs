//! Exercise the Layers context menu with no rulers or ruler panel open.

use crate::layers_panel_nodes::{H, click, harness, layer_id, menu_item, name_point, right_click, thumb};
use craft::layers::ui::tree::LayerPart;
use egui::accesskit::Role;
use egui::{Key, Modifiers, Pos2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use photocraft_engine::{Session, symmetry_cmds::ruler_parent};
use serde_json::json;

fn add(h: &mut H, at: Pos2, direction: &str) -> String {
    right_click(h, at);
    let menu = menu_item(h, "Add Ruler").unwrap_or_else(|| {
        let items = [Role::MenuItem, Role::MenuItemCheckBox]
            .into_iter()
            .flat_map(|role| h.query_all_by_role(role))
            .filter_map(|node| node.accesskit_node().label().map(|label| label.to_string()))
            .collect::<Vec<_>>();
        panic!("missing Add Ruler for {direction} at {at:?}, menu items {items:?}, status {}", h.state().ui.status);
    });
    click(h, menu, Modifiers::NONE);
    let choice = menu_item(h, direction).expect("a straight mirror choice");
    click(h, choice, Modifiers::NONE);
    assert!(crate::symmetry_ui::in_box(h.state()), "{}", h.state().ui.status);
    let name = h.state().ui.selected_path.clone().unwrap();
    h.key_press(Key::Enter);
    h.run_steps(6);
    assert!(!crate::symmetry_ui::in_box(h.state()), "Enter finishes the {direction} ruler placement");
    assert!(!h.state().dialog_open(), "Enter must not also open Layer Style");
    name
}

#[test]
fn a_folder_name_and_layer_thumbnail_add_rulers_to_the_clicked_owners() {
    let _language = crate::i18n::language_scope(crate::i18n::Lang::EN);
    let mut s = Session::new();
    s.execute("prefs.set", json!({"path":"general.automaticallyCheckUpdates","value":false})).unwrap();
    s.execute("file.new", json!({"width": 200, "height": 140})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Details"})).unwrap();
    s.execute("layer.groupLayers", json!({"name": "Arm"})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Other"})).unwrap();
    let mut h = harness(s);
    let folder = layer_id(h.state(), "Arm");
    let layer = layer_id(h.state(), "Details");
    let at = name_point(&h, "Arm");
    let parent = add(&mut h, at, "Vertical");
    let at = thumb(&h, "Details", LayerPart::Pixels).center();
    let child = add(&mut h, at, "Horizontal");
    assert_eq!(h.state().session.active().unwrap().active_layer, Some(layer));

    let doc = &h.state().session.active().unwrap().doc;
    assert_eq!(ruler_parent(doc, &child), Some(parent.clone()));
    for (name, owner, mode) in [(parent, folder, "vertical"), (child, layer, "horizontal")] {
        let symmetry = doc.paths.iter().find(|path| path.name == name).unwrap().symmetry.as_ref().unwrap();
        assert_eq!(symmetry.ruler.as_ref().unwrap().owner, Some(owner));
        assert_eq!(symmetry.preset.as_deref(), Some(mode));
    }
}

#[test]
fn live_folder_menu_and_counter_open_an_editable_source_but_paint_layers_have_no_live_menu() {
    let _language = crate::i18n::language_scope(crate::i18n::Lang::EN);
    let mut s = Session::new();
    s.execute("prefs.set", json!({"path":"general.automaticallyCheckUpdates","value":false})).unwrap();
    s.execute("file.new", json!({"width": 200, "height": 140})).unwrap();
    s.execute("layer.new.layer", json!({"name":"Details"})).unwrap();
    s.execute("layer.groupLayers", json!({"name":"Arm"})).unwrap();
    let folder = s.active().unwrap().active_layer.unwrap();
    let result = s.execute("paint.setSymmetry", json!({"mode":"vertical","owner":folder.0,"history":true})).unwrap();
    let name = result["path"].as_str().unwrap();
    s.execute("layer.new.layer", json!({"name":"Other"})).unwrap();
    let mut h = harness(s);
    let at = name_point(&h, "Other");
    right_click(&mut h, at);
    assert!(menu_item(&h, "Add Ruler").is_some());
    assert!(menu_item(&h, "Live Symmetry").is_none());
    // The tall menu can open with Add Ruler under the pointer. Escape then
    // closes its submenu first, leaving the layer menu over the folder.
    h.key_press(Key::Escape);
    h.run_steps(5);
    if menu_item(&h, "Add Ruler").is_some() {
        h.key_press(Key::Escape);
        h.run_steps(5);
    }
    assert!(menu_item(&h, "Add Ruler").is_none(), "the paint layer menu must close before targeting the folder");

    let at = name_point(&h, "Arm");
    right_click(&mut h, at);
    for item in ["Live Symmetry", "Enable Live Symmetry"] {
        let at = menu_item(&h, item).unwrap_or_else(|| panic!("missing {item} in the folder menu"));
        click(&mut h, at, Modifiers::NONE);
    }
    h.run_steps(4);
    let doc = &h.state().session.active().unwrap().doc;
    assert_eq!(photocraft_doc::live_symmetry::placements(doc, folder).unwrap().len(), 2);
    h.get_by_role_and_label(Role::Button, &format!("+1 live reflection on Arm — {name}")).focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(5);
    assert_eq!(h.state().session.active().unwrap().active_layer, Some(folder));
    let toggle = h.get_by_role_and_label(Role::CheckBox, "Live symmetry");
    assert_eq!(toggle.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True));
    toggle.focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(4);
    let doc = &h.state().session.active().unwrap().doc;
    assert!(doc.layer(folder).unwrap().live_symmetry.is_none());
    assert!(doc.paths.iter().any(|p| p.name == name && p.symmetry.as_ref().is_some_and(|s| s.active)));
}
