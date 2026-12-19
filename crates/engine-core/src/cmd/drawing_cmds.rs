//! Editable drawing guides. Presets are copied on creation. A stroke chooses
//! one eligible outline at pen-down, then reuses that track through release.
use crate::{DocState, EngineError, Result, Session, commands::CommandSpec, symmetry_cmds as symmetry, vector_cmds};
use photocraft_doc::{
    Document, LayerId, NamedPath, Path, PathSymmetry, Subpath,
    drawing::{self, DrawingRuler},
};
use photocraft_geom::{
    Affine, Point,
    drawing::{Geometry, Outline, Shape, Track},
    symmetry::same_transform,
};
use serde_json::{Value, json};

mod projection;
pub use projection::{guides, guides_with, perspective_axes, reflected, start, start_for_layer, start_with_ruler, stroke_for_layer};

fn err(msg: impl Into<String>) -> EngineError {
    EngineError::Other(msg.into())
}

fn doc(s: &Session) -> Result<&Document> {
    Ok(&s.active().ok_or(EngineError::NoDocument)?.doc)
}

fn name(p: &Value) -> Result<&str> {
    p["name"].as_str().ok_or_else(|| err("Specify a drawing ruler name"))
}

fn find<'a>(doc: &'a Document, name: &str) -> Result<&'a DrawingRuler> {
    doc.drawing_rulers.iter().find(|r| r.name == name).ok_or_else(|| err(format!("No drawing ruler named {name}")))
}

fn list(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({"rulers":doc(s)?.drawing_rulers,"shapes":Shape::ALL}))
}

fn store(s: &mut Session, old: Option<&str>, mut r: DrawingRuler) -> Result<Value> {
    let d = doc(s)?;
    if let Some(owner) = r.owner
        && d.layer(owner).is_none()
    {
        return Err(EngineError::NoLayer(owner));
    }
    if old.is_none()
        && r.perspective.is_none()
        && d.perspectives.auto_attach
        && let Some(plane) = d.perspectives.active_plane
    {
        r.attach_new(&d.perspectives, plane).map_err(err)?;
    }
    r.check().map_err(err)?;
    r.projected_outline(&d.perspectives).map_err(err)?;
    if old != Some(&r.name) && d.drawing_rulers.iter().any(|other| other.name == r.name) {
        return Err(err("Choose a unique drawing ruler name"));
    }
    if let Some(old) = old {
        let prev = find(d, old)?;
        if prev == &r {
            return Ok(json!({"name":r.name,"changed":false}));
        }
        if prev.locked {
            let mut editable = prev.clone();
            editable.locked = r.locked;
            editable.visible = r.visible;
            editable.enabled = r.enabled;
            if editable != r {
                return Err(err("Unlock the drawing ruler before editing it"));
            }
        }
    } else if d.drawing_rulers.len() >= drawing::MAX_RULERS {
        return Err(err("Too many drawing rulers in this document"));
    }
    let answer = json!({"name":r.name,"changed":true});
    s.edit(if old.is_some() { "Edit Drawing Ruler" } else { "Add Drawing Ruler" }, |d, _| {
        if let Some(old) = old {
            let item = d.drawing_rulers.iter_mut().find(|o| o.name == old).ok_or_else(|| err("The drawing ruler no longer exists"))?;
            *item = r;
        } else {
            d.drawing_rulers.push(r)
        }
        Ok(())
    })?;
    Ok(answer)
}

