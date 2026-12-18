mod support;
use orca_rust_core::{
    flow::{Compensation, Measurements},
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
    let mut profile: Value = serde_json::from_str(include_str!("../examples/flow.json")).unwrap();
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

#[test]
fn compensation_interpolates_without_overshoot_and_accepts_orca_array() {
    let c = Compensation::default();
    assert_eq!(c.factor(0.), 1.);
    assert_eq!(c.factor(0.4), 0.6145);
    assert_eq!(c.factor(10.01), 1.);
    let mut last = 0.;
    for i in 1..=10000 {
        let factor = c.factor(i as f64 / 1000.);
        assert!((last..=1.).contains(&factor));
        last = factor;
    }
    let (_, _, m) =
        apply(json!({"small_area_infill_flow_compensation_model":["0,0", "\n1,0.5","\n8,1"]}))
            .unwrap();
    let custom = m.small_area.model;
    assert_eq!(custom, "0,0; 1,0.5; 8,1;".parse().unwrap());
    assert_eq!(custom.to_string().parse::<Compensation>().unwrap(), custom);
    assert!((custom.factor(0.37024) - 0.215).abs() < 0.001);
    let extreme: Compensation = "0,0;1,0.5;1e308,1".parse().unwrap();
    assert!(extreme.factor(0.4).is_finite());
}

#[test]
fn adaptive_pressure_interpolates_flow_then_acceleration_with_clamped_ends() {
    let model: Measurements = "0.03,8,2000\n0.05,2,2000\n0.07,2,1000\n0.05,8,1000"
        .parse()
        .unwrap();
    assert_eq!(model.predict(5., 1500.), Some(0.05));
    assert_eq!(model.predict(0., 0.), Some(0.07));
    assert_eq!(model.predict(100., 3000.), Some(0.03));
    assert_eq!(model.to_string().parse::<Measurements>().unwrap(), model);
    let single: Measurements = "0.05,1,400;0.03,4,400;0.04,7,400".parse().unwrap();
    assert_eq!(single.predict(4., 100.), Some(0.03));
    assert_eq!(single.predict(2., 1000.), Some(0.042));
    let zero: Measurements = "0,0,0\n0,0,0".parse().unwrap();
    assert_eq!(zero.predict(2., 1000.), None);
}

#[test]
fn flow_is_adjusted_before_rounding_without_changing_travel_speed_or_pa() {
    let code = export(json!({"use_relative_e_distances":1}));
    let plain =
        export(json!({"use_relative_e_distances":1,"small_area_infill_flow_compensation":0}));
    let mut role = "";
    let mut turns = 0;
    let mut covered = std::collections::BTreeSet::new();
    assert_eq!(code.lines().count(), plain.lines().count());
    for (a, b) in code.lines().zip(plain.lines()) {
        if let Some(label) = a.strip_prefix(";TYPE:") {
            role = label;
        }
        if !a.starts_with("G1 X") || !a.contains(" E") {
            assert_eq!(a, b);
            continue;
        }
        let (xy_a, tail_a) = a.split_once(" E").unwrap();
        let (xy_b, tail_b) = b.split_once(" E").unwrap();
        assert_eq!(xy_a, xy_b);
        let (ea, rest_a) = tail_a.split_once(' ').unwrap();
        let (eb, rest_b) = tail_b.split_once(' ').unwrap();
        let (ea, eb) = (ea.parse::<f64>().unwrap(), eb.parse::<f64>().unwrap());
        if !a.contains("Old Flow Value") {
            // M83 carries rounding error from the last high precision move.
            assert_eq!(rest_a, rest_b);
            assert!((ea - eb).abs() <= 1.00001e-6);
            continue;
        }
        assert_eq!(rest_a.split_once(" |").unwrap().0, rest_b);
        covered.insert(role);
        let length = a.split_once("Length: ").unwrap().1.parse::<f64>().unwrap();
        assert!((eb * Compensation::default().factor(length) - ea).abs() < 0.000003);
        if length < 0.5 {
            turns += 1;
        }
    }
    assert!(turns > 30);
    assert_eq!(
        covered.into_iter().collect::<Vec<_>>(),
        ["Bottom surface", "Internal solid infill", "Top surface"]
    );
}

#[test]
fn concentric_surfaces_skip_compensation_and_fit_the_square_core() {
    let g = export(
        json!({"bottom_surface_pattern":"concentric","top_surface_pattern":"concentric","internal_solid_infill_pattern":"concentric"}),
    );
    assert!(!g.contains("Old Flow Value"));
    let first = g
        .split(";TYPE:Bottom surface")
        .nth(1)
        .unwrap()
        .split(";LAYER:1")
        .next()
        .unwrap();
    assert!(first.contains(";WIDTH:0.51847"));
    assert!(first.find("M900 K0.055").unwrap() < first.find("M900 K0.057").unwrap());
    let solid = g
        .split(";TYPE:Internal solid infill")
        .nth(1)
        .unwrap()
        .split(";LAYER:2")
        .next()
        .unwrap();
    assert!(solid.find("M900 K0.037").unwrap() < solid.find("M900 K0.04").unwrap());
}

#[test]
fn firmware_pressure_overrides_and_static_fallback() {
    for (flavor, command) in [
        ("marlin", "M900 K0.03268"),
        ("marlin2", "M900 K0.03268"),
        ("klipper", "SET_PRESSURE_ADVANCE ADVANCE=0.03268"),
        ("reprapfirmware", "M572 D0 S0.03268"),
        ("repetier", "M233 X0.03268 Y0.03268"),
    ] {
        let g = export(
            json!({"gcode_flavor":flavor,"pressure_advance":["0.0326789"],"adaptive_pressure_advance":0,"gcode_comments":0}),
        );
        assert_eq!(g.lines().filter(|l| *l == command).count(), 1);
    }
    let g = export(json!({"adaptive_pressure_advance_model":["0,0,0\n0,0,0"]}));
    assert!(
        g.lines()
            .filter(|l| l.starts_with("M900"))
            .all(|l| l.starts_with("M900 K0.032 "))
    );
    assert!(!export(json!({"enable_pressure_advance":false})).contains("M900"));
    let g = export(json!({}));
    assert_eq!(g.matches("M900 ").count(), 31);
    assert!(g.contains("M900 K0.028 "));
    assert!(
        !g.contains("M900 K0.018 "),
        "internal bridge uses calibrated pressure"
    );
}

#[test]
fn invalid_calibration_models_and_pressure_limits_are_rejected() {
    for invalid in [
        "0,1",
        "0,0;0,1",
        "0.1,0;1,1",
        "0,0;1,0.9",
        "0,0;1,0;2,1",
        "0,0;2,0.5;1,1",
        "0,-1;1,1",
        "0,NaN;2,1",
        "0,0;2,1,2",
    ] {
        assert!(
            apply(json!({"small_area_infill_flow_compensation_model":invalid})).is_err(),
            "{invalid}"
        );
    }
    for invalid in [
        "0.03,1,500",
        "0.1,1,500;0.2,1,500",
        "2,3,200;0.5,4,200",
        "0.2,0.1,300;0.1,2,300",
        "0.01,2,1;0.2,8,1000",
        "0.1,4,NaN",
        "0.05,1,500\nM112",
    ] {
        assert!(
            apply(json!({"adaptive_pressure_advance_model":invalid})).is_err(),
            "{invalid}"
        );
    }
    assert!(apply(json!({"pressure_advance":2.1})).is_err());
    assert!(apply(json!({"adaptive_pressure_advance_bridges":-0.1})).is_err());
}

#[test]
fn pressure_is_reevaluated_after_travel_even_if_machine_commands_are_off() {
    let (p, w, mut m) = apply(json!({"bottom_surface_pattern":"concentric"})).unwrap();
    m.dynamics.enabled = false;
    let g = Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m)
        .unwrap()
        .simulation_gcode();
    assert!(!g.contains("M204 "));
    let first = g
        .split(";TYPE:Bottom surface")
        .nth(1)
        .unwrap()
        .split(";LAYER:1")
        .next()
        .unwrap();
    assert_eq!(first.matches("M900 K").count(), 2);
}

