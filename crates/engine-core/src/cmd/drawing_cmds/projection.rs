use super::{Affine, DocState, Document, DrawingRuler, LayerId, Outline, Point, Track, same_transform, symmetry};
use symmetry::StrokeSymmetry;

fn eligible(doc: &Document, owner: Option<LayerId>, target: Option<LayerId>) -> bool {
    let Some(owner) = owner else { return true };
    let Some(id) = target else { return false };
    let index = doc.layers.index();
    doc.layer(owner).is_some() && std::iter::successors(Some(id), |&i| index.parent(i)).take(photocraft_doc::MAX_GROUP_DEPTH + 1).any(|i| i == owner)
}

fn map_point(a: Affine, p: [f64; 2]) -> [f64; 2] {
    let q = a.apply(Point::new(p[0], p[1]));
    [q.x, q.y]
}

fn copies(st: &DocState, id: Option<LayerId>, center: [f64; 2]) -> Vec<Affine> {
    let mut maps = match symmetry::resolve_stroke(st, id, center) {
        Ok(Some(StrokeSymmetry::Mirrors(maps))) => maps,
        Ok(Some(StrokeSymmetry::Plain(sym))) => sym.preset().map_or_else(Vec::new, |p| p.transforms()),
        _ => Vec::new(),
    };
    // Raster copies can be painted from either side. Live folders replicate
    // their source at composite time and do not own a second drawing surface.
    maps.retain(|a| !same_transform(a, &Affine::IDENTITY));
    maps
}

fn mirrored(base: &Outline, a: Affine) -> Outline {
    Outline { points: base.points.iter().map(|&p| map_point(a, p)).collect(), closed: base.closed }
}

pub fn guides(st: &DocState) -> Vec<(&DrawingRuler, Outline)> {
    st.doc
        .drawing_rulers
        .iter()
        .filter(|r| r.visible && r.opacity > 0. && eligible(&st.doc, r.owner, st.active_layer))
        .filter_map(|r| Some((r, r.outline().ok()?)))
        .collect()
}

pub fn reflected(st: &DocState) -> Vec<(&DrawingRuler, Outline)> {
    let mut out = vec![];
    let mut budget = 262144usize;
    for (r, base) in guides(st) {
        for a in copies(st, st.active_layer, r.geometry.center) {
            let Some(left) = budget.checked_sub(base.points.len()) else { return out };
            budget = left;
            out.push((r, mirrored(&base, a)))
        }
    }
    out
}

pub fn start(st: &DocState, point: [f64; 2]) -> Option<Track> {
    start_with_ruler(st, point).map(|(_, t)| t)
}
pub fn start_with_ruler(st: &DocState, point: [f64; 2]) -> Option<(&DrawingRuler, Track)> {
    start_for_layer(st, st.active_layer, point)
}
pub fn start_for_layer(st: &DocState, id: Option<LayerId>, point: [f64; 2]) -> Option<(&DrawingRuler, Track)> {
    let mut best = f64::INFINITY;
    let mut result = None;
    // Newest guide wins exact ties. Use inverse rigid transforms for hit testing,
    // allocating a reflected outline only when the pointer is closer to it.
    for r in st.doc.drawing_rulers.iter().rev().filter(|r| r.enabled && eligible(&st.doc, r.owner, id)) {
        let Ok(base) = r.outline() else { continue };
        let maps = copies(st, id, r.geometry.center);
        for a in std::iter::once(Affine::IDENTITY).chain(maps) {
            let Some(inv) = a.inverse() else { continue };
            let distance = base.acquisition_distance(map_point(inv, point), &r.constraint);
            if distance >= best {
                continue;
            }
            let pivot = map_point(a, r.pivot.unwrap_or(r.geometry.center));
            let mut constraint = r.constraint;
            if a.determinant() < 0. {
                constraint.bend = -constraint.bend
            }
            let copy;
            let outline = if a == Affine::IDENTITY {
                &base
            } else {
                copy = mirrored(&base, a);
                &copy
            };
            if let Some(track) = Track::begin(outline, pivot, &constraint, point) {
                result = Some((r, track));
                best = distance;
            }
        }
    }
    result
}
