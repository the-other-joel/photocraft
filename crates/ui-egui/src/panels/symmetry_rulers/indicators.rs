//! A single native icon at the end of a row that uses symmetry.
use craft::behavior::{IconId, Input, Metrics, Proposal, Sense};
use craft::ui::buttons::IconButton;
use craft::ui::contract::{Common, Component, Cx, MeasureCx, NoValue, Outcome, PaintUi, Props, Role};
use craft::ui::primitives::IconSpec;
use craft::ui::style::{ComponentStyle, GlyphRole, StyleColor, StyleCx};
use egui::{Response, Vec2};
use photocraft_doc::{Document, LayerId, NamedPath, RulerScope, live_symmetry};
use std::collections::HashMap;

use super::{Action, PhotocraftApp, apply, is_ruler, json, live, report};

const ATTACHED: &str = "ruler";
const MIRROR: &str = "painting_symmetry";

struct Indicator {
    icon: &'static str,
    label: String,
    tip: String,
    state: String,
}

impl Indicator {
    // The layer owns selection. Selecting the button itself would add a second
    // background and report a toggle to accessibility clients.
    fn button(&self, selected: bool, style: &RulerSlotStyle) -> IconButton<'static> {
        let mut icon = IconSpec::svg(IconId::new(self.icon));
        if selected {
            icon = icon.color(style.on_selected);
        }
        IconButton::new(icon).glyphs(GlyphRole::Tool)
    }
}

/// LayersPanel requests a field on every row. An inert field leaves the whole
/// row to the layer, including its hit area and place in the keyboard order.
#[derive(Component, Props)]
pub(in crate::panels) struct RulerSlot {
    #[common]
    common: Common,
    indicator: Option<Indicator>,
    row_selected: bool,
    click: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, ComponentStyle)]
#[non_exhaustive]
pub(in crate::panels) struct RulerSlotStyle {
    #[style(metrics)]
    metrics: Metrics,
    on_selected: StyleColor,
}

pub(in crate::panels) struct RulerClick {
    response: Response,
    pub(in crate::panels) shift: Option<bool>,
}

impl Outcome for RulerClick {
    type Value = NoValue;
    fn response(&self) -> &Response {
        &self.response
    }
}

impl Component for RulerSlot {
    const ROLE: Role = Role::None;
    const INPUT: Input = Input::Display;
    const PARTS: bool = false;
    const STOPS: bool = false;
    const OVERLAYS: bool = false;
    type Style = RulerSlotStyle;
    type Output = RulerClick;

    fn style(cx: &StyleCx<'_>, _: RulerSlotStyleKey) -> RulerSlotStyle {
        RulerSlotStyle { metrics: Metrics::new(), on_selected: cx.color(cx.tokens.color.text.on_selected) }
    }
    fn inert(&self) -> bool {
        self.indicator.is_none()
    }
    fn sense(&self) -> Sense {
        Sense::empty()
    }
    fn measure(&mut self, cx: &MeasureCx<'_, Self>) -> Vec2 {
        self.indicator.as_ref().map_or(Vec2::ZERO, |item| cx.child("indicator", &mut item.button(self.row_selected, cx.style), Proposal::Ideal))
    }
    fn paint(&mut self, ui: &mut PaintUi<'_>, cx: &Cx<'_, Self>) {
        if let Some(item) = self.indicator.take() {
            let button = item.button(self.row_selected, cx.style).label(item.label).tooltip(item.tip).description(item.state);
            let shown = ui.child("indicator", cx.rect, button);
            self.click = shown.clicked().then_some(shown.mods.shift);
        }
    }
    fn finish(self, cx: Cx<'_, Self>) -> RulerClick {
        RulerClick { response: cx.response.clone(), shift: self.click }
    }
}

pub(in crate::panels) struct Indicators<'a>(HashMap<LayerId, Vec<&'a NamedPath>>);

