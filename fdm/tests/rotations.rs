use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::{Mesh, Pose},
    profile::Profile,
    rotation::Template,
    slice::Volume,
    walls::WallSettings,
};
mod support;

fn prepare(profile: &Profile) -> Job {
    slice(&support::stock(2., false), profile)
}
fn slice(mesh: &Mesh, profile: &Profile) -> Job {
    let mut settings = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        position: [10., 10.],
        height: 0.2,
        width: 0.4,
    };
    let (mut p, mut walls) = (Process::default(), WallSettings::default());
    let (motion, ignored) = profile.apply(&mut settings, &mut p, &mut walls).unwrap();
    assert!(ignored.is_empty());
    Job::prepare_profile(mesh, settings, p, walls, motion).unwrap()
}

fn direction(job: &Job, i: usize, role: Role, want: f64) {
    let path = job.layers()[i]
        .moves
        .iter()
        .filter(|m| m.role == role)
        .map(|m| {
            let x = m.to[0] - m.from[0];
            let y = m.to[1] - m.from[1];
            (x.hypot(y), y.atan2(x))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap();
    assert!(
        (path.1 - want.to_radians()).sin().abs() < 1e-6,
        "layer {i} {role:?} {} vs {want}",
        path.1.to_degrees()
    );
}
fn solid(profile: &Profile, expected: &[f64]) {
    let job = prepare(profile);
    assert_eq!(job.layers().len(), 10);
    for (i, &angle) in expected.iter().enumerate() {
        let role = match i {
            0 => Role::Bottom,
            9 => Role::Top,
            _ => Role::Solid,
        };
        direction(&job, i, role, angle);
    }
}
#[test]
fn solid_rotation_is_part_of_the_toolpath_cache_key() {
    let mut profile = Profile::default();
    profile.put("solid_infill_direction", "7");
    for (text, expected) in [
        ("0,30,60", [0., 30., 60., 0., 30., 60., 0., 30., 60., 0.]),
        ("+5#5", [5., 5., 5., 5., 5., 10., 10., 10., 10., 10.]),
        (
            "30!,+10",
            [30., 40., 50., 60., 70., 80., 90., 100., 110., 120.],
        ),
        (
            "+30*2/2,90",
            [15., 30., 15., 30., 90., 105., 120., 105., 120., 90.],
        ),
        (
            "30B,45T",
            [30., 45., 30., 45., 30., 45., 30., 45., 30., 45.],
        ),
        (
            "+20B,-10T",
            [20., 40., 60., 50., 40., 30., 50., 70., 90., 75.],
        ),
    ] {
        profile.put("solid_infill_rotate_template", text);
        solid(&profile, &expected);
    }
}
#[test]
fn lengths_and_percentages_follow_model_height() {
    for t in [
        "+90/50%",
        "+90/1mm",
        "+90/0.1cm",
        "+90/0.001m",
        "+90/5#",
        "+25%/5",
    ] {
        let mut p = Profile::default();
        p.put("solid_infill_rotate_template", t);
        solid(&p, &[18., 36., 54., 72., 90., 108., 126., 144., 162., 180.]);
    }
}
#[test]
fn half_height_tie_and_precise_layers_use_actual_z_for_the_ramp() {
    let p = Profile::from_json(
        r#"{"initial_layer_print_height":0.3,"precise_z_height":1,
        "solid_infill_rotate_template":"+90/3"}"#,
    )
    .unwrap();
    let job = prepare(&p);
    assert_eq!(job.layers().len(), 10);
    assert!((job.layers()[5].thickness - 0.18).abs() < 1e-6);
    for (i, angle) in [
        (0, 90. * 0.3 / 0.7),
        (1, 90. * 0.5 / 0.7),
        (4, 90. + 90. * 0.4 / 0.58),
        (9, 90. + 90. * 0.18 / 0.38),
    ] {
        let role = match i {
            0 => Role::Bottom,
            9 => Role::Top,
            _ => Role::Solid,
        };
        direction(&job, i, role, angle);
    }
}
#[test]
fn bridge_follows_previous_sparse_angle_and_templates_start_after_the_raft() {
    let mut p = Profile::from_json(include_str!("../examples/rotations.json")).unwrap();
    p.put("raft_layers", "3");
    p.put("infill_direction", "80");
    p.put("internal_bridge_angle", "10");
    p.put("relative_bridge_angle", "1");
    p.put("enable_extra_bridge_layer", "internal_bridge_only");
    let job = prepare(&p);
    direction(&job, 3, Role::Bottom, 15.);
    for (i, angle) in [90., 0., 30., 60.].into_iter().enumerate() {
        direction(&job, i + 6, Role::Sparse, angle);
    }
    direction(&job, 10, Role::InternalBridge, 160.);
    direction(&job, 11, Role::InternalBridge, 250.);
    direction(&job, 12, Role::Top, 75.);
}
#[test]
fn diagonal_returns_use_inset_boundary_and_respect_the_anchor_limit() {
    let mut profile = Profile::from_json(include_str!("../examples/rotations.json")).unwrap();
    profile.put("sparse_infill_rotate_template", "20");
    for (limit, expected) in [("20", 1), ("1", 1), ("0", 5)] {
        profile.put("infill_anchor_max", limit);
        let job = prepare(&profile);
        let rows: Vec<_> = job.layers()[3]
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
            .collect();
        assert_eq!(
            1 + rows.windows(2).filter(|p| p[0].to != p[1].from).count(),
            expected
        );
        if expected == 1 {
            for m in &rows[..rows.len() - 1] {
                let edge = m.to.map(|x| (x - 14.).abs()).into_iter().fold(0., f64::max);
                assert!((edge - 3.4965).abs() < 0.001);
            }
        }
    }
}
#[test]
fn face_overrides_and_ironing_use_the_selected_direction() {
    let mut profile = Profile::from_json(include_str!("../examples/rotations.json")).unwrap();
    profile.put("ironing_type", "top");
    profile.put("ironing_angle", "25");
    profile.put("bottom_layer_direction", "17");
    for (face, fixed, want) in [("-1", "0", 100.), ("55", "0", 80.), ("55", "1", 25.)] {
        profile.put("top_layer_direction", face);
        profile.put("ironing_angle_fixed", fixed);
        let job = prepare(&profile);
        direction(&job, 0, Role::Bottom, 17.);
        direction(&job, 9, Role::Top, if face == "55" { 55. } else { 75. });
        direction(&job, 9, Role::Ironing, want);
        assert!(job.distance(Role::Ironing) > 560.);
        let code = job.simulation_gcode();
        assert!(code.contains(";TYPE:Ironing\n;HEIGHT:0.005000\n;WIDTH:0.401073"));
    }
}
#[test]
fn invalid_expressions_are_rejected_and_empty_restores_normal_rotation() {
    for invalid in [
        ",", "30,,60", "30,", "NaN", "+inf", "30°", "+5#0", "2/1kg", "0*,15*", "*2", "0**5", "3/-",
        "1e999",
    ] {
        assert!(invalid.parse::<Template>().is_err(), "{invalid}");
    }
    assert!("0".repeat(513).parse::<Template>().is_err());
    let mut p = Profile::default();
    p.put("solid_infill_rotate_template", "");
    assert_eq!(
        prepare(&p).simulation_gcode(),
        prepare(&Profile::default()).simulation_gcode()
    );
}
#[test]
fn random_curves_are_repeatable_and_finite() {
    for t in ["+60~4", "+60^5"] {
        let mut p = Profile::default();
        p.put("solid_infill_rotate_template", t);
        let job = prepare(&p);
        assert_eq!(job.simulation_gcode(), prepare(&p).simulation_gcode());
        assert!(
            job.layers()
                .iter()
                .flat_map(|l| &l.moves)
                .all(|m| m.to.into_iter().all(f64::is_finite))
        );
    }
}

#[test]
fn repeated_sub_layer_ranges_never_lose_the_solid_fill() {
    let mut profile = Profile::default();
    profile.put("solid_infill_rotate_template", "+15*3/0.1mm");
    solid(&profile, &[30., 15., 15.]);
}

#[test]
fn oblique_dense_rows_skip_corners_that_cannot_fit_a_turn() {
    let mut profile = Profile::default();
    profile.put("bottom_layer_direction", "87");
    let job = prepare(&profile);
    let rows = job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.role == Role::Bottom && (m.to[1] - m.from[1]).abs() > 0.1)
        .count();
    assert_eq!(rows, 19);
}

