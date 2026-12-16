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
fn stale_background_result_is_discarded_after_transform() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.start().unwrap();
    session.transform([0., 0., 45.], 1.5).unwrap();
    session.center();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while session.busy() {
        assert!(session.poll().is_none());
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(session.job().is_none());
    session.start().unwrap();
    while session.busy() {
        if let Some(result) = session.poll() {
            result.unwrap();
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(session.job().unwrap().layers().len(), 15);
    let mut profile = session.profile();
    profile.filament.nozzle_temp = 210;
    session.set_profile(profile);
    assert!(session.job().is_none());
}

#[test]
fn explicit_cancellation_allows_a_clean_restart() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.start().unwrap();
    session.cancel();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while session.busy() {
        assert!(session.poll().is_none());
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.job().is_some());
}

#[test]
fn switching_from_marlin_to_a1_clears_the_machine_export() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(Profile::default().settings());
    session.import(&stl()).unwrap();
    session.center();
    session.prepare().unwrap();
    assert!(session.job().unwrap().marlin_gcode().is_ok());
    let p = Profile::a1_simulation();
    session.set_profile(p);
    session.set_settings(p.settings());
    session.center();
    assert_eq!(session.settings().position, [124., 124.]);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.job().unwrap().marlin_gcode().is_err());
}
