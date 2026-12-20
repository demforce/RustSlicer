mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::{InfillVolume, Mesh},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};

const SETTINGS: Settings = Settings {
    volume: Volume {
        x: 100.,
        y: 100.,
        z: 100.,
    },
    position: [20., 20.],
    height: 0.2,
    width: 0.4,
};

fn region(x: [f64; 2], params: &[(&str, &str)]) -> InfillVolume {
    InfillVolume {
        faces: support::frame(2., -8., 8., None)
            .triangles()
            .iter()
            .map(|t| t.map(|[a, b, h]| [x[0] + (a + 8.) * (x[1] - x[0]) / 16., b, h]))
            .collect(),
        options: params
            .iter()
            .map(|&(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
    }
}
fn run(mesh: &Mesh, opts: &[(&str, &str)]) -> Result<Job, String> {
    let mut profile = Profile::from_json(include_str!("../examples/material.json"))?;
    for (k, v) in [
        ("filament_shrink", "100%"),
        ("filament_shrinkage_compensation_z", "100%"),
        ("initial_layer_line_width", "0.4"),
        ("outer_wall_speed", "40"),
        ("inner_wall_speed", "40"),
        ("top_shell_layers", "0"),
        ("bottom_shell_layers", "0"),
    ] {
        profile.put(k, v);
    }
    for &(k, v) in opts {
        profile.put(k, v);
    }
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (m, ignored) = profile.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty(), "{ignored:?}");
    Job::prepare_profile(mesh, s, p, w, m)
}

#[test]
fn equivalent_profiles_do_not_add_internal_walls() {
    let mut mesh = support::frame(2., -8., 8., None);
    let common = run(&mesh, &[]).unwrap().simulation_gcode();
    let left = region([-8., 0.], &[("wall_loops", "3")]);
    for volumes in [
        vec![region(
            [-8., 0.],
            &[("wall_loops", "2"), ("inner_wall_speed", "40")],
        )],
        vec![left.clone(), region([-8., 0.], &[("wall_loops", "2")])],
        vec![region([9., 15.], &[("wall_loops", "4")])],
    ] {
        mesh.set_infill_volumes(volumes).unwrap();
        assert!(run(&mesh, &[]).unwrap().simulation_gcode() == common);
    }
    let three = run(&support::frame(2., -8., 8., None), &[("wall_loops", "3")]).unwrap();
    mesh.set_infill_volumes(vec![left, region([0., 8.], &[("wall_loops", "3")])])
        .unwrap();
    assert!(run(&mesh, &[]).unwrap().simulation_gcode() == three.simulation_gcode());
}

#[test]
fn full_volume_respects_first_width_order_and_perimeter_rates() {
    for mode in ["classic", "arachne"] {
        let mut mesh = support::frame(2., -8., 8., None);
        let mut params = vec![
            ("wall_loops", "3"),
            ("outer_wall_line_width", "0.5"),
            ("inner_wall_line_width", "115%"),
            ("outer_wall_speed", "23"),
            ("inner_wall_speed", "37"),
            ("wall_direction", "cw"),
            ("wall_sequence", "outer wall/inner wall"),
            ("is_infill_first", "1"),
        ];
        mesh.set_infill_volumes(vec![region([-9., 9.], &params)])
            .unwrap();
        let actual = run(&mesh, &[("wall_generator", mode)]).unwrap();
        params.push(("wall_generator", mode));
        let base = run(&support::frame(2., -8., 8., None), &params).unwrap();
        let (a, b) = (actual.simulation_gcode(), base.simulation_gcode());
        assert!(
            a == b,
            "{mode} {:?}",
            a.lines().zip(b.lines()).find(|(a, b)| a != b)
        );
    }
}

#[test]
fn walls_split_only_on_intersecting_layers_and_run_at_local_speeds() {
    let mut mesh = support::frame(2., -8., 8., None);
    let baseline = run(&mesh, &[]).unwrap();
    let mut mask = region(
        [-9., 0.],
        &[
            ("outer_wall_speed", "22"),
            ("wall_loops", "3"),
            ("sparse_infill_density", "40%"),
        ],
    );
    for v in mask.faces.iter_mut().flatten() {
        v[2] = v[2] * 0.6 + 0.4;
    }
    mesh.set_infill_volumes(vec![mask]).unwrap();
    let job = run(&mesh, &[]).unwrap();
    let code = job.simulation_gcode();
    for (i, layer) in code.split(";LAYER:").skip(1).enumerate() {
        let distance = |job: &Job| {
            job.layers()[i]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::OuterWall)
                .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
                .sum::<f64>()
        };
        let split = (2..8).contains(&i);
        assert_eq!(
            distance(&job) > distance(&baseline) + 20.,
            split,
            "layer {i}"
        );
        assert_eq!(layer.contains(" F1320"), split, "layer {i}");
        if split {
            assert!(layer.contains(" F2400"));
        }
    }
}

#[test]
fn invalid_local_wall_parameters_are_rejected() {
    let mut mesh = support::stock(2., false);
    for invalid in [
        ("wall_loops", "11"),
        ("wall_loops", "0"),
        ("wall_direction", "bad"),
        ("outer_wall_speed", "-1"),
        ("inner_wall_line_width", "NaN"),
        ("alternate_extra_wall", "2"),
        ("small_perimeter_threshold", "-1"),
        ("scarf_angle_threshold", "181"),
        ("seam_gap", "-0.1"),
        ("seam_slope_type", "bad"),
        ("seam_slope_start_height", "NaN"),
        ("scarf_joint_speed", "0"),
        ("scarf_joint_flow_ratio", "2.1"),
        ("seam_slope_steps", "0"),
        ("scarf_overhang_threshold", "101%"),
        ("staggered_inner_seams", "1"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([-1., 4.], &[invalid])])
                .is_err(),
            "{invalid:?}"
        );
    }
    mesh.set_infill_volumes(vec![region([-1., 4.], &[("outer_wall_line_width", "0.1")])])
        .unwrap();
    assert!(run(&mesh, &[]).is_err());
}

#[test]
fn tilted_touching_regions_leave_no_submicron_wall() {
    let model =
        orca_rust_core::mesh::Model::from_3mf(include_bytes!("../examples/local-walls-touch.3mf"))
            .unwrap();
    let oriented = model.mesh.oriented(model.pose).unwrap().unwrap();
    for mode in ["classic", "arachne"] {
        let options = [("wall_generator", mode)];
        let actual = run(&oriented, &options).unwrap();
        let mut reference = oriented.clone();
        reference.set_infill_volumes(vec![]).unwrap();
        let base = run(&reference, &[options[0], ("wall_loops", "3")]).unwrap();
        for role in [Role::OuterWall, Role::InnerWall] {
            assert!((actual.distance(role) - base.distance(role)).abs() < 0.001);
        }
    }
}

#[test]
fn compatible_settings_do_not_create_boundaries_but_apply_to_whole_parts() {
    let mut mesh = support::stock(2., false);
    let params = [
        ("alternate_extra_wall", "1"),
        ("small_perimeter_threshold", "12"),
        ("precise_outer_wall", "0"),
    ];
    let base = run(&mesh, &[]).unwrap().simulation_gcode();
    let expected = run(&mesh, &params).unwrap().simulation_gcode();
    assert!(base != expected);
    mesh.set_infill_volumes(vec![region([-1., 4.], &params)])
        .unwrap();
    assert!(run(&mesh, &[]).unwrap().simulation_gcode() == base);
    mesh.set_infill_volumes(vec![region([-1., 9.], &params)])
        .unwrap();
    assert!(run(&mesh, &[]).unwrap().simulation_gcode() == expected);
}

#[test]
fn alternating_walls_use_the_next_layers_actual_roof_opening() {
    let mut mesh = support::frame(2., -8., 8., None);
    let params = [
        ("top_shell_layers", "3"),
        ("bottom_shell_layers", "3"),
        ("alternate_extra_wall", "1"),
    ];
    let expected = run(&mesh, &params).unwrap();
    mesh.set_infill_volumes(vec![region([-9., 9.], &params[2..])])
        .unwrap();
    let actual = run(&mesh, &params[..2]).unwrap();
    let rings = |job: &Job| {
        job.layers()[6]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Solid)
            .count()
    };
    assert_eq!(rings(&expected), 0);
    assert_eq!(rings(&actual), rings(&expected));
    assert!((actual.usage().length - expected.usage().length).abs() < 0.001);
}

#[test]
fn narrow_ring_shares_bridge_clearance_with_the_inner_pocket() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut pocket = region([-4., 4.], &[("wall_loops", "1")]);
    for v in pocket.faces.iter_mut().flatten() {
        v[1] *= 0.5;
    }
    mesh.set_infill_volumes(vec![pocket]).unwrap();
    let job = run(
        &mesh,
        &[
            ("top_shell_layers", "3"),
            ("bottom_shell_layers", "3"),
            ("wall_generator", "classic"),
        ],
    )
    .unwrap();
    let roof = &job.layers()[7].moves;
    assert!(!roof.iter().any(|m| m.extrude && m.role == Role::Solid));
    // OrcaSlicer 2.5.4 prints the central patch and the surrounding ring.
    assert!((job.distance(Role::InternalBridge) / 394.92 - 1.).abs() < 0.01);
}

#[test]
fn wall_ratios_require_the_flow_switch_and_a_distinct_perimeter_region() {
    let mut mesh = support::stock(2., false);
    let params = [
        ("outer_wall_flow_ratio", "1.4"),
        ("inner_wall_flow_ratio", "1.15"),
    ];
    let enabled = [("set_other_flow_ratios", "1")];
    let base = run(&mesh, &enabled).unwrap();
    mesh.set_infill_volumes(vec![region([-1., 4.], &params)])
        .unwrap();
    assert!(run(&mesh, &enabled).unwrap().simulation_gcode() == base.simulation_gcode());
    mesh.set_infill_volumes(vec![region([-1., 9.], &params)])
        .unwrap();
    let changed = run(&mesh, &enabled).unwrap();
    assert!(changed.usage().length > base.usage().length * 1.1);
    assert!((run(&mesh, &[]).unwrap().usage().length - base.usage().length).abs() < 0.0001);
    assert_eq!(
        changed.distance(Role::OuterWall),
        base.distance(Role::OuterWall)
    );
    let local = region([-1., 4.], &[("outer_wall_speed", "21")]);
    let mut flow = local.clone();
    flow.options
        .insert("outer_wall_flow_ratio".into(), "1.3".into());
    mesh.set_infill_volumes(vec![local]).unwrap();
    let separate = run(&mesh, &enabled).unwrap();
    mesh.set_infill_volumes(vec![flow]).unwrap();
    let changed = run(&mesh, &enabled).unwrap();
    assert!(changed.usage().length > separate.usage().length);
    assert_eq!(
        changed.distance(Role::OuterWall),
        separate.distance(Role::OuterWall)
    );
}

#[test]
fn overlap_matches_the_process_when_full_and_splits_the_wall_when_partial() {
    let mut mesh = support::frame(2., -8., 8., None);
    let caps = [("top_shell_layers", "3"), ("bottom_shell_layers", "3")];
    let params = [
        ("infill_wall_overlap", "38%"),
        ("top_bottom_infill_wall_overlap", "44%"),
        ("filter_out_gap_fill", "2.1"),
    ];
    let reference = run(&mesh, &[caps.as_slice(), &params].concat()).unwrap();
    mesh.set_infill_volumes(vec![region([-9., 9.], &params)])
        .unwrap();
    assert!(run(&mesh, &caps).unwrap().simulation_gcode() == reference.simulation_gcode());
    mesh.set_infill_volumes(vec![region([-9., 0.], &params[..1])])
        .unwrap();
    assert!(
        run(&mesh, &caps).unwrap().distance(Role::OuterWall)
            > reference.distance(Role::OuterWall) * 1.4
    );
}

#[test]
fn local_ironing_reaches_the_requested_half_without_changing_walls() {
    let mut mesh = support::frame(2., -8., 8., None);
    let caps = [("top_shell_layers", "3"), ("bottom_shell_layers", "3")];
    let base = run(&mesh, &caps).unwrap();
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[
            ("ironing_type", "topmost"),
            ("ironing_spacing", "0.2"),
            ("ironing_speed", "17"),
            ("ironing_flow", "18%"),
            ("ironing_inset", "0.5"),
        ],
    )])
    .unwrap();
    let job = run(&mesh, &caps).unwrap();
    assert_eq!(
        job.distance(Role::OuterWall),
        base.distance(Role::OuterWall)
    );
    assert!(job.distance(Role::Ironing) > 500.);
    assert!(job.usage().length > base.usage().length);
    for (i, l) in job.layers().iter().enumerate() {
        for m in l.moves.iter().filter(|m| m.role == Role::Ironing) {
            assert_eq!(i, 9);
            assert!(m.from[0] <= 20.0001 && m.to[0] <= 20.0001);
        }
    }
    assert!(
        job.simulation_gcode()
            .split_once(";TYPE:Ironing")
            .unwrap()
            .1
            .contains(" F1020")
    );
}

#[test]
fn whole_part_ironing_preserves_process_geometry_and_filament_priority() {
    let mut mesh = support::stock(2., false);
    let mut opts = vec![("top_shell_layers", "3"), ("bottom_shell_layers", "3")];
    let iron = [
        ("ironing_type", "solid"),
        ("ironing_pattern", "concentric"),
        ("ironing_speed", "21"),
        ("ironing_spacing", "0.2"),
        ("ironing_flow", "18%"),
        ("ironing_inset", "0.4"),
    ];
    let mut local = mesh.clone();
    local
        .set_infill_volumes(vec![region([-1., 9.], &iron)])
        .unwrap();
    let reference = run(&mesh, &[opts.as_slice(), &iron].concat()).unwrap();
    let actual = run(&local, &opts).unwrap();
    assert!(actual.distance(Role::Ironing) > 0.);
    assert!(actual.simulation_gcode() == reference.simulation_gcode());
    opts.extend([
        ("filament_ironing_speed", "15"),
        ("filament_ironing_spacing", "0.17"),
        ("filament_ironing_flow", "13%"),
        ("filament_ironing_inset", "0.5"),
    ]);
    mesh.set_infill_volumes(vec![region([-1., 9.], &iron[..2])])
        .unwrap();
    assert!(
        run(&local, &opts).unwrap().simulation_gcode()
            == run(&mesh, &opts).unwrap().simulation_gcode()
    );
}

