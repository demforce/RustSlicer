mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::Mesh,
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};
use support::stock;

const SETTINGS: Settings = Settings {
    volume: Volume {
        x: 100.,
        y: 100.,
        z: 100.,
    },
    position: [10.; 2],
    height: 0.2,
    width: 0.4,
};

fn slice(mesh: &Mesh, position: [f64; 2], profile: Value) -> Result<Job, String> {
    let mut s = Settings {
        position,
        ..SETTINGS
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (motion, ignored) =
        Profile::from_json(&profile.to_string())?.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty());
    Job::prepare_profile(mesh, s, p, w, motion)
}

#[test]
fn signed_origin_and_centering_survive_profile_round_trip() {
    let profile = Profile::from_json(include_str!("../examples/bed.json")).unwrap();
    let mut s = SETTINGS;
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (m, ignored) = Profile::from_json(&profile.json())
        .unwrap()
        .apply(&mut s, &mut p, &mut w)
        .unwrap();
    assert!(ignored.is_empty());
    assert_eq!([s.volume.x, s.volume.y, s.volume.z], [200., 200., 180.]);
    let mesh = stock(2., false);
    assert_eq!(m.bed.centered(&mesh, s.volume, 1.25), [-5.; 2]);
    assert!(m.bed.grid(s.volume).iter().all(|l| l.lines().all(|edge| {
        let middle = (edge.start + edge.end) * 0.5;
        (middle.x >= -78. || middle.y >= -72.) && middle.x + middle.y <= 180.00001
    })));
    s.position = [-10.; 2];
    let job = Job::prepare_profile(&mesh, s, p, w, m).unwrap();
    assert!(job.distance(Role::Brim) > 0.);
    assert!(job.simulation_gcode().contains("G1 X-"));
}

#[test]
fn concavity_cuts_an_edge_with_both_corners_on_the_bed() {
    let area = json!({"printable_area":"0x0,20x0,20x20,15x20,15x15,14x15,14x20,0x20"});
    let mesh = stock(2., false);
    assert!(
        slice(&mesh, [10.; 2], area.clone())
            .err()
            .unwrap()
            .contains("piatto")
    );
    assert!(slice(&mesh, [2.; 2], area).is_ok());
}

#[test]
fn a_keepout_inside_a_face_is_not_a_through_hole() {
    let profile = json!({"bed_exclude_area":["13x14","13.5x14","13.5x15","13x15"]});
    let error = slice(&stock(2., false), [10.; 2], profile.clone())
        .err()
        .unwrap();
    assert!(error.contains("zona esclusa"));
    assert!(slice(&stock(2., true), [10.; 2], profile).is_ok());
}

#[test]
fn travel_is_free_to_cross_the_excluded_area() {
    let mut faces = stock(1., false).triangles().to_vec();
    faces.extend(
        stock(1., false)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x + 20., y, z])),
    );
    let mesh = support::from_faces(faces);
    let j = slice(
        &mesh,
        [10.; 2],
        json!({"bed_exclude_area":"20x0,25x0,25x100,20x100"}),
    )
    .unwrap();
    assert!(j.layers()[0].moves.iter().any(|m| m.role == Role::Travel
        && m.from[0].min(m.to[0]) < 20.
        && m.from[0].max(m.to[0]) > 25.));
}

#[test]
fn check_the_complete_bead_and_the_final_generated_paths() {
    let mesh = stock(2., false);
    // Outer wall centerline stays clear, the edge of its bead does not.
    let expanded =
        json!({"xy_contour_compensation":0.2, "bed_exclude_area":"18.1x0,20x0,20x20,18.1x20"});
    assert!(
        slice(&mesh, [10.; 2], expanded)
            .err()
            .unwrap()
            .contains("zona esclusa")
    );
    let skirt =
        json!({"skirt_loops":1,"skirt_distance":2,"bed_exclude_area":"13x7,15x7,15x9,13x9"});
    assert!(
        slice(&mesh, [10.; 2], skirt)
            .err()
            .unwrap()
            .contains("Skirt")
    );
}

