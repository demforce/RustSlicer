mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    profile::{Motion, Profile},
    slice::Volume,
    travel::{Hop, Lift, Surfaces},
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
    width: 0.4,
    height: 0.2,
};

fn slice(hole: bool, opts: Value) -> Result<Job, String> {
    slice_mesh(&support::stock(2., hole), opts)
}

fn slice_mesh(mesh: &orca_rust_core::mesh::Mesh, opts: Value) -> Result<Job, String> {
    let (mut s, mut p, mut w) = (
        SETTINGS,
        Process {
            density: 0,
            top: 0,
            bottom: 0,
            ..Default::default()
        },
        WallSettings::default(),
    );
    let (m, ignored) = Profile::from_json(&opts.to_string())?.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty());
    Job::prepare_profile(mesh, s, p, w, m)
}

#[test]
fn filament_overrides_are_order_independent_and_nil_inherits() {
    let profile = Profile::from_json(
        r#"{
        "filament_retraction_length":["0.7"],"retraction_length":[0.8],
        "filament_retraction_minimum_travel":[0.4],"retraction_minimum_travel":[2],
        "filament_retraction_speed":[null],"retraction_speed":[35],
        "filament_deretraction_speed":["nil"],"deretraction_speed":[20],
        "filament_retract_restart_extra":[-0.01],"retract_restart_extra":0.1,
        "filament_retract_when_changing_layer":[true],"retract_when_changing_layer":false,
        "filament_z_hop":[0.6],"z_hop":0.1,
        "filament_z_hop_types":["Spiral Lift"],"z_hop_types":["Normal Lift"],
        "filament_retract_lift_above":[0.1],"retract_lift_above":0.2,
        "filament_retract_lift_below":[0.5],"retract_lift_below":0.6,
        "filament_retract_lift_enforce":["Top and Bottom"],"retract_lift_enforce":"Top Only"
    }"#,
    )
    .unwrap();
    let mut s = SETTINGS;
    let (m, ignored) = profile
        .apply(
            &mut s,
            &mut Process::default(),
            &mut WallSettings::default(),
        )
        .unwrap();
    assert!(ignored.is_empty());
    let r = m.retraction;
    assert_eq!(
        (
            r.length,
            r.minimum,
            r.speed,
            r.restart_speed,
            r.restart_extra
        ),
        (0.7, 0.4, 35., 20., -0.01)
    );
    assert!(r.layer_change);
    assert_eq!(
        (r.hop, r.kind, r.above, r.below, r.surfaces),
        (0.6, Hop::Spiral, 0.1, 0.5, Surfaces::Both)
    );
}

#[test]
fn zero_length_is_inert_even_with_forced_retract_and_lift() {
    let ordinary = slice(true, json!({})).unwrap();
    let off = slice(
        true,
        json!({"retraction_length":0,"z_hop":1.5,"retract_when_changing_layer":true}),
    )
    .unwrap();
    assert_eq!(ordinary.simulation_gcode(), off.simulation_gcode());
    assert!(off.layers().iter().all(|l| l.retractions.is_empty()));
}

#[test]
fn stationary_change_retracts_once_and_obeys_previous_lift_height() {
    let job=slice(false,json!({"seam_gap":"0%","retraction_length":0.7,"retract_when_changing_layer":true,
        "retraction_minimum_travel":500,"retract_lift_above":0.4,"retract_lift_below":0.8,"gcode_comments":1})).unwrap();
    for (i, l) in job.layers().iter().enumerate() {
        assert_eq!(l.retractions.len(), 1);
        assert_eq!(l.retractions[0].before, 0);
        if i > 0 {
            assert!(l.moves[0].extrude);
        }
        assert_eq!(
            l.retractions[0].lift,
            if (2..=4).contains(&i) {
                Lift::Normal
            } else {
                Lift::None
            }
        );
    }
    let code = job.simulation_gcode();
    assert_eq!(code.matches("; retract\n").count(), 11);
    assert_eq!(code.matches("; unretract\n").count(), 10);
    assert_eq!(code.matches("; restore layer Z").count(), 3);
}

#[test]
fn firmware_retraction_uses_only_g10_g11_with_terminal_pull() {
    let job = slice(
        false,
        json!({"use_firmware_retraction":1,"retract_when_changing_layer":1,"z_hop":0}),
    )
    .unwrap();
    let code = job.simulation_gcode();
    assert_eq!(code.matches("G10\n").count(), 11);
    assert_eq!(code.matches("G11\n").count(), 10);
    assert!(!code.contains("G1 E"));
    assert!(code.ends_with("G10\n"));
}

