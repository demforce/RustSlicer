mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};
use std::path::Path;

fn prepare(data: Value) -> Result<Job, String> {
    let mut settings = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        position: [10., 10.],
        height: 0.2,
        width: 0.4,
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (motion, inactive) =
        Profile::from_json(&data.to_string())?.apply(&mut settings, &mut p, &mut w)?;
    if !inactive.is_empty() {
        return Err(format!("inactive: {inactive:?}"));
    }
    Job::prepare_profile(&support::stock(2., false), settings, p, w, motion)
}
#[test]
fn export_name_and_time_use_real_statistics() {
    let job=prepare(json!({
        "filename_format":"{input_filename_base}_{filament_type[initial_tool]}_{filament_name}_{layer_height}_{print_time}_{total_cost}.gcode",
        "filament_type":"PETG","filament_settings_id":"Blue@Desk","time_cost":12,
        "filament_cost":25,"filament_density":1.27
    })).unwrap();
    let t = job.estimate();
    assert!(t.seconds > 0. && t.seconds < 3600.);
    assert_eq!(t.layers.len(), job.layers().len());
    assert!((t.layers.iter().sum::<f64>() - t.seconds).abs() < 1e-6);
    assert!((t.total_cost - job.usage().cost - t.seconds / 300.).abs() < 1e-8);
    let name = job
        .suggested_filename(Path::new("/a/box.test.stl"))
        .unwrap();
    assert!(
        name.starts_with(&format!("box.test_PETG_Blue_0.2_{}_", t.short_time())),
        "{name}"
    );
    assert!(name.ends_with(".gcode"));
    assert!(job.simulation_gcode().contains("; total cost = "));
}
#[test]
fn filenames_are_single_portable_components() {
    for source in [
        "../bad.gcode",
        "D:\\dir\\a",
        "{printer_model}",
        "{unknown_key}",
        "CON.gcode",
        "{filament_type[1]}",
        "file.exe",
        "[broken",
        "{unclosed",
    ] {
        let result = prepare(json!({"filename_format":source,"printer_model":"../unsafe"}))
            .and_then(|job| job.suggested_filename(Path::new("x.stl")));
        assert!(result.is_err(), "{source}");
    }
    let job=prepare(json!({"filename_format":"{if plate_name==\"\" then input_filename_base+\"_plate\" else plate_name endif}{\"(\"+plate_number+\")\"}_{filament_type[initial_tool]}"})).unwrap();
    assert_eq!(
        job.suggested_filename(Path::new("cubo.stl")).unwrap(),
        "cubo_plate(01)_PLA.gcode"
    );
}
#[test]
fn explicit_progress_works_with_numbering_and_user_hooks() {
    let mut cfg = json!({"disable_m73":0,"gcode_add_line_number":1,"layer_change_gcode":"M73 L{layer_num+1}"});
    let code = prepare(cfg.clone()).unwrap().simulation_gcode();
    assert!(code.matches(" M73 P").count() > 11);
    assert!(code.contains(" M73 P0 R") && code.contains(" M73 P100 R0\n"));
    for (i, line) in code.lines().enumerate() {
        assert!(line.starts_with(&format!("N{} ", i + 1)))
    }
    cfg["disable_m73"] = json!(true);
    let off = prepare(cfg).unwrap().simulation_gcode();
    assert!(!off.contains(" M73 P"));
    assert!(off.contains(" M73 L1\n"));
    assert!(
        !prepare(json!({}))
            .unwrap()
            .simulation_gcode()
            .contains("M73 P")
    );
}
#[test]
fn layers_and_power_commands_are_explicit() {
    let mut cfg = json!({
        "gcode_flavor":"marlin2","enable_power_loss_recovery":"enable",
        "machine_pause_gcode":"M117 stop {layer_num+1}\nM25","pause_layers":[2,6],
        "template_custom_gcode":"M118 test {layer_z}","custom_gcode_layers":[3]
    });
    let code = prepare(cfg.clone()).unwrap().simulation_gcode();
    assert_eq!(code.matches("M25\n").count(), 2);
    assert_eq!(code.matches("M413 S1").count(), 1);
    assert_eq!(code.matches("M413 S0").count(), 1);
    assert!(code.find(";LAYER:1\n").unwrap() < code.find("M413 S1").unwrap());
    assert!(code.contains("M117 stop 6\nM25\n"));
    assert!(code.contains("M118 test 0.6\n"));
    cfg["pause_layers"] = json!([11]);
    assert!(prepare(cfg.clone()).is_err());
    cfg["pause_layers"] = json!([1]);
    cfg["machine_pause_gcode"] = json!("G1 X900");
    assert!(prepare(cfg).is_err());
}