#[test]
fn brim_is_clipped_to_both_patches_on_a_split_bed() {
    let mesh = stock(1., false);
    let profile =
        json!({"brim_type":"outer_only","brim_width":4,"bed_exclude_area":"0x0,8x0,8x100,0x100"});
    let job = slice(&mesh, [10.; 2], profile.clone()).unwrap();
    assert!(job.distance(Role::Brim) > 0.);
    let xmin = job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.role == Role::Brim)
        .flat_map(|m| [m.to[0], m.from[0]])
        .fold(f64::INFINITY, f64::min);
    assert!((8.2..8.3).contains(&xmin), "{xmin}");
    let other = slice(
        &mesh,
        [10.; 2],
        json!({"brim_type":"outer_only","brim_width":4,"bed_exclude_area":"5x0,8x0,8x100,5x100"}),
    )
    .unwrap();
    assert!((other.distance(Role::Brim) - job.distance(Role::Brim)).abs() < 0.01);
}

#[test]
fn height_includes_shrinkage_and_the_raft_stack() {
    let mesh = stock(2., false);
    assert!(slice(&mesh, [10.; 2], json!({"printable_height":2})).is_ok());
    for profile in [
        json!({"printable_height":1.99}),
        json!({"printable_height":2,"raft_layers":1}),
        json!({"printable_height":2,"filament_shrinkage_compensation_z":"98%"}),
    ] {
        assert!(
            slice(&mesh, [10.; 2], profile)
                .err()
                .unwrap()
                .contains("volume")
        );
    }
    let job = slice(
        &mesh,
        [-20.; 2],
        json!({"printable_area":"-21x-21,0x-21,0x0,-21x0","raft_layers":3,"printable_height":3.5}),
    )
    .unwrap();
    assert!(job.distance(Role::Support) > 0.);
    assert!(
        job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.extrude)
            .all(|m| m.to.iter().all(|v| (-21.0..0.).contains(v)))
    );
}

#[test]
fn malformed_bed_does_not_change_live_settings() {
    for profile in [
        json!({"printable_area":[]}),
        json!({"printable_area":"0x0,100x100,0x100,90x0"}),
        json!({"bed_exclude_area":["1x1","2x2"]}),
        json!({"bed_exclude_area":"2x3,4x5,NaNx2"}),
        json!({"printable_area":"0x0,2x0,2x2,0x2","printable_height":-1}),
    ] {
        let mut s = SETTINGS;
        let (mut p, mut w) = (Process::default(), WallSettings::default());
        assert!(
            Profile::from_json(&profile.to_string())
                .unwrap()
                .apply(&mut s, &mut p, &mut w)
                .is_err()
        );
        assert_eq!([s.volume.x, s.volume.y, s.volume.z], [100.; 3]);
    }
}

#[test]
fn nozzle_reach_guides_placement_without_resizing_the_bed() {
    let mut s = SETTINGS;
    let (motion, inactive) = Profile::from_json(include_str!("../examples/reach.json"))
        .unwrap()
        .apply(
            &mut s,
            &mut Process::default(),
            &mut WallSettings::default(),
        )
        .unwrap();
    assert!(inactive.is_empty());
    assert_eq!([s.volume.x, s.volume.y, s.volume.z], [200., 180., 200.]);
    let bed = motion.bed;
    assert_eq!(bed.extruder_height(), Some(150.));
    assert_eq!(bed.centered(&stock(2., false), s.volume, 1.), [76., 86.]);
    assert_eq!(motion.gcode.extruder_offset, [3.25, -1.5]);
    assert_eq!(motion.preferred_orientation, 30.);
    for area in [
        json!([["-20x0", "50x0", "50x100", "-20x100"]]),
        json!("-20x0,50x0,50x100,-20x100"),
    ] {
        let (m, _) = Profile::from_json(&json!({"extruder_printable_area":area}).to_string())
            .unwrap()
            .apply(
                &mut s,
                &mut Process::default(),
                &mut WallSettings::default(),
            )
            .unwrap();
        assert_eq!(m.bed.centered(&stock(2., false), s.volume, 1.), [21., 46.]);
    }
}

