//! The original, offset, normal and radial guides all resolve to a single polyline
//! at pen-down. Its accumulated lengths distinguish branches at crossings. A sparse
//! stream follows corners between samples instead of painting a chord through them.
use super::{Constraint, EPS, MAX_COORDINATE, MAX_POINTS, Mode, Outline, Pt, add, cross, dot, len, normal, rotate, scale, sub, unit, valid};
use crate::perspective::{Projection, Vanishing};
use std::{collections::VecDeque, f64::consts::TAU};

const MAX_TRACE: usize = 256;

#[derive(Clone, Copy, Debug)]
struct Hit {
    point: Pt,
    edge: usize,
    fraction: f64,
    distance: f64,
}

#[derive(Clone, Copy)]
struct Side {
    point: Pt,
    axis: Pt,
}

impl Side {
    fn intersection(self, other: Self) -> Option<Pt> {
        let v = cross(self.axis, other.axis);
        if v.abs() < EPS {
            return None;
        }
        let distance = cross(sub(other.point, self.point), other.axis) / v;
        Some(add(self.point, scale(self.axis, distance)))
    }

    fn outside(self, p: Pt, sign: f64) -> bool {
        sign * cross(self.axis, sub(p, self.point)) < -EPS
    }
}

impl Outline {
    pub fn distance(&self, p: Pt) -> f64 {
        self.closest(p).map_or(f64::INFINITY, |h| h.distance)
    }

    /// Distance for choosing between rulers. Include the same optional endpoint
    /// extensions that are eligible at pen-down, without cloning a reflected guide.
    pub fn acquisition_distance(&self, p: Pt, c: &Constraint) -> f64 {
        self.acquire(p, c).map_or(f64::INFINITY, |h| h.distance)
    }

    /// Candidate ranking uses the same visible, projected endpoint extensions
    /// as acquisition. An image-space extension could cross the plane's horizon
    /// and claim strokes that belong to a different, nearer ruler.
    pub fn projected_acquisition_distance(&self, projection: &Projection, p: Pt, c: &Constraint) -> f64 {
        let Ok(base) = projection.outline(self) else { return f64::INFINITY };
        if c.extend && c.mode == Mode::Along && !self.closed {
            let mut extended = self.clone();
            extended.extend();
            projection.clip(&extended, p).map_or(f64::INFINITY, |path| path.distance(p))
        } else {
            base.distance(p)
        }
    }

    fn acquire(&self, p: Pt, c: &Constraint) -> Option<Hit> {
        let mut best = self.closest(p)?;
        if c.mode != Mode::Along || !c.extend || self.closed {
            return Some(best);
        }
        for (edge, start) in [(0, true), (self.edges() - 1, false)] {
            let (a, b) = self.edge(edge);
            let axis = unit(sub(b, a));
            let origin = if start { a } else { b };
            let step = dot(sub(p, origin), axis).clamp(-MAX_COORDINATE, MAX_COORDINATE);
            if (start && step >= 0.0) || (!start && step <= 0.0) {
                continue;
            }
            let point = add(origin, scale(axis, step));
            let distance = len(sub(point, p));
            if distance < best.distance {
                best = Hit { point, edge, fraction: if start { 0.0 } else { 1.0 }, distance };
            }
        }
        Some(best)
    }

    fn closest(&self, p: Pt) -> Option<Hit> {
        self.closest_in(p, |_| Some((0.0, 1.0)))
    }

    fn closest_in(&self, p: Pt, bounds: impl Fn(usize) -> Option<(f64, f64)>) -> Option<Hit> {
        let mut best = None;
        let mut best_sq = f64::INFINITY;
        for edge in 0..self.edges() {
            let Some((lo, hi)) = bounds(edge) else { continue };
            let (a, b) = self.edge(edge);
            let v = sub(b, a);
            let sq = dot(v, v);
            if sq <= EPS * EPS {
                continue;
            }
            let fraction = (dot(v, sub(p, a)) / sq).clamp(lo, hi);
            let point = add(a, scale(v, fraction));
            let gap = sub(p, point);
            let d = dot(gap, gap);
            if d < best_sq {
                best_sq = d;
                best = Some(Hit { point, edge, fraction, distance: d.sqrt() });
            }
        }
        best
    }

