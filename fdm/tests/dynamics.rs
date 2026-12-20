mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    profile::{Motion, Profile},
    slice::Volume,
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
    height: 0.2,
    width: 0.4,
};

fn apply(options: Value) -> Result<(Process, WallSettings, Motion), String> {
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let profile = Profile::from_json(&options.to_string())?;
    let (m, inactive) = profile.apply(&mut s, &mut p, &mut w)?;
    assert!(inactive.is_empty());
    Ok((p, w, m))
}

fn export(changes: Value) -> String {
    let mut profile: Value =
        serde_json::from_str(include_str!("../examples/dynamics.json")).unwrap();
    profile
        .as_object_mut()
        .unwrap()
        .extend(changes.as_object().unwrap().clone());
    let (p, w, m) = apply(profile).unwrap();
    Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m)
        .unwrap()
        .simulation_gcode()
}

#[test]
fn commands_are_optional_and_leave_paths_and_filament_unchanged() {
    let mesh = support::stock(2., true);
    let slice = |options| {
        let (p, w, m) = apply(options).unwrap();
        Job::prepare_profile(&mesh, SETTINGS, p, w, m)
            .unwrap()
            .simulation_gcode()
    };
    let plain = slice(json!({}));
    assert!(!plain.contains("M20"));
    assert_eq!(slice(json!({"outer_wall_acceleration":["nil"]})), plain);
    let code = slice(json!({"gcode_flavor":"marlin2","default_jerk":5}));
    assert!(code.contains("M204 P300"));
    assert_eq!(
        code.lines()
            .filter(|l| !l.starts_with("M20"))
            .collect::<Vec<_>>(),
        plain.lines().collect::<Vec<_>>()
    );
}

#[test]
fn marlin2_switches_print_and_travel_independently() {
    let g = export(json!({}));
    for part in [
        "M204 P1450 R1600 T2750\nM205 X10.00 Y9.00 Z0.20 E2.50\nM205 J0.010",
        ";LAYER:0\nM204 P310\nM205 X3 Y3\nM205 J0.008\nM204 T1600\nM205 X5.5 Y5.5",
        ";LAYER:1\nM204 P1200\nM205 X6 Y6\nM204 T2750\nM205 X10 Y9",
        "M204 P1350\nM205 X7 Y7\n;TYPE:Inner wall",
        "M204 T760\nM205 X4 Y4",
        "M204 P760\n;TYPE:Outer wall",
        "M204 P620\nM205 X3.5 Y3.5\n;TYPE:Top surface",
        "M204 P1450\nM205 X8 Y8\n;TYPE:Sparse infill",
        "M204 P1080\nM205 X8 Y8\n;TYPE:Internal solid infill",
        "M204 P570\nM205 X8 Y8\n;TYPE:Internal Bridge",
    ] {
        assert!(g.contains(part), "{part}");
    }
    assert_eq!(g.matches("M204 P620\n").count(), 1);
    let long = export(json!({"retraction_minimum_travel":0}));
    assert!(!long.contains("M204 T760"));
    assert_eq!(long.matches("M204 T2750").count(), 1);
}

#[test]
fn machine_arrays_select_normal_and_preserve_silent_limits() {
    let options = json!({"machine_max_speed_x":["400",200],"machine_max_acceleration_e":[3600,2400],
        "machine_max_acceleration_extruding":[850,400],"machine_max_jerk_y":[5,4]});
    let profile = Profile::from_json(&options.to_string()).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&profile.json()).unwrap(),
        options
    );
    let code = export(options);
    assert!(code.contains("M201 X1000 Y1000 Z500 E3600\nM203 X400"));
    assert!(code.contains("M204 P850\nM205 X7 Y5"));
    let capped = export(
        json!({"emit_machine_limits_to_gcode":0,"machine_max_jerk_x":4,"machine_max_jerk_y":3}),
    );
    assert!(!capped.contains("M201 "));
    assert!(capped.contains("M204 P1350\nM205 X4 Y3"));
}