#[test]
fn signed_restart_and_absolute_coordinates_do_not_change_deposition() {
    let mut options = json!({"retraction_length":0.8,"retract_when_changing_layer":1,"retraction_speed":25,
        "retract_restart_extra":-0.05, "deretraction_speed":0,"high_precision_gcode":true,"gcode_comments":1});
    let rel = slice(true, options.clone()).unwrap().simulation_gcode();
    assert_eq!(rel.matches(" F1500.000 ; retract\n").count(), 21);
    assert_eq!(rel.matches(" F1500.000 ; unretract\n").count(), 20);
    options["use_relative_e_distances"] = false.into();
    let abs = slice(true, options).unwrap().simulation_gcode();
    let mut pos = 0.;
    let mut emitted = abs
        .lines()
        .filter(|l| l.starts_with("G1 ") || l.starts_with("G92 "));
    for line in rel.lines().filter(|l| l.starts_with("G1 ")) {
        let v = |l: &str| {
            l.split_whitespace()
                .find_map(|s| s.strip_prefix('E')?.parse::<f64>().ok())
        };
        let next = loop {
            let cmd = emitted.next().unwrap();
            if cmd.starts_with("G92 ") {
                pos = 0.;
            } else {
                break cmd;
            }
        };
        if let Some(delta) = v(line) {
            if line.ends_with("; retract") {
                assert!((delta + 0.8).abs() < 0.000002);
            }
            if line.ends_with("; unretract") {
                assert!((delta - 0.75).abs() < 0.000002);
            }
            let new = v(next).unwrap();
            assert!((new - pos - delta).abs() < 0.000002);
            pos = new;
        } else {
            assert_eq!(next, line);
        }
    }
}

#[test]
fn suppress_only_concealed_travels_and_never_cross_a_hole_unretracted() {
    let mut options = json!({"wall_loops":2,"sparse_infill_density":"15%","infill_anchor_max":0,
        "retraction_length":0.8, "retraction_minimum_travel":0.1});
    let all = slice(true, options.clone()).unwrap();
    options["reduce_infill_retraction"] = true.into();
    let reduced = slice(true, options).unwrap();
    let (mut skipped, mut crossed) = (0, 0);
    for (original, layer) in all.layers().iter().zip(reduced.layers()) {
        assert_eq!(original.moves.len(), layer.moves.len());
        skipped += original.retractions.len() - layer.retractions.len();
        for r in &original.retractions {
            let m = &layer.moves[r.before];
            let across = (1..100).any(|i| {
                (0..2).all(|axis| {
                    let p = m.from[axis] + (m.to[axis] - m.from[axis]) * f64::from(i) / 100.;
                    p > 12. && p < 16.
                })
            });
            if across {
                crossed += 1;
                assert!(layer.retractions.iter().any(|pull| pull.before == r.before));
            }
        }
    }
    assert!(
        skipped > 0 && crossed > 0,
        "skipped {skipped}, crossed {crossed}"
    );
    assert_eq!(all.distance(Role::Sparse), reduced.distance(Role::Sparse));
}

#[test]
fn spiral_is_bounded_and_finishes_at_the_departure_point() {
    let job = slice(
        true,
        json!({"retraction_length":1,"z_hop_types":"Spiral Lift","resolution":0.001,
        "gcode_comments":true,"retract_when_changing_layer":true}),
    )
    .unwrap();
    for (i, l) in job.layers().iter().enumerate() {
        for r in &l.retractions {
            if i == 0 && r.before == 0 {
                assert_eq!(r.lift, Lift::Normal);
                continue;
            }
            let Lift::Spiral { center, steps } = r.lift else {
                panic!()
            };
            assert_eq!(steps, 78);
            let start = l.moves[r.before].from;
            let radius = (start[0] - center[0]).hypot(start[1] - center[1]);
            assert!(radius * (1. - (std::f64::consts::PI / steps as f64).cos()) <= 0.001);
            for p in center {
                assert!(p >= radius && p + radius <= 100.);
            }
        }
    }
    assert_eq!(
        job.simulation_gcode().matches("; spiral lift Z").count(),
        78 * 19
    );
}

#[test]
fn invalid_options_do_not_replace_settings() {
    for values in [
        json!({"print_order":"unknown"}),
        json!({"reduce_crossing_wall":"yes"}),
        json!({"max_travel_detour_distance":"-1%"}),
        json!({"max_travel_detour_distance":"NaN"}),
        json!({"max_travel_detour_distance":"10%%"}),
        json!({"z_hop":5.01}),
        json!({"retraction_length":-1}),
        json!({"travel_slope":0}),
        json!({"travel_slope":91}),
        json!({"filament_z_hop_types":["bad"]}),
        json!({"retract_lift_enforce":"invalid"}),
        json!({"retraction_speed":0}),
        json!({"deretraction_speed":-1}),
        json!({"retract_lift_above":-1}),
        json!({"initial_layer_travel_speed":"0%"}),
        json!({"retract_when_changing_layer":"yes"}),
        json!({"retraction_length":[1,2]}),
        json!({"filament_retract_restart_extra":"NaN"}),
    ] {
        let mut s = SETTINGS;
        let mut profile = Profile::from_json(&values.to_string()).unwrap();
        profile.put("layer_height", "0.1");
        assert!(
            profile
                .apply(
                    &mut s,
                    &mut Process::default(),
                    &mut WallSettings::default()
                )
                .is_err(),
            "{values}"
        );
        assert_eq!(s.height, 0.2);
    }
    let m = Motion::default();
    assert_eq!(m.travel_speeds(true), (60., 10.));
}