#[test]
fn placement_and_geometry_have_distinct_infill_frames() {
    let stock = support::stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/orientation.json")).unwrap();
    let placed = stock
        .oriented(Pose {
            instance_z: 30.,
            ..Pose::default()
        })
        .unwrap()
        .unwrap();
    let rotated = stock
        .oriented(Pose {
            object: [0., 0., 30.],
            ..Pose::default()
        })
        .unwrap()
        .unwrap();
    assert_eq!(placed.triangles(), rotated.triangles());
    for (mesh, angle) in [(&placed, 30.), (&rotated, 0.)] {
        let job = slice(mesh, &profile);
        direction(&job, 0, Role::Bottom, 21. + angle);
        direction(&job, 1, Role::Solid, 97. + angle);
        direction(&job, 3, Role::Sparse, 95. + angle);
        direction(&job, 9, Role::Top, 17. + angle);
    }
    profile.put("align_infill_direction_to_model", "0");
    assert_eq!(
        slice(&placed, &profile).simulation_gcode(),
        slice(&rotated, &profile).simulation_gcode()
    );
}

#[test]
fn templates_iron_and_bridges_rotate_once_including_horizontal_override() {
    let placed = support::stock(2., false)
        .oriented(Pose {
            object: [0., 0., 30.],
            instance_z: -30.,
        })
        .unwrap()
        .unwrap();
    let mut p = Profile::from_json(include_str!("../examples/rotations.json")).unwrap();
    p.put("align_infill_direction_to_model", "1");
    p.put("ironing_type", "top");
    p.put("ironing_angle", "25");
    p.put("filament_shrink", "98%");
    p.put("internal_bridge_angle", "30");
    for (relative, fixed, bridge, iron) in [("0", "1", 0., -5.), ("1", "0", 150., 70.)] {
        p.put("relative_bridge_angle", relative);
        p.put("ironing_angle_fixed", fixed);
        let job = slice(&placed, &p);
        direction(&job, 0, Role::Bottom, -15.);
        direction(&job, 3, Role::Sparse, 60.);
        direction(&job, 7, Role::InternalBridge, bridge);
        direction(&job, 9, Role::Top, 45.);
        direction(&job, 9, Role::Ironing, iron);
    }
}