#[test]
fn invalid_local_finishing_options_are_atomic() {
    let mut mesh = support::stock(2., false);
    let ok = region([-1., 4.], &[("ironing_type", "top")]);
    mesh.set_infill_volumes(vec![ok.clone()]).unwrap();
    for invalid in [
        ("bridge_angle", "-1"),
        ("bridge_speed", "0"),
        ("bridge_flow", "NaN"),
        ("internal_bridge_flow", "0"),
        ("internal_bridge_speed", "-5%"),
        ("internal_bridge_angle", "200"),
        ("bridge_density", "130%"),
        ("bridge_line_width", "105%"),
        ("detect_overhang_wall", "maybe"),
        ("overhang_3_4_speed", "-5"),
        ("filter_out_gap_fill", "-1"),
        ("outer_wall_flow_ratio", "NaN"),
        ("inner_wall_flow_ratio", "0"),
        ("gap_fill_flow_ratio", "4"),
        ("top_bottom_infill_wall_overlap", "101%"),
        ("ironing_speed", "0"),
        ("ironing_spacing", "0"),
        ("ironing_angle_fixed", "abc"),
        ("ironing_inset", "-1"),
        ("ironing_flow", "101%"),
        ("overhang_reverse_threshold", "-1%"),
        ("min_width_top_surface", "-1"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([-1., 9.], &[invalid])])
                .is_err(),
            "{invalid:?}"
        );
        assert_eq!(mesh.infill_volumes(), std::slice::from_ref(&ok));
    }
}

#[test]
fn solid_ironing_starts_at_initial_infill_speed() {
    let mut mesh = support::stock(2., false);
    mesh.set_infill_volumes(vec![region(
        [-1., 9.],
        &[("ironing_type", "solid"), ("ironing_speed", "19")],
    )])
    .unwrap();
    let job = run(
        &mesh,
        &[
            ("top_shell_layers", "3"),
            ("bottom_shell_layers", "3"),
            ("initial_layer_infill_speed", "28"),
        ],
    )
    .unwrap();
    let code = job.simulation_gcode();
    let mut layers = code.split(";LAYER:").skip(1);
    for expected in [" F1680", " F1140"] {
        let pass = layers
            .next()
            .unwrap()
            .split_once(";TYPE:Ironing")
            .unwrap()
            .1;
        let line = pass
            .lines()
            .find(|line| line.starts_with("G1 ") && line.contains(" E") && line.contains(" X"))
            .unwrap();
        assert!(line.contains(expected), "{line}");
    }
}

#[test]
fn reverse_only_inner_walls_inside_a_modifier() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[
            ("overhang_reverse", "1"),
            ("overhang_reverse_threshold", "0%"),
            ("overhang_reverse_internal_only", "1"),
        ],
    )])
    .unwrap();
    let job = run(&mesh, &[("wall_loops", "2")]).unwrap();
    for left in [true, false] {
        for role in [Role::OuterWall, Role::InnerWall] {
            let winding = |layer: usize| {
                let area = job.layers()[layer]
                    .moves
                    .iter()
                    .filter(|m| m.role == role && (m.from[0] + m.to[0] < 40.) == left)
                    .map(|m| m.from[0] * m.to[1] - m.from[1] * m.to[0])
                    .sum::<f64>();
                assert!(area.abs() > 100.);
                area.is_sign_positive()
            };
            for i in 1..10 {
                assert_eq!(
                    winding(i) != winding(0),
                    left && role == Role::InnerWall && i % 2 == 1
                );
            }
        }
    }
}

#[test]
fn full_scarf_volume_matches_the_process_including_rate_and_gap() {
    let base = support::frame(2., -8., 8., Some((-3., 3.)));
    let mut mesh = base.clone();
    let mut params = vec![
        ("seam_slope_type", "all"),
        ("seam_gap", "0.05"),
        ("seam_slope_inner_walls", "1"),
        ("seam_slope_steps", "12"),
        ("seam_slope_start_height", "25%"),
        ("seam_slope_min_length", "7"),
        ("seam_slope_conditional", "0"),
        ("seam_slope_entire_loop", "0"),
        ("scarf_angle_threshold", "120"),
        ("scarf_overhang_threshold", "25%"),
        ("scarf_joint_speed", "45%"),
        ("scarf_joint_flow_ratio", "0.85"),
    ];
    mesh.set_infill_volumes(vec![region([-9., 9.], &params)])
        .unwrap();
    for mode in ["classic", "arachne"] {
        let local = run(&mesh, &[("wall_generator", mode)]).unwrap();
        let code = local.simulation_gcode();
        assert!(code.contains("; has_scarf_joint_seam = 1"));
        assert!(code.contains(" F1080."));
        assert!(local.layers()[0].moves.iter().all(|m| m.scarf.is_none()));
        assert!(
            local.layers()[1]
                .moves
                .iter()
                .any(|m| m.role == Role::InnerWall && m.scarf.is_some())
        );
        params.push(("wall_generator", mode));
        let expected = run(&base, &params).unwrap().simulation_gcode();
        params.pop();
        assert!(
            code == expected,
            "{mode} {:?}",
            code.lines().zip(expected.lines()).find(|(a, b)| a != b)
        );
    }
}

#[test]
fn height_scarf_and_volume_override_are_confined_to_their_intersection() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_layer_ranges(vec!["0.4,1.4,0.2,seam_slope_type=external,seam_slope_min_length=6,seam_slope_start_height=0.06,scarf_joint_speed=13".parse().unwrap()]).unwrap();
    mesh.set_infill_volumes(vec![region([-9., 0.], &[("seam_slope_type", "none")])])
        .unwrap();
    let job = run(&mesh, &[]).unwrap();
    let code = job.simulation_gcode();
    assert!(code.contains("; has_scarf_joint_seam = 1"));
    for (i, (layer, gcode)) in job
        .layers()
        .iter()
        .zip(code.split(";LAYER:").skip(1))
        .enumerate()
    {
        let active = (2..7).contains(&i);
        let mut slopes = layer.moves.iter().filter(|m| m.scarf.is_some()).peekable();
        assert_eq!(slopes.peek().is_some(), active, "{i}");
        assert_eq!(gcode.contains(" F780."), active, "{i}");
        if active {
            assert!((slopes.peek().unwrap().scarf.unwrap().from - 0.3).abs() < 1e-5);
            assert!(slopes.all(|m| m.from[0] > 20. && m.to[0] > 20. && m.role == Role::OuterWall));
        }
    }
}

#[test]
fn seam_gap_alone_preserves_shared_walls_but_scarf_rate_splits_them() {
    let mut mesh = support::frame(2., -8., 8., None);
    let common = run(&mesh, &[]).unwrap().simulation_gcode();
    mesh.set_infill_volumes(vec![region([-9., 0.], &[("seam_gap", "30%")])])
        .unwrap();
    assert!(run(&mesh, &[]).unwrap().simulation_gcode() == common);
    for key in ["scarf_joint_speed", "scarf_joint_flow_ratio"] {
        let value = if key.ends_with("speed") { "15" } else { "0.75" };
        mesh.set_infill_volumes(vec![region([-9., 0.], &[(key, value)])])
            .unwrap();
        let job = run(&mesh, &[]).unwrap();
        for layer in job.layers() {
            assert_eq!(
                layer
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::OuterWall && m.seam)
                    .count(),
                2
            );
            assert!(layer.moves.iter().all(|m| m.scarf.is_none()));
        }
    }
}

#[test]
fn tilted_belt_disables_the_drop_even_when_a_volume_enables_it() {
    let mut mesh = support::frame(2., -8., 8., None);
    let params = [
        ("belt_printer", "1"),
        ("belt_slice_rotation", "none"),
        ("seam_slope_type", "all"),
    ];
    let belt = run(&mesh, &params).unwrap();
    assert!(
        belt.layers()
            .iter()
            .flat_map(|l| &l.moves)
            .all(|m| m.scarf.is_none())
    );
    mesh.set_infill_volumes(vec![region([-9., 9.], &[("seam_slope_type", "external")])])
        .unwrap();
    let local = run(&mesh, &params[..2]).unwrap();
    assert!(
        local
            .layers()
            .iter()
            .flat_map(|l| &l.moves)
            .all(|m| m.scarf.is_none())
    );
}

#[test]
fn classic_scarf_reaches_the_corner_of_a_square_bore() {
    let mut mesh = support::frame(2., -8., 8., Some((-3., 3.)));
    mesh.set_infill_volumes(vec![region(
        [-9., 9.],
        &[
            ("seam_slope_type", "all"),
            ("seam_slope_min_length", "6"),
            ("seam_slope_steps", "6"),
        ],
    )])
    .unwrap();
    let job = run(&mesh, &[("wall_generator", "classic"), ("seam_gap", "10%")]).unwrap();
    for layer in &job.layers()[1..] {
        let ramp: f64 = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::OuterWall && m.scarf.is_some_and(|s| s.to > s.from))
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum();
        assert!((ramp - (6. + 6.4 - 0.16)).abs() < 1e-5, "{ramp}");
    }
}

#[test]
fn texture_is_local_without_a_wall_at_the_modifier_boundary() {
    for mode in ["classic", "arachne"] {
        let mut mesh = support::frame(2., -8., 8., None);
        mesh.set_infill_volumes(vec![region(
            [-9., 0.],
            &[("fuzzy_skin", "external"), ("fuzzy_skin_thickness", "0.1")],
        )])
        .unwrap();
        let job = run(&mesh, &[("wall_generator", mode), ("seam_gap", "0%")]).unwrap();
        for (i, l) in job.layers().iter().enumerate() {
            let outer: Vec<_> = l
                .moves
                .iter()
                .filter(|m| m.role == Role::OuterWall)
                .collect();
            assert_eq!(outer.iter().filter(|m| m.seam).count(), 1);
            let mut varied = 0;
            for m in &outer {
                let [x, y] = m.to;
                let d = (x - 20.).abs().max((y - 20.).abs());
                assert!((d - 7.8).abs() <= 0.10001, "{mode} {d}");
                if x > 20. || i == 0 {
                    assert!((d - 7.8).abs() < 1e-5, "{mode} {x} {y}");
                }
                if (d - 7.8).abs() > 1e-4 {
                    varied += 1;
                }
            }
            assert_eq!(varied > 70, i > 0, "{mode} {i} {varied}");
            assert_eq!(
                l.moves.iter().filter(|m| m.role == Role::InnerWall).count(),
                4
            );
        }
    }
}

#[test]
fn matching_texture_effects_keep_one_sampling_grid_across_the_seam() {
    let base = support::frame(2., -8., 8., None);
    let params = [
        ("fuzzy_skin", "external"),
        ("fuzzy_skin_noise_type", "perlin"),
        ("fuzzy_skin_scale", "1.5"),
        ("fuzzy_skin_mode", "combined"),
        ("fuzzy_skin_persistence", "0.4"),
        ("fuzzy_skin_octaves", "3"),
    ];
    let expected = run(&base, &params).unwrap().simulation_gcode();
    let mut mesh = base.clone();
    let mut right = params;
    right[0] = ("fuzzy_skin", "all");
    for volumes in [
        vec![region([-9., 9.], &params)],
        vec![region([-9., 0.], &params), region([0., 9.], &right)],
        vec![
            region([-9., 9.], &params),
            region([-3., 2.], &[("fuzzy_skin", "disabled_fuzzy")]),
            region([-3., 2.], &[("fuzzy_skin", "external")]),
        ],
    ] {
        mesh.set_infill_volumes(volumes).unwrap();
        let g = run(&mesh, &[]).unwrap().simulation_gcode();
        assert!(
            expected == g,
            "{:?}",
            expected.lines().zip(g.lines()).find(|(a, b)| a != b)
        );
    }
}

#[test]
fn texture_range_inherits_noise_and_a_later_volume_can_restore_a_smooth_strip() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_layer_ranges(vec!["0.4,1.6,0.2,fuzzy_skin=allwalls,fuzzy_skin_thickness=0.1,fuzzy_skin_noise_type=ripple,fuzzy_skin_ripples_per_layer=8,fuzzy_skin_layers_between_ripple_offset=3,fuzzy_skin_ripple_offset=20%".parse().unwrap()]).unwrap();
    let opts = [("sparse_infill_density", "0%")];
    let base = run(&mesh, &opts).unwrap();
    let outer = |job: &Job, i: usize| {
        job.layers()[i]
            .moves
            .iter()
            .filter(|m| m.role == Role::OuterWall)
            .map(|m| m.to)
            .collect::<Vec<_>>()
    };
    assert_ne!(outer(&base, 2), outer(&base, 4));
    mesh.set_infill_volumes(vec![
        region([-9., 0.], &[("fuzzy_skin_point_distance", "0.15")]),
        region([-3., 3.], &[("fuzzy_skin", "disabled_fuzzy")]),
    ])
    .unwrap();
    let job = run(&mesh, &opts).unwrap();
    for i in 0..10 {
        let wall = outer(&job, i);
        assert_eq!(wall.len() > 150, (2..8).contains(&i));
        assert!(wall.iter().all(|p| (p[0] - 20.).abs() >= 2.9999));
        if (2..8).contains(&i) {
            let left = wall.iter().filter(|p| p[0] < 17.).count();
            let right = wall.iter().filter(|p| p[0] > 23.).count();
            assert!(left > right * 3 / 2 && right > 60, "{left} {right}");
        }
    }
}