#[test]
fn explicit_bambu_scan_and_recovery_only_on_matching_printers() {
    let mut cfg = json!({"enable_power_loss_recovery":"disable","scan_first_layer":true,"printer_settings_id":"Bambu Lab P1S","gcode_flavor":"klipper"});
    let code = prepare(cfg.clone()).unwrap().simulation_gcode();
    assert_eq!(code.matches("M1003 S0").count(), 1);
    assert_eq!(code.matches("M976 S1 P1").count(), 1);
    assert!(code.find("M976 S1 P1").unwrap() > code.find(";LAYER:1\n").unwrap());
    cfg["printer_model"] = json!("Other");
    let other = prepare(cfg).unwrap().simulation_gcode();
    assert!(!other.contains("M1003") && !other.contains("M413") && !other.contains("M976"));
}

#[test]
fn reject_invalid_schedules_rates_and_incomplete_events() {
    for v in [
        json!([0]),
        json!([1, 1]),
        json!("-2"),
        json!("2,"),
        json!(false),
    ] {
        assert!(prepare(json!({"machine_pause_gcode":"M0","pause_layers":v})).is_err());
    }
    for cfg in [
        json!({"time_cost":-1}),
        json!({"machine_min_travel_rate":[]}),
        json!({"machine_min_extruding_rate":[0,-1]}),
        json!({"custom_gcode_layers":1}),
        json!({"enable_power_loss_recovery":"skip"}),
    ] {
        assert!(prepare(cfg).is_err());
    }
    let job =
        prepare(json!({"machine_pause_gcode":"M25","template_custom_gcode":"M118 test"})).unwrap();
    assert!(!job.simulation_gcode().contains("M25"));
    assert!(!job.simulation_gcode().contains("M118 test"));
}
#[test]
fn normal_mode_minima_affect_duration_without_rewriting_feed() {
    let base = prepare(json!({})).unwrap();
    for key in ["machine_min_travel_rate", "machine_min_extruding_rate"] {
        let capped = prepare(json!({key:[400,0]})).unwrap();
        assert_eq!(base.simulation_gcode(), capped.simulation_gcode());
        assert!(capped.estimate().seconds < base.estimate().seconds, "{key}");
    }
}

#[test]
fn scheduled_messages_use_the_same_layer_load_as_regular_hooks() {
    let job=prepare(json!({"filament_density":1.24, "custom_gcode_layers":"2,3","template_custom_gcode":"M118 {extruded_weight_total}"})).unwrap();
    let code = job.simulation_gcode();
    let loads: Vec<f64> = code
        .lines()
        .filter_map(|line| line.strip_prefix("M118 ")?.parse().ok())
        .collect();
    assert_eq!(loads.len(), 2);
    assert!(loads[1] > loads[0] && loads[0] > 0.);
}

#[test]
fn explicit_first_selection_charges_only_one_load() {
    let mut profile = json!({"machine_load_filament_time":"12.5","machine_unload_filament_time":30,
        "machine_tool_change_time":20,"machine_hotend_change_time":17,"machine_prepare_compensation_time":360,
        "time_cost":36});
    let base = prepare(profile.clone()).unwrap();
    profile["machine_start_gcode"] = json!("T0 ; first");
    profile["layer_change_gcode"] = json!(
        "T0\n; TIME {machine_load_filament_time} {standby_temperature_delta} {filament_preheat_temperature_delta[0]}"
    );
    let job = prepare(profile.clone()).unwrap();
    let code = job.simulation_gcode();
    assert_eq!(
        code.lines().filter(|l| l.starts_with("T0")).count(),
        job.layers().len() + 1
    );
    assert!(code.contains("; TIME 12.5 -5 0"));
    let (a, b) = (base.estimate(), job.estimate());
    assert!((b.seconds - a.seconds - 12.5).abs() < 1e-6);
    assert!((b.layers[0] - a.layers[0] - 12.5).abs() < 1e-6);
    assert!((b.total_cost - a.total_cost - 0.125).abs() < 1e-6);
    assert_eq!(a.layers[1..], b.layers[1..]);
    for cmd in ["T1", "T0 X1", "T{layer_num}"] {
        profile["machine_start_gcode"] = json!(cmd);
        assert!(prepare(profile.clone()).is_err());
    }
}