fn islands(opts: Value) -> Job {
    let square = support::stock(2., false);
    let mut faces = square.triangles().to_vec();
    faces.extend(
        square
            .triangles()
            .iter()
            .map(|tri| tri.map(|[x, y, z]| [x + 10., y + 10., z])),
    );
    let mesh = support::from_faces(faces);
    let (mut s, mut p, mut w) = (
        SETTINGS,
        Process {
            walls: 2,
            top: 0,
            bottom: 0,
            density: 0,
            ..Default::default()
        },
        WallSettings::default(),
    );
    let (motion, ignored) = Profile::from_json(&opts.to_string())
        .unwrap()
        .apply(&mut s, &mut p, &mut w)
        .unwrap();
    assert!(ignored.is_empty());
    Job::prepare_profile(&mesh, s, p, w, motion).unwrap()
}

#[test]
fn print_order_changes_visits_without_replacing_beads() {
    for mode in ["default", "snake", "best_of", "as_obj_list"] {
        let job = islands(
            json!({"print_order":mode,"retraction_length":0.8,"retract_when_changing_layer":false}),
        );
        let mut last = [0., 0.];
        for (i, layer) in job.layers().iter().enumerate() {
            let outer: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| m.seam && m.role == Role::OuterWall)
                .map(|m| m.from)
                .collect();
            let lower_first = mode == "as_obj_list" && i % 2 == 1;
            assert_eq!(outer.len(), 2);
            for (p, want) in outer.iter().zip(if lower_first {
                [17.8, 20.2]
            } else {
                [20.2, 17.8]
            }) {
                assert!(p.iter().all(|v| (v - want).abs() < 0.001), "{mode} {p:?}");
            }
            assert_eq!(
                layer.retractions.len(),
                if i > 0 && mode == "as_obj_list" { 1 } else { 2 }
            );
            for m in &layer.moves {
                assert_eq!(last, m.from);
                last = m.to;
            }
        }
        assert!((job.distance(Role::OuterWall) - 20. * (7.6 * 4. - 0.04)).abs() < 0.01);
    }
}

#[test]
fn finish_each_island_in_requested_pass_order() {
    for first in [false, true] {
        let job = islands(
            json!({"is_infill_first":first,"sparse_infill_density":"15%","wall_sequence":"outer-inner",
            "skirt_loops":1, "seam_slope_type":"external", "seam_slope_min_length":6}),
        );
        let mut last = [0., 0.];
        for (i, layer) in job.layers().iter().enumerate() {
            let mut visits = Vec::new();
            for m in &layer.moves {
                assert_eq!(last, m.from);
                last = m.to;
                if !m.extrude || m.role == Role::Skirt {
                    continue;
                }
                let stop = (m.from[0] > 19., m.role);
                if visits.last() != Some(&stop) {
                    visits.push(stop)
                }
            }
            let sequence = if first {
                [Role::Sparse, Role::OuterWall, Role::InnerWall]
            } else {
                [Role::OuterWall, Role::InnerWall, Role::Sparse]
            };
            let expected: Vec<_> = [true, false]
                .into_iter()
                .flat_map(|island| sequence.map(|r| (island, r)))
                .collect();
            assert_eq!(visits, expected);
            assert_eq!(layer.moves.iter().any(|m| m.scarf.is_some()), i > 0);
        }
    }
}

#[test]
fn through_hole_keeps_related_walls_together() {
    let job = slice(true, json!({"wall_loops":2})).unwrap();
    for layer in job.layers() {
        let starts: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| m.seam)
            .map(|m| m.role)
            .collect();
        assert_eq!(
            starts,
            [
                Role::InnerWall,
                Role::OuterWall,
                Role::InnerWall,
                Role::OuterWall
            ]
        );
    }
}

#[test]
fn concentric_islands_keep_aligned_seams_in_the_same_corner() {
    let mut faces = support::stock(2., true).triangles().to_vec();
    faces.extend(
        support::stock(2., false)
            .triangles()
            .iter()
            .map(|tri| tri.map(|[x, y, z]| [3. + x / 4., 3. + y / 4., z])),
    );
    let job = Job::prepare_configured(
        &support::from_faces(faces),
        SETTINGS,
        Process::default(),
        WallSettings::classic(),
    )
    .unwrap();
    for layer in job.layers() {
        let seams: Vec<_> = layer.moves.iter().filter(|m| m.seam).collect();
        assert_eq!(seams.len(), 3);
        assert!(seams.iter().all(|m| m.from[0] > 14. && m.from[1] > 14.));
    }
}

