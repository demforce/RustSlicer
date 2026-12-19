mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};

fn slice(json: &str) -> Result<Job, String> {
    let mut settings = Settings {
        position: [10., 10.],
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        width: 0.4,
        height: 0.2,
    };
    let (mut process, mut walls) = (Process::default(), WallSettings::default());
    let (motion, ignored) =
        Profile::from_json(json)?.apply(&mut settings, &mut process, &mut walls)?;
    assert!(ignored.is_empty());
    Job::prepare_profile(&support::stock(2., true), settings, process, walls, motion)
}

#[test]
fn closing_holes_precedes_hole_compensation() {
    let closed = slice(r#"{"slicing_mode":"close_holes","xy_hole_compensation":0.2}"#).unwrap();
    let open = slice(r#"{"slicing_mode":"regular","xy_hole_compensation":0.2}"#).unwrap();
    let uncorrected = slice(r#"{"slicing_mode":"close_holes"}"#).unwrap();
    assert_eq!(closed.simulation_gcode(), uncorrected.simulation_gcode());
    assert!(open.distance(Role::OuterWall) > 1.5 * closed.distance(Role::OuterWall));
}

fn values(code: &str, axis: char) -> Vec<f64> {
    code.lines()
        .filter(|l| l.starts_with("G1 "))
        .flat_map(|l| l.split(';').next().unwrap().split_whitespace())
        .filter_map(|s| s.strip_prefix(axis))
        .map(|v| v.parse().unwrap())
        .collect()
}

#[test]
fn absolute_and_relative_e_agree_at_every_high_precision_move() {
    let absolute = slice(r#"{"use_relative_e_distances":0,"high_precision_gcode":1}"#)
        .unwrap()
        .simulation_gcode();
    let relative = slice(
        r#"{"use_relative_e_distances":true,"high_precision_gcode":true,"gcode_comments":1}"#,
    )
    .unwrap()
    .simulation_gcode();
    assert!(absolute.contains("\nM82\nG92 E0\n"));
    assert!(relative.contains("\nM83 ; relative extrusion\n"));
    assert!(
        relative
            .lines()
            .filter(|l| l.starts_with('G'))
            .all(|l| l.contains(" ; "))
    );
    let (a, b) = (values(&absolute, 'E'), values(&relative, 'E'));
    assert!(a.len() > 100 && a.len() == b.len());
    let mut sum = 0.;
    for (pos, delta) in a.into_iter().zip(b) {
        sum += delta;
        assert!((pos - sum).abs() < 1.01e-6);
    }
    let standard = slice(r#"{"high_precision_gcode":"0","gcode_comments":false}"#)
        .unwrap()
        .simulation_gcode();
    assert!(standard.contains("G1 Z0.200 F"));
    for line in standard.lines().filter(|l| l.starts_with("G1 ")) {
        for word in line.split_whitespace().skip(1) {
            assert_eq!(
                word.split_once('.').unwrap().1.len(),
                if word.starts_with('E') { 5 } else { 3 }
            );
        }
    }
}

#[test]
fn z_offset_shifts_all_scarf_commands_and_preserves_layer_geometry() {
    let mut options: serde_json::Value =
        serde_json::from_str(include_str!("../examples/scarf.json")).unwrap();
    let original = slice(&options.to_string()).unwrap();
    options["z_offset"] = (-0.0234).into();
    let shifted = slice(&options.to_string()).unwrap();
    assert_eq!(original.layers()[0].z, shifted.layers()[0].z);
    let (a, b) = (original.simulation_gcode(), shifted.simulation_gcode());
    assert_eq!(values(&a, 'E'), values(&b, 'E'));
    let (a, b) = (values(&a, 'Z'), values(&b, 'Z'));
    assert!(a.len() > original.layers().len() && a.len() == b.len());
    for (before, after) in a.into_iter().zip(b) {
        assert!((before - after - 0.0234).abs() < 1e-8);
    }
}

#[test]
fn invalid_slice_and_output_options_are_rejected() {
    for profile in [
        r#"{"slicing_mode":"unknown"}"#,
        r#"{"slice_closing_radius":-1}"#,
        r#"{"slice_closing_radius":10000}"#,
        r#"{"resolution":"-0.001"}"#,
        r#"{"z_offset":"NaN"}"#,
        r#"{"use_relative_e_distances":2}"#,
        r#"{"gcode_comments":"maybe"}"#,
        r#"{"gcode_add_line_number":2}"#,
        r#"{"high_precision_gcode":"nil"}"#,
    ] {
        assert!(slice(profile).is_err(), "{profile}");
    }
}

#[test]
fn numbering_covers_every_line_after_formatting_and_scripts() {
    let mut profile = serde_json::json!({
        "high_precision_gcode": true,
        "gcode_comments": 1,
        "layer_change_gcode": "; TEST [layer_num]\nM117 Livello [layer_num]",
        "gcode_label_objects": 1,
        "filament_density": 1.24
    });
    let original = slice(&profile.to_string()).unwrap().simulation_gcode();
    assert!(original.contains("M117 Livello"));
    assert!(original.contains("; total filament used [g]"));
    for enabled in [serde_json::json!(true), serde_json::json!("1")] {
        profile["gcode_add_line_number"] = enabled;
        let code = slice(&profile.to_string()).unwrap().simulation_gcode();
        assert!(code.starts_with("N1 ; SIMULATION ONLY - NOT FOR PRINTERS\n"));
        assert_eq!(original.lines().count(), code.lines().count());
        for (i, (a, b)) in original
            .split_inclusive('\n')
            .zip(code.split_inclusive('\n'))
            .enumerate()
        {
            assert_eq!(b, format!("N{} {a}", i + 1));
        }
    }
    profile["gcode_add_line_number"] = serde_json::json!(false);
    assert_eq!(
        slice(&profile.to_string()).unwrap().simulation_gcode(),
        original
    );
}