#[test]
fn pressure_uses_separate_average_flows_on_a_straight_and_its_corner() {
    let (p, w, m) = apply(json!({})).unwrap();
    let job = Job::prepare_profile(&support::stock(2., true), SETTINGS, p, w, m).unwrap();
    let code = job.simulation_gcode();
    let solid = code
        .split(";TYPE:Internal solid infill")
        .nth(1)
        .unwrap()
        .split(";LAYER:2")
        .next()
        .unwrap();
    let commands: Vec<_> = solid
        .lines()
        .filter(|s| s.starts_with("M900 "))
        .map(|s| s.split_ascii_whitespace().nth(1).unwrap())
        .collect();
    assert_eq!(commands, ["K0.035", "K0.037"].repeat(4));

    // The change in pressure does not require a travel at the fork.
    let layer = &job.layers()[1].moves;
    let first = layer
        .iter()
        .position(|m| m.role == orca_rust_core::job::Role::Solid)
        .unwrap();
    assert_eq!(layer[first..].iter().filter(|m| !m.extrude).count(), 3);
    let (p, w, m) = apply(json!({"seam_gap":"10%"})).unwrap();
    let clipped = Job::prepare_profile(&support::stock(2., true), SETTINGS, p, w, m).unwrap();
    let solid = orca_rust_core::job::Role::Solid;
    // Four closed corners on each of four solid layers. Open sides retain
    // their endpoints and the nominal gap is 10% of the nozzle diameter.
    assert!((job.distance(solid) - clipped.distance(solid) - 16. * 0.04).abs() < 1e-6);
}

