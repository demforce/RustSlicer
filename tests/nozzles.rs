use orca_rust_core::job::gcode::Estimate;
use serde_json::{Value, json};

fn replay(input: &Value, code: &str) -> Value {
    Estimate::transitions(input, code).unwrap()
}

#[test]
fn capacities_keep_distinct_nozzle_groups_and_external_spools() {
    let mut profile = json!({"filament_map":[1,1,1,2],"extruder_max_nozzle_count":[4,null],
        "extruder_ams_count":["4#1|2#2|4#3",""],"extruder_nozzle_count":[20,2],
        "nozzle_volume_type":["Hybrid","High Flow"],
        "extruder_nozzle_stats":["High Flow#2|bad|Standard#1|Not known#9|High Flow#3","Standard#1"]});
    let report = replay(&profile, "T0\nT3");
    let heads = &report["hardware"]["heads"];
    assert_eq!(heads[0]["capacity"], 8);
    assert_eq!(
        heads[0]["groups"],
        json!([{"volume_type":"Standard","count":1},{"volume_type":"High Flow","count":3}])
    );
    assert_eq!(heads[1]["capacity"], 1);
    assert_eq!(heads[1]["group_limit"], 1);
    assert_eq!(heads[1]["groups"][0]["count"], 0);
    assert_eq!(heads[1]["max_nozzles"], 1);
    assert_eq!(report["hardware"]["multiple_nozzles"], true);
    profile["has_filament_switcher"] = json!(true);
    let r = replay(&profile, "T0");
    assert_eq!(r["hardware"]["heads"][1]["group_limit"], 4);
    assert_eq!(r["hardware"]["heads"][0]["group_limit"], 8);
}

#[test]
fn static_variants_route_retract_defaults_without_trusting_a_stale_map() {
    let mut p = json!({"filament_map":[1,1,2],"filament_map_2":[99,99,99],
        "extruder_type":["Direct Drive","Bowden"],"nozzle_volume_type":["Hybrid","Standard"],
        "extruder_nozzle_stats":["Standard#1|E3D High Flow#1","Standard#1"],
        "print_extruder_variant":["Direct Drive E3D High Flow","Direct Drive Standard","Bowden Standard"],
        "print_extruder_id":[1,1,2],"filament_volume_map":[0,5,0],
        "retract_length_toolchange":[4,8,12]});
    let report = replay(&p, "T0\nT1\nT2");
    assert_eq!(report["hardware"]["filament_map_2"], json!([1, 0, 2]));
    assert_eq!(
        report["selections"][0]["change"]["new_retract_length_toolchange"],
        8.
    );
    assert_eq!(
        report["selections"][1]["change"]["new_retract_length_toolchange"],
        4.
    );
    assert_eq!(
        report["selections"][2]["change"]["new_retract_length_toolchange"],
        12.
    );
    p["filament_volume_map"] = json!([5]);
    assert_eq!(
        replay(&p, "T0")["hardware"]["filament_map_2"],
        json!([1, 1, 2])
    );
    p["print_extruder_id"] = json!([1]);
    p["extruder_variant_list"] = json!([
        "Direct Drive E3D High Flow, Direct Drive Standard",
        "Bowden Standard"
    ]);
    assert_eq!(
        replay(&p, "T2")["hardware"]["filament_map_2"],
        json!([1, 1, 2])
    );
}

#[test]
fn default_extruder_gives_way_to_an_explicit_assignment() {
    let mut p = json!({"master_extruder_id":2});
    assert_eq!(replay(&p, "T0")["selections"][0]["extruder"], 2);
    p["filament_map"] = json!([1]);
    assert_eq!(replay(&p, "T0")["selections"][0]["extruder"], 1);
    for invalid in [
        json!({"master_extruder_id":0}),
        json!({"extruder_ams_count":"a#3"}),
        json!({"extruder_max_nozzle_count":-1}),
        json!({"extruder_nozzle_volume_type":"Turbo"}),
        json!({"extruder_nozzle_stats":vec!["";65]}),
    ] {
        assert!(Estimate::transitions(&invalid, "T0").is_err());
    }
}

