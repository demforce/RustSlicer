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
    Job::prepare_profile(&rising_mesh(step), s, p, w, m).unwrap()
}

fn rising_mesh(step: f64) -> orca_rust_core::mesh::Mesh {
    let ring = |r: f64, z| {
        [[-r, -r], [r, -r], [r, r], [-r, r]]
            .map(|[x, y]| [20. + x, 20. + y, z])
            .to_vec()
    };
    let top = 2. + 12. * step;
    support::from_faces(support::loft(
        vec![ring(2., 0.), ring(top, 2.4), ring(top, 6.)],
        [20., 20.],
    ))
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
    // Both use the same mitered support limit. Only the speed and
    // subsequent lift prediction depend on the curl switch.
    assert_eq!(tilted.distance(Role::Overhang), 0.);
    assert_eq!(off.distance(Role::Overhang), 0.);
    let length = |j: &Job| j.distance(Role::OuterWall) + j.distance(Role::Overhang);
    assert!((length(&tilted) - length(&off)).abs() < 1e-5);
}

#[test]
fn overhang_speeds_interpolate_without_curl_and_recover_immediately() {
    // Measured on the rising square with OrcaSlicer 2.5.4. At 95%
    // unsupported the speed rises again towards the 42 mm/s bridge cap.
    for (step, speed) in [(0.12, 76.), (0.18, 64.), (0.38, 34.), (0.43, 42.)] {
        let part = job(step, json!({"slowdown_for_curled_perimeters":0}));
        let code = part.simulation_gcode();
        assert_eq!(speeds(&code, 0), [30.; 4]);
        let actual = speeds(&code, 6);
        assert!(
            actual.len() >= 4 && actual.iter().all(|&s| s == speed),
            "{step}: {actual:?}"
        );
        assert_eq!(speeds(&code, 13), [100.; 4]);
    }
}

#[test]
fn disabling_slowdown_keeps_the_same_supported_corners() {
    let part = job(
        0.38,
        json!({"enable_overhang_speed":0,"slowdown_for_curled_perimeters":0}),
    );
    assert_eq!(part.distance(Role::Overhang), 0.);
    assert_eq!(speeds(&part.simulation_gcode(), 6), [100.; 4]);
    let steep = job(
        0.43,
        json!({"enable_overhang_speed":0,"slowdown_for_curled_perimeters":0}),
    );
    assert!(steep.distance(Role::Overhang) > 0.);
    assert_eq!(speeds(&steep.simulation_gcode(), 6), [42.; 4]);
}