    fn extend(&mut self) {
        if self.closed || self.points.len() < 2 {
            return;
        }
        let n = self.points.len();
        let start = self.points[0];
        let end = self.points[n - 1];
        self.points.push(add(end, scale(unit(sub(end, self.points[n - 2])), MAX_COORDINATE)));
        self.points.insert(0, add(start, scale(unit(sub(start, self.points[1])), MAX_COORDINATE)));
    }

    fn perpendicular(&self, hit: Hit) -> Self {
        let (a, b) = self.edge(hit.edge);
        let base = normal(unit(sub(b, a)));
        // Interpolate the normals on smooth samples, keep a sharp corner's edge normal.
        let smooth = |i| {
            let n = self.vertex_normal(i);
            if dot(n, base) > 0.998 { n } else { base }
        };
        let n = unit(mix(smooth(hit.edge), smooth((hit.edge + 1) % self.points.len()), hit.fraction));
        let v = scale(n, MAX_COORDINATE);
        Self { points: vec![sub(hit.point, v), add(hit.point, v)], closed: false }
    }

    // On a deep ellipse inset the high-curvature ends disappear. Intersect
    // the shifted half-planes in contour order so folded edges cannot form
    // loops. A non-convex outline goes through the general join code instead.
    fn inset(&self, d: f64) -> Option<Self> {
        let sign = d.signum();
        let mut lines = VecDeque::<Side>::with_capacity(self.points.len());
        let mut turns = 0.0;
        let mut prev = unit(sub(self.points[0], self.points[self.points.len() - 1]));
        for i in 0..self.edges() {
            let (a, b) = self.edge(i);
            let axis = unit(sub(b, a));
            let turn = cross(prev, axis).atan2(dot(prev, axis)) * sign;
            if turn < -EPS {
                return None;
            }
            turns += turn;
            prev = axis;
            if i > 0 && turn < EPS {
                continue;
            }
            let line = Side { point: add(a, scale(normal(axis), d)), axis };
            while lines.len() > 1 {
                let n = lines.len();
                if !line.outside(lines[n - 2].intersection(lines[n - 1])?, sign) {
                    break;
                }
                lines.pop_back();
            }
            while lines.len() > 1 && line.outside(lines[0].intersection(lines[1])?, sign) {
                lines.pop_front();
            }
            lines.push_back(line);
        }
        if (turns - TAU).abs() > 1e-5 {
            return None;
        }
        while lines.len() > 2 {
            let n = lines.len();
            if lines[0].outside(lines[n - 2].intersection(lines[n - 1])?, sign) {
                lines.pop_back();
            } else if lines[n - 1].outside(lines[0].intersection(lines[1])?, sign) {
                lines.pop_front();
            } else {
                break;
            }
        }
        let n = lines.len();
        if n < 3 {
            return Some(Self::default());
        }
        let points = (0..n).map(|i| lines[(i + n - 1) % n].intersection(lines[i])).collect::<Option<_>>()?;
        Some(Self { points, closed: true })
    }

