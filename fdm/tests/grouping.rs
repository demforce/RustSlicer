use orca_rust_core::job::gcode::Estimate;
use serde_json::{Value, json};

fn example() -> Value {
    serde_json::from_str(include_str!("../examples/planning/grouping.json")).unwrap()
}
fn plan(profile: &Value, layers: &[Vec<usize>]) -> Value {
    Estimate::filament_order(profile, layers).unwrap()["grouping"].take()
}

#[test]
fn dynamic_ranges_merge_permutations_and_keep_residents() {
    let mut profile = example();
    let layers = [vec![0, 1], vec![1, 0], vec![1, 2], vec![0, 2]];
    profile["group_print_seconds"] = json!([[100, 4], [12, 90], [20, 12]]);
    let g = plan(&profile, &layers);
    assert_eq!(g["status"], "dynamic");
    assert_eq!(g["group_with_time"], false);
    assert_eq!(g["suggested_cost"]["print_s"], 0.);
    assert_eq!(g["input_cost"]["flush_mm3"], 630.);
    assert_eq!(g["suggested_cost"]["flush_mm3"], 200.);
    assert_eq!(g["suggested_cost"]["transport_s"], 44.);
    let ranges = g["ranges"].as_array().unwrap();
    assert_eq!(ranges.len(), 3);
    assert_eq!(ranges[0]["last_layer"], 1);
    assert_eq!(ranges[1]["first_layer"], 2);
    assert_eq!(ranges[1]["cost"]["transport_s"], 14.);
    assert_eq!(ranges[1]["cost"]["flush_mm3"], 90.);
    for range in ranges {
        assert_eq!(range["candidates"], 4);
        for order in range["orders"].as_array().unwrap() {
            let mut ids: Vec<usize> = serde_json::from_value(order.clone()).unwrap();
            ids.sort_unstable();
            assert_eq!(range["slots"], json!(ids));
        }
    }
}

#[test]
fn static_print_times_can_reverse_choice_and_apply_only_once() {
    let mut profile = json!({"filament_map":[1,2],"nozzle_diameter":[0.4,0.4],
        "machine_load_filament_time":8,"group_algo_with_time":false,
        "group_print_seconds":[[120,2],[4,100]]});
    let layers = vec![vec![0, 1]; 4];
    let off = plan(&profile, &layers);
    assert_eq!(off["ranges"][0]["filament_map"], json!([1, 2]));
    assert_eq!(off["suggested_cost"]["score"], 16.);
    profile["group_algo_with_time"] = json!(true);
    let g = plan(&profile, &layers);
    assert_eq!(g["status"], "static");
    assert_eq!(g["input_cost"]["score"], 236.);
    assert_eq!(g["suggested_cost"]["score"], 22.);
    assert_eq!(g["ranges"][0]["filament_map"], json!([2, 1]));
    profile
        .as_object_mut()
        .unwrap()
        .remove("group_print_seconds");
    let g = plan(&profile, &layers);
    assert_eq!(g["measured_times"], false);
    assert_eq!(g["suggested_cost"]["score"], 16.);
}

#[test]
fn respects_global_ranges_masks_and_ams_capacity() {
    let mut p = example();
    p["filament_printable"] = json!([1, 2, 1]);
    p["other_layers_print_sequence_nums"] = json!(1);
    p["other_layers_print_sequence"] = json!([2, 2, 3, 2]);
    let g = plan(&p, &[vec![0, 1], vec![1, 2]]);
    assert_eq!(g["ranges"][1]["orders"], json!([[2, 1]]));
    assert_eq!(g["ranges"][1]["filament_map"], json!([1, 2, 1]));
    p["extruder_ams_count"] = json!(["", ""]);
    p["has_filament_switcher"] = json!(0);
    assert_eq!(
        plan(&p, &[vec![0, 1, 2]])["status"],
        "no_feasible_assignment"
    );
    p["has_filament_switcher"] = json!(1);
    assert_eq!(plan(&p, &[vec![0, 1, 2]])["ranges"][0]["candidates"], 1);
    p["filament_printable"] = json!([3, 3, 0]);
    assert_eq!(plan(&p, &[vec![0, 1], vec![2]])["failed_layer"], 1);
}

