mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    profile::{Motion, Profile},
    slice::Volume,
    temperature::{Plate, Targets},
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

fn apply(values: Value) -> Result<Motion, String> {
    let mut settings = SETTINGS;
    let (motion, ignored) = Profile::from_json(&values.to_string())?.apply(
        &mut settings,
        &mut Process::default(),
        &mut WallSettings::default(),
    )?;
    assert!(ignored.is_empty());
    Ok(motion)
}

fn export(values: Value, height: f64) -> String {
    Job::prepare_profile(
        &support::stock(height, false),
        SETTINGS,
        Process::default(),
        WallSettings::default(),
        apply(values).unwrap(),
    )
    .unwrap()
    .simulation_gcode()
}

fn thermal(code: &str) -> Vec<&str> {
    code.lines()
        .map(|line| line.split(';').next().unwrap().trim())
        .filter(|line| {
            line.starts_with("G10 S") || (line.starts_with("M1") && !line.starts_with("M106"))
        })
        .collect()
}

#[test]
fn profiles_without_targets_keep_the_original_export() {
    assert!(thermal(&export(json!({"auxiliary_fan":true}), 0.4)).is_empty());
    let plain = export(json!({}), 2.);
    let heated = export(json!({"nozzle_temperature":215,"cool_plate_temp":45}), 2.);
    assert_eq!(
        thermal(&heated),
        ["M190 S35", "M104 S200", "M104 S215", "M140 S45", "M104 S0"]
    );
    let moves = |s: &str| s.lines().filter(|l| l.starts_with('G')).collect::<String>();
    assert_eq!(moves(&plain), moves(&heated));
}

#[test]
fn targets_follow_the_selected_plate_and_validate_all_schedules() {
    let mut config = apply(json!({
        "curr_bed_type":"SuperTack Plate",
        "supertack_plate_temp_initial_layer":["54"],
        "supertack_plate_temp":37,
        "textured_cool_plate_temp_initial_layer":120,
        "textured_cool_plate_temp":300
    }))
    .unwrap()
    .temperature;
    assert_eq!(
        config.bed(),
        Targets {
            first: 54,
            other: 37
        }
    );
    config.plate = Plate::TexturedCool;
    assert_eq!(
        config.bed(),
        Targets {
            first: 120,
            other: 300
        }
    );
    config.plate = Plate::Cool;
    assert_eq!(
        config.bed(),
        Targets {
            first: 35,
            other: 35
        }
    );
    for bad in [
        json!({"curr_bed_type":"unknown"}),
        json!({"chamber_temperature":-1}),
        json!({"nozzle_temperature":[210,220]}),
        json!({"nozzle_temperature_initial_layer":1501}),
        json!({"supertack_plate_temp":121}),
        json!({"eng_plate_temp":301}),
        json!({"textured_cool_plate_temp_initial_layer":121}),
        json!({"support_chamber_temp_control":"maybe"}),
    ] {
        assert!(apply(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn second_layer_transition_requires_another_printed_layer() {
    let config = json!({"nozzle_temperature":212,"cool_plate_temp":0});
    assert_eq!(
        thermal(&export(config.clone(), 0.2)),
        ["M190 S35", "M104 S200", "M104 S0"]
    );
    let code = export(config, 0.4);
    let (first, rest) = code.split_once(";LAYER:1\n").unwrap();
    assert_eq!(thermal(first), ["M190 S35", "M104 S200"]);
    assert!(rest.starts_with("M104 S212\nM140 S0\n"));
    let code = export(
        json!({"nozzle_temperature":0, "cool_plate_temp_initial_layer":0}),
        0.6,
    );
    assert_eq!(thermal(&code), ["M104 S200", "M140 S35", "M104 S0"]);
}

#[test]
fn firmware_distinguishes_initial_and_running_targets() {
    let code = export(
        json!({"gcode_flavor":"klipper","nozzle_temperature":200}),
        0.4,
    );
    assert_eq!(thermal(&code), ["M140 S35", "M104 S0"]);
    let code = export(
        json!({"gcode_flavor":"reprapfirmware","nozzle_temperature":210}),
        0.4,
    );
    assert_eq!(
        thermal(&code),
        ["M190 S35", "G10 S200", "G10 S210", "M104 S0"]
    );
}

#[test]
fn chamber_wait_cycles_the_auxiliary_fan_before_filtration() {
    let mut config: Value =
        serde_json::from_str(include_str!("../examples/temperature.json")).unwrap();
    config["gcode_comments"] = json!(false);
    let code = export(config.clone(), 1.);
    assert!(
        code.contains("M190 S71\nM104 S235\nM106 P2 S255\nM191 S42\nM106 P2 S0\nM106 P3 S153\n")
    );
    let (early, late) = code.split_once(";LAYER:2\n").unwrap();
    assert!(!early.contains("M106 P2 S153"));
    assert!(late.contains("M106 P2 S153"));
    assert!(code.ends_with("M106 P2 S0\nM104 S0\nM141 S0\nM106 P3 S204\n"));
    for (key, value) in [
        ("support_chamber_temp_control", 0),
        ("activate_chamber_temp_control", 0),
        ("chamber_temperature", 0),
    ] {
        let mut disabled = config.clone();
        disabled[key] = json!(value);
        let code = export(disabled, 1.);
        assert!(!code.contains("M191") && !code.contains("M141") && !code.contains("M106 P2 S255"));
    }
}
