use super::{Affine, DocState, Document, DrawingRuler, LayerId, Outline, Point, Track, same_transform, symmetry};
use photocraft_doc::perspective::PerspectiveState;
use photocraft_geom::perspective::Vanishing;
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
    guides_with(st, &st.doc.perspectives)
}

/// The on-canvas camera editor supplies a draft state so every linked guide
/// previews the same camera without changing document history during a drag.
pub fn guides_with<'a>(st: &'a DocState, perspective: &PerspectiveState) -> Vec<(&'a DrawingRuler, Outline)> {
    st.doc
        .drawing_rulers
        .iter()
        .filter(|r| r.visible && r.opacity > 0. && eligible(&st.doc, r.owner, st.active_layer))
        .filter_map(|r| Some((r, r.projected_outline(perspective).ok()?)))
        .collect()
}

pub fn reflected(st: &DocState) -> Vec<(&DrawingRuler, Outline)> {
    let mut out = vec![];
    let mut budget = 262144usize;
    for (r, base) in guides(st) {
        for a in copies(st, st.active_layer, center(r, &st.doc.perspectives)) {
            let Some(left) = budget.checked_sub(base.points.len()) else { return out };
            budget = left;
            out.push((r, mirrored(&base, a)))
        }
    }
    out
}

pub fn start(st: &DocState, point: [f64; 2]) -> Option<Track> {
    stroke_for_layer(st, st.active_layer, point).map(|(_, t)| t)
}

fn center(r: &DrawingRuler, state: &PerspectiveState) -> [f64; 2] {
    r.projection(state).ok().flatten().and_then(|p| p.project(r.geometry.center)).unwrap_or(r.geometry.center)
}

/// A stroke has one constraint source. Merely opening a panel does not change
/// this saved choice, and the selected axis stays fixed until pen-up.
pub fn stroke_for_layer(st: &DocState, id: Option<LayerId>, point: [f64; 2]) -> Option<(Option<&DrawingRuler>, Track)> {
    let state = &st.doc.perspectives;
    if !state.draw_axes {
        return start_for_layer(st, id, point).map(|(r, t)| (Some(r), t));
    }
    let axes = perspective_axes(state)?;
    let directions = state.axis.index().map_or(axes.as_slice(), |i| &axes[i..=i]);
    Track::begin_axes(point, directions, state.strength).map(|t| (None, t))
}

/// Keep the preview and stroke acquisition in the same transformed coordinates.
/// Retain the family order even for directions parallel to the image plane.
pub fn perspective_axes(state: &PerspectiveState) -> Option<[Vanishing; 3]> {
    let plane = state.plane(state.active_plane?)?;
    let setup = state.setup(plane.setup)?;
    let axis = |i| {
        Some(match setup.camera.vanishing(plane.pose.axis(i))? {
            Vanishing::Point(p) => Vanishing::Point(map_point(setup.canvas, p)),
            Vanishing::Direction([x, y]) => {
                let [a, b, c, d, ..] = setup.canvas.m;
                Vanishing::Direction([a * x + c * y, b * x + d * y])
            }
        })
    };
    Some([axis(0)?, axis(1)?, axis(2)?])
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
        let Ok(base) = r.projected_outline(&st.doc.perspectives) else { continue };
        let Ok(projector) = r.projection(&st.doc.perspectives) else { continue };
        let source = if projector.is_some() { r.resolved_source_outline(&st.doc.perspectives).ok() } else { None };
        let maps = copies(st, id, center(r, &st.doc.perspectives));
        for a in std::iter::once(Affine::IDENTITY).chain(maps) {
            let Some(inv) = a.inverse() else { continue };
            let at = map_point(inv, point);
            let distance = match (&projector, &source) {
                (Some(projector), Some(source)) => source.projected_acquisition_distance(projector, at, &r.constraint),
                _ => base.acquisition_distance(at, &r.constraint),
            };
            if distance >= best {
                continue;
            }
            if let (Some(projection), Some(source)) = (&projector, &source) {
                let Ok(projection) = projection.then(a) else { continue };
                if let Some(track) = Track::begin_projected(source, r.pivot.unwrap_or(r.geometry.center), &r.constraint, point, &projection) {
                    result = Some((r, track));
                    best = distance;
                }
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
