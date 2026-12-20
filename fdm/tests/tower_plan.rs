use orca_rust_core::job::gcode::Estimate;
use serde_json::{Value, json};

fn report(mut cfg: Value, code: &str) -> Value {
    cfg["enable_prime_tower"] = json!(true);
    if cfg.get("filament_map").is_none() {
        cfg["filament_map"] = json!([1, 1]);
    }
    Estimate::transitions(&cfg, code).unwrap()
}

fn close(x: &Value, y: f64) {
    assert!((x.as_f64().unwrap() - y).abs() < 1e-6, "{x} vs {y}");
}

#[test]
fn shared_preview_spacing_and_extrusion_are_independent() {
    let mut cfg = json!({"wipe_tower_wall_type":"rectangle","wipe_tower_extra_flow":"125%",
        "wipe_tower_extra_spacing":"150%","wipe_tower_max_purge_speed":24,"initial_layer_speed":30,
        "flush_volumes_matrix":[0,560,80,0],"flush_multiplier":0.5,"wipe_tower_bridging":9.5});
    let code = "T0\nT1\nT0";
    let x = report(cfg.clone(), code);
    let p = &x["tower_plan"];
    close(&x["tower_preview_mm3"], 192.);
    close(&p["depth_mm"], 16.);
    close(&p["initial_pitch_mm"], 0.625);
    close(&p["pitch_mm"], 0.9375);
    assert_eq!(p["wall_target_mm_s"], 24.);
    assert_eq!(p["first_target_mm_s"], 30.);
    assert_eq!(p["sparse_grid"]["intervals"], 7.);
    cfg["wipe_tower_wall_type"] = json!("rib");
    cfg["wipe_tower_rib_width"] = json!(2);
    let p = &report(cfg.clone(), code)["tower_plan"];
    close(&p["body_width_mm"], (192_f64 * 1.5 / 0.2).sqrt());
    close(
        &p["width_mm"],
        p["body_width_mm"].as_f64().unwrap() + 2_f64.sqrt(),
    );
    cfg["wipe_tower_extra_flow"] = json!("200%");
    assert_eq!(report(cfg, code)["tower_plan"]["width_mm"], p["width_mm"]);
}

#[test]
fn type1_rounds_blocks_by_adhesion_and_charges_the_longest_head_change() {
    let code = "T0\nT1";
    let mut cfg = json!({"wipe_tower_type":"type1","wipe_tower_wall_type":"rectangle",
        "prime_tower_infill_gap":150,"filament_prime_volume":[45,60],
        "prime_tower_flat_ironing":1,"prime_tower_enable_framework":1,
        "wipe_tower_extra_flow":200,"wipe_tower_max_purge_speed":20});
    let a = report(cfg.clone(), code);
    let p = &a["tower_plan"];
    // 60 mm³ needs 12 rows, while 45 mm³ needs 9. In one block
    // the smaller volume is omitted once for the initial filament.
    close(&p["depth_mm"], 0.5 + 12. * 0.75);
    assert_eq!(p["first_target_mm_s"], 20.);
    assert_eq!(p["constant_blocks"], true);
    assert_eq!(p["line_width_mm"], 0.5);
    assert_eq!(
        a["selections"][1]["change"]["tower_change"]["entry_ironing_area_mm2"],
        4.
    );
    cfg["filament_adhesiveness_category"] = json!([0, 1]);
    close(
        &report(cfg.clone(), code)["tower_plan"]["depth_mm"],
        0.5 + 21. * 0.75,
    );
    cfg["filament_map"] = json!([1, 2]);
    cfg["filament_change_length"] = json!([2, 10]);
    cfg["prime_tower_skip_points"] = json!(false);
    let b = report(cfg, code);
    close(&b["tower_plan"]["depth_mm"], 0.5 + 21. * 0.75 + 3. * 1.25);
    assert_eq!(
        b["selections"][1]["change"]["tower_change"]["entry_ironing_area_mm2"],
        0.
    );
}

#[test]
fn compact_or_merge_variable_height_sparse_runs_but_keep_the_first_layer() {
    let code = "T0\n;LAYER_CHANGE\n;HEIGHT:0.1\n;LAYER_CHANGE\n;HEIGHT:0.15\n;HEIGHT:0.7\n;LAYER_CHANGE\n;HEIGHT:0.15\n;LAYER_CHANGE\n;HEIGHT:0.2\nT1\n;LAYER_CHANGE";
    let mut cfg = json!({"wipe_tower_sparse_layers_combination":true});
    let p = &report(cfg.clone(), code)["tower_plan"];
    let rows = p["layers"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["action"], "sparse");
    assert_eq!(rows[1]["action"], "combine");
    close(&rows[2]["print_height_mm"], 0.3);
    close(&rows[3]["tower_z_mm"], 0.6);
    cfg["max_layer_height"] = json!(0.29995);
    assert_eq!(
        report(cfg.clone(), code)["tower_plan"]["layers"][1]["action"],
        "combine"
    );
    cfg["max_layer_height"] = json!(0.29);
    assert_eq!(
        report(cfg.clone(), code)["tower_plan"]["layers"][1]["action"],
        "sparse"
    );
    cfg["wipe_tower_no_sparse_layers"] = json!(true);
    let p = &report(cfg.clone(), code)["tower_plan"];
    assert_eq!(p["sparse_policy"], "skip");
    assert_eq!(p["layers"][0]["action"], "skip");
    close(&p["layers"][3]["tower_z_mm"], 0.2);
    for key in ["timelapse_type", "enable_wrapping_detection"] {
        let mut v = cfg.clone();
        v[key] = json!(1);
        let p = &report(v, code)["tower_plan"];
        assert_eq!(p["sparse_policy"], "print");
        assert_eq!(p["layers"].as_array().unwrap().len(), 5);
    }
}

