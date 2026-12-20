mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    profile::{Motion, Profile},
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};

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

fn apply(changes: Value) -> Result<(Process, WallSettings, Motion), String> {
    let mut profile: Value = serde_json::from_str(include_str!("../examples/rates.json")).unwrap();
    profile
        .as_object_mut()
        .unwrap()
        .extend(changes.as_object().unwrap().clone());
    let mut s = SETTINGS;
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (m, ignored) = Profile::from_json(&profile.to_string())?.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty());
    Ok((p, w, m))
}
fn export(changes: Value) -> String {
    let (p, w, m) = apply(changes).unwrap();
    Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m)
        .unwrap()
        .simulation_gcode()
}

fn feeds(code: &str, layer: usize, role: &str) -> Vec<f64> {
    code.split(";LAYER:")
        .nth(layer + 1)
        .unwrap()
        .split_once(&format!(";TYPE:{role}\n"))
        .unwrap()
        .1
        .split(";TYPE:")
        .next()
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
fn resonance_adjusts_only_outer_walls_after_flow_limit() {
    for (requested, flow, expected) in [
        (60., 10., 60.),
        (80., 10., 70.),
        (94., 10., 70.),
        (95., 10., 120.),
        (122., 10., 122.),
        (125., 6., 70.),
        (125., 7., 120.),
    ] {
        let code = export(json!({"outer_wall_speed":requested, "inner_wall_speed":80,
            "filament_max_volumetric_speed":flow,"max_volumetric_extrusion_rate_slope":0}));
        assert_eq!(feeds(&code, 0, "Outer wall"), [25.; 4]);
        assert_eq!(feeds(&code, 1, "Outer wall"), [expected; 4]);
        assert_eq!(feeds(&code, 1, "Inner wall"), [80.; 4]);
    }
}

#[test]
fn smooth_ramps_cross_short_travels_and_apply_before_cooling() {
    let code = export(json!({}));
    assert_eq!(
        feeds(&code, 1, "Inner wall"),
        [35., 42., 54., 57., 65., 65., 65.]
    );
    assert_eq!(
        feeds(&code, 1, "Outer wall"),
        [67., 72., 80., 81., 86., 84., 80., 73., 70., 65., 56.]
    );
    let external = export(json!({"extrusion_rate_smoothing_external_perimeter_only":true}));
    assert_eq!(feeds(&external, 1, "Inner wall"), [65.; 4]);
    assert_eq!(
        feeds(&external, 1, "Outer wall"),
        feeds(&code, 1, "Outer wall")
    );
    let cooled = export(json!({"slow_down_for_layer_cooling":true,"slow_down_layer_time":5}));
    let v = feeds(&cooled, 1, "Outer wall");
    assert_eq!(v.len(), 11);
    assert!(v.iter().all(|&s| s < 40.));
}

#[test]
fn conserving_extrusion_does_not_depend_on_the_segment_length() {
    for relative in [true, false] {
        for high in [true, false] {
            let code = |slope, segment| {
                export(json!({"max_volumetric_extrusion_rate_slope":slope,
                "max_volumetric_extrusion_rate_slope_segment_length":segment,
                "small_area_infill_flow_compensation":1,"high_precision_gcode":high,
                "use_relative_e_distances":relative}))
            };
            let endpoints = |text: &str| {
                let mut total = 0.;
                text.lines()
                    .filter(|s| s.starts_with("G1 X") && s.contains(" E"))
                    .map(|s| {
                        let (p, v) = s.split_once(" E").unwrap();
                        let e = v.split_whitespace().next().unwrap().parse::<f64>().unwrap();
                        total = if relative { total + e } else { e };
                        (p.to_owned(), (total * 1e6).round() as i64)
                    })
                    .collect::<Vec<_>>()
            };
            let original = endpoints(&code(0, 3.));
            let fine = endpoints(&code(10, 0.5));
            let coarse = endpoints(&code(10, 5.));
            assert!(fine.len() > coarse.len() && coarse.len() > original.len());
            for stream in [&fine, &coarse] {
                let mut it = stream.iter();
                for point in &original {
                    assert!(it.any(|v| v == point), "lost endpoint {point:?}");
                }
                assert!(it.next().is_none());
            }
        }
    }
}

#[test]
fn invalid_band_slope_and_segment_are_rejected() {
    for value in [
        json!({"min_resonance_avoidance_speed":125}),
        json!({"max_resonance_avoidance_speed":-1}),
        json!({"max_volumetric_extrusion_rate_slope":-0.1}),
        json!({"max_volumetric_extrusion_rate_slope_segment_length":0.49}),
        json!({"max_volumetric_extrusion_rate_slope_segment_length":5.01}),
        json!({"resonance_avoidance":"maybe"}),
    ] {
        assert!(apply(value).is_err());
    }
}

#[test]
fn bevels_contribute_to_the_bridge_anchor_volume() {
    let code = export(json!({"max_volumetric_extrusion_rate_slope":0}));
    let anchor = code
        .split(";LAYER:6\n")
        .nth(1)
        .unwrap()
        .split(";LAYER:7")
        .next()
        .unwrap();
    assert!(anchor.contains(";TYPE:Internal solid infill\n;WIDTH:0.383247\n"));
}

fn regional(options: &str, motion: Motion) -> String {
    let mut mesh = support::stock(2., false);
    mesh.set_layer_ranges(vec![options.parse().unwrap()])
        .unwrap();
    Job::prepare_profile(
        &mesh,
        SETTINGS,
        Process {
            top: 0,
            bottom: 0,
            density: 0,
            walls: 2,
            ..Default::default()
        },
        WallSettings {
            seam_gap: 0.,
            ..Default::default()
        },
        motion,
    )
    .unwrap()
    .simulation_gcode()
}

#[test]
fn regional_rates_restore_base_and_respect_the_flow_gate() {
    for enabled in [true, false] {
        let code = regional(
            "0.4,1.2,0.2,outer_wall_speed=35,inner_wall_speed=29,print_flow_ratio=1.1,outer_wall_flow_ratio=0.8",
            Motion {
                other_ratios: enabled,
                ..Default::default()
            },
        );
        let outer = |i: usize| {
            code.split(";LAYER:")
                .nth(i + 1)
                .unwrap()
                .split_once(";TYPE:Outer wall")
                .unwrap()
                .1
                .lines()
                .find(|line| line.starts_with("G1 X") && line.contains(" E"))
                .unwrap()
                .split_once(" E")
                .unwrap()
                .1
                .split_whitespace()
                .next()
                .unwrap()
                .parse::<f64>()
                .unwrap()
        };
        for i in 0..10 {
            let active = (2..6).contains(&i);
            let scale = if active {
                if enabled { 0.88 } else { 1.1 }
            } else {
                1.
            };
            assert!((outer(i) / outer(0) - scale).abs() < 1e-5);
            for (role, speed) in [("Outer wall", 35.), ("Inner wall", 29.)] {
                let values = feeds(&code, i, role);
                assert!(!values.is_empty());
                assert!(
                    values
                        .iter()
                        .all(|v| (*v - if active { speed } else { 20. }).abs() < 1e-5)
                );
            }
        }
    }
}

#[test]
fn rate_transitions_follow_orcas_float_slice_planes() {
    let code = regional("0.3,0.9,0.2,outer_wall_speed=31", Motion::default());
    // Orca stores 0.3 slightly above the start, 0.9 just below the end.
    for i in 0..10 {
        let target = if (1..=4).contains(&i) { 31. } else { 20. };
        assert_eq!(feeds(&code, i, "Outer wall"), vec![target; 4]);
    }
}

#[test]
fn regional_flow_changes_usage_and_caps_speed_before_emission() {
    let mut mesh = support::stock(2., false);
    let motion = Motion {
        max_flow: 2.,
        ..Default::default()
    };
    let wall = WallSettings {
        seam_gap: 0.,
        ..Default::default()
    };
    let p = Process {
        density: 0,
        top: 0,
        bottom: 0,
        ..Default::default()
    };
    let base = Job::prepare_profile(&mesh, SETTINGS, p, wall, motion.clone()).unwrap();
    mesh.set_layer_ranges(vec![
        "0.4,1.2,0.2,print_flow_ratio=2,outer_wall_speed=90"
            .parse()
            .unwrap(),
    ])
    .unwrap();
    let changed = Job::prepare_profile(&mesh, SETTINGS, p, wall, motion.clone()).unwrap();
    assert!((changed.usage().length / base.usage().length - 1.4).abs() < 1e-5);
    assert!(changed.estimate().seconds > base.estimate().seconds);
    let code = changed.simulation_gcode();
    let expected = 2. / (2. * 0.2 * (0.4 - 0.2 * (1. - std::f64::consts::FRAC_PI_4)));
    for i in 0..10 {
        let target = if (2..6).contains(&i) { expected } else { 20. };
        assert!(
            feeds(&code, i, "Outer wall")
                .iter()
                .all(|v| (v - target).abs() < 0.001)
        );
    }
}

#[test]
fn local_percentages_follow_the_active_outer_speed_after_the_initial_layer() {
    let code = regional(
        "0,0.8,0.2,outer_wall_speed=48,small_perimeter_threshold=12,small_perimeter_speed=75%",
        Motion {
            first_speed: Some(16.),
            ..Default::default()
        },
    );
    for role in ["Outer wall", "Inner wall"] {
        assert_eq!(feeds(&code, 0, role), vec![16.; 4]);
        assert_eq!(feeds(&code, 2, role), vec![36.; 4]);
        assert_eq!(feeds(&code, 4, role), vec![20.; 4]);
    }
}

fn local_volume(x: [f64; 2], options: &[(&str, &str)]) -> orca_rust_core::mesh::InfillVolume {
    orca_rust_core::mesh::InfillVolume {
        faces: support::stock(2., false)
            .triangles()
            .iter()
            .map(|t| t.map(|[a, b, h]| [x[0] + a * (x[1] - x[0]) / 8., b, h]))
            .collect(),
        options: options
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

#[test]
fn local_volume_sparse_speed_overrides_z_and_flow_respects_gate() {
    use orca_rust_core::job::Role;
    let mut mesh = support::stock(2., false);
    mesh.set_layer_ranges(vec!["0.4,1.2,0.2,sparse_infill_speed=34".parse().unwrap()])
        .unwrap();
    let p = Process {
        density: 40,
        top: 0,
        bottom: 0,
        ..Process::default()
    };
    let wall = WallSettings::default();
    let job = |mesh: &orca_rust_core::mesh::Mesh, enabled| {
        Job::prepare_profile(
            mesh,
            SETTINGS,
            p,
            wall,
            Motion {
                other_ratios: enabled,
                ..Motion::default()
            },
        )
        .unwrap()
    };
    mesh.set_infill_volumes(vec![local_volume(
        [0., 4.],
        &[("sparse_infill_speed", "11")],
    )])
    .unwrap();
    let base = job(&mesh, true);
    mesh.set_infill_volumes(vec![
        local_volume([0., 4.], &[("sparse_infill_speed", "11")]),
        local_volume([0., 4.], &[("sparse_infill_flow_ratio", "1.5")]),
    ])
    .unwrap();
    let changed = job(&mesh, true);
    assert_eq!(
        job(&mesh, false).simulation_gcode(),
        base.simulation_gcode()
    );
    assert!(changed.usage().length > base.usage().length);
    assert_eq!(
        changed.distance(Role::OuterWall),
        base.distance(Role::OuterWall)
    );
    let code = changed.simulation_gcode();
    for i in 0..10 {
        let speeds = feeds(&code, i, "Sparse infill");
        assert!(
            speeds.contains(&11.) && speeds.contains(&if (2..6).contains(&i) { 34. } else { 20. }),
            "{i}: {speeds:?}"
        );
    }
}

#[test]
fn local_volume_full_cover_agrees_with_process_on_solid_faces_and_sparse_width() {
    let mut mesh = support::stock(2., false);
    let params = [
        ("sparse_infill_line_width", "0.5"),
        ("sparse_infill_speed", "31"),
        ("sparse_infill_flow_ratio", "0.86"),
        ("top_surface_speed", "12"),
        ("top_solid_infill_flow_ratio", "1.15"),
        ("top_surface_pattern", "rectilinear"),
        ("bottom_solid_infill_flow_ratio", "0.9"),
        ("bottom_surface_pattern", "concentric"),
        ("internal_solid_infill_speed", "26"),
        ("internal_solid_infill_flow_ratio", "1.21"),
        ("internal_solid_infill_line_width", "0.48"),
        ("top_surface_line_width", "0.52"),
        ("solid_infill_direction", "30"),
        ("top_layer_direction", "60"),
        ("bottom_layer_direction", "45"),
    ];
    let run = |mesh: &orca_rust_core::mesh::Mesh, opts: &[(&str, &str)]| {
        let mut profile=Profile::from_json(r#"{"set_other_flow_ratios":1,"sparse_infill_density":"35%","minimum_sparse_infill_area":0}"#).unwrap();
        for &(k, v) in opts {
            profile.put(k, v);
        }
        let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
        let (motion, ignored) = profile.apply(&mut s, &mut p, &mut w).unwrap();
        assert!(ignored.is_empty());
        Job::prepare_profile(mesh, s, p, w, motion).unwrap()
    };
    let reference = run(&mesh, &params);
    mesh.set_infill_volumes(vec![local_volume([-1., 9.], &params)])
        .unwrap();
    let job = run(&mesh, &[]);
    assert!(
        (job.usage().length - reference.usage().length).abs() < 0.0001,
        "{} / {}",
        job.usage().length,
        reference.usage().length
    );
    assert!((job.estimate().seconds - reference.estimate().seconds).abs() < 0.001);
    let (a, b) = (job.simulation_gcode(), reference.simulation_gcode());
    assert!(
        a == b,
        "{:?}",
        a.lines().zip(b.lines()).find(|(i, j)| i != j)
    );
}

#[test]
fn local_volume_rejects_bad_rates_and_incompatible_widths() {
    let mut mesh = support::stock(2., false);
    let initial = local_volume([0., 4.], &[("top_surface_speed", "19")]);
    mesh.set_infill_volumes(vec![initial.clone()]).unwrap();
    for field in [
        ("sparse_infill_speed", "-1"),
        ("top_surface_speed", "NaN"),
        ("internal_solid_infill_flow_ratio", "6"),
        ("bottom_surface_density", "0%"),
        ("top_surface_fill_order", "invalid"),
        ("bottom_layer_direction", "361"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![local_volume([0., 4.], &[field])])
                .is_err(),
            "{field:?}"
        );
    }
    assert_eq!(mesh.infill_volumes(), &[initial]);
    mesh.set_infill_volumes(vec![local_volume(
        [0., 4.],
        &[("top_surface_line_width", "0.1")],
    )])
    .unwrap();
    assert!(Job::prepare(&mesh, SETTINGS).is_err());
}

#[test]
fn local_volume_respects_volumetric_cap_and_first_layer_infill_speed() {
    let mut mesh = support::stock(2., false);
    mesh.set_infill_volumes(vec![local_volume(
        [0., 4.],
        &[
            ("sparse_infill_speed", "95"),
            ("sparse_infill_flow_ratio", "1.5"),
        ],
    )])
    .unwrap();
    let p = Process {
        density: 40,
        top: 0,
        bottom: 0,
        ..Process::default()
    };
    let m = Motion {
        other_ratios: true,
        max_flow: 2.,
        first_infill: Some(9.),
        ..Default::default()
    };
    let job = Job::prepare_profile(&mesh, SETTINGS, p, WallSettings::default(), m).unwrap();
    let code = job.simulation_gcode();
    assert!(feeds(&code, 0, "Sparse infill").iter().all(|v| *v == 9.));
    let expected = 2. / (1.5 * 0.2 * (0.4 - 0.2 * (1. - std::f64::consts::FRAC_PI_4)));
    for i in 1..10 {
        let speeds = feeds(&code, i, "Sparse infill");
        assert!(
            speeds.contains(&20.) && speeds.iter().any(|v| (*v - expected).abs() < 0.001),
            "{i} {speeds:?}"
        );
    }
}

#[test]
fn first_layer_width_takes_precedence_over_local_sparse_width() {
    use orca_rust_core::job::Role;
    let mut mesh = support::stock(2., false);
    mesh.set_infill_volumes(vec![local_volume(
        [0., 4.],
        &[("sparse_infill_line_width", "0.58")],
    )])
    .unwrap();
    let p = Process {
        density: 40,
        top: 0,
        bottom: 0,
        ..Default::default()
    };
    let m = Motion {
        first_width: Some(0.4),
        ..Default::default()
    };
    let job = Job::prepare_profile(&mesh, SETTINGS, p, WallSettings::default(), m).unwrap();
    let widths = |i: usize| {
        job.layers()[i]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Sparse)
            .map(|m| m.width)
            .collect::<Vec<_>>()
    };
    let first = widths(0);
    assert!(!first.is_empty() && first.iter().all(|w| *w == 0.4));
    let later = widths(2);
    assert!(later.contains(&0.4) && later.contains(&0.58));
}

#[test]
fn bridge_support_rings_follow_the_local_solid_speed() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut region = local_volume([-9., 0.], &[("internal_solid_infill_speed", "24")]);
    for point in region.faces.iter_mut().flatten() {
        point[1] = point[1] * 2.25 - 9.;
    }
    mesh.set_infill_volumes(vec![region]).unwrap();
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    for (key, value) in [
        ("filament_shrink", "100%"),
        ("filament_shrinkage_compensation_z", "100%"),
        ("initial_layer_line_width", "0.4"),
        ("internal_solid_infill_speed", "50"),
    ] {
        profile.put(key, value);
    }
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, _) = profile.apply(&mut s, &mut p, &mut w).unwrap();
    let job = Job::prepare_profile(&mesh, s, p, w, motion).unwrap();
    let speeds = feeds(&job.simulation_gcode(), 6, "Internal solid infill");
    assert!(speeds.contains(&24.) && speeds.contains(&50.), "{speeds:?}");
}
