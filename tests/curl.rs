#[allow(dead_code)]
mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    profile::{Motion, Profile},
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};

fn config(extra: Value) -> Result<(Settings, Process, WallSettings, Motion), String> {
    let mut data: Value = serde_json::from_str(include_str!("../examples/curl.json")).unwrap();
    data.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let mut s = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        position: [10., 10.],
        height: 0.2,
        width: 0.4,
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (m, ignored) = Profile::from_json(&data.to_string())?.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty(), "{ignored:?}");
    Ok((s, p, w, m))
}

fn job(step: f64, extra: Value) -> Job {
    let (s, p, w, m) = config(extra).unwrap();
    let ring = |r: f64, z| {
        [[-r, -r], [r, -r], [r, r], [-r, r]]
            .map(|[x, y]| [20. + x, 20. + y, z])
            .to_vec()
    };
    let top = 2. + 12. * step;
    let mesh = support::from_faces(support::loft(
        vec![ring(2., 0.), ring(top, 2.4), ring(top, 6.)],
        [20., 20.],
    ));
    Job::prepare_profile(&mesh, s, p, w, m).unwrap()
}

fn speeds(code: &str, i: usize) -> Vec<f64> {
    code.split(";LAYER:")
        .nth(i + 1)
        .unwrap()
        .lines()
        .filter(|l| l.starts_with("G1 X") && l.contains(" E"))
        .map(|l| {
            l.split_once(" F")
                .unwrap()
                .1
                .split_whitespace()
                .next()
                .unwrap()
                .parse::<f64>()
                .unwrap()
                / 60.
        })
        .collect()
}

#[test]
fn profile_default_and_off_switches() {
    assert!(!Motion::default().surface.external.curled);
    assert!(config(json!({})).unwrap().3.surface.external.curled);
    for v in [json!("nil"), json!(null), json!([false]), json!(0)] {
        assert!(
            !config(json!({"slowdown_for_curled_perimeters":v}))
                .unwrap()
                .3
                .surface
                .external
                .curled
        );
    }
    assert!(config(json!({"slowdown_for_curled_perimeters":"x"})).is_err());
    let disabled = job(0.28, json!({"enable_overhang_speed":0}));
    let both = job(
        0.28,
        json!({"enable_overhang_speed":0,"slowdown_for_curled_perimeters":0}),
    );
    assert_eq!(disabled.simulation_gcode(), both.simulation_gcode());
}

#[test]
fn a_rising_wall_retains_curl_then_recovers() {
    let tilted = job(0.38, json!({}));
    let code = tilted.simulation_gcode();
    assert_eq!(speeds(&code, 0), [30.; 4]);
    assert!(speeds(&code, 2).iter().all(|&s| s == 20.));
    assert!(speeds(&code, 13).iter().all(|&s| s <= 30.));
    assert!(speeds(&code, 18).iter().all(|&s| s > 35. && s < 90.));
    assert_eq!(speeds(&code, 29), [100.; 4]);
    let off = job(0.38, json!({"slowdown_for_curled_perimeters":0}));
    assert_eq!(speeds(&off.simulation_gcode(), 13), [100.; 4]);
    // The mitered support limit keeps the corners of this square in the
    // wall role. Without interpolation the rounded limit labels the corner
    // tips as overhang. Both must deposit exactly the same total length.
    assert_eq!(tilted.distance(Role::Overhang), 0.);
    let length = |j: &Job| j.distance(Role::OuterWall) + j.distance(Role::Overhang);
    assert!((length(&tilted) - length(&off)).abs() < 1e-5);
}

#[test]
fn unsupported_corners_slow_locally_without_adding_seams() {
    let part = job(0.28, json!({}));
    let code = part.simulation_gcode();
    assert_eq!(speeds(&code, 1), [35., 44., 35.].repeat(4));
    for l in part.layers() {
        assert_eq!(l.moves.iter().filter(|m| m.seam).count(), 1);
        assert!(l.moves.windows(2).all(|p| p[0].to == p[1].from));
    }
    let unsupported = job(0.43, json!({}));
    assert!(unsupported.distance(Role::Overhang) > 0.);
    assert!(
        speeds(&unsupported.simulation_gcode(), 3)
            .iter()
            .all(|&s| s == 20.)
    );
}

#[test]
fn the_seam_vertex_projects_farther_than_either_side() {
    let code = job(0.28, json!({})).simulation_gcode();
    let mut expected = [35., 44., 35.].repeat(4);
    expected[0] = 25.;
    expected[11] = 25.;
    assert_eq!(speeds(&code, 8), expected);
}

#[test]
fn percent_speeds_use_the_flow_limited_reference() {
    let code = job(0.28, json!({"filament_max_volumetric_speed":3.570796327})).simulation_gcode();
    assert_eq!(speeds(&code, 1), [17., 22., 17.].repeat(4));
    let zero = job(
        0.28,
        json!({
            "overhang_1_4_speed":0,"overhang_2_4_speed":0,"overhang_3_4_speed":0,
            "overhang_4_4_speed":0,"enable_overhang_bridge_fan":0
        }),
    )
    .simulation_gcode();
    assert_eq!(speeds(&zero, 8), [100.; 4]);
}

#[test]
fn vase_keeps_the_same_floor_and_spiral() {
    let a = job(0.28, json!({"spiral_mode":1,"bottom_shell_layers":3}));
    let b = job(
        0.28,
        json!({"spiral_mode":1,"bottom_shell_layers":3,"slowdown_for_curled_perimeters":0}),
    );
    assert_eq!(a.simulation_gcode(), b.simulation_gcode());
}
