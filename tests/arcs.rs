mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    mesh::Mesh,
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};

fn cylinder() -> Mesh {
    let point = |i: usize, z| {
        let (s, c) = (std::f64::consts::TAU * (i % 64) as f64 / 64.).sin_cos();
        [8. + 8. * c, 8. + 8. * s, z]
    };
    let mut faces = Vec::new();
    for i in 0..64 {
        let (a, b, c, d) = (
            point(i, 0.),
            point(i + 1, 0.),
            point(i + 1, 2.),
            point(i, 2.),
        );
        faces.extend([
            [a, b, c],
            [a, c, d],
            [[8., 8., 0.], b, a],
            [[8., 8., 2.], d, c],
        ]);
    }
    support::from_faces(faces)
}

fn slice(mesh: &Mesh, changes: Value) -> Result<Job, String> {
    let mut profile = Profile::from_json(include_str!("../examples/arcs.json"))?;
    for (key, value) in changes.as_object().unwrap() {
        let text = value.to_string();
        profile.edit(key, if value.is_null() { "" } else { &text })?;
    }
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
    let (m, ignored) = profile.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty());
    Job::prepare_profile(mesh, s, p, w, m)
}

fn export(mesh: &Mesh, changes: Value) -> Result<String, String> {
    Ok(slice(mesh, changes)?.simulation_gcode())
}

#[test]
fn material_preview_and_export_use_the_same_arc_lengths() {
    let mesh = cylinder();
    let cfg = json!({"filament_density":1.24, "retraction_length":0.8});
    let a = slice(&mesh, cfg.clone()).unwrap();
    let preview = a.usage();
    let b = slice(&mesh, cfg).unwrap();
    let code = b.simulation_gcode();
    assert!(code.contains("G3 X") || code.contains("G2 X"));
    assert_eq!(preview, b.usage());
    assert_eq!(code, a.simulation_gcode());
}

#[test]
fn arc_flow_uses_curved_distance_for_absolute_and_relative_e() {
    let mesh = cylinder();
    let mut totals = Vec::new();
    for (direction, command) in [("cw", "G2"), ("ccw", "G3")] {
        for relative in [true, false] {
            let code = export(
                &mesh,
                json!({"wall_direction":direction,"use_relative_e_distances":relative}),
            )
            .unwrap();
            let mut end = [0.; 2];
            let mut total = 0.;
            let mut count = 0;
            for line in code.lines().filter(|l| l.contains(" X")) {
                let field = |key: char| {
                    line.split_whitespace()
                        .find_map(|s| s.strip_prefix(key))
                        .map(|s| s.parse::<f64>().unwrap())
                };
                let start = end;
                end = [field('X').unwrap(), field('Y').unwrap()];
                let Some(e) = field('E') else { continue };
                let delta = if relative { e } else { e - total };
                total += delta;
                if line.starts_with("G1 ") {
                    continue;
                }
                assert!(line.starts_with(command));
                count += 1;
                let [i, j] = [field('I').unwrap(), field('J').unwrap()];
                let r = i.hypot(j);
                let a = [start[0] + i - end[0], start[1] + j - end[1]];
                assert!((r - a[0].hypot(a[1])).abs() < 0.0002);
                let sweep = (i * a[1] - j * a[0]).abs().atan2(i * a[0] + j * a[1]);
                let pi = std::f64::consts::PI;
                let expected =
                    r * sweep * (0.4 - 0.2 * (1. - pi / 4.)) * 0.2 / (pi * 0.875_f64.powi(2));
                assert!((expected - delta).abs() < 0.00002, "{line}");
            }
            assert!(count >= 20);
            totals.push(total);
        }
    }
    assert!(totals.iter().all(|e| (totals[0] - e).abs() < 0.0001));
}

#[test]
fn arc_profile_handles_legacy_booleans_zero_resolution_and_vase() {
    let mesh = cylinder();
    let enabled = export(&mesh, json!({})).unwrap();
    let disabled = export(&mesh, json!({"enable_arc_fitting":false})).unwrap();
    assert!(enabled.len() * 5 < disabled.len());
    for mode in [json!("true"), json!(1), json!(true)] {
        assert_eq!(
            enabled,
            export(&mesh, json!({"enable_arc_fitting":mode,"resolution":null})).unwrap()
        );
    }
    for mode in [json!("disabled"), json!(0), json!("sparse_infill")] {
        assert_eq!(
            disabled,
            export(&mesh, json!({"enable_arc_fitting":mode})).unwrap()
        );
    }
    for options in [
        json!({"resolution":0}),
        json!({"spiral_mode":1,"bottom_shell_layers":2}),
        json!({"max_volumetric_extrusion_rate_slope":10}),
    ] {
        let code = export(&mesh, options).unwrap();
        assert!(!code.contains("\nG3 ") && !code.contains("\nG2 "));
    }
    assert!(export(&mesh, json!({"enable_arc_fitting":"sometimes"})).is_err());
}

#[test]
fn sparse_mode_keeps_walls_linear_under_tight_resolution() {
    let code = export(
        &support::stock(2., false),
        json!({"sparse_infill_pattern":"gyroid",
        "sparse_infill_density":"20%","enable_arc_fitting":"sparse_infill","resolution":0}),
    )
    .unwrap();
    let mut role = "";
    let mut count = 0;
    for line in code.lines() {
        if let Some(value) = line.strip_prefix(";TYPE:") {
            role = value;
        }
        if line.starts_with("G2 ") || line.starts_with("G3 ") {
            assert_eq!(role, "Sparse infill");
            count += 1;
        }
    }
    assert!(count > 10);
}

#[test]
fn short_arcs_follow_the_dense_gyroid_without_excess_filament() {
    // OrcaSlicer 2.5.4, arc_benchmark.py --sweep, gyroid_0_40.
    let reference = [
        6.274280, 6.188498, 5.959451, 6.466971, 5.983585, 5.827941, 6.541613, 5.989526, 5.886236,
        7.027080,
    ];
    let code = export(
        &cylinder(),
        json!({
            "sparse_infill_pattern":"gyroid","sparse_infill_density":"40%",
            "infill_direction":0,"minimum_sparse_infill_area":0,"use_relative_e_distances":1
        }),
    )
    .unwrap();
    let mut actual = Vec::new();
    let mut sparse = false;
    for line in code.lines() {
        if line.starts_with(";LAYER:") {
            actual.push(0.);
            sparse = false;
        }
        if let Some(role) = line.strip_prefix(";TYPE:") {
            sparse = role == "Sparse infill";
        }
        if sparse && let Some(e) = line.split_whitespace().find_map(|s| s.strip_prefix('E')) {
            *actual.last_mut().unwrap() += e.parse::<f64>().unwrap();
        }
    }
    assert_eq!(actual.len(), reference.len());
    for (e, expected) in actual.into_iter().zip(reference) {
        assert!((e / expected - 1.).abs() < 0.01, "{e} vs {expected}");
    }
}
