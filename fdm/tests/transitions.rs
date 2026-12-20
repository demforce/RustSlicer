use orca_rust_core::job::gcode::Estimate;
use serde_json::json;

#[test]
fn remembers_each_parked_filament_and_accounts_for_explicit_unload() {
    let config = json!({"filament_map":["1",1,2],"machine_load_filament_time":5,
        "machine_unload_filament_time":7,"machine_tool_change_time":13});
    let report = Estimate::transitions(
        &config,
        ";T2\nM104 T0 S200\nT0\n T0;duplicate\nT2\nT0\nT2\nT1\nM702 C\nT0\nG4 P1500",
    )
    .unwrap();
    assert_eq!(report["loads"], 4);
    assert_eq!(report["unloads"], 1);
    assert_eq!(report["filament_changes"], 2);
    assert_eq!(report["extruder_changes"], 4);
    assert_eq!(report["transition_s"], 79.);
    assert_eq!(report["seconds"], 80.5);
    let events = report["selections"].as_array().unwrap();
    assert_eq!(events.len(), 6);
    assert_eq!(events[0]["line"], 3);
    assert_eq!(events[2]["duration_s"], 13.);
    assert_eq!(events[4]["duration_s"], 25.);
}

#[test]
fn separate_preheat_steps_stop_at_start_and_previous_selection() {
    let mut config = json!({"filament_map":[1,2],"nozzle_temperature_initial_layer":[220,225],
        "nozzle_temperature":[200,205],"ooze_prevention":true,"preheat_time":6,"preheat_steps":3,
        "idle_temperature":[0,160],"standby_temperature_delta":-8});
    let code = "T0\nG4 P5000\nG29\n;LAYER_CHANGE\nG4 P1000\nG4 P2000\nG4 P2000\nG4 P2000\nT1\n;LAYER_CHANGE\nG4 P1000\nG4 P2000\nT0\nG4 P1000\nT1";
    let r = Estimate::transitions(&config, code).unwrap();
    let s = &r["selections"];
    assert_eq!(
        s[1]["preheat"],
        json!([{"at_s":266.,"lead_s":6.,"temperature_c":225},{"at_s":268.,"lead_s":4.,"temperature_c":225},{"at_s":270.,"lead_s":2.,"temperature_c":225}])
    );
    assert_eq!(s[1]["standby_c"], 212);
    assert_eq!(s[2]["standby_c"], 160);
    assert_eq!(s[2]["preheat"][0]["temperature_c"], 200);
    assert_eq!(s[3]["standby_c"], 0);
    config["single_extruder_multi_material"] = json!(1);
    let r = Estimate::transitions(&config, code).unwrap();
    assert!(r["selections"][1].get("standby_c").is_none());
    assert_eq!(r["selections"][1]["preheat"], json!([]));
}

#[test]
fn full_idle_window_uses_rates_and_new_filament_target() {
    let mut config = json!({"filament_map":[1,2,1],"enable_pre_heating":true,"hotend_heating_rate":[2,1],
        "hotend_cooling_rate":[2,1],"nozzle_temperature":[200,225,220],"filament_preheat_temperature_delta":[0,"nil",10]});
    let code = "T0\nT1\nG4 P3500\nG4 P500\nG4 P8000\nT2";
    let r = Estimate::transitions(&config, code).unwrap();
    assert_eq!(
        r["selections"][2]["idle_cycle"],
        json!({"cool_at_s":0.,"cool_to_c":193,"heat_at_s":3.5,"heat_to_c":210})
    );
    assert_eq!(r["seconds"], 12.);
    config["hotend_heating_rate"] = json!(0);
    let r = Estimate::transitions(&config, code).unwrap();
    assert!(r["selections"][2]["idle_cycle"].is_null());
}

#[test]
fn rejects_missing_slots_and_inconsistent_columns() {
    for profile in [
        json!({"filament_map":[1,0]}),
        json!({"filament_map":[1,2],"idle_temperature":[1,2,3]}),
        json!({"filament_map":[1,2],"nozzle_temperature":[-1,200]}),
        json!({"filament_map":[]}),
        json!({}),
    ] {
        assert!(Estimate::transitions(&profile, "T1").is_err());
    }
}