#[test]
fn thermal_template_limits_and_nullable_delta() {
    for (key, bad) in [
        ("machine_tool_change_time", json!(-1)),
        ("machine_load_filament_time", json!(-0.1)),
        ("preheat_time", json!(120.1)),
        ("preheat_time", json!(-1)),
        ("preheat_steps", json!(0)),
        ("preheat_steps", json!(11)),
        ("preheat_steps", json!(1.5)),
        ("standby_temperature_delta", json!(-1501)),
        ("standby_temperature_delta", json!(1501)),
        ("filament_preheat_temperature_delta", json!("NaN")),
        ("ooze_prevention", json!(2)),
        ("enable_pre_heating", json!("yes")),
    ] {
        assert!(prepare(json!({key:bad})).is_err(), "{key}");
    }
    let job=prepare(json!({"preheat_steps":10,"preheat_time":120,"filament_preheat_temperature_delta":["nil"],
        "standby_temperature_delta":-1500,"layer_change_gcode":"; OUTPUT {preheat_steps} {preheat_time} {filament_preheat_temperature_delta[0]} {standby_temperature_delta}"})).unwrap();
    assert!(job.simulation_gcode().contains("; OUTPUT 10 120 0 -1500"));
}

#[test]
fn cut_and_flush_macros_resolve_filament_overrides_and_limits() {
    let mut cfg = json!({"enable_long_retraction_when_cut":2,"long_retractions_when_cut":1,
        "retraction_distances_when_cut":14,"filament_long_retractions_when_cut":"nil",
        "filament_retraction_distances_when_cut":12,"filament_retract_restart_extra_toolchange":-0.5,
        "filament_max_volumetric_speed":15,"prime_volume_mode":"Fast","filament_flush_temp_fast":238,
        "layer_change_gcode":"; OUTPUT {long_retraction_when_cut} {retraction_distance_when_cut} {retract_restart_extra_toolchange[0]} {flush_temperatures[0]} {flush_volumetric_speeds[0]}"});
    assert!(
        prepare(cfg.clone())
            .unwrap()
            .simulation_gcode()
            .contains("; OUTPUT true 12 -0.5 238 15")
    );
    cfg["enable_long_retraction_when_cut"] = json!(1);
    assert!(
        prepare(cfg)
            .unwrap()
            .simulation_gcode()
            .contains("; OUTPUT true 14 -0.5 238 15")
    );
    for profile in [
        json!({"flush_volumes_matrix":[0,100,100]}),
        json!({"flush_multiplier":-1}),
        json!({"wiping_volumes_extruders":[1]}),
        json!({"retraction_distances_when_cut":0}),
        json!({"retraction_distances_when_cut":28}),
        json!({"retraction_distances_when_ec":11}),
        json!({"filament_flush_volumetric_speed":201}),
        json!({"prime_volume":0}),
    ] {
        assert!(prepare(profile.clone()).is_err(), "{profile}");
    }
}

#[test]
fn tower_percentages_are_numeric_in_macros_but_keep_units_in_the_footer() {
    let job=prepare(json!({"wipe_tower_extra_spacing":"135.5%", "wipe_tower_extra_flow":125,
        "prime_tower_infill_gap":"200%", "prime_tower_fillet_wall":false,"wipe_tower_extruder":1,
        "layer_change_gcode":"; OUTPUT {wipe_tower_extra_spacing} {wipe_tower_extra_flow} {prime_tower_infill_gap} {wipe_tower_fillet_wall} {wipe_tower_filament}"})).unwrap();
    let code = job.simulation_gcode();
    assert!(code.contains("; OUTPUT 135.5 125 200 false 1"));
    assert!(code.contains("; wipe_tower_extra_spacing = 135.5%"));
    assert!(code.contains("; wipe_tower_extra_flow = 125%"));
    assert!(code.contains("; prime_tower_infill_gap = 200%"));
}

#[test]
fn sequence_vectors_survive_template_expansion_and_profile_export() {
    let job=prepare(json!({"first_layer_print_sequence":"2,1","other_layers_print_sequence":[3,6,2,1],
        "other_layers_print_sequence_nums":1,"support_fast_purge_mode":true,
        "layer_change_gcode":"; TEST {first_layer_print_sequence[1]} {other_layers_print_sequence[2]} {support_fast_purge_mode}"})).unwrap();
    let code = job.simulation_gcode();
    assert_eq!(code.matches("; TEST 1 2 true").count(), 10);
    assert!(code.contains("; other_layers_print_sequence = 3,6,2,1"));
    assert!(!code.contains("; support_fast_purge_mode = "));
}