#[test]
fn automatic_bridge_speed_uses_bead_dimensions_before_flow_multipliers() {
    for (thick, height) in [(1, 0.3), (0, 0.2)] {
        let options = json!({
            "filament_adaptive_volumetric_speed": ["1"],
            "volumetric_speed_coefficients": ["-1.5 2 0.5 1 1.5 1"],
            "internal_bridge_speed": ["0%"],
            "bridge_line_width": 0.3,
            "thick_internal_bridges": thick,
            "internal_bridge_flow": 0.8,
            "filament_flow_ratio": 1.1,
            "wall_loops":1
        });
        let code = export(options);
        let width = 0.3;
        let rate = -1.5 * height * height
            + 2. * width * width
            + 0.5 * height * width
            + height
            + 1.5 * width
            + 1.;
        let flow = (width - height + height * std::f64::consts::FRAC_PI_4) * height * 0.8 * 1.1;
        let expected = format!(" F{:.3}", 60. * rate / flow);
        let first = code
            .split_once(";TYPE:Internal Bridge")
            .unwrap()
            .1
            .lines()
            .find(|line| line.starts_with("G1 X") && line.contains(" E"))
            .unwrap();
        assert!(first.contains(&expected), "{first} vs {expected}");
    }
}

#[test]
fn explicit_speed_ignores_adaptive_model_and_zero_speed_honours_the_cap() {
    let mut options = json!({"filament_adaptive_volumetric_speed": true,
        "volumetric_speed_coefficients":"0 0 0 0 0 0.25"});
    assert_eq!(export(options.clone()), export(json!({})));
    options["internal_bridge_speed"] = json!(0);
    options["filament_max_volumetric_speed"] = json!(1);
    options["volumetric_speed_coefficients"] = json!("0 0 0 0 0 1.75");
    let capped = export(options.clone());
    assert!(capped.contains(" F477.465"));
    options["filament_adaptive_volumetric_speed"] = json!([null]);
    assert_eq!(export(options), capped);
}

#[test]
fn incomplete_volumetric_fits_retain_the_fixed_maximum() {
    for row in ["", "0 0 0 0 0 0", "1 2 3", "1 2 3 4 5 6 7", "a 1 2 3 4 5"] {
        let (_, _, m) = apply(json!({"filament_adaptive_volumetric_speed":1,
            "volumetric_speed_coefficients":row}))
        .unwrap();
        assert_eq!(m.volumetric.limit(0.2, 0.4, 8.), 8.);
    }
    let mut s = SETTINGS;
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (m, _) = Profile::from_json(r#"{"internal_bridge_speed":0}"#)
        .unwrap()
        .apply(&mut s, &mut p, &mut w)
        .unwrap();
    assert_eq!(m.max_flow, 2.);
}

#[test]
fn unusable_automatic_bridge_rates_never_emit_zero_or_negative_feeds() {
    for invalid in [
        json!({"filament_adaptive_volumetric_speed": 2}),
        json!({"volumetric_speed_coefficients":"NaN 1 2 3 4 5"}),
        json!({"volumetric_speed_coefficients":["0 1 2 3 4 5","0 0 0 0 0 0"]}),
        json!({"internal_bridge_speed": 0,"filament_max_volumetric_speed":0}),
        json!({"internal_bridge_speed": -1}),
    ] {
        assert!(apply(invalid).is_err());
    }
    for row in [
        "0 0 0 0 0 -1",
        "0 0 0 0 0 1e-12",
        "0 0 0 1.5e308 1.5e308 1.5e308",
    ] {
        let (p, w, m) = apply(json!({"internal_bridge_speed":0, "wall_loops":1,
            "filament_adaptive_volumetric_speed":1,"volumetric_speed_coefficients":row}))
        .unwrap();
        assert!(
            Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m)
                .err()
                .unwrap()
                .contains("Portata non valida")
        );
    }
}