#[test]
fn klipper_combines_changes_and_applies_tightest_positive_limit() {
    let g = export(
        json!({"gcode_flavor":"klipper","machine_max_acceleration_x":750,
        "machine_max_acceleration_y":650,"accel_to_decel_factor":"60%"}),
    );
    assert!(g.contains("SET_VELOCITY_LIMIT ACCEL=650 ACCEL_TO_DECEL=390 MINIMUM_CRUISE_RATIO=0.4 SQUARE_CORNER_VELOCITY=5.5"));
    assert!(g.contains("SET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY=9\n"));
    assert!(!g.contains("M20") && !g.contains("ACCEL=1350"));
    let g =
        export(json!({"gcode_flavor":"klipper","accel_to_decel_enable":false,"default_jerk":0}));
    assert!(g.contains("SET_VELOCITY_LIMIT ACCEL=1000\n"));
    assert!(!g.contains("SQUARE_CORNER") && !g.contains("MINIMUM_CRUISE"));
}

#[test]
fn firmware_specific_units_shaping_and_disabled_controls() {
    let mut opts = json!({"input_shaping_emit":1,"input_shaping_type":"MZV","input_shaping_freq_x":53.2,"input_shaping_freq_y":36.3});
    assert!(export(opts.clone()).contains("M593 X F53.20 D0.100\nM593 Y F36.30 D0.100"));
    opts["gcode_flavor"] = json!("reprapfirmware");
    let g = export(opts.clone());
    assert!(g.contains("M203 X30000 Y30000 Z720 E7200\nM204 P1450 T2750\nM566 X600.00 Y540.00 Z12.00 E150.00\nM593 P\"MZV\" F53.20 S0.100"));
    opts["input_shaping_type"] = json!("Disable");
    assert!(export(opts.clone()).contains("M593 F0.00 S0.000"));
    opts["gcode_flavor"] = json!("marlin");
    let g = export(opts);
    assert!(g.contains("M204 S3200") && !g.contains("M593"));
    let g = export(json!({"gcode_flavor":"repetier"}));
    assert!(g.contains("M201 X310 Y310\nM207 X3\nM202 X1600 Y1600\nM207 X5.5"));
    let g = export(
        json!({"default_acceleration":0,"default_jerk":0,"default_junction_deviation":0,"emit_machine_limits_to_gcode":0}),
    );
    assert!(!g.contains("M20"));
}

#[test]
fn invalid_limits_and_shaper_names_are_rejected() {
    for value in [
        json!({"gcode_flavor":"unknown"}),
        json!({"input_shaping_type":"MZV\nM112"}),
        json!({"machine_max_speed_y":[1,2,3]}),
        json!({"machine_max_jerk_e":[2,-1]}),
        json!({"machine_max_junction_deviation":0.31}),
        json!({"input_shaping_freq_x":1001}),
        json!({"input_shaping_damp_x":1.1}),
        json!({"accel_to_decel_factor":"0%"}),
        json!({"bridge_acceleration":"-1%"}),
        json!({"default_acceleration":"NaN"}),
        json!({"outer_wall_jerk":[3,4]}),
        json!({"initial_layer_travel_jerk":"inf%"}),
    ] {
        assert!(apply(value.clone()).is_err(), "{value}");
    }
    let (p, w, mut m) = apply(json!({"input_shaping_emit":1})).unwrap();
    m.dynamics.shaping.kind = "bad";
    assert!(Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m).is_err());
}

#[test]
fn layer_load_uses_deposited_mass_and_the_lower_of_both_axis_limits() {
    let (p, w, m) = apply(json!({
        "machine_max_acceleration_y": [3200, "1800"],
        "machine_bed_mass_Y": 800,
        "machine_max_force_Y": 1.2,
        "filament_density": [1.24],
        "before_layer_change_gcode": "M117 Layer {layer_num+1}/{total_layer_count} [layer_z] {max_layer_z}",
        "layer_change_gcode": "; LOAD [layer_num] [curr_accumulated_mass] [previous_layer_mass] [curr_layer_mass]\nM201 Y{round(curr_y_acceleration_limit)}",
        "z_offset":0.25, "use_relative_e_distances":false
    })).unwrap();
    let job = Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m).unwrap();
    let code = job.simulation_gcode();
    assert!(code.contains("M201 X1000 Y3200"));
    assert!(code.contains("M117 Layer 1/10 0.2 0.2\n; LOAD 0 0 0 0\nM201 Y1800\n"));
    assert!(code.contains("M117 Layer 10/10 2 2"));
    assert_eq!(code.matches("M201 Y1500\n").count(), 9);
    assert_eq!(job.layer_load(0).unwrap().acceleration_y, 1800.);
    let mut previous = 0.;
    for i in 1..10 {
        let load = job.layer_load(i).unwrap();
        assert!(load.previous_g > 0.);
        assert!((load.previous_g + previous - load.accumulated_g).abs() < 1e-10);
        assert_eq!(load.acceleration_y, 1.2e6 / (800. + load.accumulated_g));
        previous = load.accumulated_g;
    }
    assert!(job.usage().mass_g > previous);
    assert!(job.layer_load(10).is_none());
    assert_eq!(job.simulation_gcode(), code);
}

