//! The active geometry determines which parameters have an effect. Advanced
//! settings can be pinned to keep them available in the compact view.
use super::*;
use photocraft_geom::drawing::{MAX_MODIFIERS, Mode, Modifier, ModifierKind};

const COORD: f64 = 1_000_000.0;

fn number(ui: &mut egui::Ui, label: &'static str, value: &mut f64, lo: f64, hi: f64, edit: &mut NumericEdit) -> bool {
    numeric_field(ui, label, value, lo, hi, false, edit)
}

pub(super) fn integer(ui: &mut egui::Ui, label: &'static str, mut n: f64, lo: f64, hi: f64, edit: &mut NumericEdit) -> f64 {
    numeric_field(ui, label, &mut n, lo, hi, true, edit);
    n.round()
}

fn numeric_field(ui: &mut egui::Ui, label: &'static str, value: &mut f64, lo: f64, hi: f64, integer: bool, edit: &mut NumericEdit) -> bool {
    let old = *value;
    Field::new(label).show(ui, |ui, _| {
        let bounds = lo..=hi;
        let field = NumberField::new(label, Bind::given(Some(old))).range(bounds.clone());
        let field = if hi - lo <= 720.0 && hi > lo { field.popup_slider(bounds) } else { field };
        let field = if integer { field.step(1.0).max_decimals(0).commit_decimals(0) } else { field };
        let out = field.show(ui).edit;
        for event in &out.events {
            use craft::behavior::EditEvent;
            let next = event.landed().copied().flatten();
            let ended = matches!(event, EditEvent::Commit { .. } | EditEvent::Cancel { .. } | EditEvent::Set { .. });
            if next.is_none() && !ended {
                continue;
            }
            let key = crate::history_keys::coalesce(&format!("drawing-ruler:{}", out.response.id.value()), event);
            // A field committing its unchanged value on blur must not replace
            // another field's live edit. Host/Undo cancellations end the gesture
            // without restoring a stale value (they carry no landed value).
            if next.is_some_and(|n| n != *value) || !edit.seen || edit.coalesce == key {
                // The widget id includes the document, ruler and field. A new
                // gesture starts a new undo step; Escape restores its value.
                *edit = NumericEdit { coalesce: key, seen: true, ended, cancelled: matches!(event, EditEvent::Cancel { .. }) && next.is_some() };
            }
            if let Some(next) = next {
                *value = next;
            }
        }
    });
    old != *value
}

fn percent(ui: &mut egui::Ui, label: &'static str, value: &mut f64, lo: f64, hi: f64, edit: &mut NumericEdit) {
    let mut n = *value * 100.0;
    if number(ui, label, &mut n, lo * 100.0, hi * 100.0, edit) {
        *value = n / 100.0;
    }
}

fn point(ui: &mut egui::Ui, labels: [&'static str; 2], p: &mut [f64; 2], edit: &mut NumericEdit) {
    for (label, value) in labels.into_iter().zip(p) {
        number(ui, label, value, -COORD, COORD, edit);
    }
}

fn attachment(ui: &mut egui::Ui, doc: &Document, r: &mut DrawingRuler) {
    let mut owners = vec![Entry::new(None, tl!("Entire document"))];
    owners.extend(doc.walk().into_iter().map(|(_, depth, layer)| {
        let icon = if matches!(layer.content, LayerContent::Group(_)) { "folder" } else { "layers" };
        Entry::new(Some(layer.id), format!("{}{}", "  ".repeat(depth.min(10)), layer.name)).icon(IconId::new(icon))
    }));
    if let Some(owner) = picker(ui, tl!("Attach to"), r.owner, &owners) {
        r.owner = owner;
    }
}

fn dimensions(ui: &mut egui::Ui, g: &mut Geometry, ratio: &mut bool, gesture: Option<&NumericGesture>, edit: &mut NumericEdit) {
    let shape = g.custom.is_empty().then_some(g.shape);
    let circle = shape == Some(Shape::Circle);
    let height = !matches!(shape, Some(Shape::Line | Shape::Circle | Shape::Wave));
    if height {
        check(ui, tl!("Keep proportions"), ratio);
    }
    let current_aspect = g.height / g.width;
    let aspect = |edit: &NumericEdit| {
        gesture.filter(|g| edit.coalesce.as_ref() == Some(&g.key)).map_or(current_aspect, |g| g.before.geometry.height / g.before.geometry.width)
    };
    let width_label = match shape {
        Some(Shape::Circle) => tl!("Diameter (px)"),
        Some(Shape::Line) => tl!("Length (px)"),
        _ => tl!("Width (px)"),
    };
    if number(ui, width_label, &mut g.width, 0.01, COORD, edit) {
        if circle {
            g.height = g.width;
        } else if height && *ratio {
            g.height = (g.width * aspect(edit)).clamp(0.01, COORD);
        }
    }
    if height && number(ui, tl!("Height (px)"), &mut g.height, 0.01, COORD, edit) && *ratio {
        g.width = (g.height / aspect(edit)).clamp(0.01, COORD);
    }
    number(ui, tl!("Rotation (°)"), &mut g.rotation, -COORD, COORD, edit);
}

/// Collect only settings that apply to the selected shape and stroke mode.
/// Keys are stable across languages. The labels can change freely.
struct Extras<'a> {
    advanced: bool,
    pins: &'a mut Vec<String>,
    choices: Vec<(&'static str, &'static str)>,
}

