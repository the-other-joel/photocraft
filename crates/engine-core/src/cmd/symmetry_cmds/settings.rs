//! Undoable saved ruler settings and temporary per-document branch choices.
use super::{
    CommandSpec, Document, EngineError, LayerId, PresetSymmetry, Result, RulerBranch, RulerParent, RulerSuspend, Session, SymmetryMode, Value, active_in,
    before_ruler_edit, carry_ruler_children, hierarchy::settings, json, preset_path, ruler_parent, rulers,
};
use photocraft_doc::{RulerScope, RulerSettings, live_symmetry};
use std::collections::HashSet;

pub(super) fn configure_spec() -> CommandSpec {
    CommandSpec {
        id: "paint.configureRuler",
        label: "Edit Symmetry Ruler",
        menu: &[],
        shortcut: None,
        params: r#"{"ruler":name,"mode":"vertical|horizontal|dual|diagonal|radial|mandala"?,"center":[x,y]?,"rotation":degrees?,"axes":segments?,"owner":layerId|null?,"scope":"layer|folder|document"?,"parent":"auto|independent|explicit|ignoreInherited"?,"parentRuler":name?,"locked":bool?,"visible":bool?,"followPosition":bool?,"followRotation":bool?,"active":bool?,"rename":name?} Update a saved ruler in one undo step. Preserve its center, rotation and valid segment count unless specified. Use axes 2..=32 for radial or 3..=32 for mandala."#,
        enabled: |s| s.active().map(|_| ()).ok_or_else(|| "no document open".into()),
        run: configure,
        journal: true,
    }
}

pub(super) fn options_spec() -> CommandSpec {
    CommandSpec {
        id: "paint.rulerOptions",
        label: "Choose Symmetry Branch",
        menu: &[],
        shortcut: None,
        params: r#"{"branch":"nearest|manual|all"?,"ruler":name?,"suspend":"none|parents|local|all"?} Temporary choices for this document. A manual branch needs a saved ruler name."#,
        enabled: |s| s.active().map(|_| ()).ok_or_else(|| "no document open".into()),
        run: options,
        journal: true,
    }
}

fn bad(msg: &str) -> EngineError {
    EngineError::Other(msg.to_owned())
}

fn name<'a>(p: &'a Value, key: &str) -> Result<&'a str> {
    p.get(key).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).ok_or_else(|| bad(&format!("{key} must be a ruler name")))
}

fn flag(p: &Value, key: &str, default: bool) -> Result<bool> {
    match p.get(key) {
        None => Ok(default),
        Some(v) => v.as_bool().ok_or_else(|| bad(&format!("{key} must be true or false"))),
    }
}

fn options(s: &mut Session, p: &Value) -> Result<Value> {
    let st = s.active_mut().ok_or(EngineError::NoDocument)?;
    let mut opts = st.ruler_options.clone();
    if let Some(branch) = p.get("branch") {
        opts.branch = match branch.as_str() {
            Some("nearest") => RulerBranch::Nearest,
            Some("all") => RulerBranch::All,
            Some("manual") => {
                let target = name(p, "ruler")?;
                if !st.doc.paths.iter().any(|path| path.name == target && rulers::saved(path).is_some()) {
                    return Err(bad("Select a saved ruler"));
                }
                RulerBranch::Manual(target.to_owned())
            }
            _ => return Err(bad("Choose nearest, all or manual")),
        };
    }
    if let Some(suspend) = p.get("suspend") {
        opts.suspend = match suspend.as_str() {
            Some("none") => RulerSuspend::None,
            Some("parents") => RulerSuspend::Parents,
            Some("local") => RulerSuspend::Local,
            Some("all") => RulerSuspend::All,
            _ => return Err(bad("Choose none, parents, local or all")),
        };
    }
    let (branch, ruler) = match &opts.branch {
        RulerBranch::Nearest => ("nearest", None),
        RulerBranch::Manual(name) => ("manual", Some(name)),
        RulerBranch::All => ("all", None),
    };
    let suspend = match opts.suspend {
        RulerSuspend::None => "none",
        RulerSuspend::Parents => "parents",
        RulerSuspend::Local => "local",
        RulerSuspend::All => "all",
    };
    let result = json!({"branch":branch,"ruler":ruler,"suspend":suspend});
    st.ruler_options = opts;
    Ok(result)
}

pub(super) fn has_settings(p: &Value) -> bool {
    ["owner", "scope", "parent", "parentRuler", "visible", "locked", "followPosition", "followRotation"].iter().any(|k| p.get(k).is_some())
}

pub(super) fn creation(doc: &Document, p: &Value) -> Result<Option<RulerSettings>> {
    if !has_settings(p) {
        return Ok(None);
    }
    parse(doc, p, RulerSettings::default()).map(Some)
}

