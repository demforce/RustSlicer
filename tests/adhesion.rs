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
fn short_rib_brim_returns_to_the_wall_below_retraction_distance() {
    // Replica of the 2 x 0.3 mm rib at 89 degrees, reference G-code
    // exported with high_precision_gcode on OrcaSlicer 2.5.4.
    let (s, c) = 89_f64.to_radians().sin_cos();
    let mesh = support::from_faces(
        stock(2., false)
            .triangles()
            .iter()
            .map(|t| {
                t.map(|[x, y, z]| {
                    let (x, y) = ((x - 4.) / 4., (y - 4.) * 0.3 / 8.);
                    [c * x - s * y, s * x + c * y, z]
                })
            })
            .collect(),
    );
    let settings = r#"{
        "brim_type":"auto_brim", "sparse_infill_speed":100,
        "wall_loops":1, "retraction_minimum_travel":2
    }"#;
    let job = prepare(&mesh, settings, 100.).unwrap();
    let starts = starts(&job, 0, Role::Brim);
    let expected = [
        [-1.0575, -1.8723],
        [-0.7967, -1.6191],
        [-0.5596, -1.3569],
        [-0.2918, -1.1254],
    ];
    assert_eq!(starts.len(), expected.len());
    for ([x, y], [a, b]) in starts.into_iter().zip(expected) {
        assert!((x - 10. - a).hypot(y - 10. - b) < 0.0002, "{x} {y}");
    }
    let moves = &job.layers()[0].moves;
    let last = moves.iter().rposition(|m| m.role == Role::Brim).unwrap();
    let [x, y] = moves[last].to;
    assert!((x - 10. + 0.307).hypot(y - 10. + 1.0884) < 0.0002);
    let travel = &moves[last + 1];
    assert_eq!(travel.role, Role::Travel);
    assert!((x - travel.to[0]).hypot(y - travel.to[1]) < 2.);
}

fn assert_brim_winding(job: &Job) {
    use geo::{LineString, Winding};
    for group in job.layers()[0].moves.chunk_by(|a, b| a.role == b.role) {
        if group[0].role == Role::Brim {
            let mut ring: LineString = group.iter().map(|m| m.from).collect();
            ring.0.push(group.last().unwrap().to.into());
            ring.close();
            assert!(ring.is_ccw());
        }
    }
}

#[test]
fn convex_outer_brim_preserves_clearance_and_counterclockwise_loops() {
    let job = prepare(
        &stock(2., false),
        r#"{"brim_type":"outer_only","brim_width":3,"brim_object_gap":0.3}"#,
        100.,
    )
    .unwrap();
    assert_eq!(starts(&job, 0, Role::Brim).len(), 8);
    assert_brim_winding(&job);
    for m in job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.role == Role::Brim)
    {
        for [x, y] in [m.from, m.to] {
            assert!((x - 14.).abs().max((y - 14.).abs()) > 4.29);
        }
    }
}