#[test]
fn no_curl_keeps_corner_splits_and_the_flow_limited_reference() {
    for (flow, expected) in [(20., [35., 44., 35.]), (3.570796327, [17., 22., 17.])] {
        let part = job(
            0.28,
            json!({"slowdown_for_curled_perimeters":0,"filament_max_volumetric_speed":flow}),
        );
        assert_eq!(speeds(&part.simulation_gcode(), 1), expected.repeat(4));
        for layer in part.layers() {
            assert_eq!(layer.moves.iter().filter(|m| m.seam).count(), 1);
            assert!(layer.moves.windows(2).all(|p| p[0].to == p[1].from));
        }
    }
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

fn expanding_polygon(radius: f64, step: f64) -> Job {
    let (s, p, w, m) = config(json!({
        "wall_generator":"classic", "slowdown_for_curled_perimeters":0,
    }))
    .unwrap();
    let ring = |r: f64, z| {
        (0..8)
            .map(|i| {
                let angle = f64::from(i) * std::f64::consts::TAU / 8.;
                [50. + r * angle.cos(), 50. + r * angle.sin(), z]
            })
            .collect()
    };
    let top = radius + 12. * step;
    let mesh = support::from_faces(support::loft(
        vec![ring(radius, 0.), ring(top, 2.4), ring(top, 4.2)],
        [50., 50.],
    ));
    Job::prepare_profile(&mesh, s, p, w, m).unwrap()
}

#[test]
fn classic_alignment_retains_the_facet_cut_before_speed_interpolation() {
    // Measured in OrcaSlicer 2.5.4. The spline places the seam just
    // before the corner, but a second split remains on the last edge.
    let part = expanding_polygon(2., 0.38);
    let code = part.simulation_gcode();
    assert_eq!(
        speeds(&code, 1),
        [25., 27., 27., 27., 27., 27., 27., 27., 21., 21.]
    );
    for (i, x, y) in [
        (1, 1.657, -1.667),
        (9, 3.590, -3.906),
        (10, 3.895, -4.160),
        (12, 4.479, -4.488),
    ] {
        let layer = &part.layers()[i];
        let mut seams = layer.moves.iter().filter(|m| m.seam);
        let point = seams.next().unwrap().from;
        assert!(seams.next().is_none());
        assert!(
            (point[0] - 60. - x).hypot(point[1] - 60. - y) < 0.001,
            "{i} {point:?}"
        );
        assert!(layer.moves.windows(2).all(|p| p[0].to == p[1].from));
    }
}

#[test]
fn one_mm_per_second_is_held_within_a_run_but_resets_at_the_next_seam() {
    for (step, first, shifted) in [(0.28, 47., 48.), (0.43, 42., 41.)] {
        let code = expanding_polygon(2., step).simulation_gcode();
        for (i, expected) in [(1, first), (10, shifted), (11, first)] {
            let actual = speeds(&code, i);
            assert_eq!(
                actual,
                vec![expected; if i == 11 { 9 } else { 10 }],
                "{step} {i}"
            );
        }
    }
    let code = expanding_polygon(2., 0.32).simulation_gcode();
    let mut changes = speeds(&code, 9);
    changes.dedup();
    assert_eq!(changes, [39., 41.].repeat(8));
    // The wider version of the same loft has coplanar side triangles.
    // Neither the diagonal nor a fitted start should split its first wall.
    assert_eq!(
        speeds(&expanding_polygon(5., 0.38).simulation_gcode(), 0),
        [30.; 8]
    );
}

#[test]
fn regional_curl_tracks_lift_before_the_speed_override_begins() {
    let off = json!({"slowdown_for_curled_perimeters":0});
    let reference = job(0.38, json!({})).simulation_gcode();
    let disabled = job(0.38, off.clone()).simulation_gcode();
    let run = |mesh: &orca_rust_core::mesh::Mesh, extra: Value| {
        let (s, p, w, m) = config(extra).unwrap();
        Job::prepare_profile(mesh, s, p, w, m)
            .unwrap()
            .simulation_gcode()
    };
    let mut mesh = rising_mesh(0.38);
    mesh.set_layer_ranges(vec![
        "2.4,3.2,0.2,slowdown_for_curled_perimeters=1"
            .parse()
            .unwrap(),
    ])
    .unwrap();
    let ranged = run(&mesh, off.clone());
    let mut volume = orca_rust_core::mesh::InfillVolume {
        faces: support::frame(0.8, 11., 29., None)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x, y, z + 2.4]))
            .collect(),
        options: [("slowdown_for_curled_perimeters".into(), "1".into())].into(),
    };
    mesh.set_layer_ranges(vec![]).unwrap();
    mesh.set_infill_volumes(vec![volume.clone()]).unwrap();
    let local = run(&mesh, off);
    for i in [3, 11, 12, 13, 14, 15, 16, 19, 29] {
        let expected = speeds(
            if (12..16).contains(&i) {
                &reference
            } else {
                &disabled
            },
            i,
        );
        assert_eq!(speeds(&ranged, i), expected, "range layer {i}");
        assert_eq!(speeds(&local, i), expected, "volume layer {i}");
    }
    volume
        .options
        .insert("slowdown_for_curled_perimeters".into(), "0".into());
    mesh.set_infill_volumes(vec![volume]).unwrap();
    let code = run(&mesh, json!({}));
    assert_eq!(speeds(&code, 13), speeds(&disabled, 13));
    assert_eq!(speeds(&code, 16), speeds(&reference, 16));
}