/// A Type edit keeps the guide in its frame. Seed parameters the old shape
/// didn't use from the new shape, so an arc becomes a five-point star and
/// a gear loses the flat tops of its teeth when switched to a star.
fn change_shape(g: &mut Geometry, shape: Shape) {
    use Shape::{Arc, Circle, Ellipse, Flower, Gear, Line, Polygon, Rectangle, RoundedRectangle, Star, Wave};

    let previous = g.shape;
    let from_path = !g.custom.is_empty();
    let base = Geometry::preset(shape, g.center, g.width);
    g.custom.clear();
    g.shape = shape;
    g.closed = base.closed;
    if shape == Circle {
        g.height = g.width;
    } else if !from_path && matches!(previous, Line | Wave | Circle) {
        // Length and diameter don't encode a separate height.
        g.height = base.height;
    }
    if matches!(shape, Arc | Circle | Ellipse) {
        g.start = base.start;
        g.sweep = base.sweep;
    }
    if matches!(shape, Polygon | Star | Gear | Flower) && !matches!(previous, Polygon | Star | Gear | Flower) {
        g.count = base.count;
    }
    if matches!(shape, Star | Gear | Flower) && !matches!(previous, Star | Gear | Flower) {
        g.inner = base.inner;
    }
    if matches!(shape, Star | Gear) {
        g.tip = base.tip;
        g.root = base.root;
    }
    if shape == Rectangle || (shape == RoundedRectangle && g.corner == 0.) {
        g.corner = base.corner;
    }
}

// Start with the chosen preset, then overlay only the provided parameters.
// A saved full recipe always wins over defaults, even after a preset changes.
fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let fields = p["value"].as_object().ok_or_else(|| err("Provide a drawing ruler value"))?;
    let old = p.get("name").map(|_| name(p)).transpose()?;
    let d = doc(s)?;
    let mut base = if let Some(old) = old {
        find(d, old)?.clone()
    } else {
        let size = d.size;
        let center = [f64::from(size.width) / 2., f64::from(size.height) / 2.];
        let shape = fields.get("geometry").and_then(|v| v.get("shape")).and_then(Value::as_str).and_then(Shape::from_id).unwrap_or(Shape::Line);
        DrawingRuler { geometry: Geometry::preset(shape, center, 0.6 * f64::from(size.width.min(size.height)).max(1.)), ..Default::default() }
    };
    if let Some(v) = fields.get("geometry")
        && let Some(id) = v.get("shape").and_then(Value::as_str)
        && id != base.geometry.shape.id()
    {
        let shape = Shape::from_id(id).ok_or_else(|| err("Unknown drawing ruler shape"))?;
        change_shape(&mut base.geometry, shape);
        base.source = None;
    }
    if fields.get("geometry").is_some_and(|v| v.get("custom").is_some()) && !fields.contains_key("source") {
        base.source = None;
    }
    let mut value = json!(base);
    for (k, v) in fields {
        if matches!(k.as_str(), "geometry" | "constraint")
            && let Some(settings) = v.as_object()
        {
            for (key, entry) in settings {
                if value[k].get(key).is_none() {
                    return Err(err(format!("Unknown {k} property {key}")));
                }
                value[k][key] = entry.clone();
            }
        } else {
            value[k] = v.clone()
        }
    }
    let ruler = serde_json::from_value(value).map_err(|e| err(e.to_string()))?;
    store(s, old, ruler)
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let key = name(p)?;
    if find(doc(s)?, key)?.locked {
        return Err(err("Unlock the drawing ruler before removing it"));
    }
    s.edit("Remove Drawing Ruler", |d, _| {
        d.drawing_rulers.retain(|r| r.name != key);
        Ok(())
    })?;
    Ok(json!({"removed":key}))
}

fn capture(mut sub: Subpath) -> Result<(Geometry, Subpath)> {
    if !(2..=4096).contains(&sub.knots.len()) {
        return Err(err("Choose a path with 2 to 4096 control points"));
    }
    let path = Path::new(vec![sub.clone()]);
    photocraft_vector::flatten::validate_path(&path).map_err(err)?;
    let (x0, y0, x1, y1) = path.control_bounds().ok_or_else(|| err("Empty path"))?;
    let (w, h) = ((x1 - x0).max(0.01), (y1 - y0).max(0.01));
    let center = [(x0 + x1) / 2., (y0 + y1) / 2.];
    let mut g = Geometry::preset(Shape::Line, center, w);
    g.height = h;
    g.closed = sub.closed;
    // Preserve the real cubic handles for later editing. Sample only the brush guide.
    let mut tolerance = 0.1;
    loop {
        let poly = photocraft_vector::flatten::flatten_subpath(&sub, tolerance);
        if poly.pts.len() <= photocraft_geom::drawing::MAX_CUSTOM_POINTS {
            g.custom = poly.pts.iter().map(|(x, y)| [(x - center[0]) / w, (y - center[1]) / h]).collect();
            break;
        }
        if tolerance >= 1.6 {
            return Err(err("Simplify this curve before making a ruler"));
        }
        tolerance *= 2.;
    }
    let local = Affine { m: [1. / w, 0., 0., 1. / h, -center[0] / w, -center[1] / h] };
    for knot in &mut sub.knots {
        *knot = knot.transform(&local)
    }
    Ok((g, sub))
}