fn parse(doc: &Document, p: &Value, mut r: RulerSettings) -> Result<RulerSettings> {
    if let Some(owner) = p.get("owner") {
        r.owner = if owner.is_null() { None } else { Some(LayerId(owner.as_u64().ok_or_else(|| bad("Choose a layer or folder"))?)) };
        r.scope = match r.owner {
            None => RulerScope::Document,
            Some(id) if doc.layer(id).is_some_and(|l| l.children().is_some()) => RulerScope::Folder,
            _ => RulerScope::Layer,
        };
    }
    if let Some(scope) = p.get("scope") {
        r.scope = match scope.as_str() {
            Some("document") => RulerScope::Document,
            Some("layer") => RulerScope::Layer,
            Some("folder") => RulerScope::Folder,
            _ => return Err(bad("Choose layer, folder or document scope")),
        };
    }
    let owner = r.owner.and_then(|id| doc.layer(id));
    if owner.is_none() && (r.owner.is_some() || r.scope != RulerScope::Document) {
        return Err(bad("Choose an existing owner for this ruler"));
    }
    if r.scope == RulerScope::Folder && owner.and_then(|l| l.children()).is_none() {
        return Err(bad("Folder scope requires a folder owner"));
    }
    if let Some(parent) = p.get("parent") {
        r.parent = match parent.as_str() {
            Some("auto") => RulerParent::Auto,
            Some("independent") => RulerParent::Independent,
            Some("ignoreInherited") => RulerParent::IgnoreInherited,
            Some("explicit") => {
                let parent = name(p, "parentRuler")?;
                if !doc.paths.iter().any(|path| path.name == parent && rulers::saved(path).is_some()) {
                    return Err(bad("Choose an existing parent ruler"));
                }
                RulerParent::Explicit(parent.to_owned())
            }
            _ => return Err(bad("Choose auto, independent, ignoreInherited or explicit parenting")),
        };
    } else if p.get("parentRuler").is_some() {
        return Err(bad("Set parent to explicit to choose a parent ruler"));
    }
    r.visible = flag(p, "visible", r.visible)?;
    r.locked = flag(p, "locked", r.locked)?;
    r.follow_position = flag(p, "followPosition", r.follow_position)?;
    r.follow_rotation = flag(p, "followRotation", r.follow_rotation)?;
    Ok(r)
}

pub(super) fn validate(doc: &Document) -> Result<()> {
    let mut checked = HashSet::new();
    for path in doc.paths.iter().filter(|p| settings(p).is_some()) {
        let mut seen = HashSet::new();
        let mut current = path.name.clone();
        while !checked.contains(&current) {
            if !seen.insert(current.clone()) {
                return Err(bad("A ruler cannot be its own ancestor"));
            }
            let Some(parent) = ruler_parent(doc, &current) else { break };
            current = parent;
        }
        checked.extend(seen);
    }
    Ok(())
}

pub(crate) fn update_links(doc: &mut Document, from: &str, to: Option<&str>) {
    fn update(layers: &mut [photocraft_doc::Layer], from: &str, to: Option<&str>) {
        for l in layers {
            if let Some(binding) = &mut l.live_symmetry {
                if binding.ruler.as_deref() == Some(from) {
                    if let Some(name) = to {
                        binding.ruler = Some(name.to_owned())
                    } else {
                        l.live_symmetry = None;
                    }
                }
                if let Some(binding) = &mut l.live_symmetry {
                    binding.excluded.retain_mut(|key| {
                        for entry in key.iter_mut().map(|step| step.name_mut()).filter(|s| s.as_str() == from) {
                            let Some(new) = to else { return false };
                            *entry = new.to_owned();
                        }
                        true
                    });
                }
            }
            if let Some(children) = l.children_mut() {
                update(children, from, to)
            }
        }
    }
    update(&mut doc.layers, from, to);
    for rule in doc.paths.iter_mut().filter_map(|p| p.symmetry.as_mut()?.ruler.as_mut()) {
        if matches!(&rule.parent, RulerParent::Explicit(name) if name == from) {
            rule.parent = to.map_or(RulerParent::Independent, |s| RulerParent::Explicit(s.to_owned()));
        }
    }
}

pub(super) fn has_geometry(p: &Value) -> bool {
    ["mode", "axes", "center", "rotation"].iter().any(|k| p.get(k).is_some())
}