#[test]
fn detours_avoid_bore_and_preserve_every_deposition() {
    use geo::{Intersects, Line, Rect};
    let mut opts: Value = serde_json::from_str(include_str!("../examples/detour.json")).unwrap();
    let routed = slice(true, opts.clone()).unwrap();
    opts["reduce_crossing_wall"] = false.into();
    let direct = slice(true, opts.clone()).unwrap();
    let hole = Rect::new((12., 12.), (16., 16.));
    let mut crossings = 0;
    for (i, (a, b)) in direct.layers().iter().zip(routed.layers()).enumerate() {
        // There is no previously printed wall during initial positioning.
        let skip = usize::from(i == 0);
        let deposition = |m: &orca_rust_core::job::Move| {
            m.extrude.then_some((m.from, m.to, m.role, m.width, m.seam))
        };
        assert!(
            a.moves
                .iter()
                .filter_map(deposition)
                .eq(b.moves.iter().filter_map(deposition))
        );
        crossings += a
            .moves
            .iter()
            .skip(skip)
            .filter(|m| !m.extrude && hole.intersects(&Line::new(m.from, m.to)))
            .count();
        assert!(
            b.moves
                .iter()
                .skip(skip)
                .all(|m| !hole.intersects(&Line::new(m.from, m.to)))
        );
        assert!(b.moves.windows(2).all(|p| p[0].to == p[1].from));
        assert_eq!(a.retractions.len(), b.retractions.len());
    }
    assert!(crossings > 0);
    assert!(routed.distance(Role::Travel) > direct.distance(Role::Travel));
    opts["reduce_crossing_wall"] = true.into();
    opts["max_travel_detour_distance"] = "0.00001%".into();
    assert_eq!(
        direct.simulation_gcode(),
        slice(true, opts).unwrap().simulation_gcode()
    );
}

#[test]
fn multi_leg_move_retracts_once_based_on_total_length() {
    for firmware in [true, false] {
        let job=slice(false,json!({"reduce_crossing_wall":true,"max_travel_detour_distance":1.,
            "retraction_length":0.8,"use_firmware_retraction":firmware,"retraction_minimum_travel":0.7,
            "z_hop":0.4,"z_hop_types":"Normal Lift","gcode_comments":true})).unwrap();
        let layer = &job.layers()[1];
        assert_eq!(layer.retractions.len(), 1);
        assert_eq!(layer.retractions[0].before, 0);
        let legs = &layer.moves[..2];
        assert!(
            legs.iter()
                .all(|m| !m.extrude && (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) < 0.7)
        );
        let code = job.simulation_gcode();
        let start = code
            .split(";LAYER:1\n")
            .nth(1)
            .unwrap()
            .split(";TYPE:")
            .next()
            .unwrap();
        assert_eq!(start.matches("; Travel").count(), 2);
        assert_eq!(start.matches("; normal lift Z").count(), 1);
        assert_eq!(start.matches("; restore layer Z").count(), 1);
        let restart = start
            .find(if firmware { "G11" } else { "; unretract" })
            .unwrap();
        assert!(start.find("; normal lift Z").unwrap() < start.find("; Travel").unwrap());
        assert!(start.rfind("; Travel").unwrap() < start.find("; restore layer Z").unwrap());
        assert!(start.find("; restore layer Z").unwrap() < restart);
    }
}

#[test]
fn routed_layers_remain_continuous_after_skirt_and_cache_reuse() {
    let opts = json!({"reduce_crossing_wall":true,"sparse_infill_density":"100%","skirt_loops":1,
        "skirt_height":3,"reduce_infill_retraction":true,"retraction_length":0.8});
    let job = slice(true, opts.clone()).unwrap();
    assert_eq!(
        job.simulation_gcode(),
        slice(true, opts).unwrap().simulation_gcode()
    );
    let mut last = [0., 0.];
    for layer in job.layers() {
        for m in &layer.moves {
            assert_eq!(m.from, last);
            last = m.to;
        }
    }
    assert!(job.layers()[0].moves.iter().any(|m| m.role == Role::Skirt));
    assert!(
        job.layers()[8]
            .moves
            .windows(2)
            .any(|p| !p[0].extrude && !p[1].extrude)
    );
}

#[test]
fn wipe_overrides_and_invalid_combinations() {
    let opts = json!({
        "wipe": false, "filament_wipe": ["1"],
        "wipe_distance": 2, "filament_wipe_distance": [1.25],
        "retraction_length": 0.8, "retract_before_wipe": "10%",
        "filament_retract_before_wipe": ["75%"], "filament_retract_after_wipe": ["50%"],
        "retract_when_changing_layer": true, "gcode_comments": true,
        "role_based_wipe_speed": false, "wipe_speed": "50%", "travel_speed": 120
    });
    let job = slice(false, opts).unwrap();
    let code = job.simulation_gcode();
    assert!((job.distance(Role::Wipe) - 12.5).abs() < 1e-6);
    assert_eq!(code.matches(";WIPE_START\nG1 F3600.000").count(), 10);
    assert_eq!(code.matches("G1 E-0.6000000 ").count(), 10);
    assert_eq!(code.matches("G1 E-0.2000000 ").count(), 10);
    for invalid in [
        json!({"wipe":1, "use_firmware_retraction":1}),
        json!({"wipe_distance":-1}),
        json!({"retract_before_wipe":"101%"}),
        json!({"filament_retract_after_wipe":["-1%"]}),
        json!({"wipe_speed":"NaN%"}),
    ] {
        assert!(slice(false, invalid.clone()).is_err(), "{invalid}");
    }
}