#[test]
fn outer_and_inner_bands_respect_the_model_gap() {
    for (kind, inner, n) in [("inner_only", true, 4), ("outer_only", false, 8)] {
        let job = slice(&format!(
            r#"{{"brim_type":"{kind}","brim_width":3,"brim_object_gap":0.3}}"#
        ));
        assert_eq!(starts(&job, 0, Role::Brim).len(), n);
        // A perforated footprint uses the clipped mask planner. Inner
        // and outer boundaries must still print in the same direction.
        assert_brim_winding(&job);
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
        r#"{"brim_type":"unknown"}"#,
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

#[test]
fn variable_ramp_matches_orca_planes_and_scales_z_without_scaling_beads() {
    let mut part = stock(2., false);
    part.set_layer_height_profile(Some("0;.2;.2;.2;.2;.1;1.4;.25;2;.15".parse().unwrap()));
    for (opts, expected) in [
        (
            r#"{"precise_z_height":0}"#,
            &[
                0.2, 0.304375, 0.421797, 0.553896, 0.702509, 0.869697, 1.05778, 1.26938, 1.50743,
                1.73369, 1.92224,
            ][..],
        ),
        (
            r#"{"precise_z_height":1}"#,
            &[
                0.2, 0.304375, 0.421797, 0.553896, 0.702509, 0.869697, 1.07334, 1.30049, 1.55408,
                1.7959, 2.,
            ][..],
        ),
        (
            r#"{"precise_z_height":1,"filament_shrinkage_compensation_z":"96%"}"#,
            &[
                0.2, 0.3032, 0.418784, 0.548238, 0.693227, 0.855614, 1.03749, 1.24045, 1.46786,
                1.70977, 1.91286, 2.08333,
            ][..],
        ),
    ] {
        let job = prepare(&part, opts, 10.).unwrap();
        assert_eq!(job.layers().len(), expected.len());
        let mut bottom = 0.;
        for (layer, z) in job.layers().iter().zip(expected) {
            assert!((layer.z - z).abs() < 0.000006, "{opts} {} {z}", layer.z);
            assert!((layer.z - bottom - layer.thickness).abs() < 1e-8);
            bottom = layer.z;
        }
    }
}

#[test]
fn invalid_variable_heights_fail_before_export_and_stale_curves_are_inactive() {
    let mut part = stock(2., false);
    for value in ["0;.2;.2;.2;.2;.05;2;.05", "0;.2;.2;.2;.2;.31;2;.31"] {
        part.set_layer_height_profile(Some(value.parse().unwrap()));
        assert!(prepare(&part, "{}", 10.).is_err());
    }
    for value in ["0;.15;.2;.1;2;.1", "0;.2;.2;.1;3;.1"] {
        part.set_layer_height_profile(Some(value.parse().unwrap()));
        let job = prepare(&part, "{}", 10.).unwrap();
        assert_eq!(job.layers().len(), 10);
        assert!(job.warning().unwrap().contains("strati nominali"));
    }
}

fn ear(position: [f64; 3], radius: f64) -> orca_rust_core::mesh::BrimPoint {
    orca_rust_core::mesh::BrimPoint { position, radius }
}

#[test]
fn painted_discs_follow_the_bed_and_do_not_need_a_brim_width() {
    let mut mesh = stock(1., false);
    let options = r#"{"brim_type":"painted","brim_width":0,"brim_object_gap":0.1}"#;
    let run = |m: &Mesh| prepare(m, options, 100.).unwrap();
    assert!(starts(&run(&mesh), 0, Role::Brim).is_empty());
    let p = ear([0., 0., 0.], 3.);
    mesh.set_brim_points(vec![p]).unwrap();
    let job = run(&mesh);
    let paths = |j: &Job| {
        j.layers()[0]
            .moves
            .iter()
            .filter(|m| m.role == Role::Brim)
            .map(|m| m.to)
            .collect::<Vec<_>>()
    };
    let loop_points = paths(&job);
    assert!(!loop_points.is_empty());
    assert!(
        loop_points
            .iter()
            .all(|[x, y]| (x - 10.).hypot(y - 10.) <= 3. && (*x < 10. || *y < 10.))
    );
    assert!(starts(&job, 1, Role::Brim).is_empty());
    mesh.set_brim_points(vec![p, p, ear([8., 8., 0.001], 4.)])
        .unwrap();
    assert_eq!(paths(&run(&mesh)), loop_points);
    assert!(paths(&prepare(&mesh, "{}", 100.).unwrap()).is_empty());
    let pose = orca_rust_core::mesh::Pose {
        instance_z: 90.,
        ..Default::default()
    };
    let placed = mesh.oriented(pose).unwrap().unwrap();
    assert!(
        paths(&run(&placed))
            .iter()
            .all(|[x, y]| (x - 18.).hypot(y - 10.) <= 3.)
    );
}

#[test]
fn painted_hole_respects_outer_only_and_point_validation() {
    let mut mesh = stock(1., true);
    let p = ear([2., 4., 0.], 1.7);
    mesh.set_brim_points(vec![p]).unwrap();
    for invalid in [
        vec![ear([0.; 3], 0.)],
        vec![ear([f64::NAN; 3], 1.)],
        vec![p; 4097],
    ] {
        assert!(mesh.set_brim_points(invalid).is_err());
        assert_eq!(mesh.brim_points(), &[p]);
    }
    let job = prepare(&mesh, r#"{"brim_type":"painted","brim_width":3}"#, 100.).unwrap();
    assert!(!starts(&job, 0, Role::Brim).is_empty());
    let outer = prepare(
        &mesh,
        r#"{"brim_type":"painted","brim_width":3,"brim_ears_outer_only":1}"#,
        100.,
    )
    .unwrap();
    assert!(starts(&outer, 0, Role::Brim).is_empty());
}

#[test]
fn painted_3mf_uses_object_center_and_restores_pose() {
    use orca_rust_core::mesh::{Model, Pose};
    let mut mesh = support::frame(2., 10., 18., None);
    let p = ear([10., 10., 0.], 3.);
    mesh.set_brim_points(vec![p]).unwrap();
    let pose = Pose {
        object: [0., 0., 90.],
        instance_z: 45.,
    };
    let bytes = mesh.to_3mf(pose, [21., 32.]).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let text =
        std::io::read_to_string(zip.by_name("Metadata/brim_ear_points.txt").unwrap()).unwrap();
    assert_eq!(
        text,
        "brim_points_format_version=0\nobject_id=1|4 -4 -1 3\n"
    );
    let restored = Model::from_3mf(&bytes).unwrap();
    assert_eq!(restored.mesh.brim_points(), &[p]);
    assert_eq!(restored.pose, pose);
    assert_eq!(restored.position, Some([21., 32.]));
}
