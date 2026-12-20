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

fn prepare(cfg: Value) -> Result<Job, String> {
    let (p, w, m) = apply(cfg)?;
    Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m)
}

#[test]
fn three_hooks_run_in_preset_order_before_the_type_and_do_not_change_deposition() {
    let mut profile: Value = serde_json::from_str(include_str!("../examples/roles.json")).unwrap();
    let job = prepare(profile.clone()).unwrap();
    let code = job.simulation_gcode();
    assert!(code.contains("; ROLE 1 0.2 Mixed ExternalPerimeter\nM117 FIL 0 ExternalPerimeter\nM118 PATH 1/10 Mixed ExternalPerimeter\nM900 K0.03\n;TYPE:Outer wall"));
    assert!(code.contains(
        "M118 PATH 1/10 ExternalPerimeter BottomSurface\nM900 K0.04\n;TYPE:Bottom surface"
    ));
    assert!(code.contains("M118 PATH 10/10 ExternalPerimeter TopSolidInfill"));
    assert_eq!(job.simulation_gcode(), code);
    profile
        .as_object_mut()
        .unwrap()
        .retain(|k, _| !k.ends_with("extrusion_role_gcode"));
    let plain = prepare(profile).unwrap();
    let unmarked = code
        .lines()
        .filter(|l| {
            !l.starts_with("; ROLE ")
                && !l.starts_with("M117 FIL ")
                && !l.starts_with("M118 PATH ")
                && !l.starts_with("M900 K")
        })
        .collect::<Vec<_>>();
    assert_eq!(
        plain.simulation_gcode().lines().collect::<Vec<_>>(),
        unmarked
    );
    assert_eq!(job.usage().mass_g, plain.usage().mass_g);
}

#[test]
fn role_survives_retractions_seams_and_layer_boundaries() {
    let mesh = support::stock(2., true);
    let (p,w,m)=apply(json!({
        "wall_loops":1, "sparse_infill_density":"0%", "top_shell_layers":0,"bottom_shell_layers":0,
        "wipe_on_loops":true, "retraction_length":0.8, "retract_when_changing_layer":true,
        "z_offset":0.35, "layer_change_gcode":"; LAYER_IDX {layer_num}",
        "filament_change_extrusion_role_gcode":"M118 ONCE [layer_num] [layer_z] {last_extrusion_role} {extrusion_role}"
    })).unwrap();
    let job = Job::prepare_profile(&mesh, SETTINGS, p, w, m).unwrap();
    let code = job.simulation_gcode();
    assert_eq!(code.matches("; LAYER_IDX ").count(), 10);
    assert!(code.contains("; LAYER_IDX 0\n"));
    assert_eq!(code.matches("M118 ONCE").count(), 1);
    assert!(code.contains("M118 ONCE 1 0.2 Mixed ExternalPerimeter\n"));
}

#[test]
fn role_conditions_and_numeric_parameters_are_checked_only_on_active_transitions() {
    let cfg = json!({
        "pressure_advance":[0.05],
        "process_change_extrusion_role_gcode":r#"{if extrusion_role == "WipeTower"}
M900 K{1/0}
{elsif last_extrusion_role == "Mixed" && extrusion_role != "Perimeter"}
M572 D0 S{pressure_advance[current_filament_id]*2}
{else}
SET_PRESSURE_ADVANCE ADVANCE=0.050
{endif}"#
    });
    let text = prepare(cfg).unwrap().simulation_gcode();
    assert_eq!(text.matches("M572 D0 S0.1\n").count(), 1);
    assert!(text.contains("SET_PRESSURE_ADVANCE ADVANCE=0.050\n"));
    for value in ["1/0", "3.0", "extrusion_role", "true"] {
        let block = format!(
            "{{if layer_num == 2 && extrusion_role == \"ExternalPerimeter\"}}\nM900 K{{{value}}}\n{{endif}}"
        );
        let err = prepare(json!({"filament_change_extrusion_role_gcode":[block]})).unwrap_err();
        assert!(
            err.contains("filament_change_extrusion_role_gcode, strato 2"),
            "{err}"
        );
        assert!(err.contains("ExternalPerimeter"), "{err}");
    }
}

#[test]
fn unsupported_role_blocks_remain_inactive_independently_of_other_hooks() {
    for invalid in [
        "G92 E0",
        "M900 K1 G28",
        "M900 K{2} X1",
        "M118 [max_layer_z]",
        "M117 [extruded_weight_total]",
        "M117 [curr_accumulated_mass]",
        "M117 {extrusion_role[0]}",
        "{if extrusion_role == \"MadeUp\"}\nM117 x\n{endif}",
    ] {
        let cfg = json!({
            "layer_change_gcode":"; [extrusion_role]",
            "change_extrusion_role_gcode":format!("M117 SKIP\n{invalid}"),
            "process_change_extrusion_role_gcode":"M118 OK {extrusion_role}"
        });
        let mut s = SETTINGS;
        let (mut p, mut w) = (Process::default(), WallSettings::default());
        let profile = Profile::from_json(&cfg.to_string()).unwrap();
        let (m, mut inactive) = profile.apply(&mut s, &mut p, &mut w).unwrap();
        inactive.sort();
        assert_eq!(
            inactive,
            ["change_extrusion_role_gcode", "layer_change_gcode"],
            "{invalid}"
        );
        assert_eq!(serde_json::from_str::<Value>(&profile.json()).unwrap(), cfg);
        let code = Job::prepare_profile(&support::stock(2., false), s, p, w, m)
            .unwrap()
            .simulation_gcode();
        assert!(code.contains("M118 OK ExternalPerimeter"));
        assert!(!code.contains("M117 SKIP"));
    }
    assert!(apply(json!({"filament_change_extrusion_role_gcode":["M117 0","M117 1"]})).is_err());
}

#[test]
fn bridge_support_ring_is_chained_with_the_sparse_path_before_trimming() {
    use orca_rust_core::job::Role;
    for (angle, top, sparse_first) in [
        (0, 2, true),
        (0, 3, false),
        (45, 2, true),
        (90, 2, false),
        (90, 3, true),
    ] {
        let mut lengths = Vec::new();
        for gap in ["0%", "10%"] {
            let mut cfg: Value =
                serde_json::from_str(include_str!("../examples/roles.json")).unwrap();
            cfg["infill_direction"] = json!(angle);
            cfg["top_shell_layers"] = json!(top);
            cfg["seam_gap"] = json!(gap);
            cfg["seam_position"] = json!("aligned");
            let job = prepare(cfg).unwrap();
            let paths = &job.layers()[9 - top].moves;
            assert!(paths.windows(2).all(|p| p[0].to == p[1].from));
            let dense = paths.iter().position(|m| m.role == Role::Solid).unwrap();
            let sparse = paths.iter().position(|m| m.role == Role::Sparse).unwrap();
            assert_eq!(sparse < dense, sparse_first, "{angle} {top} {gap}");
            let length = paths
                .iter()
                .filter(|m| m.role == Role::Solid)
                .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
                .sum::<f64>();
            lengths.push(length);
            if sparse_first && angle == 0 {
                let approach = &paths[dense - 1];
                assert_eq!(approach.role, Role::Travel);
                assert!((approach.to[0] - approach.from[0]).abs() < 1e-6);
                assert!((approach.to[1] - approach.from[1]).abs() < 0.18);
            }
        }
        assert!((lengths[0] - lengths[1] - 0.04).abs() < 1e-6);
    }
}
