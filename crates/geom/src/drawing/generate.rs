//! Generate unrotated geometry at the origin, apply the ordered modifier stack, then
//! place it. No transform modifies the source parameters or the imported curve.
use super::{EPS, Geometry, MAX_POINTS, Modifier, ModifierKind, Outline, Pt, Shape, add, cross, dot, len, normal, rotate, scale, sub, unit, valid};
use std::f64::consts::{FRAC_PI_2, TAU};

impl Geometry {
    pub fn outline(&self) -> Result<Outline, String> {
        self.outline_with_quality(1.)
    }

    /// Generate source curves finely enough for the estimated final pixel
    /// magnification. Straight corners and captured polyline vertices stay
    /// exact. The same outline budget applies before and after projection.
    pub fn outline_with_quality(&self, magnification: f64) -> Result<Outline, String> {
        self.check()?;
        if !magnification.is_finite() || magnification <= 0. {
            return Err("Invalid ruler curve magnification".into());
        }
        let quality = magnification.max(1.);
        let mut out = self.base(quality)?;
        out.clean();
        if out.points.len() < 2 {
            return Err("The ruler needs at least two distinct points.".into());
        }
        if self.corner > 0.0
            && (!self.custom.is_empty() || matches!(self.shape, Shape::Rectangle | Shape::RoundedRectangle | Shape::Polygon | Shape::Star | Shape::Gear))
        {
            out = rounded(&out, self.corner, quality)?;
        }
        for m in self.modifiers.iter().filter(|m| m.enabled && m.amount != 0.0) {
            m.apply(&mut out, quality)?;
            out.clean();
            if out.points.len() < 2 || !out.points.iter().copied().all(valid) {
                return Err("The modifier stack collapses the ruler or exceeds the drawing bounds.".into());
            }
        }
        for p in &mut out.points {
            *p = add(self.center, rotate(*p, self.rotation.to_radians()));
            if !valid(*p) {
                return Err("Ruler coordinates exceed the drawing bounds.".into());
            }
        }
        Ok(out)
    }

    fn base(&self, quality: f64) -> Result<Outline, String> {
        let mut closed = self.closed;
        let (w, h) = (self.width * 0.5, self.height * 0.5);
        if !self.custom.is_empty() {
            let points = self.custom.iter().map(|p| [self.width * p[0], self.height * p[1]]).collect();
            return Ok(Outline { points, closed });
        }
        let start = self.start.to_radians();
        let sweep = self.sweep.to_radians();
        let phase = self.phase.to_radians();
        let n = self.count as usize;
        let points = match self.shape {
            Shape::Line => vec![[-w, 0.0], [w, 0.0]],
            Shape::Rectangle | Shape::RoundedRectangle => vec![[-w, -h], [w, -h], [w, h], [-w, h]],
            Shape::Arc | Shape::Circle | Shape::Ellipse => {
                let h = if self.shape == Shape::Circle { w } else { h };
                let full = self.sweep.abs() == 360.0;
                closed |= full;
                let steps = curve_steps(w.max(h), sweep, quality)?;
                sample(steps, full, |t| ellipse(w, h, start + sweep * t))
            }
            Shape::Spiral => {
                let angle = self.turns * TAU;
                sample(curve_steps(w.max(h), angle, quality)?, false, |t| scale(ellipse(w, h, start + angle * t), t.powf(self.growth)))
            }
            Shape::Wave => {
                let steps = limit_samples((self.frequency * 64.0 * quality.sqrt()).ceil() as usize, MAX_POINTS - 1, quality)?;
                sample(steps, false, |t| [w * (2.0 * t - 1.0), -self.amplitude * (TAU * self.frequency * t + phase).sin()])
            }
            Shape::Polygon => sample(n, true, |t| ellipse(w, h, TAU * t - FRAC_PI_2)),
            Shape::Flower => sample(
                limit_samples(((n * 48) as f64 * quality.sqrt()).ceil() as usize, MAX_POINTS - 1, quality)?.max(curve_steps(w.max(h), TAU, quality)?),
                true,
                |t| {
                    let a = TAU * t;
                    let profile = self.count as f64 * a + phase;
                    let r = self.inner + (1.0 - self.inner) * (0.5 + 0.5 * (profile + self.skew * profile.sin()).cos());
                    scale(ellipse(w, h, a - FRAC_PI_2), r)
                },
            ),
            Shape::Star | Shape::Gear => self.teeth(w, h),
        };
        Ok(Outline { points, closed })
    }

    // A point and a flat tooth are the same construction. At zero width the two
    // vertices of that plateau coincide and are removed before corner rounding.
    fn teeth(&self, w: f64, h: f64) -> Vec<Pt> {
        let step = TAU / self.count as f64;
        let shift = self.skew * (1.0 - self.tip - self.root).max(0.0) * 0.5;
        let mut points = Vec::with_capacity(self.count as usize * 4);
        for i in 0..self.count {
            let a = i as f64 * step - FRAC_PI_2;
            for (radius, offset, width) in [(1.0, shift, self.tip), (self.inner, 0.5, self.root)] {
                for sign in [-1.0, 1.0] {
                    points.push(scale(ellipse(w, h, a + (offset + sign * width * 0.5) * step), radius));
                }
            }
        }
        points
    }
}

fn ellipse(w: f64, h: f64, a: f64) -> Pt {
    let (s, c) = a.sin_cos();
    [w * c, h * s]
}

