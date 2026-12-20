mod support;
use SeamPaint::{Blocked, Clear, Enforced};
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::{Mesh, Pose, SeamBrush, SeamPaint},
    profile::Motion,
    slice::Volume,
    walls::{Generator, WallSettings},
};

fn stroke(radius: f64) -> SeamBrush {
    SeamBrush {
        from: [4., 1.],
        to: [4., 1.],
        radius,
        color: Enforced,
    }
}

fn project([x, _, z]: [f64; 3]) -> [f64; 2] {
    [x, z]
}

fn marks(mesh: &Mesh) -> Vec<(usize, SeamPaint)> {
    let mut result = Vec::new();
    for i in 0..mesh.face_count() {
        mesh.visit_seam_face(i, |_, color| result.push((i, color)));
    }
    result
}

fn slice(mesh: &Mesh, generator: Generator, scale: bool) -> Job {
    let mut motion = Motion::default();
    if scale {
        motion.material.xy = 80.;
        motion.material.z = 125.;
    }
    Job::prepare_profile(
        mesh,
        Settings {
            volume: Volume {
                x: 80.,
                y: 80.,
                z: 40.,
            },
            position: [6., 8.],
            width: 0.4,
            height: 0.2,
        },
        Process {
            density: 0,
            top: 0,
            bottom: 0,
            walls: 1,
            ..Default::default()
        },
        WallSettings {
            seam_gap: 0.,
            generator,
            ..Default::default()
        },
        motion,
    )
    .unwrap()
}

#[test]
fn the_disk_crosses_two_original_faces_without_altering_topology() {
    let mut mesh = support::stock(2., false);
    let faces = mesh.triangles().to_vec();
    let brush = stroke(0.7);
    let map = mesh
        .paint_stroke(brush, [0, 1], project, |_, _| true)
        .unwrap()
        .unwrap();
    assert!(mesh.seam_paint().is_empty());
    assert_eq!(map.split_faces().collect::<Vec<_>>(), [0, 1]);
    mesh.set_seam_paint(map).unwrap();
    assert_eq!(mesh.triangles(), faces);
    for id in 0..2 {
        let mut green = 0.;
        let mut total = 0.;
        mesh.visit_seam_face(id, |t, c| {
            let [a, b, d] = t.map(project);
            let area = ((b[0] - a[0]) * (d[1] - a[1]) - (b[1] - a[1]) * (d[0] - a[0])) * 0.5;
            assert!(area > 0.);
            total += area;
            if c == Enforced {
                assert!(t.map(project).into_iter().all(|p| brush.contains(p)));
                green += area;
            }
        });
        assert_eq!(total, 8.);
        assert!((0.69..0.78).contains(&green), "{green}");
    }
    assert!(
        mesh.paint_stroke(brush, [0, 1], project, |_, _| true)
            .unwrap()
            .is_none()
    );
    let json = mesh.seam_paint_json();
    let decoded = mesh.decode_seam_paint(json.as_bytes()).unwrap();
    assert_eq!(decoded, *mesh.seam_map());
    let mut roundtrip = support::stock(2., false);
    roundtrip.set_seam_paint(decoded).unwrap();
    assert_eq!(roundtrip.seam_paint_json(), json);
    let rotated = mesh
        .oriented(Pose {
            instance_z: -127.5,
            ..Default::default()
        })
        .unwrap()
        .unwrap();
    assert_eq!(marks(&mesh), marks(&rotated));
}

#[test]
fn split_annotations_are_atomic_and_undoable() {
    let mut mesh = support::stock(2., false);
    assert!(
        mesh.paint_stroke(stroke(1.), [0, 80], project, |_, _| true)
            .is_err()
    );
    assert!(
        mesh.paint_stroke(stroke(0.), [0], project, |_, _| true)
            .is_err()
    );
    assert!(
        mesh.paint_stroke(stroke(1.), [0, 1], project, |_, _| false)
            .unwrap()
            .is_none()
    );
    assert!(mesh.seam_paint().is_empty());
    let map = mesh
        .paint_stroke(stroke(0.7), [0, 1], project, |_, _| true)
        .unwrap()
        .unwrap();
    mesh.set_seam_paint(map.clone()).unwrap();
    let original = mesh.seam_paint_json();
    let red = SeamBrush {
        color: Blocked,
        ..stroke(0.3)
    };
    let updated = mesh
        .paint_stroke(red, [0, 1], project, |_, _| true)
        .unwrap()
        .unwrap();
    mesh.set_seam_paint(updated).unwrap();
    let colors = marks(&mesh);
    for color in [Enforced, Blocked, Clear] {
        assert!(colors.iter().any(|&(_, c)| c == color));
    }
    mesh.paint_face(0, Clear).unwrap();
    assert_eq!(mesh.seam_map().uniform(0), Some(Clear));
    assert_eq!(mesh.seam_map().split_faces().collect::<Vec<_>>(), [1]);
    mesh.set_seam_paint(map).unwrap();
    assert_eq!(mesh.seam_paint_json(), original);
    let erase = SeamBrush {
        color: Clear,
        ..stroke(5.)
    };
    let clear = mesh
        .paint_stroke(erase, [0, 1], project, |_, _| true)
        .unwrap()
        .unwrap();
    mesh.set_seam_paint(clear).unwrap();
    assert!(mesh.seam_paint().is_empty());
}

