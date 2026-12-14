//! Native files keep live perspective links and refuse dangling references.
use photocraft_color::{ColorMode, SampleType};
use photocraft_doc::{
    Document, Size,
    drawing::DrawingRuler,
    perspective::{PerspectiveSetup, WorkingPlane},
};
use photocraft_format::{load_from_bytes, save_to_bytes, zip};
use photocraft_geom::{
    Affine,
    drawing::{Geometry, Shape},
    perspective::{Camera, PlanePose, Preset},
};
use serde_json::{Value, json};

fn document() -> Document {
    let mut doc = Document::new("Perspective", Size::new(400, 300), ColorMode::Rgb, SampleType::U8);
    doc.perspectives.setups.push(PerspectiveSetup {
        id: 7,
        name: "View".into(),
        camera: Camera::preset(Preset::ThreePoint, [200., 150.], 600.),
        visible: true,
        canvas: Affine::IDENTITY,
    });
    doc.perspectives.planes.push(WorkingPlane { id: 12, name: "Surface".into(), setup: 7, pose: PlanePose::default() });
    doc.perspectives.active_setup = Some(7);
    doc.perspectives.active_plane = Some(12);
    let mut ruler = DrawingRuler { geometry: Geometry::preset(Shape::Gear, [190., 160.], 100.), ..Default::default() };
    ruler.attach(&doc.perspectives, 12).unwrap();
    doc.drawing_rulers.push(ruler);
    doc
}

fn changed(bytes: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let archive = zip::ZipReader::new(bytes).unwrap();
    let mut out = zip::ZipWriter::new();
    let mut edit = Some(edit);
    for entry in &archive.entries {
        let mut data = archive.read(entry, usize::MAX).unwrap();
        if entry.name == "manifest.json" {
            let mut value: Value = serde_json::from_slice(&data).unwrap();
            edit.take().unwrap()(&mut value["document"]);
            data = serde_json::to_vec(&value).unwrap();
        }
        out.add(&entry.name, &data).unwrap();
    }
    out.finish().unwrap()
}

#[test]
fn old_native_files_keep_flat_rulers_and_broken_links_are_not_silently_flattened() {
    let doc = document();
    let bytes = save_to_bytes(&doc, &Default::default()).unwrap();
    let edits: [fn(&mut Value); 5] = [
        |doc| doc["perspectives"]["planes"] = json!([]),
        |doc| doc["drawing_rulers"][0]["perspective"]["plane"] = json!(99),
        |doc| doc["perspectives"]["setups"][0]["camera"]["focal"] = json!(0),
        |doc| doc["perspectives"]["planes"][0]["setup"] = json!(99),
        |doc| doc["drawing_rulers"][0]["perspective"]["canvas"]["m"] = json!([0, 0, 0, 0, 0, 0]),
    ];
    for (index, edit) in edits.into_iter().enumerate() {
        assert!(load_from_bytes(&changed(&bytes, edit)).is_err(), "corrupt perspective case {index}");
    }
    let old = changed(&bytes, |doc| {
        doc.as_object_mut().unwrap().remove("perspectives");
        doc["drawing_rulers"][0].as_object_mut().unwrap().remove("perspective");
    });
    let loaded = load_from_bytes(&old).unwrap();
    assert!(loaded.perspectives.is_default());
    assert!(loaded.drawing_rulers[0].perspective.is_none());
    assert_eq!(loaded.drawing_rulers[0].geometry, doc.drawing_rulers[0].geometry);
    assert_eq!(loaded.drawing_rulers[0].projected_outline(&loaded.perspectives).unwrap(), doc.drawing_rulers[0].outline().unwrap());
}