#[test]
fn invalid_local_texture_does_not_replace_a_valid_mask() {
    let mut mesh = support::frame(2., -8., 8., None);
    let original = region([-9., 0.], &[("fuzzy_skin", "hole")]);
    mesh.set_infill_volumes(vec![original.clone()]).unwrap();
    for invalid in [
        ("fuzzy_skin", "bad"),
        ("fuzzy_skin_point_distance", "0"),
        ("fuzzy_skin_thickness", "NaN"),
        ("fuzzy_skin_mode", "bad"),
        ("fuzzy_skin_noise_type", "bad"),
        ("fuzzy_skin_ripple_offset", "120%"),
        ("fuzzy_skin_octaves", "0"),
        ("fuzzy_skin_layers_between_ripple_offset", "0"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([0., 9.], &[invalid])])
                .is_err()
        );
        assert_eq!(mesh.infill_volumes(), std::slice::from_ref(&original));
    }
}

#[test]
fn ripple_on_half_a_closed_wall_never_extrudes_across_the_middle() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[
            ("fuzzy_skin", "external"),
            ("fuzzy_skin_noise_type", "ripple"),
            ("fuzzy_skin_ripples_per_layer", "9"),
            ("fuzzy_skin_ripple_offset", "25%"),
            ("fuzzy_skin_layers_between_ripple_offset", "2"),
            ("fuzzy_skin_thickness", "0.12"),
        ],
    )])
    .unwrap();
    for mode in ["classic", "arachne"] {
        let job = run(
            &mesh,
            &[("wall_generator", mode), ("sparse_infill_density", "0%")],
        )
        .unwrap();
        for l in &job.layers()[1..] {
            let outer: Vec<_> = l
                .moves
                .iter()
                .filter(|m| m.role == Role::OuterWall)
                .collect();
            assert!(outer.len() > 90);
            for m in outer {
                let x = (m.from[0] + m.to[0]) * 0.5;
                let y = (m.from[1] + m.to[1]) * 0.5;
                assert!(
                    (x - 20.).abs().max((y - 20.).abs()) > 7.5,
                    "{mode}: {x} {y}"
                );
            }
        }
    }
}

#[test]
fn local_texture_checks_plate_bounds_and_can_start_on_the_first_layer() {
    let mut mesh = support::frame(2., -8., 8., None);
    let params = [
        ("fuzzy_skin", "external"),
        ("fuzzy_skin_first_layer", "1"),
        ("fuzzy_skin_thickness", "1"),
    ];
    mesh.set_infill_volumes(vec![region([-9., 0.], &params)])
        .unwrap();
    let s = Settings {
        position: [8., 20.],
        ..SETTINGS
    };
    let err = Job::prepare_configured(&mesh, s, Process::default(), WallSettings::default())
        .err()
        .unwrap();
    assert!(err.contains("fuori volume"), "{err}");
    let job = run(&mesh, &[]).unwrap();
    assert!(
        job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.role == Role::OuterWall)
            .count()
            > 60
    );
}

#[test]
fn advanced_infill_inherits_settings_even_when_the_pattern_is_selected_later() {
    let params = [
        ("skin_infill_depth", "1.5"),
        ("infill_lock_depth", "0.25"),
        ("skin_infill_density", "40%"),
        ("skeleton_infill_density", "15%"),
        ("skin_infill_line_width", "125%"),
        ("skeleton_infill_line_width", "0.36"),
        ("sparse_infill_smooth_factor", "65%"),
        ("infill_complete_top", "1"),
    ];
    let mut mesh = support::frame(2., -8., 8., None);
    let common = run(&mesh, &[]).unwrap();
    mesh.set_infill_volumes(vec![region([-9., 0.], &params)])
        .unwrap();
    assert!(run(&mesh, &[]).unwrap().simulation_gcode() == common.simulation_gcode());
    for name in ["lockedzag", "3dhoneycomb", "honeycomb"] {
        let pattern = [("sparse_infill_pattern", name)];
        let base = support::frame(2., -8., 8., None);
        let reference = run(&base, &[params.as_slice(), &pattern].concat()).unwrap();
        assert!(reference.simulation_gcode() != run(&base, &pattern).unwrap().simulation_gcode());
        mesh.set_infill_volumes(vec![
            region([-9., 0.], &params),
            region([0., 9.], &params),
            region([-9., 9.], &pattern),
        ])
        .unwrap();
        assert!(
            run(&mesh, &[]).unwrap().simulation_gcode() == reference.simulation_gcode(),
            "{name}"
        );
    }
}

#[test]
fn local_locked_width_preserves_the_shared_core_and_splits_crossing_beads() {
    let mut mesh = support::frame(2., -8., 8., None);
    let settings = [
        ("sparse_infill_pattern", "lockedzag"),
        ("infill_anchor_max", "0"),
    ];
    let base = run(&mesh, &settings).unwrap();
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[
            ("skin_infill_line_width", "125%"),
            ("skeleton_infill_line_width", "0.36"),
        ],
    )])
    .unwrap();
    let job = run(&mesh, &settings).unwrap();
    assert!((job.distance(Role::Sparse) - base.distance(Role::Sparse)).abs() < 1e-5);
    let mut found = [false; 3];
    for layer in job.layers() {
        for m in layer.moves.iter().filter(|m| m.role == Role::Sparse) {
            assert!((m.from[0] - 20.) * (m.to[0] - 20.) >= -1e-5);
            if m.from[0].min(m.to[0]) < 20. - 1e-6 {
                if (m.width - 0.5).abs() < 1e-6 {
                    found[0] = true;
                } else {
                    assert!((m.width - 0.36).abs() < 1e-6);
                    found[1] = true;
                }
            } else if m.from[0].max(m.to[0]) > 20. + 1e-6 {
                assert!((m.width - 0.4).abs() < 1e-6);
                found[2] = true;
            }
        }
    }
    assert!(found.into_iter().all(|v| v));
}

#[test]
fn local_smoothing_is_reset_above_the_modifier() {
    let mut mesh = support::frame(2., -8., 8., None);
    let pattern = [("sparse_infill_pattern", "honeycomb")];
    let plain = run(&mesh, &pattern).unwrap();
    let mut mask = region([-9., 9.], &[("sparse_infill_smooth_factor", "95%")]);
    for pt in mask.faces.iter_mut().flatten() {
        pt[2] *= 0.5;
    }
    mesh.set_infill_volumes(vec![mask]).unwrap();
    let job = run(&mesh, &pattern).unwrap();
    let lines = |j: &Job, i: usize| {
        j.layers()[i]
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
            .map(|m| (m.from, m.to))
            .collect::<Vec<_>>()
    };
    for i in 0..10 {
        assert_eq!(lines(&job, i) == lines(&plain, i), i >= 5);
    }
}

#[test]
fn local_locked_width_checks_the_effective_nozzle_and_layer() {
    let mut mesh = support::frame(2., -8., 8., None);
    for (key, v) in [
        ("skin_infill_line_width", "0.18"),
        ("skeleton_infill_line_width", "510%"),
    ] {
        mesh.set_infill_volumes(vec![region([-9., 0.], &[(key, v)])])
            .unwrap();
        assert!(run(&mesh, &[]).is_ok());
        assert!(run(&mesh, &[("sparse_infill_pattern", "lockedzag")]).is_err());
    }
    let old = mesh.infill_volumes().to_vec();
    for (key, v) in [
        ("skin_infill_density", "101%"),
        ("skeleton_infill_density", "-1"),
        ("sparse_infill_smooth_factor", "NaN"),
        ("infill_complete_top", "2"),
        ("infill_lock_depth", "-1"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([-9., 0.], &[(key, v)])])
                .is_err()
        );
        assert_eq!(mesh.infill_volumes(), old);
    }
}

#[test]
fn locked_density_grids_never_double_extrude_a_shared_row() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[
            ("skin_infill_density", "40%"),
            ("skeleton_infill_density", "15%"),
            ("skeleton_infill_line_width", "0.36"),
        ],
    )])
    .unwrap();
    let job = run(
        &mesh,
        &[
            ("sparse_infill_pattern", "lockedzag"),
            ("infill_anchor_max", "0"),
        ],
    )
    .unwrap();
    let mut shared = 0;
    for layer in job.layers() {
        let mut seen = std::collections::HashSet::new();
        for m in layer.moves.iter().filter(|m| m.role == Role::Sparse) {
            let mut span = [m.from, m.to].map(|p| p.map(|x| (x * 1e6).round() as i64));
            span.sort_unstable();
            assert!(seen.insert(span));
            if span.iter().all(|p| p[0] == 20_000_000) && (span[1][1] - span[0][1]) > 10_000_000 {
                shared += 1;
            }
        }
        for pair in layer.moves.windows(2) {
            assert_eq!(pair[0].to, pair[1].from);
        }
    }
    assert_eq!(shared, 5);
}

#[test]
fn shared_flow_matches_the_process_on_complete_regions() {
    let mesh = support::frame(2., -8., 8., None);
    let params = [
        ("print_flow_ratio", "1.12"),
        ("first_layer_flow_ratio", "0.81"),
    ];
    let mut local = mesh.clone();
    local
        .set_infill_volumes(vec![region([-9., 9.], &params)])
        .unwrap();
    for settings in [
        vec![("set_other_flow_ratios", "0")],
        vec![
            ("set_other_flow_ratios", "1"),
            ("sparse_infill_flow_ratio", "1.1"),
        ],
        vec![
            ("set_other_flow_ratios", "1"),
            ("top_shell_layers", "3"),
            ("bottom_shell_layers", "3"),
            ("ironing_type", "top"),
        ],
    ] {
        let expected = run(&mesh, &[settings.as_slice(), &params].concat()).unwrap();
        let actual = run(&local, &settings).unwrap();
        assert!(
            actual.simulation_gcode() == expected.simulation_gcode(),
            "{settings:?}"
        );
        assert!((actual.usage().length - expected.usage().length).abs() < 1e-6);
    }
}

#[test]
fn flow_alone_keeps_the_first_compatible_region_but_separate_speeds_get_their_own_flow() {
    let mut mesh = support::frame(2., -8., 8., None);
    let base = run(&mesh, &[]).unwrap();
    let left = region([-9., 0.], &[("print_flow_ratio", "1.2")]);
    mesh.set_infill_volumes(vec![left.clone()]).unwrap();
    assert!(run(&mesh, &[]).unwrap().simulation_gcode() == base.simulation_gcode());
    mesh.set_infill_volumes(vec![
        left.clone(),
        region([0., 9.], &[("print_flow_ratio", "0.8")]),
    ])
    .unwrap();
    assert!((run(&mesh, &[]).unwrap().usage().length / base.usage().length - 1.2).abs() < 1e-6);
    let split = region([-9., 0.], &[("sparse_infill_speed", "25")]);
    mesh.set_infill_volumes(vec![split.clone()]).unwrap();
    let separate = run(&mesh, &[]).unwrap();
    mesh.set_infill_volumes(vec![left, split]).unwrap();
    let adjusted = run(&mesh, &[]).unwrap();
    assert!(adjusted.usage().length > separate.usage().length);
    assert_eq!(
        adjusted.distance(Role::Sparse),
        separate.distance(Role::Sparse)
    );
    assert_eq!(
        adjusted.distance(Role::OuterWall),
        base.distance(Role::OuterWall)
    );
}

#[test]
fn local_compensation_can_suspend_the_process_model_but_cannot_create_it() {
    let mut mesh = support::frame(2., -8., 8., Some((-3., 3.)));
    let opts = [
        ("top_shell_layers", "3"),
        ("bottom_shell_layers", "3"),
        ("solid_infill_direction", "45"),
    ];
    let mut settings = opts.to_vec();
    settings.push(("small_area_infill_flow_compensation", "1"));
    let plain = run(&mesh, &opts).unwrap();
    let corrected = run(&mesh, &settings).unwrap();
    assert!(corrected.usage().length < plain.usage().length);
    for value in ["0", "1"] {
        mesh.set_infill_volumes(vec![region(
            [-9., 9.],
            &[("small_area_infill_flow_compensation", value)],
        )])
        .unwrap();
        assert!(run(&mesh, &opts).unwrap().simulation_gcode() == plain.simulation_gcode());
        let target = if value == "0" { &plain } else { &corrected };
        assert!(run(&mesh, &settings).unwrap().simulation_gcode() == target.simulation_gcode());
    }
}

#[test]
fn flow_volume_resets_at_its_z_boundary_and_invalid_replacements_are_atomic() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_layer_ranges(vec!["0.4,1.4,0.2,print_flow_ratio=1.2".parse().unwrap()])
        .unwrap();
    let mut volume = region([-9., 9.], &[("print_flow_ratio", "0.85")]);
    for p in volume.faces.iter_mut().flatten() {
        p[2] = 0.6 + p[2] * 0.2;
    }
    mesh.set_infill_volumes(vec![volume.clone()]).unwrap();
    let actual = run(&mesh, &[]).unwrap();
    let mut reference = support::frame(2., -8., 8., None);
    reference
        .set_layer_ranges(
            [
                "0.4,0.6,0.2,print_flow_ratio=1.2",
                "0.6,1,0.2,print_flow_ratio=0.85",
                "1,1.4,0.2,print_flow_ratio=1.2",
            ]
            .map(|s| s.parse().unwrap())
            .to_vec(),
        )
        .unwrap();
    assert!(actual.simulation_gcode() == run(&reference, &[]).unwrap().simulation_gcode());
    for bad in [
        ("print_flow_ratio", "0"),
        ("first_layer_flow_ratio", "NaN"),
        ("small_area_infill_flow_compensation", "2"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([-9., 9.], &[bad])])
                .is_err()
        );
        assert_eq!(mesh.infill_volumes(), std::slice::from_ref(&volume));
    }
}

#[test]
fn crossing_flow_volumes_create_children_in_reverse_parent_order() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut lower = region([-9., 0.], &[("print_flow_ratio", "1.12")]);
    for pt in lower.faces.iter_mut().flatten() {
        (pt[0], pt[1]) = (-pt[1], pt[0]);
    }
    let split = [
        ("outer_wall_speed", "24"),
        ("sparse_infill_speed", "28"),
        ("first_layer_flow_ratio", "0.93"),
    ];
    let enabled = [("set_other_flow_ratios", "1")];
    mesh.set_infill_volumes(vec![lower, region([-9., 0.], &split)])
        .unwrap();
    let actual = run(&mesh, &enabled).unwrap();
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[split.as_slice(), &[("print_flow_ratio", "1.12")]].concat(),
    )])
    .unwrap();
    let reference = run(&mesh, &enabled).unwrap();
    assert!((actual.usage().length - reference.usage().length).abs() < 0.0001);
}