#[test]
fn whole_path_credits_respect_reserves_and_leave_sliced_job_unchanged() {
    let job = prepare(json!({"gcode_flavor":"klipper","exclude_object":true,
        "wall_loops":2,"sparse_infill_density":"20%","top_shell_layers":0,"bottom_shell_layers":0}))
    .unwrap();
    let before = job.simulation_gcode();
    let mut cfg = json!({"filament_map":[1,1],"outer_wall_filament_id":2,
        "enable_prime_tower":true,"single_extruder_multi_material":true,
        "toolchange_ordering":"cyclic","toolchange_cyclic_order":"2,1","flush_into_infill":true,
        "support_object_skip_flush":true,"wipe_tower_type":"type2","purge_in_prime_tower":true,
        "flush_multiplier":1,"flush_volumes_matrix":[0,15.1,15.1,0]});
    let report = job.material_plan(&cfg).unwrap();
    assert!(report["credited_mm3"].as_f64().unwrap() > 0.);
    let mut total = 0.;
    let mut rounded = false;
    for layer in report["layers"].as_array().unwrap() {
        let mut seen = std::collections::BTreeSet::new();
        total += layer["model_mm3_by_slot"]
            .as_object()
            .unwrap()
            .values()
            .map(|x| x.as_f64().unwrap())
            .sum::<f64>();
        for change in layer["selections"].as_array().unwrap() {
            assert_eq!(change["object_mask"], "AQAAAAAAAAA=");
            let credit = change["credited_mm3"].as_f64().unwrap();
            assert!(credit <= 0.100001);
            rounded |= change["assigned_mm3"].as_f64().unwrap() > credit;
            for path in change["paths"].as_array().unwrap() {
                assert!(seen.insert(path["first_move"].as_u64().unwrap()));
                assert_eq!(path["role"], "Sparse infill");
            }
        }
    }
    assert!(rounded);
    assert!((total - job.usage().volume_cm3 * 1000.).abs() < 1e-6);
    assert!((total - report["model_mm3"].as_f64().unwrap()).abs() < 1e-6);
    cfg["flush_into_infill"] = json!(false);
    assert_eq!(job.material_plan(&cfg).unwrap()["credited_mm3"], 0.);
    cfg["flush_into_objects"] = json!(true);
    cfg["wipe_tower_type"] = json!("type1");
    let dedicated = job.material_plan(&cfg).unwrap();
    assert_eq!(dedicated["changes"], 0);
    assert_eq!(dedicated["credited_mm3"], 0.);
    for layer in dedicated["layers"].as_array().unwrap() {
        assert_eq!(layer["order"], json!([1]));
        assert!(layer["model_mm3_by_slot"].get("0").is_none());
    }
    cfg["flush_into_objects"] = json!(false);
    cfg["flush_into_infill"] = json!(true);
    assert!(
        job.material_plan(&cfg).unwrap()["credited_mm3"]
            .as_f64()
            .unwrap()
            > 0.
    );
    for key in ["filament_soluble", "filament_is_support"] {
        let mut blocked = cfg.clone();
        blocked[key] = json!([1, 0]);
        assert_eq!(job.material_plan(&blocked).unwrap()["credited_mm3"], 0.);
    }
    assert_eq!(before, job.simulation_gcode());
}

#[test]
fn priming_on_an_implicit_bed_uses_the_geometry_jobs_width() {
    let job=prepare(json!({"wall_loops":2,"layer_change_gcode":"; NOZZLE {extruder_nozzle_volume_type[1]} {extruder_max_nozzle_count[1]} {has_single_extruder_multi_material_priming}",
        "extruder_nozzle_volume_type":["Standard","E3D High Flow"],"extruder_max_nozzle_count":[2,null]})).unwrap();
    assert_eq!(
        job.simulation_gcode().matches("; NOZZLE 5 1 false").count(),
        10
    );
    let plan=job.material_plan(&json!({"filament_map":[1,1],"outer_wall_filament_id":2,
        "enable_prime_tower":1,"wipe_tower_type":"type2","single_extruder_multi_material_priming":1})).unwrap();
    assert_eq!(
        plan["startup"]["sections"][0]["origin_mm"],
        json!([2., 0.26])
    );
    assert_eq!(
        plan["startup"]["sections"][1]["origin_mm"],
        json!([47., 0.26])
    );
}