#[test]
fn wipe_without_filament_motion_and_zero_distance() {
    let opts =
        json!({"wipe":1, "retraction_length":0, "retract_when_changing_layer":1, "z_hop":0.4});
    let job = slice(false, opts).unwrap();
    assert!(job.layers()[0].retractions.is_empty());
    assert!(
        job.layers()
            .iter()
            .flat_map(|l| &l.retractions)
            .all(|p| p.lift == Lift::None)
    );
    let code = job.simulation_gcode();
    assert_eq!(code.matches(";WIPE_START").count(), 10);
    assert!(!code.contains("G1 E"));
    assert!(code.ends_with(";WIPE_END\n"));
    let disabled = slice(true, json!({"retraction_length":0.8}))
        .unwrap()
        .simulation_gcode();
    for options in [
        json!({"retraction_length":0.8,"wipe":true,"wipe_distance":0}),
        json!({"retraction_length":0.8,"wipe":true,"filament_wipe":[false]}),
    ] {
        assert_eq!(slice(true, options).unwrap().simulation_gcode(), disabled);
    }
}

#[test]
fn wipes_follow_clipped_loops_without_changing_deposition() {
    let mut options = json!({"retraction_length":0.8, "wipe":true, "wipe_distance":9,
        "retract_before_wipe":0, "retract_after_wipe":"10%", "retract_when_changing_layer":1,
        "gcode_comments":1,"z_hop_types":"Spiral Lift","seam_gap":"0%"});
    for avoid in [false, true] {
        options["reduce_crossing_wall"] = avoid.into();
        let job = slice(false, options.clone()).unwrap();
        let code = job.simulation_gcode();
        assert_eq!(code.matches("; wipe and retract").count(), 20);
        assert_eq!(code.matches("; unretract").count(), 10);
        assert_eq!(code.matches(";WIPE_END").count(), 10);
        assert!(code.ends_with("G1 E-0.0800000 F1800.000 ; retract\n"));
        let layer = &job.layers()[1];
        assert_eq!(layer.moves[0].role, Role::Wipe);
        assert_eq!(
            layer.moves[0].to,
            job.layers()[0].moves.iter().find(|m| m.seam).unwrap().to
        );
        let mut last = None;
        for m in job.layers().iter().flat_map(|l| &l.moves) {
            if let Some(point) = last {
                assert_eq!(m.from, point);
            }
            if m.role == Role::Wipe {
                assert!(!m.extrude && !m.seam && m.width == 0.);
            }
            last = Some(m.to);
        }
        let plain = slice(false, json!({"seam_gap":"0%"})).unwrap();
        assert_eq!(
            job.distance(Role::OuterWall),
            plain.distance(Role::OuterWall)
        );
        assert!((job.distance(Role::Wipe) - 90.).abs() < 1e-6);
    }
}

#[test]
fn wipe_cap_and_relative_rounding_preserve_retraction() {
    let code = slice(
        false,
        json!({"retraction_length":0.8, "wipe":1, "wipe_distance":0.25,
        "retraction_speed":20,"retract_before_wipe":"20%", "retract_after_wipe":"10%",
        "role_based_wipe_speed":false,"wipe_speed":80, "high_precision_gcode":1,
        "retract_when_changing_layer":true}),
    )
    .unwrap()
    .simulation_gcode();
    assert_eq!(code.matches("G1 E-0.657500 ").count(), 10);
    assert_eq!(
        code.matches(" E-0.062500\n;WIPE_END\nG1 E-0.080000 ")
            .count(),
        10
    );
}

fn loop_profile() -> Value {
    serde_json::from_str(include_str!("../examples/loop_wipe.json")).unwrap()
}

#[test]
fn external_entry_and_exit_do_not_depend_on_retraction_or_change_extrusion() {
    let opts =
        json!({"wall_loops":2,"wipe_before_external_loop":1,"wipe_on_loops":1,"gcode_comments":1});
    let reference = slice(false, json!({"wall_loops":2})).unwrap();
    let job = slice(false, opts).unwrap();
    let code = job.simulation_gcode();
    assert!(!code.contains(";WIPE_START"));
    assert_eq!(
        code.matches("; move inwards before retraction/seam")
            .count(),
        10
    );
    assert_eq!(code.matches("; move inwards before travel").count(), 10);
    assert!((job.distance(Role::SeamEntry) - 4.).abs() < 1e-6);
    assert!((job.distance(Role::SeamExit) - 0.4 * 3f64.sqrt()).abs() < 1e-6);
    for role in [Role::InnerWall, Role::OuterWall] {
        assert_eq!(job.distance(role), reference.distance(role));
    }
    for line in code.lines().filter(|l| l.contains("move inwards")) {
        assert!(!line.contains(" E"));
    }
    assert!(job.layers().iter().all(|l| l.retractions.is_empty()));
}