#[test]
fn solid_multipliers_follow_the_first_compatible_surface() {
    let mut mesh = support::frame(2., -8., 8., None);
    let cfg = [
        ("set_other_flow_ratios", "1"),
        ("top_shell_layers", "3"),
        ("bottom_shell_layers", "3"),
    ];
    let base = run(&mesh, &cfg).unwrap();
    let ratios = [
        ("top_solid_infill_flow_ratio", "0.75"),
        ("bottom_solid_infill_flow_ratio", "1.15"),
        ("internal_solid_infill_flow_ratio", "0.9"),
    ];
    mesh.set_infill_volumes(vec![region([-9., 0.], &ratios)])
        .unwrap();
    assert!(run(&mesh, &cfg).unwrap().simulation_gcode() == base.simulation_gcode());
    let speed = [("top_surface_speed", "24")];
    mesh.set_infill_volumes(vec![region([-9., 0.], &speed)])
        .unwrap();
    let separated = run(&mesh, &cfg).unwrap();
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[ratios.as_slice(), &speed].concat(),
    )])
    .unwrap();
    let adjusted = run(&mesh, &cfg).unwrap();
    assert!(adjusted.usage().length < separated.usage().length);
    assert_eq!(separated.distance(Role::Top), adjusted.distance(Role::Top));
}

#[test]
fn classic_retains_printable_islands_when_a_modifier_leaves_a_hairline() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut mask = region(
        [-10., 0.],
        &[("outer_wall_speed", "24"), ("print_flow_ratio", "1.12")],
    );
    for p in mask.faces.iter_mut().flatten() {
        p[0] += (p[2] + 0.2) * 1.4;
    }
    mesh.set_infill_volumes(vec![mask]).unwrap();
    let job = run(&mesh, &[("wall_generator", "classic")]).unwrap();
    assert!(job.warning().unwrap().contains("Pareti ridotte"));
    assert_eq!(job.layers().len(), 10);
    for layer in job.layers() {
        for side in [-1., 1.] {
            assert!(
                layer
                    .moves
                    .iter()
                    .any(|m| m.role == Role::OuterWall && (m.from[0] - 20.) * side > 4.)
            );
        }
    }
}

const WIPE_JOB: &[(&str, &str)] = &[
    ("sparse_infill_density", "0%"),
    ("wipe", "1"),
    ("wipe_distance", "2"),
    ("retraction_length", "0.8"),
    ("retraction_minimum_travel", "0.1"),
    ("retract_when_changing_layer", "1"),
    ("retract_before_wipe", "20%"),
    ("retract_after_wipe", "10%"),
    ("travel_speed", "120"),
    ("role_based_wipe_speed", "0"),
    ("wipe_speed", "60"),
];

const LOCAL_WIPE: &[(&str, &str)] = &[
    ("wipe_before_external_loop", "1"),
    ("wipe_on_loops", "1"),
    ("wipe_inward", "1"),
    ("wipe_inward_distance", "65%"),
    ("role_based_wipe_speed", "0"),
    ("wipe_speed", "23"),
];

fn wipe_speeds(job: &Job) -> Vec<f64> {
    job.simulation_gcode()
        .split(";WIPE_START\nG1 F")
        .skip(1)
        .map(|w| w.lines().next().unwrap().parse::<f64>().unwrap() / 60.)
        .collect()
}

#[test]
fn full_wipe_modifier_matches_the_process_and_preserves_shared_walls() {
    let mut mesh = support::frame(2., -8., 8., None);
    let base = run(&mesh, WIPE_JOB).unwrap();
    let mut all = WIPE_JOB.to_vec();
    all.extend_from_slice(LOCAL_WIPE);
    let expected = run(&mesh, &all).unwrap();
    assert_eq!(wipe_speeds(&expected), vec![23.; 20]);
    assert!(expected.distance(Role::SeamEntry) > 0. && expected.distance(Role::SeamExit) > 0.);
    mesh.set_infill_volumes(vec![region([-9., 0.], LOCAL_WIPE)])
        .unwrap();
    assert!(run(&mesh, WIPE_JOB).unwrap().simulation_gcode() == base.simulation_gcode());
    mesh.set_infill_volumes(vec![region([-9., 9.], LOCAL_WIPE)])
        .unwrap();
    assert!(run(&mesh, WIPE_JOB).unwrap().simulation_gcode() == expected.simulation_gcode());
}

#[test]
fn local_wipes_use_destination_speed_and_outgoing_layer_at_retraction() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut left = LOCAL_WIPE.to_vec();
    left.push(("outer_wall_speed", "25"));
    mesh.set_infill_volumes(vec![
        region([-9., 0.], &left),
        region(
            [0., 9.],
            &[("outer_wall_speed", "33"), ("wipe_speed", "60%")],
        ),
    ])
    .unwrap();
    let job = run(&mesh, WIPE_JOB).unwrap();
    let speeds = wipe_speeds(&job);
    assert_eq!(speeds.len(), 40);
    for (i, layer) in job.layers().iter().enumerate() {
        for role in [Role::SeamEntry, Role::SeamExit] {
            let paths: Vec<_> = layer.moves.iter().filter(|m| m.role == role).collect();
            assert_eq!(paths.len(), 1);
            assert!(paths[0].to[0] <= 20.001 && paths[0].from[0] <= 20.001);
        }
        let walls: Vec<_> = layer.moves.iter().filter(|m| m.seam).collect();
        assert_eq!(walls.len(), 4);
        let speed = |x: f64| if x < 20. { 23. } else { 72. };
        let destinations = &speeds[4 * i..4 * i + 4];
        for (f, w) in destinations[..3].iter().zip(&walls[1..]) {
            assert_eq!(*f, speed(w.from[0]));
        }
        assert_eq!(destinations[3], speed(walls.last().unwrap().from[0]));
    }
}

#[test]
fn wipe_ranges_and_volumes_inherit_and_reset_at_their_boundaries() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_layer_ranges(vec!["0.4,1.6,0.2,wipe_before_external_loop=1,wipe_on_loops=1,wipe_inward=1,wipe_inward_distance=45%,wipe_speed=25%,role_based_wipe_speed=0".parse().unwrap()]).unwrap();
    let mut mid = region([-9., 9.], &[("wipe_speed", "4"), ("wipe_on_loops", "0")]);
    for v in mid.faces.iter_mut().flatten() {
        v[2] = 0.8 + 0.2 * v[2];
    }
    mesh.set_infill_volumes(vec![mid]).unwrap();
    let job = run(&mesh, WIPE_JOB).unwrap();
    let speeds = wipe_speeds(&job);
    assert_eq!(speeds.len(), 20);
    for (i, layer) in job.layers().iter().enumerate() {
        let active = (2..8).contains(&i);
        let middle = (4..6).contains(&i);
        let speed = if middle {
            10.
        } else if active {
            30.
        } else {
            60.
        };
        assert_eq!(speeds[2 * i..2 * i + 2], [speed; 2]);
        assert_eq!(
            layer.moves.iter().any(|m| m.role == Role::SeamEntry),
            active
        );
        assert_eq!(
            layer.moves.iter().any(|m| m.role == Role::SeamExit),
            active && !middle
        );
    }
    let bytes = mesh
        .to_3mf(orca_rust_core::mesh::Pose::default(), [20., 20.])
        .unwrap();
    let copy = orca_rust_core::mesh::Model::from_3mf(&bytes).unwrap();
    assert!(run(&copy.mesh, WIPE_JOB).unwrap().simulation_gcode() == job.simulation_gcode());
}

#[test]
fn invalid_local_wipes_are_atomic_and_never_enable_global_retraction() {
    let mut mesh = support::frame(2., -8., 8., None);
    let good = region([-9., 9.], LOCAL_WIPE);
    mesh.set_infill_volumes(vec![good.clone()]).unwrap();
    for pair in [
        ("wipe_inward_distance", "101%"),
        ("wipe_inward_distance", "2.1"),
        ("wipe_inward_distance", "10%%"),
        ("wipe_speed", "NaN%"),
        ("wipe_speed", "-1"),
        ("wipe_speed", "5001"),
        ("role_based_wipe_speed", "nil"),
        ("wipe_inward", "2"),
        ("wipe_before_external_loop", "maybe"),
        ("wipe_on_loops", "-1"),
        ("wipe", "1"),
        ("retraction_length", "0.8"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([-9., 9.], &[pair])])
                .is_err(),
            "{pair:?}"
        );
        assert_eq!(mesh.infill_volumes(), std::slice::from_ref(&good));
    }
    let job = run(&mesh, &[]).unwrap();
    assert_eq!(job.distance(Role::Wipe), 0.);
    assert!(job.distance(Role::SeamEntry) > 0.);
}

#[test]
fn short_wipe_still_follows_the_inner_corner_after_loop_exit() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_infill_volumes(vec![region([-9., 9.], LOCAL_WIPE)])
        .unwrap();
    let mut opts = WIPE_JOB.to_vec();
    opts.push(("wipe_distance", "0.25"));
    opts.push(("seam_gap", "0%"));
    let job = run(&mesh, &opts).unwrap();
    let moves: Vec<_> = job.layers().iter().flat_map(|l| &l.moves).collect();
    let exits: Vec<_> = moves
        .windows(2)
        .filter(|m| m[0].role == Role::SeamExit && m[1].role == Role::Wipe)
        .collect();
    assert_eq!(exits.len(), 10);
    for pair in exits {
        let w = pair[1];
        let dx = (w.from[0] - w.to[0]).abs();
        let dy = (w.from[1] - w.to[1]).abs();
        assert!(
            (dx.hypot(dy) - 0.25).abs() < 1e-5 && dx.min(dy) > 0.15,
            "{w:?}"
        );
    }
}

#[test]
fn layer_end_wipe_restores_wall_settings_after_local_infill() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[("sparse_infill_speed", "28"), ("wipe_speed", "23")],
    )])
    .unwrap();
    let mut opts = WIPE_JOB.to_vec();
    opts.extend([
        ("sparse_infill_density", "20%"),
        ("infill_anchor_max", "0"),
        ("reduce_infill_retraction", "0"),
    ]);
    let job = run(&mesh, &opts).unwrap();
    let speeds = wipe_speeds(&job);
    assert!(speeds.contains(&23.));
    assert_eq!(speeds.last(), Some(&60.));
}

const IRON_FACE: &[(&str, &str)] = &[
    ("top_shell_layers", "2"),
    ("bottom_shell_layers", "2"),
    ("ironing_type", "top"),
    ("ironing_angle_fixed", "1"),
    ("ironing_angle", "0"),
    ("ironing_speed", "30"),
    ("ironing_flow", "10%"),
    ("ironing_spacing", "0.15"),
    ("ironing_inset", "0.2"),
];
const FILAMENT_IRON: &[(&str, &str)] = &[
    ("filament_ironing_speed", "17"),
    ("filament_ironing_flow", "22%"),
    ("filament_ironing_spacing", "0.25"),
    ("filament_ironing_inset", "0.9"),
];

#[test]
fn filament_ironing_masks_process_values_until_an_explicit_nil() {
    let mut mesh = support::frame(2., -8., 8., None);
    let code = |mesh: &Mesh, opts: &[(&str, &str)]| {
        run(mesh, &[IRON_FACE, opts].concat())
            .unwrap()
            .simulation_gcode()
    };
    let default = code(&mesh, &[]);
    let active = code(&mesh, FILAMENT_IRON);
    assert!(active.contains(" F1020.") && active != default);
    let overridden = region([-9., 9.], FILAMENT_IRON);
    let process = region(
        [-9., 9.],
        &[
            ("ironing_speed", "21"),
            ("ironing_flow", "8%"),
            ("ironing_spacing", "0.17"),
            ("ironing_inset", "0.4"),
        ],
    );
    let reset = region(
        [-9., 9.],
        &FILAMENT_IRON
            .iter()
            .map(|(k, _)| (*k, "nil"))
            .collect::<Vec<_>>(),
    );
    mesh.set_infill_volumes(vec![process.clone()]).unwrap();
    let fallback = code(&mesh, &[]);
    assert!(fallback != default);
    mesh.set_infill_volumes(vec![overridden.clone(), process.clone()])
        .unwrap();
    assert!(active == code(&mesh, &[]));
    mesh.set_infill_volumes(vec![overridden, process, reset.clone()])
        .unwrap();
    assert!(fallback == code(&mesh, &[]));
    mesh.set_infill_volumes(vec![reset]).unwrap();
    assert!(default == code(&mesh, FILAMENT_IRON));
}

#[test]
fn local_filament_ironing_resolves_volume_over_height_over_profile() {
    let mut mesh = support::frame(2., -8., 8., None);
    let opts = [IRON_FACE, &[("filament_ironing_speed", "12")]].concat();
    mesh.set_layer_ranges(vec![
        "1.6,2,0.2,ironing_speed=25,filament_ironing_speed=19"
            .parse()
            .unwrap(),
    ])
    .unwrap();
    mesh.set_infill_volumes(vec![
        region([-9., 0.], &[("filament_ironing_speed", "nil")]),
        region([2., 9.], FILAMENT_IRON),
    ])
    .unwrap();
    let expected = run(&mesh, &opts).unwrap().simulation_gcode();
    let iron = expected.split_once(";TYPE:Ironing").unwrap().1;
    for feed in [" F1500.", " F1140.", " F1020."] {
        assert!(iron.contains(feed), "{feed}");
    }
    assert!(!iron.contains(" F720."));
    let bytes = mesh
        .to_3mf(orca_rust_core::mesh::Pose::default(), [20., 20.])
        .unwrap();
    let copy = orca_rust_core::mesh::Model::from_3mf(&bytes).unwrap();
    assert!(expected == run(&copy.mesh, &opts).unwrap().simulation_gcode());
}