#[test]
fn reach_diagnostics_preserve_fixed_placement_and_keep_bed_checks() {
    let mesh = stock(2., false);
    let reach =
        json!({"extruder_printable_area":"0x0,20x0,20x20,0x20","extruder_printable_height":[1.2]});
    let job = slice(&mesh, [15.; 2], reach.clone()).unwrap();
    let warning = job.warning().unwrap();
    assert!(
        warning.contains("strato 7 supera")
            && warning.contains("area dell’estrusore sullo strato 1")
    );
    assert_eq!(
        job.simulation_gcode(),
        slice(&mesh, [15.; 2], json!({}))
            .unwrap()
            .simulation_gcode()
    );
    assert!(slice(&mesh, [95.; 2], reach).is_err());
    // A convex envelope alone would miss the indentation in the nozzle area.
    let concave = json!({"extruder_printable_area":"0x0,20x0,20x20,15x20,15x15,14x15,14x20,0x20"});
    assert!(
        slice(&mesh, [10.; 2], concave)
            .unwrap()
            .warning()
            .unwrap()
            .contains("area dell’estrusore")
    );
    for height in [json!("nil"), json!([null]), json!(0), json!(2)] {
        let job = slice(
            &mesh,
            [12.; 2],
            json!({"extruder_printable_area":["0x0"],"extruder_printable_height":height}),
        )
        .unwrap();
        assert!(job.warning().is_none());
    }
}

#[test]
fn nozzle_configuration_rejects_bad_coordinates_and_multiple_tools() {
    for values in [
        json!({"extruder_offset":["1x2","3x4"]}),
        json!({"extruder_offset":"NaNx1"}),
        json!({"extruder_offset":"2x1x2"}),
        json!({"extruder_printable_area":["0x0,50x0,50x50","1x1,40x1,40x40"]}),
        json!({"extruder_printable_area":"0x0,50x0,50x50#1x1,40x1,40x40"}),
        json!({"extruder_printable_area":"0x0,50x50,50x0,0x50"}),
        json!({"extruder_printable_area":"101x0,150x0,150x100,101x100"}),
        json!({"extruder_printable_height":-1}),
        json!({"extruder_printable_height":[1001]}),
        json!({"preferred_orientation":-361}),
    ] {
        assert!(
            slice(&stock(2., false), [10.; 2], values.clone()).is_err(),
            "{values}"
        );
    }
}

fn compare_offset(mesh: &Mesh, mut options: Value) -> String {
    let original = slice(mesh, [30.; 2], options.clone()).unwrap();
    options["extruder_offset"] = json!(["3.25x-1.5"]);
    let shifted = slice(mesh, [30.; 2], options).unwrap();
    for (a, b) in original.layers().iter().zip(shifted.layers()) {
        assert_eq!(a.moves.len(), b.moves.len());
        for (u, v) in a.moves.iter().zip(&b.moves) {
            assert_eq!((u.from, u.to, u.role), (v.from, v.to, v.role));
        }
    }
    let a = original.simulation_gcode();
    let b = shifted.simulation_gcode();
    assert_eq!(a.lines().count(), b.lines().count());
    let mut count = 0;
    for (u, v) in a.lines().zip(b.lines()) {
        if !["G1 ", "G2 ", "G3 "].iter().any(|g| u.starts_with(g)) {
            assert_eq!(u, v);
            continue;
        }
        let fields = |line: &str| line.split_ascii_whitespace().count();
        assert_eq!(fields(u), fields(v));
        for (s, t) in u.split_ascii_whitespace().zip(v.split_ascii_whitespace()) {
            let shift = match s.as_bytes()[0] {
                b'X' => -3.25,
                b'Y' => 1.5,
                _ => {
                    assert_eq!(s, t);
                    continue;
                }
            };
            assert_eq!(s.as_bytes()[0], t.as_bytes()[0]);
            let delta = t[1..].parse::<f64>().unwrap() - s[1..].parse::<f64>().unwrap();
            assert!((delta - shift).abs() < 0.000002, "{s} -> {t}");
            count += 1;
        }
    }
    assert!(count > 20);
    b
}

