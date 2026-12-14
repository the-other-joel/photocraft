use super::*;
use photocraft_geom::drawing::Modifier;

fn star() -> DrawingRuler {
    let mut r = DrawingRuler {
        geometry: Geometry::preset(Shape::Star, [11., 15.], 24.),
        owner: Some(LayerId(9)),
        enabled: false,
        visible: false,
        locked: true,
        color: [17, 25, 99],
        opacity: 0.3,
        pivot: Some([12., 12.]),
        pins: vec!["skew".into()],
        ..Default::default()
    };
    r.geometry.rotation = 35.;
    r.geometry.modifiers.push(Modifier::new(ModifierKind::Wave));
    r.constraint.parallel = true;
    r
}

#[test]
fn preset_round_trip_copies_modifiers_and_pins_without_an_owner_or_absolute_placement() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    let mut state = super::super::Editor::default();
    state.library.name = "Flower star".into();
    let source = star();
    let initial = read(&app);
    apply(&mut app, &mut state, &initial, Change::Save(Box::new(source.clone()))).unwrap();
    app.run("file.new", json!({"width":100,"height":80})).unwrap();
    let doc = &app.session.active().unwrap().doc;
    let saved = read(&app);
    let instance = saved.make(&state.preset, doc, None);
    assert_eq!(instance.geometry.center, [50., 40.]);
    assert_eq!(instance.geometry.width, 48.);
    assert_eq!(instance.geometry.modifiers[0].amount, 20.);
    assert_eq!(instance.pivot, Some([52., 34.]));
    assert_eq!(instance.geometry.rotation, 0.);
    assert_eq!(instance.color, DrawingRuler::default().color);
    assert!(instance.enabled && instance.visible && !instance.locked && instance.owner.is_none());
    assert_eq!(instance.pins, source.pins);
    assert_eq!(instance.constraint, source.constraint);

    let mut changed = instance.clone();
    changed.geometry.count = 7;
    changed.geometry.modifiers.clear();
    apply(&mut app, &mut state, &saved, Change::Update(Box::new(changed))).unwrap();
    let after = read(&app);
    assert_eq!(after.items[0].ruler.geometry.count, 7);
    assert_eq!(source.geometry.count, 5);
    assert_eq!(instance.geometry.count, 5);
    assert_eq!(instance.geometry.modifiers.len(), 1);
}

#[test]
fn renaming_and_importing_keep_names_unique_and_protect_existing_recipes() {
    let mut state = super::super::Editor::default();
    let mut library = Library::default();
    state.library.name = "Star".into();
    state.library.options = Options { size: true, position: true, rotation: true, appearance: true, ..Default::default() };
    state.preset = update(&mut library, &state, Change::Save(Box::new(star()))).unwrap();
    let saved = &library.items[0];
    assert_eq!(saved.ruler.geometry, star().geometry);
    assert_eq!(saved.ruler.color, star().color);
    state.library.folder = "Illustration".into();
    state.library.favorite = true;
    state.library.name = "Wave".into();
    state.preset = update(&mut library, &state, Change::Rename).unwrap();
    assert_eq!(library.items[0].folder, "Illustration");
    assert!(library.items[0].favorite);
    state.library.transfer = encode(&library.items).unwrap();
    state.preset = update(&mut library, &state, Change::Import).unwrap();
    assert_eq!(state.preset, Pick::User("Wave 2".into()));
    assert!(update(&mut library, &state, Change::Rename).is_err());
    update(&mut library, &state, Change::Delete).unwrap();
    assert_eq!(library.items.len(), 1);
    assert_eq!(library.items[0].name, "Wave");
    let copy = update(&mut library, &super::super::Editor { preset: Pick::User("Wave".into()), ..Default::default() }, Change::Duplicate).unwrap();
    assert_eq!(copy, Pick::User("Wave 2".into()));
}