#[test]
fn small_support_speed_but_not_its_threshold_separates_perimeters() {
    let mut mesh = support::frame(2., -8., 8., None);
    let opts = &[
        ("sparse_infill_density", "0%"),
        ("wall_generator", "classic"),
    ];
    let length = |mesh: &Mesh| run(mesh, opts).unwrap().distance(Role::OuterWall);
    let base = length(&mesh);
    assert!((base - 624.).abs() < 0.001);
    for (key, value, expected) in [
        ("small_support_perimeter_threshold", "12", base),
        ("small_support_perimeter_speed", "15", 928.),
        ("small_support_perimeter_speed", "55%", 928.),
        ("small_support_perimeter_speed", "nil", base),
    ] {
        mesh.set_infill_volumes(vec![region([-9., 0.], &[(key, value)])])
            .unwrap();
        assert!((length(&mesh) - expected).abs() < 0.001, "{key}={value}");
    }
}

#[test]
fn invalid_local_filament_and_support_values_leave_the_model_intact() {
    let mut mesh = support::frame(2., -8., 8., None);
    let valid = region([-9., 9.], FILAMENT_IRON);
    mesh.set_infill_volumes(vec![valid.clone()]).unwrap();
    for (key, value) in [
        ("filament_ironing_speed", "0"),
        ("filament_ironing_flow", "10%%"),
        ("filament_ironing_spacing", "nan"),
        ("filament_ironing_inset", "-1"),
        ("small_support_perimeter_threshold", "x"),
        ("small_support_perimeter_speed", "-1%"),
        ("slowdown_for_curled_perimeters", "2"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([-9., 0.], &[(key, value)])])
                .is_err(),
            "{key}"
        );
        assert_eq!(mesh.infill_volumes(), std::slice::from_ref(&valid));
    }
}

#[test]
fn ironing_rows_keep_the_model_origin_when_a_face_is_split() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut modifier = region([-9., 0.], FILAMENT_IRON);
    for v in modifier.faces.iter_mut().flatten() {
        [v[0], v[1]] = [-v[1], v[0]];
    }
    mesh.set_infill_volumes(vec![modifier]).unwrap();
    let job = run(&mesh, IRON_FACE).unwrap();
    // OrcaSlicer 2.5.4. The last line below the cut is at -0.375 mm.
    let rows = job.layers().last().unwrap().moves.iter().filter(|m| {
        m.role == Role::Ironing && m.from[1] < 20. && (m.from[0] - m.to[0]).abs() > 10.
    });
    let mut count = 0;
    for m in rows {
        let phase = (m.from[1] - 20.) / 0.25 - 0.5;
        assert!((phase - phase.round()).abs() < 0.001);
        assert!(m.from[1] <= 19.626);
        count += 1;
    }
    assert_eq!(count, 27);
    assert!((job.distance(Role::Ironing) - 1178.96).abs() < 0.01);
}

fn sparse_lines(job: &Job, layer: usize) -> Vec<[[i64; 2]; 2]> {
    let mut lines: Vec<_> = job.layers()[layer]
        .moves
        .iter()
        .filter(|m| m.role == Role::Sparse)
        .map(|m| {
            let mut line =
                [m.from, m.to].map(|p| std::array::from_fn(|i| (p[i] * 10000.).round() as i64));
            line.sort_unstable();
            line
        })
        .collect();
    lines.sort_unstable();
    lines
}

#[test]
fn density_fields_can_start_in_a_volume_with_an_inherited_gradient() {
    for mode in [
        "distance_warp",
        "smooth_blend",
        "stepped_shells",
        "lobes",
        "normal_x",
        "normal_y",
        "normal_z",
    ] {
        let mut mesh = support::frame(2., -8., 8., None);
        let params = [
            ("adaptive_infill_gradient", "quadratic"),
            ("adaptive_infill_interior_density", "9%"),
            ("sparse_infill_pattern", "gyroid"),
            ("adaptive_infill_mode", mode),
        ];
        // Keep the same multi-region slice union for both profiles.
        mesh.set_infill_volumes(vec![region([-9., 9.], &[("sparse_infill_speed", "35")])])
            .unwrap();
        let reference = run(&mesh, &params).unwrap();
        mesh.set_infill_volumes(vec![
            region([-9., 9.], &params[..2]),
            region([-9., 9.], &params[2..]),
        ])
        .unwrap();
        let actual = run(&mesh, &[]).unwrap();
        assert!(reference.distance(Role::Sparse) > 0.);
        for i in 0..10 {
            assert!(
                sparse_lines(&actual, i) == sparse_lines(&reference, i),
                "{mode} on layer {i}"
            );
        }
    }
}

#[test]
fn adaptive_fields_follow_ranges_without_affecting_other_patterns() {
    let mut mesh = support::frame(2., -8., 8., None);
    let params = [
        ("sparse_infill_pattern", "gyroid"),
        ("adaptive_infill_mode", "normal_y"),
    ];
    mesh.set_infill_volumes(vec![region([-9., 9.], &[("sparse_infill_speed", "35")])])
        .unwrap();
    let base = run(&mesh, &params).unwrap();
    let next = run(&mesh, &[params[0], ("adaptive_infill_mode", "normal_x")]).unwrap();
    let plain = run(&mesh, &[("sparse_infill_pattern", "crosshatch")]).unwrap();
    mesh.set_layer_ranges(vec![
        "0.4,1.0,0.2,adaptive_infill_mode=normal_x".parse().unwrap(),
        "1.0,1.6,0.2,sparse_infill_pattern=crosshatch"
            .parse()
            .unwrap(),
    ])
    .unwrap();
    let ranged = run(&mesh, &params).unwrap();
    for i in 0..10 {
        let expected = match i {
            2..=4 => &next,
            5..=7 => &plain,
            _ => &base,
        };
        assert!(
            sparse_lines(&ranged, i) == sparse_lines(expected, i),
            "layer {i}"
        );
    }
}

#[test]
fn lightning_angles_use_first_region_even_when_fully_overlaid() {
    let mut mesh = support::frame(2., -8., 8., None);
    let params = [
        ("top_shell_layers", "2"),
        ("sparse_infill_pattern", "lightning"),
    ];
    let opts = [
        ("lightning_overhang_angle", "70"),
        ("lightning_prune_angle", "20"),
        ("lightning_straightening_angle", "80"),
    ];
    let base = run(&mesh, &params).unwrap();
    let changed = run(&mesh, &[&params[..], &opts].concat()).unwrap();
    assert!(base.distance(Role::Sparse) > 0.);
    assert_ne!(base.distance(Role::Sparse), changed.distance(Role::Sparse));
    mesh.set_infill_volumes(vec![region([-9., 9.], &[&params[1..], &opts].concat())])
        .unwrap();
    let local = run(&mesh, &params[..1]).unwrap();
    for i in 0..10 {
        assert!(
            sparse_lines(&local, i) == sparse_lines(&base, i),
            "layer {i}"
        );
    }
    mesh.set_infill_volumes(vec![]).unwrap();
    mesh.set_layer_ranges(vec!["0,2,0.2,lightning_overhang_angle=70,lightning_prune_angle=20,lightning_straightening_angle=80".parse().unwrap()]).unwrap();
    let ranged = run(&mesh, &params).unwrap();
    assert_eq!(
        ranged.distance(Role::Sparse),
        changed.distance(Role::Sparse)
    );
}

#[test]
fn separate_origins_apply_to_selected_bodies_and_restore_after_a_range() {
    let mut mesh = support::from_faces(
        [-5.625, 5.625]
            .into_iter()
            .flat_map(|x| region([x - 4., x + 4.], &[]).faces)
            .collect(),
    );
    let grid = [("sparse_infill_pattern", "grid")];
    let separate = ("separated_infills", "1");
    let base = run(&mesh, &grid).unwrap();
    let per_body = run(&mesh, &[grid[0], separate]).unwrap();
    assert_ne!(sparse_lines(&base, 3), sparse_lines(&per_body, 3));
    mesh.set_layer_ranges(vec!["0.4,1.4,0.2,separated_infills=1".parse().unwrap()])
        .unwrap();
    mesh.set_infill_volumes(vec![region([-11., 0.], &[separate])])
        .unwrap();
    let mixed = run(&mesh, &grid).unwrap();
    for i in 0..10 {
        let left = |l: &[[i64; 2]; 2]| l[0][0] < 200000;
        let mut expected = sparse_lines(&per_body, i);
        if !(2..7).contains(&i) {
            expected.retain(left);
            expected.extend(sparse_lines(&base, i).into_iter().filter(|l| !left(l)));
        }
        assert!(sparse_lines(&mixed, i) == expected, "layer {i}");
    }
}

#[test]
fn unused_density_controls_do_not_split_grid_and_bad_values_are_atomic() {
    let mut mesh = support::frame(2., -8., 8., None);
    let base = run(&mesh, &[]).unwrap();
    let volume = region(
        [-9., 0.],
        &[
            ("adaptive_infill_mode", "lobes"),
            ("lightning_prune_angle", "25"),
        ],
    );
    mesh.set_infill_volumes(vec![volume.clone()]).unwrap();
    assert!(run(&mesh, &[]).unwrap().simulation_gcode() == base.simulation_gcode());
    for bad in [
        ("adaptive_infill_mode", "none"),
        ("adaptive_infill_gradient", "flat"),
        ("adaptive_infill_interior_density", "0%"),
        ("separated_infills", "2"),
        ("lightning_overhang_angle", "86"),
        ("lightning_prune_angle", "4"),
        ("lightning_straightening_angle", "nan"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([-9., 0.], &[bad])])
                .is_err(),
            "{bad:?}"
        );
        assert_eq!(mesh.infill_volumes(), std::slice::from_ref(&volume));
    }
}

#[test]
fn multi_region_raster_keeps_the_last_grid_row_on_exact_half_millimeters() {
    // OrcaSlicer 2.5.4. The same 16 mm square with only one region
    // measures 216.469 mm. The union offset changes the sampled depth.
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_infill_volumes(vec![region(
        [-9., 9.],
        &[("adaptive_infill_mode", "smooth_blend")],
    )])
    .unwrap();
    let job = run(
        &mesh,
        &[
            ("wall_generator", "classic"),
            ("sparse_infill_pattern", "gyroid"),
            ("infill_direction", "45"),
            ("infill_anchor_max", "0"),
            ("top_shell_layers", "3"),
            ("bottom_shell_layers", "3"),
        ],
    )
    .unwrap();
    let length = job.distance(Role::Sparse);
    assert!((length - 192.063).abs() < 0.02, "{length}");
}

fn with_role(job: &Job, role: Role) -> Vec<usize> {
    job.layers()
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.moves.iter().any(|m| m.role == role).then_some(i + 1))
        .collect()
}

#[test]
fn periodic_insertions_can_start_in_a_volume_and_require_a_landing_loop() {
    let mut mesh = support::frame(2., -8., 8., None);
    let params = [("extra_solid_infills", "4")];
    let reference = run(&mesh, &params).unwrap();
    let base = run(&mesh, &[]).unwrap();
    for masks in [
        vec![region([-9., 9.], &params)],
        vec![region([-9., 0.], &params), region([0., 9.], &params)],
    ] {
        mesh.set_infill_volumes(masks).unwrap();
        let actual = run(&mesh, &[]).unwrap();
        assert!(reference.simulation_gcode() == actual.simulation_gcode());
    }
    mesh.set_infill_volumes(vec![region([-9., 0.], &params)])
        .unwrap();
    let job = run(&mesh, &[]).unwrap();
    assert_eq!(with_role(&job, Role::InternalBridge), [4, 8]);
    assert_eq!(with_role(&job, Role::Solid), [3, 7]);
    assert_eq!(with_role(&job, Role::Sparse), (1..=10).collect::<Vec<_>>());
    assert_eq!(
        job.distance(Role::OuterWall),
        base.distance(Role::OuterWall)
    );
    for movement in job
        .layers()
        .iter()
        .flat_map(|l| &l.moves)
        .filter(|m| m.role == Role::InternalBridge)
    {
        assert!(movement.from[0].min(movement.to[0]) < 22., "{movement:?}");
    }
}

#[test]
fn a_local_empty_sequence_overrides_a_z_list_and_survives_3mf() {
    use orca_rust_core::mesh::{Model, Pose};
    let mut mesh = support::frame(2., -8., 8., None);
    let params = [("extra_solid_infills", "4")];
    mesh.set_layer_ranges(vec![
        "0.4,1.8,0.2,extra_solid_infills=4,8#2,minimum_sparse_infill_area=0"
            .parse()
            .unwrap(),
    ])
    .unwrap();
    mesh.set_infill_volumes(vec![region([-9., 0.], &[("extra_solid_infills", "")])])
        .unwrap();
    let job = run(&mesh, &params).unwrap();
    assert_eq!(with_role(&job, Role::InternalBridge), [4, 8]);
    assert!(with_role(&job, Role::Solid).contains(&9));
    for movement in job.layers()[8]
        .moves
        .iter()
        .filter(|m| m.role == Role::Solid)
    {
        assert!(movement.from[0].min(movement.to[0]) >= 19.99);
    }
    let bytes = mesh.to_3mf(Pose::default(), [20., 20.]).unwrap();
    let restored = Model::from_3mf(&bytes).unwrap().mesh;
    assert_eq!(restored.layer_ranges(), mesh.layer_ranges());
    assert_eq!(restored.infill_volumes(), mesh.infill_volumes());
    assert!(run(&restored, &params).unwrap().simulation_gcode() == job.simulation_gcode());
}

#[test]
fn sequences_follow_model_layer_numbers_and_reset_when_the_mask_ends() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut middle = region([-9., 0.], &[("extra_solid_infills", "3")]);
    for point in middle.faces.iter_mut().flatten() {
        point[2] = 0.8 + point[2] * 0.3;
    }
    mesh.set_infill_volumes(vec![middle]).unwrap();
    let job = run(&mesh, &[]).unwrap();
    assert_eq!(with_role(&job, Role::InternalBridge), [6]);
    assert_eq!(with_role(&job, Role::Solid), [5]);
    mesh.set_infill_volumes(vec![]).unwrap();
    mesh.set_layer_ranges(vec!["0.8,1.4,0.2,extra_solid_infills=3".parse().unwrap()])
        .unwrap();
    let job = run(&mesh, &[]).unwrap();
    assert_eq!(with_role(&job, Role::InternalBridge), [6]);
    assert_eq!(with_role(&job, Role::Solid), [5]);
}

