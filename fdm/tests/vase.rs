mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::Mesh,
    profile::Profile,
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

fn slice(mesh: &Mesh, changes: Value) -> Result<Job, String> {
    let mut profile = Profile::from_json(include_str!("../examples/vase.json"))?;
    for (key, value) in changes.as_object().unwrap() {
        profile.edit(key, &value.to_string())?;
    }
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, ignored) = profile.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty());
    Job::prepare_profile(mesh, s, p, w, motion)
}

#[test]
fn rising_wall_is_continuous_even_with_layer_retraction_and_scarf_requested() {
    let mesh = support::stock(2., false);
    let job = slice(
        &mesh,
        json!({"wall_loops":4,"top_shell_layers":3,"sparse_infill_density":"35%",
        "retraction_length":0.8,"retract_when_changing_layer":1,"seam_slope_type":"external",
        "seam_gap":"20%","alternate_extra_wall":1}),
    )
    .unwrap();
    let layers = job.layers();
    assert_eq!(layers.len(), 11);
    assert!(layers[0].moves.iter().any(|m| m.role == Role::Bottom));
    assert!(layers[1].moves.iter().any(|m| m.role == Role::Top));
    assert_eq!(
        job.distance(Role::Sparse) + job.distance(Role::InnerWall),
        0.
    );
    let mut prev = layers[1].moves.last().unwrap().to;
    for (i, l) in layers.iter().enumerate().skip(2) {
        assert!(l.retractions.is_empty());
        let mut fraction = if i == 10 { 1. } else { 0. };
        for m in &l.moves {
            assert_eq!(m.from, prev);
            assert!(m.extrude && m.role == Role::OuterWall && !m.seam && m.scarf.is_none());
            let ramp = m.spiral.unwrap();
            assert_eq!(ramp.from, fraction);
            assert!(ramp.to >= fraction && ramp.to <= 1.);
            if i < 10 {
                assert!(ramp.to > fraction);
            }
            if (3..10).contains(&i) {
                assert_eq!(ramp.flow, 1.);
            }
            if i == 10 {
                assert_eq!(ramp.to, 1.);
            }
            fraction = ramp.to;
            prev = m.to;
        }
        assert_eq!(fraction, 1.);
    }
    assert_eq!(layers[9].z, layers[10].z);
    assert_eq!(layers[10].moves.last().unwrap().spiral.unwrap().flow, 0.3);
    let code = job.simulation_gcode();
    let spiral = code.split(";LAYER:2\n").nth(1).unwrap();
    assert!(spiral.starts_with("G1 Z0.400000"));
    assert!(!spiral.contains("start scarf"));
    // The only remaining pullback is the terminal one after the rim.
    assert_eq!(spiral.matches(" E-").count(), 1);
    // Orca keeps the requested scarf flag in metadata even in vase mode.
    let (motion, metadata) = spiral.split_once("; CONFIG_BLOCK_START\n").unwrap();
    assert!(motion.lines().last().unwrap().starts_with("G1 E-"));
    assert_eq!(
        metadata,
        "; has_scarf_joint_seam = 1\n; CONFIG_BLOCK_END\n\n"
    );
}

#[test]
fn flow_transitions_and_last_flat_turn_are_relative_only() {
    let mesh = support::stock(2., false);
    let job = slice(&mesh, json!({"use_relative_e_distances":0,"z_offset":0.17})).unwrap();
    assert_eq!(job.layers().len(), 10);
    let code = job.simulation_gcode();
    assert!(code.contains("M82"));
    assert!(code.contains(";LAYER:2\nG1 Z0.570000"));
    let mut z = 0.;
    let mut e = 0.;
    for line in code
        .split(";LAYER:2\n")
        .nth(1)
        .unwrap()
        .lines()
        .filter(|l| l.starts_with("G1 "))
    {
        for word in line.split_ascii_whitespace() {
            if let Some(v) = word.strip_prefix('Z') {
                let next: f64 = v.parse().unwrap();
                assert!(next >= z);
                z = next;
            }
            if let Some(v) = word.strip_prefix('E') {
                let next: f64 = v.parse().unwrap();
                assert!(next > e);
                e = next;
            }
        }
    }
    assert_eq!(z, 2.17);
    let simple = slice(
        &mesh,
        json!({"spiral_starting_flow_ratio":1,"spiral_finishing_flow_ratio":0}),
    )
    .unwrap();
    assert_eq!(
        simple.layers()[2]
            .moves
            .last()
            .unwrap()
            .spiral
            .unwrap()
            .flow,
        1.
    );
    assert_eq!(
        simple.layers()[10]
            .moves
            .last()
            .unwrap()
            .spiral
            .unwrap()
            .flow,
        0.
    );
    let single = slice(&mesh, json!({"bottom_shell_layers":9})).unwrap();
    assert_eq!(single.layers().len(), 10);
    assert_eq!(single.layers()[9].moves[0].spiral.unwrap().from, 0.);
}