/// Bound the chord error close to a tenth of a pixel, subject to the outline budget.
fn curve_steps(r: f64, angle: f64, quality: f64) -> Result<usize, String> {
    let step = (0.8 / (r * quality)).sqrt();
    let required = limit_samples(((angle.abs() / step).ceil() as usize).max(2), MAX_POINTS - 1, quality)?;
    let smooth = (angle.abs() / (TAU / 180.0)).ceil() as usize;
    Ok(required.max(smooth).min(MAX_POINTS - 1))
}

fn limit_samples(required: usize, budget: usize, quality: f64) -> Result<usize, String> {
    if quality > 1. && required > budget {
        return Err("The projected ruler needs too many curve samples; reduce its size or magnification".into());
    }
    Ok(required.min(budget))
}

fn sample(n: usize, cyclic: bool, f: impl Fn(f64) -> Pt) -> Vec<Pt> {
    (0..n + usize::from(!cyclic)).map(|i| f(i as f64 / n as f64)).collect()
}

fn rounded(src: &Outline, r: f64, quality: f64) -> Result<Outline, String> {
    let n = src.points.len();
    let per_vertex = MAX_POINTS / n;
    let mut out = Outline { points: Vec::new(), closed: src.closed };
    for (i, &b) in src.points.iter().enumerate() {
        if !src.closed && (i == 0 || i + 1 == n) {
            out.points.push(b);
            continue;
        }
        let u = sub(b, src.points[(i + n - 1) % n]);
        let v = sub(src.points[(i + 1) % n], b);
        let angle = cross(u, v).atan2(dot(u, v));
        let slope = (angle.abs() * 0.5).tan();
        if !(EPS..=1.0 / EPS).contains(&slope) {
            out.points.push(b);
            continue;
        }
        // Equal trim on both sides makes the fillet tangent to both edges. Keep at
        // least half of each segment for its other corner, including on short teeth.
        let trim = (r * slope).min(0.5 * len(u).min(len(v)));
        let start = sub(b, scale(unit(u), trim));
        let offset = scale(normal(unit(u)), angle.signum() * trim / slope);
        let center = add(start, offset);
        let radius = trim / slope;
        let steps = curve_steps(radius, angle, quality)?.min(per_vertex - 1);
        if quality > 1. && (steps == 0 || radius * (1. - (angle / (2. * steps as f64)).cos()) * quality > 0.1 + EPS) {
            return Err("The projected ruler needs too many curve samples; reduce its size or magnification".into());
        }
        out.points.extend(sample(steps, false, |t| sub(center, rotate(offset, angle * t))));
    }
    out.clean();
    Ok(out)
}

impl Modifier {
    fn apply(&self, out: &mut Outline, quality: f64) -> Result<(), String> {
        // Sparse polygons need interior vertices: a twist on a line with only two
        // points would otherwise just rotate its endpoints. Preserve every corner.
        let samples = match self.kind {
            ModifierKind::Wave => (self.frequency * 48.0).ceil() as usize,
            ModifierKind::Twist => 128 + (self.amount.abs() * 0.5).ceil() as usize,
            ModifierKind::Taper => 128,
        };
        let mut lengths = Vec::with_capacity(out.points.len() + 1);
        lengths.push(0.0);
        let mut perimeter = 0.0;
        for i in 0..out.edges() {
            let (a, b) = out.edge(i);
            perimeter += len(sub(b, a));
            lengths.push(perimeter);
        }
        let radius = out.points.iter().copied().map(len).fold(EPS, f64::max);
        let extent = out.points.iter().map(|p| p[0].abs()).fold(EPS, f64::max);
        let step = limit_samples((samples as f64 * quality.sqrt()).ceil() as usize, MAX_POINTS.saturating_sub(out.points.len()), quality)?;
        let mut result = Vec::with_capacity(out.points.len() + step);
        for i in 0..out.edges() {
            let (a, b) = out.edge(i);
            let v = sub(b, a);
            let d = lengths[i + 1] - lengths[i];
            let parts = 1 + (step as f64 * d / perimeter).floor() as usize;
            for j in 0..parts {
                let s = j as f64 / parts as f64;
                let p = add(a, scale(v, s));
                let n = if j == 0 { out.vertex_normal(i) } else { normal(unit(v)) };
                let u = (lengths[i] + s * d) / perimeter;
                result.push(self.map(p, n, u, radius, extent));
            }
        }
        if !out.closed {
            let i = out.points.len() - 1;
            result.push(self.map(out.points[i], out.vertex_normal(i), 1.0, radius, extent));
        }
        out.points = result;
        Ok(())
    }

    fn map(&self, p: Pt, n: Pt, u: f64, radius: f64, extent: f64) -> Pt {
        match self.kind {
            ModifierKind::Twist => rotate(p, self.amount.to_radians() * len(p) / radius),
            ModifierKind::Taper => [p[0], p[1] * (1.0 + self.amount * p[0] / extent)],
            ModifierKind::Wave => add(p, scale(n, self.amount * (u * TAU * self.frequency + self.phase.to_radians()).sin())),
        }
    }
}

impl Outline {
    pub(super) fn vertex_normal(&self, i: usize) -> Pt {
        let n = self.points.len();
        let prev = sub(self.points[i], self.points[(i + n - 1) % n]);
        let next = sub(self.points[(i + 1) % n], self.points[i]);
        let tangent = if !self.closed && i == 0 {
            next
        } else if !self.closed && i + 1 == n {
            prev
        } else {
            add(unit(prev), unit(next))
        };
        normal(unit(tangent))
    }
}
