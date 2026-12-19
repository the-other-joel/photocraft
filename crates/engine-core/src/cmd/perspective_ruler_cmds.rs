//! Persistent perspective setups and planes. Every edit is one document history
//! step; cameras are shared by reference rather than copied into drawing rulers.
use crate::{EngineError, Result, Session, commands::CommandSpec, vector_cmds::has_doc};
use photocraft_doc::{
    Document,
    perspective::{PerspectiveSetup, PerspectiveState, WorkingPlane},
};
use photocraft_geom::{
    Affine,
    perspective::{Camera, PlaneKind, PlanePose, Preset},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

fn err(message: impl Into<String>) -> EngineError {
    EngineError::Other(message.into())
}

fn doc(session: &Session) -> Result<&Document> {
    Ok(&session.active().ok_or(EngineError::NoDocument)?.doc)
}

fn id(params: &Value) -> Result<u64> {
    params["id"].as_u64().filter(|id| *id > 0).ok_or_else(|| err("Specify a perspective setup or working plane identity"))
}

fn merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(base), Value::Object(patch)) => {
            for (key, value) in patch {
                merge(base.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (base, patch) => *base = patch.clone(),
    }
}

fn patched<T: Serialize + DeserializeOwned>(base: T, patch: Option<&Value>) -> Result<T> {
    let Some(patch) = patch else { return Ok(base) };
    if !patch.is_object() {
        return Err(err("Provide perspective settings as an object"));
    }
    let mut value = serde_json::to_value(base).map_err(|error| err(error.to_string()))?;
    merge(&mut value, patch);
    serde_json::from_value(value).map_err(|error| err(error.to_string()))
}

fn store(session: &mut Session, label: &str, state: PerspectiveState, mut answer: Value) -> Result<Value> {
    let current = doc(session)?;
    state.check(&current.drawing_rulers).map_err(err)?;
    let changed = state != current.perspectives;
    answer["changed"] = json!(changed);
    if changed {
        session.edit(label, |doc, _| {
            doc.perspectives = state;
            Ok(())
        })?;
    }
    Ok(answer)
}

fn unique_name(prefix: &str, names: impl Iterator<Item = String>) -> String {
    let names: std::collections::HashSet<_> = names.collect();
    let mut index = 1;
    loop {
        let name = format!("{prefix} {index}");
        if !names.contains(&name) {
            return name;
        }
        index += 1;
    }
}

fn list(session: &mut Session, _: &Value) -> Result<Value> {
    serde_json::to_value(&doc(session)?.perspectives).map_err(|error| err(error.to_string()))
}

fn preset(params: &Value) -> Result<Option<Preset>> {
    params
        .get("preset")
        .map(|value| value.as_str().and_then(Preset::from_id).ok_or_else(|| err("Choose one-point, two-point or three-point perspective")))
        .transpose()
}

fn default_plane(kind: PlaneKind, size: f64) -> PlanePose {
    let mut pose = PlanePose::preset(kind);
    // A plane through the camera becomes a line. Start useful floor and side
    // surfaces away from it, including with the one-point camera preset.
    match kind {
        PlaneKind::Ground => pose.origin[1] = 0.25 * size,
        PlaneKind::Side => pose.origin[0] = -0.25 * size,
        PlaneKind::Front => {}
    }
    pose
}

fn set(session: &mut Session, params: &Value) -> Result<Value> {
    let doc = doc(session)?;
    let mut state = doc.perspectives.clone();
    let old = params.get("id").map(|_| id(params)).transpose()?;
    let preset = preset(params)?;
    let size = f64::from(doc.size.width.max(doc.size.height)).max(100.);
    let mut value = if let Some(old) = old {
        state.setup(old).cloned().ok_or_else(|| err("The perspective setup no longer exists"))?
    } else {
        PerspectiveSetup {
            id: state.next_id().map_err(err)?,
            name: unique_name("Perspective", state.setups.iter().map(|s| s.name.clone())),
            camera: Camera::preset(preset.unwrap_or_default(), [f64::from(doc.size.width) / 2., f64::from(doc.size.height) / 2.], size),
            visible: true,
            canvas: Affine::IDENTITY,
        }
    };
    let identity = value.id;
    if let Some(preset) = preset {
        let roll = value.camera.roll;
        value.camera.apply_preset(preset);
        value.camera.roll = roll;
    }
    value = patched(value, params.get("value"))?;
    if value.id != identity {
        return Err(err("A perspective setup's identity cannot be changed"));
    }
    if let Some(old) = old {
        let item = state.setups.iter_mut().find(|s| s.id == old).ok_or_else(|| err("The perspective setup no longer exists"))?;
        *item = value;
    } else {
        state.setups.push(value);
        state.active_setup = Some(identity);
        state.active_plane = None;
        for kind in PlaneKind::ALL {
            let plane_id = state.next_id().map_err(err)?;
            state.planes.push(WorkingPlane { id: plane_id, name: kind.label().into(), setup: identity, pose: default_plane(kind, size) });
            if kind == PlaneKind::Front {
                state.active_plane = Some(plane_id);
            }
        }
    }
    let answer = json!({"id":identity,"plane":state.active_plane});
    store(session, if old.is_some() { "Edit Perspective Setup" } else { "Add Perspective Setup" }, state, answer)
}

fn plane_set(session: &mut Session, params: &Value) -> Result<Value> {
    let doc = doc(session)?;
    let mut state = doc.perspectives.clone();
    let old = params.get("id").map(|_| id(params)).transpose()?;
    let kind = params
        .get("kind")
        .map(|value| value.as_str().and_then(PlaneKind::from_id).ok_or_else(|| err("Choose a front, ground or side working plane")))
        .transpose()?;
    let mut value = if let Some(old) = old {
        state.plane(old).cloned().ok_or_else(|| err("The working plane no longer exists"))?
    } else {
        let setup = params
            .get("setup")
            .map(|v| v.as_u64().ok_or_else(|| err("Specify a perspective setup identity")))
            .transpose()?
            .or(state.active_setup)
            .ok_or_else(|| err("Choose a perspective setup for this working plane"))?;
        if state.setup(setup).is_none() {
            return Err(err("The perspective setup no longer exists"));
        }
        let kind = kind.unwrap_or_default();
        WorkingPlane {
            id: state.next_id().map_err(err)?,
            name: unique_name(kind.label(), state.planes.iter().filter(|p| p.setup == setup).map(|p| p.name.clone())),
            setup,
            pose: default_plane(kind, f64::from(doc.size.width.max(doc.size.height)).max(100.)),
        }
    };
    let identity = value.id;
    if let Some(kind) = kind {
        value.pose.rotation = PlanePose::preset(kind).rotation;
    }
    value = patched(value, params.get("value"))?;
    if value.id != identity {
        return Err(err("A working plane's identity cannot be changed"));
    }
    if let Some(old) = old {
        let item = state.planes.iter_mut().find(|p| p.id == old).ok_or_else(|| err("The working plane no longer exists"))?;
        *item = value;
    } else {
        state.active_setup = Some(value.setup);
        state.active_plane = Some(value.id);
        state.planes.push(value);
    }
    store(session, if old.is_some() { "Edit Working Plane" } else { "Add Working Plane" }, state, json!({"id":identity}))
}

fn settings(session: &mut Session, params: &Value) -> Result<Value> {
    let value = params["value"].as_object().ok_or_else(|| err("Provide perspective settings as an object"))?;
    for key in value.keys() {
        if !matches!(key.as_str(), "activeSetup" | "activePlane" | "autoAttach" | "drawAxes" | "axis" | "allGrids" | "strength") {
            return Err(err(format!("Unknown perspective setting: {key}")));
        }
    }
    let mut state: PerspectiveState = patched(doc(session)?.perspectives.clone(), Some(&params["value"]))?;
    if value.contains_key("activeSetup") && !value.contains_key("activePlane") {
        state.active_plane = state.planes.iter().find(|p| Some(p.setup) == state.active_setup).map(|p| p.id);
    } else if value.contains_key("activePlane")
        && !value.contains_key("activeSetup")
        && let Some(plane) = state.active_plane
    {
        state.active_setup = Some(state.plane(plane).ok_or_else(|| err("The working plane no longer exists"))?.setup);
    }
    if (state.active_setup.is_none() || state.active_plane.is_none()) && !value.contains_key("drawAxes") {
        state.draw_axes = false;
    }
    store(session, "Edit Perspective Drawing", state, json!({}))
}

fn remove(session: &mut Session, params: &Value) -> Result<Value> {
    let identity = id(params)?;
    let doc = doc(session)?;
    let mut state = doc.perspectives.clone();
    if state.setup(identity).is_none() {
        return Err(err("The perspective setup no longer exists"));
    }
    if doc.drawing_rulers.iter().filter_map(|r| r.perspective.as_ref()).any(|link| state.plane(link.plane).is_some_and(|p| p.setup == identity)) {
        return Err(err("Detach the linked drawing rulers before removing this perspective setup"));
    }
    state.setups.retain(|s| s.id != identity);
    state.planes.retain(|p| p.setup != identity);
    if state.active_setup == Some(identity) {
        state.active_setup = state.setups.first().map(|s| s.id);
        state.active_plane = state.planes.iter().find(|p| Some(p.setup) == state.active_setup).map(|p| p.id);
        if state.active_setup.is_none() || state.active_plane.is_none() {
            state.draw_axes = false;
        }
    }
    store(session, "Remove Perspective Setup", state, json!({"removed":identity}))
}

fn plane_remove(session: &mut Session, params: &Value) -> Result<Value> {
    let identity = id(params)?;
    let doc = doc(session)?;
    let mut state = doc.perspectives.clone();
    if state.plane(identity).is_none() {
        return Err(err("The working plane no longer exists"));
    }
    if doc.drawing_rulers.iter().any(|r| r.perspective.as_ref().is_some_and(|link| link.plane == identity)) {
        return Err(err("Detach the linked drawing rulers before removing this working plane"));
    }
    state.planes.retain(|p| p.id != identity);
    if state.active_plane == Some(identity) {
        state.active_plane = state.planes.iter().find(|p| Some(p.setup) == state.active_setup).map(|p| p.id);
        if state.active_plane.is_none() {
            state.draw_axes = false;
        }
    }
    store(session, "Remove Working Plane", state, json!({"removed":identity}))
}

fn attach(session: &mut Session, params: &Value, detach: bool) -> Result<Value> {
    let name = params["name"].as_str().ok_or_else(|| err("Specify a drawing ruler name"))?;
    let doc = doc(session)?;
    let original = doc.drawing_rulers.iter().find(|r| r.name == name).ok_or_else(|| err("The drawing ruler no longer exists"))?;
    if original.locked {
        return Err(err("Unlock the drawing ruler before changing its working plane"));
    }
    let mut candidate = original.clone();
    if detach {
        candidate.detach(&doc.perspectives).map_err(err)?;
    } else {
        let plane = params
            .get("plane")
            .map(|v| v.as_u64().ok_or_else(|| err("Specify a working plane identity")))
            .transpose()?
            .or(doc.perspectives.active_plane)
            .ok_or_else(|| err("Choose a working plane for this drawing ruler"))?;
        if original.perspective.as_ref().is_some_and(|binding| binding.plane == plane) {
            return Ok(json!({"name":name,"plane":plane,"changed":false}));
        }
        candidate.attach(&doc.perspectives, plane).map_err(err)?;
    }
    candidate.check().map_err(err)?;
    let changed = candidate != *original;
    let answer = json!({"name":name,"plane":candidate.perspective.as_ref().map(|b| b.plane),"changed":changed});
    if changed {
        session.edit(if detach { "Detach Perspective Ruler" } else { "Attach Perspective Ruler" }, |doc, _| {
            let ruler = doc.drawing_rulers.iter_mut().find(|r| r.name == name).ok_or_else(|| err("The drawing ruler no longer exists"))?;
            *ruler = candidate;
            Ok(())
        })?;
    }
    Ok(answer)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "perspective.list",
            label: "List Perspective Setups",
            menu: &[],
            shortcut: None,
            params: "{} → {setups,planes,activeSetup,activePlane,autoAttach,drawAxes,axis,allGrids,strength}",
            enabled: has_doc,
            run: list,
            journal: false,
        },
        cmd!(
            "perspective.set",
            "Set Perspective Setup",
            [],
            None,
            r#"{"id":existingId?,"preset":"onePoint|twoPoint|threePoint"?,"value":{"name":str,"camera":{"center":[x,y],"focal":number,"distance":number,"yaw":degrees,"pitch":degrees,"roll":degrees},"visible":bool}?} Omit id to create a setup and three working planes. Patches preserve omitted fields."#,
            has_doc,
            set
        ),
        cmd!("perspective.remove", "Remove Perspective Setup", [], None, r#"{"id":setupId} Detach linked drawing rulers first."#, has_doc, remove),
        cmd!(
            "perspective.plane.set",
            "Set Working Plane",
            [],
            None,
            r#"{"id":existingId?,"setup":setupId?,"kind":"front|ground|side"?,"value":{"name":str,"pose":{"origin":[x,y,z],"rotation":[xDegrees,yDegrees,zDegrees]}}?} Omit id to create a working plane. Patches preserve omitted fields."#,
            has_doc,
            plane_set
        ),
        cmd!("perspective.plane.remove", "Remove Working Plane", [], None, r#"{"id":planeId} Detach linked drawing rulers first."#, has_doc, plane_remove),
        cmd!(
            "perspective.attach",
            "Attach Perspective Ruler",
            [],
            None,
            r#"{"name":rulerName,"plane":planeId?} Keep the parametric recipe and approximate apparent size on the chosen working plane."#,
            has_doc,
            |s, p| attach(s, p, false)
        ),
        cmd!(
            "perspective.detach",
            "Detach Perspective Ruler",
            [],
            None,
            r#"{"name":rulerName} Return to an ordinary parametric ruler, keeping its recipe, centre and approximate apparent size."#,
            has_doc,
            |s, p| attach(s, p, true)
        ),
        cmd!(
            "perspective.settings",
            "Set Perspective Drawing",
            [],
            None,
            r#"{"value":{"activeSetup":setupId|null,"activePlane":planeId|null,"autoAttach":bool,"drawAxes":bool,"axis":"auto|x|y|z","allGrids":bool,"strength":0..1}}"#,
            has_doc,
            settings
        ),
    ]
}