    /// A constant-width contour. Intersect the shifted edge lines at inside corners
    /// and walk around exterior corners at fixed radius. Bound acute mitres.
    fn offset(&self, hit: Hit, start: Pt) -> Self {
        if hit.distance <= EPS {
            return self.clone();
        }
        let (a, b) = self.edge(hit.edge);
        let shift = dot(normal(unit(sub(b, a))), sub(start, hit.point));
        let d = if hit.fraction == 0.0 || hit.fraction == 1.0 {
            if self.closed || (hit.edge != 0 || hit.fraction != 0.0) && (hit.edge + 1 != self.edges() || hit.fraction != 1.0) {
                hit.distance.copysign(shift)
            } else {
                shift
            }
        } else {
            shift
        };
        if self.closed
            && let Some(inset) = self.inset(d)
        {
            return inset;
        }
        let mut points = Vec::new();
        let n = self.points.len();
        for (i, &p) in self.points.iter().enumerate() {
            let u = unit(sub(p, self.points[(i + n - 1) % n]));
            let v = unit(sub(self.points[(i + 1) % n], p));
            let turn = cross(u, v).atan2(dot(u, v));
            if !self.closed && (i == 0 || i + 1 == n) {
                points.push(add(p, scale(normal(if i == 0 { v } else { u }), d)));
            } else if d * turn < 0.0 && turn.abs() > 0.08 {
                let steps = ((turn.abs() / 0.12).ceil() as usize).min(1 + (MAX_POINTS - n) / n);
                for j in 0..=steps {
                    points.push(add(p, rotate(scale(normal(u), d), turn * j as f64 / steps as f64)));
                }
            } else {
                let bisector = normal(unit(add(u, v)));
                points.push(add(p, scale(bisector, d / dot(bisector, normal(u)).max(0.25))));
            }
        }
        Self { points, closed: self.closed }
    }

    /// Scale around the chosen pivot. Of potentially several intersections with
    /// the ray, use the one nearest the press. A line through the pivot or an
    /// open outline outside the ray has no proportional copy through that point.
    fn proportional(&self, pivot: Pt, start: Pt) -> Option<Self> {
        let ray = sub(start, pivot);
        let radius = len(ray);
        if radius < EPS {
            return None;
        }
        let direction = unit(ray);
        let mut nearest = None;
        let mut best = f64::INFINITY;
        for i in 0..self.edges() {
            let (a, b) = self.edge(i);
            let v = sub(b, a);
            let den = cross(v, direction);
            if den.abs() < EPS {
                continue;
            }
            let s = cross(sub(pivot, a), direction) / den;
            let t = dot(add(sub(a, pivot), scale(v, s)), direction);
            if (-EPS..=1.0 + EPS).contains(&s) && t > EPS && (radius - t).abs() < best {
                nearest = Some(t);
                best = (radius - t).abs();
            }
        }
        let factor = radius / nearest?;
        let points = self.points.iter().map(|&p| add(pivot, scale(sub(p, pivot), factor))).collect();
        Some(Self { points, closed: self.closed })
    }
}

fn mix(a: Pt, b: Pt, t: f64) -> Pt {
    add(a, scale(sub(b, a), t))
}

#[derive(Clone, Copy, Debug)]
struct Spoke {
    pivot: Pt,
    radius: f64,
    bend: f64,
}

impl Spoke {
    fn guide(self, start: Pt) -> Outline {
        let ray = sub(start, self.pivot);
        let radius = len(ray);
        let extent = MAX_COORDINATE.max(radius + 1.0);
        if self.bend == 0.0 {
            return Outline { points: vec![self.pivot, add(self.pivot, scale(unit(ray), extent))], closed: false };
        }
        // Relative to the reference radius the angle grows linearly, then
        // approaches twice the bend asymptotically. The continuous derivative
        // keeps a stroke smooth outside the ring without an unbounded spiral.
        let angle = |r: f64| if r <= self.radius { self.bend * r / self.radius } else { self.bend * (2.0 - self.radius / r) };
        let base = ray[1].atan2(ray[0]) - angle(radius);
        let steps = (self.bend.abs() * 180.0 / TAU).ceil() as usize + 64;
        let mut points = Vec::with_capacity(2 * steps + 2);
        let mut inserted = false;
        for i in 0..=2 * steps {
            let t = i as f64 / steps as f64;
            let r = if i <= steps { self.radius * t } else { self.radius / (2.0 - t) };
            let r = r.min(extent);
            if !inserted && r >= radius {
                points.push(start);
                inserted = true;
            }
            points.push(add(self.pivot, rotate([r, 0.0], base + angle(r))));
            if r >= extent {
                break;
            }
        }
        Outline { points, closed: false }
    }
}

#[derive(Clone, Debug)]
enum Pending {
    Radial(Spoke),
    ProjectedRadial { spoke: Spoke, projection: Projection },
    Axes { origin: Pt, directions: Vec<Pt>, zoom: f64 },
}