#[test]
fn consecutive_selections_share_backtrace_cursor_but_each_costs_time() {
    let config = json!({"filament_map":[1,1],"single_extruder_multi_material":false,
        "ooze_prevention":true,"machine_load_filament_time":5,"preheat_time":2});
    let code = "T0\nG4 P3000\nG4 P2000\nT1\nT0";
    let r = Estimate::transitions(&config, code).unwrap();
    let s = &r["selections"];
    assert_eq!(s[1]["preheat"][0]["at_s"], 8.);
    assert_eq!(s[2]["preheat"], s[1]["preheat"]);
    assert_eq!(s[2]["preheat"][0]["lead_s"], 2.);
    assert_eq!(s[2]["at_s"], 15.);
    assert_eq!(r["seconds"], 20.);
    assert!(Estimate::transitions(&config, "N123 T0").is_err());
}

#[test]
fn transport_uses_outgoing_cooling_and_incoming_load_without_double_counting() {
    let config = json!({"filament_map":[1,1],"enable_prime_tower":true,
        "filament_cooling_moves":[2,0],"filament_cooling_initial_speed":2,"filament_cooling_final_speed":5,
        "filament_stamping_distance":6,"filament_stamping_loading_speed":10,
        "filament_loading_speed_start":[5,6],"filament_toolchange_delay":[3.5,0],
        "filament_ramming_parameters":["120 100 8 4| 0 8 1 4","110 120 10"]});
    let report = Estimate::transitions(&config, "T0\nG4 S3.5\nT1\nT0\nT1").unwrap();
    assert_eq!(report["exchanges"].as_object().unwrap().len(), 2);
    assert_eq!(report["seconds"], 3.5);
    let plan = &report["exchanges"]["0->1"];
    assert_eq!(plan["ramming_mm3"], 3.);
    assert_eq!(plan["ramming_s"], 0.5);
    let stages = plan["stages"].as_array().unwrap();
    let moves: Vec<_> = stages
        .iter()
        .filter(|v| v["phase"] == "cool")
        .map(|v| v["speed_mm_s"].as_f64().unwrap())
        .collect();
    assert_eq!(moves, [2., 3., 4., 5.]);
    let e: Vec<_> = stages.iter().map(|v| v["e_mm"].as_f64().unwrap()).collect();
    assert_eq!(&e[6..9], &[3.5, 5., -8.5]);
    assert!((e.iter().sum::<f64>() + 2.).abs() < 1e-8);
    assert_eq!(stages[stages.len() - 3]["seconds"], 3.);
    assert_eq!(
        report["exchanges"]["1->0"]["stages"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
}

#[test]
fn multi_head_ramming_requires_positive_flow_and_tower() {
    let mut profile = json!({"filament_map":[1,2],"filament_multitool_ramming":true,
        "filament_multitool_ramming_flow":[12,0],"filament_multitool_ramming_volume":18});
    let code = "T0\nT1\nT0";
    let r = Estimate::transitions(&profile, code).unwrap();
    assert_eq!(r["exchanges"], json!({}));
    profile["enable_prime_tower"] = json!(true);
    let r = Estimate::transitions(&profile, code).unwrap();
    assert_eq!(r["exchanges"]["0->1"]["ramming_s"], 1.5);
    assert!(r["exchanges"]["1->0"].is_null());
    assert_eq!(r["extruder_changes"], 2);
    assert_eq!(r["seconds"], 0.);
}

#[test]
fn invalid_transport_is_rejected_only_where_required() {
    let mut profile =
        json!({"filament_map":[1,1],"enable_prime_tower":1,"filament_loading_speed":0});
    assert!(Estimate::transitions(&profile, "T0\nT1").is_err());
    profile["enable_filament_ramming"] = json!(false);
    assert!(Estimate::transitions(&profile, "T0\nT1").unwrap()["exchanges"]["0->1"].is_null());
    for bad in ["120", "120 100 3|0", "0 120 2", "120 100 NaN", "120 100 -1"] {
        profile["filament_ramming_parameters"] = json!(bad);
        assert!(Estimate::transitions(&profile, "T0").is_err());
    }
    assert!(Estimate::transitions(&json!({"filament_cooling_moves":21}), "T0").is_err());
}

#[test]
fn explicit_purge_blocks_override_vectors_and_colors() {
    let mut profile = json!({"filament_map":[1,2],"filament_colour":["000000","#FFFFFF"],
        "flush_volumes_vector":"40,50,60,70","flush_volumes_matrix":[0,180,120,0,0,140,110,0]});
    let matrix =
        |p: &serde_json::Value| Estimate::flush_matrix(p).unwrap()["flush_volumes_matrix"].clone();
    assert_eq!(
        matrix(&profile),
        json!([0., 180., 120., 0., 0., 140., 110., 0.])
    );
    profile["flush_volumes_matrix"] = json!("0,180,120,0");
    assert_eq!(
        matrix(&profile),
        json!([0., 180., 120., 0., 0., 180., 120., 0.])
    );
    profile
        .as_object_mut()
        .unwrap()
        .remove("flush_volumes_matrix");
    assert_eq!(
        matrix(&profile),
        json!([0., 110., 110., 0., 0., 110., 110., 0.])
    );
    profile["flush_volumes_vector"] = json!([20, 30]);
    assert_eq!(
        matrix(&profile),
        json!([0., 50., 50., 0., 0., 50., 50., 0.])
    );
    profile
        .as_object_mut()
        .unwrap()
        .remove("flush_volumes_vector");
    profile["nozzle_flush_dataset"] = json!([0, 2]);
    assert_eq!(
        matrix(&profile),
        json!([0., 560., 80., 0., 0., 900., 120., 0.])
    );
}

#[test]
fn color_purge_respects_cut_support_and_virtual_slots() {
    let mut profile = json!({"filament_map":[1,1,1,1],"filament_colour":["000000","#545454","00000000","00AE42"],
        "filament_is_support":[0,0,1,0],"filament_is_mixed":[0,0,0,1],"nozzle_volume":60,
        "enable_long_retraction_when_cut":2,"long_retractions_when_cut":1,"retraction_distances_when_cut":14});
    let matrix =
        |p: &serde_json::Value| Estimate::flush_matrix(p).unwrap()["flush_volumes_matrix"].clone();
    assert_eq!(
        matrix(&profile),
        json!([
            0., 296., 230., 0., 120., 0., 230., 0., 700., 700., 0., 0., 0., 0., 0., 0.
        ])
    );
    profile["filament_long_retractions_when_cut"] = json!(["nil", 1, 0, 0]);
    profile["filament_retraction_distances_when_cut"] = json!(11);
    assert_eq!(matrix(&profile)[1], 262.);
    assert_eq!(matrix(&profile)[4], 93.);
    assert!(Estimate::transitions(&profile, "T0\nT3").is_err());
}

#[test]
fn change_uses_resident_material_and_outgoing_head_for_preparation() {
    let cfg = json!({"filament_map":[1,1,2,1],"filament_nozzle_map":[0,1,0,0],
        "enable_prime_tower":true,"wipe_tower_type":"type1","enable_pre_heating":true,
        "hotend_cooling_rate":[2,5],"nozzle_temperature_initial_layer":220,
        "filament_change_length":[1,2,3,4],"filament_change_length_nc":[5,6,7,8],
        "filament_pre_cooling_temperature_nc":180,"filament_pre_cooling_temperature":200,
        "filament_diameter":[1.75,1.75,1.75,2],"retract_length_toolchange":[3,4],
        "filament_retract_length_toolchange":["nil",5,"nil",7],"filament_retract_restart_extra_toolchange":-0.5,
        "flush_volumes_vector":[100,40,50,60,70,80,90,120], "flush_multiplier":[0.5,1],"grab_length":[5,0]});
    let report = Estimate::transitions(&cfg, "T0\nT1\nT2\nT3\nT0").unwrap();
    let events = &report["selections"];
    assert_eq!(
        events[1]["change"]["type1_preparation"]["change_length_mm"],
        5.
    );
    assert_eq!(events[1]["change"]["type1_preparation"]["precool_s"], 20.);
    assert_eq!(events[1]["change"]["tower_mm3"], 60.);
    assert_eq!(
        events[2]["change"]["type1_preparation"]["change_length_mm"],
        2.
    );
    let c = &events[3]["change"];
    assert_eq!(c["resident"], 0);
    assert_eq!(c["type1_preparation"]["precool_s"], 4.);
    assert_eq!(c["matrix_mm3"], 220.);
    assert_eq!(c["scaled_mm3"], 110.);
    assert_eq!(c["flush_mm3"], 100.);
    assert_eq!(c["flush_length"], 100. / std::f64::consts::PI);
    assert_eq!(c["restart_mm"], 3.5);
    assert_eq!(c["new_retract_length_toolchange"], 7.);
    assert!(events[4]["change"]["type1_preparation"].is_null());
    assert_eq!(events[4]["change"]["tower_mm3"], 45.);
    assert_eq!(report["exchanges"], json!({}));
    assert_eq!(report["seconds"], 0.);
}

#[test]
fn tower_minimum_and_flush_portions_are_independent() {
    let mut cfg = json!({"filament_map":[1,1],"enable_prime_tower":true,"wipe_tower_type":"type2",
        "prime_volume_mode":"Fast","flush_multiplier_fast":2,"flush_multiplier":1,
        "flush_volumes_matrix":[0,60,640,0],"filament_minimal_purge_on_wipe_tower":[20,90]});
    let code = "T0\nT1\nT0";
    let r = Estimate::transitions(&cfg, code).unwrap();
    assert_eq!(r["tower_preview_mm3"], 438.);
    let c = &r["selections"][1]["change"];
    assert_eq!(c["tower_mm3"], 90.);
    assert_eq!(c["flush_mm3"], 60.);
    assert_eq!(c["flush_lengths"], json!([0., 0., 0., 0.]));
    let back = &r["selections"][2]["change"];
    let quarter = back["flush_length"].as_f64().unwrap() / 4.;
    assert!(
        back["flush_lengths"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v == quarter)
    );
    cfg["wipe_tower_type"] = json!("type1");
    assert_eq!(
        Estimate::transitions(&cfg, code).unwrap()["selections"][1]["change"]["flush_mm3"],
        120.
    );
    cfg["prime_volume_mode"] = json!("Saving");
    assert_eq!(
        Estimate::transitions(&cfg, code).unwrap()["selections"][1]["change"]["tower_mm3"],
        15.
    );
}

#[test]
fn purge_rejects_malformed_profiles() {
    for profile in [
        json!({"filament_map":[1,1],"flush_volumes_matrix":[0]}),
        json!({"filament_map":[1,2],"flush_volumes_matrix":[0,42,12,0,0,9]}),
        json!({"filament_map":[1,1],"flush_multiplier":[1,2]}),
        json!({"filament_map":[1,2],"flush_volumes_vector":"30,40,50"}),
        json!({"filament_map":[1],"nozzle_flush_dataset":3}),
        json!({"filament_colour":"#ffff"}),
        json!({"flush_volumes_matrix":[]}),
        json!({"flush_volumes_vector":[-1,5]}),
        json!({"filament_map":[1,2],"filament_nozzle_map":[0,-1]}),
    ] {
        assert!(Estimate::flush_matrix(&profile).is_err(), "{profile}");
    }
}

#[test]
fn bambu_only_counts_the_first_probe_inside_a_measurement_block() {
    let c = json!({"printer_model":"Bambu Lab X1"});
    let ignored = "G29\nM622 J0\nG29\nM623\nM622 J1\nM623\nG29\nG4 S1";
    assert_eq!(Estimate::transitions(&c, ignored).unwrap()["seconds"], 1.);
    let measured = format!("{ignored}\nM622 J1\nG29\nG29\nM623\nM622 J1\nG29");
    assert_eq!(
        Estimate::transitions(&c, &measured).unwrap()["seconds"],
        261.
    );
    assert_eq!(
        Estimate::transitions(&json!({}), &measured).unwrap()["seconds"],
        261.
    );
}