#[test]
fn carriage_moves_translate_without_moving_walls_arcs_or_object_markers() {
    let mesh = stock(0.8, true);
    let mut settings = json!({"gcode_flavor":"klipper","exclude_object":true,
        "retraction_length":0.8,"retract_when_changing_layer":true,
        "z_hop":0.4,"travel_slope":20,"gcode_comments":true});
    for kind in ["Spiral Lift", "Slope Lift"] {
        settings["z_hop_types"] = json!(kind);
        let code = compare_offset(&mesh, settings.clone());
        assert!(code.contains(if kind == "Spiral Lift" {
            "spiral lift Z"
        } else {
            "slope lift Z"
        }));
        assert!(code.contains("CENTER=34,34"));
    }
    settings["wipe"] = json!(true);
    settings["wipe_distance"] = json!(1.5);
    assert!(compare_offset(&mesh, settings).contains(";WIPE_START"));
    let rings = [0., 0.6]
        .into_iter()
        .map(|z| {
            (0..128)
                .map(|i| {
                    let (s, c) = (std::f64::consts::TAU * i as f64 / 128.).sin_cos();
                    [10. + 8. * c, 10. + 8. * s, z]
                })
                .collect()
        })
        .collect();
    let round = support::from_faces(support::loft(rings, [10., 10.]));
    let arcs = compare_offset(&round, json!({"enable_arc_fitting":1,"resolution":0.01}));
    assert!(arcs.contains("G3 X") || arcs.contains("G2 X"));
}

#[test]
fn collision_verifier_restores_bed_coordinates_after_xy_translation() {
    let mesh = stock(0.6, false);
    // Carriage coordinates cross the prism but all nozzle moves clear it.
    let opts = json!({"extruder_offset":"5x0","bed_exclude_volumes":"5x9,8x9,8x19,5x19"});
    let job = slice(&mesh, [10.; 2], opts.clone()).unwrap();
    assert!(job.simulation_gcode().contains("G1 X5."));
    assert!(slice(&mesh, [6., 10.], opts).is_err());
}

#[test]
fn numbering_cannot_hide_a_collision_in_formatted_moves() {
    // The part clears this volume. Only rounding Z from
    // 0.6996 to 0.700 at export raises the last wall into the obstacle.
    let mesh = stock(0.6, false);
    let mut numbered = json!({
        "high_precision_gcode": 0,
        "z_offset": 0.0996,
        "bed_exclude_volumes": "0.6999..0.75;10x9,11x9,11x19,10x19"
    });
    let collision = |profile| slice(&mesh, [10., 10.], profile).err().unwrap();
    let reason = collision(numbered.clone());
    numbered["gcode_add_line_number"] = json!(true);
    assert!(reason.contains("Movimento nella riga"), "{reason}");
    assert_eq!(collision(numbered), reason);
}

#[test]
fn spiral_clearance_uses_carriage_coordinates_in_each_direction() {
    let mut faces = stock(2., false).triangles().to_vec();
    faces.extend(
        stock(2., false)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x + 10., y + 10., z])),
    );
    let mesh = support::from_faces(faces);
    for (offset, expected) in [("0x0", 9), ("5x-2", 19), ("-4x7", 0)] {
        let options = json!({
            "extruder_printable_area":["0x0,52x0,52x100,0x100"],"extruder_offset":[offset],
            "retraction_length":0.8,"retract_when_changing_layer":true,
            "z_hop":0.4,"z_hop_types":"Spiral Lift","travel_slope":3,
            "enable_arc_fitting":1,"sparse_infill_density":"0%","top_shell_layers":0,"bottom_shell_layers":0
        });
        let job = slice(&mesh, [41.; 2], options).unwrap();
        assert_eq!(
            job.simulation_gcode().matches("G3 Z").count(),
            expected,
            "{offset}"
        );
    }
}