#[test]
fn area_thresholds_follow_connected_regions_and_merge_equal_neighbors() {
    let mut mesh = support::frame(2., -8., 8., None);
    let base = run(&mesh, &[]).unwrap();
    let params = [("minimum_sparse_infill_area", "120")];
    let left = region([-9., 0.], &params);
    mesh.set_infill_volumes(vec![left.clone()]).unwrap();
    let job = run(&mesh, &[]).unwrap();
    assert!(job.distance(Role::Sparse) > 0. && job.distance(Role::Solid) > 0.);
    for m in job.layers().iter().flat_map(|l| &l.moves) {
        match m.role {
            Role::Sparse => assert!(m.from[0].min(m.to[0]) >= 19.99),
            Role::Solid => assert!(m.from[0].max(m.to[0]) <= 20.01),
            _ => {}
        }
    }
    mesh.set_infill_volumes(vec![left, region([0., 9.], &params)])
        .unwrap();
    assert!(run(&mesh, &[]).unwrap().simulation_gcode() == base.simulation_gcode());
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[("minimum_sparse_infill_area", "0")],
    )])
    .unwrap();
    let opposite = run(&mesh, &[("minimum_sparse_infill_area", "500")]).unwrap();
    assert!(opposite.distance(Role::Sparse) > 0. && opposite.distance(Role::Solid) > 0.);
    assert!(
        opposite
            .layers()
            .iter()
            .flat_map(|l| &l.moves)
            .filter(|m| m.role == Role::Solid)
            .all(|m| m.from[0].min(m.to[0]) > 19.99)
    );
}

#[test]
fn zero_density_suppresses_area_promotion_but_allows_scheduled_solids() {
    let mut mesh = support::frame(2., -8., 8., None);
    let params = [("sparse_infill_density", "0%")];
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[("minimum_sparse_infill_area", "500")],
    )])
    .unwrap();
    let job = run(&mesh, &params).unwrap();
    for role in [Role::Solid, Role::InternalBridge, Role::Sparse] {
        assert_eq!(job.distance(role), 0.);
    }
    mesh.set_infill_volumes(vec![region([-9., 0.], &[("extra_solid_infills", "4")])])
        .unwrap();
    let job = run(&mesh, &params).unwrap();
    assert_eq!(with_role(&job, Role::InternalBridge), [4, 8]);
    assert_eq!(with_role(&job, Role::Solid), [3, 7]);
    assert!(with_role(&job, Role::Sparse).is_empty());
}

#[test]
fn invalid_local_solid_options_leave_both_modifier_types_unchanged() {
    let mut mesh = support::frame(2., -8., 8., None);
    let good = region([-9., 9.], &[("extra_solid_infills", "5,9#2")]);
    mesh.set_infill_volumes(vec![good.clone()]).unwrap();
    mesh.set_layer_ranges(vec!["0,1,0.2,extra_solid_infills=6".parse().unwrap()])
        .unwrap();
    let ranges = mesh.layer_ranges().to_vec();
    for invalid in [
        ("minimum_sparse_infill_area", "NaN"),
        ("minimum_sparse_infill_area", "-0.1"),
        ("extra_solid_infills", "4#-1"),
        ("extra_solid_infills", "3,,7"),
        ("extra_solid_infills", "aa"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([-9., 0.], &[invalid])])
                .is_err()
        );
        let mut bad = ranges.clone();
        bad[0].options.insert(invalid.0.into(), invalid.1.into());
        assert!(mesh.set_layer_ranges(bad).is_err());
        assert_eq!(mesh.layer_ranges(), ranges);
        assert_eq!(mesh.infill_volumes(), std::slice::from_ref(&good));
    }
}

#[test]
fn minimum_area_includes_the_wall_overlap_before_splitting_a_surface() {
    // Measured with OrcaSlicer 2.5.4. The open faces use 25% overlap,
    // the interior 15%, on either side of the threshold of 106 mm².
    let mut mesh = support::frame(2., -8., 8., None);
    let params = [
        ("wall_generator", "classic"),
        ("infill_direction", "45"),
        ("infill_anchor_max", "0"),
    ];
    for (threshold, solid, bridge) in [
        ("105.8", vec![], vec![]),
        ("105.9", vec![1, 3, 4, 5, 6, 7, 8, 9], vec![2]),
        ("107", (1..=10).collect(), vec![]),
    ] {
        mesh.set_infill_volumes(vec![region(
            [-9., 0.],
            &[("minimum_sparse_infill_area", threshold)],
        )])
        .unwrap();
        let job = run(&mesh, &params).unwrap();
        assert_eq!(with_role(&job, Role::Solid), solid, "{threshold}");
        assert_eq!(with_role(&job, Role::InternalBridge), bridge, "{threshold}");
    }
}

#[test]
fn disabling_a_rotated_half_keeps_the_same_landing_loop_as_selecting_the_other_half() {
    use orca_rust_core::mesh::Pose;
    for generator in ["classic", "arachne"] {
        let slice = |clear: bool| {
            let mut mesh = support::frame(2., -8., 8., None);
            let mut mask = if clear {
                region([-9., 0.], &[("extra_solid_infills", "")])
            } else {
                region([0., 9.], &[("extra_solid_infills", "4")])
            };
            for [_, y, _] in mask.faces.iter_mut().flatten() {
                *y *= 9. / 8.;
            }
            mesh.set_infill_volumes(vec![mask]).unwrap();
            let rotated = mesh
                .oriented(Pose {
                    instance_z: 120.,
                    ..Pose::default()
                })
                .unwrap()
                .unwrap();
            run(
                &rotated,
                &[
                    ("wall_generator", generator),
                    ("sparse_infill_pattern", "rectilinear"),
                    ("sparse_infill_density", "20%"),
                    ("infill_direction", "45"),
                    ("infill_anchor_max", "0"),
                    ("extra_solid_infills", if clear { "4" } else { "" }),
                ],
            )
            .unwrap()
        };
        let positive = slice(false);
        let reset = slice(true);
        assert_eq!(with_role(&reset, Role::InternalBridge), [4, 8]);
        for role in [Role::Solid, Role::InternalBridge, Role::Sparse] {
            let delta = (positive.distance(role) - reset.distance(role)).abs();
            // Endpoints of the bridge rows are clipped again against
            // the mask. Require the same landing loop and supporting
            // rows and check total bridge length to within 0.5%.
            let tolerance = if role == Role::InternalBridge {
                0.005 * positive.distance(role)
            } else {
                0.0001
            };
            assert!(delta < tolerance, "{generator} {role:?} {delta}");
        }
    }
}

#[test]
fn shell_depth_from_a_volume_reserves_the_previous_anchor_without_a_global_roof() {
    let mut mesh = support::frame(2., -8., 8., None);
    for (count, thickness, anchors, bridges, tops) in [
        ("0", "0.8", vec![], vec![], vec![]),
        ("1", "0", vec![], vec![], vec![10]),
        ("2", "0", vec![8], vec![9], vec![10]),
        ("1", "0.8", vec![6, 8, 9], vec![7], vec![10]),
    ] {
        mesh.set_infill_volumes(vec![region(
            [-9., 0.],
            &[
                ("top_shell_layers", count),
                ("top_shell_thickness", thickness),
            ],
        )])
        .unwrap();
        let job = run(&mesh, &[]).unwrap();
        assert_eq!(with_role(&job, Role::Solid), anchors);
        assert_eq!(with_role(&job, Role::InternalBridge), bridges);
        assert_eq!(with_role(&job, Role::Top), tops);
        for m in job.layers()[9].moves.iter().filter(|m| m.role == Role::Top) {
            assert!(m.from[0].max(m.to[0]) <= 20.01);
        }
        assert_eq!(with_role(&job, Role::Sparse).len(), 10);
    }
}

#[test]
fn touching_shells_merge_their_outer_skin_but_keep_their_own_depth() {
    let mut mesh = support::frame(2., -8., 8., None);
    let params = [("top_shell_layers", "2"), ("bottom_shell_layers", "2")];
    let whole = run(&mesh, &params).unwrap();
    mesh.set_infill_volumes(vec![region([-9., 0.], &params), region([0., 9.], &params)])
        .unwrap();
    let joined = run(&mesh, &[]).unwrap();
    assert!(whole.simulation_gcode() == joined.simulation_gcode());
    mesh.set_infill_volumes(vec![region([-9., 0.], &params)])
        .unwrap();
    let split = run(
        &mesh,
        &[("top_shell_layers", "3"), ("bottom_shell_layers", "3")],
    )
    .unwrap();
    assert_eq!(with_role(&split, Role::InternalBridge), [8, 9]);
    assert!(
        split.layers()[2]
            .moves
            .iter()
            .any(|m| m.role == Role::Sparse)
    );
    assert!(
        split.layers()[2]
            .moves
            .iter()
            .any(|m| m.role == Role::Solid)
    );
    for role in [Role::Bottom, Role::Top] {
        assert!((split.distance(role) - whole.distance(role)).abs() < 0.001);
    }
}

#[test]
fn a_volume_can_disable_one_face_on_a_fully_solid_plate() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_infill_volumes(vec![
        region([-9., 0.], &[("bottom_shell_layers", "0")]),
        region([0., 9.], &[("top_shell_layers", "0")]),
    ])
    .unwrap();
    let job = run(
        &mesh,
        &[
            ("sparse_infill_density", "100%"),
            ("top_shell_layers", "2"),
            ("bottom_shell_layers", "2"),
        ],
    )
    .unwrap();
    assert_eq!(with_role(&job, Role::Solid).len(), 10);
    assert_eq!(with_role(&job, Role::Top), [10]);
    assert_eq!(with_role(&job, Role::Bottom), [1]);
    for m in job.layers().iter().flat_map(|l| &l.moves) {
        match m.role {
            Role::Bottom => assert!(m.from[0].min(m.to[0]) >= 19.99),
            Role::Top => assert!(m.from[0].max(m.to[0]) <= 20.01),
            _ => {}
        }
    }
}

#[test]
fn shell_thickness_inherits_the_local_layer_count_and_round_trips() {
    use orca_rust_core::mesh::{Model, Pose};
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_infill_volumes(vec![
        region([-9., 9.], &[("bottom_shell_layers", "1")]),
        region([-9., 0.], &[("bottom_shell_thickness", "0.8")]),
    ])
    .unwrap();
    mesh.set_layer_ranges(vec!["1.2,2,0.2,top_shell_layers=2,top_shell_thickness=0.6,ensure_vertical_shell_thickness=ensure_all".parse().unwrap()]).unwrap();
    let job = run(&mesh, &[]).unwrap();
    assert_eq!(with_role(&job, Role::Bottom), [1]);
    assert_eq!(with_role(&job, Role::InternalBridge), [8]);
    assert_eq!(with_role(&job, Role::Solid), [2, 3, 4, 7, 9]);
    assert_eq!(with_role(&job, Role::Sparse), [2, 3, 4, 5, 6, 7]);
    let bytes = mesh.to_3mf(Pose::default(), [20., 20.]).unwrap();
    let restored = Model::from_3mf(&bytes).unwrap().mesh;
    assert_eq!(restored.layer_ranges(), mesh.layer_ranges());
    assert_eq!(restored.infill_volumes(), mesh.infill_volumes());
    assert!(run(&restored, &[]).unwrap().simulation_gcode() == job.simulation_gcode());
}

#[test]
fn invalid_local_shell_settings_leave_the_mesh_unchanged() {
    let mut mesh = support::frame(2., -8., 8., None);
    for bad in [
        ("top_shell_layers", "-1"),
        ("bottom_shell_layers", "2147483648"),
        ("top_shell_thickness", "NaN"),
        ("bottom_shell_thickness", "-0.1"),
        ("top_surface_expansion", "1001"),
        ("top_surface_expansion_margin", "11"),
        ("top_surface_expansion_direction", "left"),
        ("ensure_vertical_shell_thickness", "sometimes"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([-9., 0.], &[bad])])
                .is_err(),
            "{bad:?}"
        );
        let range = format!("0.4,1.8,0.2,{}={}", bad.0, bad.1).parse().unwrap();
        assert!(mesh.set_layer_ranges(vec![range]).is_err(), "{bad:?}");
        assert!(mesh.layer_ranges().is_empty() && mesh.infill_volumes().is_empty());
    }
}

fn combined_sides(job: &Job, role: Role, side: usize) -> Vec<(usize, i32)> {
    job.layers()
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            let moves = l.moves.iter().filter(|m| {
                // Single-height strokes can cross both halves on the first
                // and last layers. Count each side the segment reaches.
                m.extrude
                    && m.role == role
                    && if side == 0 {
                        m.from[0].min(m.to[0]) < 19.999
                    } else {
                        m.from[0].max(m.to[0]) > 20.001
                    }
            });
            let mut extra = moves.map(|m| (m.extra_height * 1000.).round() as i32);
            let h = extra.next()?;
            assert!(extra.all(|v| v == h), "strato {}, lato {side}", i + 1);
            Some((i + 1, h))
        })
        .collect()
}

#[test]
fn combined_volume_keeps_the_other_half_and_first_layer_at_normal_height() {
    let mut mesh = support::frame(2., -8., 8., None);
    let half = region([-9., 0.], &[("infill_combination", "1")]);
    mesh.set_infill_volumes(vec![half]).unwrap();
    let job = run(&mesh, &[]).unwrap();
    assert_eq!(
        combined_sides(&job, Role::Sparse, 0),
        [(1, 0), (3, 200), (5, 200), (7, 200), (9, 200), (10, 0)]
    );
    assert_eq!(
        combined_sides(&job, Role::Sparse, 1),
        (1..=10).map(|i| (i, 0)).collect::<Vec<_>>()
    );
    assert!(
        job.layers()
            .iter()
            .flat_map(|l| l.moves.iter())
            .all(|m| m.role == Role::Sparse || m.extra_height == 0.)
    );
    mesh.set_infill_volumes(vec![region([0., 9.], &[("infill_combination", "0")])])
        .unwrap();
    let inverse = run(&mesh, &[("infill_combination", "1")]).unwrap();
    assert!(job.simulation_gcode() == inverse.simulation_gcode());
}