#[test]
fn mass_limit_includes_last_layer_and_adhesion_but_excludes_retractions() {
    let mesh = support::stock(2., false);
    let slice = |max: f64, brim: f64, retract: f64| {
        let (p, w, m) = apply(json!({
            "machine_max_printed_mass":max, "filament_density":1.24,
            "brim_type":"outer_only", "brim_width":brim,
            "retraction_length":retract, "retract_when_changing_layer":true,
            "use_relative_e_distances":false
        }))
        .unwrap();
        Job::prepare_profile(&mesh, SETTINGS, p, w, m)
    };
    let mass = slice(0., 0., 0.).unwrap().usage().mass_g;
    let ok = slice(mass, 0., 0.8).unwrap();
    assert_eq!(ok.usage().mass_g, mass);
    assert!(!ok.simulation_gcode().contains("M201"));
    let last = ok.layer_load(9).unwrap().accumulated_g;
    for result in [slice((mass + last) * 0.5, 0., 0.), slice(mass, 3., 0.)] {
        assert!(result.unwrap_err().contains("machine_max_printed_mass"));
    }
}

#[test]
fn mass_placeholders_observe_flow_even_with_missing_or_inactive_limits() {
    for (force, bed, density) in [(0., 1., 1.24), (1., 0., 1.24), (1., 10000., 0.)] {
        let (p,w,m) = apply(json!({
            "machine_max_force_Y":force, "machine_bed_mass_Y":bed,
            "filament_density":density, "machine_max_printed_mass":20.,
            "layer_change_gcode":"; TEST [curr_y_acceleration_limit] {current_filament_id} [current_nozzle_id] [most_used_physical_extruder_id]"
        })).unwrap();
        let job = Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m).unwrap();
        assert_eq!(
            job.simulation_gcode()
                .matches("; TEST 1000 0 0 0\n")
                .count(),
            10
        );
        assert_eq!(job.warning().is_some(), density == 0.);
        assert_eq!(job.layer_load(9).unwrap().accumulated_g > 0., density > 0.);
    }
    for key in [
        "machine_max_force_Y",
        "machine_bed_mass_Y",
        "machine_max_printed_mass",
    ] {
        for value in [json!(-1), json!("NaN"), json!("inf"), json!([1, 2])] {
            assert!(apply(json!({(key):value})).is_err());
        }
    }
}

#[test]
fn unsupported_layer_blocks_stay_inactive_as_a_whole() {
    for script in [
        "M117 ok\nG1 X12",
        "M117 bad\rG28",
        "; {if x}bad{endif}",
        "M201 Y[unknown]",
        "M117 {layer_num",
        &format!(";{}", "x".repeat(4096)),
    ] {
        let profile = Profile::from_json(
            &json!({"before_layer_change_gcode":"; [curr_layer_mass]","layer_change_gcode":script})
                .to_string(),
        )
        .unwrap();
        let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
        let (m, inactive) = profile.apply(&mut s, &mut p, &mut w).unwrap();
        assert_eq!(
            inactive,
            ["before_layer_change_gcode", "layer_change_gcode"]
        );
        let code = Job::prepare_profile(&support::stock(2., false), s, p, w, m)
            .unwrap()
            .simulation_gcode();
        assert!(!code.contains("M117"));
        assert!(!code.contains("G28"));
        assert_eq!(
            serde_json::from_str::<Value>(&profile.json()).unwrap()["layer_change_gcode"],
            script
        );
    }
}

#[test]
fn explicit_relative_reset_replaces_the_default_reset() {
    let script = "G92 E0\nM118 {layer_num+1}";
    assert!(apply(json!({"use_relative_e_distances":false,"layer_change_gcode":script})).is_err());
    let code = export(
        json!({"layer_change_gcode":script,"high_precision_gcode":true,"use_relative_e_distances":true}),
    );
    assert_eq!(code.matches("G92 E0").count(), 10);
    assert_eq!(code.matches("G92 E0\nM118 ").count(), 10);
}

