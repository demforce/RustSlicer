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
    let mut profile: Value = serde_json::from_str(include_str!("../examples/rates.json")).unwrap();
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

fn feeds(code: &str, layer: usize, role: &str) -> Vec<f64> {
    code.split(";LAYER:")
        .nth(layer + 1)
        .unwrap()
        .split_once(&format!(";TYPE:{role}\n"))
        .unwrap()
        .1
        .split(";TYPE:")
        .next()
        .unwrap()
        .lines()
        .filter(|l| l.starts_with("G1 X") && l.contains(" E"))
        .map(|l| {
            l.split_once(" F")
                .unwrap()
                .1
                .split_whitespace()
                .next()
                .unwrap()
                .parse::<f64>()
                .unwrap()
                / 60.
        })
        .collect()
}

#[test]
fn resonance_adjusts_only_outer_walls_after_flow_limit() {
    for (requested, flow, expected) in [
        (60., 10., 60.),
        (80., 10., 70.),
        (94., 10., 70.),
        (95., 10., 120.),
        (122., 10., 122.),
        (125., 6., 70.),
        (125., 7., 120.),
    ] {
        let code = export(json!({"outer_wall_speed":requested, "inner_wall_speed":80,
            "filament_max_volumetric_speed":flow,"max_volumetric_extrusion_rate_slope":0}));
        assert_eq!(feeds(&code, 0, "Outer wall"), [25.; 4]);
        assert_eq!(feeds(&code, 1, "Outer wall"), [expected; 4]);
        assert_eq!(feeds(&code, 1, "Inner wall"), [80.; 4]);
    }
}

#[test]
fn smooth_ramps_cross_short_travels_and_apply_before_cooling() {
    let code = export(json!({}));
    assert_eq!(
        feeds(&code, 1, "Inner wall"),
        [35., 42., 54., 57., 65., 65., 65.]
    );
    assert_eq!(
        feeds(&code, 1, "Outer wall"),
        [67., 72., 80., 81., 86., 84., 80., 73., 70., 65., 56.]
    );
    let external = export(json!({"extrusion_rate_smoothing_external_perimeter_only":true}));
    assert_eq!(feeds(&external, 1, "Inner wall"), [65.; 4]);
    assert_eq!(
        feeds(&external, 1, "Outer wall"),
        feeds(&code, 1, "Outer wall")
    );
    let cooled = export(json!({"slow_down_for_layer_cooling":true,"slow_down_layer_time":5}));
    let v = feeds(&cooled, 1, "Outer wall");
    assert_eq!(v.len(), 11);
    assert!(v.iter().all(|&s| s < 40.));
}

#[test]
fn conserving_extrusion_does_not_depend_on_the_segment_length() {
    for relative in [true, false] {
        for high in [true, false] {
            let code = |slope, segment| {
                export(json!({"max_volumetric_extrusion_rate_slope":slope,
                "max_volumetric_extrusion_rate_slope_segment_length":segment,
                "small_area_infill_flow_compensation":1,"high_precision_gcode":high,
                "use_relative_e_distances":relative}))
            };
            let endpoints = |text: &str| {
                let mut total = 0.;
                text.lines()
                    .filter(|s| s.starts_with("G1 X") && s.contains(" E"))
                    .map(|s| {
                        let (p, v) = s.split_once(" E").unwrap();
                        let e = v.split_whitespace().next().unwrap().parse::<f64>().unwrap();
                        total = if relative { total + e } else { e };
                        (p.to_owned(), (total * 1e6).round() as i64)
                    })
                    .collect::<Vec<_>>()
            };
            let original = endpoints(&code(0, 3.));
            let fine = endpoints(&code(10, 0.5));
            let coarse = endpoints(&code(10, 5.));
            assert!(fine.len() > coarse.len() && coarse.len() > original.len());
            for stream in [&fine, &coarse] {
                let mut it = stream.iter();
                for point in &original {
                    assert!(it.any(|v| v == point), "lost endpoint {point:?}");
                }
                assert!(it.next().is_none());
            }
        }
    }
}

#[test]
fn invalid_band_slope_and_segment_are_rejected() {
    for value in [
        json!({"min_resonance_avoidance_speed":125}),
        json!({"max_resonance_avoidance_speed":-1}),
        json!({"max_volumetric_extrusion_rate_slope":-0.1}),
        json!({"max_volumetric_extrusion_rate_slope_segment_length":0.49}),
        json!({"max_volumetric_extrusion_rate_slope_segment_length":5.01}),
        json!({"resonance_avoidance":"maybe"}),
    ] {
        assert!(apply(value).is_err());
    }
}

#[test]
fn bevels_contribute_to_the_bridge_anchor_volume() {
    let code = export(json!({"max_volumetric_extrusion_rate_slope":0}));
    let anchor = code
        .split(";LAYER:6\n")
        .nth(1)
        .unwrap()
        .split(";LAYER:7")
        .next()
        .unwrap();
    assert!(anchor.contains(";TYPE:Internal solid infill\n;WIDTH:0.383247\n"));
}
