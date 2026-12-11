//! The thumbnail marks and their accessible buttons on the Layers panel.
use craft::behavior::IconId;
use craft::ui::buttons::IconButton;
use craft::ui::contract::Props as _;
use craft::ui::list::ThumbTarget;
use craft::ui::primitives::{IconSpec, paint_icon};
use craft::ui::runtime::{env::Env, inspect::Recorded};
use craft::ui::style::DataColor;
use egui::{IdMap, Rect, Ui, Vec2, pos2};
use photocraft_doc::{Document, LayerId, NamedPath, RulerScope};
use std::collections::HashMap;

use super::{Action, PhotocraftApp, apply, is_straight, json, report};

const ATTACHED: &str = "ruler";
const INHERITED: &str = "symmetry_vertical";

pub(in crate::panels) struct Indicators<'a>(HashMap<LayerId, Vec<&'a NamedPath>>);

impl<'a> Indicators<'a> {
    pub(in crate::panels) fn new(doc: &'a Document) -> Option<Self> {
        let mut owners = HashMap::<LayerId, Vec<&NamedPath>>::new();
        for path in doc.paths.iter().filter(|p| is_straight(p)) {
            if let Some(owner) = path.symmetry.as_ref().and_then(|s| s.ruler.as_ref()).and_then(|r| r.owner) {
                owners.entry(owner).or_default().push(path);
            }
        }
        (!owners.is_empty()).then_some(Self(owners))
    }

    fn first(&self, doc: &Document, id: LayerId) -> Option<&NamedPath> {
        let mut layer = Some(id);
        while let Some(ancestor) = layer {
            if let Some(paths) = self.0.get(&ancestor)
                && let Some(path) = paths
                    .iter()
                    .filter(|p| ancestor == id || p.symmetry.as_ref().and_then(|s| s.ruler.as_ref()).is_some_and(|r| r.scope == RulerScope::Folder))
                    .min_by_key(|p| !p.symmetry.as_ref().is_some_and(|s| s.active))
            {
                return Some(*path);
            }
            layer = doc.layers.index().parent(ancestor);
        }
        None
    }

    /// The shared panel reserves its own thumbnail corner for layer kinds. Use its current
    /// thumbnail and button bounds, in the same coordinate space even for scrolled rows.
    /// Paint only decoration here so ordinary thumbnail clicks, drags and masks keep working.
    pub(in crate::panels) fn paint_badges(&self, ui: &Ui, doc: &Document, buttons: &IdMap<LayerId>, rows: &Recorded) {
        let env = Env::of(ui);
        let theme = crate::theme::Tokens::get(ui.ctx());
        let size = &env.tokens.size.icon;
        let thumb_part = ThumbTarget::First.part();
        let thumbs: Vec<_> = rows.hits.iter().filter(|hit| hit.part == Some(thumb_part)).map(|hit| hit.bounds).collect();
        for button in &rows.elements {
            let Some(&id) = buttons.get(&button.id) else { continue };
            if button.part.is_some() || self.first(doc, id).is_none() {
                continue;
            }
            let Some(thumb) = thumbs.iter().find(|at| at.y_range().contains(button.rect.center().y)) else { continue };
            let occupied = doc.layer(id).is_some_and(|layer| layer.frame.is_some() || super::super::layers_tree::thumb_badge(layer).is_some());
            let side = size.sm.min(thumb.height()).min(thumb.width() * 0.5);
            let left = if occupied { thumb.left() } else { thumb.right() - side };
            let badge = Rect::from_min_size(pos2(left, thumb.top()), Vec2::splat(side));
            if !badge.is_positive() || !ui.is_rect_visible(badge) {
                continue;
            }
            let painter = ui.painter_at(badge);
            painter.rect_filled(badge, theme.radius_sm, theme.field);
            let name = if self.0.contains_key(&id) { ATTACHED } else { INHERITED };
            let icon = IconSpec::svg(IconId::new(name)).data_color(DataColor::new(theme.text));
            let glyph = Rect::from_center_size(badge.center(), Vec2::splat(size.glyph_sm.min(side)));
            paint_icon(&painter, &env.tokens, env.direction, glyph, &icon);
        }
    }