/// Choose geometry in source coordinates before a camera projects the result.
/// Screen acquisition limits and strength are deliberately handled by callers.
fn constrained(mut path: Outline, hit: Hit, pivot: Pt, constraint: &Constraint, start: Pt) -> Option<(Outline, Option<Spoke>)> {
    let mut pending = None;
    match constraint.mode {
        Mode::Along if constraint.parallel => {
            path = if constraint.proportional { path.proportional(pivot, start)? } else { path.offset(hit, start) };
        }
        Mode::Along => {}
        Mode::Perpendicular => path = path.perpendicular(hit),
        Mode::Radial => {
            let radius = path.points.iter().map(|&p| len(sub(p, pivot))).fold(EPS, f64::max);
            let spoke = Spoke { pivot, radius, bend: constraint.bend.to_radians() };
            if len(sub(start, pivot)) < EPS {
                pending = Some(spoke);
            } else {
                path = spoke.guide(start);
            }
        }
    }
    path.clean();
    if constraint.extend && constraint.mode == Mode::Along {
        path.extend();
    }
    Some((path, pending))
}

/// One immutable trajectory for the stroke, with a moving position on it.
/// Coordinates alone change. The caller retains pen channels and controls undo.
#[derive(Clone, Debug)]
pub struct Track {
    path: Outline,
    lengths: Vec<f64>,
    last: Hit,
    raw: Pt,
    strength: f64,
    pending: Option<Pending>,
}

impl Track {
    pub fn begin(outline: &Outline, pivot: Pt, constraint: &Constraint, start: Pt) -> Option<Self> {
        if !valid(start) || !valid(pivot) || constraint.check().is_err() || constraint.strength == 0.0 {
            return None;
        }
        if !(2..=MAX_POINTS).contains(&outline.points.len()) || !outline.points.iter().copied().all(valid) {
            return None;
        }
        let mut path = outline.clone();
        path.clean();
        let hit = path.acquire(start, constraint)?;
        if constraint.distance > 0.0 && hit.distance > constraint.distance {
            return None;
        }
        let (path, pending) = constrained(path, hit, pivot, constraint, start)?;
        Self::from_path(path, start, constraint.strength, pending.map(Pending::Radial))
    }

    /// Parallel, normal and radial guides are constructed on the ruler's
    /// plane, then projected. Acquisition and stroke strength remain in pixels.
    pub fn begin_projected(outline: &Outline, pivot: Pt, constraint: &Constraint, start: Pt, projection: &Projection) -> Option<Self> {
        if !valid(start) || !valid(pivot) || constraint.check().is_err() || constraint.strength == 0.0 {
            return None;
        }
        let distance = outline.projected_acquisition_distance(projection, start, constraint);
        if !distance.is_finite() || constraint.distance > 0. && distance > constraint.distance {
            return None;
        }
        let local_start = projection.unproject(start)?;
        let mut source = outline.clone();
        source.clean();
        let hit = source.acquire(local_start, constraint)?;
        let (path, pending) = constrained(source, hit, pivot, constraint, local_start)?;
        let path = projection.clip(&path, start)?;
        let pending = pending.map(|spoke| Pending::ProjectedRadial { spoke, projection: *projection });
        Self::from_path(path, start, constraint.strength, pending)
    }

    /// A fixed axis needs no aiming. Auto waits for clear travel away from the press.
    /// That choice stays fixed until the caller ends the stroke.
    pub fn begin_axes(start: Pt, axes: &[Vanishing], strength: f64) -> Option<Self> {
        if !valid(start) || !(0.0..=1.0).contains(&strength) || strength == 0.0 {
            return None;
        }
        let directions: Vec<_> = axes.iter().take(3).filter_map(|axis| axis.direction(start)).collect();
        let path = axis_line(start, *directions.first()?);
        let pending = (directions.len() > 1).then_some(Pending::Axes { origin: start, directions, zoom: 1. });
        Self::from_path(path, start, strength, pending)
    }

