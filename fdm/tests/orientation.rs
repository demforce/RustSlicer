mod support;
use orca_rust_core::{
    job::Settings,
    mesh::{Mesh, OrientMode, Pose},
    profile::{Motion, Profile},
    slice::Volume,
};

#[test]
fn original_up_wins_a_tie_and_the_hull_spans_a_concavity() {
    let motion = Motion::default();
    let mesh = Mesh::from_stl(include_bytes!("../fixtures/bracket.stl")).unwrap();
    let result = motion
        .auto_orientation(&mesh, OrientMode::Automatic)
        .unwrap();
    assert_eq!(result.pose, Pose::default());
    assert_eq!(result.candidates, 18);
    assert_eq!(result.bottom, 172.5);
    assert_eq!(result.overhang, 0.);
    let expected = 6.610621 * 0.62845155
        / (0.62845155 + 0.23228623 * 4. * 172.5f64.sqrt() + 1.167152 * 172.5 + 0.1 * 155.5);
    assert!((result.cost - expected).abs() < 1e-7);
}

#[test]
fn upside_down_cantilever_has_no_unsupported_ledge() {
    let mesh = Mesh::from_stl(include_bytes!("../fixtures/cantilever.stl")).unwrap();
    let result = Motion::default()
        .auto_orientation(&mesh, OrientMode::Automatic)
        .unwrap();
    assert_eq!(result.up, [0., 0., -1.]);
    assert_eq!(result.overhang, 0.);
    assert_eq!(result.bottom, 192.);
    let placed = mesh.oriented(result.pose).unwrap().unwrap();
    assert_eq!(placed.height(), mesh.height());
    assert_eq!(
        Motion::default()
            .auto_orientation(&placed, OrientMode::Automatic)
            .unwrap()
            .pose,
        Pose::default()
    );
}

#[test]
fn recover_a_flat_base_after_compound_rotations_and_quarter_turns() {
    let stock = support::stock(1., true);
    for angle in [[27., 13., 39.], [0., 90., 0.], [90., 0., 0.]] {
        let mesh = stock
            .oriented(Pose {
                object: angle,
                instance_z: 0.,
            })
            .unwrap()
            .unwrap();
        for mode in [OrientMode::Automatic, OrientMode::Area, OrientMode::Volume] {
            let result = Motion::default().auto_orientation(&mesh, mode).unwrap();
            let placed = mesh.oriented(result.pose).unwrap().unwrap();
            assert!((placed.height() - 1.).abs() < 1e-5, "{result:?}");
            assert_eq!(placed.face_count(), stock.face_count());
            assert!((result.bottom - 72.).abs() < 0.001);
        }
    }
}

fn ledge() -> Mesh {
    let ring = |right, z| vec![[0., 0., z], [right, 0., z], [right, 8., z], [0., 8., z]];
    support::from_faces(support::loft(
        vec![ring(8., 0.), ring(10., 2.), ring(6., 3.)],
        [4., 4.],
    ))
}

#[test]
fn cooling_faces_the_enabled_fan_only_in_desktop_modes() {
    let mesh = ledge();
    for (dir, enabled, expected) in [
        ("undefine", true, 0.),
        ("left", false, 0.),
        ("left", true, 180.),
        ("both", true, 180.),
        ("right", true, 0.),
    ] {
        let mut profile = Profile::default();
        profile.put("fan_direction", dir);
        profile.put("auxiliary_fan", if enabled { "1" } else { "0" });
        let mut settings = Settings {
            volume: Volume {
                x: 100.,
                y: 100.,
                z: 100.,
            },
            position: [10.; 2],
            height: 0.2,
            width: 0.4,
        };
        let (motion, _) = profile
            .apply(
                &mut settings,
                &mut Default::default(),
                &mut Default::default(),
            )
            .unwrap();
        for mode in [OrientMode::Area, OrientMode::Volume] {
            let result = motion.auto_orientation(&mesh, mode).unwrap();
            assert_eq!(result.up, [0., 0., 1.]);
            assert_eq!(result.pose.object[2].abs(), expected);
        }
        let result = motion
            .auto_orientation(&mesh, OrientMode::Automatic)
            .unwrap();
        assert_eq!(
            result,
            Motion::default()
                .auto_orientation(&mesh, OrientMode::Automatic)
                .unwrap()
        );
    }
}

#[test]
fn threshold_and_height_change_the_support_estimate() {
    let mesh = ledge();
    let mut motion = Motion::default();
    motion.support.threshold = 30;
    assert_eq!(
        motion
            .auto_orientation(&mesh, OrientMode::Volume)
            .unwrap()
            .overhang,
        0.
    );
    motion.support.threshold = 60;
    let result = motion.auto_orientation(&mesh, OrientMode::Volume).unwrap();
    assert_eq!(result.up, [0., 0., 1.]);
    let area = 16. * 2f64.sqrt();
    assert!((result.overhang - area * (std::f64::consts::FRAC_1_SQRT_2 - 0.5)).abs() < 1e-5);
    assert_ne!(
        motion
            .auto_orientation(&mesh, OrientMode::Area)
            .unwrap()
            .cost,
        result.cost
    );
}