#[test]
fn arrangement_centers_the_square_join_envelope_and_caps_the_margin() {
    let rings = [0., 2.]
        .into_iter()
        .map(|z| {
            vec![
                [0., 0., z],
                [14., 0., z],
                [14., 5., z],
                [5., 14., z],
                [0., 14., z],
            ]
        })
        .collect();
    let raw = support::from_faces(support::loft(rings, [5., 5.]));
    let rotated = raw
        .oriented(orca_rust_core::mesh::Pose {
            object: [0., 0., 30.],
            instance_z: 0.,
        })
        .unwrap()
        .unwrap();
    let mut m = orca_rust_core::profile::Motion::default();
    let volume = SETTINGS.volume;
    let [x, y] = m.bed.centered(&rotated, volume, 1.);
    for (enabled, tree, padding) in [(false, false, 1.), (true, false, 6.), (true, true, 12.)] {
        m.support.enabled = enabled;
        m.support.tree.enabled = tree;
        let [a, b] = m.arranged_position(&rotated, volume);
        assert!((a - x).abs() < 1e-8);
        assert!(
            ((b - y) / padding - 0.02786).abs() < 0.00005,
            "{}",
            (b - y) / padding
        );
    }
    let small = Volume { x: 19.2, ..volume };
    let [_, b] = m.arranged_position(&rotated, small);
    assert!((b - y).abs() < 0.002);
}