impl Extras<'_> {
    fn show(&mut self, key: &'static str, label: &'static str) -> bool {
        self.choices.push((key, label));
        self.advanced || self.pins.iter().any(|s| s == key)
    }
    fn edit(&mut self, ui: &mut egui::Ui) {
        if !self.advanced {
            return;
        }
        Section::new(tl!("Pin settings")).initially_open(false).show(ui, |ui, _| {
            Text::new(tl!("Pinned settings stay visible when Advanced is off.")).show(ui);
            for &(key, label) in &self.choices {
                let was = self.pins.iter().any(|s| s == key);
                let mut pinned = was;
                check(ui, label, &mut pinned);
                if was != pinned {
                    if pinned {
                        self.pins.push(key.into());
                    } else {
                        self.pins.retain(|s| s != key);
                    }
                }
            }
        });
    }
}

fn parameters(ui: &mut egui::Ui, g: &mut Geometry, extra: &mut Extras<'_>, edit: &mut NumericEdit) {
    use Shape::*;
    let shape = g.custom.is_empty().then_some(g.shape);
    if let Some(s) = shape {
        match s {
            Line | Rectangle | RoundedRectangle => {}
            Circle | Ellipse | Arc => {
                if s == Arc || extra.show("arc", tl!("Arc angles")) {
                    number(ui, tl!("Start (°)"), &mut g.start, -360., 360., edit);
                    number(ui, tl!("Sweep (°)"), &mut g.sweep, -360., 360., edit);
                }
            }
            Polygon | Star | Gear | Flower => {
                let count = match s {
                    Star => tl!("Points"),
                    Gear => tl!("Teeth"),
                    Flower => tl!("Petals"),
                    _ => tl!("Sides"),
                };
                g.count = integer(ui, count, f64::from(g.count), 3., 128., edit) as u32;
                if s != Polygon {
                    percent(ui, tl!("Inner radius (%)"), &mut g.inner, 0.01, 1., edit);
                    if matches!(s, Star | Gear) && (s == Gear || extra.show("plateaus", tl!("Tip and root widths"))) {
                        percent(ui, tl!("Tip width (%)"), &mut g.tip, 0., 1. - g.root, edit);
                        percent(ui, tl!("Root width (%)"), &mut g.root, 0., 1. - g.tip, edit);
                    }
                    if extra.show("skew", tl!("Skew")) {
                        percent(ui, tl!("Skew (%)"), &mut g.skew, -1., 1., edit);
                    }
                    if s == Flower && extra.show("phase", tl!("Phase")) {
                        number(ui, tl!("Phase (°)"), &mut g.phase, -360., 360., edit);
                    }
                }
            }
            Spiral => {
                number(ui, tl!("Turns"), &mut g.turns, 0.1, 64., edit);
                number(ui, tl!("Growth"), &mut g.growth, 0.1, 8., edit);
                if extra.show("start", tl!("Start angle")) {
                    number(ui, tl!("Start (°)"), &mut g.start, -360., 360., edit);
                }
            }
            Wave => {
                number(ui, tl!("Amplitude (px)"), &mut g.amplitude, 0., 100_000., edit);
                number(ui, tl!("Cycles"), &mut g.frequency, 0.1, 128., edit);
                if extra.show("phase", tl!("Phase")) {
                    number(ui, tl!("Phase (°)"), &mut g.phase, -360., 360., edit);
                }
            }
        }
    }
    if shape == Some(RoundedRectangle) || (matches!(shape, None | Some(Rectangle | Polygon | Star | Gear)) && extra.show("corner", tl!("Corner radius"))) {
        number(ui, tl!("Corner (px)"), &mut g.corner, 0., 100_000., edit);
    }
    let full = matches!(shape, Some(Circle | Ellipse | Arc)) && g.sweep.abs() == 360.;
    if !full && shape != Some(Line) && (shape.is_none() || shape == Some(Arc) || extra.show("closed", tl!("Close path"))) {
        check(ui, tl!("Close path"), &mut g.closed);
    }
}