fn geometry(before: PresetSymmetry, p: &Value) -> Result<PresetSymmetry> {
    let mode = match p.get("mode") {
        Some(v) => v.as_str().and_then(SymmetryMode::from_id).ok_or_else(|| bad("Choose a valid ruler type"))?,
        None => before.mode,
    };
    let center = match p.get("center") {
        Some(v) => <[f64; 2] as serde::Deserialize>::deserialize(v).map_err(|_| bad("Specify the ruler center as [x, y]"))?,
        None => before.center,
    };
    let rotation = match p.get("rotation") {
        Some(v) => v.as_f64().ok_or_else(|| bad("Specify a rotation in degrees"))?,
        None => before.rotation,
    };
    let preset = PresetSymmetry::new(mode, center, rotation).ok_or_else(|| bad("The ruler would leave the coordinate limits"))?;
    match p.get("axes") {
        Some(_) if !preset.has_axes() => Err(bad("Only Radial and Mandala rulers have an adjustable segment count")),
        Some(v) => v
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .and_then(|n| preset.with_ruler_axes(n))
            .ok_or_else(|| bad("Choose 2 to 32 Radial segments or 3 to 32 Mandala segments")),
        None if before.has_axes() && preset.has_axes() => Ok(preset.with_ruler_axes(before.axes).unwrap_or(preset)),
        None => Ok(preset),
    }
}

/// Both the live preview and the command update the path in place. Only a change
/// in position or orientation should move children when a ruler changes type.
pub(super) fn edit_geometry(doc: &mut Document, index: usize, p: &Value) -> Result<()> {
    let name = &doc.paths[index].name;
    let before = before_ruler_edit(doc, name)?.ok_or_else(|| bad("Choose a saved ruler"))?;
    let old = before.preset;
    let new = geometry(old, p)?;
    if old == new {
        return Ok(());
    }
    let changed_axes = old.mode != new.mode || old.axes != new.axes;
    let named = &mut doc.paths[index];
    if changed_axes {
        named.path = preset_path(&new, [doc.size.width, doc.size.height]).ok_or_else(|| bad("The ruler misses the canvas"))?;
        let path_symmetry = named.symmetry.as_mut().ok_or_else(|| bad("Missing ruler"))?;
        path_symmetry.preset = Some(new.mode.id().to_owned());
        path_symmetry.stored_count = None;
    } else {
        named.path = named.path.transform(&super::ruler_pose(old, new, 1.0));
    }
    named.psd_raw = None;
    if old.center != new.center || old.rotation != new.rotation {
        carry_ruler_children(doc, Some(before))?;
    }
    if changed_axes {
        live_symmetry::reset_invalid_regions(doc);
    }
    Ok(())
}

fn configure(s: &mut Session, p: &Value) -> Result<Value> {
    let st = s.active().ok_or(EngineError::NoDocument)?;
    let target = name(p, "ruler")?;
    let index = st.doc.paths.iter().position(|path| path.name == target && rulers::saved(path).is_some()).ok_or_else(|| bad("Choose a saved ruler"))?;
    let path = &st.doc.paths[index];
    let rename = if p.get("rename").is_some() { name(p, "rename")?.trim() } else { target };
    if rename != target
        && (rename == "layer" || rename == "Work Path" || rename.eq_ignore_ascii_case("work") || st.doc.paths.iter().any(|path| path.name == rename))
    {
        return Err(bad("Choose a unique, non-reserved ruler name"));
    }
    let active = flag(p, "active", path.symmetry.as_ref().is_some_and(|s| s.active))?;
    let mut rule = settings(path).cloned();
    if has_settings(p) {
        rule = Some(parse(&st.doc, p, rule.unwrap_or_default())?);
    }
    let before = st.symmetry.clone();
    let from = st.history.row_id(st.history.past_len());
    let after = s.edit("Edit Symmetry Ruler", |doc, _| {
        if has_geometry(p) {
            edit_geometry(doc, index, p)?;
        }
        let named = &mut doc.paths[index];
        let sym = named.symmetry.as_mut().ok_or_else(|| bad("Missing ruler"))?;
        sym.ruler = rule.clone();
        sym.active = active;
        if rename != target {
            named.name = rename.to_owned();
            update_links(doc, target, Some(rename));
            if let Some(c) = doc.clipping_path.as_mut().filter(|c| c.name == target) {
                c.name = rename.to_owned();
            }
        }
        validate(doc)?;
        let mut enabled = doc.paths.iter().filter(|p| p.symmetry.as_ref().is_some_and(|s| s.active));
        if enabled.clone().count() > rulers::MAX_RULERS {
            return Err(bad("Too many active rulers"));
        }
        if active && enabled.any(|p| rulers::saved(p).is_none()) {
            return Err(bad("Disable the other symmetry before enabling a ruler"));
        }
        Ok(active_in(doc))
    })?;
    crate::action_history::note_symmetry_step(s);
    let st = s.active_mut().ok_or(EngineError::NoDocument)?;
    if rename != target {
        super::rename_last_used(st, target, rename);
    }
    st.symmetry = after.clone();
    super::remember_step(st, from, before, after);
    let geometry = live_symmetry::preset(&st.doc.paths[index]);
    Ok(json!({"ruler":rename,"active":active,"settings":rule,"parent":ruler_parent(&st.doc,rename),"geometry":geometry}))
}