#[test]
fn quarter_turns_rebase_the_model_and_check_new_build_limits() {
    let mesh = support::stock(2., false);
    assert!(
        mesh.oriented(Pose {
            object: [0., 360., -720.],
            instance_z: 360.
        })
        .unwrap()
        .is_none()
    );
    for value in [f64::INFINITY, f64::NAN] {
        assert!(
            mesh.oriented(Pose {
                instance_z: value,
                ..Pose::default()
            })
            .is_err()
        );
        assert!(
            mesh.oriented(Pose {
                object: [value, 0., 0.],
                ..Pose::default()
            })
            .is_err()
        );
    }
    for (object, first) in [
        ([90., 0., 0.], [0., 5., -3.]),
        ([0., 90., 0.], [3., 0., 5.]),
        ([90., 90., 90.], [3., 0., 5.]),
    ] {
        let turned = mesh
            .oriented(Pose {
                object,
                instance_z: 0.,
            })
            .unwrap()
            .unwrap();
        assert_eq!(turned.triangles()[0][0], first);
        assert_eq!(turned.base(), -3.);
        let s = Settings {
            volume: Volume {
                x: 100.,
                y: 100.,
                z: 3.,
            },
            position: [10., 10.],
            height: 0.2,
            width: 0.4,
        };
        assert!(Job::prepare(&turned, s).is_err());
        assert_eq!(slice(&turned, &Profile::default()).layers().len(), 40);
    }
}

#[test]
fn negative_absolute_bridge_uses_the_solid_template_for_the_raster() {
    let placed = support::stock(2., false)
        .oriented(Pose {
            instance_z: -60.,
            ..Pose::default()
        })
        .unwrap()
        .unwrap();
    let mut p = Profile::from_json(include_str!("../examples/rotations.json")).unwrap();
    p.put("align_infill_direction_to_model", "1");
    p.put("internal_bridge_angle", "40");
    direction(&slice(&placed, &p), 7, Role::InternalBridge, 0.);
    p.put("solid_infill_rotate_template", "");
    p.put("solid_infill_direction", "7");
    direction(&slice(&placed, &p), 7, Role::InternalBridge, 37.);
}