fn stroke(ui: &mut egui::Ui, c: &mut photocraft_geom::drawing::Constraint, pivot: &mut Option<[f64; 2]>, g: &Geometry, edit: &mut NumericEdit) {
    let choices = [Entry::new(Mode::Along, tl!("Along ruler")), Entry::new(Mode::Perpendicular, tl!("Perpendicular")), Entry::new(Mode::Radial, tl!("Radial"))];
    if let Some(mode) = picker(ui, tl!("Direction"), c.mode, &choices) {
        c.mode = mode;
    }
    let along = c.mode == Mode::Along;
    if along {
        check(ui, tl!("Parallel"), &mut c.parallel);
        if c.parallel {
            Checkbox::new(Bind::bound(&mut c.proportional))
                .label(tl!("Scale from pivot"))
                .tooltip(tl!("Preserve the shape's proportions when drawing concentric copies."))
                .show(ui);
        }
        if !closed(g) {
            check(ui, tl!("Extend ends"), &mut c.extend);
            if c.parallel && c.proportional {
                Text::new(tl!("Start where a ray from the pivot crosses the ruler. Set an off-line pivot for straight lines.")).show(ui);
            }
        }
    }
    if c.mode == Mode::Radial {
        number(ui, tl!("Bend (°)"), &mut c.bend, -360., 360., edit);
        Text::new(tl!("Use zero for straight rays.")).show(ui);
    }
    if c.mode == Mode::Radial || (along && c.parallel && c.proportional) {
        let mut custom = pivot.is_some();
        check(ui, tl!("Custom pivot"), &mut custom);
        if custom {
            point(ui, [tl!("Pivot X (px)"), tl!("Pivot Y (px)")], pivot.get_or_insert(g.center), edit);
        } else {
            *pivot = None;
        }
    }
    percent(ui, tl!("Strength (%)"), &mut c.strength, 0., 1., edit);
    number(ui, tl!("Distance (px)"), &mut c.distance, 0., COORD, edit);
    Text::new(tl!("Zero snaps from anywhere.")).show(ui);
}

