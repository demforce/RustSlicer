mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::Mesh,
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use support::{stock, stock_inner};

fn slice(mesh: &Mesh, json: &str) -> Result<Job, String> {
    let mut s = Settings {
        position: [10., 10.],
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        width: 0.4,
        height: 0.2,
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (motion, inactive) = Profile::from_json(json)?.apply(&mut s, &mut p, &mut w)?;
    assert!(inactive.is_empty());
    Job::prepare_profile(mesh, s, p, w, motion)
}

fn span(job: &Job, i: usize, role: Role) -> f64 {
    let x = job.layers()[i]
        .moves
        .iter()
        .filter(|m| m.role == role)
        .flat_map(|m| [m.from[0], m.to[0]]);
    x.clone().fold(f64::NEG_INFINITY, f64::max) - x.fold(f64::INFINITY, f64::min)
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 0.0001, "{a} vs {b}");
}
#[test]
fn signed_offsets_resize_the_hole_independently_on_every_layer() {
    for (c, h) in [
        (0.2, 0.1),
        (-0.15, -0.05),
        (0.1, -0.2),
        (-0.1, 0.25),
        (0., -0.2),
    ] {
        let job = slice(
            &stock(2., true),
            &format!(r#"{{"xy_contour_compensation":{c},"xy_hole_compensation":{h}}}"#),
        )
        .unwrap();
        for (i, l) in job.layers().iter().enumerate() {
            close(span(&job, i, Role::OuterWall), 7.6 + 2. * c);
            let mut radius = f64::INFINITY;
            let mut side = f64::INFINITY;
            for m in l.moves.iter().filter(|m| m.role == Role::OuterWall) {
                for [x, y] in [m.from, m.to] {
                    let extent = (x - 14.).abs().max((y - 14.).abs());
                    radius = radius.min(extent);
                    if (m.from[0] - m.to[0]).abs() < 1e-6 || (m.from[1] - m.to[1]).abs() < 1e-6 {
                        side = side.min(extent);
                    }
                }
            }
            close(side, 2.2 + h);
            let fillet = 0.2 * std::f64::consts::FRAC_PI_4;
            close(
                radius,
                side - fillet * (1. - std::f64::consts::FRAC_1_SQRT_2),
            );
        }
    }
}

#[test]
fn taper_is_linear_and_brim_can_follow_either_outline() {
    let mesh = stock(2., false);
    let base = slice(
        &mesh,
        r#"{"brim_type":"outer_only","brim_width":3,"skirt_loops":1}"#,
    )
    .unwrap();
    for follow in [true, false] {
        let job=slice(&mesh,&format!(r#"{{"elefant_foot_compensation":0.3,"elefant_foot_compensation_layers":3,"brim_type":"outer_only","brim_width":3,"brim_use_efc_outline":{follow},"detect_overhang_wall":true}}"#)).unwrap();
        for (i, expected) in [7., 7.2, 7.4, 7.6, 7.6].into_iter().enumerate() {
            close(span(&job, i, Role::OuterWall), expected);
        }
        close(
            span(&base, 0, Role::Brim) - span(&job, 0, Role::Brim),
            if follow { 0.6 } else { 0. },
        );
        assert_eq!(job.distance(Role::Overhang), 0.);
    }
}

#[test]
fn internal_density_ramp_is_not_replayed_from_cached_layers() {
    let mesh = stock(2., false);
    let job = slice(
        &mesh,
        r#"{"elefant_foot_compensation_layers":4,"elefant_foot_layers_density":"60%"}"#,
    )
    .unwrap();
    let dist = |i: usize| {
        job.layers()[i]
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid)
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum::<f64>()
    };
    assert_eq!(dist(0), 0.);
    for i in 1..5 {
        assert!(dist(i) < dist(i + 1));
    }
    close(dist(5), dist(7));
    close(dist(6), dist(8));
    let unmodified = slice(&mesh, "{}").unwrap();
    for role in [Role::OuterWall, Role::Bottom, Role::Top] {
        close(job.distance(role), unmodified.distance(role));
    }
}

#[test]
fn frame_too_thin_for_two_walls_is_preserved_and_raft_disables_foot() {
    let frame = stock_inner(2., Some(0.3));
    let plain = slice(&frame, "{}").unwrap();
    let shrunk = slice(&frame, r#"{"elefant_foot_compensation":0.2}"#).unwrap();
    assert_eq!(plain.simulation_gcode(), shrunk.simulation_gcode());
    let raft = slice(
        &stock(2., false),
        r#"{"raft_layers":3,"xy_contour_compensation":0.1,"elefant_foot_compensation":0.2}"#,
    )
    .unwrap();
    close(span(&raft, 3, Role::OuterWall), 7.8);
}

#[test]
fn extreme_offsets_and_invalid_profiles_fail_without_a_partial_job() {
    for profile in [
        r#"{"xy_contour_compensation":-5}"#,
        r#"{"xy_hole_compensation":3}"#,
        r#"{"xy_contour_compensation":11}"#,
        r#"{"elefant_foot_compensation":-0.2}"#,
        r#"{"elefant_foot_compensation_layers":0}"#,
        r#"{"elefant_foot_layers_density":"49%"}"#,
        r#"{"brim_use_efc_outline":"always"}"#,
    ] {
        assert!(slice(&stock(2., true), profile).is_err(), "{profile}");
    }
}

fn tube() -> Mesh {
    let circle = |i: usize, r: f64, z: f64| {
        let (s, c) = (std::f64::consts::TAU * (i % 48) as f64 / 48.).sin_cos();
        [10. + r * c, 10. + r * s, z]
    };
    let mut faces = Vec::new();
    let mut strip = |r, z, u, v| {
        for i in 0..48 {
            let (a, b, c, d) = (
                circle(i, r, z),
                circle(i + 1, r, z),
                circle(i + 1, u, v),
                circle(i, u, v),
            );
            faces.extend([[a, b, c], [a, c, d]]);
        }
    };
    strip(8., 0., 8., 2.);
    strip(8., 2., 2., 2.);
    strip(2., 2., 2., 0.);
    strip(2., 0., 8., 0.);
    support::from_faces(faces)
}

#[test]
fn compensated_circle_is_stable_with_and_without_polyholes() {
    let tube = tube();
    let plain = slice(&tube, r#"{"xy_hole_compensation":0.2}"#).unwrap();
    let poly = slice(
        &tube,
        r#"{"xy_hole_compensation":0.2,"hole_to_polyhole":1}"#,
    )
    .unwrap();
    for job in [&plain, &poly] {
        assert_eq!(job.layers().len(), 10);
        assert_eq!(job.distance(Role::Gap), 0.);
    }
    assert!(poly.distance(Role::OuterWall) > plain.distance(Role::OuterWall));
    let radii = |layer: usize| {
        let mut points = poly.layers()[layer]
            .moves
            .iter()
            .filter(|m| m.role == Role::OuterWall)
            .map(|m| m.from)
            .filter(|p| (p[0] - 20.).hypot(p[1] - 20.) < 5.)
            .map(|p| ((p[0] * 1e5).round() as i32, (p[1] * 1e5).round() as i32))
            .collect::<Vec<_>>();
        points.sort();
        points
    };
    for i in 0..5 {
        assert_eq!(radii(i), radii(i + 5));
        assert_ne!(radii(i), radii(i + 1));
    }
}

#[test]
fn profile_conversion_can_be_disabled_and_validates_settings() {
    let mesh = tube();
    let plain = slice(&mesh, "{}").unwrap();
    let disabled = slice(
        &mesh,
        r#"{"hole_to_polyhole":false,"hole_to_polyhole_max_edges":3}"#,
    )
    .unwrap();
    assert_eq!(plain.simulation_gcode(), disabled.simulation_gcode());
    let fixed = slice(
        &mesh,
        r#"{"hole_to_polyhole":true,"hole_to_polyhole_twisted":0}"#,
    )
    .unwrap();
    let twisted = slice(&mesh, include_str!("../examples/polyholes.json")).unwrap();
    assert_ne!(fixed.simulation_gcode(), twisted.simulation_gcode());
    for bad in [
        r#"{"hole_to_polyhole_max_edges":2}"#,
        r#"{"hole_to_polyhole_threshold":"-1%"}"#,
        r#"{"hole_to_polyhole_twisted":2}"#,
    ] {
        assert!(slice(&mesh, bad).is_err());
    }
}

#[test]
fn round_bore_produces_four_wall_wipes_per_layer_without_gap_fragments() {
    let job = slice(
        &tube(),
        r#"{
        "wall_loops":2, "sparse_infill_density":"0%", "top_shell_layers":0,"bottom_shell_layers":0,
        "resolution":0.001,"retraction_length":0.8,"retract_when_changing_layer":true,
        "retraction_minimum_travel":0.1,"wipe":true,"wipe_distance":2,
        "wipe_before_external_loop":true,"wipe_on_loops":true,"wipe_inward":true
    }"#,
    )
    .unwrap();
    assert_eq!(job.distance(Role::Gap), 0.);
    assert_eq!(job.simulation_gcode().matches(";WIPE_START").count(), 40);
    assert!((job.distance(Role::Wipe) - 80.).abs() < 1e-6);
}