#[test]
fn preset_tables_can_follow_height_and_accumulated_material() {
    let (p,w,m) = apply(json!({
        "filament_density":1.24,
        "before_layer_change_gcode": "M201 X{interpolate_table(layer_z, (0,4000), (1,2000), (2,1000))} Y{interpolate_table(extruded_weight_total, (0,3000), (1,1000))}\n; USED [extruded_weight_total] [extruded_volume_total]",
        "layer_change_gcode":"M73 L{layer_num+1}\nM991 S0 P{layer_num} ;notify layer change\nSET_PRINT_STATS_INFO CURRENT_LAYER={layer_num + 1}\nM201 N1 Y[curr_y_acceleration_limit]"
    })).unwrap();
    let job = Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m).unwrap();
    let code = job.simulation_gcode();
    assert!(code.contains("M201 X3600 Y3000\n; USED 0 0\nM73 L1\nM991 S0 P0 ;notify layer change\nSET_PRINT_STATS_INFO CURRENT_LAYER=1\nM201 N1 Y1000"));
    assert!(code.contains("M201 X2000 Y"));
    assert!(code.contains("M201 X1000 Y"));
    let rows: Vec<_> = code
        .lines()
        .filter_map(|line| line.strip_prefix("M201 X"))
        .collect();
    assert_eq!(rows.len(), 10);
    for (i, row) in rows.iter().enumerate() {
        let y: f64 = row.split_once(" Y").unwrap().1.parse().unwrap();
        let load = job.layer_load(i).unwrap();
        assert!((y - (3000. - 2000. * load.accumulated_g)).abs() <= 0.005);
        assert!((load.volume_mm3 * 1.24 / 1000. - load.accumulated_g).abs() < 1e-10);
    }
}

#[test]
fn interpolation_rejects_extrapolation_before_export() {
    let (p, w, m) = apply(json!({
        "before_layer_change_gcode":"; {interpolate_table(layer_z, (0,1), (1,0))}"
    }))
    .unwrap();
    let err = Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m).unwrap_err();
    assert!(err.contains("interpolate_table"));
}

fn with_hook(cfg: Value) -> Result<Job, String> {
    let (p, w, m) = apply(cfg)?;
    Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m)
}

#[test]
fn auxiliary_ramp_uses_one_based_boundary_layers_and_fractional_pwm() {
    let profile = serde_json::from_str(include_str!("../examples/auxiliary.json")).unwrap();
    let job = with_hook(profile).unwrap();
    assert!(job.layer_load(0).is_none());
    let code = job.simulation_gcode();
    assert_eq!(
        code.lines()
            .filter_map(|line| line.strip_prefix("M106 P2 S"))
            .collect::<Vec<_>>(),
        [
            "31.875", "31.875", "71.7188", "111.562", "151.406", "191.25", "191.25", "191.25",
            "191.25", "191.25"
        ]
    );
    assert_eq!(job.simulation_gcode(), code);
}

#[test]
fn script_inputs_are_validated_without_enabling_automatic_cooling_or_heating() {
    let cfg = json!({
        "temperature_vitrification":[-8], "chamber_minimal_temperature":["1500"],
        "filament_vendor":["Bambu Lab"], "first_x_layer_fan_speed":["37.5"],
        "close_additional_fan_first_x_layers":[0], "additional_fan_full_speed_layer":1000
    });
    let baseline = with_hook(json!({})).unwrap().simulation_gcode();
    assert_eq!(with_hook(cfg).unwrap().simulation_gcode(), baseline);
    for invalid in [
        json!({"temperature_vitrification":1.5}),
        json!({"chamber_minimal_temperature":1501}),
        json!({"filament_vendor":"test\nG28"}),
        json!({"filament_vendor":["a","b"]}),
        json!({"filament_vendor":1}),
        json!({"first_x_layer_fan_speed":100.1}),
        json!({"first_x_layer_fan_speed":"NaN"}),
        json!({"additional_fan_full_speed_layer":-1}),
        json!({"close_additional_fan_first_x_layers":1001}),
    ] {
        assert!(apply(invalid.clone()).is_err(), "{invalid}");
    }
}