#[test]
fn invalid_or_oversize_recipes_fail_before_any_import() {
    let preset = Saved { name: "Example".into(), folder: String::new(), favorite: false, options: Options::default(), ruler: star() };
    let mut invalid = preset.clone();
    invalid.ruler.geometry.count = 2;
    let mut state = super::super::Editor::default();
    let mut library = Library::default();
    state.library.transfer = encode(&[preset, invalid]).unwrap();
    assert!(update(&mut library, &state, Change::Import).is_err());
    assert!(library.items.is_empty());
    assert!(decode(&" ".repeat(MAX_BYTES + 1)).is_err());
    assert!(decode(r#"{"version":2,"presets":[]}"#).is_err());
}

#[test]
fn placement_and_switching_presets_respect_the_settings_owned_by_each_recipe() {
    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width":128, "height":96})).unwrap();
    let doc = &session.active().unwrap().doc;
    let mut library = Library::default();
    let gear = Pick::Shape(Shape::Gear);
    let mut r = library.make(&gear, doc, None);
    r.geometry.width *= 2.;
    r.geometry.height *= 3.;
    r.geometry.center[0] += 14.;
    r.geometry.rotation = 57.;
    r.name = "Clock".into();
    r.enabled = false;
    r.visible = false;
    r.basis = [1., 0.2, 0., 1.];
    r.perspective = Some(photocraft_doc::perspective::PerspectiveBinding {
        plane: 8,
        source_origin: r.geometry.center,
        anchor: [12., 8.],
        scale: 1.2,
        canvas: photocraft_geom::Affine::IDENTITY,
    });
    assert_eq!(library.current(&r).0, Some(gear.clone()));
    let rays = library.make(&Pick::Curves, doc, Some(&r));
    assert!(!library.loses_edits(&r, &rays));
    assert_eq!(rays.geometry.center, r.geometry.center);
    assert_eq!(rays.geometry.rotation, r.geometry.rotation);
    assert_eq!(rays.basis, r.basis);
    assert_eq!(rays.perspective, r.perspective);
    assert_eq!(rays.name, r.name);
    assert!(!rays.visible && !rays.enabled);
    let plain = library.make(&gear, doc, Some(&rays));
    assert_eq!(plain.constraint, Constraint::default());
    assert_eq!(library.current(&plain).0, Some(gear.clone()));
    r.geometry.count += 2;
    assert_eq!(library.current(&r).1, "Gear (modified)");
    assert!(library.loses_edits(&r, &rays));
    let mut saved = Saved {
        name: "Clockwork".into(),
        folder: String::new(),
        favorite: false,
        ruler: r.clone(),
        options: Options { size: true, stroke: false, ..Default::default() },
    };
    saved.normalize().unwrap();
    assert!(saved.ruler.preset.is_none());
    assert!(saved.ruler.perspective.is_none(), "portable recipes do not carry another document's plane identity");
    library.items.push(saved);
    let user = Pick::User("Clockwork".into());
    let mut custom = library.make(&user, doc, Some(&r));
    assert_eq!(custom.perspective, r.perspective, "applying a portable recipe preserves this instance's link");
    assert_eq!(library.current(&custom).0, Some(user.clone()));
    custom.geometry.width *= 1.25;
    assert!(library.loses_edits(&custom, &plain));
    let mut stroke = plain.clone();
    stroke.constraint.strength = 0.65;
    let keep = library.make(&user, doc, Some(&stroke));
    assert!(!library.loses_edits(&stroke, &keep));
    assert_eq!(keep.constraint, stroke.constraint);
    assert_eq!(library.current(&keep).0, Some(user.clone()));
    let mut painted = keep.clone();
    painted.constraint.strength = 0.4;
    let reset = library.make(&gear, doc, Some(&painted));
    assert!(library.loses_edits(&painted, &reset));
    assert!(!library.loses_edits(&painted, &library.make(&user, doc, Some(&painted))));
    library.items.clear();
    assert!(library.current(&custom).0.is_none());
    assert!(library.loses_edits(&custom, &plain));
}

#[test]
fn saving_a_modified_guide_changes_its_recipe_without_replacing_its_geometry() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width":180,"height":120})).unwrap();
    let mut state = super::super::Editor { selected: "Wheel".into(), ..Default::default() };
    let initial = read(&app);
    let mut gear = initial.make(&Pick::Shape(Shape::Gear), &app.session.active().unwrap().doc, None);
    gear.name.clone_from(&state.selected);
    gear.geometry.count = 24;
    app.run("ruler.set", json!({"value":gear})).unwrap();
    assert_eq!(initial.current(&gear).1, "Gear (modified)");
    state.library.name = "Turbine gear".into();
    apply(&mut app, &mut state, &initial, Change::Save(Box::new(gear.clone()))).unwrap();
    let saved = read(&app);
    let r = &app.session.active().unwrap().doc.drawing_rulers[0];
    assert_eq!(saved.current(r).0, Some(Pick::User("Turbine gear".into())));
    assert_eq!(r.geometry, gear.geometry);
    assert_eq!(r.name, gear.name);
    app.run("ruler.set", json!({"name":"Wheel","value":{"geometry":{"count":12}}})).unwrap();
    assert_eq!(saved.current(&app.session.active().unwrap().doc.drawing_rulers[0]).1, "Turbine gear (modified)");
    assert!(app.session.undo());
    assert_eq!(saved.current(&app.session.active().unwrap().doc.drawing_rulers[0]).0, Some(state.preset));
}
