mod support;
use orca_rust_core::{
    planar::job::Job,
    profile::Profile,
    scene::{Scene, has_gcode},
};
use std::{
    io::{Cursor, Write},
    sync::Arc,
};

fn pair() -> Scene {
    let mut scene = Scene::default();
    let mesh = Arc::new(support::stock(2., true));
    for name in ["Caffè & A", "<B>"] {
        scene.push(name.into(), mesh.clone(), [0.; 3]).unwrap();
    }
    scene
}

#[test]
fn arrangement_is_atomic_and_avoids_excluded_zones() {
    let mut s = pair();
    assert!(s.merged().is_err());
    assert!(s.arrange([12., 12.], 1., &[]).is_err());
    assert_eq!(s.items[0].shift, [0.; 3]);
    s.arrange([40., 40.], 2., &[[[0., 0.], [8., 8.]]]).unwrap();
    assert_eq!(s.items[0].shift, [10., 2., 0.]);
    assert_eq!(s.items[1].shift, [20., 2., 0.]);
}

#[test]
fn geometric_round_trip_preserves_names_instances_holes_and_spacing() {
    let mut s = pair();
    s.arrange([40., 40.], 2., &[]).unwrap();
    let bytes = s.export([2., 3.]).unwrap();
    assert!(!has_gcode(&bytes).unwrap());
    let r = Scene::read(&bytes, "").unwrap();
    assert_eq!(r.items.len(), 2);
    for (a, b) in r.items.iter().zip(&s.items) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.name, b.name);
    }
    let mesh = r.merged().unwrap();
    assert_eq!(mesh.bounds().min, [4., 5., 0.]);
    assert_eq!(mesh.bounds().max, [22., 13., 2.]);
    let j = Job::prepare_with_profile(&mesh, &Profile::default(), [0.; 2]).unwrap();
    assert_eq!(j.layers().len(), 10);
    for layer in j.layers() {
        assert!(
            layer
                .moves
                .iter()
                .all(|m| !m.extrude || m.to[0] <= 12. || m.to[0] >= 14.)
        );
    }
}

#[test]
fn machine_archive_cannot_be_imported_as_geometry() {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "Metadata/plate_1.GCODE",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(b"G1 X3").unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    assert!(has_gcode(&bytes).unwrap());
    assert!(Scene::read(&bytes, "").unwrap_err().contains("G-code"));
}

#[test]
fn export_for_fdm_keeps_positions_without_changing_editable_instances() {
    let mut scene = pair();
    assert!(scene.export_for_fdm([0.; 2]).is_err());
    scene.arrange([40., 40.], 2., &[]).unwrap();
    let offset = [2., 3.];
    let regular = scene.export(offset).unwrap();
    let grouped = scene.export_for_fdm(offset).unwrap();
    assert!(!has_gcode(&grouped).unwrap());
    assert_eq!(scene.items.len(), 2);
    let separate = Scene::read(&regular, "").unwrap();
    let fused = Scene::read(&grouped, "").unwrap();
    assert_eq!(separate.items.len(), 2);
    assert_eq!(fused.items.len(), 1);
    assert_eq!(
        fused.merged().unwrap().triangles(),
        separate.merged().unwrap().triangles()
    );
    assert!(scene.export_for_fdm([f64::NAN, 0.]).is_err());
}
