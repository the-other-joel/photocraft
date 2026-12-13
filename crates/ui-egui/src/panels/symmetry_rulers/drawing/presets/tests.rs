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