#[test]
fn layer_fan_condition_selects_vendor_nozzle_and_glass_transition() {
    let script = "{if min_vitrification_temperature > 50}\n{if !is_all_bbl_filament}\nM106 P3 S0\n{elsif nozzle_diameter_at_nozzle_id[current_nozzle_id] == 0.4}\nM106 P10 S{additional_cooling_fan_speed[current_filament_id]*255/100.0}\n{else}\nM106 P2 S1\n{endif}\n{endif}";
    for (vendor, temp, expected) in [
        ("Bambu Lab", 51, Some("M106 P10 S76.5")),
        ("bambu lab", 51, Some("M106 P3 S0")),
        ("Bambu Lab", 50, None),
    ] {
        let job=with_hook(json!({"filament_vendor":[vendor], "temperature_vitrification":temp, "additional_cooling_fan_speed":30, "layer_change_gcode":script})).unwrap();
        let code = job.simulation_gcode();
        assert_eq!(
            code.lines()
                .filter(|l| l.starts_with("M106 P"))
                .collect::<Vec<_>>(),
            expected.map_or(vec![], |s| vec![s; 10])
        );
    }
}

#[test]
fn layer_preflight_checks_only_active_arms_and_short_circuits() {
    let code=with_hook(json!({
        "before_layer_change_gcode":"{if layer_num == 0 || 1/layer_num > 0}\n; {interpolate_table(layer_z,(0,1),(0.4,0))}\n{elsif false && 1/0 > 0}\n; {1/0}\n{endif}",
        "layer_change_gcode":"{if layer_num % 2 == 0}\nM106 P2 S{min(2+3*4,15)}\n{elsif 10/layer_num >= 1}\nM106 P3 S{round(5.5) + 10/3}\n{else}\nM106 P2 S{999}\n{endif}"
    })).unwrap().simulation_gcode();
    assert_eq!(code.matches("M106 P2 S14\n").count(), 5);
    assert_eq!(code.matches("M106 P3 S9\n").count(), 5);
    for expression in ["256", "-1", "true", "2147483647+1", "1/0", "1.0/0.0", "1%0"] {
        let command = format!("{{if layer_num == 7}}\nM106 P2 S{{{expression}}}\n{{endif}}");
        let err = with_hook(json!({"layer_change_gcode":command})).unwrap_err();
        assert!(err.contains("layer_change_gcode, strato 8"), "{err}");
    }
}

#[test]
fn invalid_nested_scripts_are_preserved_and_never_partially_emitted() {
    for s in [
        "{else}",
        "{if true}",
        "{endif}",
        "{if 1 < 2}\n{else}\n{elsif true}\n{endif}",
        "{if false}\nG28\n{endif}",
        "{if true}\nG92 E0\n{endif}",
        "M106 P2 S1 G1 X9",
        "M106 P2 S{first_x_layer_fan_speed[1]}",
        "M106 P4 S120",
        "M106 P2 S{unknown}",
        &format!("{}{}", "{if true}\n".repeat(17), "{endif}\n".repeat(17)),
        &format!("; {{{}true}}", "!".repeat(200)),
    ] {
        let text = format!("M117 FAN\n{s}");
        let profile = Profile::from_json(&json!({"layer_change_gcode":text}).to_string()).unwrap();
        let (mut settings, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
        let (m, inactive) = profile.apply(&mut settings, &mut p, &mut w).unwrap();
        assert_eq!(inactive, ["layer_change_gcode"], "{s}");
        assert_eq!(
            serde_json::from_str::<Value>(&profile.json()).unwrap()["layer_change_gcode"],
            text
        );
        let job = Job::prepare_profile(&support::stock(2., false), settings, p, w, m).unwrap();
        assert!(!job.simulation_gcode().contains("M117 FAN"));
    }
}

#[test]
fn compact_resets_replace_the_default_and_require_uppercase() {
    for command in ["G92E0", "G92 E0.", "G92 E.0", "G92\tE0.000"] {
        let script = format!("{command} ;reset");
        let text = export(
            json!({"before_layer_change_gcode":script,"high_precision_gcode":true,"use_relative_e_distances":true}),
        );
        assert_eq!(text.matches("G92").count(), 10);
        assert_eq!(text.matches(&script).count(), 10);
        assert!(
            apply(json!({"before_layer_change_gcode":script,"use_relative_e_distances":false}))
                .is_err()
        );
    }
    for command in ["g92E0", "G92 e0.0", "g92 e.00"] {
        assert!(
            apply(json!({"layer_change_gcode":command,"use_relative_e_distances":true})).is_err()
        );
    }
}
