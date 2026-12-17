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

#[test]
fn planar_playback_and_export_follow_the_same_profile() {
    use orca_rust_core::planar::job::Job;
    let mut s = Session::desktop();
    s.open_geometry(&stl(), "Test").unwrap();
    let mut p = s.profile().clone();
    p.process.extrusion_mm_s = 33.;
    p.process.wall_count = 1;
    p.estimation.junction_deviation_mm = 0.04;
    s.apply_profile(p.clone()).unwrap();
    s.prepare().unwrap();
    let direct = Job::prepare_with_profile(s.mesh().unwrap(), &p, s.settings().position).unwrap();
    let sim = s.simulation().unwrap();
    assert_eq!(
        s.job().unwrap().simulation_gcode(),
        direct.simulation_gcode()
    );
    assert!((sim.duration() - direct.estimate().total.motion_seconds).abs() < 1e-7);
    assert_eq!(sim.steps().len(), direct.estimate().step_seconds.len());
    let mut k = 0;
    for layer in direct.layers() {
        assert!(sim.planar_move(k).is_none());
        k += 1;
        for m in &layer.moves {
            let item = sim.planar_move(k).unwrap();
            assert_eq!(item.to, m.to);
            assert_eq!(item.role, m.role);
            k += 1;
        }
    }
    let mut invalid = p.clone();
    invalid.process.layer_height_mm = 0.;
    assert!(s.apply_profile(invalid).is_err());
    assert!(s.job().is_some());
    s.set_non_planar(true);
    assert!(s.job().is_none());
    s.set_non_planar(false);
    assert_eq!(s.profile(), &p);
}

#[test]
fn scene_history_invalidates_paths_and_rejects_bad_edits() {
    use orca_rust_core::{mesh::Transform, scene::Scene};
    let mut s = Session::desktop();
    let cube = include_bytes!("../../samples/cube.stl");
    s.open_geometry(cube, "Primo").unwrap();
    s.add_objects(Scene::read(cube, "Secondo").unwrap(), 3.)
        .unwrap();
    s.prepare().unwrap();
    let mut bad = s.scene().clone();
    bad.items[1].shift = bad.items[0].shift;
    assert!(s.replace_scene(bad, false).is_err());
    assert!(s.job().is_some());
    s.transform_item(
        1,
        Transform {
            scale_percent: 80.,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(s.job().is_none());
    s.restore(false).unwrap();
    assert_eq!(s.scene().items[1].transform.scale_percent, 100.);
    s.restore(true).unwrap();
    assert_eq!(s.scene().items[1].transform.scale_percent, 80.);
    let bytes = s.scene().export(s.settings().position).unwrap();
    s.open_geometry(&bytes, "Round trip").unwrap();
    assert_eq!(s.scene().items.len(), 2);
    assert!(!s.can_restore(false));
    s.prepare().unwrap();
}
