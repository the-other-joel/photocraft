//! Creation targets the chosen layer. Preset and Type always edit the selected guide.
use super::*;

#[derive(Clone, PartialEq)]
pub(super) struct Pending {
    pub(super) original: DrawingRuler,
    pub(super) pick: Pick,
}

pub(super) fn add(
    ui: &mut egui::Ui,
    st: &photocraft_engine::DocState,
    editor: &Editor,
    library: &Library,
    choices: &[Entry<Option<Pick>>],
    action: &mut Option<Action>,
) {
    let last = if library.available(&editor.last) { editor.last.clone() } else { Pick::default() };
    let add = SplitButton::new(tl!("Add ruler"), choices)
        .arrow_label(tl!("Add ruler from preset"))
        .tooltip(crate::i18n::fmt(tl!("Add a ruler using {preset}"), &[("preset", last.label())]))
        .enabled(st.doc.drawing_rulers.len() < MAX_RULERS)
        .show(ui);
    if let Some(pick) = add.chosen.flatten().or_else(|| add.activated.then_some(last)) {
        let mut r = library.make(&pick, &st.doc, None);
        r.name = free_name(&st.doc, pick.label());
        r.owner = owner(editor, st);
        *action = Some(Action::Preset(None, Box::new(r)));
    }
}

fn change(doc: &Document, library: &Library, r: &DrawingRuler, pick: &Pick, copy: bool) -> Action {
    let mut next = library.make(pick, doc, Some(r));
    if copy {
        next.name = free_name(doc, pick.label());
        next.enabled = true;
        next.visible = true;
    }
    Action::Preset((!copy).then(|| r.name.clone()), Box::new(next))
}

fn confirm(ui: &mut egui::Ui, doc: &Document, library: &Library, editor: &mut Editor, action: &mut Option<Action>) {
    let Some(pending) = &editor.pending else { return };
    let Pending { original, pick } = pending.as_ref();
    Text::new(crate::i18n::fmt(tl!("Replace your edits to {ruler} with {preset}?"), &[("ruler", &original.name), ("preset", pick.label())])).show(ui);
    let mut cancel = false;
    Row::new().show(ui, |ui, _| {
        if button(ui, tl!("Replace"), true) {
            *action = Some(change(doc, library, original, pick, false));
        }
        cancel = button(ui, tl!("Cancel"), true);
    });
    if button(ui, tl!("Add as new ruler"), doc.drawing_rulers.len() < MAX_RULERS) {
        *action = Some(change(doc, library, original, pick, true));
    }
    if cancel {
        editor.pending = None;
    }
}

pub(super) fn edit(
    ui: &mut egui::Ui,
    doc: &Document,
    r: &DrawingRuler,
    editor: &mut Editor,
    library: &Library,
    choices: &[Entry<Option<Pick>>],
    action: &mut Option<Action>,
) {
    let (current, description) = library.current(r);
    Field::new(tl!("Preset")).enabled(!r.locked).show(ui, |ui, _| {
        let selected =
            Select::new(tl!("Preset"), Bind::given(current.clone()), choices).unlisted_label(description.clone()).searchable().enabled(!r.locked).show(ui);
        if let Some(pick) = selected.events.committed().cloned().flatten() {
            let next = library.make(&pick, doc, Some(r));
            if library.loses_edits(r, &next) {
                editor.pending = Some(Box::new(Pending { original: r.clone(), pick }));
            } else {
                *action = Some(Action::Preset(Some(r.name.clone()), Box::new(next)));
            }
        }
    });
    confirm(ui, doc, library, editor, action);
    if r.geometry.custom.is_empty() {
        let shapes = Shape::ALL.map(|s| Entry::new(s, tl!(s.label())));
        Field::new(tl!("Type")).enabled(!r.locked).show(ui, |ui, _| {
            let selected = Select::new(tl!("Type"), Bind::given(r.geometry.shape), &shapes).searchable().enabled(!r.locked).show(ui);
            if let Some(&next) = selected.events.committed()
                && next != r.geometry.shape
            {
                *action = Some(Action::ChangeType(r.name.clone(), next));
            }
        });
    } else {
        Field::new(tl!("Type")).show(ui, |ui, _| Text::new(tl!("Custom path")).show(ui));
    }
}