#[test]
fn independent_three_and_four_layer_groups_survive_overlaps_and_round_trip() {
    use orca_rust_core::mesh::{Model, Pose};
    let mut mesh = support::frame(2., -8., 8., None);
    let settings = [
        ("initial_layer_print_height", "0.1"),
        ("layer_height", "0.1"),
    ];
    let full = region([-9., 9.], &[("infill_combination", "1")]);
    for value in ["75%", "0.3"] {
        mesh.set_infill_volumes(vec![
            full.clone(),
            region([-9., 0.], &[("infill_combination_max_layer_height", value)]),
        ])
        .unwrap();
        let job = run(&mesh, &settings).unwrap();
        assert_eq!(
            combined_sides(&job, Role::Sparse, 0),
            [
                (1, 0),
                (4, 200),
                (7, 200),
                (10, 200),
                (13, 200),
                (16, 200),
                (19, 200),
                (20, 0)
            ]
        );
        assert_eq!(
            combined_sides(&job, Role::Sparse, 1),
            [(1, 0), (5, 300), (9, 300), (13, 300), (17, 300), (20, 200)]
        );
        let bytes = mesh.to_3mf(Pose::default(), [20., 20.]).unwrap();
        let saved = Model::from_3mf(&bytes).unwrap().mesh;
        assert_eq!(mesh.infill_volumes(), saved.infill_volumes());
        assert!(job.simulation_gcode() == run(&saved, &settings).unwrap().simulation_gcode());
    }
}

#[test]
fn volume_intersecting_a_height_range_cannot_restart_a_group() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_layer_ranges(vec!["0.4,1.6,0.2,infill_combination=1".parse().unwrap()])
        .unwrap();
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[("infill_combination_max_layer_height", "80%")],
    )])
    .unwrap();
    let job = run(&mesh, &[]).unwrap();
    assert_eq!(combined_sides(&job, Role::Sparse, 0).len(), 10);
    assert_eq!(
        combined_sides(&job, Role::Sparse, 1),
        [
            (1, 0),
            (2, 0),
            (3, 0),
            (5, 200),
            (7, 200),
            (8, 0),
            (9, 0),
            (10, 0)
        ]
    );
}

#[test]
fn combined_solid_and_sparse_regions_share_a_layer_without_combining_shells() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_infill_volumes(vec![region(
        [-9., 0.],
        &[
            ("sparse_infill_density", "100%"),
            ("internal_solid_infill_line_width", "0.48"),
        ],
    )])
    .unwrap();
    let job = run(
        &mesh,
        &[
            ("infill_combination", "1"),
            ("bottom_shell_layers", "1"),
            ("infill_wall_overlap", "0%"),
        ],
    )
    .unwrap();
    assert_eq!(with_role(&job, Role::Bottom), [1]);
    for role in [Role::Solid, Role::Sparse] {
        assert_eq!(with_role(&job, role), [3, 5, 7, 9, 10]);
        for (i, l) in job.layers().iter().enumerate() {
            for m in l.moves.iter().filter(|m| m.role == role && m.extrude) {
                assert_eq!(m.extra_height, if i == 9 { 0. } else { 0.2 });
                assert_eq!(m.from[0] + m.to[0] < 40., role == Role::Solid, "{m:?}");
            }
        }
    }
}

#[test]
fn equal_volumes_join_and_disabled_or_empty_ones_leave_no_split() {
    let mut mesh = support::frame(2., -8., 8., None);
    for (density, limit) in [("20%", "0"), ("20%", "0.35"), ("0%", "100%")] {
        let settings = [
            ("sparse_infill_density", density),
            ("infill_combination_max_layer_height", limit),
        ];
        mesh.set_infill_volumes(vec![]).unwrap();
        let mut global = settings.to_vec();
        global.push(("infill_combination", "1"));
        let reference = run(&mesh, &global).unwrap();
        let volumes = [[-9., 0.], [0., 9.]].map(|x| region(x, &[("infill_combination", "1")]));
        mesh.set_infill_volumes(volumes.to_vec()).unwrap();
        assert!(run(&mesh, &settings).unwrap().simulation_gcode() == reference.simulation_gcode());
    }
}

#[test]
fn invalid_combination_limits_do_not_replace_a_volume() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_infill_volumes(vec![region([-9., 0.], &[("infill_combination", "1")])])
        .unwrap();
    let original = mesh.infill_volumes().to_vec();
    for (key, value) in [
        ("infill_combination", "2"),
        ("infill_combination_max_layer_height", "NaN"),
        ("infill_combination_max_layer_height", "-10%"),
        ("infill_combination_max_layer_height", "1001"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![region([-9., 0.], &[(key, value)])])
                .is_err()
        );
        assert_eq!(mesh.infill_volumes(), original);
    }
}

#[test]
fn ending_a_speed_modifier_does_not_break_the_adjacent_combination() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut strip = region([-9., 0.], &[("sparse_infill_speed", "39")]);
    for [_, _, z] in strip.faces.iter_mut().flatten() {
        *z = *z * 0.5 + 0.6;
    }
    mesh.set_infill_volumes(vec![strip]).unwrap();
    let job = run(
        &mesh,
        &[
            ("infill_combination", "1"),
            ("sparse_infill_speed", "55"),
            ("infill_anchor_max", "0"),
        ],
    )
    .unwrap();
    let eighth: Vec<_> = job.layers()[7]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::Sparse)
        .collect();
    assert!(!eighth.is_empty());
    assert!(
        eighth
            .iter()
            .all(|m| m.extra_height == 0. && m.from[0].max(m.to[0]) < 20.001)
    );
    let ninth = &job.layers()[8];
    assert!(
        ninth
            .moves
            .iter()
            .any(|m| m.role == Role::Sparse && m.extra_height == 0.2)
    );
    assert!(
        ninth
            .moves
            .iter()
            .any(|m| m.role == Role::Sparse && m.extra_height == 0.)
    );
}

#[test]
fn rotated_combined_regions_leave_no_short_solid_strokes_on_skipped_layers() {
    use orca_rust_core::mesh::Pose;
    let mut mesh = support::frame(2., -8., 8., None);
    let mut volumes = vec![
        region(
            [-9., 0.],
            &[
                ("infill_combination", "1"),
                ("sparse_infill_density", "100%"),
                ("internal_solid_infill_line_width", "0.48"),
            ],
        ),
        region([0., 9.], &[("infill_combination", "1")]),
    ];
    for volume in &mut volumes {
        for [_, y, _] in volume.faces.iter_mut().flatten() {
            *y *= 9. / 8.;
        }
    }
    mesh.set_infill_volumes(volumes).unwrap();
    for angle in [30., 120.] {
        let rotated = mesh
            .oriented(Pose {
                instance_z: angle,
                ..Default::default()
            })
            .unwrap()
            .unwrap();
        let job = run(
            &rotated,
            &[
                ("wall_generator", "arachne"),
                ("solid_infill_direction", "45"),
                ("infill_direction", "45"),
                ("infill_anchor_max", "0"),
            ],
        )
        .unwrap();
        for role in [Role::Solid, Role::Sparse] {
            assert_eq!(with_role(&job, role), [1, 3, 5, 7, 9, 10]);
        }
    }
}

#[test]
fn a_volume_can_keep_combining_across_a_disabled_height_range() {
    let mut mesh = support::frame(2., -8., 8., None);
    mesh.set_layer_ranges(vec!["0.4,1.6,0.2,infill_combination=0".parse().unwrap()])
        .unwrap();
    mesh.set_infill_volumes(vec![region([-9., 0.], &[("infill_combination", "1")])])
        .unwrap();
    let job = run(
        &mesh,
        &[("infill_combination", "1"), ("infill_anchor_max", "0")],
    )
    .unwrap();
    assert_eq!(
        combined_sides(&job, Role::Sparse, 0),
        [(1, 0), (3, 200), (5, 200), (7, 200), (9, 200), (10, 0)]
    );
    assert_eq!(
        combined_sides(&job, Role::Sparse, 1),
        (1..=10).map(|i| (i, 0)).collect::<Vec<_>>()
    );
}

#[test]
fn material_selectors_follow_each_feature_in_the_offline_plan() {
    use serde_json::json;
    let mut mesh = support::frame(2., -8., 8., None);
    let opts = [
        ("top_shell_layers", "2"),
        ("bottom_shell_layers", "2"),
        ("ironing_type", "top"),
    ];
    let cfg = json!({"filament_map":[1,1]});
    let base = run(&mesh, &opts).unwrap();
    for key in [
        "outer_wall_filament_id",
        "inner_wall_filament_id",
        "sparse_infill_filament_id",
        "internal_solid_filament_id",
        "top_surface_filament_id",
        "bottom_surface_filament_id",
    ] {
        mesh.set_infill_volumes(vec![region([-9., 9.], &[(key, "2")])])
            .unwrap();
        let local = run(&mesh, &opts).unwrap();
        let plan = local.material_plan(&cfg).unwrap();
        let mut global = cfg.clone();
        global[key] = json!(2);
        let reference = base.material_plan(&global).unwrap();
        assert_eq!(plan["layers"], reference["layers"], "{key}");
        assert!(
            plan["layers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["model_mm3_by_slot"]["1"].as_f64().unwrap_or_default() > 0.),
            "{key}"
        );
        assert!(
            (plan["model_mm3"].as_f64().unwrap() - 1000. * local.usage().volume_cm3).abs() < 1e-6
        );
        assert!(
            local.material_plan(&json!({"filament_map":[1]})).is_err(),
            "{key}"
        );
    }
}

#[test]
fn material_boundaries_separate_only_the_affected_paths() {
    let mut mesh = support::frame(2., -8., 8., None);
    let common = run(&mesh, &[]).unwrap().distance(Role::OuterWall);
    for key in [
        "outer_wall_filament_id",
        "inner_wall_filament_id",
        "sparse_infill_filament_id",
    ] {
        let left = region([-9., 0.], &[(key, "2")]);
        mesh.set_infill_volumes(vec![left.clone()]).unwrap();
        let job = run(&mesh, &[]).unwrap();
        if key.starts_with("sparse") {
            assert!((job.distance(Role::OuterWall) - common).abs() < 1e-6);
        } else {
            assert!(job.distance(Role::OuterWall) > common * 1.3);
        }
        let report = job
            .material_plan(&serde_json::json!({"filament_map":[1,1]}))
            .unwrap();
        for row in report["layers"].as_array().unwrap() {
            assert_eq!(row["order"].as_array().unwrap().len(), 2, "{key}");
            assert!(row["model_mm3_by_slot"]["1"].as_f64().unwrap() > 0.);
        }
        mesh.set_infill_volumes(vec![left, region([0., 9.], &[(key, "2")])])
            .unwrap();
        assert!((run(&mesh, &[]).unwrap().distance(Role::OuterWall) - common).abs() < 1e-6);
    }
}

#[test]
fn material_range_is_inherited_replaced_and_restored_by_volumes() {
    use serde_json::json;
    let mut mesh = support::frame(2., -8., 8., None);
    let cfg = json!({"filament_map":[1,1,1]});
    mesh.set_layer_ranges(vec![
        "0.4,1.4,0.2,outer_wall_filament_id=2".parse().unwrap(),
    ])
    .unwrap();
    let mut replacement = region([-9., 9.], &[("outer_wall_filament_id", "3")]);
    for point in replacement.faces.iter_mut().flatten() {
        point[2] = 0.8 + point[2] * 0.1;
    }
    mesh.set_infill_volumes(vec![
        replacement,
        region([-9., 0.], &[("outer_wall_filament_id", "0")]),
    ])
    .unwrap();
    let job = run(&mesh, &[]).unwrap();
    let plan = job.material_plan(&cfg).unwrap();
    for (i, row) in plan["layers"].as_array().unwrap().iter().enumerate() {
        let amounts = row["model_mm3_by_slot"].as_object().unwrap();
        assert_eq!(amounts.contains_key("1"), (2..7).contains(&i) && i != 4);
        assert_eq!(amounts.contains_key("2"), i == 4);
    }
    let missing = job
        .material_plan(&json!({"filament_map":[1,1]}))
        .unwrap_err();
    assert!(
        missing.contains("outer_wall_filament_id") && missing.contains("Strato 5"),
        "{missing}"
    );
    for invalid in ["-1", "1.2", "65", "T1", "nil"] {
        assert!(
            mesh.set_infill_volumes(vec![region(
                [-9., 9.],
                &[("inner_wall_filament_id", invalid)]
            )])
            .is_err()
        );
    }
}

#[test]
fn bound_materials_avoid_seams_where_the_modifier_repeats_a_global_slot() {
    use serde_json::json;
    let mut mesh = support::frame(2., -8., 8., None);
    let mut motion = orca_rust_core::profile::Motion::default();
    let cfg = json!({"filament_map":[1,1],"outer_wall_filament_id":2});
    motion.bind_materials(&cfg).unwrap();
    let slice = |m: &Mesh| {
        Job::prepare_profile(
            m,
            SETTINGS,
            Process::default(),
            WallSettings::default(),
            motion.clone(),
        )
        .unwrap()
    };
    let base = slice(&mesh);
    mesh.set_infill_volumes(vec![region([-9., 0.], &[("outer_wall_filament_id", "2")])])
        .unwrap();
    let equal = slice(&mesh);
    assert_eq!(
        base.distance(Role::OuterWall),
        equal.distance(Role::OuterWall)
    );
    assert_eq!(
        base.material_plan(&cfg).unwrap(),
        equal.material_plan(&cfg).unwrap()
    );
    mesh.set_infill_volumes(vec![region([-9., 0.], &[("outer_wall_filament_id", "1")])])
        .unwrap();
    assert!(slice(&mesh).distance(Role::OuterWall) > base.distance(Role::OuterWall) * 1.3);
}

#[test]
fn painted_material_takes_precedence_over_a_region_selector() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut colors = orca_rust_core::mesh::FilamentMap::default();
    for face in 0..mesh.triangles().len() {
        colors.set(face, 3).unwrap();
    }
    mesh.set_filament_paint(colors).unwrap();
    mesh.set_infill_volumes(vec![region([-9., 9.], &[("outer_wall_filament_id", "2")])])
        .unwrap();
    let job = run(&mesh, &[]).unwrap();
    let cfg = serde_json::json!({"filament_map":[1,1,1]});
    let report = job.material_plan(&cfg).unwrap();
    assert!(report["painted_mm3_by_slot"]["2"].as_f64().unwrap() > 0.);
    for layer in report["layers"].as_array().unwrap() {
        assert_eq!(layer["order"], serde_json::json!([2]));
    }
}