    /// Keep the acquisition radius constant on screen. Capture this at pen-down.
    pub fn set_axis_zoom(&mut self, scale: f64) {
        if let Some(Pending::Axes { zoom, .. }) = &mut self.pending
            && scale.is_finite()
            && scale > 0.
        {
            *zoom = scale;
        }
    }

    pub fn aiming(&self) -> bool {
        matches!(self.pending, Some(Pending::Axes { .. }))
    }

    /// A pen lift before the normal aim distance still draws a short line.
    pub fn trace_end(&mut self, at: Pt) -> Vec<Pt> {
        if let Some(Pending::Axes { zoom, .. }) = &mut self.pending {
            *zoom = f64::INFINITY;
        }
        self.trace(at)
    }

    fn from_path(mut path: Outline, start: Pt, strength: f64, pending: Option<Pending>) -> Option<Self> {
        path.clean();
        if !path.points.iter().copied().all(valid) {
            return None;
        }
        let last = path.closest(start)?;
        let mut track = Self { path, lengths: Vec::new(), last, raw: start, strength, pending };
        track.measure();
        Some(track)
    }

    /// When the pen starts precisely on the pivot, first motion chooses the spoke.
    pub fn guide(&self) -> Outline {
        if self.pending.is_some() { Outline::default() } else { self.path.clone() }
    }

    pub fn project(&mut self, p: Pt) -> Pt {
        self.advance(p, None)
    }

    /// Include intermediate corners for a sparse input stream, omitting the prior
    /// point. While aiming this returns no samples. Once locked, the final
    /// point matches project() on the same input and state.
    pub fn trace(&mut self, p: Pt) -> Vec<Pt> {
        let mut result = Vec::new();
        let end = self.advance(p, Some(&mut result));
        if !self.aiming() {
            result.push(end);
        }
        result
    }

    fn measure(&mut self) {
        self.lengths.clear();
        self.lengths.push(0.0);
        let mut length = 0.0;
        for i in 0..self.path.edges() {
            let (a, b) = self.path.edge(i);
            length += len(sub(a, b));
            self.lengths.push(length);
        }
    }

    fn position(&self, h: Hit) -> f64 {
        let a = self.lengths[h.edge];
        a + (self.lengths[h.edge + 1] - a) * h.fraction
    }

    fn travel(&self, start: f64, h: Hit) -> f64 {
        let d = self.position(h) - start;
        let length = self.lengths[self.path.edges()];
        if self.path.closed && d.abs() > length * 0.5 { d - length.copysign(d) } else { d }
    }

    fn closest_reachable(&self, p: Pt, from: f64, reach: f64) -> Option<Hit> {
        let length = self.lengths[self.path.edges()];
        if self.path.closed && reach >= length * 0.5 {
            return self.path.closest(p);
        }
        let mut best: Option<Hit> = None;
        // Unwrap the closed seam in either direction. Clip each edge before
        // projecting: rejecting its full-edge projection can strand the cursor
        // at a corner even while the pen keeps moving along the next edge.
        for shift in [0.0, -length, length].into_iter().take(if self.path.closed { 3 } else { 1 }) {
            let hit = self.path.closest_in(p, |edge| {
                let start = self.lengths[edge];
                let end = self.lengths[edge + 1];
                let size = end - start;
                if size <= EPS {
                    return None;
                }
                let lo = start.max(from - reach + shift);
                let hi = end.min(from + reach + shift);
                (lo <= hi).then_some(((lo - start) / size, (hi - start) / size))
            });
            if let Some(hit) = hit
                && best.is_none_or(|b| hit.distance < b.distance)
            {
                best = Some(hit);
            }
        }
        best
    }

