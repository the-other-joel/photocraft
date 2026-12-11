//! Layers' trailing cell. It is only present in documents with attached rulers.
use craft::behavior::IconId;
use craft::ui::buttons::IconButton;
use craft::ui::contract::Props as _;
use photocraft_doc::{Document, LayerId, NamedPath, RulerScope};
use std::collections::HashMap;

use super::{Action, PhotocraftApp, apply, is_straight, json, report};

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
                && let Some(path) =
                    paths.iter().find(|p| ancestor == id || p.symmetry.as_ref().and_then(|s| s.ruler.as_ref()).is_some_and(|r| r.scope == RulerScope::Folder))
            {
                return Some(*path);
            }
            layer = doc.layers.index().parent(ancestor);
        }
        None
    }

    pub(in crate::panels) fn button(&self, doc: &Document, id: LayerId) -> IconButton<'static> {
        let layer = doc.layer(id).map_or("", |l| l.name.as_str());
        let path = self.first(doc, id);
        let attached = self.0.contains_key(&id);
        let (icon, text) = if attached {
            ("ruler", tl!("Symmetry rulers on {layer}"))
        } else if path.is_some() {
            ("symmetry_vertical", tl!("Inherited symmetry on {layer}"))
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
