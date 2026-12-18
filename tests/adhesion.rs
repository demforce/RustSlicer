mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::Mesh,
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use support::stock;

fn prepare(mesh: &Mesh, json: &str, z: f64) -> Result<Job, String> {
    let mut settings = Settings {
        position: [10., 10.],
        volume: Volume {
            x: 100.,
            y: 100.,
            z,
        },
        width: 0.4,
        height: 0.2,
    };
    let (mut process, mut walls) = (Process::default(), WallSettings::default());
    let (motion, inactive) =
        Profile::from_json(json)?.apply(&mut settings, &mut process, &mut walls)?;
    assert!(inactive.is_empty());
    Job::prepare_profile(mesh, settings, process, walls, motion)
}
fn slice(json: &str) -> Job {
    prepare(&stock(2., true), json, 100.).unwrap()
}
fn starts(job: &Job, layer: usize, role: Role) -> Vec<[f64; 2]> {
    job.layers()[layer]
        .moves
        .chunk_by(|a, b| a.role == b.role)
        .filter(|m| m[0].role == role)
        .map(|m| m[0].from)
        .collect()
}

#[test]
fn adhesion_precedes_model_without_changing_its_extrusions() {
    let plain = slice("{}");
    let job = slice(include_str!("../examples/adhesion.json"));
    let mut last = [0., 0.];
    for (i, (a, b)) in job.layers().iter().zip(plain.layers()).enumerate() {
        assert_eq!(starts(&job, i, Role::Skirt).len(), 2usize.saturating_sub(i));
        assert_eq!(
            starts(&job, i, Role::Brim).len(),
            if i == 0 { 13 } else { 0 }
        );
        for m in &a.moves {
            assert_eq!(m.from, last);
            last = m.to;
            if matches!(m.role, Role::Brim | Role::Skirt) {
                assert!(m.extrude && !m.seam && m.scarf.is_none());
            }
        }
        let model = |layer: &orca_rust_core::job::PrintLayer| {
            layer
                .moves
                .iter()
                .filter(|m| m.extrude && !matches!(m.role, Role::Skirt | Role::Brim))
                .map(|m| (m.from, m.to, m.role, m.width))
                .collect::<Vec<_>>()
        };
        assert_eq!(model(a), model(b));
    }
    let code = job.simulation_gcode();
    assert!(code.find(";TYPE:Skirt").unwrap() < code.find(";TYPE:Brim").unwrap());
    assert!(code.find(";TYPE:Brim").unwrap() < code.find(";TYPE:Outer wall").unwrap());
}

#[test]
fn outer_and_inner_bands_respect_the_model_gap() {
    for (kind, inner, n) in [("inner_only", true, 4), ("outer_only", false, 8)] {
        let job = slice(&format!(
            r#"{{"brim_type":"{kind}","brim_width":3,"brim_object_gap":0.3}}"#
        ));
        assert_eq!(starts(&job, 0, Role::Brim).len(), n);
        for m in job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.role == Role::Brim)
        {
            for [x, y] in [m.from, m.to] {
                let r = (x - 14.).abs().max((y - 14.).abs());
                if inner {
                    assert!(r < 1.55);
                } else {
                    assert!(r > 4.25);
                }
            }
        }
    }
    assert_eq!(
        slice(r#"{"brim_type":"outer_only","brim_width":0.5}"#).distance(Role::Brim),
        0.
    );
}

#[test]
fn draft_shield_uses_innermost_loop_after_purging() {
    let job = slice(
        r#"{"skirt_loops":1,"min_skirt_length":6,"draft_shield":"enabled","skirt_start_angle":90,"single_loop_draft_shield":true}"#,
    );
    let first = starts(&job, 0, Role::Skirt);
    assert_eq!(first.len(), 5);
    assert!((first[0][0] - 14.).abs() < 1e-6 && first[0][1] > 21.);
    for i in 1..job.layers().len() {
        assert_eq!(starts(&job, i, Role::Skirt).len(), 1);
        for m in job.layers()[i]
            .moves
            .iter()
            .filter(|m| m.role == Role::Skirt)
        {
            assert!(m.to.iter().all(|v| (v - 14.).abs() < 6.18));
        }
    }
}

