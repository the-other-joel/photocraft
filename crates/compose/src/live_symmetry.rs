//! Live reflection operates on the isolated, unmasked source. Read only the inverse image of a
//! requested tile: the layer's original pixels may be entirely outside the current viewport.
use super::content::unmasked_with;
use super::{Buffer, BufferAlloc, Ctx, Document, Layer, Rect, psblend};
use photocraft_doc::live_symmetry::{Placement, placements};
use photocraft_doc::{LayerId, LiveRegion};
use photocraft_geom::{Affine, Point};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;

/// Resolve document paths at most once per render, including when tiles render in parallel.
#[derive(Default)]
pub(super) struct LiveCopies<'a> {
    doc: Option<&'a Document>,
    plans: OnceLock<HashMap<LayerId, Vec<Placement>>>,
}

impl<'a> LiveCopies<'a> {
    pub(super) fn new(doc: &'a Document) -> Self {
        Self { doc: Some(doc), plans: OnceLock::new() }
    }

    pub(super) fn for_layer(&self, layer: &Layer) -> &[Placement] {
        let Some(doc) = self.doc.filter(|_| layer.live_symmetry.is_some()) else { return &[] };
        let plans = self.plans.get_or_init(|| {
            doc.walk()
                .into_iter()
                .filter(|(_, _, l)| l.live_symmetry.is_some())
                .map(|(_, _, l)| {
                    // Commands validate the hierarchy. For invalid imported data keep the source visible.
                    (l.id, placements(doc, l.id).unwrap_or_default())
                })
                .collect()
        });
        plans.get(&layer.id).map_or(&[], Vec::as_slice)
    }

    /// Moving a ruler changes a styled layer's shape without changing any of its pixel tiles.
    pub(super) fn hash_inputs(&self, layer: &Layer, h: &mut impl Hasher) {
        for p in self.for_layer(layer) {
            layer.id.hash(h);
            p.map.m.map(f64::to_bits).hash(h);
            p.axis.map(|line| line.map(f64::to_bits)).hash(h);
            p.region.hash(h);
            p.key.hash(h);
        }
        if let Some(children) = layer.children() {
            for child in children {
                self.hash_inputs(child, h);
            }
        }
    }
}

fn center(x: i32, y: i32) -> Point {
    Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5)
}

/// Project a dab through the same live ancestors as the compositor. The input includes effect
/// reach. Each reflection needs an extra source pixel for its interpolation taps. Clipping may
/// remove pixels, so including every placement gives a conservative damage rectangle.
pub fn live_stroke_damage(doc: &Document, layer: LayerId, mut damage: Rect) -> Option<Rect> {
    if damage.is_empty() {
        return Some(damage);
    }
    let index = doc.layers.index();
    for owner in std::iter::successors(Some(layer), |&id| index.parent(id)).take(photocraft_doc::MAX_GROUP_DEPTH + 1) {
        let l = doc.layer(owner)?;
        // The layer frame may move or a mask feather may reach outside the raw dab.
        if super::effects::spans_frame(l) || l.mask.as_ref().is_some_and(|m| m.enabled && m.feather > 0.) {
            return None;
        }
    }
    let mut levels = Vec::new();
    photocraft_doc::live_symmetry::walk_live(doc, layer, |_, _, copies| levels.push(copies)).ok()?;
    for copies in levels.iter().rev() {
        let source = damage.inflate(1);
        for copy in copies.iter().skip(1) {
            damage = damage.union(&footprint(source, copy.map, None));
        }
    }
    Some(damage)
}

/// The four extreme pixel centres bound the whole transformed footprint. Round out to cover
/// bilinear taps. Leave enough integer headroom for masks and effects on distant source tiles.
fn footprint(tile: Rect, transform: Affine, copy: Option<&Placement>) -> Rect {
    let (x, y, u, v) = (tile.x0, tile.y0, tile.x1 - 1, tile.y1 - 1);
    let corners = [(x, y), (u, y), (x, v), (u, v)].map(|(x, y)| transform.apply(center(x, y)));
    if copy.is_some_and(|c| !c.may_intersect(corners)) {
        return Rect::EMPTY;
    }
    let bound = |v: f64| (v as i32).clamp(i32::MIN / 4, i32::MAX / 4);
    let span = |values: [f64; 4]| {
        let lo = values.into_iter().fold(f64::INFINITY, f64::min);
        let hi = values.into_iter().fold(f64::NEG_INFINITY, f64::max);
        (bound((lo - 0.5).floor()), bound((hi - 0.5).ceil() + 1.0))
    };
    let (x0, x1) = span(corners.map(|p| p.x));
    let (y0, y1) = span(corners.map(|p| p.y));
    Rect::new(x0, y0, x1, y1)
}