#[test]
fn switcher_caps_mixed_drive_preheat_without_raising_a_lower_target() {
    let mut p = json!({"filament_map":[1,2,1],"enable_pre_heating":true,"has_filament_switcher":1,
        "extruder_type":["Direct Drive","Bowden"],"physical_extruder_map":[3,2],
        "extruder_max_nozzle_count":[2,1],"nozzle_temperature":[200,230,220]});
    let code = "T0\nT1\nG4 P20000\nG4 P30000\nG4 P50000\nT2";
    let selection = |profile: &Value| replay(profile, code)["selections"][2].clone();
    assert_eq!(selection(&p)["idle_cycle"]["heat_to_c"], 200);
    assert_eq!(
        selection(&p)["heater"],
        json!({"address":"T3","check_nozzle":true})
    );
    p["nozzle_diameter"] = json!([0.6, 0.4]);
    p["handle_hotend_as_extruder"] = json!(true);
    assert_eq!(selection(&p)["idle_cycle"]["heat_to_c"], 180);
    assert_eq!(selection(&p)["heater"]["address"], "I2");
    p["filament_preheat_temperature_delta"] = json!(50);
    assert_eq!(selection(&p)["idle_cycle"]["heat_to_c"], 170);
    p["extruder_type"] = json!(["Bowden", "Bowden"]);
    p["filament_preheat_temperature_delta"] = json!(0);
    p["filament_max_temperature_drop_when_ec"] = json!(70);
    assert_eq!(selection(&p)["idle_cycle"]["heat_to_c"], 220);
}

#[test]
fn priming_leaves_the_first_printing_tool_loaded() {
    let mut p = json!({"filament_map":[1,1,1,1],"single_extruder_multi_material":true,
        "single_extruder_multi_material_priming":1,"enable_prime_tower":1,"wipe_tower_type":"type2",
        "manual_filament_change":1,"flush_multiplier":0.5,"flush_volumes_vector":[100,40],
        "printable_area":["-20x-30","100x-30","100x150","-20x150"]});
    let layers = [vec![1, 0], vec![3]];
    let plan = Estimate::filament_order(&p, &layers).unwrap();
    let start = &plan["startup"];
    let sections = start["sections"].as_array().unwrap();
    assert_eq!(
        sections
            .iter()
            .map(|s| s["to"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [0, 3, 1]
    );
    assert_eq!(sections[0]["skip_change_script"], true);
    assert_eq!(sections[0]["origin_mm"], json!([-17.6, -29.74]));
    assert_eq!(sections[0]["width_mm"], 36.);
    assert_eq!(sections[0]["wipe_mm3"], 20.);
    assert_eq!(sections[2]["wipe_mm3"], 70.);
    assert_eq!(sections[2]["unload"], false);
    assert_eq!(plan["layers"][0]["selections"][0]["from"], 1);
    assert_eq!(plan["layers"][0]["selections"][0]["to"], 0);
    assert_eq!(start["total_changes"], 4);
    p["purge_in_prime_tower"] = json!(false);
    p["prime_volume"] = json!(29);
    assert_eq!(
        Estimate::filament_order(&p, &layers).unwrap()["startup"]["sections"][2]["wipe_mm3"],
        29.
    );
    for key in [
        "enable_prime_tower",
        "single_extruder_multi_material_priming",
        "wipe_tower_type",
    ] {
        let mut disabled = p.clone();
        disabled[key] = if key == "wipe_tower_type" {
            json!("type1")
        } else {
            json!(0)
        };
        let report = Estimate::filament_order(&disabled, &layers).unwrap();
        assert_eq!(report["startup"]["initial_tool"], 1);
        assert_eq!(report["startup"]["sections"], json!([]));
        assert_eq!(
            report["layers"][0]["selections"][0]["skip_change_script"],
            true
        );
    }
}

#[test]
fn priming_defaults_to_lower_left_and_tracks_a_circular_plate() {
    let mut profile = json!({"filament_map":[1,1],"enable_prime_tower":1,"wipe_tower_type":"type2",
        "single_extruder_multi_material_priming":1});
    let layers = [vec![0, 1]];
    let r = Estimate::filament_order(&profile, &layers).unwrap();
    assert_eq!(r["startup"]["sections"][0]["origin_mm"], json!([4., 0.26]));
    profile["printable_area"] = json!([
        "100x0", "80x60", "0x100", "-80x60", "-100x0", "-80x-60", "0x-100", "80x-60"
    ]);
    let r = Estimate::filament_order(&profile, &layers).unwrap();
    let xy = &r["startup"]["sections"][0]["origin_mm"];
    assert_eq!(xy[0], -60.);
    assert!((xy[1].as_f64().unwrap() + (10000_f64 - 63. * 63.).sqrt()).abs() < 1e-6);
    profile["printable_area"] = json!(["0x0", "0x1"]);
    assert!(Estimate::filament_order(&profile, &layers).is_err());
}
