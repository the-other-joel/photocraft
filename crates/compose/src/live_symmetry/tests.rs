use crate::{Layer, LayerContent, Surface, render, render_layer_in, render_tiled};
use photocraft_color::{BlendMode, Color, ColorMode, PixelFormat, SampleType};
use photocraft_doc::{
    Document, Effect, FxCommon, FxPaint, LayerMask, LiveRegion, LiveSymmetry, NamedPath, Path, PathSymmetry, SmartObject, SmartSource, StrokeFx,
    StrokePosition, Subpath,
};
use photocraft_geom::{Affine, Rect, Size};

fn axis(name: &str, x: f64) -> NamedPath {
    NamedPath {
        name: name.into(),
        path: Path::new(vec![Subpath::polyline(&[(x, 0.), (x, 8.)])]),
        psd_raw: None,
        symmetry: Some(PathSymmetry { stored_count: None, preset: Some("vertical".into()), active: true, ruler: None }),
    }
}

fn smart(cache: Surface) -> Layer {
    let source = SmartSource::Embedded { file_name: "source.png".into(), bytes: Default::default() };
    let mut layer = Layer::new("source", LayerContent::Smart(SmartObject::new(source, Affine::IDENTITY, Some(cache))));
    layer.live_symmetry = Some(LiveSymmetry::default());
    layer
}

#[test]
fn nested_folder_and_smart_layer_render_the_fourth_copy_even_on_a_remote_tile() {
    let mut doc = Document::new("nested", Size::new(1024, 8), ColorMode::Rgb, SampleType::U8);
    doc.paths = vec![axis("child", 100.), axis("parent", 512.)];
    let mut cache = Surface::new(doc.pixel_format());
    cache.fill_rect(Rect::new(9, 2, 10, 3), &[1., 0., 0., 1.]);
    let mut folder = Layer::group("folder", vec![smart(cache)]);
    folder.live_symmetry = Some(LiveSymmetry { ruler: Some("parent".into()), ..Default::default() });
    folder.opacity = 0.6;
    doc.layers.push(folder);
    let all = render(&doc, doc.bounds());
    let source = all.get(9, 2);
    assert!(source[0] > 0.9 && source[3] > 0. && source[3] < 1.);
    for x in [190, 833, 1014] {
        assert_eq!(all.get(x, 2), source);
    }
    // The owner mask hides only one destination. It must not remove the source of the far copy.
    let mut mask = LayerMask::reveal_all();
    mask.surface.fill_rect(Rect::new(190, 2, 191, 3), &[0.]);
    doc.layers[0].mask = Some(mask);
    assert_eq!(render(&doc, Rect::new(190, 2, 191, 3)).get(190, 2)[3], 0.);
    let far = Rect::new(833, 2, 834, 3);
    assert_eq!(render(&doc, far).get(833, 2), source);
    assert_eq!(render_layer_in(&doc, &doc.layers[0], far).get(833, 2), source);
}

#[test]
fn half_source_discards_other_side_without_doubling_the_axis_or_changing_the_cache() {
    let mut doc = Document::new("sides", Size::new(9, 8), ColorMode::Rgb, SampleType::U8);
    doc.paths.push(axis("middle", 4.5));
    let mut cache = Surface::new(doc.pixel_format());
    cache.fill_rect(Rect::new(1, 0, 5, 1), &[1., 0., 0., 0.5]);
    cache.fill_rect(Rect::new(7, 0, 8, 1), &[0., 0., 1., 1.]);
    let mut layer = smart(cache.clone());
    layer.live_symmetry = Some(LiveSymmetry { region: LiveRegion::Left, ..Default::default() });
    doc.layers.push(layer);
    let all = render(&doc, doc.bounds());
    assert_eq!(all.get(7, 0), all.get(1, 0));
    assert_eq!(all.get(4, 0), all.get(1, 0));
    assert_eq!(doc.layers[0].surface(), Some(&cache));
    doc.layers[0].live_symmetry = None;
    assert_eq!(render(&doc, doc.bounds()).get(7, 0), cache.rgba(7, 0));
}

#[test]
fn fractional_axis_preserves_color_at_transparent_edges_across_tiles() {
    let mut doc = Document::new("subpixel", Size::new(8, 8), ColorMode::Rgb, SampleType::U8);
    doc.paths.push(axis("fractional", 3.25));
    let mut cache = Surface::new(PixelFormat::RGBA8);
    cache.fill_rect(Rect::new(1, 1, 2, 2), &[1., 0., 0., 1.]);
    doc.layers.push(smart(cache));
    let all = render(&doc, doc.bounds());
    let a = all.get(4, 1);
    let b = all.get(5, 1);
    assert!(a[3] > 0. && b[3] > 0. && (a[3] + b[3] - 1.).abs() < 1e-5);
    assert_eq!(a[0], all.get(1, 1)[0]);
    assert_eq!(all, render_tiled(&doc, doc.bounds(), 2));
}