/// Interpolate associated colour, then return straight alpha as expected by the compositor.
/// Exclude taps from the discarded side, normalizing the remaining weights at the cut.
fn sample(buf: &Buffer, p: Point, original: &Placement) -> [f32; 4] {
    // Exact grid rotations and diagonal mirrors can land a few ulps off a pixel centre.
    // Avoid a faint extra row (and a one-pixel change to the apparent content bounds).
    let coordinate = |v: f64| {
        let v = v - 0.5;
        if (v - v.round()).abs() < 1e-8 { v.round() } else { v }
    };
    let (x, y) = (coordinate(p.x), coordinate(p.y));
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    if !buf.rect.contains(ix, iy) {
        return [0.; 4];
    }
    let (tx, ty) = ((x - f64::from(ix)) as f32, (y - f64::from(iy)) as f32);
    if tx == 0.0 && ty == 0.0 {
        return buf.get(ix, iy);
    }
    let mut out = [0.; 4];
    let mut weight = 0.;
    for (y, wy) in [(iy, 1. - ty), (iy + 1, ty)] {
        for (x, wx) in [(ix, 1. - tx), (ix + 1, tx)] {
            let w = wx * wy;
            if w <= 0. || !buf.rect.contains(x, y) || !original.includes(center(x, y)) {
                continue;
            }
            let px = buf.get(x, y);
            let a = w * px[3];
            for c in 0..3 {
                out[c] += a * px[c];
            }
            out[3] += a;
            weight += w;
        }
    }
    // Near the hub of a very thin sector none of the four pixel centers
    // may lie inside the wedge, even though the requested point does.
    // The pixel containing this point then supplies its own source color.
    if weight == 0. && matches!(original.region, LiveRegion::Sector(_)) {
        return buf.get(x.round() as i32, y.round() as i32);
    }
    let a = out[3];
    if a <= 0. || weight <= 0. {
        return [0.; 4];
    }
    [out[0] / a, out[1] / a, out[2] / a, a / weight]
}

pub(super) fn render_with<A: BufferAlloc>(layer: &Layer, rect: Rect, copies: &[Placement], cx: &Ctx, alloc: &A) -> Result<Option<Buffer>, A::Error> {
    let Some(mut dst) = unmasked_with(layer, rect, cx, alloc)? else { return Ok(None) };
    let Some((original, rest)) = copies.split_first().filter(|_| !rect.is_empty()) else { return Ok(Some(dst)) };
    let stride = rect.width() as usize;
    if original.axis.is_some() {
        for (y, row) in (rect.y0..rect.y1).zip(dst.px.chunks_exact_mut(stride)) {
            for (x, px) in (rect.x0..rect.x1).zip(row) {
                if !original.includes(center(x, y)) {
                    *px = [0.; 4];
                }
            }
        }
    }
    // The original is topmost. Opaque source tiles already have their
    // final result. Many small repeated Smart Objects also leave most
    // inverse tiles entirely outside their allocated cache.
    if dst.px.iter().all(|pixel| pixel[3] >= 1.) {
        return Ok(Some(dst));
    }
    let sparse = layer.surface().filter(|s| s.format().alpha && s.default_pixel().last() == Some(&0.));
    // Most requests are already tiles. Cap a full-frame effect or thumbnail request before
    // rotating its bounds (a single long, thin band might otherwise expand to a huge square).
    // Leave space for nested rotated tiles to avoid re-splitting them at each live folder.
    const SIDE: usize = 1024;
    for (i, copy) in rest.iter().enumerate() {
        let Some(inverse) = copy.map.inverse() else { continue };
        for y0 in (rect.y0..rect.y1).step_by(SIDE) {
            for x0 in (rect.x0..rect.x1).step_by(SIDE) {
                let tile = Rect::from_xywh(x0, y0, SIDE as u32, SIDE as u32).intersect(&rect);
                let src = footprint(tile, inverse, Some(copy));
                if src.is_empty() || sparse.is_some_and(|s| !s.has_tiles_in(src)) {
                    continue;
                }
                let Some(buf) = unmasked_with(layer, src, cx, alloc)? else { continue };
                for y in tile.y0..tile.y1 {
                    let offset = (y - rect.y0) as usize * stride + (x0 - rect.x0) as usize;
                    for (x, dst) in (x0..tile.x1).zip(&mut dst.px[offset..]) {
                        let point = center(x, y);
                        let source = inverse.apply(point);
                        // The editable source is topmost where an entire-layer reflection overlaps.
                        if dst[3] >= 1.0 || !copy.includes(source) {
                            continue;
                        }
                        let pixel = sample(&buf, source, original);
                        // A point on any mirror axis, including the axis of a child copy's
                        // parent, receives that source's coverage only once.
                        if pixel[3] <= 0.0
                            || (dst[3] > 0.0
                                && copies[..=i].iter().any(|p| {
                                    let other = p.map.apply(source);
                                    (other.x - point.x).abs() < 1e-8 && (other.y - point.y).abs() < 1e-8 && p.includes(source)
                                }))
                        {
                            continue;
                        }
                        *dst = psblend::composite(photocraft_color::BlendMode::Normal, pixel, *dst, 1.0);
                    }
                }
            }
        }
    }
    Ok(Some(dst))
}

/// Which placement contributes the topmost visible source pixel? A source hit
/// belongs to its ordinary layer, so a folder still offers its children there.
pub fn live_instance_at(doc: &Document, layer: &Layer, x: i32, y: i32) -> Option<usize> {
    let options = layer.live_symmetry.as_ref()?;
    let copies = placements(doc, layer.id).ok()?;
    let original = copies.first()?;
    let tile = Rect::from_xywh(x, y, 1, 1);
    if tile.is_empty() || super::render_layer_in(doc, layer, tile).get(x, y)[3] <= 0. {
        return None;
    }
    let patterns = super::pattern::PreparedPatterns::new(&doc.patterns, super::pattern::PREPARED_PATTERN_BYTES).in_doc(doc);
    let cx = Ctx { doc: None, ..Ctx::for_doc(doc, &patterns) };
    for (index, copy) in copies.iter().enumerate() {
        if index > 0 && !options.selectable {
            break;
        }
        let inv = copy.map.inverse()?;
        let point = inv.apply(center(x, y));
        if !copy.includes(point) {
            continue;
        }
        let src = footprint(tile, inv, Some(copy));
        if !src.is_empty()
            && let Some(buf) = unmasked_with(layer, src, &cx, &super::InfallibleBufferAlloc).ok()?
            && sample(&buf, point, original)[3] > 0.
        {
            return Some(index);
        }
    }
    None
}

#[cfg(test)]
mod tests;