#[test]
fn cutter_route_is_padded_around_the_print_and_hooks_stay_in_json() {
    let job = prepare(json!({"wall_loops":2,"start_end_points":["20x-3","12x210"],
        "bed_exclude_area":["0x0","4x0","4x7","0x7"],
        "change_filament_gcode":["G1 X900\nT[next_extruder]"]}))
    .unwrap();
    let mut cfg = json!({"filament_map":[1,1],"outer_wall_filament_id":2});
    let plan = job.material_plan(&cfg).unwrap();
    assert_eq!(
        plan["travel_points_mm"],
        json!([[20., 9.], [8., 9.], [8., 210.]])
    );
    assert!(
        plan["change_scripts"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("G1 X900\nT")
    );
    assert!(
        !job.simulation_gcode()
            .lines()
            .any(|s| s.starts_with("G1 X900") || s.starts_with('T'))
    );
    cfg["start_end_points"] = json!("20x-3,14x210");
    assert_eq!(
        job.material_plan(&cfg).unwrap()["travel_points_mm"],
        json!([[20., 0.], [20., 0.], [20., 210.]])
    );
    cfg["start_end_points"] = json!("20x-3,12x210");
    cfg["bed_exclude_area"] = json!("0x0,4x0,4x9,0x9");
    assert_eq!(
        job.material_plan(&cfg).unwrap()["travel_points_mm"][0],
        json!([20., 0.])
    );
}

#[test]
fn historical_fields_and_derived_scarf_flag_are_readable_in_layer_hooks() {
    let job=prepare(json!({"seam_slope_type":"external","has_scarf_joint_seam":0,
        "bbl_calib_mark_logo":0,"brim_ears":1,"ironing_expansion":-100,
        "layer_change_gcode":"; TEST {bbl_calib_mark_logo} {brim_ears} {ironing_expansion} {has_scarf_joint_seam}"})).unwrap();
    let code = job.simulation_gcode();
    assert_eq!(code.matches("; TEST false true -100 true").count(), 10);
    assert!(code.contains("; has_scarf_joint_seam = 1"));
    for n in [-101, 101] {
        let g = prepare(json!({"ironing_expansion":n}))
            .unwrap()
            .simulation_gcode();
        assert!(g.contains(&format!("; ironing_expansion = {n}")));
    }
    let old = prepare(json!({"brim_ears":1,"ironing_expansion":100})).unwrap();
    assert_eq!(
        old.usage().length,
        prepare(json!({})).unwrap().usage().length
    );
}

#[test]
fn custom_bed_paths_survive_templates_without_loading_any_assets() {
    let custom = json!({"bed_custom_texture":"images/Test Bed.svg","bed_custom_model":r"C:\Test\plate.STL",
        "layer_change_gcode":"; PLATE {bed_custom_texture}|{bed_custom_model}"});
    let code = prepare(custom).unwrap().simulation_gcode();
    assert_eq!(
        code.matches(r"; PLATE images/Test Bed.svg|C:\Test\plate.STL")
            .count(),
        10
    );
    assert!(code.contains(r"; bed_custom_model = C:\\Test\\plate.STL"));
    let plain = prepare(json!({})).unwrap().simulation_gcode();
    let skipped=prepare(json!({"bed_custom_texture":"bad.jpg","bed_custom_model":"missing.stl","gcode_skip_config_block":1})).unwrap().simulation_gcode();
    assert_eq!(plain, skipped);
    for value in [
        json!("a\nb"),
        json!(true),
        json!(["one", "two"]),
        json!("a".repeat(4097)),
    ] {
        assert!(prepare(json!({"bed_custom_texture":value})).is_err());
    }
}

#[test]
fn decorative_mesh_can_be_open_but_cannot_be_used_for_slicing() {
    use orca_rust_core::mesh::Mesh;
    let data = "solid bed\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 10 0 0\nvertex 0 20 0\nendloop\nendfacet\nendsolid bed";
    assert!(Mesh::from_stl(data.as_bytes()).is_err());
    assert_eq!(Mesh::display_stl(data.as_bytes()).unwrap().len(), 1);
    assert!(Mesh::display_stl(data.replace("10", "NaN").as_bytes()).is_err());
    assert!(Mesh::display_stl(&[0; 84]).is_err());
}
