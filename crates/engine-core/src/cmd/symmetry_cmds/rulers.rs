//! Independent straight rulers share the document's existing saved symmetry paths.
use super::{
    DocState, EngineError, NamedPath, PaintingSymmetry, Path, PresetSymmetry, Result, SYMMETRY_PATH, Session, SymmetryMode, Value, is_symmetry_of, json,
    preset_box_path, preset_of_path, symmetry_step,
};

// Keep the live brush within the maximum pass count already used by a ten-axis mandala.
pub(super) const MAX_RULERS: usize = 19;

/// One whole-line reflection, identified by the same name as its row in Paths.
#[derive(Clone, Debug, PartialEq, craft_ui_macros::PlainData)]
pub struct Ruler {
    pub name: String,
    pub preset: PresetSymmetry,
}

pub(super) fn straight(mode: SymmetryMode) -> bool {
    matches!(mode, SymmetryMode::Vertical | SymmetryMode::Horizontal | SymmetryMode::Diagonal)
}

pub(super) fn saved(named: &NamedPath) -> Option<Ruler> {
    let mode = SymmetryMode::from_id(named.symmetry.as_ref()?.preset.as_deref()?)?;
    if !straight(mode) || matches!(named.name.as_str(), "work" | "layer") {
        return None;
    }
    Some(Ruler { name: named.name.clone(), preset: preset_of_path(mode, &named.path)? })
}

/// Whether another ruler can join the current symmetry without replacing it.
pub fn can_extend_rulers(st: &DocState) -> bool {
    match &st.symmetry {
        Some(PaintingSymmetry::Preset(p, Some(_))) => straight(p.mode),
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
    if !straight(ruler.preset.mode) || !can_extend_rulers(st) {
        return Err(EngineError::Other(format!("choose a saved Vertical, Horizontal or Diagonal symmetry first and use up to {MAX_RULERS} rulers")));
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
    let ruler = st
        .doc
        .paths
        .iter()
        .find(|p| p.name == name)
        .and_then(saved)
        .ok_or_else(|| EngineError::Other("choose a saved Vertical, Horizontal or Diagonal symmetry path".into()))?;
    let after = with_ruler(st, ruler)?;
    symmetry_step(s, SYMMETRY_PATH, st.symmetry.clone(), Some(after), |doc| {
        if let Some(sym) = doc.paths.iter_mut().find(|p| p.name == name).and_then(|p| p.symmetry.as_mut()) {
            sym.active = true;
        }
        Ok(())
    })?;
    Ok(json!({"enabled":true, "source":name, "segments":1}))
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

// Coincident guides can still be moved separately. Count each line once, even when one guide
// runs backwards or has a different centre along it. Live chunks must always use the same passes.
pub(super) fn distinct(group: &[Ruler]) -> impl Iterator<Item = PresetSymmetry> + '_ {
    let mut lines: Vec<([f64; 2], [f64; 2])> = Vec::new();
    group.iter().filter_map(move |r| {
        let [x, y] = r.preset.center;
        let [dx, dy] = *r.preset.directions().first()?;
        if lines.iter().any(|&([a, b], [u, v])| (dx * v - dy * u).abs() < 1e-12 && ((x - a) * v - (y - b) * u).abs() < 1e-7) {
            return None;
        }
        lines.push(([x, y], [dx, dy]));
        Some(r.preset)
    })
}