impl<'a> Indicators<'a> {
    pub(in crate::panels) fn new(doc: &'a Document) -> Option<Self> {
        let mut owners = HashMap::<LayerId, Vec<&NamedPath>>::new();
        for path in doc.paths.iter().filter(|p| is_ruler(p)) {
            if let Some(owner) = path.symmetry.as_ref().and_then(|s| s.ruler.as_ref()).and_then(|r| r.owner) {
                owners.entry(owner).or_default().push(path);
            }
        }
        (!owners.is_empty() || live_symmetry::any(doc)).then_some(Self(owners))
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

    pub(in crate::panels) fn slot(&self, doc: &Document, id: LayerId, row_selected: bool) -> RulerSlot {
        RulerSlot { common: Common::new(), indicator: self.indicator(doc, id), row_selected, click: None }.id_salt(("rulers-for-layer", id))
    }

    fn indicator(&self, doc: &Document, id: LayerId) -> Option<Indicator> {
        let layer = doc.layer(id).map_or("", |l| l.name.as_str());
        let live = live::resolve(doc, id);
        let path = live.as_ref().map_or_else(|| self.first(doc, id), |v| v.axis);
        let count = live.as_ref().map(|v| v.placements.len().saturating_sub(1));
        let attached = self.0.contains_key(&id);
        let (icon, text) = if let Some(count) = count {
            (MIRROR, if count == 1 { tl!("{count} live reflection on {layer}") } else { tl!("{count} live reflections on {layer}") })
        } else if attached {
            (ATTACHED, tl!("Symmetry rulers on {layer}"))
        } else if path.is_some() {
            (MIRROR, tl!("Inherited symmetry on {layer}"))
        } else {
            return None;
        };
        let badge = count.map_or_else(String::new, |count| format!("+{count}"));
        let mut label = crate::i18n::fmt(text, &[("count", &badge), ("layer", layer)]);
        if let Some(path) = path {
            label.push_str(" — ");
            label.push_str(&path.name);
        }
        let state = if path.is_some_and(|p| p.symmetry.as_ref().is_some_and(|s| s.active)) { tl!("Active") } else { tl!("Inactive") };
        let mut tip = format!("{label}\n{state}");
        if let Some(preset) = path.and_then(live_symmetry::preset) {
            tip.push_str(" · ");
            tip.push_str(super::mode_name(preset.mode));
            if preset.has_axes() {
                tip.push_str(&format!(" × {}", preset.axes));
            }
        }
        if let Some(err) = live.as_ref().and_then(|v| v.error.as_deref()) {
            tip.push('\n');
            tip.push_str(tl!(err));
        } else if live.is_some() {
            tip.push('\n');
            tip.push_str(tl!("Open Symmetry Rulers to manage live symmetry."));
        } else if self.0.get(&id).is_some_and(|paths| paths.len() == 1) {
            tip.push('\n');
            tip.push_str(tl!("Shift-click to switch symmetry on or off."));
        }
        Some(Indicator { icon, label, tip, state: state.to_owned() })
    }

    pub(in crate::panels) fn clicked(app: &mut PhotocraftApp, id: LayerId, shift: bool) {
        let Some(st) = app.session.active() else { return };
        let rows = Indicators::new(&st.doc);
        let live = live::resolve(&st.doc, id);
        let first = live.as_ref().map_or_else(|| rows.as_ref().and_then(|r| r.first(&st.doc, id)), |v| v.axis);
        if shift
            && live.is_none()
            && super::can_edit(app)
            && rows.as_ref().and_then(|r| r.0.get(&id)).is_some_and(|p| p.len() == 1)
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
        super::set_drawing_tab(app, false);
        let result = crate::panel_docking::show_panel(app, "symmetryRulers", Some(true)).map(|_| ());
        report(app, result);
    }
}

#[cfg(test)]
mod tests {
    use crate::layers_panel_nodes::{H, harness, row, thumb};
    use craft::layers::ui::tree::LayerPart;
    use egui::{Rect, Shape, TextureId, accesskit::Role};
    use egui_kittest::kittest::Queryable as _;
    use serde_json::json;

    fn marked(h: &H, area: Rect) -> bool {
        fn glyph(shape: &Shape, area: Rect) -> bool {
            match shape {
                Shape::Vec(items) => items.iter().any(|s| glyph(s, area)),
                Shape::PaintChunk(items) => items.iter().any(|s| glyph(&s.shape, area)),
                Shape::Mesh(mesh) => mesh.texture_id != TextureId::default() && area.contains_rect(mesh.calc_bounds()),
                _ => false,
            }
        }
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
        for (layer, label) in [("Arm", "Symmetry rulers on Arm"), ("Details", "Inherited symmetry on Details")] {
            let icon = h.get_by_role_and_label(Role::Button, &format!("{label} — {name}")).rect();
            assert!(row(&h, layer).contains(icon.center()));
            assert!(icon.left() > thumb(&h, layer, LayerPart::Pixels).right());
            assert!(marked(&h, icon), "missing {layer} indicator");
        }
        // A second mark used to cover the corner of the thumbnail.
        for layer in ["Arm", "Details", "Background"] {
            let mut corner = thumb(&h, layer, LayerPart::Pixels);
            corner.min.x = corner.center().x;
            assert!(!marked(&h, corner), "unexpected mark on {layer} thumbnail");
        }
        assert!(h.query_by_role_and_label(Role::Button, "Manage symmetry on Background").is_none());
        h.get_by_role_and_label(Role::Button, &format!("Inherited symmetry on Details — {name}")).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Space);
        h.run_steps(4);
        assert!(crate::panel_docking::is_shown(h.state(), "symmetryRulers"));
        assert_eq!(h.state().ui.selected_path.as_deref(), Some(name));
    }
}
