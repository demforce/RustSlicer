use orca_rust_core::{job::Settings, slice::Volume};
use orca_rust_desktop::Session;
#[path = "../../tests/support/mod.rs"]
mod support;
const SETTINGS: Settings = Settings {
    volume: Volume {
        x: 100.,
        y: 100.,
        z: 100.,
    },
    position: [10., 10.],
    height: 0.2,
    width: 0.4,
};
fn stl() -> Vec<u8> {
    let mesh = support::stock(2., true);
    let mut out = vec![0; 80];
    out.extend((mesh.face_count() as u32).to_le_bytes());
    for face in mesh.triangles() {
        out.extend([0; 12]);
        for x in face.iter().flatten() {
            out.extend((*x as f32).to_le_bytes());
        }
        out.extend([0; 2]);
    }
    out
}
#[test]
fn replacing_or_moving_a_model_invalidates_the_prepared_export() {
    let mut session = Session::new(SETTINGS);
    assert!(session.prepare().is_err());
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    assert!(session.job().is_some());
    session.set_settings(Settings {
        position: [20., 20.],
        ..SETTINGS
    });
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.import(b"not an STL").is_err());
    assert!(session.mesh().is_none());
    assert!(session.job().is_none());
}

#[test]
fn changing_slicing_mode_invalidates_the_export() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    assert!(!session.job().unwrap().is_non_planar());
    session.set_non_planar(true);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.job().unwrap().is_non_planar());
    session.set_non_planar(false);
    assert!(session.job().is_none());
}

#[test]
fn changing_head_geometry_invalidates_the_export() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.set_non_planar(true);
    session.prepare().unwrap();
    let mut machine = session.machine();
    machine.head.nozzle_height = 0.;
    session.set_machine(machine);
    assert!(session.job().is_none());
    assert!(session.prepare().is_err());
    assert!(session.job().is_none());
}

#[test]
fn reslicing_keeps_the_advanced_plate_and_export() {
    use orca_rust_core::{job::toolpath::Extrusion, machine::BAMBU, mesh::Mesh, process::Plate};
    let mesh = Mesh::from_stl(include_bytes!("../../samples/ridge.stl")).unwrap();
    let p = Plate::a1_cad();
    let mut session = Session::from_process(mesh, p.clone(), BAMBU[0]).unwrap();
    assert!(session.machine().head.cad && session.non_planar());
    let code = |s: &Session| {
        s.simulation()
            .unwrap()
            .export_a1(Extrusion::Projected)
            .unwrap()
            .gcode()
            .to_owned()
    };
    let first = code(&session);
    assert!(first.contains("; ORCA_VARIABLE_PATHS "));
    session.prepare().unwrap();
    assert_eq!(session.process(), Some(&p));
    assert!(first == code(&session));
    session.leave_process();
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(!code(&session).contains("; ORCA_VARIABLE_PATHS "));
}