#[test]
fn ramp_uses_actual_height_and_drops_holes_only_above_the_floor() {
    let mesh = support::stock(2.07, true);
    let job = slice(
        &mesh,
        json!({"initial_layer_print_height":0.25,"skirt_height":3,"skirt_loops":1}),
    )
    .unwrap();
    assert_eq!(
        job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.seam && m.role == Role::OuterWall)
            .count(),
        2
    );
    assert!(job.layers()[2].moves.iter().all(|m| m.spiral.is_none()));
    for l in &job.layers()[3..] {
        assert!(
            l.moves
                .iter()
                .all(|m| m.role == Role::OuterWall && m.spiral.is_some())
        );
        assert!(
            l.moves
                .iter()
                .all(|m| (m.to[0] - 14.).abs().max((m.to[1] - 14.).abs()) > 3.79)
        );
    }
    let last = job.layers().len() - 2;
    assert!((job.layers()[last].thickness - 0.02).abs() < 1e-6);
    assert!(job.simulation_gcode().contains("Z2.070000"));
}

#[test]
fn smooth_turns_use_the_unsmoothed_preceding_surface_and_a_nozzle_relative_limit() {
    let faces = support::stock(4., false)
        .triangles()
        .iter()
        .map(|t| t.map(|[x, y, z]| [x + (4. - x) * z / 8., y + (4. - y) * z / 8., z]))
        .collect();
    let mesh = support::from_faces(faces);
    let plain = slice(&mesh, json!({"spiral_mode_smooth":false})).unwrap();
    let limited = slice(&mesh, json!({"spiral_mode_max_xy_smoothing":"12.5%"})).unwrap();
    assert_eq!(plain.simulation_gcode(), limited.simulation_gcode());
    let smooth = slice(&mesh, json!({"spiral_mode_max_xy_smoothing":"50%"})).unwrap();
    let mm = slice(&mesh, json!({"spiral_mode_max_xy_smoothing":0.2})).unwrap();
    assert_eq!(smooth.simulation_gcode(), mm.simulation_gcode());
    assert_ne!(smooth.simulation_gcode(), plain.simulation_gcode());
    for (a, b) in smooth.layers()[3..].iter().zip(&plain.layers()[3..]) {
        assert_eq!(a.moves.last().unwrap().to, b.moves.last().unwrap().to);
        for (u, v) in a.moves.iter().zip(&b.moves) {
            assert!((u.to[0] - v.to[0]).hypot(u.to[1] - v.to[1]) <= 0.2);
        }
    }
}

#[test]
fn incompatible_vase_profiles_are_rejected_without_overwriting_settings() {
    for change in [
        json!({"spiral_mode_smooth":"yes"}),
        json!({"spiral_starting_flow_ratio":1.1}),
        json!({"spiral_finishing_flow_ratio":-0.01}),
        json!({"spiral_mode_max_xy_smoothing":"1001%"}),
        json!({"spiral_mode_max_xy_smoothing":-1}),
        json!({"enable_support":1}),
        json!({"raft_layers":3}),
        json!({"enforce_support_layers":1}),
    ] {
        let mut profile = Profile::from_json(include_str!("../examples/vase.json")).unwrap();
        for (key, value) in change.as_object().unwrap() {
            profile.edit(key, &value.to_string()).unwrap();
        }
        let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
        assert!(profile.apply(&mut s, &mut p, &mut w).is_err(), "{change}");
        assert_eq!(p.density, 100);
        assert_eq!(w, WallSettings::default());
    }
}

#[test]
fn flat_rim_does_not_repeat_layer_hooks_or_allow_an_extra_pause() {
    let mesh = support::stock(2., false);
    let hooks = json!({"before_layer_change_gcode":"; BEFORE {total_layer_count}",
                       "layer_change_gcode":"; AFTER {layer_num} {total_layer_count} {layer_z}"});
    let code = slice(&mesh, hooks.clone()).unwrap().simulation_gcode();
    assert_eq!(code.matches("; BEFORE 10").count(), 10);
    assert_eq!(code.matches("; AFTER ").count(), 10);
    assert!(code.contains("; AFTER 9 10 2\n"));
    let rim = code.split_once(";LAYER:10\n").unwrap().1;
    assert!(!rim.contains("; BEFORE") && !rim.contains("; AFTER"));
    assert!(
        slice(
            &mesh,
            json!({"machine_pause_gcode":"M0","pause_layers":[11]})
        )
        .is_err()
    );
    let mut absolute = hooks;
    absolute["use_relative_e_distances"] = json!(0);
    let code = slice(&mesh, absolute).unwrap().simulation_gcode();
    assert_eq!(code.matches("; AFTER ").count(), 10);
}