#[test]
fn moving_a_ruler_rebuilds_the_enclosing_folders_effect_shape() {
    let mut doc = Document::new("stroke", Size::new(40, 8), ColorMode::Rgb, SampleType::U8);
    doc.paths.push(axis("ruler", 10.));
    let mut cache = Surface::new(doc.pixel_format());
    cache.fill_rect(Rect::new(2, 2, 6, 6), &[1., 0., 0., 1.]);
    let mut group = Layer::group("styled", vec![smart(cache)]);
    group.effects.enabled = true;
    group.effects.items.push(Effect::Stroke(StrokeFx {
        common: FxCommon::new(BlendMode::Normal, 1.),
        size: 2.,
        position: StrokePosition::Outside,
        paint: FxPaint::Color(Color::WHITE),
        overprint: false,
        fill: Default::default(),
    }));
    doc.layers.push(group);
    let before = render(&doc, doc.bounds());
    doc.paths[0] = axis("ruler", 18.);
    let after = render(&doc, doc.bounds());
    assert!(before.get(18, 4)[3] > after.get(18, 4)[3]);
    assert!(after.get(34, 4)[3] > before.get(34, 4)[3]);
}

#[test]
fn child_reflection_on_parent_axis_keeps_its_original_coverage() {
    use photocraft_doc::{RulerParent, RulerSettings};
    let mut doc = Document::new("edge", Size::new(21, 8), ColorMode::Rgb, SampleType::U8);
    let mut child = axis("child", 6.5);
    child.symmetry.as_mut().unwrap().ruler = Some(RulerSettings { parent: RulerParent::Explicit("parent".into()), ..Default::default() });
    doc.paths = vec![child, axis("parent", 10.5)];
    let mut cache = Surface::new(doc.pixel_format());
    cache.fill_rect(Rect::new(2, 2, 3, 3), &[1., 0., 0., 0.5]);
    doc.layers.push(smart(cache));
    let all = render(&doc, doc.bounds());
    assert_eq!(all.get(10, 2), all.get(2, 2));
    assert_eq!(all.get(18, 2), all.get(2, 2));
}

#[test]
fn a_source_sector_covers_the_center_and_each_seam_once_even_if_the_tile_corners_miss_it() {
    use photocraft_geom::symmetry::{PresetSymmetry, SymmetryMode};
    for (mode, axes) in [(SymmetryMode::Dual, 2), (SymmetryMode::Radial, 2), (SymmetryMode::Radial, 8), (SymmetryMode::Mandala, 4)] {
        let mut doc = Document::new("sector", Size::new(33, 33), ColorMode::Rgb, SampleType::U8);
        let mut ruler = axis("component", 16.5);
        let p = PresetSymmetry::new(mode, [16.5; 2], 0.).unwrap().with_ruler_axes(axes).unwrap();
        ruler.path = Path::new(p.segments([33.; 2]).into_iter().map(|[a, b]| Subpath::polyline(&[(a[0], a[1]), (b[0], b[1])])).collect());
        ruler.symmetry.as_mut().unwrap().preset = Some(mode.id().to_owned());
        doc.paths.push(ruler);
        let mut cache = Surface::new(doc.pixel_format());
        cache.fill_rect(doc.bounds(), &[1., 0., 0., 0.5]);
        // Blue is on the discarded side. A failed clip would show a blue quadrant.
        cache.fill_rect(Rect::new(0, 0, 16, 33), &[0., 0., 1., 1.]);
        let mut layer = smart(cache);
        layer.live_symmetry = Some(LiveSymmetry { region: LiveRegion::Sector(1), ..Default::default() });
        doc.layers.push(layer);
        let all = render(&doc, doc.bounds());
        let tiled = render_tiled(&doc, doc.bounds(), 7);
        for y in 6..27 {
            for x in 6..27 {
                let c = all.get(x, y);
                assert!(c[0] > 0.9 && c[2] < 0.1 && (c[3] - 0.5).abs() < 0.01, "{mode:?} {axes} at ({x}, {y}): {c:?}");
                assert_eq!(c, tiled.get(x, y), "{mode:?} {axes} at ({x}, {y})");
            }
        }
    }
}

#[test]
fn a_narrow_sector_at_a_subpixel_origin_keeps_the_hub_filled() {
    use photocraft_geom::symmetry::{PresetSymmetry, SymmetryMode};
    let mut doc = Document::new("hub", Size::new(20, 20), ColorMode::Rgb, SampleType::U8);
    let mut ruler = axis("hub", 10.);
    let p = PresetSymmetry::new(SymmetryMode::Mandala, [10.; 2], 0.).unwrap().with_ruler_axes(32).unwrap();
    ruler.path = Path::new(p.segments([20.; 2]).into_iter().map(|[a, b]| Subpath::polyline(&[(a[0], a[1]), (b[0], b[1])])).collect());
    ruler.symmetry.as_mut().unwrap().preset = Some("mandala".into());
    doc.paths.push(ruler);
    let mut cache = Surface::new(doc.pixel_format());
    cache.fill_rect(doc.bounds(), &[1., 0., 0., 0.5]);
    let mut layer = smart(cache);
    layer.live_symmetry = Some(LiveSymmetry { region: LiveRegion::Sector(1), ..Default::default() });
    doc.layers.push(layer);
    let center = Rect::new(6, 6, 14, 14);
    let all = render(&doc, center);
    for y in center.y0..center.y1 {
        for x in center.x0..center.x1 {
            assert!((all.get(x, y)[3] - 0.5).abs() < 0.01, "hole or overlap at ({x}, {y})");
        }
    }
}
