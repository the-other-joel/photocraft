//! Freehand Fill closes a gesture on release. Its temporary coverage never becomes
//! a document selection. See https://help.clip-studio.com/en-us/manual_en/420_fill/Lasso_fill_sub_tool.htm
//! for the public description of the gesture.

use super::{
    BrushSettings, EngineError, Rect, Result, Session, StrokePoint, StrokeSymmetry, Surface, Value, bad, check_transparent_paint, mask_gray_in_doc,
    parse_points, render_region,
};

const CMD: &str = "paint.freehandFill";
const FILL: &str = "filling a painted region";

/// The shared pixel dispatcher treats unknown addresses as layer pixels. Reject
/// them before the fill can paint a different surface or drop a floating piece.
pub(super) fn validate_target(s: &Session, p: &Value) -> Result<()> {
    let Some(target) = p.get("target") else { return Ok(()) };
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let valid = match target {
        Value::String(name) => matches!(name.as_str(), "pixels" | "mask" | "filterMask" | "quickMask"),
        Value::Object(o) if o.len() == 1 && o.contains_key("channel") => {
            o.get("channel").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok()).is_some_and(|i| i < doc.channels.len())
        }
        _ => crate::color_channels::explicit(p, crate::channel_cmds::color_count(doc))?.is_some(),
    };
    if valid { Ok(()) } else { Err(bad(CMD, "invalid fill target")) }
}

pub(crate) fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let points = parse_points(p, CMD)?;
    if points.len() < 3 || p["points"].as_array().is_none_or(|a| a.len() != points.len()) {
        return Err(bad(CMD, "draw a closed area with at least three valid points"));
    }
    let anti_alias = match p.get("antiAlias") {
        None => true,
        Some(v) => v.as_bool().ok_or_else(|| bad(CMD, "antiAlias must be a boolean"))?,
    };
    let opacity = match p.get("opacity") {
        None => 1.0,
        Some(v) => v.as_f64().filter(|v| (0.0..=1.0).contains(v)).ok_or_else(|| bad(CMD, "opacity must be between zero and one"))? as f32,
    };
    let active = s.tools.paint_color();
    if active.is_none() {
        check_transparent_paint(s, p)?;
    }
    let color = crate::color_cmds::swatch_in_doc(s, active.unwrap_or_default());
    let rgb = [color[0], color[1], color[2]];
    let brush = BrushSettings {
        color,
        color_cmyk: s.tools.picked_role_cmyk(usize::from(s.tools.secondary_active)).map(|inks| (rgb, inks)),
        erase: active.is_none(),
        opacity,
        hardness: 1.0,
        ..BrushSettings::default()
    };
    render_region(s, p, "Freehand Fill", mask_gray_in_doc(s, p, brush), points, Some(anti_alias))
}

/// Disjoint islands stay separate, even if the mirrors are thousands of tiles
/// apart. Overlapping copies share a mask so partial opacity is applied once.
pub(super) struct Island {
    pub bounds: Rect,
    rings: Vec<Vec<(f32, f32)>>,
}

pub(super) fn islands(points: Vec<StrokePoint>, symmetry: Option<StrokeSymmetry>, canvas: Rect, feather: f32) -> Result<Vec<Island>> {
    let mut groups: Vec<Island> = Vec::new();
    let reach = photocraft_algo::paint::feather_coverage_reach(feather);
    let pad = i32::try_from(reach).unwrap_or(i32::MAX).saturating_add(2);
    let copies = symmetry.map(|sym| sym.reflected_passes(&points)).unwrap_or_default();
    for pass in std::iter::once(points).chain(copies) {
        let mut bounds = Rect::EMPTY;
        let mut ring = crate::allocation::capacity(pass.len(), FILL)?;
        for sp in pass {
            let (x, y) = (sp.x as f32, sp.y as f32);
            if !x.is_finite() || !y.is_finite() {
                return Err(EngineError::Other("A fill point is outside the coordinate range.".into()));
            }
            ring.push((x, y));
            bounds = bounds.union(&Rect::new(
                (sp.x.floor() as i32).saturating_sub(pad),
                (sp.y.floor() as i32).saturating_sub(pad),
                (sp.x.ceil() as i32).saturating_add(pad),
                (sp.y.ceil() as i32).saturating_add(pad),
            ));
        }
        bounds = bounds.intersect(&canvas);
        if bounds.is_empty() {
            continue;
        }
        let mut rings = vec![ring];
        while let Some(index) = groups.iter().position(|g| !bounds.intersect(&g.bounds).is_empty()) {
            let other = groups.swap_remove(index);
            bounds = bounds.union(&other.bounds);
            rings.extend(other.rings);
        }
        groups.push(Island { bounds, rings });
    }
    Ok(groups)
}

impl Island {
    pub(super) fn coverage(self, anti_alias: bool, feather: f32, selection: Option<&Surface>, threshold: bool) -> Result<Vec<f32>> {
        let bounds = self.bounds;
        let (w, h) = (bounds.width() as usize, bounds.height() as usize);
        // Reserve the polygon, feather scratch, selection read and mask before rasterizing.
        crate::allocation::check_dense(bounds, 20, FILL)?;
        let peak = w.checked_mul(h).and_then(|n| n.checked_mul(5)).ok_or_else(|| crate::allocation::error(FILL, "requested size overflowed"))?;
        drop(crate::allocation::capacity::<f32>(peak, FILL)?);
        let mut cov = Vec::<f32>::new();
        for ring in self.rings {
            let pass = photocraft_algo::selection::polygon(&ring, bounds, anti_alias);
            if cov.is_empty() {
                cov = pass;
            } else {
                for (c, v) in cov.iter_mut().zip(pass) {
                    *c = c.max(v);
                }
            }
        }
        if feather > 0.01 {
            cov = photocraft_algo::paint::feather_coverage(&cov, w, h, feather);
        }
        if let Some(sel) = selection {
            let sv = crate::allocation::read_region(sel, bounds, FILL)?;
            for (c, s) in cov.iter_mut().zip(&sv) {
                *c *= s.clamp(0.0, 1.0);
            }
        }
        if threshold {
            for c in &mut cov {
                *c = if *c >= 0.5 { 1.0 } else { 0.0 };
            }
        }
        Ok(cov)
    }
}