fn from_path(s: &mut Session, p: &Value) -> Result<Value> {
    let key = p.get("replace").map(|v| v.as_str().ok_or_else(|| err("Specify the ruler to update"))).transpose()?;
    let mut r = if let Some(old) = key { find(doc(s)?, old)?.clone() } else { DrawingRuler::default() };
    if key.is_none() || p.get("name").is_some() {
        r.name = name(p)?.to_owned()
    }
    if let Some(owner) = p.get("owner") {
        r.owner = serde_json::from_value(owner.clone()).map_err(|e| err(e.to_string()))?
    }
    let source = p.get("path").map(|v| v.as_str().ok_or_else(|| err("Specify a source path name"))).transpose()?.unwrap_or("work");
    let path = symmetry::source_path(s, source, None)?;
    let index = match p.get("subpath") {
        None if path.subpaths.len() == 1 => 0,
        Some(n) => n.as_u64().and_then(|i| usize::try_from(i).ok()).ok_or_else(|| err("Invalid subpath index"))?,
        _ => return Err(err("Choose one contour or specify its subpath index")),
    };
    let source = path.subpaths.get(index).ok_or_else(|| err("No such contour"))?;
    let source = if let Some(projection) = r.projection(&doc(s)?.perspectives).map_err(err)? {
        // Editable canvas paths are already projected. A projective inverse
        // does not preserve polynomial cubic handles, so sample the edited
        // path before returning it to the ruler's source plane.
        let poly = photocraft_vector::flatten::flatten_subpath(source, 0.05);
        let points = poly
            .pts
            .iter()
            .map(|&(x, y)| projection.unproject([x, y]).map(|p| (p[0], p[1])).ok_or_else(|| err("The edited path leaves the visible working plane")))
            .collect::<Result<Vec<_>>>()?;
        if source.closed { Subpath::polygon(&points) } else { Subpath::polyline(&points) }
    } else {
        source.clone()
    };
    let (geometry, source) = capture(source)?;
    r.geometry = geometry;
    r.preset = None;
    r.source = Some(source);
    r.basis = [1., 0., 0., 1.];
    r.visible = true;
    r.enabled = true;
    store(s, key, r)
}

fn to_curve(d: &Document, r: &DrawingRuler) -> Result<Path> {
    let sub = if let Some(sub) = r.editable_curve().filter(|_| r.perspective.is_none()) {
        sub
    } else {
        let out = r.projected_outline(&d.perspectives).map_err(err)?;
        let points: Vec<_> = out.points.iter().map(|p| (p[0], p[1])).collect();
        if out.closed { Subpath::polygon(&points) } else { Subpath::polyline(&points) }
    };
    let path = Path::new(vec![sub]);
    photocraft_vector::flatten::validate_path(&path).map_err(err)?;
    Ok(path)
}

fn selection(s: &mut Session, p: &Value) -> Result<Value> {
    let d = doc(s)?;
    let path = to_curve(d, find(d, name(p)?)?)?;
    if !path.subpaths.iter().all(|sub| sub.closed) {
        return Err(err("Close the drawing ruler before making a selection"));
    }
    vector_cmds::select_outline(s, p, path)
}