fn modifiers(ui: &mut egui::Ui, items: &mut Vec<Modifier>, edit: &mut NumericEdit) {
    let choices = [(ModifierKind::Wave, tl!("Wave")), (ModifierKind::Twist, tl!("Twist")), (ModifierKind::Taper, tl!("Taper"))];
    Row::new().show(ui, |ui, _| {
        for (kind, label) in choices {
            if button(ui, label, items.len() < MAX_MODIFIERS) {
                items.push(Modifier::new(kind));
            }
        }
    });
    let n = items.len();
    let mut reorder = None;
    let mut remove = None;
    for (i, item) in items.iter_mut().enumerate() {
        with_env(
            ui,
            |env| env.id_salt = Some(egui::Id::unique(("drawing-modifier", i))),
            |ui| {
                let label = match item.kind {
                    ModifierKind::Wave => tl!("Wave"),
                    ModifierKind::Twist => tl!("Twist"),
                    ModifierKind::Taper => tl!("Taper"),
                };
                Row::new().show(ui, |ui, _| {
                    check(ui, label, &mut item.enabled);
                    if button(ui, tl!("Up"), i > 0) {
                        reorder = Some((i, i - 1));
                    }
                    if button(ui, tl!("Down"), i + 1 < n) {
                        reorder = Some((i, i + 1));
                    }
                    if IconButton::new(IconId::new("trash")).label(tl!("Remove modifier")).tooltip(tl!("Remove modifier")).show(ui).clicked() {
                        remove = Some(i);
                    }
                });
                match item.kind {
                    ModifierKind::Wave => {
                        number(ui, tl!("Amplitude (px)"), &mut item.amount, -100_000., 100_000., edit);
                        number(ui, tl!("Cycles"), &mut item.frequency, 0.1, 128., edit);
                        number(ui, tl!("Phase (°)"), &mut item.phase, -360., 360., edit);
                    }
                    ModifierKind::Twist => {
                        number(ui, tl!("Angle (°)"), &mut item.amount, -3600., 3600., edit);
                    }
                    ModifierKind::Taper => percent(ui, tl!("Amount (%)"), &mut item.amount, -1., 1., edit),
                }
            },
        );
    }
    if let Some(i) = remove {
        items.remove(i);
    } else if let Some((from, to)) = reorder {
        items.swap(from, to);
    }
}

pub(super) fn identity(ui: &mut egui::Ui, r: &mut DrawingRuler) {
    if r.locked {
        Field::new(tl!("Name")).show(ui, |ui, _| Text::new(r.name.clone()).show(ui));
    } else {
        text_input(ui, tl!("Name"), &mut r.name, 256);
    }
    Row::new().show(ui, |ui, _| {
        Checkbox::new(Bind::bound(&mut r.enabled)).label(tl!("Snap")).tooltip(tl!("Hold Shift at the start of a stroke to bypass snapping.")).show(ui);
        Checkbox::new(Bind::bound(&mut r.visible)).label(tl!("Show")).tooltip(tl!("Hidden or transparent rulers still snap.")).show(ui);
        check(ui, tl!("Lock"), &mut r.locked);
    });
}

pub(super) fn actions(ui: &mut egui::Ui, doc: &Document, r: &mut DrawingRuler, action: &mut Option<Action>) {
    Row::new().show(ui, |ui, _| {
        if button(ui, tl!("Adjust on canvas"), true) {
            *action = Some(Action::Adjust(r.name.clone()));
        }
        if IconButton::new(IconId::new("trash")).label(tl!("Delete drawing ruler")).tooltip(tl!("Delete drawing ruler")).show(ui).clicked() {
            *action = Some(Action::Remove(r.name.clone()));
        }
    });
    attachment(ui, doc, r);
}

pub(super) fn properties(ui: &mut egui::Ui, r: &mut DrawingRuler, editor: &mut Editor, edit: &mut NumericEdit) {
    if r.locked {
        return;
    }
    check(ui, tl!("Advanced"), &mut editor.advanced);
    let mut extra = Extras { advanced: editor.advanced, pins: &mut r.pins, choices: vec![] };
    Section::new(tl!("Geometry")).initially_open(true).show(ui, |ui, _| {
        dimensions(ui, &mut r.geometry, &mut editor.ratio, editor.gesture.as_ref(), edit);
        parameters(ui, &mut r.geometry, &mut extra, edit);
        if extra.show("center", tl!("Center position")) {
            point(ui, [tl!("Center X (px)"), tl!("Center Y (px)")], &mut r.geometry.center, edit);
        }
    });
    Section::new(tl!("Stroke")).initially_open(true).show(ui, |ui, _| {
        stroke(ui, &mut r.constraint, &mut r.pivot, &r.geometry, edit);
    });
    Section::new(tl!("Modifiers")).initially_open(false).show(ui, |ui, _| modifiers(ui, &mut r.geometry.modifiers, edit));
    extra.edit(ui);
    Section::new(tl!("Appearance")).initially_open(false).show(ui, |ui, _| {
        percent(ui, tl!("Opacity (%)"), &mut r.opacity, 0., 1., edit);
        for (label, v) in [tl!("Red"), tl!("Green"), tl!("Blue")].into_iter().zip(&mut r.color) {
            *v = integer(ui, label, f64::from(*v), 0., 255., edit) as u8;
        }
    });
}