    pub(in crate::panels) fn button(&self, doc: &Document, id: LayerId) -> IconButton<'static> {
        let layer = doc.layer(id).map_or("", |l| l.name.as_str());
        let path = self.first(doc, id);
        let attached = self.0.contains_key(&id);
        let (icon, text) = if attached {
            (ATTACHED, tl!("Symmetry rulers on {layer}"))
        } else if path.is_some() {
            (INHERITED, tl!("Inherited symmetry on {layer}"))
        } else {
            ("plus", tl!("Manage symmetry on {layer}"))
        };
        let mut label = crate::i18n::fmt(text, &[("layer", layer)]);
        if let Some(path) = path {
            label.push_str(" — ");
            label.push_str(&path.name);
        }
        let active = self.0.get(&id).is_some_and(|paths| paths.iter().any(|p| p.symmetry.as_ref().is_some_and(|s| s.active)));
        let mut tip = label.clone();
        if self.0.get(&id).is_some_and(|paths| paths.len() == 1) {
            tip.push('\n');
            tip.push_str(tl!("Shift-click to switch symmetry on or off."));
        }
        IconButton::new(IconId::new(icon)).label(label).tooltip(tip).selected(active).id_salt(("rulers-for-layer", id))
    }

    pub(in crate::panels) fn clicked(app: &mut PhotocraftApp, id: LayerId, shift: bool) {
        let Some(st) = app.session.active() else { return };
        let Some(rows) = Indicators::new(&st.doc) else { return };
        let first = rows.first(&st.doc, id);
        if shift
            && super::symmetry_ui::can_edit(app)
            && app.ui.symmetry_transform.is_none()
            && rows.0.get(&id).is_some_and(|p| p.len() == 1)
            && let Some(path) = first
        {
            let active = path.symmetry.as_ref().is_some_and(|s| s.active);
            let result = apply(app, Action::Configure(path.name.clone(), json!({"active":!active})));
            report(app, result);
            return;
        }
        let path = first.map(|p| p.name.clone());
        if st.active_layer != Some(id) && app.run("layer.select", json!({"layer":id.0,"mode":"replace"})).is_err() {
            return;
        }
        app.ui.selected_path = path;
        let result = crate::panel_docking::show_panel(app, "symmetryRulers", Some(true)).map(|_| ());
        report(app, result);
    }
}

#[cfg(test)]
mod tests {
    use crate::layers_panel_nodes::{H, harness, thumb};
    use craft::layers::ui::tree::LayerPart;
    use egui::{Rect, Shape, TextureId, accesskit::Role};
    use egui_kittest::kittest::Queryable as _;
    use serde_json::json;

    // A thumbnail texture or a folder glyph spans the centre. The ruler glyph fits in the corner.
    fn marked(h: &H, layer: &str) -> bool {
        fn glyph(shape: &Shape, area: Rect) -> bool {
            match shape {
                Shape::Vec(items) => items.iter().any(|s| glyph(s, area)),
                Shape::PaintChunk(items) => items.iter().any(|s| glyph(&s.shape, area)),
                Shape::Mesh(mesh) => mesh.texture_id != TextureId::default() && area.contains_rect(mesh.calc_bounds()),
                _ => false,
            }
        }
        let mut area = thumb(h, layer, LayerPart::Pixels);
        area.min.x = area.center().x;
        h.output().shapes.iter().any(|s| glyph(&s.shape, area.expand(0.5)))
    }

    #[test]
    fn folder_and_inheriting_layer_show_marks_and_support_keyboard_access() {
        let _language = crate::i18n::language_scope(crate::i18n::Lang::EN);
        let mut session = photocraft_engine::Session::new();
        session.execute("file.new", json!({"width": 160, "height": 90})).unwrap();
        session.execute("layer.new.layer", json!({"name": "Details"})).unwrap();
        session.execute("layer.groupLayers", json!({"name": "Arm"})).unwrap();
        let group = session.active().unwrap().active_layer.unwrap();
        session.execute("layer.setExpanded", json!({"layer":group.0,"expanded":true})).unwrap();
        let reply = session.execute("paint.setSymmetry", json!({"mode":"vertical","owner":group.0,"history":true})).unwrap();
        let name = reply["path"].as_str().unwrap();
        let mut h = harness(session);
        assert!(marked(&h, "Arm"));
        assert!(marked(&h, "Details"));
        assert!(!marked(&h, "Background"));
        h.get_by_role_and_label(Role::Button, &format!("Inherited symmetry on Details — {name}")).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Space);
        h.run_steps(4);
        assert!(crate::panel_docking::is_shown(h.state(), "symmetryRulers"));
        assert_eq!(h.state().ui.selected_path.as_deref(), Some(name));
    }
}