fn painted_caps() -> Mesh {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut colors = orca_rust_core::mesh::FilamentMap::default();
    for (i, tri) in mesh.triangles().iter().enumerate() {
        if tri.iter().all(|p| p[2] == tri[0][2]) {
            colors.set(i, 2).unwrap();
        }
    }
    mesh.set_filament_paint(colors).unwrap();
    mesh
}

fn painted_layers(mesh: &Mesh, opts: &[(&str, &str)]) -> Vec<usize> {
    let job = run(mesh, opts).unwrap();
    (0..10).filter(|&i| !job.painted(i).is_empty()).collect()
}

#[test]
fn paint_depth_uses_the_largest_region_and_falls_back_to_local_shells() {
    let mut mesh = painted_caps();
    let opts = [("top_shell_layers", "2"), ("bottom_shell_layers", "2")];
    mesh.set_infill_volumes(vec![
        region([-8., 0.], &[("top_color_penetration_layers", "4")]),
        region(
            [0., 8.],
            &[
                ("top_color_penetration_layers", "1"),
                ("bottom_color_penetration_layers", "0"),
                ("bottom_shell_layers", "3"),
            ],
        ),
        region([10., 14.], &[("top_color_penetration_layers", "8")]),
    ])
    .unwrap();
    assert_eq!(painted_layers(&mesh, &opts), [0, 1, 2, 6, 7, 8, 9]);
    let saved = mesh.to_3mf(Default::default(), [40., 40.]).unwrap();
    let model = orca_rust_core::mesh::Model::from_3mf(&saved).unwrap();
    assert_eq!(
        model.mesh.infill_volumes()[0].options,
        mesh.infill_volumes()[0].options
    );
    assert_eq!(painted_layers(&model.mesh, &opts), [0, 1, 2, 6, 7, 8, 9]);
}

#[test]
fn paint_depth_range_affects_caps_outside_the_range_and_preserves_a_deeper_profile() {
    use orca_rust_core::mesh::LayerRange;
    let mut mesh = painted_caps();
    let range = LayerRange {
        start: 0.4,
        end: 1.6,
        height: 0.2,
        options: [
            ("top_color_penetration_layers".into(), "1".into()),
            ("bottom_color_penetration_layers".into(), "4".into()),
        ]
        .into(),
        ..Default::default()
    };
    mesh.set_layer_ranges(vec![range.clone()]).unwrap();
    let saved = mesh.to_3mf(Default::default(), [40., 40.]).unwrap();
    let model = orca_rust_core::mesh::Model::from_3mf(&saved).unwrap();
    assert_eq!(model.mesh.layer_ranges(), &[range]);
    assert_eq!(
        painted_layers(&model.mesh, &[("top_color_penetration_layers", "3")]),
        [0, 1, 2, 3, 7, 8, 9]
    );
}

#[test]
fn invalid_local_paint_depths_are_rejected() {
    let mut mesh = painted_caps();
    for key in [
        "top_color_penetration_layers",
        "bottom_color_penetration_layers",
    ] {
        for value in ["-1", "1.5", "20%", "2147483648"] {
            assert!(
                mesh.set_infill_volumes(vec![region([-8., 8.], &[(key, value)])])
                    .is_err()
            );
            assert!(
                mesh.set_layer_ranges(vec![orca_rust_core::mesh::LayerRange {
                    end: 1.,
                    height: 0.2,
                    options: [(key.into(), value.into())].into(),
                    ..Default::default()
                }])
                .is_err()
            );
        }
    }
}

#[test]
fn painted_roof_bridges_over_a_different_filament_without_a_false_support_ring() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut colors = orca_rust_core::mesh::FilamentMap::default();
    for face in [8, 9] {
        colors.set(face, 2).unwrap();
    }
    mesh.set_filament_paint(colors).unwrap();
    mesh.set_infill_volumes(vec![region(
        [-9., 9.],
        &[
            ("top_shell_layers", "4"),
            ("top_color_penetration_layers", "0"),
        ],
    )])
    .unwrap();
    for mode in ["classic", "arachne"] {
        let job = run(
            &mesh,
            &[
                ("wall_generator", mode),
                ("top_shell_layers", "2"),
                ("bottom_shell_layers", "2"),
                ("top_color_penetration_layers", "3"),
            ],
        )
        .unwrap();
        assert_eq!(with_role(&job, Role::InternalBridge), [7]);
        let roof = &job.layers()[6].moves;
        let painted = |i| {
            job.painted(6)
                .iter()
                .any(|span| span.movement == i && span.filament == 2)
        };
        for (i, m) in roof.iter().enumerate() {
            if matches!(m.role, Role::InternalBridge | Role::Solid) {
                assert_eq!(painted(i), m.role == Role::InternalBridge, "{mode}: {m:?}");
            }
        }
        assert!(!job.layers()[5].moves.iter().any(|m| m.role == Role::Solid));
    }
}

#[test]
fn overlapping_paint_projections_respect_surface_then_filament_order() {
    for (top, bottom) in [(2, 0), (0, 2), (2, 3), (3, 2)] {
        let mut mesh = support::frame(2., -8., 8., None);
        let mut paint = orca_rust_core::mesh::FilamentMap::default();
        for face in 8..12 {
            paint
                .set(face, if face < 10 { top } else { bottom })
                .unwrap();
        }
        mesh.set_filament_paint(paint).unwrap();
        let job = run(
            &mesh,
            &[
                ("top_shell_layers", "2"),
                ("bottom_shell_layers", "2"),
                ("top_color_penetration_layers", "10"),
                ("bottom_color_penetration_layers", "10"),
            ],
        )
        .unwrap();
        for (i, face) in [(0, bottom), (9, top)] {
            let paint = job.painted(i);
            assert_eq!(paint.is_empty(), face == 0);
            assert!(paint.iter().all(|span| span.filament == face));
        }
        // Both caps reach across the center. Filament 2 precedes 3 even
        // close to the other face, while a wider projection keeps its rim.
        let overlap = if top == 2 { 2 } else { 7 };
        let other = if top == 2 { bottom } else { top };
        assert!(job.painted(overlap).iter().any(|span| span.filament == 2));
        if other != 0 {
            assert!(
                job.painted(overlap)
                    .iter()
                    .any(|span| span.filament == other)
            );
        }
    }
}

#[test]
fn growing_painted_roof_lands_on_walls_without_short_transverse_strokes() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut colors = orca_rust_core::mesh::FilamentMap::default();
    for face in [8, 9] {
        colors.set(face, 2).unwrap();
    }
    mesh.set_filament_paint(colors).unwrap();
    let job = run(
        &mesh,
        &[
            ("wall_generator", "classic"),
            ("top_shell_layers", "2"),
            ("bottom_shell_layers", "2"),
            ("top_color_penetration_layers", "3"),
            ("infill_anchor_max", "0"),
        ],
    )
    .unwrap();
    assert_eq!(with_role(&job, Role::InternalBridge), [9]);
    let roof = &job.layers()[8].moves;
    let strokes: Vec<_> = roof
        .iter()
        .filter(|m| m.role == Role::InternalBridge)
        .collect();
    // Orca's fixed grid has 28 bridge lines and 27 connecting turns.
    assert_eq!(strokes.len(), 55);
    assert!(
        strokes
            .iter()
            .all(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) > 0.4)
    );
    for layer in &job.layers()[7..=8] {
        assert!(!layer.moves.iter().any(|m| m.role == Role::Solid));
    }
}

#[test]
fn painted_frame_uses_the_inner_wall_for_bridge_clearance_and_returns() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut paint = orca_rust_core::mesh::FilamentMap::default();
    for face in [8, 9] {
        paint.set(face, 2).unwrap();
    }
    mesh.set_filament_paint(paint).unwrap();
    for mode in ["classic", "arachne"] {
        let job = run(
            &mesh,
            &[
                ("wall_generator", mode),
                ("top_shell_layers", "5"),
                ("bottom_shell_layers", "2"),
                ("top_color_penetration_layers", "6"),
                ("infill_anchor_max", "0"),
            ],
        )
        .unwrap();
        let layer = &job.layers()[5];
        let mut rim = Vec::new();
        let mut center = false;
        for (i, m) in layer.moves.iter().enumerate() {
            if !matches!(m.role, Role::Solid | Role::InternalBridge) {
                continue;
            }
            if job
                .painted(5)
                .iter()
                .any(|span| span.movement == i && span.filament == 2)
            {
                assert_eq!(m.role, Role::InternalBridge);
                center = true;
            } else {
                rim.push(m);
            }
        }
        assert!(center && !rim.is_empty());
        if mode == "classic" {
            assert!(rim.iter().all(|m| m.role == Role::Solid));
        } else {
            assert!(rim.iter().all(|m| m.role == Role::InternalBridge));
            // Both sides of the bore have a return along its inner contour.
            // Orca measures 10.05 mm between the two corner transitions.
            let returns = rim
                .iter()
                .filter(|m| {
                    let length = (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]);
                    (9.9..10.2).contains(&length)
                })
                .count();
            assert_eq!(returns, 2);
            assert!(job.layers()[4].moves.iter().any(|m| m.role == Role::Solid));
        }
    }
}

#[test]
fn three_color_roof_leaves_no_detached_bridge_strokes_inside_the_wall() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut paint = orca_rust_core::mesh::FilamentMap::default();
    for face in 8..12 {
        paint.set(face, if face < 10 { 3 } else { 2 }).unwrap();
    }
    mesh.set_filament_paint(paint).unwrap();
    let job = run(
        &mesh,
        &[
            ("wall_generator", "arachne"),
            ("top_shell_layers", "2"),
            ("bottom_shell_layers", "2"),
            ("top_color_penetration_layers", "3"),
            ("bottom_color_penetration_layers", "8"),
            ("infill_anchor_max", "0"),
        ],
    )
    .unwrap();
    let bridge: Vec<_> = job.layers()[8]
        .moves
        .iter()
        .filter(|m| m.role == Role::InternalBridge)
        .collect();
    assert!(!bridge.is_empty());
    assert!(
        bridge
            .iter()
            .all(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) > 0.1)
    );
}

#[test]
fn second_internal_bridge_crosses_the_color_change_only_once() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut paint = orca_rust_core::mesh::FilamentMap::default();
    for face in [8, 9] {
        paint.set(face, 2).unwrap();
    }
    mesh.set_filament_paint(paint).unwrap();
    for generator in ["classic", "arachne"] {
        for (setting, repeat) in [
            ("external_bridge_only", false),
            ("internal_bridge_only", true),
            ("apply_to_all", true),
        ] {
            let job = run(
                &mesh,
                &[
                    ("wall_generator", generator),
                    ("top_shell_layers", "4"),
                    ("bottom_shell_layers", "2"),
                    ("top_color_penetration_layers", "3"),
                    ("infill_anchor_max", "0"),
                    ("enable_extra_bridge_layer", setting),
                ],
            )
            .unwrap();
            let layers = with_role(&job, Role::InternalBridge);
            assert_eq!(layers, if repeat { vec![7, 8] } else { vec![7] });
            if !repeat {
                continue;
            }
            let direction = |index: usize| {
                let mut axis = None;
                for (i, m) in job.layers()[index].moves.iter().enumerate() {
                    if m.role != Role::InternalBridge {
                        continue;
                    }
                    assert_eq!(
                        job.painted(index)
                            .iter()
                            .any(|span| span.movement == i && span.filament == 2),
                        index == 7
                    );
                    let x = (m.from[0] - m.to[0]).abs();
                    let y = (m.from[1] - m.to[1]).abs();
                    if x.max(y) > 5. {
                        assert!(x.min(y) < 1e-5);
                        axis = Some(x > y);
                    }
                }
                axis.unwrap()
            };
            assert_ne!(direction(6), direction(7));
            assert!(job.layers()[8].moves.iter().any(|m| m.role == Role::Solid));
        }
    }
}

#[test]
fn second_bridge_includes_the_overlap_on_both_sides_of_a_narrow_frame() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut paint = orca_rust_core::mesh::FilamentMap::default();
    for face in [8, 9] {
        paint.set(face, 2).unwrap();
    }
    mesh.set_filament_paint(paint).unwrap();
    for mode in ["classic", "arachne"] {
        let job = run(
            &mesh,
            &[
                ("wall_generator", mode),
                ("top_shell_layers", "5"),
                ("bottom_shell_layers", "2"),
                ("top_color_penetration_layers", "4"),
                ("enable_extra_bridge_layer", "internal_bridge_only"),
                ("infill_anchor_max", "0"),
            ],
        )
        .unwrap();
        let mut roles = [false; 2];
        for (i, m) in job.layers()[6].moves.iter().enumerate() {
            assert_ne!(m.role, Role::Solid, "{mode}");
            if m.role == Role::InternalBridge {
                let painted = job
                    .painted(6)
                    .iter()
                    .any(|span| span.movement == i && span.filament == 2);
                roles[usize::from(painted)] = true;
            }
        }
        assert_eq!(roles, [true, true]);
    }
}