fn export(s: &mut Session, p: &Value, mirror: bool) -> Result<Value> {
    let key = name(p)?;
    let d = doc(s)?;
    let r = find(d, key)?;
    let path = to_curve(d, r)?;
    let hide = mirror || p["hide"].as_bool().unwrap_or(false);
    let target = if let Some(v) = p.get("target") {
        v.as_str().ok_or_else(|| err("Specify a path name"))?.to_string()
    } else {
        let mut i = 1;
        let mut candidate = format!("{key} outline");
        while d.paths.iter().any(|p| p.name == candidate) {
            i += 1;
            candidate = format!("{key} outline {i}")
        }
        candidate
    };
    let work = vector_cmds::is_work(Some(&target));
    if target.trim().is_empty() || target.len() > 512 || target == "layer" || target.chars().any(char::is_control) || work && mirror {
        return Err(err("Choose a new saved path name"));
    }
    if work && d.work_path.is_some() && p["overwrite"] != true {
        return Err(err("Save the current work path first"));
    }
    if !work && d.paths.iter().any(|p| p.name == target) {
        return Err(err("That path name is already in use"));
    }
    let axis = mirror.then(|| symmetry::SymmetryAxis::from_path(target.clone(), &path)).transpose()?;
    let result = json!({"path":target});
    let change = |d: &mut Document| {
        if hide && let Some(r) = d.drawing_rulers.iter_mut().find(|r| r.name == key) {
            r.enabled = false;
            r.visible = false
        }
        if mirror {
            symmetry::deactivate(d)
        }
        if work {
            d.work_path = Some(path);
        } else {
            d.paths.push(NamedPath {
                name: target.clone(),
                path,
                symmetry: mirror.then_some(PathSymmetry { stored_count: None, preset: None, active: true, ruler: None }),
                psd_raw: None,
            });
        }
        Ok(())
    };
    if let Some(axis) = axis {
        let after = symmetry::PaintingSymmetry::Path(axis);
        let before = s.active().and_then(|st| st.symmetry.clone());
        symmetry::symmetry_step(s, "Drawing Ruler to Symmetry", before, Some(after), change)?;
    } else {
        s.edit("Drawing Ruler to Path", |doc, _| change(doc))?
    }
    Ok(result)
}

pub fn specs() -> Vec<CommandSpec> {
    use vector_cmds::has_doc;
    vec![
        CommandSpec {
            id: "ruler.list",
            label: "List Drawing Rulers",
            menu: &[],
            shortcut: None,
            params: "{} → {rulers,shapes}",
            enabled: has_doc,
            run: list,
            journal: false,
        },
        cmd!(
            "ruler.set",
            "Set Drawing Ruler",
            [],
            None,
            r#"{"name":existingName?,"value":{"name":str,"owner":layerId|null,"geometry":{"shape":"line|arc|circle|ellipse|rectangle|roundedRectangle|polygon|star|gear|spiral|wave|flower","center":[x,y],"width":px,"height":px,"modifiers":[{"kind":"wave|twist|taper","amount":number,"enabled":bool}]},"constraint":{"mode":"along|perpendicular|radial","parallel":bool,"proportional":bool,"distance":px,"strength":0..1,"bend":degrees,"extend":bool}}} Omit outer name to add. See ruler.list for all editable fields."#,
            has_doc,
            set
        ),
        cmd!("ruler.remove", "Remove Drawing Ruler", [], None, r#"{"name":str}"#, has_doc, remove),
        cmd!(
            "ruler.fromPath",
            "Make Drawing Ruler from Path",
            [],
            None,
            r#"{"name":str,"path":"work|layer"|savedPath,"subpath":index?,"owner":layerId|null,"replace":existingName?}"#,
            has_doc,
            from_path
        ),
        cmd!(
            "ruler.toPath",
            "Drawing Ruler to Path",
            [],
            None,
            r#"{"name":str,"target":newPathName|"work"?,"hide":bool=false,"overwrite":bool=false}"#,
            has_doc,
            |s, p| export(s, p, false)
        ),
        cmd!(
            "ruler.toSelection",
            "Drawing Ruler to Selection",
            [],
            None,
            r#"{"name":str,"mode":"replace|add|subtract|intersect","feather":px,"antiAlias":bool}"#,
            has_doc,
            selection
        ),
        cmd!(
            "ruler.toSymmetry",
            "Drawing Ruler to Symmetry",
            [],
            None,
            r#"{"name":str,"target":newPathName?} Save the outline as the active symmetry path and disable the original drawing guide."#,
            has_doc,
            |s, p| export(s, p, true)
        ),
    ]
}
