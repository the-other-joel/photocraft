//! Compare the current ruler with its own recipe, never the last item in the Add menu.
use super::*;

fn original(r: &DrawingRuler) -> Option<PresetOrigin> {
    if let Some(origin) = &r.preset {
        return Some(origin.clone());
    }
    // Documents from before preset tracking still have their geometry and constraints.
    if !r.geometry.custom.is_empty() {
        return None;
    }
    let c = &r.constraint;
    let recipe = match r.geometry.shape {
        Shape::Line if c.parallel && c.extend => Pick::Parallel,
        Shape::Circle if c.mode == Mode::Radial && c.bend != 0. => Pick::Curves,
        Shape::Circle if c.mode == Mode::Radial => Pick::Rays,
        Shape::Circle if c.parallel && c.proportional => Pick::Concentric,
        shape => Pick::Shape(shape),
    };
    Some(PresetOrigin { recipe, size: extent(&r.geometry) })
}

impl Library {
    fn baseline(&self, r: &DrawingRuler, origin: &PresetOrigin) -> DrawingRuler {
        let mut base = r.clone();
        self.instantiate(&origin.recipe, &mut base, r.geometry.center, origin.size);
        if !self.get(&origin.recipe).is_some_and(|s| s.options.size) {
            base.geometry.width = r.geometry.width;
            base.geometry.height = r.geometry.height;
        }
        // A translated pivot can differ by a rounding error after a save or move.
        if let (Some(a), Some(b)) = (base.pivot, r.pivot)
            && (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-8
        {
            base.pivot = r.pivot;
        }
        base.preset.clone_from(&r.preset);
        base
    }

    pub(in super::super) fn current(&self, r: &DrawingRuler) -> (Option<Pick>, String) {
        let Some(origin) = original(r) else { return (None, tl!("Custom path").into()) };
        let pick = &origin.recipe;
        if !self.available(pick) {
            return (None, crate::i18n::fmt(tl!("{preset} (unavailable)"), &[("preset", pick.label())]));
        }
        if self.baseline(r, &origin) != *r {
            return (None, crate::i18n::fmt(tl!("{preset} (modified)"), &[("preset", pick.label())]));
        }
        (Some(origin.recipe), String::new())
    }

    /// Only ask about changes the incoming recipe would replace. A preset that
    /// excludes stroke settings, for example, keeps an edited brush constraint.
    pub(in super::super) fn loses_edits(&self, r: &DrawingRuler, next: &DrawingRuler) -> bool {
        let Some(origin) = original(r).filter(|o| self.available(&o.recipe)) else { return true };
        let mut base = self.baseline(r, &origin);
        // An excluded setting belongs to the artist. It doesn't change the
        // preset label, but replacing a non-default value still needs consent.
        let included = self.get(&origin.recipe).map_or(Options { pins: false, ..Options::default() }, |s| s.options);
        if !included.stroke {
            base.constraint = Constraint::default();
            base.pivot = None;
        }
        if !included.appearance {
            let default = DrawingRuler::default();
            base.color = default.color;
            base.opacity = default.opacity;
        }
        if !included.pins {
            base.pins.clear();
        }
        let mut before = base.geometry;
        let mut after = next.geometry.clone();
        let g = &r.geometry;
        if (before.center != g.center && after.center != g.center)
            || (before.rotation != g.rotation && after.rotation != g.rotation)
            || (before.width != g.width && after.width != g.width)
            || (before.height != g.height && after.height != g.height)
        {
            return true;
        }
        for other in [&mut before, &mut after] {
            other.center = g.center;
            other.rotation = g.rotation;
            other.width = g.width;
            other.height = g.height;
        }
        let stroke_changed = base.constraint != r.constraint || base.pivot != r.pivot;
        (before != *g && after != *g)
            || (base.source != r.source && next.source != r.source)
            || (stroke_changed && (next.constraint != r.constraint || next.pivot != r.pivot))
            || (base.pins != r.pins && next.pins != r.pins)
            || (base.color != r.color && next.color != r.color)
            || (base.opacity != r.opacity && next.opacity != r.opacity)
    }
}
