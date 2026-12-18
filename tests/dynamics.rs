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
