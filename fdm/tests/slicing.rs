mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};

fn slice(json: &str) -> Result<Job, String> {
    let mut settings = Settings {
        position: [10., 10.],
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        width: 0.4,
        height: 0.2,
    };
    let (mut process, mut walls) = (Process::default(), WallSettings::default());
    let (motion, ignored) =
        Profile::from_json(json)?.apply(&mut settings, &mut process, &mut walls)?;
    assert!(ignored.is_empty());
    Job::prepare_profile(&support::stock(2., true), settings, process, walls, motion)
}

#[test]
fn closing_holes_precedes_hole_compensation() {
    let closed = slice(r#"{"slicing_mode":"close_holes","xy_hole_compensation":0.2}"#).unwrap();
    let open = slice(r#"{"slicing_mode":"regular","xy_hole_compensation":0.2}"#).unwrap();
    let uncorrected = slice(r#"{"slicing_mode":"close_holes"}"#).unwrap();
    assert_eq!(closed.simulation_gcode(), uncorrected.simulation_gcode());
    assert!(open.distance(Role::OuterWall) > 1.5 * closed.distance(Role::OuterWall));
}

fn values(code: &str, axis: char) -> Vec<f64> {
    code.lines()
        .filter(|l| l.starts_with("G1 "))
        .flat_map(|l| l.split(';').next().unwrap().split_whitespace())
        .filter_map(|s| s.strip_prefix(axis))
        .map(|v| v.parse().unwrap())
        .collect()
}

#[test]
fn absolute_and_relative_e_agree_at_every_high_precision_move() {
    let absolute = slice(r#"{"use_relative_e_distances":0,"high_precision_gcode":1}"#)
        .unwrap()
        .simulation_gcode();
    let relative = slice(
        r#"{"use_relative_e_distances":true,"high_precision_gcode":true,"gcode_comments":1}"#,
    )
    .unwrap()
    .simulation_gcode();
    assert!(absolute.contains("\nM82\nG92 E0\n"));
    assert!(relative.contains("\nM83 ; relative extrusion\n"));
    assert!(
        relative
            .lines()
            .filter(|l| l.starts_with('G'))
            .all(|l| l.contains(" ; "))
    );
    let (a, b) = (values(&absolute, 'E'), values(&relative, 'E'));
    assert!(a.len() > 100 && a.len() == b.len());
    let mut sum = 0.;
    for (pos, delta) in a.into_iter().zip(b) {
        sum += delta;
        assert!((pos - sum).abs() < 1.01e-6);
    }
    let standard = slice(r#"{"high_precision_gcode":"0","gcode_comments":false}"#)
        .unwrap()
        .simulation_gcode();
    assert!(standard.contains("G1 Z0.200 F"));
    for line in standard.lines().filter(|l| l.starts_with("G1 ")) {
        for word in line.split_whitespace().skip(1) {
            assert_eq!(
                word.split_once('.').unwrap().1.len(),
                if word.starts_with('E') { 5 } else { 3 }
            );
        }
    }
}

#[test]
fn z_offset_shifts_all_scarf_commands_and_preserves_layer_geometry() {
    let mut options: serde_json::Value =
        serde_json::from_str(include_str!("../examples/scarf.json")).unwrap();
    let original = slice(&options.to_string()).unwrap();
    options["z_offset"] = (-0.0234).into();
    let shifted = slice(&options.to_string()).unwrap();
    assert_eq!(original.layers()[0].z, shifted.layers()[0].z);
    let (a, b) = (original.simulation_gcode(), shifted.simulation_gcode());
    assert_eq!(values(&a, 'E'), values(&b, 'E'));
    let (a, b) = (values(&a, 'Z'), values(&b, 'Z'));
    assert!(a.len() > original.layers().len() && a.len() == b.len());
    for (before, after) in a.into_iter().zip(b) {
        assert!((before - after - 0.0234).abs() < 1e-8);
    }
}

#[test]
fn invalid_slice_and_output_options_are_rejected() {
    for profile in [
        r#"{"slicing_mode":"unknown"}"#,
        r#"{"slice_closing_radius":-1}"#,
        r#"{"slice_closing_radius":10000}"#,
        r#"{"resolution":"-0.001"}"#,
        r#"{"z_offset":"NaN"}"#,
        r#"{"use_relative_e_distances":2}"#,
        r#"{"gcode_comments":"maybe"}"#,
        r#"{"gcode_add_line_number":2}"#,
        r#"{"high_precision_gcode":"nil"}"#,
    ] {
        assert!(slice(profile).is_err(), "{profile}");
    }
}

#[test]
fn numbering_covers_every_line_after_formatting_and_scripts() {
    let mut profile = serde_json::json!({
        "high_precision_gcode": true,
        "gcode_comments": 1,
        "layer_change_gcode": "; TEST [layer_num]\nM117 Livello [layer_num]",
        "gcode_label_objects": 1,
        "filament_density": 1.24
    });
    let original = slice(&profile.to_string()).unwrap().simulation_gcode();
    assert!(original.contains("M117 Livello"));
    assert!(original.contains("; total filament used [g]"));
    for enabled in [serde_json::json!(true), serde_json::json!("1")] {
        profile["gcode_add_line_number"] = enabled;
        let code = slice(&profile.to_string()).unwrap().simulation_gcode();
        assert!(code.starts_with("N1 ; SIMULATION ONLY - NOT FOR PRINTERS\n"));
        assert_eq!(original.lines().count(), code.lines().count());
        for (i, (a, b)) in original
            .split_inclusive('\n')
            .zip(code.split_inclusive('\n'))
            .enumerate()
        {
            assert_eq!(b, format!("N{} {a}", i + 1));
        }
    }
    profile["gcode_add_line_number"] = serde_json::json!(false);
    assert_eq!(
        slice(&profile.to_string()).unwrap().simulation_gcode(),
        original
    );
}

#[test]
fn negative_volume_cuts_a_bore_even_when_closing_input_holes() {
    let mut mesh = support::stock(2., false);
    mesh.set_negative_volumes(vec![support::frame(2., 2., 6., None).triangles().to_vec()])
        .unwrap();
    let mut settings = Settings {
        position: [10., 10.],
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        width: 0.4,
        height: 0.2,
    };
    for mode in ["classic", "arachne"] {
        let (mut process, mut walls) = (Process::default(), WallSettings::default());
        let profile = Profile::from_json(&format!(
            r#"{{"slicing_mode":"close_holes","wall_generator":"{mode}"}}"#
        ))
        .unwrap();
        let (motion, _) = profile
            .apply(&mut settings, &mut process, &mut walls)
            .unwrap();
        let cut = Job::prepare_profile(&mesh, settings, process, walls, motion.clone()).unwrap();
        let solid =
            Job::prepare_profile(&support::stock(2., false), settings, process, walls, motion)
                .unwrap();
        assert!(cut.distance(Role::OuterWall) > 1.4 * solid.distance(Role::OuterWall));
        for layer in cut.layers() {
            for m in layer.moves.iter().filter(|m| m.extrude) {
                for i in 0..=20 {
                    let p: [f64; 2] =
                        std::array::from_fn(|k| m.from[k] + (m.to[k] - m.from[k]) * i as f64 / 20.);
                    assert!(
                        !p.into_iter().all(|v| (12.01..15.99).contains(&v)),
                        "{mode} {m:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn negative_volume_trims_empty_top_and_rejects_missing_foundation() {
    let mut mesh = support::stock(2., false);
    let s = Settings {
        position: [10., 10.],
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        width: 0.4,
        height: 0.2,
    };
    let slab = |z: f64| {
        support::frame(2., -1., 9., None)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, h]| [x, y, h + z]))
            .collect()
    };
    mesh.set_negative_volumes(vec![slab(1.)]).unwrap();
    let job = Job::prepare(&mesh, s).unwrap();
    assert_eq!(job.layers().len(), 5);
    assert!((job.layers().last().unwrap().z - 1.).abs() < 1e-6);
    mesh.set_negative_volumes(vec![slab(-1.)]).unwrap();
    assert!(Job::prepare(&mesh, s).is_err());
    mesh.set_negative_volumes(vec![slab(0.)]).unwrap();
    assert!(Job::prepare(&mesh, s).is_err());
}

fn local_box(
    x: [f64; 2],
    z: [f64; 2],
    options: &[(&str, &str)],
) -> orca_rust_core::mesh::InfillVolume {
    orca_rust_core::mesh::InfillVolume {
        faces: support::stock(2., false)
            .triangles()
            .iter()
            .map(|t| {
                t.map(|[a, b, h]| {
                    [
                        x[0] + a * (x[1] - x[0]) / 8.,
                        b,
                        z[0] + h * (z[1] - z[0]) / 2.,
                    ]
                })
            })
            .collect(),
        options: options
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

fn local_job(mesh: &orca_rust_core::mesh::Mesh, density: u8) -> Job {
    let mut settings = Settings {
        position: [10., 10.],
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        width: 0.4,
        height: 0.2,
    };
    let (mut process, mut walls) = (Process::default(), WallSettings::default());
    let mut profile = Profile::from_json(include_str!("../examples/local-infill.json")).unwrap();
    profile.put("wall_loops", "1");
    profile.put("infill_anchor_max", "0");
    profile.put("sparse_infill_density", &format!("{density}%"));
    let (motion, _) = profile
        .apply(&mut settings, &mut process, &mut walls)
        .unwrap();
    Job::prepare_profile(mesh, settings, process, walls, motion).unwrap()
}

#[test]
fn local_infill_inherits_density_rotates_overlap_and_expires_at_height() {
    let mut mesh = support::stock(2., false);
    let density = local_box([0., 6.], [0.4, 1.6], &[("sparse_infill_density", "55%")]);
    let angle = local_box([3., 8.], [0., 2.], &[("infill_direction", "90")]);
    mesh.set_infill_volumes(vec![density, angle]).unwrap();
    let job = local_job(&mesh, 0);
    for (i, layer) in job.layers().iter().enumerate() {
        let mut dirs = [None; 2];
        for m in layer
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse && m.extrude)
        {
            assert!((2..8).contains(&i));
            let x = (m.from[0] + m.to[0]) * 0.5;
            assert!(x <= 16.);
            let side = usize::from(x > 13.);
            let [dx, dy] = [(m.from[0] - m.to[0]).abs(), (m.from[1] - m.to[1]).abs()];
            if dx.max(dy) > 1. {
                dirs[side] = Some(dx > dy);
            }
        }
        if (2..8).contains(&i) {
            assert!(
                dirs[0].is_some() && dirs[1].is_some() && dirs[0] != dirs[1],
                "{i} {dirs:?}"
            );
        }
    }
    use orca_rust_core::mesh::{Model, Pose};
    let saved = mesh.to_3mf(Pose::default(), [10., 10.]).unwrap();
    let loaded = Model::from_3mf(&saved).unwrap();
    assert_eq!(loaded.mesh.infill_volumes(), mesh.infill_volumes());
    assert_eq!(
        local_job(&loaded.mesh, 0).simulation_gcode(),
        job.simulation_gcode()
    );
}

#[test]
fn local_infill_partitions_solid_and_empty_without_adding_walls() {
    let mut mesh = support::stock(2., false);
    for (base, local) in [(0, "100%"), (100, "0%")] {
        mesh.set_infill_volumes(vec![local_box(
            [0., 4.],
            [0., 2.],
            &[("sparse_infill_density", local)],
        )])
        .unwrap();
        let job = local_job(&mesh, base);
        let reference = local_job(&support::stock(2., false), base);
        assert_eq!(
            job.distance(Role::OuterWall),
            reference.distance(Role::OuterWall)
        );
        assert!(job.distance(Role::Solid) > 100.);
        for m in job
            .layers()
            .iter()
            .flat_map(|l| &l.moves)
            .filter(|m| m.role == Role::Solid)
        {
            assert_eq!(m.from[0] + m.to[0] < 28., base == 0, "{m:?}");
        }
    }
}

#[test]
fn local_infill_rejects_bad_options_atomically_and_ignores_outside() {
    let mut mesh = support::stock(2., false);
    let original = local_job(&mesh, 25).simulation_gcode();
    let outside = local_box([10., 14.], [0., 2.], &[("sparse_infill_pattern", "grid")]);
    mesh.set_infill_volumes(vec![outside.clone()]).unwrap();
    for option in [
        ("sparse_infill_density", "101%"),
        ("wall_loops", "12"),
        ("layer_height", "0.12"),
        ("infill_direction", "nan"),
        ("sparse_infill_pattern", "adaptivecubic"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![local_box([0., 8.], [0., 2.], &[option])])
                .is_err()
        );
    }
    assert_eq!(mesh.infill_volumes(), &[outside]);
    assert_eq!(local_job(&mesh, 25).simulation_gcode(), original);
}

#[test]
fn local_infill_clips_grouped_grid_strokes_coincident_with_the_partition() {
    let mut mesh = support::frame(2., -8., 8., None);
    let mut grid = local_box(
        [-9., 0.],
        [-0.2, 2.2],
        &[
            ("sparse_infill_density", "35%"),
            ("sparse_infill_pattern", "grid"),
            ("fill_multiline", "2"),
        ],
    );
    for p in grid.faces.iter_mut().flatten() {
        p[1] = p[1] * 2.25 - 9.;
    }
    mesh.set_infill_volumes(vec![grid]).unwrap();
    // OrcaSlicer 2.5.4, same open plate as the local-infill example.
    for (mode, reference) in [("classic", 1338.35), ("arachne", 1375.51)] {
        let mut settings = Settings {
            position: [100., 100.],
            volume: Volume {
                x: 220.,
                y: 220.,
                z: 250.,
            },
            width: 0.4,
            height: 0.2,
        };
        let (mut process, mut walls) = (Process::default(), WallSettings::default());
        let mut profile =
            Profile::from_json(include_str!("../examples/local-infill.json")).unwrap();
        profile.put("wall_generator", mode);
        let (motion, _) = profile
            .apply(&mut settings, &mut process, &mut walls)
            .unwrap();
        let job = Job::prepare_profile(&mesh, settings, process, walls, motion).unwrap();
        let length = job.distance(Role::Sparse);
        assert!(
            (length / reference - 1.).abs() < 0.01,
            "{mode}: {length} mm"
        );
    }
}