#[test]
fn seam_strokes_and_wipes_stay_on_material_for_both_windings() {
    for winding in ["ccw", "cw"] {
        let mut opts = loop_profile();
        opts["wall_direction"] = winding.into();
        opts["z_hop_types"] = "Spiral Lift".into();
        opts["reduce_crossing_wall"] = true.into();
        let job = slice(true, opts).unwrap();
        let mut last = None;
        for layer in job.layers() {
            for role in [Role::SeamEntry, Role::SeamExit] {
                assert_eq!(layer.moves.iter().filter(|m| m.role == role).count(), 2);
            }
            for m in &layer.moves {
                if let Some(p) = last {
                    assert_eq!(m.from, p);
                }
                last = Some(m.to);
                if matches!(m.role, Role::SeamEntry | Role::SeamExit | Role::Wipe) {
                    assert!(!m.extrude && m.width == 0.);
                    for t in 0..=20 {
                        let p: [f64; 2] = std::array::from_fn(|k| {
                            m.from[k] + (m.to[k] - m.from[k]) * f64::from(t) / 20.
                        });
                        let r = (p[0] - 14.).abs().max((p[1] - 14.).abs());
                        assert!((2.0..=4.0).contains(&r), "{winding} {m:?}");
                    }
                }
            }
        }
        let code = job.simulation_gcode();
        assert_eq!(
            code.matches(";WIPE_START").count(),
            code.matches(";WIPE_END").count()
        );
        assert_eq!(code.matches("; move inwards before travel").count(), 20);
        assert!(code.contains("; spiral lift Z"));
    }
}

#[test]
fn inward_distance_respects_print_order_width_and_disable_switch() {
    for (order, amount, expected) in [
        ("inner-outer", "25%", 0.1),
        ("inner-outer", "0.1", 0.1),
        ("inner-outer", "100%", 0.4),
        ("outer-inner", "100%", 0.2),
        ("inner-outer-inner", "0.6", 0.2),
    ] {
        let job = slice(
            false,
            json!({"wall_loops":3,"wall_sequence":order,
            "wipe":true,"wipe_distance":2,"wipe_inward":true,"wipe_inward_distance":amount,
            "retraction_minimum_travel":0.01,"retract_when_changing_layer":true}),
        )
        .unwrap();
        let moves: Vec<_> = job.layers().iter().flat_map(|l| &l.moves).collect();
        let events: Vec<_> = moves
            .windows(2)
            .filter(|m| m[0].role == Role::OuterWall && m[1].role == Role::Wipe)
            .collect();
        assert_eq!(events.len(), 10);
        for event in events {
            for coordinate in event[1].to {
                assert!(
                    (coordinate - (17.8 - expected)).abs() < 1e-5,
                    "{order} {amount} {event:?}"
                );
            }
        }
    }
    let mut profile = loop_profile();
    profile["wall_loops"] = 1.into();
    let single = slice(false, profile.clone()).unwrap();
    assert_eq!(
        single.distance(Role::SeamEntry) + single.distance(Role::SeamExit),
        0.
    );
    profile["wipe_inward"] = false.into();
    assert_eq!(
        single.simulation_gcode(),
        slice(false, profile.clone()).unwrap().simulation_gcode()
    );
    profile["wall_loops"] = 2.into();
    let regular = slice(false, profile.clone()).unwrap();
    profile["wipe_inward"] = true.into();
    profile["wipe_inward_distance"] = "0%".into();
    assert_eq!(
        regular.simulation_gcode(),
        slice(false, profile).unwrap().simulation_gcode()
    );
}

#[test]
fn invalid_inward_offsets_rejected_before_planning() {
    for d in ["101%", "-0.1", "NaN", "2.1", "inf"] {
        assert!(
            slice(false, json!({"wipe_inward_distance":d})).is_err(),
            "{d}"
        );
    }
}

#[test]
fn rounded_bore_seams_leave_the_corner_on_the_straight_wall() {
    for winding in ["ccw", "cw"] {
        let mut options = loop_profile();
        options["wall_direction"] = winding.into();
        let job = slice(true, options).unwrap();
        for layer in job.layers() {
            let inner = layer
                .moves
                .iter()
                .find(|m| {
                    m.seam
                        && m.role == Role::OuterWall
                        && (m.from[0] - 14.).abs().max((m.from[1] - 14.).abs()) < 3.
                })
                .unwrap();
            assert!((inner.from[0] - inner.to[0]).hypot(inner.from[1] - inner.to[1]) > 4.);
        }
    }
}

#[test]
fn arc_modes_emit_one_helical_move_per_spiral_lift() {
    for mode in ["enabled", "sparse_infill"] {
        let code = slice(
            true,
            json!({"retraction_length":1,"z_hop_types":"Spiral Lift","resolution":0.001,
                "gcode_comments":true,"retract_when_changing_layer":true, "enable_arc_fitting": mode}),
        ).unwrap().simulation_gcode();
        assert_eq!(code.matches("G17 ; XY plane for arc\nG3 Z").count(), 19);
        assert_eq!(code.matches(" P1 F").count(), 19);
        assert_eq!(code.matches("; spiral lift Z").count(), 19);
    }
}

#[test]
fn separate_rectangles_keep_short_travels_to_connected_rows() {
    let job = islands(json!({
        "retraction_length":0.8, "retract_when_changing_layer":false,
        "sparse_infill_density":"15%", "sparse_infill_pattern":"rectilinear",
        "slow_down_for_layer_cooling":true
    }));
    for layer in job.layers() {
        assert_eq!(layer.retractions.len(), 2);
        assert!(layer.moves.iter().any(|m| m.role == Role::Sparse));
    }
}