#[test]
fn dynamic_predicate_checks_mode_and_configured_diameters() {
    let mut p = example();
    for mode in ["Manual", "Nozzle Manual", "Auto For Match"] {
        p["filament_map_mode"] = json!(mode);
        let g = plan(&p, &[vec![0, 1]]);
        assert_eq!(g["dynamic_eligible"], false);
        assert!(g.get("ranges").is_none());
    }
    p["filament_map_mode"] = json!("Auto");
    p["nozzle_diameter"] = json!([0.4]);
    assert_eq!(plan(&p, &[vec![0, 1]])["status"], "static");
    p["nozzle_diameter"] = json!([0.4, 0.6]);
    assert_eq!(plan(&p, &[vec![0, 1]])["status"], "incompatible_heads");
    p["nozzle_diameter"] = json!([0.4, 0.4]);
    p["top_surface_filament_id"] = json!(1);
    p["filament_is_mixed"] = json!([0, 0, 1]);
    assert_eq!(plan(&p, &[vec![0, 1]])["status"], "dynamic");
    assert!(Estimate::filament_order(&p, &[vec![0, 2]]).is_err());
}

#[test]
fn assignment_never_changes_the_original_selection_report() {
    let mut p = example();
    let layers = [vec![0], vec![0, 1], vec![1, 2]];
    let mut report = Estimate::filament_order(&p, &layers).unwrap();
    assert!(report.as_object_mut().unwrap().remove("grouping").is_some());
    for k in [
        "filament_map_mode",
        "group_algo_with_time",
        "enable_filament_dynamic_map",
    ] {
        p.as_object_mut().unwrap().remove(k);
    }
    assert_eq!(report, Estimate::filament_order(&p, &layers).unwrap());
}

#[test]
fn rejects_malformed_tables_and_bounds_search() {
    for (key, value) in [
        ("enable_filament_dynamic_map", json!(2)),
        ("group_algo_with_time", json!("yes")),
        ("group_print_seconds", json!([[1, 2]])),
        ("group_print_seconds", json!([[1, -1], [1, 2], [2, 3]])),
        ("filament_printable", json!([-1])),
    ] {
        let mut p = example();
        p[key] = value;
        assert!(
            Estimate::filament_order(&p, &[vec![0]])
                .unwrap_err()
                .contains(key)
        );
    }
    let p = json!({"group_algo_with_time":1,"nozzle_diameter":[0.4,0.4],"filament_map":vec![1;11]});
    assert_eq!(plan(&p, &[(0..11).collect()])["status"], "search_limit");
}

#[test]
fn dynamic_maps_backfill_late_slots_and_default_unused_slots_to_head_one() {
    let mut p = example();
    p["filament_map"] = json!([1, 2, 1]);
    p["filament_printable"] = json!([1, 3, 2]);
    let g = plan(&p, &[vec![0], vec![0, 2]]);
    assert_eq!(g["ranges"][0]["filament_map"], json!([1, 1, 2]));
    assert_eq!(g["ranges"][1]["filament_map"], json!([1, 1, 2]));
    assert_eq!(g["suggested_cost"]["transport_s"], 16.);
    assert_eq!(g["suggested_cost"]["flush_mm3"], 0.);
}

#[test]
fn reassigned_spool_leaves_pigment_but_is_unloaded_only_once() {
    let mut p = example();
    p["filament_map"] = json!([1, 2, 2]);
    p["filament_printable"] = json!([1, 3, 2]);
    p["has_filament_switcher"] = json!(false);
    p["extruder_ams_count"] = json!(["", ""]);
    let g = plan(&p, &[vec![0, 1], vec![1, 2]]);
    assert_eq!(g["ranges"][0]["filament_map"], json!([1, 2, 2]));
    assert_eq!(g["ranges"][1]["filament_map"], json!([1, 1, 2]));
    assert_eq!(g["suggested_cost"]["transport_s"], 44.);
    assert_eq!(g["suggested_cost"]["flush_mm3"], 230.);
}