    fn advance(&mut self, p: Pt, samples: Option<&mut Vec<Pt>>) -> Pt {
        if !valid(p) {
            return self.raw;
        }
        if let Some(pending) = &self.pending {
            let (origin, path) = match pending {
                Pending::Radial(spoke) => {
                    if len(sub(p, spoke.pivot)) < EPS {
                        return spoke.pivot;
                    }
                    (spoke.pivot, Some(spoke.guide(p)))
                }
                Pending::ProjectedRadial { spoke, projection } => {
                    let Some(local) = projection.unproject(p) else { return self.raw };
                    if len(sub(local, spoke.pivot)) < EPS {
                        return self.raw;
                    }
                    (self.raw, projection.clip(&spoke.guide(local), self.raw))
                }
                Pending::Axes { origin, directions, zoom } => {
                    let Some(d) = aimed_direction(sub(p, *origin), directions, *zoom) else { return *origin };
                    (*origin, Some(axis_line(*origin, d)))
                }
            };
            let Some(mut path) = path else { return self.raw };
            path.clean();
            let Some(hit) = path.closest(origin) else { return self.raw };
            self.last = hit;
            self.path = path;
            self.measure();
            self.pending = None;
        }
        let from = self.position(self.last);
        // Crossing branches can be fractions of a pixel apart in the document
        // but far apart along the contour. Restrict the search by brush travel.
        let reach = 3.0 * len(sub(self.raw, p)) + 1.0;
        let next = self.closest_reachable(p, from, reach).unwrap_or(self.last);
        if let Some(out) = samples {
            self.intermediate(next, p, out);
        }
        self.raw = p;
        self.last = next;
        mix(p, next.point, self.strength)
    }

    fn intermediate(&self, next: Hit, p: Pt, out: &mut Vec<Pt>) {
        let from = self.position(self.last);
        let travel = self.travel(from, next);
        if travel.abs() < EPS {
            return;
        }
        let edges = self.path.edges();
        let forward = travel > 0.0;
        let mut i = if forward { self.last.edge + 1 } else { self.last.edge };
        let mut distance = if forward { self.lengths[i] - from } else { from - self.lengths[i] };
        for _ in 0..edges {
            if distance >= travel.abs() - EPS {
                break;
            }
            if distance > EPS {
                let fraction = distance / travel.abs();
                let raw = mix(self.raw, p, fraction);
                out.push(mix(raw, self.path.points[i % self.path.points.len()], self.strength));
            }
            if forward {
                if i == edges {
                    i = 0
                }
                distance += self.lengths[i + 1] - self.lengths[i];
                i += 1;
            } else {
                if i == 0 {
                    i = edges
                }
                distance += self.lengths[i] - self.lengths[i - 1];
                i -= 1;
            }
        }
        if out.len() >= MAX_TRACE {
            let total = out.len();
            for i in 0..MAX_TRACE - 1 {
                out[i] = out[(i + 1) * total / MAX_TRACE];
            }
            out.truncate(MAX_TRACE - 1);
        }
    }
}

// Rank by perpendicular error in screen points. Wait longer if both lines
// fit equally well, but always resolve by the outer radius. Short strokes
// resolve on release. No sample is painted down a provisional direction.
fn aimed_direction(travel: Pt, directions: &[Pt], zoom: f64) -> Option<Pt> {
    let distance = len(travel);
    if distance <= EPS || distance * zoom < 8. {
        return None;
    }
    let mut best = f64::INFINITY;
    let mut second = best;
    let mut selected = None;
    for &d in directions {
        let error = cross(travel, d).abs();
        if error < best {
            second = best;
            best = error;
            selected = Some(d);
        } else {
            second = second.min(error);
        }
    }
    if distance * zoom < 18. && (second - best) * zoom < 2. {
        return None;
    }
    selected
}

fn axis_line(origin: Pt, direction: Pt) -> Outline {
    let mut lo = -MAX_COORDINATE;
    let mut hi = MAX_COORDINATE;
    for i in 0..2 {
        if direction[i].abs() > EPS {
            let a = (-8. * MAX_COORDINATE - origin[i]) / direction[i];
            let b = (8. * MAX_COORDINATE - origin[i]) / direction[i];
            lo = lo.max(a.min(b));
            hi = hi.min(a.max(b));
        }
    }
    Outline { points: vec![add(origin, scale(direction, lo)), add(origin, scale(direction, hi))], closed: false }
}