fn modifier(opts: &[(&str, &str)]) -> orca_rust_core::mesh::InfillVolume {
    orca_rust_core::mesh::InfillVolume {
        faces: support::frame(2., -1., 9., None).triangles().to_vec(),
        options: opts
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

#[test]
fn local_templates_follow_object_layers_and_restore_the_profile_outside_the_mask() {
    let mut profile = Profile::from_json(include_str!("../examples/rotations.json")).unwrap();
    profile.put("top_shell_layers", "0");
    profile.put("bottom_shell_layers", "0");
    profile.put("align_infill_direction_to_model", "1");
    let mut mesh = support::stock(2., false);
    let mut mid = modifier(&[
        ("sparse_infill_rotate_template", "10,20,40"),
        ("align_infill_direction_to_model", "0"),
    ]);
    for v in mid.faces.iter_mut().flatten() {
        v[2] = 0.6 + 0.4 * v[2];
    }
    mesh.set_infill_volumes(vec![mid]).unwrap();
    let placed = mesh
        .oriented(Pose {
            instance_z: 30.,
            ..Pose::default()
        })
        .unwrap()
        .unwrap();
    let job = slice(&placed, &profile);
    for (i, want) in [30., 60., 90., 10., 20., 40., 10., 120., 30., 60.]
        .into_iter()
        .enumerate()
    {
        direction(&job, i, Role::Sparse, want);
    }
}

#[test]
fn local_solid_template_respects_face_and_ironing_precedence() {
    let mut profile = Profile::from_json(include_str!("../examples/rotations.json")).unwrap();
    profile.put("ironing_type", "top");
    profile.put("ironing_angle", "25");
    let mut mesh = support::stock(2., false);
    for fixed in [false, true] {
        mesh.set_infill_volumes(vec![
            modifier(&[
                ("solid_infill_rotate_template", "15,65"),
                ("align_infill_direction_to_model", "1"),
            ]),
            modifier(&[
                ("top_layer_direction", "17"),
                ("bottom_layer_direction", "21"),
                ("ironing_angle_fixed", if fixed { "1" } else { "0" }),
            ]),
        ])
        .unwrap();
        let placed = mesh
            .oriented(Pose {
                instance_z: -30.,
                ..Pose::default()
            })
            .unwrap()
            .unwrap();
        let job = slice(&placed, &profile);
        direction(&job, 0, Role::Bottom, -9.);
        direction(&job, 1, Role::Solid, 35.);
        direction(&job, 9, Role::Top, -13.);
        direction(&job, 9, Role::Ironing, if fixed { -5. } else { 12. });
    }
}

#[test]
fn empty_local_sequences_clear_inherited_templates_after_3mf_round_trip() {
    let mut profile = Profile::from_json(include_str!("../examples/rotations.json")).unwrap();
    let mut mesh = support::stock(2., false);
    let mut plain = profile.clone();
    for key in [
        "sparse_infill_rotate_template",
        "solid_infill_rotate_template",
    ] {
        plain.put(key, "");
    }
    let baseline = slice(&mesh, &plain).simulation_gcode();
    let list = "15,60,".repeat(15) + "90";
    mesh.set_infill_volumes(vec![
        modifier(&[("solid_infill_rotate_template", &list)]),
        modifier(&[
            ("sparse_infill_rotate_template", ""),
            ("solid_infill_rotate_template", ""),
        ]),
    ])
    .unwrap();
    let data = mesh.to_3mf(Pose::default(), [10., 10.]).unwrap();
    let back = orca_rust_core::mesh::Model::from_3mf(&data).unwrap();
    assert_eq!(
        back.mesh.infill_volumes()[0].options["solid_infill_rotate_template"],
        list
    );
    assert_eq!(
        back.mesh.infill_volumes()[1].options["solid_infill_rotate_template"],
        ""
    );
    profile.put("sparse_infill_rotate_template", "45");
    let local = slice(&back.mesh, &profile).simulation_gcode();
    assert!(local == baseline);
}

#[test]
fn invalid_local_directions_leave_existing_modifiers_intact() {
    let mut mesh = support::stock(2., false);
    let good = modifier(&[("center_of_surface_pattern", "each_model")]);
    mesh.set_infill_volumes(vec![good.clone()]).unwrap();
    for entry in [
        ("sparse_infill_rotate_template", "15/abc"),
        ("solid_infill_rotate_template", &"1,".repeat(257)),
        ("align_infill_direction_to_model", "maybe"),
        ("center_of_surface_pattern", "each_volume"),
    ] {
        assert!(mesh.set_infill_volumes(vec![modifier(&[entry])]).is_err());
        assert_eq!(mesh.infill_volumes(), std::slice::from_ref(&good));
    }
}

#[test]
fn nested_surface_pattern_inherits_the_local_center() {
    let source = support::stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/plane_paths.json")).unwrap();
    profile.put("bottom_surface_pattern", "rectilinear");
    let mut half = modifier(&[("bottom_surface_pattern", "archimedeanchords")]);
    for v in half.faces.iter_mut().flatten() {
        v[0] = v[0].min(4.);
    }
    let mut mesh = source.clone();
    mesh.set_infill_volumes(vec![half.clone()]).unwrap();
    let mut moves = |m: &Mesh, scope: &str| {
        profile.put("center_of_surface_pattern", scope);
        slice(m, &profile).layers()[0]
            .moves
            .iter()
            .filter(|m| m.role == Role::Bottom)
            .map(|m| (m.from, m.to))
            .collect::<Vec<_>>()
    };
    let expected = moves(&mesh, "each_model");
    assert_ne!(expected, moves(&mesh, "each_surface"));
    mesh.set_infill_volumes(vec![
        modifier(&[("center_of_surface_pattern", "each_model")]),
        half,
    ])
    .unwrap();
    let actual = moves(&mesh, "each_surface");
    assert_eq!(actual.len(), expected.len());
    for ((a, b), (c, d)) in actual.into_iter().zip(expected) {
        for (u, v) in [(a, c), (b, d)] {
            assert!((u[0] - v[0]).hypot(u[1] - v[1]) < 1e-6);
        }
    }
}

#[test]
fn rotating_a_split_face_preserves_the_local_spiral_center() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    profile.put("initial_layer_line_width", "0.4");
    profile.put("solid_infill_direction", "45");
    let mut mesh = support::stock(2., false);
    let mut half = modifier(&[
        ("bottom_surface_pattern", "octagramspiral"),
        ("center_of_surface_pattern", "each_surface"),
    ]);
    for v in half.faces.iter_mut().flatten() {
        v[1] = v[1].min(4.);
    }
    mesh.set_infill_volumes(vec![half]).unwrap();
    let center = |angle: f64| {
        let placed = mesh
            .oriented(Pose {
                instance_z: angle,
                ..Pose::default()
            })
            .unwrap();
        let job = slice(placed.as_ref().unwrap_or(&mesh), &profile);
        let moves = &job.layers()[0].moves;
        let mid = [0, 1].map(|axis| {
            let outer = moves
                .iter()
                .filter(|m| m.role == Role::OuterWall)
                .flat_map(|m| [m.from[axis], m.to[axis]]);
            (outer.clone().fold(f64::INFINITY, f64::min) + outer.fold(f64::NEG_INFINITY, f64::max))
                * 0.5
        });
        let (sin, cos) = angle.to_radians().sin_cos();
        moves
            .iter()
            .filter(|m| m.role == Role::Bottom)
            .flat_map(|m| [m.from, m.to])
            .map(|p| {
                let x = p[0] - mid[0];
                let y = p[1] - mid[1];
                [x * cos + y * sin, y * cos - x * sin]
            })
            .min_by(|a, b| {
                let distance = |p: &[f64; 2]| p[0].hypot(p[1] + 1.65);
                distance(a).total_cmp(&distance(b))
            })
            .unwrap()
    };
    let a = center(0.);
    let b = center(30.);
    assert!(a[0].abs() < 0.001 && (a[1] + 1.65).abs() < 0.1);
    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.001, "{a:?} {b:?}");
}
