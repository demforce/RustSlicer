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
fn changing_line_width_invalidates_export_even_if_reslicing_fails() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    session.set_settings(Settings {
        width: 0.15, // narrower than the 0.20 mm layer height
        ..SETTINGS
    });
    assert!(session.job().is_none());
    assert!(session.prepare().is_err());
    assert!(session.job().is_none());
    session.set_settings(SETTINGS);
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().layers().len(), 10);
}

#[test]
fn profile_change_keeps_model_and_position_but_requires_reslicing() {
    use orca_rust_core::profile::{Preset, Profile};
    let position = [225., 10.];
    let mut session = Session::with_profile(Profile::default(), position).unwrap();
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    let mut invalid = Profile::default();
    invalid.process.travel_mm_s = 0.;
    assert!(session.apply_profile(invalid).is_err());
    assert_eq!(session.profile(), &Profile::default());
    assert!(session.job().is_some());
    let mut faster = Profile::default();
    faster.process.travel_mm_s = 80.;
    session.apply_profile(faster).unwrap();
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.job().unwrap().simulation_gcode().contains(" F4800"));
    session.apply_profile(Preset::Generic.profile()).unwrap();
    assert_eq!(session.settings().position, position);
    assert!(session.mesh().is_some());
    assert!(session.job().is_none());
    assert!(session.prepare().is_err());
    assert!(session.job().is_none());
    session.apply_profile(Profile::default()).unwrap();
    session.prepare().unwrap();
}

#[test]
fn wall_and_fill_changes_invalidate_the_preview_and_its_warnings() {
    use orca_rust_core::profile::Profile;
    let mut profile = Profile::default();
    let mut session = Session::with_profile(profile.clone(), [0., 0.]).unwrap();
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    for index in 0..4 {
        match index {
            0 => profile.process.wall_count = 5,
            1 => profile.process.infill_density_percent = 50,
            2 => profile.process.top_solid_layers = 2,
            _ => profile.process.bottom_solid_layers = 4,
        }
        session.apply_profile(profile.clone()).unwrap();
        assert!(session.job().is_none());
        session.prepare().unwrap();
        let job = session.job().unwrap();
        assert_eq!(job.profile(), &profile);
        assert_eq!(job.warnings().len(), 1);
    }
    session.apply_profile(Profile::default()).unwrap();
    session.prepare().unwrap();
    assert!(session.job().unwrap().warnings().is_empty());
}

#[test]
fn absolute_edits_use_original_mesh_and_remain_local_to_the_model() {
    use orca_rust_core::{
        mesh::Transform,
        profile::{Preset, Profile},
    };
    let mut session = Session::with_profile(Profile::default(), [0., 0.]).unwrap();
    assert!(session.center_model().is_err());
    session.import(&stl()).unwrap();
    session.center_model().unwrap();
    assert_eq!(session.settings().position, [124., 124.]);
    let original = session.mesh().unwrap().clone();
    session.prepare().unwrap();
    let code = session.job().unwrap().simulation_gcode();
    let edit = Transform {
        rotation_deg: [90., 0., 0.],
        scale_percent: 150.,
    };
    session.set_transform(edit).unwrap();
    assert!(session.job().is_none());
    assert_eq!(session.mesh().unwrap().bounds().size(), [12., 3., 12.]);
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().layers().len(), 60);
    assert_eq!(session.profile(), &Profile::default());
    assert!(
        session
            .set_transform(Transform {
                scale_percent: 0.,
                ..edit
            })
            .is_err()
    );
    assert_eq!(session.transform(), Some(edit));
    assert!(session.job().is_some());
    session.set_transform(Transform::default()).unwrap();
    assert_eq!(session.mesh().unwrap().triangles(), original.triangles());
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().simulation_gcode(), code);

    session.set_transform(edit).unwrap();
    session.apply_profile(Preset::Generic.profile()).unwrap();
    assert_eq!(session.transform(), Some(edit));
    assert_eq!(session.settings().position, [124., 124.]);
    session.prepare().unwrap();
    session.center_model().unwrap();
    assert_eq!(session.settings().position, [106., 106.]);
    assert!(session.job().is_none());
    session.import(&stl()).unwrap();
    assert_eq!(session.transform(), Some(Transform::default()));
}

#[test]
fn off_plate_transform_blocks_export_until_corrected() {
    use orca_rust_core::mesh::Transform;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    session
        .set_transform(Transform {
            scale_percent: 400.,
            ..Transform::default()
        })
        .unwrap();
    assert!(session.placement_error().is_some());
    assert!(session.prepare().is_err());
    assert!(session.job().is_none());
    session.center_model().unwrap();
    assert!(session.placement_error().is_none());
    session.prepare().unwrap();
    session
        .set_transform(Transform {
            scale_percent: 2000.,
            ..Transform::default()
        })
        .unwrap();
    session.center_model().unwrap();
    assert!(session.placement_error().is_some());
    assert!(session.job().is_none());
}