#[test]
fn contact_purge_converts_input_length_and_cools_to_the_right_layer_target() {
    let mut cfg = json!({"filament_map":[1,2],"filament_diameter":[1.75,2.],
        "nozzle_temperature":[210,220],"nozzle_temperature_initial_layer":[215,225],
        "enable_tower_interface_features":1,"wait_for_temp_on_wipe_tower":1,
        "tool_change_on_wipe_tower":1,"filament_tower_interface_print_temp":[-1,245],
        "nozzle_temperature_range_high":[248,250],"filament_tower_interface_purge_volume":[4,10],
        "filament_tower_interface_pre_extrusion_length":[0,0.5],"high_current_on_filament_swap":true});
    let code = "T0\n;LAYER_CHANGE\nT1\n;LAYER_CHANGE\nT0";
    let r = report(cfg.clone(), code);
    let c = &r["selections"][1]["change"]["tower_change"];
    assert_eq!(c["travel_before_selection"], true);
    assert_eq!(c["wait_beside_tower_c"], 245);
    assert_eq!(c["restore_base_c"], 225);
    assert_eq!(r["tower_plan"]["layers"][1]["fill_target_mm_s"], 20.);
    assert_eq!(c["restore_phase"], "after");
    close(
        &c["pre_extrusion"]["volume_mm3"],
        std::f64::consts::FRAC_PI_2,
    );
    close(&c["interface_extra_mm3"], 10. * std::f64::consts::PI);
    let back = &r["selections"][2]["change"]["tower_change"];
    assert_eq!(back["interface_target_c"], 248);
    assert_eq!(back["restore_base_c"], 210);
    assert!(back["pre_extrusion"].is_null());
    assert!(r["tower_plan"]["swap_current_ma"].is_null());
    assert_eq!(r["seconds"], 0.);
    cfg["filament_map"] = json!([1, 1]);
    cfg["enable_tower_interface_cooldown_during_tower"] = json!(true);
    let r = report(cfg.clone(), code);
    assert!(r["selections"][1]["change"]["tower_change"]["wait_beside_tower_c"].is_null());
    assert_eq!(
        r["selections"][1]["change"]["tower_change"]["restore_phase"],
        "during"
    );
    assert_eq!(r["tower_plan"]["swap_current_ma"], json!([750, 550]));
    cfg["gcode_flavor"] = json!("klipper");
    assert!(report(cfg, code)["tower_plan"]["swap_current_ma"].is_null());
}

#[test]
fn wall_selection_and_marker_indices_do_not_create_moves_or_synthetic_layers() {
    let mut cfg =
        json!({"filament_map":[1,1,1],"filament_soluble":[0,1,1],"wipe_tower_wall_type":"cone"});
    let code = "T0\n;LAYER:0\nT1\n;LAYER:999999999\nT0";
    let p = &report(cfg.clone(), code)["tower_plan"];
    assert_eq!(p["wall_candidates"], json!([0]));
    assert_eq!(p["entry_gaps"], false);
    assert_eq!(p["layers"].as_array().unwrap().len(), 2);
    cfg["wipe_tower_filament"] = json!(3);
    let r = report(cfg, code);
    assert_eq!(r["tower_plan"]["wall_candidates"], json!([2]));
    assert_eq!(r["selections"].as_array().unwrap().len(), 3);
    assert!(report(json!({}), "T0")["tower_plan"].is_null());
}

#[test]
fn rejects_impossible_tower_inputs() {
    for mut cfg in [
        json!({"wipe_tower_extra_spacing":"99%"}),
        json!({"wipe_tower_extra_flow":"301%"}),
        json!({"prime_tower_infill_gap":"140%%"}),
        json!({"filament_tower_interface_print_temp":-2}),
        json!({"wipe_tower_filament":3}),
        json!({"wipe_tower_max_purge_speed":9}),
        json!({"nozzle_diameter":0}),
        json!({"max_layer_height":[0.2,0.3]}),
        json!({"filament_map":[1,1,1],"wipe_tower_filament":3,"filament_is_mixed":[0,0,1]}),
    ] {
        cfg["enable_prime_tower"] = json!(true);
        if cfg.get("filament_map").is_none() {
            cfg["filament_map"] = json!([1, 1]);
        }
        assert!(Estimate::transitions(&cfg, "T0\nT1").is_err(), "{cfg}");
    }
}