#[test]
fn adaptive_grid_exports_comments_only() {
    let model = stock(2., true);
    let base = slice(&model, [10., 20.], json!({})).unwrap();
    let job = slice(&model, [10., 20.], json!({"adaptive_bed_mesh_margin":0})).unwrap();
    let grid = job.bed_mesh().unwrap();
    assert_eq!(grid.first_min, [8., 18.]);
    assert_eq!(grid.first_max, [20., 30.]);
    assert_eq!(grid.count, [3, 3]);
    assert_eq!(grid.point(1, 1), Some([14., 24.]));
    assert_eq!(grid.point(2, 2), Some(grid.max));
    assert_eq!(grid.point(3, 0), None);
    assert_eq!(grid.point(0, 3), None);
    assert!(base.bed_mesh().is_none());
    assert_eq!(job.distance(Role::Skirt), 0.);
    let code = job.simulation_gcode();
    assert!(code.contains("; bed_mesh_probe_count = 3,3\n; bed_mesh_algo = bicubic\n"));
    let commands = |job: &Job| {
        job.simulation_gcode()
            .lines()
            .filter(|l| !l.starts_with(';'))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(commands(&base), commands(&job));
}

#[test]
fn clamp_each_axis_before_rounding_intervals_and_applying_firmware_floor() {
    let model = stock(2., false);
    let job = slice(
        &model,
        [10., 20.],
        json!({
            "bed_mesh_min":"9, 15", "bed_mesh_max":"20.25x30",
            "bed_mesh_probe_distance":"2.25, 50", "adaptive_bed_mesh_margin":2,
            "gcode_flavor":"klipper", "extruder_offset":["3x-5"]
        }),
    )
    .unwrap();
    let grid = job.bed_mesh().unwrap();
    assert_eq!(grid.min, [9., 16.]);
    assert_eq!(grid.max, [20.25, 30.]);
    assert_eq!(grid.count, [6, 4]);
    assert_eq!(grid.point(1, 3), Some([11.25, 30.]));
    let grid = slice(
        &model,
        [10.; 2],
        json!({"bed_mesh_probe_distance":"0x0.01","adaptive_bed_mesh_margin":-2.25}),
    )
    .unwrap()
    .bed_mesh()
    .unwrap();
    assert_eq!(grid.count, [9; 2]);
}

#[test]
fn skirt_height_controls_the_probe_outline_even_without_printed_loops() {
    let grid = |profile| {
        slice(&stock(2., false), [20.; 2], profile)
            .unwrap()
            .bed_mesh()
            .unwrap()
    };
    let disabled = grid(json!({"skirt_height":0,"skirt_distance":5,"adaptive_bed_mesh_margin":0}));
    assert_eq!(disabled.min, [20.; 2]);
    let zero = grid(json!({"skirt_loops":0,"skirt_distance":5,"adaptive_bed_mesh_margin":0}));
    assert_eq!(zero.min, [15.; 2]);
    let loops = grid(json!({"skirt_loops":2,"skirt_distance":5,"adaptive_bed_mesh_margin":0}));
    let pitch = 0.2 + std::f64::consts::PI * 0.05;
    assert!((loops.min[0] - (15. - 2. * pitch)).abs() < 1e-6);
    let brim = grid(
        json!({"brim_width":3,"brim_type":"outer_only","brim_object_gap":0.2,"adaptive_bed_mesh_margin":0}),
    );
    assert!((brim.min[1] - (18. - 8. * pitch - 0.2)).abs() < 1e-6);
}

#[test]
fn probe_bounds_are_not_silently_truncated_to_plate_or_keepout() {
    let model = stock(1., false);
    let job = slice(&model, [1.; 2], json!({"bed_mesh_probe_distance":"3x3"})).unwrap();
    let grid = job.bed_mesh().unwrap();
    assert!(grid.outside_plate && grid.usable());
    assert_eq!(grid.min, [-1.; 2]);
    assert!(job.warning().unwrap().contains("sondaggio"));
    let job = slice(
        &model,
        [10.; 2],
        json!({"bed_mesh_min":"2,2","bed_exclude_area":"8x8,9x8,9x9,8x9"}),
    )
    .unwrap();
    assert!(job.bed_mesh().unwrap().outside_plate);
    let job = slice(
        &model,
        [10.; 2],
        json!({"bed_mesh_min":"8,8","bed_mesh_max":"20,20"}),
    )
    .unwrap();
    assert!(!job.bed_mesh().unwrap().outside_plate);
}

#[test]
fn empty_probe_intersection_warns_and_suppresses_samples() {
    for cfg in [
        json!({"bed_mesh_min":"20,1"}),
        json!({"bed_mesh_max":"5,30"}),
        json!({"adaptive_bed_mesh_margin":-8}),
    ] {
        let job = slice(&stock(1., false), [10.; 2], cfg).unwrap();
        let grid = job.bed_mesh().unwrap();
        assert!(!grid.usable());
        assert_eq!(grid.point(0, 0), None);
        assert!(job.warning().unwrap().contains("vuota"));
        let code = job.simulation_gcode();
        assert!(!code.contains("bed_mesh_probe_count"));
        assert!(code.contains("bed_mesh_unavailable"));
    }
}

#[test]
fn invalid_probe_profiles_fail_before_planning() {
    for cfg in [
        json!({"bed_mesh_min":"10,10","bed_mesh_max":"10,20"}),
        json!({"bed_mesh_min":"0xNaN"}),
        json!({"bed_mesh_max":"10,20,30"}),
        json!({"bed_mesh_max":"20"}),
        json!({"adaptive_bed_mesh_margin":-100000}),
        json!({"bed_mesh_probe_distance":"2,-1"}),
        json!({"bed_mesh_probe_distance":["1x2","3x4"]}),
    ] {
        assert!(slice(&stock(1., false), [10.; 2], cfg).is_err());
    }
}

#[test]
fn connected_bed_rings_recover_the_hole_and_separate_bands() {
    let mesh = stock(1., false);
    let frame = json!({"bed_exclude_area":"0x0,100x0,100x100,0x100,0x0,2x2,2x98,98x98,98x2,2x2"});
    slice(&mesh, [10.; 2], frame.clone()).unwrap();
    assert!(
        slice(&mesh, [91., 10.], frame)
            .unwrap_err()
            .contains("esclusa")
    );
    let bands = json!({"bed_exclude_area":["0x0","3x0","3x99","0x99","0x0","97x0","97x0","100x0","100x99","97x99","97x0","0x0"]});
    slice(&mesh, [50., 1.], bands.clone()).unwrap();
    for x in [2., 90.] {
        assert!(
            slice(&mesh, [x, 15.], bands.clone())
                .unwrap_err()
                .contains("esclusa")
        );
    }
    let top =
        json!({"bed_exclude_area":"5x100,5x95,20x95,20x100,80x100,80x95,100x95,100x100,80x100"});
    slice(&mesh, [46., 91.], top.clone()).unwrap();
    for x in [10., 83.] {
        assert!(
            slice(&mesh, [x, 91.], top.clone())
                .unwrap_err()
                .contains("esclusa")
        );
    }
}

#[test]
fn wrapping_reservation_checks_manual_placement_and_moves_the_automatic_one() {
    let mesh = stock(1., false);
    for active in [0, 1] {
        let cfg = json!({"enable_wrapping_detection":active,"wrapping_exclude_area":["40x40","60x40","60x60","40x60"]});
        let mut s = SETTINGS;
        let (motion, ignored) = Profile::from_json(&cfg.to_string())
            .unwrap()
            .apply(
                &mut s,
                &mut Process::default(),
                &mut WallSettings::default(),
            )
            .unwrap();
        assert!(ignored.is_empty());
        let [x, y] = motion.arranged_position(&mesh, s.volume);
        if active == 0 {
            assert_eq!([x, y], [46., 46.]);
        } else {
            assert!(x + 8. < 40. || x > 60. || y + 8. < 40. || y > 60.);
        }
        slice(&mesh, [x, y], cfg.clone()).unwrap();
        slice(&mesh, [32., 46.], cfg.clone()).unwrap();
        assert_eq!(slice(&mesh, [46.; 2], cfg).is_ok(), active == 0);
    }
}

#[test]
fn malformed_material_or_wrapping_exclusions_are_not_silently_removed() {
    for cfg in [
        json!({"bed_exclude_area":"0x0,2x2,0x2,2x0"}),
        json!({"bed_exclude_area":"0x0,2x2,0x0,2x2,0x0"}),
        json!({"wrapping_exclude_area":"0x0,2x2,0x2,2x0"}),
        json!({"wrapping_exclude_area":"0x0,2x2,3xNaN"}),
    ] {
        assert!(
            Profile::from_json(&cfg.to_string())
                .unwrap()
                .check()
                .is_err()
        );
    }
}

#[test]
fn no_space_for_wrapping_is_reported_before_and_after_arrangement() {
    let mesh = stock(1., false);
    let cfg =
        json!({"enable_wrapping_detection":1,"wrapping_exclude_area":"0x0,100x0,100x100,0x100"});
    let mut s = SETTINGS;
    let (motion, _) = Profile::from_json(&cfg.to_string())
        .unwrap()
        .apply(
            &mut s,
            &mut Process::default(),
            &mut WallSettings::default(),
        )
        .unwrap();
    assert!(motion.try_arranged_position(&mesh, s.volume).is_err());
    assert!(
        slice(&mesh, [40., 50.], cfg)
            .unwrap_err()
            .contains("rilevamento")
    );
}

#[test]
fn tower_estimate_is_opt_in_single_filament_and_does_not_add_purge_paths() {
    let mesh = stock(2., false);
    let mut cfg = json!({"enable_prime_tower":1,"wipe_tower_wall_type":"rectangle",
        "wipe_tower_x":[50],"wipe_tower_y":[40],"prime_tower_width":20,
        "prime_tower_brim_width":0,"wipe_tower_rotation_angle":90});
    let off = slice(&mesh, [10.; 2], cfg.clone()).unwrap();
    assert!(off.tower_preview().is_none());
    assert!(off.simulation_gcode().contains("; enable_prime_tower = 0"));
    cfg["enable_wrapping_detection"] = json!(true);
    let on = slice(&mesh, [10.; 2], cfg.clone()).unwrap();
    let t = on.tower_preview().unwrap();
    assert_eq!([t.width, t.depth, t.brim], [20., 5., 0.]);
    assert!(t.conflicts.is_empty());
    assert!(
        t.outline
            .exterior()
            .0
            .iter()
            .all(|c| (45. - 1e-6..=50. + 1e-6).contains(&c.x)
                && (40. - 1e-6..=60. + 1e-6).contains(&c.y))
    );
    assert_eq!(on.distance(Role::OuterWall), off.distance(Role::OuterWall));
    cfg["wipe_tower_type"] = json!("type1");
    assert_eq!(
        slice(&mesh, [10.; 2], cfg.clone())
            .unwrap()
            .tower_preview()
            .unwrap()
            .depth,
        10.
    );
    cfg["timelapse_type"] = json!(1);
    assert_eq!(
        slice(&mesh, [10.; 2], cfg)
            .unwrap()
            .tower_preview()
            .unwrap()
            .depth,
        5.
    );
}

#[test]
fn tower_clearance_distinguishes_nozzle_body_rod_and_lid() {
    let mesh = stock(3., false);
    let estimate = |x, y| {
        slice(&mesh,[10.;2],json!({
        "enable_wipe_tower":1,"timelapse_type":1,"wipe_tower_wall_type":"rectangle",
        "wipe_tower_x":[x],"wipe_tower_y":[y],"wipe_tower_width":8,"wipe_tower_brim_width":0,
        "z_hop":0,"extruder_clearance_radius":15,"extruder_clearance_height_to_rod":32,
        "extruder_clearance_height_to_lid":75,"extruder_clearance_dist_to_rod":11,"nozzle_height":2
    })).unwrap()
    };
    for (x, y, limit) in [
        (22., 10., 0.),
        (30., 10., 2.),
        (60., 27., 32.),
        (60., 31., 75.),
    ] {
        assert_eq!(estimate(x, y).tower_preview().unwrap().allowed_rise, limit);
    }
    assert!(
        !estimate(14., 13.)
            .tower_preview()
            .unwrap()
            .conflicts
            .is_empty()
    );
    assert!(
        !estimate(93., 70.)
            .tower_preview()
            .unwrap()
            .conflicts
            .is_empty()
    );
}

#[test]
fn tower_ribs_automatic_brim_and_cone_change_the_first_layer_footprint() {
    use geo::BoundingRect;
    let mesh = stock(10., false);
    let mut cfg = json!({"enable_prime_tower":1,"timelapse_type":1,"wipe_tower_x":45,"wipe_tower_y":40,
        "prime_tower_width":10,"prime_tower_brim_width":-1,"wipe_tower_rib_width":2,"wipe_tower_extra_rib_length":5});
    let job = slice(&mesh, [10.; 2], cfg.clone()).unwrap();
    let rib = job.tower_preview().unwrap();
    let expected = 5. + 5. * 15. / 95. + 7. / 2_f64.sqrt();
    assert!((rib.width - expected).abs() < 0.0001);
    assert_eq!(rib.width, rib.depth);
    assert!((rib.brim - 0.914159).abs() < 1e-5);
    cfg["wipe_tower_wall_type"] = json!("cone");
    cfg["wipe_tower_cone_angle"] = json!(90);
    let job = slice(&mesh, [10.; 2], cfg).unwrap();
    assert!(
        (job.tower_preview()
            .unwrap()
            .outline
            .bounding_rect()
            .unwrap()
            .height()
            - 20.)
            .abs()
            < 1e-5
    );
}

#[test]
fn malformed_tower_parameters_are_rejected() {
    for cfg in [
        json!({"wipe_tower_x":[1,2]}),
        json!({"wipe_tower_rotation_angle":"NaN"}),
        json!({"prime_tower_width":1.5}),
        json!({"wipe_tower_cone_angle":91}),
        json!({"wipe_tower_rib_width":301}),
        json!({"extruder_clearance_radius":-1}),
        json!({"wipe_tower_wall_type":"unknown"}),
        json!({"prime_tower_brim_width":-2}),
    ] {
        assert!(
            Profile::from_json(&cfg.to_string())
                .unwrap()
                .check()
                .is_err()
        );
    }
}

#[test]
fn fine_nozzle_keeps_the_complete_wide_brim() {
    let mesh = stock(2., false);
    let cfg = json!({"nozzle_diameter":[0.2],"layer_height":0.1,"initial_layer_print_height":0.1,
        "line_width":0.22,"initial_layer_line_width":0.25,"brim_type":"outer_only","brim_object_gap":0.15,"brim_width":5});
    let job = slice(&mesh, [40.; 2], cfg).unwrap();
    let moves = job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.role == Role::Brim);
    let lo = moves.clone().map(|m| m.to[0]).reduce(f64::min).unwrap();
    assert!((34.9..35.5).contains(&lo), "{lo}");
    assert!(job.distance(Role::Brim) > 850.);
}