#[test]
fn malformed_or_pathological_split_codes_are_rejected() {
    let mesh = support::stock(2., false);
    let make = |code: &str| {
        mesh.seam_paint_json()
            .replace("000000000000", &format!("{code}00000000000"))
    };
    for code in [
        "4B", "44000F", "41", "400", "44D", "400073", "C", "40004", "4403", "4A",
    ] {
        assert!(
            mesh.decode_seam_paint(make(code).as_bytes()).is_err(),
            "{code}"
        );
    }
    let deep = format!("{}4{}", "0".repeat(25), "1".repeat(25));
    assert!(mesh.decode_seam_paint(make(&deep).as_bytes()).is_err());
    assert!(mesh.decode_seam_paint(make("40851").as_bytes()).is_ok());
}

#[test]
fn a_round_patch_reaches_nearby_layers_only_within_the_flow_width() {
    let mut mesh = support::stock(2., false);
    let map = mesh
        .paint_stroke(stroke(0.3), [0, 1], project, |_, _| true)
        .unwrap()
        .unwrap();
    mesh.set_seam_paint(map).unwrap();
    for generator in [Generator::Classic, Generator::Arachne] {
        let job = slice(&mesh, generator, false);
        for (i, l) in job.layers().iter().enumerate() {
            let [x, y] = l.moves.iter().find(|m| m.seam).unwrap().from;
            if (2..8).contains(&i) {
                assert!((x - 10.).hypot(y - 8.2) < 0.003, "{i} {x} {y}");
            } else {
                assert!(y > 15.7);
            }
        }
    }
}

#[test]
fn split_seam_tracks_a_scaled_slanted_stroke_and_preserves_flow() {
    let mut mesh = support::stock(2., false);
    let brush = SeamBrush {
        from: [3., 0.],
        to: [5., 2.],
        ..stroke(0.5)
    };
    let map = mesh
        .paint_stroke(brush, [0, 1], project, |_, _| true)
        .unwrap()
        .unwrap();
    for generator in [Generator::Classic, Generator::Arachne] {
        mesh.set_seam_paint(Vec::new()).unwrap();
        let auto = slice(&mesh, generator, true);
        mesh.set_seam_paint(map.clone()).unwrap();
        let job = slice(&mesh, generator, true);
        assert_eq!(job.layers().len(), 8);
        assert!((auto.distance(Role::OuterWall) - job.distance(Role::OuterWall)).abs() < 1e-5);
        for l in job.layers() {
            let [x, y] = l.moves.iter().find(|m| m.seam).unwrap().from;
            let expected = 6. + 1.25 * (3. + (l.z - 0.1) / 0.8);
            assert!((x - expected).abs() < 0.15 && (y - 8.2).abs() < 1e-5);
        }
    }
}

fn paint_first(mesh: &mut Mesh, code: &str) {
    let labels = mesh
        .seam_paint_json()
        .replace("000000000000", &format!("{code}00000000000"));
    mesh.set_seam_paint(mesh.decode_seam_paint(labels.as_bytes()).unwrap())
        .unwrap();
}

#[test]
fn repeated_rotated_painted_loops_close_at_the_actual_nozzle_position() {
    let mut mesh = support::stock(2., false);
    paint_first(&mut mesh, "045");
    let mesh = mesh
        .oriented(Pose {
            instance_z: -127.50000077212675,
            ..Default::default()
        })
        .unwrap()
        .unwrap();
    for generator in [Generator::Classic, Generator::Arachne] {
        let job = slice(&mesh, generator, false);
        for layer in job.layers() {
            let from = layer.moves.iter().find(|m| m.seam).unwrap().from;
            assert_eq!(layer.moves.last().unwrap().to, from);
        }
    }
}

#[test]
fn a_split_enforcer_ending_at_a_sharp_corner_keeps_the_corner_above_it() {
    let mut mesh = support::stock(2., false);
    paint_first(&mut mesh, "401");
    for generator in [Generator::Classic, Generator::Arachne] {
        let job = slice(&mesh, generator, false);
        for layer in job.layers() {
            let [x, y] = layer.moves.iter().find(|m| m.seam).unwrap().from;
            assert!((x - 13.8).hypot(y - 8.2) < 0.001);
        }
    }
}
