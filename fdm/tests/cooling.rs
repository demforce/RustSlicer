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

fn apply(changes: Value) -> Result<(Process, WallSettings, Motion), String> {
    let mut profile: Value =
        serde_json::from_str(include_str!("../examples/cooling.json")).unwrap();
    profile
        .as_object_mut()
        .unwrap()
        .extend(changes.as_object().unwrap().clone());
    let mut s = SETTINGS;
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (m, ignored) = Profile::from_json(&profile.to_string())?.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty());
    Ok((p, w, m))
}
fn export(changes: Value) -> String {
    let (p, w, m) = apply(changes).unwrap();
    Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m)
        .unwrap()
        .simulation_gcode()
}

fn fans(code: &str) -> Vec<&str> {
    code.lines()
        .filter(|l| l.starts_with("M106 "))
        .map(|l| l.split(" ;").next().unwrap())
        .collect()
}
fn layer(code: &str, index: usize) -> &str {
    code.split(";LAYER:").nth(index + 1).unwrap()
}
fn feed(code: &str, index: usize, role: &str) -> f64 {
    layer(code, index)
        .split_once(&format!(";TYPE:{role}"))
        .unwrap()
        .1
        .lines()
        .find(|l| l.starts_with("G1 X") && l.contains(" E"))
        .unwrap()
        .split_once(" F")
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn cooling_adjusts_feed_and_pressure_without_changing_bead_volume() {
    for relative in [0, 1] {
        let slow = export(json!({"use_relative_e_distances":relative}));
        let fast = export(
            json!({"slow_down_for_layer_cooling":[false],"use_relative_e_distances":relative}),
        );
        let beads = |code: &str| {
            code.lines()
                .filter(|l| l.starts_with("G1 X") && l.contains(" E"))
                .map(|l| l.split_once(" F").unwrap().0.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(beads(&slow), beads(&fast));
        assert_eq!(
            fans(&slow),
            ["M106 S0", "M106 S252", "M106 S255", "M106 S252", "M106 S0"]
        );
        assert_eq!(fans(&fast), ["M106 S0", "M106 S255", "M106 S0"]);
        assert!(layer(&slow, 1).contains("M900 K0.036"));
        assert!(!layer(&fast, 1).contains("M900 K0.036"));
        for role in ["Outer wall", "Inner wall", "Internal solid infill"] {
            assert_eq!(
                feed(&slow, 1, role),
                if relative == 0 { 2127. } else { 2132. }
            );
            assert!(feed(&fast, 1, role) > feed(&slow, 1, role));
        }
    }
}

#[test]
fn initial_speed_ramp_and_external_wall_exemption_are_independent() {
    let code = export(json!({"slow_down_layers":5,"slow_down_for_layer_cooling":false}));
    for (i, (a, b)) in [
        (1500., 1500.),
        (1980., 1740.),
        (2460., 1980.),
        (2940., 2220.),
        (3420., 2460.),
        (3900., 2700.),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(feed(&code, i, "Inner wall"), a);
        assert_eq!(feed(&code, i, "Outer wall"), b);
    }
    assert_eq!(feed(&code, 3, "Sparse infill"), 3780.);
    let code = export(
        json!({"slow_down_layer_time":30,"slow_down_min_speed":20,"dont_slow_down_outer_wall":true}),
    );
    assert_eq!(feed(&code, 2, "Inner wall"), 1200.);
    assert_eq!(feed(&code, 2, "Outer wall"), 2700.);
    assert_eq!(feed(&code, 2, "Internal solid infill"), 1200.);
    let code = export(json!({"slow_down_layer_time":1000,"slow_down_min_speed":0}));
    assert!(feed(&code, 2, "Outer wall") >= 1.);
}

#[test]
fn auxiliary_and_exhaust_are_independent_of_the_anchored_ramp() {
    let code = export(json!({"auxiliary_fan":true,"activate_air_filtration":[1],
        "additional_cooling_fan_speed":61,"close_fan_the_first_x_layers":0,"initial_layer_fan_speed":10,
        "full_fan_speed_layer":5}));
    assert_eq!(
        fans(&code),
        [
            "M106 P3 S153",
            "M106 S25",
            "M106 P2 S155",
            "M106 S81",
            "M106 S140",
            "M106 S196",
            "M106 S252",
            "M106 S255",
            "M106 S252",
            "M106 S0",
            "M106 P2 S0",
            "M106 P3 S204"
        ]
    );
    let delayed = export(json!({"auxiliary_fan":true,"activate_air_filtration":true,
        "additional_cooling_fan_speed":62,"close_fan_the_first_x_layers":2,"initial_layer_fan_speed":10,
        "full_fan_speed_layer":5,"activate_air_filtration_on_completion":false}));
    assert_eq!(
        fans(&delayed),
        [
            "M106 S0",
            "M106 P2 S0",
            "M106 P3 S153",
            "M106 S0",
            "M106 P2 S0",
            "M106 S84",
            "M106 P2 S158",
            "M106 S168",
            "M106 S252",
            "M106 S255",
            "M106 S252",
            "M106 S0",
            "M106 P2 S0"
        ]
    );
}

#[test]
fn overrides_obey_first_layers_and_pwm_floor_preserves_zero() {
    let code = export(json!({"slow_down_for_layer_cooling":0,"fan_max_speed":40,
        "overhang_fan_threshold":["0%"],"overhang_fan_speed":80,"internal_bridge_fan_speed":0,
        "ironing_type":"top","ironing_fan_speed":1,"part_cooling_fan_min_pwm":20}));
    assert_eq!(fans(layer(&code, 0)), ["M106 S0"]);
    assert_eq!(fans(layer(&code, 7)), ["M106 S204", "M106 S102", "M106 S0"]);
    assert!(fans(layer(&code, 9)).ends_with(&["M106 S51", "M106 S0"]));
}

#[test]
fn legacy_export_is_opt_in_and_bad_settings_are_rejected() {
    assert!(!Motion::default().cooling.enabled);
    for changes in [
        json!({"fan_min_speed":"NaN"}),
        json!({"full_fan_speed_layer":1001}),
        json!({"overhang_fan_threshold":"20%"}),
        json!({"internal_bridge_fan_speed":-2}),
        json!({"slow_down_min_speed":-1}),
        json!({"slow_down_layer_time":1001}),
        json!({"ironing_fan_speed":[0,1]}),
        json!({"auxiliary_fan":2}),
        json!({"part_cooling_fan_min_pwm":101}),
    ] {
        assert!(apply(changes.clone()).is_err(), "{changes}");
    }
}

#[test]
fn fan_timing_profile_preserves_pressure_and_moves_only_the_part_fan() {
    let mut profile: Value =
        serde_json::from_str(include_str!("../examples/fan_timing.json")).unwrap();
    profile["auxiliary_fan"] = json!(1);
    profile["additional_cooling_fan_speed"] = json!(61);
    profile["activate_air_filtration"] = json!(1);
    let code = export(profile.clone());
    assert_eq!(
        fans(&code),
        [
            "M106 S0",
            "M106 P2 S0",
            "M106 P3 S153",
            "M106 P2 S0",
            "M106 S255",
            "M106 P2 S155",
            "M106 S102",
            "M106 S255",
            "M106 S229",
            "M106 S102",
            "M106 S0",
            "M106 P2 S0",
            "M106 P3 S204"
        ]
    );
    assert!(layer(&code, 7).contains("M106 S255 ; enable fan\nG1 X17.8000 Y14.6100"));
    assert!(layer(&code, 7).contains("M106 S229 ; enable fan\nG1 X17.8000 Y17.8000"));
    assert!(layer(&code, 1).contains("G1 X17.4215 Y17.4215 Z0.4000 F3600.000"));
    profile["fan_speedup_time"] = json!([-0.2]);
    assert_eq!(code, export(profile.clone()));
    profile["fan_speedup_time"] = json!(0);
    profile["fan_kickstart"] = json!(0);
    let before = export(profile);
    let commands = |code: &str| {
        code.lines()
            .filter(|l| l.starts_with("M900") || l.starts_with("M106 P"))
            .map(String::from)
            .collect::<Vec<_>>()
    };
    assert_eq!(commands(&code), commands(&before));
}

#[test]
fn zero_timing_options_have_no_export_cost_in_commands() {
    let off = json!({"fan_kickstart":0,"fan_speedup_time":0,"fan_speedup_overhangs":true});
    assert_eq!(export(json!({})), export(off));
    for invalid in [
        json!({"fan_kickstart":-0.01}),
        json!({"fan_kickstart":"inf"}),
        json!({"fan_speedup_time":"NaN"}),
        json!({"fan_speedup_overhangs":"yes"}),
    ] {
        assert!(apply(invalid).is_err());
    }
}