#[test]
fn flow_override_and_speed_are_local_to_adhesion() {
    let job = slice(
        r#"{"brim_type":"outer_only","brim_width":3,"brim_flow_ratio":0.8,"skirt_loops":1,"skirt_speed":0,"initial_layer_speed":12,"initial_layer_infill_speed":44}"#,
    );
    let code = job.simulation_gcode();
    let moves = |name: &str| {
        code.split(&format!(";TYPE:{name}\n"))
            .nth(1)
            .unwrap()
            .split(";TYPE:")
            .next()
            .unwrap()
            .lines()
            .filter(|s| s.starts_with("G1 X") && s.contains(" E"))
            .collect::<Vec<_>>()
    };
    assert!(moves("Skirt").iter().all(|m| m.ends_with(" F2640.000")));
    let brim = moves("Brim");
    assert!(brim.iter().all(|m| m.ends_with(" F720.000")));
    let e = brim
        .iter()
        .map(|m| {
            m.split(" E")
                .nth(1)
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap()
                .parse::<f64>()
                .unwrap()
        })
        .sum::<f64>();
    assert!((e - 7.77).abs() < 0.02);
}

#[test]
fn mouse_ears_filter_corners_and_raft_suppresses_brim() {
    let ears = slice(r#"{"brim_type":"brim_ears","brim_width":3}"#);
    assert_eq!(starts(&ears, 0, Role::Brim).len(), 12);
    let off = slice(r#"{"brim_type":"brim_ears","brim_width":3,"brim_ears_max_angle":80}"#);
    assert_eq!(off.distance(Role::Brim), 0.);
    let raft =
        slice(r#"{"brim_type":"outer_only","brim_width":3,"skirt_loops":1,"raft_layers":3}"#);
    assert_eq!(raft.distance(Role::Brim), 0.);
    assert_eq!(starts(&raft, 0, Role::Skirt).len(), 1);
    assert_eq!(raft.layers().len(), 13);
}

#[test]
fn height_adjustment_preserves_first_layer_and_obeys_limits() {
    for (policy, end, tail) in [
        ("{}", 2., 0.15),
        (r#"{"precise_z_height":0}"#, 2.05, 0.2),
        (r#"{"precise_z_height":true}"#, 2., 0.19),
        (
            r#"{"precise_z_height":true,"min_layer_height":[0.2]}"#,
            2.05,
            0.2,
        ),
    ] {
        let mut p: serde_json::Value = serde_json::from_str(policy).unwrap();
        p["initial_layer_print_height"] = 0.25.into();
        let job = slice(&p.to_string());
        assert_eq!(job.layers().len(), 10);
        assert_eq!(job.layers()[0].thickness, 0.25);
        assert!((job.layers()[9].z - end).abs() < 1e-6);
        assert!((job.layers()[9].thickness - tail).abs() < 1e-6);
    }
    let thin = prepare(&stock(0.82, false), r#"{"precise_z_height":1}"#, 10.).unwrap();
    assert_eq!(thin.layers().len(), 4);
    assert!((thin.layers()[3].z - 0.8).abs() < 1e-6);
    assert!(
        prepare(
            &stock(2., false),
            r#"{"initial_layer_print_height":0.25,"precise_z_height":0}"#,
            2.
        )
        .is_err()
    );
}

#[test]
fn invalid_options_and_out_of_bounds_skirts_fail_cleanly() {
    for json in [
        r#"{"skirt_loops":1,"skirt_distance":22}"#,
        r#"{"skirt_loops":1,"min_skirt_length":10000}"#,
        r#"{"skirt_loops":11}"#,
        r#"{"brim_type":"painted"}"#,
        r#"{"brim_width":101}"#,
        r#"{"min_layer_height":[0.3],"max_layer_height":[0.2]}"#,
        r#"{"skirt_start_angle":-181}"#,
        r#"{"draft_shield":"unknown"}"#,
        r#"{"brim_flow_ratio":-0.1}"#,
        r#"{"precise_z_height":"no"}"#,
    ] {
        assert!(prepare(&stock(2., false), json, 100.).is_err(), "{json}");
    }
}