#[test]
fn arachne_single_wall_bore_follows_its_outline_in_both_directions() {
    for winding in ["ccw", "cw"] {
        for generator in ["arachne", "classic"] {
            let job = slice(
                true,
                json!({
                    "wall_generator":generator, "wall_loops":1, "wall_direction":winding,
                    "seam_gap":"0%"
                }),
            )
            .unwrap();
            for layer in job.layers() {
                let turns: Vec<_> = layer
                    .moves
                    .iter()
                    .filter(|m| m.seam)
                    .map(|m| {
                        let [x, y] = m.from;
                        (x - 14.) * (m.to[1] - y) > (y - 14.) * (m.to[0] - x)
                    })
                    .collect();
                let ccw = winding == "ccw";
                assert_eq!(turns, [ccw == (generator == "arachne"), ccw]);
            }
        }
    }
}

#[test]
fn frame_wipes_leave_from_the_actual_tip_and_never_cut_across_the_bore() {
    use geo::{Intersects, Line, Rect};
    let hole = Rect::new((12., 12.), (16., 16.));
    for (pattern, count) in [("rectilinear", 30), ("grid", 30), ("crosshatch", 34)] {
        let mut profile = json!({
            "sparse_infill_pattern":pattern, "sparse_infill_density":"20%",
            "retraction_length":0.8, "wipe":true, "wipe_distance":2,
            "reduce_crossing_wall":1, "retract_when_changing_layer":1,
            "reduce_infill_retraction":0, "resolution":0.001
        });
        let job = slice(true, profile.clone()).unwrap();
        profile["wipe"] = false.into();
        let plain = slice(true, profile).unwrap();
        assert_eq!(job.simulation_gcode().matches(";WIPE_START").count(), count);
        assert!((job.distance(Role::Wipe) - count as f64 * 2.).abs() < 1e-6);
        for (i, (a, b)) in job.layers().iter().zip(plain.layers()).enumerate() {
            let deposition = |m: &orca_rust_core::job::Move| {
                m.extrude.then_some((m.from, m.to, m.role, m.width))
            };
            assert!(
                a.moves
                    .iter()
                    .filter_map(deposition)
                    .eq(b.moves.iter().filter_map(deposition))
            );
            assert_eq!(a.retractions.len(), b.retractions.len());
            assert!(
                a.moves
                    .iter()
                    .skip(usize::from(i == 0))
                    .all(|m| !hole.intersects(&Line::new(m.from, m.to)))
            );
            assert!(a.moves.windows(2).all(|p| p[0].to == p[1].from));
            let departure = a
                .moves
                .windows(2)
                .find(|p| {
                    p[0].role == Role::Wipe
                        && p[1].role == Role::Travel
                        && p[0].to[0] > 16.19
                        && p[0].to[1] < 14.
                })
                .unwrap();
            // The first travel leg goes directly out to the inset
            // corridor, without unwinding the wipe to the old seam.
            assert!(departure[1].to[0] > 16.5);
            assert_eq!(departure[1].to[1], departure[0].to[1]);
        }
        if pattern == "crosshatch" {
            // The sparse infill moves around the rounded bore on the continued
            // half-pitch radius before the wall overlap is applied.
            let moves = &job.layers()[4].moves;
            for expected in [
                [16.503518, 11.932220],
                [16.375893, 11.624107],
                [16.067780, 11.496482],
            ] {
                assert!(moves.iter().any(|m| m.role == Role::Sparse
                    && (m.to[0] - expected[0]).hypot(m.to[1] - expected[1]) < 0.00001));
            }
        }
    }
}

#[test]
fn sparse_path_order_avoids_extra_retractions_on_the_frame() {
    // Layer by layer, including the final wipe, on the OrcaSlicer 2.5.4 CLI.
    for (pattern, density, counts) in [
        ("gyroid", "25%", [3, 3, 3, 4, 3, 3, 3, 3, 4, 4]),
        ("gyroid", "30%", [3, 3, 3, 3, 3, 3, 4, 4, 3, 4]),
        ("honeycomb", "20%", [2, 3, 2, 3, 3, 2, 3, 3, 2, 4]),
        ("crosshatch", "15%", [1, 3, 3, 4, 4, 4, 4, 4, 4, 5]),
        ("crosshatch", "18%", [3, 3, 4, 3, 3, 3, 3, 3, 3, 4]),
        ("crosshatch", "19%", [3, 3, 3, 3, 3, 3, 3, 3, 3, 5]),
        ("crosshatch", "25%", [1, 3, 3, 3, 3, 3, 3, 3, 2, 3]),
        ("crosshatch", "27%", [2, 2, 3, 3, 3, 3, 3, 2, 2, 4]),
        ("crosshatch", "30%", [2, 4, 2, 3, 3, 3, 3, 3, 3, 4]),
        ("cubic", "25%", [2, 3, 3, 3, 3, 4, 5, 2, 2, 4]),
        ("cubic", "27%", [2, 3, 3, 3, 4, 3, 2, 3, 4, 5]),
        ("cubic", "30%", [1, 3, 4, 4, 2, 3, 3, 3, 2, 4]),
    ] {
        let mut profile: Value =
            serde_json::from_str(include_str!("../examples/frame_wipe.json")).unwrap();
        profile["sparse_infill_pattern"] = pattern.into();
        profile["sparse_infill_density"] = density.into();
        let job = slice(true, profile).unwrap();
        let code = job.simulation_gcode();
        let wipes: Vec<_> = code
            .split(";LAYER:")
            .skip(1)
            .map(|layer| layer.matches(";WIPE_START").count())
            .collect();
        assert_eq!(wipes, counts, "{pattern} {density}");
        if pattern == "gyroid" && density == "25%" {
            // The first extrusion starts at the lower edge even though the
            // other tip is closer to the nozzle. This shortens both later gaps.
            let first = job.layers()[1]
                .moves
                .iter()
                .find(|m| m.role == Role::Sparse)
                .unwrap();
            assert!((first.from[0] - 15.07).abs() < 0.01);
            assert!((first.from[1] - 10.504).abs() < 0.001);
        }
    }
}

