use orca_rust_core::{
    belt::{Axis, Belt, Remap},
    job::{Job, Process, Settings},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
mod support;

const BASE: &str = include_str!("../examples/planning/belt.json");
fn prepare(profile: &str, pos: [f64; 2], height: f64) -> Result<Job, String> {
    let mut s = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: height,
        },
        position: pos,
        height: 0.2,
        width: 0.4,
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (motion, inactive) = Profile::from_json(profile)?.apply(&mut s, &mut p, &mut w)?;
    assert!(inactive.is_empty(), "{inactive:?}");
    Job::prepare_profile(&support::stock(2., false), s, p, w, motion)
}
fn coords(line: &str) -> [f64; 3] {
    ['X', 'Y', 'Z'].map(|axis| {
        line.split_whitespace()
            .find_map(|v| v.strip_prefix(axis))
            .unwrap()
            .parse()
            .unwrap()
    })
}
fn close(a: [f64; 3], b: [f64; 3]) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < 1e-6, "{a:?} {b:?}");
    }
}
#[test]
fn reverse_uses_source_axis_max_then_scales_and_shears() {
    let mut belt = Belt {
        enabled: true,
        axis: Axis::Y,
        angle: 90.,
        decouple: true,
        tilt: -30.,
        remap: ["rev_z", "neg_x", "pos_y"].map(|v| Remap::parse(v).unwrap()),
        ..Belt::default()
    };
    let p = [3., 4., 5.];
    let max = [100., 150., 200.];
    let frame = belt.frame(max);
    close(frame.to_world(p), [-5., 4., 3.]);
    close(frame.to_machine(p), [394., 5., 4. + 197. * 3f64.sqrt()]);
    belt.axis = Axis::Z;
    close(belt.frame(max).to_machine(p), [195., -4., -3.]);
    belt.enabled = false;
    close(belt.frame(max).to_machine(p), p);
}
#[test]
fn only_enabled_belts_change_the_simulation() {
    let disabled = BASE.replace(r#""belt_printer": "1""#, r#""belt_printer": "0""#);
    let at = [10.; 2];
    let flat = prepare("{}", at, 100.).unwrap();
    assert_eq!(
        prepare(&disabled, at, 100.).unwrap().simulation_gcode(),
        flat.simulation_gcode()
    );
    let identity = prepare(
        r#"{"belt_printer":true,"belt_slice_rotation":"none"}"#,
        at,
        100.,
    )
    .unwrap();
    assert_eq!(identity.usage(), flat.usage());
    assert_eq!(identity.layers().len(), 10);
}
#[test]
fn open_y_does_not_remove_width_height_or_exclusion_checks() {
    for y in [-50., 110.] {
        assert!(prepare(BASE, [1., y], 2.).is_ok());
        let finite = BASE.replace(
            r#""belt_printer_infinite_y": "1""#,
            r#""belt_printer_infinite_y": "0""#,
        );
        assert!(prepare(&finite, [1., y], 2.).is_err());
    }
    assert!(prepare(BASE, [-1., 20.], 100.).is_err());
    assert!(prepare(BASE, [1., 20.], 1.9).is_err());
    let excluded = BASE.replacen(
        '{',
        r#"{"bed_exclude_area":["11x11","12x11","12x12","11x12"],"#,
        1,
    );
    assert!(
        prepare(&excluded, [10.; 2], 100.)
            .unwrap_err()
            .contains("esclusa")
    );
}
#[test]
fn placed_mesh_keeps_layer_pitch_and_signed_translation() {
    let a = prepare(BASE, [10., 20.], 100.).unwrap();
    let b = prepare(BASE, [17., 13.], 100.).unwrap();
    assert_eq!(a.layers().len(), 34);
    assert!((a.layers()[0].z - (1.8 - 2f64.sqrt())).abs() < 1e-6);
    let code = a.simulation_gcode();
    assert!(code.contains("; belt_slice_rotation_angle = 45.0"));
    let moves = |s: &str| {
        s.lines()
            .filter(|l| l.starts_with("G1 X"))
            .map(coords)
            .collect::<Vec<_>>()
    };
    let path = moves(&code);
    let shifted = moves(&b.simulation_gcode());
    assert_eq!(path.len(), shifted.len());
    for ([x, y, z], q) in path.into_iter().zip(shifted) {
        close([x - 7., y, z - 7.], q);
    }
    for (layer, block) in a.layers().iter().zip(code.split(";LAYER:").skip(1)) {
        for [x, y, z] in moves(block) {
            assert!((82.0..=90.0).contains(&x));
            assert!((-0.01..=3.0).contains(&y));
            assert!((z - 20. - layer.z * 2f64.sqrt()).abs() < 1e-6);
        }
    }
}
#[test]
fn scripts_stay_in_machine_space_and_lifts_emit_xyz() {
    let profile=BASE.replacen('{',r#"{"machine_start_gcode":"M117 G1 X77 Y33 F500","enable_arc_fitting":1,"retraction_length":0.8,"retract_when_changing_layer":1,"z_hop":0.3,"z_hop_types":"Spiral Lift","gcode_comments":1,"wipe":1,"wipe_distance":0.5,"#,1);
    let code = prepare(&profile, [10.; 2], 100.)
        .unwrap()
        .simulation_gcode();
    assert!(code.contains("M117 G1 X77 Y33 F500\n"));
    assert!(code.contains("normal lift Z"));
    assert!(code.contains(";WIPE_START"));
    for line in code.lines().skip_while(|l| !l.starts_with(";LAYER:")) {
        assert!(!line.starts_with("G2 ") && !line.starts_with("G3 "));
        if line.starts_with("G1 X") || line.starts_with("G1 Z") {
            coords(line);
        }
    }
}
#[test]
fn invalid_axes_tilts_and_flags_are_rejected() {
    for profile in [
        r#"{"belt_printer":"maybe"}"#,
        r#"{"belt_slice_rotation":"xy"}"#,
        r#"{"gcode_remap_y":"rev_yz"}"#,
        r#"{"belt_slice_rotation_angle":-181}"#,
        r#"{"belt_frame_tilt_angle":90}"#,
    ] {
        assert!(prepare(profile, [10.; 2], 100.).is_err(), "{profile}");
    }
}

#[test]
fn ideaformer_long_bed_only_expands_y_for_belt_profiles() {
    let profile = BASE.replacen(
        '{',
        r#"{"printable_area":["0x0","250x0","250x2000","0x2000"],"#,
        1,
    );
    let at = [10., 1700.];
    let code = prepare(&profile, at, 250.).unwrap().simulation_gcode();
    let [x, _, z] = coords(code.lines().find(|line| line.starts_with("G1 X")).unwrap());
    assert!((232.0..=240.0).contains(&x) && z > 1700.);
    let flat = profile.replace(r#""belt_printer": "1""#, r#""belt_printer": "0""#);
    assert!(prepare(&flat, [10.; 2], 250.).is_err());
    assert!(prepare(&profile.replace("250x", "1500x"), at, 250.).is_err());
}

fn with_floor(overrides: serde_json::Value) -> Result<Job, String> {
    let mut profile: serde_json::Value =
        serde_json::from_str(include_str!("../examples/planning/belt-floor.json")).unwrap();
    profile
        .as_object_mut()
        .unwrap()
        .extend(overrides.as_object().unwrap().clone());
    prepare(&profile.to_string(), [45.; 2], 100.)
}

#[test]
fn strips_extend_downhill_and_share_the_objects_grid() {
    use orca_rust_core::job::Role;
    use serde_json::json;
    for (axis, angle) in [("x", 45), ("y", 45), ("x", -45), ("y", -45)] {
        let full =
            with_floor(json!({"belt_slice_rotation":axis,"belt_slice_rotation_angle":angle}))
                .unwrap();
        assert_eq!(full.layers().len(), 41);
        assert!(full.layers()[0].z > 0.);
        for layer in &full.layers()[..7] {
            let m = layer.moves.iter().find(|m| m.extrude).unwrap();
            assert_eq!(m.role, Role::Brim);
            let u = usize::from(axis == "x");
            assert_eq!(m.from[u], m.to[u]);
            assert!((m.width - 0.347223).abs() < 1e-6);
            assert!((layer.thickness + f64::from(m.extra_height) - 0.3).abs() < 1e-6);
        }
        assert!((full.distance(Role::Brim) - 126.).abs() < 1e-4);
    }
    let first = with_floor(json!({"brim_type":"leading_edge_only"})).unwrap();
    assert!((first.distance(Role::Brim) - 72.).abs() < 1e-4);
    let front = with_floor(json!({"extra_brim_width":0})).unwrap();
    assert!((front.distance(Role::Brim) - 56.).abs() < 1e-4);
}

#[test]
fn belt_brim_flow_scales_independently_of_walls() {
    use orca_rust_core::job::Role;
    use serde_json::json;
    let bare = with_floor(json!({"brim_type":"no_brim"})).unwrap();
    let half = with_floor(json!({"brim_flow_ratio":0.5})).unwrap();
    let full = with_floor(json!({})).unwrap();
    assert_eq!(bare.distance(Role::Brim), 0.);
    assert_eq!(full.distance(Role::Brim), half.distance(Role::Brim));
    let expected = (full.usage().length + bare.usage().length) / 2.;
    assert!((expected - half.usage().length).abs() < 1e-5);
    for overrides in [
        json!({"brim_type":"inner_only"}),
        json!({"belt_purge_tower_object":1}),
        json!({"belt_slice_rotation":"none"}),
    ] {
        assert_eq!(with_floor(overrides).unwrap().distance(Role::Brim), 0.);
    }
    assert!(with_floor(json!({"spiral_mode":1})).is_err());
}

#[test]
fn support_offset_clips_bodies_and_contacts_without_shifting_the_part() {
    use orca_rust_core::job::Role;
    use serde_json::json;
    let build = |offset| {
        with_floor(json!({"brim_type":"no_brim","wall_loops":1,
        "enable_support":1,"support_type":"normal(auto)","support_style":"snug","support_threshold_angle":55,
        "belt_support_floor_offset":offset})).unwrap()
    };
    let (low, center, high) = (build(-10), build(0), build(20));
    for role in [Role::Support, Role::SupportInterface] {
        assert!(low.distance(role) > center.distance(role));
        assert!(center.distance(role) > 0.);
        assert_eq!(high.distance(role), 0.);
    }
    assert_eq!(low.layers().len(), high.layers().len());
    assert_eq!(low.layers()[0].z, high.layers()[0].z);
    assert_eq!(
        with_floor(json!({})).unwrap().simulation_gcode(),
        with_floor(json!({"belt_support_floor_offset":-500}))
            .unwrap()
            .simulation_gcode()
    );
}

fn materials() -> serde_json::Value {
    serde_json::from_str(include_str!("../examples/planning/belt-purge.json")).unwrap()
}

#[test]
fn purge_prism_uses_the_physical_schedule_and_conserves_volume() {
    use serde_json::json;
    let job = with_floor(json!({})).unwrap();
    let code = job.simulation_gcode();
    let plan = job.material_plan(&materials()).unwrap();
    let prism = &plan["belt_purge_tower"];
    assert_eq!(prism["islands"], 2);
    assert_eq!(prism["island_width_mm"], 17.);
    assert_eq!(prism["worst_change_mm3"], 45.);
    assert!((prism["height_mm"].as_f64().unwrap() - 17.616501123).abs() < 1e-6);
    let stop = prism["last_change_layer"].as_u64().unwrap() as usize;
    let mut consumed = 0.;
    for (i, layer) in plan["layers"].as_array().unwrap().iter().enumerate() {
        let used = layer["prism_used_mm3"].as_f64().unwrap();
        let capacity = layer["prism_capacity_mm3"].as_f64().unwrap();
        assert!(used >= 0. && used <= capacity + 1e-9);
        if i > stop {
            assert_eq!(capacity, 0.);
        }
        consumed += used;
    }
    assert!(consumed > 0.);
    assert!((plan["tower_mm3"].as_f64().unwrap() - consumed).abs() < 1e-6);
    assert!(
        (plan["requested_mm3"].as_f64().unwrap()
            - consumed
            - plan["credited_mm3"].as_f64().unwrap()
            - plan["external_mm3"].as_f64().unwrap())
        .abs()
            < 1e-6
    );
    assert_eq!(code, job.simulation_gcode());
}

#[test]
fn purge_prism_respects_the_enable_flag_and_reports_overlaps() {
    use serde_json::json;
    for opts in [
        json!({"belt_printer":0}),
        json!({"enable_belt_purge_tower":0}),
        json!({"belt_purge_tower_object":1}),
    ] {
        assert!(
            with_floor(opts)
                .unwrap()
                .material_plan(&materials())
                .unwrap()
                .get("belt_purge_tower")
                .is_none()
        );
    }
    let disabled = with_floor(json!({}))
        .unwrap()
        .material_plan(&json!({"filament_map":[1,1]}))
        .unwrap();
    assert!(disabled.get("belt_purge_tower").is_none());
    let blocked = with_floor(json!({"belt_purge_tower_width":60}))
        .unwrap()
        .material_plan(&materials())
        .unwrap();
    assert_eq!(
        blocked["belt_purge_tower"]["conflicts"],
        json!(["model_bounds"])
    );
    assert_eq!(blocked["tower_mm3"], 0.);
    assert_eq!(blocked["belt_purge_tower"]["insufficient_capacity"], true);
    let mut fixed = materials();
    fixed["purge_in_prime_tower"] = json!(0);
    fixed["prime_volume"] = json!(20);
    let narrow = with_floor(json!({"belt_purge_tower_width":1}))
        .unwrap()
        .material_plan(&fixed)
        .unwrap();
    assert_eq!(narrow["belt_purge_tower"]["width_mm"], 3.);
    assert_eq!(narrow["belt_purge_tower"]["worst_change_mm3"], 20.);
    assert_eq!(narrow["belt_purge_tower"]["height_limited"], true);
    assert!(narrow["external_mm3"].as_f64().unwrap() > 0.);
}

#[test]
fn belt_floor_limits_are_validated_even_when_dormant() {
    use serde_json::json;
    for opts in [
        json!({"extra_brim_width":100.1}),
        json!({"leading_brim_length":-1}),
        json!({"belt_support_floor_offset":-501}),
        json!({"belt_purge_tower_width":0.9}),
        json!({"enable_belt_purge_tower":"yes"}),
        json!({"belt_purge_tower_object":2}),
    ] {
        assert!(
            prepare(&opts.to_string(), [10.; 2], 100.).is_err(),
            "{opts}"
        );
    }
}
