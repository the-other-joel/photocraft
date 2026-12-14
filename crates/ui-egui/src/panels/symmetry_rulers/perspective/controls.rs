use super::*;

#[derive(Default)]
pub(super) struct NumericEdit {
    pub(super) coalesce: Option<String>,
    pub(super) seen: bool,
    pub(super) ended: bool,
    pub(super) cancelled: bool,
}

pub(super) fn number(ui: &mut egui::Ui, label: &'static str, value: &mut f64, lo: f64, hi: f64, edit: &mut NumericEdit) -> bool {
    let old = *value;
    Field::new(label).show(ui, |ui, _| {
        let bounds = lo..=hi;
        let field = NumberField::new(label, Bind::given(Some(old))).range(bounds.clone());
        let field = if hi - lo <= 720. { field.popup_slider(bounds) } else { field };
        let out = field.show(ui).edit;
        for event in &out.events {
            use craft::behavior::EditEvent;
            let next = event.landed().copied().flatten();
            let ended = matches!(event, EditEvent::Commit { .. } | EditEvent::Cancel { .. } | EditEvent::Set { .. });
            if next.is_none() && !ended {
                continue;
            }
            let key = crate::history_keys::coalesce(&format!("perspective-ruler:{}", out.response.id.value()), event);
            if next.is_some_and(|n| n != *value) || !edit.seen || edit.coalesce == key {
                *edit = NumericEdit { coalesce: key, seen: true, ended, cancelled: matches!(event, EditEvent::Cancel { .. }) && next.is_some() };
            }
            if let Some(next) = next {
                *value = next;
            }
        }
    });
    *value != old
}

pub(super) fn text_input(ui: &mut egui::Ui, label: &'static str, value: &mut String) {
    Field::new(label).show(ui, |ui, _| {
        if let Some(next) = TextField::new(label, Bind::given(value.clone())).select_on_focus().submits().limit(256).show(ui).events.committed() {
            value.clone_from(next);
        }
    });
}
