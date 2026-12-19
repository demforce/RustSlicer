use orca_rust_core::job::gcode::Estimate;
use serde_json::{Value, json};

fn order(cfg: &Value, layers: &[Vec<usize>]) -> Value {
    Estimate::filament_order(cfg, layers).unwrap()
}

#[test]
fn explicit_ranges_override_cycles_with_last_matching_range_first() {
    let mut cfg = json!({"filament_map":[1,1,1],"toolchange_ordering":"cyclic",
        "toolchange_cyclic_order":" 3, 3, 2x, -1, 7,1", "first_layer_print_sequence":[2,1,3],
        "other_layers_print_sequence":"2,4,2,3,1,3,3,1,2,3","other_layers_print_sequence_nums":2});
    let layers = vec![vec![2, 1, 0]; 5];
    let report = order(&cfg, &layers);
    let orders: Vec<_> = report["layers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|layer| &layer["order"])
        .collect();
    assert_eq!(
        json!(orders),
        json!([[1, 0, 2], [1, 2, 0], [0, 1, 2], [1, 2, 0], [2, 0, 1]])
    );
    cfg["toolchange_cyclic_first_layer"] = json!(true);
    cfg["other_layers_print_sequence_nums"] = json!(3);
    let report = order(&cfg, &layers);
    assert_eq!(report["ignored_invalid_ranges"], true);
    assert!(
        report["layers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["order"] == json!([2, 0, 1]))
    );
}

#[test]
fn forecast_can_choose_more_changes_to_reduce_total_cost() {
    let cfg = json!({"filament_map":[1,1,1],"wipe_tower_type":"type1","flush_multiplier":1,
        "flush_volumes_matrix":[0,1,2, 1,0,50, 1,1,0]});
    let report = order(&cfg, &[vec![0], vec![1, 2], vec![0]]);
    assert_eq!(report["layers"][1]["order"], json!([2, 1]));
    assert_eq!(report["requested_mm3"], 4.);
    let report = order(&cfg, &[vec![0], vec![0, 1], vec![2]]);
    assert_eq!(report["layers"][1]["order"], json!([1, 0]));
    assert_eq!(report["changes"], 3);
}

#[test]
fn slots_remain_distinct_and_resident_per_head() {
    let cfg = json!({"filament_map":[1,2,1],"manual_filament_change":1});
    let report = order(&cfg, &[vec![0, 1], vec![2, 1]]);
    assert_eq!(report["changes"], 2);
    assert_eq!(report["layers"][1]["order"], json!([1, 2]));
    assert_eq!(report["layers"][1]["selections"][0]["resident"], 0);
    for (i, s) in report["layers"][0]["selections"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert_eq!(s["skip_change_script"], i == 0);
    }
    for n in [6, 21, 64] {
        let ids = (0..n).rev().collect::<Vec<_>>();
        let result = order(&json!({"filament_map":vec![1;n]}), &[vec![0], ids]);
        let mut actual: Vec<usize> =
            serde_json::from_value(result["layers"][1]["order"].clone()).unwrap();
        actual.sort_unstable();
        assert_eq!(actual, (0..n).collect::<Vec<_>>());
    }
}

#[test]
fn reject_invalid_vectors_and_slots() {
    let cfg = json!({"filament_map":[1,1]});
    for layers in [vec![], vec![vec![]], vec![vec![0, 0]], vec![vec![2]]] {
        assert!(Estimate::filament_order(&cfg, &layers).is_err());
    }
    for cfg in [
        json!({"first_layer_print_sequence":[17]}),
        json!({"other_layers_print_sequence":"2,-1,1"}),
        json!({"toolchange_ordering":"reverse"}),
        json!({"outer_wall_filament_id":2}),
        json!({"filament_map":[1,1],"filament_is_mixed":[0,1]}),
    ] {
        let id = usize::from(cfg.get("filament_is_mixed").is_some());
        assert!(Estimate::filament_order(&cfg, &[vec![id]]).is_err());
    }
}

#[test]
fn change_hooks_follow_physical_slots_and_skip_inactive_branches() {
    let mut cfg = json!({"filament_map":[1,1],"filament_type":["PLA","ABS"],
        "nozzle_temperature":[205,230],"nozzle_temperature_initial_layer":[210,235],
        "retraction_length":[0.9],"filament_retraction_length":["nil",1.3],
        "change_filament_gcode":concat!(
            "{if previous_extruder < 0}init {new_filament_temp}",
            "{elsif filament_type[next_extruder] == \"ABS\" and relative_e_axis}",
            "[nozzle_temperature[next_extruder]] {old_retract_length} {new_retract_length}",
            "{else}{if false}{1/0}{else}{max(1,layer_num+1)}{endif}{endif}\n",
            "; T9\nT8\n T[next_extruder] ; use")});
    let layers = [vec![0], vec![1], vec![0]];
    let report = order(&cfg, &layers);
    let hooks = report["change_scripts"].as_array().unwrap();
    assert_eq!(hooks.len(), 3);
    for (hook, expected) in hooks.iter().zip(["init 210", "230 0.9 1.3", "3"]) {
        assert_eq!(
            hook["text"].as_str().unwrap().lines().next().unwrap(),
            expected
        );
        assert_eq!(hook["selects_tool"], true);
    }
    assert!(hooks[0]["from"].is_null());
    assert_eq!(hooks[0]["layer"], -1);
    cfg["manual_filament_change"] = json!(true);
    cfg["change_filament_gcode"] = json!("T[next_extruder]\nT9");
    let report = order(&cfg, &layers);
    assert_eq!(report["change_scripts"].as_array().unwrap().len(), 2);
    assert_eq!(report["change_scripts"][0]["selects_tool"], false);
    assert_eq!(report["change_scripts"][0]["from"], 0);
}

#[test]
fn change_scripts_reject_unavailable_data_and_unbalanced_conditions() {
    for hook in [
        "{printhost_apikey}",
        "{if true}T0",
        "{if true}{else}{else}{endif}",
        "{if true}{else}{elsif true}{endif}",
        "{endif}",
        "[next_extruder",
        "{1/0}",
        "{if 1}bad{endif}",
    ] {
        let cfg =
            json!({"filament_map":[1,1],"printhost_apikey":"secret","change_filament_gcode":hook});
        let err = Estimate::filament_order(&cfg, &[vec![1, 0]]).expect_err(hook);
        assert!(
            err.contains("change_filament_gcode") && !err.contains("secret"),
            "{err}"
        );
    }
}

#[test]
fn change_preview_has_fallback_route_and_requires_multiple_slots() {
    let mut cfg =
        json!({"change_filament_gcode":"T[next_extruder]","start_end_points":["5x3","35x210"]});
    let report = order(&cfg, &[vec![0]]);
    assert_eq!(report["change_scripts"], json!([]));
    assert_eq!(
        report["travel_points_mm"],
        json!([[54., 0.], [54., 0.], [54., 245.]])
    );
    cfg["filament_map"] = json!([1, 1]);
    cfg["bed_exclude_area"] = json!("0x0,20x0,20x30,0x30");
    assert_eq!(
        order(&cfg, &[vec![0, 1]])["travel_points_mm"],
        json!([[35., 0.], [35., 0.], [35., 210.]])
    );
    cfg["z_hop"] = json!(-1);
    assert!(Estimate::filament_order(&cfg, &[vec![0, 1]]).is_err());
}
