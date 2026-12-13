//! Independent and nested rulers share the document's existing saved symmetry paths.
use super::{
    DocState, EngineError, NamedPath, PaintingSymmetry, Path, PresetSymmetry, Result, SYMMETRY_PATH, Session, Value, is_symmetry_of, json, preset_box_path,
    symmetry_step,
};

// The number of active paths is separate from the per-stroke placement budget.
pub(crate) const MAX_RULERS: usize = 19;

/// One symmetry preset, identified by the same name as its row in Paths.
#[derive(Clone, Debug, PartialEq, craft_ui_macros::PlainData)]
pub struct Ruler {
    pub name: String,
    pub preset: PresetSymmetry,
}

pub(super) fn saved(named: &NamedPath) -> Option<Ruler> {
    if matches!(named.name.as_str(), "work" | "layer") {
        return None;
    }
    Some(Ruler { name: named.name.clone(), preset: photocraft_doc::live_symmetry::preset(named)? })
}

/// Whether another ruler can join the current symmetry without replacing it.
pub fn can_extend_rulers(st: &DocState) -> bool {
    match &st.symmetry {
        Some(PaintingSymmetry::Preset(_, Some(_))) => true,
        Some(PaintingSymmetry::Rulers(group)) => group.len() < MAX_RULERS,
        _ => false,
    }
}

/// Whether the saved path can be switched on alongside the current rulers.
pub fn can_add_ruler(st: &DocState, named: &NamedPath) -> bool {
    can_extend_rulers(st) && !is_symmetry_of(st.symmetry.as_ref(), named) && saved(named).is_some()
}

pub(super) fn adding(p: &Value) -> Result<bool> {
    match p.get("add") {
        None => Ok(false),
        Some(v) => v.as_bool().ok_or_else(|| EngineError::Other("add must be true or false".into())),
    }
}

pub(super) fn with_ruler(st: &DocState, ruler: Ruler) -> Result<PaintingSymmetry> {
    if !can_extend_rulers(st) {
        return Err(EngineError::Other(format!("choose a saved symmetry ruler first and use up to {MAX_RULERS} rulers")));
    }
    let mut group = match &st.symmetry {
        Some(PaintingSymmetry::Preset(p, Some(name))) => vec![Ruler { name: name.clone(), preset: *p }],
        Some(PaintingSymmetry::Rulers(group)) => group.clone(),
        _ => return Err(EngineError::Other("no active ruler".into())),
    };
    if group.iter().any(|r| r.name == ruler.name) {
        return Err(EngineError::Other("that ruler is already active".into()));
    }
    // The first member is the default transform target. Keep Paths order across save and reopen.
    let index = st.doc.paths.iter().take_while(|p| p.name != ruler.name).filter(|p| is_symmetry_of(st.symmetry.as_ref(), p)).count();
    group.insert(index.min(group.len()), ruler);
    Ok(PaintingSymmetry::Rulers(group))
}

pub(super) fn add_saved(s: &mut Session, name: &str) -> Result<Value> {
    let st = s.active().ok_or(EngineError::NoDocument)?;
    let ruler = st.doc.paths.iter().find(|p| p.name == name).and_then(saved).ok_or_else(|| EngineError::Other("choose a saved symmetry ruler".into()))?;
    let segments = ruler.preset.axes;
    let after = with_ruler(st, ruler)?;
    symmetry_step(s, SYMMETRY_PATH, st.symmetry.clone(), Some(after), |doc| {
        if let Some(sym) = doc.paths.iter_mut().find(|p| p.name == name).and_then(|p| p.symmetry.as_mut()) {
            sym.active = true;
        }
        Ok(())
    })?;
    Ok(json!({"enabled":true, "source":name, "segments":segments}))
}

/// A single remaining member behaves exactly like choosing that preset on its own.
pub(super) fn from_paths<'a>(paths: impl Iterator<Item = &'a NamedPath>) -> Option<PaintingSymmetry> {
    let mut group: Vec<_> = paths.filter_map(saved).take(MAX_RULERS).collect();
    if group.len() > 1 {
        Some(PaintingSymmetry::Rulers(group))
    } else {
        let r = group.pop()?;
        Some(PaintingSymmetry::Preset(r.preset, Some(r.name)))
    }
}

pub(super) fn target(symmetry: &PaintingSymmetry, name: Option<&str>) -> Option<PaintingSymmetry> {
    match symmetry {
        PaintingSymmetry::Rulers(group) => {
            let r = group.iter().find(|r| name.is_none_or(|n| r.name == n))?;
            Some(PaintingSymmetry::Preset(r.preset, Some(r.name.clone())))
        }
        _ if name.is_none() || name == symmetry.bound_path() => Some(symmetry.clone()),
        _ => None,
    }
}

/// The transform box follows just the ruler picked in Paths.
pub fn box_path_for_ruler(s: &Session, name: &str) -> Option<Path> {
    let st = s.active()?;
    preset_box_path(st, target(st.symmetry.as_ref()?, Some(name))?.preset()?)
}

// Independent rulers can share some operations (e.g. a Dual and a vertical mirror).
// Compare complete maps so a common first guide never discards a distinct rotation.
pub(super) fn distinct(group: &[Ruler]) -> Vec<photocraft_geom::Affine> {
    let mut maps = Vec::new();
    for map in group.iter().flat_map(|r| r.preset.transforms()) {
        if !maps.iter().any(|m| photocraft_geom::symmetry::same_transform(m, &map)) {
            maps.push(map);
        }
    }
    maps
}