#[test]
fn crosshatch_keeps_the_return_and_folded_hooks_on_the_expected_sides() {
    // Relative coordinates on the 8 mm square frame from OrcaSlicer 2.5.4.
    // The straight layer has only two hits on the bore. On the folded
    // layers the other free tip is exactly halfway around the outside.
    for (density, layer, from, to) in [
        ("12%", 4, [-2.504, 0.], [-2.504, 2.048]),
        ("19%", 9, [3.532, 0.790], [3.532, 2.219]),
        ("25%", 8, [-2.266, -3.496], [-3.496, -3.496]),
        ("27%", 0, [1.803, 3.532], [3.231, 3.532]),
    ] {
        let mut profile: Value =
            serde_json::from_str(include_str!("../examples/frame_wipe.json")).unwrap();
        profile["sparse_infill_density"] = density.into();
        let job = slice(true, profile).unwrap();
        let near = |p: [f64; 2], q: [f64; 2]| (p[0] - 14. - q[0]).hypot(p[1] - 14. - q[1]) < 0.001;
        assert!(
            job.layers()[layer]
                .moves
                .iter()
                .any(|m| { m.role == Role::Sparse && near(m.from, from) && near(m.to, to) }),
            "density {density}, layer {layer}"
        );
    }
}

fn crosshatch_frame(span: f64, density: &str) -> Job {
    // Match the native f32 vertices in crosshatch_frame_benchmark.py.
    let frame = support::frame(2., 10. - span, 14. + span, Some((10., 14.)));
    let mut profile: Value =
        serde_json::from_str(include_str!("../examples/frame_wipe.json")).unwrap();
    profile["sparse_infill_density"] = density.into();
    slice_mesh(&frame, profile).unwrap()
}

#[test]
fn crosshatch_fold_avoids_a_long_return_around_two_corners() {
    // The short arcs at the hole and on the exterior have equal lengths.
    // The first layer should have two chains, with no full side retraced.
    for (span, density, expected) in [
        (1.7, "20%", 24.8633),
        (1.8, "19%", 26.0551),
        (1.9, "19%", 26.6551),
    ] {
        let job = crosshatch_frame(span, density);
        let mut chains = 0;
        let mut total = 0.;
        let mut last = None;
        for m in job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
        {
            if Some(m.from) != last {
                chains += 1;
            }
            last = Some(m.to);
            total += (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
        }
        assert_eq!(chains, 2, "{span} at {density}");
        assert!(
            (total - expected).abs() < 0.01,
            "{span} at {density}: {total}"
        );
    }
}

#[test]
fn centered_stl_rounding_preserves_the_reference_wipe_schedule() {
    // A scaled half-span ending in half a grid cell changes which way
    // the two antipodal hooks turn on the folded and straight layers.
    for (span, density, wipes) in [
        (1.9, "19%", [2, 4, 4, 4, 4, 4, 4, 4, 4, 5]),
        (1.9, "22%", [3, 4, 4, 4, 4, 4, 4, 4, 2, 5]),
        (2.8, "25%", [3, 4, 4, 4, 4, 4, 4, 4, 4, 5]),
    ] {
        let code = crosshatch_frame(span, density).simulation_gcode();
        let counts: Vec<_> = code
            .split(";LAYER:")
            .skip(1)
            .map(|s| s.matches(";WIPE_START").count())
            .collect();
        assert_eq!(counts, wipes, "{span} at {density}");
    }
    let job = crosshatch_frame(1.9, "10%");
    let first = job.layers()[4]
        .moves
        .iter()
        .find(|m| m.role == Role::Sparse)
        .unwrap();
    assert!((first.to[1] - first.from[1] - 1.4283).abs() < 0.001);
}

#[test]
fn crosshatch_straight_rows_join_only_when_the_bore_return_fits() {
    // At 27% the first full row clears the return along the top
    // of the opening. At 28% the row itself occupies that interval.
    for (density, expected) in [("27%", true), ("28%", false)] {
        let job = crosshatch_frame(2.8, density);
        let across_top = job.layers()[4].moves.iter().any(|m| {
            m.role == Role::Sparse
                && (m.from[1] - 24.504).abs() < 0.001
                && (m.to[1] - 24.504).abs() < 0.001
                && (m.from[0] - m.to[0]).abs() > 4.
        });
        assert_eq!(across_top, expected, "{density}");
    }
}
