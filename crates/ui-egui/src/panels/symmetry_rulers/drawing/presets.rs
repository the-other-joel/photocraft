//! User presets are portable recipes. Preferences hold a versioned JSON string
//! because the preference backend cannot represent nulls or heterogeneous lists.
use super::*;
pub(super) use photocraft_doc::drawing::DrawingPreset as Pick;
use photocraft_doc::drawing::PresetOrigin;
use photocraft_geom::drawing::{Constraint, Mode, ModifierKind};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod status;
#[cfg(test)]
mod tests;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_PRESETS: usize = 256;
const MAX_NAME: usize = 128;

pub(super) trait Label {
    fn label(&self) -> &str;
}

impl Label for Pick {
    fn label(&self) -> &str {
        match self {
            Self::Shape(s) => tl!(s.label()),
            Self::Parallel => tl!("Parallel lines"),
            Self::Concentric => tl!("Concentric circles"),
            Self::Rays => tl!("Radial line"),
            Self::Curves => tl!("Radial curve"),
            Self::User(name) => name,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Options {
    size: bool,
    position: bool,
    rotation: bool,
    appearance: bool,
    stroke: bool,
    pins: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { size: false, position: false, rotation: false, appearance: false, stroke: true, pins: true }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    name: String,
    folder: String,
    favorite: bool,
    options: Options,
    ruler: DrawingRuler,
}

impl Saved {
    /// Neither the owning layer nor selection and visibility state should
    /// depend on the document where the recipe was made.
    fn normalize(&mut self) -> Result<(), String> {
        self.name = self.name.trim().to_string();
        self.folder = self.folder.trim().to_string();
        if self.name.is_empty() || [&self.name, &self.folder].iter().any(|s| s.len() > MAX_NAME || s.chars().any(char::is_control)) {
            return Err(tl!("Use a preset name and optional folder of up to 128 bytes each.").into());
        }
        let r = &mut self.ruler;
        r.preset = None;
        // A recipe is portable. An instance keeps its own document's plane.
        r.perspective = None;
        r.name.clone_from(&self.name);
        r.owner = None;
        r.visible = true;
        r.enabled = true;
        r.locked = false;
        if !self.options.appearance {
            let default = DrawingRuler::default();
            r.color = default.color;
            r.opacity = default.opacity;
        }
        if !self.options.stroke {
            r.constraint = Constraint::default();
            r.pivot = None;
        }
        if !self.options.position {
            if let Some(p) = &mut r.pivot {
                p[0] -= r.geometry.center[0];
                p[1] -= r.geometry.center[1];
            }
            r.geometry.center = [0., 0.];
        }
        if !self.options.rotation {
            r.geometry.rotation = 0.;
        }
        if !self.options.pins {
            r.pins.clear();
        }
        r.check()
    }

    fn instantiate(&self, r: &mut DrawingRuler, center: [f64; 2], size: f64) {
        let src = &self.ruler;
        let mut g = src.geometry.clone();
        let scale = if self.options.size { 1. } else { size / extent(&g) };
        if !self.options.size {
            g.width = (g.width * scale).max(0.01);
            g.height = (g.height * scale).max(0.01);
            g.amplitude = (g.amplitude * scale).min(100_000.);
            g.corner = (g.corner * scale).min(100_000.);
            for m in &mut g.modifiers {
                if m.kind == ModifierKind::Wave {
                    m.amount = (m.amount * scale).clamp(-100_000., 100_000.);
                }
            }
        }
        if !self.options.position {
            g.center = center;
        }
        if !self.options.rotation {
            g.rotation = r.geometry.rotation;
        }
        if self.options.appearance {
            r.color = src.color;
            r.opacity = src.opacity;
        }
        if self.options.stroke {
            r.constraint = src.constraint;
            r.pivot = src.pivot.map(|p| [g.center[0] + (p[0] - src.geometry.center[0]) * scale, g.center[1] + (p[1] - src.geometry.center[1]) * scale]);
        }
        if self.options.pins {
            r.pins.clone_from(&src.pins);
        }
        r.geometry = g;

        r.source.clone_from(&src.source);
    }
}

#[derive(Clone, Default)]
pub(super) struct Library {
    items: Vec<Saved>,
    error: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    presets: Vec<Saved>,
}

fn encode(items: &[Saved]) -> Result<String, String> {
    let text = serde_json::to_string(&File { version: 1, presets: items.to_vec() }).map_err(|e| e.to_string())?;
    if text.len() > MAX_BYTES {
        return Err(tl!("The ruler preset library exceeds 2 MB.").into());
    }
    Ok(text)
}

fn decode(text: &str) -> Result<Vec<Saved>, String> {
    if text.len() > MAX_BYTES {
        return Err(tl!("Use a ruler preset file smaller than 2 MB.").into());
    }
    let mut file: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if file.version != 1 || file.presets.len() > MAX_PRESETS {
        return Err(tl!("Unsupported preset version or too many presets.").into());
    }
    for item in &mut file.presets {
        item.normalize()?;
    }
    Ok(file.presets)
}

pub(super) fn read(app: &PhotocraftApp) -> Arc<Library> {
    let id = egui::Id::unique(PREFS);
    let revision = app.session.section_rev(PREFS);
    if let Some((rev, library)) = app.ctx().data(|d| d.get_temp::<(u64, Arc<Library>)>(id))
        && rev == revision
    {
        return library;
    }
    let mut library = Library::default();
    if let Some(text) = app.session.prefs().sections.get(PREFS).and_then(|s| s["library"].as_str()) {
        match decode(text) {
            Ok(items) => library.items = items,
            Err(error) => library.error = Some(error),
        }
    }
    let library = Arc::new(library);
    app.ctx().data_mut(|d| d.insert_temp(id, (revision, library.clone())));
    library
}

fn extent(g: &Geometry) -> f64 {
    if g.custom.is_empty() && matches!(g.shape, Shape::Line | Shape::Circle | Shape::Wave) { g.width } else { g.width.max(g.height) }
}

impl Library {
    fn get(&self, pick: &Pick) -> Option<&Saved> {
        let Pick::User(name) = pick else { return None };
        self.items.iter().find(|p| p.name == *name)
    }

    pub(super) fn available(&self, pick: &Pick) -> bool {
        !matches!(pick, Pick::User(_)) || self.get(pick).is_some()
    }

    pub(super) fn choices(&self) -> Vec<Entry<Option<Pick>>> {
        let mut entries: Vec<_> = Shape::ALL.into_iter().map(|s| Entry::new(Some(Pick::Shape(s)), tl!(s.label()))).collect();
        for special in [Pick::Parallel, Pick::Concentric, Pick::Rays, Pick::Curves] {
            entries.push(Entry::new(Some(special.clone()), special.label().to_owned()));
        }
        let mut ordered: Vec<_> = self.items.iter().collect();
        ordered.sort_by_key(|s| (!s.favorite, &s.folder, &s.name));
        let mut favorites = vec![];
        for p in ordered {
            let prefix = if p.favorite { "★ " } else { "" };
            let folder = if p.folder.is_empty() { tl!("My presets") } else { &p.folder };
            let entry = Entry::new(Some(Pick::User(p.name.clone())), format!("{prefix}{folder} / {}", p.name)).closed_label(p.name.clone());
            if p.favorite {
                favorites.push(entry);
            } else {
                entries.push(entry);
            }
        }
        favorites.extend(entries);
        favorites
    }

    pub(super) fn make(&self, pick: &Pick, doc: &Document, old: Option<&DrawingRuler>) -> DrawingRuler {
        let mut r = old.cloned().unwrap_or_else(|| DrawingRuler { name: pick.label().to_owned(), ..Default::default() });
        let [w, h] = [f64::from(doc.size.width), f64::from(doc.size.height)];
        let center = old.map_or([w / 2., h / 2.], |old| old.geometry.center);
        let size = old.map_or(w.min(h).max(1.) * 0.6, |old| extent(&old.geometry));
        self.instantiate(pick, &mut r, center, size);
        r
    }

    fn instantiate(&self, pick: &Pick, r: &mut DrawingRuler, center: [f64; 2], size: f64) {
        r.preset = Some(PresetOrigin { recipe: pick.clone(), size });
        if let Some(saved) = self.get(pick) {
            saved.instantiate(r, center, size);
            return;
        }
        // A built-in preset also chooses a stroke mode. A Type edit leaves it alone.
        r.constraint = Constraint::default();
        r.pivot = None;
        let shape = match pick {
            Pick::Shape(s) => *s,
            Pick::Parallel => {
                r.constraint = Constraint { parallel: true, extend: true, ..Default::default() };
                Shape::Line
            }
            Pick::Concentric => {
                r.constraint = Constraint { parallel: true, proportional: true, ..Default::default() };
                Shape::Circle
            }
            Pick::Rays | Pick::Curves => {
                let bend = if *pick == Pick::Curves { 45. } else { 0. };
                r.constraint = Constraint { mode: Mode::Radial, bend, ..Default::default() };
                Shape::Circle
            }
            Pick::User(_) => Shape::Line,
        };
        let mut g = Geometry::preset(shape, center, size);
        g.rotation = r.geometry.rotation;
        r.geometry = g;
        r.source = None;
    }

    fn unique(&self, name: &str) -> String {
        if !self.items.iter().any(|s| s.name == name) {
            return name.to_owned();
        }
        let mut base = name.to_string();
        while base.len() > MAX_NAME - 6 {
            base.pop();
        }
        let mut i = 2;
        loop {
            let candidate = format!("{base} {i}");
            if !self.items.iter().any(|s| s.name == candidate) {
                return candidate;
            }
            i += 1;
        }
    }
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Editor {
    name: String,
    folder: String,
    favorite: bool,
    options: Options,
    transfer: String,
    deleting: bool,
}

impl Editor {
    pub(super) fn pick(&mut self, library: &Library, pick: &Pick) {
        self.deleting = false;
        if let Some(p) = library.get(pick) {
            self.name.clone_from(&p.name);
            self.folder.clone_from(&p.folder);
            self.favorite = p.favorite;
            self.options = p.options;
        } else {
            self.name.clear();
            self.folder.clear();
            self.favorite = false;
            self.options = Options::default();
        }
    }
}

pub(super) enum Change {
    Save(Box<DrawingRuler>),
    Update(Box<DrawingRuler>),
    Rename,
    Duplicate,
    Delete,
    Import,
}

fn update(library: &mut Library, editor: &super::Editor, change: Change) -> Result<Pick, String> {
    if let Some(error) = &library.error {
        return Err(error.clone());
    }
    let current = library.items.iter().position(|item| editor.preset == Pick::User(item.name.clone()));
    let form = &editor.library;
    let require = || current.ok_or_else(|| tl!("Select a saved preset.").to_string());
    let (ruler, options, replace) = match change {
        Change::Delete => {
            library.items.remove(require()?);
            return Ok(Pick::default());
        }
        Change::Import => {
            let items = decode(&form.transfer)?;
            if library.items.len() + items.len() > MAX_PRESETS {
                return Err(tl!("The library holds up to 256 presets.").into());
            }
            let mut selected = editor.preset.clone();
            for mut p in items {
                p.name = library.unique(&p.name);
                p.ruler.name.clone_from(&p.name);
                selected = Pick::User(p.name.clone());
                library.items.push(p);
            }
            return Ok(selected);
        }
        Change::Duplicate => {
            let mut copy = library.items[require()?].clone();
            copy.name = library.unique(&copy.name);
            copy.ruler.name.clone_from(&copy.name);
            let selected = Pick::User(copy.name.clone());
            library.items.push(copy);
            return Ok(selected);
        }
        Change::Save(r) => (*r, form.options, None),
        Change::Update(r) => (*r, form.options, Some(require()?)),
        Change::Rename => {
            let i = require()?;
            (library.items[i].ruler.clone(), library.items[i].options, Some(i))
        }
    };
    let mut saved = Saved { name: form.name.clone(), folder: form.folder.clone(), favorite: form.favorite, options, ruler };
    saved.normalize()?;
    if library.items.iter().enumerate().any(|(i, item)| Some(i) != replace && item.name == saved.name) {
        return Err(tl!("Choose another preset name or update the selected preset.").into());
    }
    let pick = Pick::User(saved.name.clone());
    if let Some(i) = replace {
        library.items[i] = saved;
    } else {
        library.items.push(saved);
    }
    Ok(pick)
}

pub(super) fn apply(app: &mut PhotocraftApp, editor: &mut super::Editor, library: &Library, change: Change) -> Result<(), String> {
    let selected = app.session.active().and_then(|st| st.doc.drawing_rulers.iter().find(|r| r.name == editor.selected && !r.locked));
    let attach = selected
        .filter(|r| match &change {
            Change::Save(value) | Change::Update(value) => *r == value.as_ref(),
            Change::Rename => r.preset.as_ref().is_some_and(|o| o.recipe == editor.preset),
            _ => false,
        })
        .map(|r| (r.name.clone(), extent(&r.geometry), r.preset.clone()));
    let rename = matches!(change, Change::Rename);
    let mut next = library.clone();
    let pick = update(&mut next, editor, change)?;
    if next.items.len() > MAX_PRESETS {
        return Err(tl!("The library holds up to 256 presets.").into());
    }
    let encoded = encode(&next.items)?;
    // Stamp only the edited ruler. The saved library never owns or updates existing guides.
    if let Some((name, size, previous)) = attach {
        let size = if rename { previous.map_or(size, |o| o.size) } else { size };
        let origin = PresetOrigin { recipe: pick.clone(), size };
        app.run("ruler.set", json!({"name":name, "value":{"preset":origin}}))?;
        editor.last = pick.clone();
    }
    app.session.prefs.edit(|prefs| {
        prefs.sections.insert(PREFS.into(), json!({"library":encoded}));
    });
    editor.preset = pick;
    editor.library.pick(&next, &editor.preset);
    editor.library.transfer.clear();
    Ok(())
}

pub(super) fn manage(ui: &mut egui::Ui, library: &Library, editor: &mut super::Editor, selected: Option<&DrawingRuler>) -> Option<Change> {
    let mut change = None;
    Section::new(tl!("My presets")).initially_open(false).show(ui, |ui, _| {
        if let Some(error) = &library.error {
            Text::new(error.clone()).show(ui);
            return;
        }
        if !library.items.is_empty() {
            let mut choices = vec![Entry::new(Pick::default(), tl!("New preset"))];
            choices.extend(library.items.iter().map(|s| Entry::new(Pick::User(s.name.clone()), s.name.clone())));
            if let Some(pick) = picker(ui, tl!("Saved preset"), editor.preset.clone(), &choices) {
                editor.preset = pick;
                editor.library.pick(library, &editor.preset);
            }
        }
        let existing = library.get(&editor.preset);
        let form = &mut editor.library;
        text_input(ui, tl!("Preset name"), &mut form.name, MAX_NAME);
        text_input(ui, tl!("Folder"), &mut form.folder, MAX_NAME);
        check(ui, tl!("Favorite"), &mut form.favorite);
        Section::new(tl!("Include in preset")).initially_open(false).show(ui, |ui, _| {
            Text::new(tl!("Geometry and modifiers are always included.")).show(ui);
            let o = &mut form.options;
            check(ui, tl!("Stroke settings"), &mut o.stroke);
            check(ui, tl!("Pinned settings"), &mut o.pins);
            check(ui, tl!("Size in pixels"), &mut o.size);
            check(ui, tl!("Position"), &mut o.position);
            check(ui, tl!("Rotation"), &mut o.rotation);
            check(ui, tl!("Color and opacity"), &mut o.appearance);
        });
        let named = !form.name.trim().is_empty();
        if let Some(r) = selected {
            Row::new().show(ui, |ui, _| {
                if button(ui, tl!("Save as new"), named && library.items.len() < MAX_PRESETS) {
                    change = Some(Change::Save(Box::new(r.clone())));
                }
                if existing.is_some() && button(ui, tl!("Update"), named) {
                    change = Some(Change::Update(Box::new(r.clone())));
                }
            });
        }
        if existing.is_some() {
            if button(ui, tl!("Save name, folder and favorite"), named) {
                change = Some(Change::Rename);
            }
            Row::new().show(ui, |ui, _| {
                if button(ui, tl!("Duplicate"), library.items.len() < MAX_PRESETS) {
                    change = Some(Change::Duplicate);
                }
                if button(ui, tl!("Delete"), true) {
                    form.deleting = true;
                }
            });
            if form.deleting {
                Text::new(tl!("Delete this preset? Existing rulers will stay unchanged.")).show(ui);
                Row::new().show(ui, |ui, _| {
                    if button(ui, tl!("Delete preset"), true) {
                        change = Some(Change::Delete);
                    }
                    if button(ui, tl!("Cancel"), true) {
                        form.deleting = false;
                    }
                });
            }
        }
        Section::new(tl!("Import and export")).initially_open(false).show(ui, |ui, _| {
            let mut export = None;
            Row::new().show(ui, |ui, _| {
                if let Some(item) = existing
                    && button(ui, tl!("Export preset"), true)
                {
                    export = Some(std::slice::from_ref(item));
                }
                if button(ui, tl!("Export all"), !library.items.is_empty()) {
                    export = Some(library.items.as_slice());
                }
            });
            if let Some(items) = export
                && let Ok(data) = encode(items)
            {
                ui.ctx().copy_text(data.clone());
                form.transfer = data;
            }
            Text::new(tl!("Export copies JSON. Paste or edit it below to import new presets.")).show(ui);
            text_input(ui, tl!("JSON"), &mut form.transfer, MAX_BYTES + 1);
            if button(ui, tl!("Import presets"), !form.transfer.trim().is_empty()) {
                change = Some(Change::Import);
            }
        });
    });
    change
}
