mod support;
use orca_rust_core::{
    job::{
        Process, Settings,
        gcode::Estimate,
        plate::{Instance, Plate},
    },
    profile::Motion,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};
use support::stock;

fn profile() -> Value {
    serde_json::from_str(include_str!("../examples/planning/gradient.json")).unwrap()
}
fn plan(p: &Value, n: usize) -> Value {
    Estimate::filament_order(p, &vec![vec![2]; n]).unwrap()
}
fn at(report: &Value, i: usize) -> &Value {
    &report["layers"][i]["mixtures"][0]["components"]
}
fn close(v: &Value, x: f64) {
    assert!((v.as_f64().unwrap() - x).abs() < 1e-7, "{v} expected {x}");
}

#[test]
fn first_layer_is_whole_then_midpoints_and_physical_order() {
    let mut p = profile();
    p["filament_mixed_gradient_curve"] = json!(["", "", ""]);
    p["toolchange_ordering"] = json!("cyclic");
    p["toolchange_cyclic_order"] = json!("2,1,3");
    let r = plan(&p, 5);
    assert_eq!(r["layers"][0]["order"], json!([0]));
    assert_eq!(at(&r, 0).as_array().unwrap().len(), 1);
    for i in 1..5 {
        assert_eq!(r["layers"][i]["order"], json!([0, 1]));
        close(
            &at(&r, i)[0]["fraction"],
            0.85 - 0.7 * (i as f64 - 0.5) / 4.,
        );
        close(
            &at(&r, i)[1]["height_mm"],
            0.2 * (0.15 + 0.7 * (i as f64 - 0.5) / 4.),
        );
    }
    assert_eq!(r["changes"], 7);
}

#[test]
fn curves_override_ranges_and_preserve_the_dominant_top_color() {
    let mut p = profile();
    p["filament_mixed_gradient_curve"][2] = json!("1,1,0,|bad|0,0,,0");
    let r = plan(&p, 3);
    close(&at(&r, 1)[0]["fraction"], 0.225);
    assert_eq!(r["layers"][2]["order"], json!([0]));
    close(&at(&r, 2)[0]["fraction"], 1.);
    p["filament_mixed_components"][2] = json!("2,1");
    let r = plan(&p, 3);
    close(&at(&r, 2)[0]["fraction"], 0.225);
    assert_eq!(r["layers"][0]["order"], json!([1]));
}

#[test]
fn gradients_restart_on_reappearance_without_splitting_layer_zero() {
    let mut p = profile();
    p["filament_mixed_gradient_range"][2] = json!("0.8,0.2");
    p["filament_mixed_gradient_curve"][2] = json!("");
    let r = Estimate::filament_order(
        &p,
        &[vec![2], vec![2, 1], vec![2], vec![0], vec![2], vec![2]],
    )
    .unwrap();
    close(&at(&r, 1)[0]["fraction"], 0.65);
    assert_eq!(at(&r, 1), at(&r, 4));
    assert_eq!(at(&r, 2), at(&r, 5));
    assert_eq!(r["layers"][3]["mixtures"], json!([]));
}

#[test]
fn whole_layers_use_height_weighted_deficits_and_warn_on_unused_gradients() {
    let mut p = profile();
    p["enable_mixed_color_sublayer"] = json!(false);
    assert_eq!(
        plan(&p, 4)["mixing"]["warnings"].as_array().unwrap().len(),
        1
    );
    p["filament_mixed_gradient"][2] = json!(false);
    p["filament_mixed_sublayer_ratios"][2] = json!("");
    p["initial_layer_print_height"] = json!("0.4");
    let r = plan(&p, 5);
    let order: Vec<_> = r["layers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| &l["order"])
        .collect();
    assert_eq!(json!(order), json!([[0], [1], [1], [0], [1]]));
    close(&at(&r, 0)[0]["height_mm"], 0.4);
    assert_eq!(r["mixing"]["warnings"], json!([]));
}

#[test]
fn shared_components_respect_both_recipes_and_reversed_ids() {
    let p = json!({"filament_map":[1,1,1,1,1],"filament_is_mixed":[0,0,0,1,1],
        "filament_mixed_components":["","","","3,2","2,1"],
        "filament_mixed_sublayer_ratios":["","","","1,3","2,3"],
        "enable_mixed_color_sublayer":true});
    let r = Estimate::filament_order(&p, &[vec![3, 4], vec![4, 3]]).unwrap();
    assert_eq!(r["layers"][1]["order"], json!([0, 1, 2]));
    close(&at(&r, 1)[0]["fraction"], 0.75);
    close(
        &r["layers"][1]["mixtures"][1]["components"][0]["fraction"],
        0.6,
    );
}

#[test]
fn invalid_components_and_inconsistent_columns_are_rejected() {
    for (key, v) in [
        ("filament_mixed_components", "1,1"),
        ("filament_mixed_components", "1,3"),
        ("filament_mixed_components", "0,1"),
        ("filament_mixed_components", "1"),
        ("filament_mixed_sublayer_ratios", "1,0"),
        ("filament_mixed_sublayer_ratios", "NaN,1"),
        ("filament_mixed_sublayer_ratios", "1,1,1"),
        ("filament_mixed_gradient_curve", "0.1,0.2"),
        ("filament_mixed_gradient_range", "0.2,1.0"),
        ("filament_mixed_gradient_range", "1,2,3"),
    ] {
        let mut p = profile();
        p[key][2] = json!(v);
        assert!(
            Estimate::filament_order(&p, &[vec![2]]).is_err(),
            "{key} {v}"
        );
    }
    let mut p = profile();
    p["filament_mixed_components"] = json!(["1,2"]);
    assert!(Estimate::filament_order(&p, &[vec![2]]).is_err());
    assert!(Estimate::filament_order(&profile(), &[vec![2, 2]]).is_err());
    assert!(Estimate::filament_order(&profile(), &[vec![99]]).is_err());
}

#[test]
fn parts_of_different_heights_have_independent_gradients_and_conserve_volume() {
    let (a, b) = (stock(0.6, false), stock(1., false));
    let settings = Settings {
        volume: Volume {
            x: 220.,
            y: 220.,
            z: 250.,
        },
        position: [0.; 2],
        height: 0.2,
        width: 0.4,
    };
    let plate = Plate::prepare(
        &[
            Instance {
                mesh: &a,
                position: [10., 10.],
            },
            Instance {
                mesh: &b,
                position: [50., 10.],
            },
        ],
        settings,
        Process::default(),
        WallSettings::default(),
        Motion::default(),
    )
    .unwrap();
    let job = &plate.passes()[0];
    let mut p = profile();
    p["flush_into_objects"] = json!(true);
    let r = job.material_plan(&p).unwrap();
    let both = &r["layers"][1]["mixtures"];
    assert_eq!(both[0]["part"], 0);
    assert_eq!(both[1]["part"], 1);
    assert_ne!(both[0]["components"], both[1]["components"]);
    let mut total = 0.;
    for layer in r["layers"].as_array().unwrap() {
        for (id, v) in layer["model_mm3_by_slot"].as_object().unwrap() {
            assert!(matches!(id.as_str(), "0" | "1"));
            total += v.as_f64().unwrap();
        }
    }
    close(&r["model_mm3"], total);
    close(&r["credited_mm3"], 0.);
    p["filament_mixed_gradient_per_part"][2] = json!(false);
    let unified = job.material_plan(&p).unwrap();
    assert_eq!(
        unified["layers"][1]["mixtures"].as_array().unwrap().len(),
        1
    );
    close(&unified["model_mm3"], total);
}

#[test]
fn material_type_gate_and_dynamic_map_only_consider_used_mixtures() {
    let mut p = profile();
    p["filament_map_mode"] = json!("Auto For Flush");
    p["nozzle_diameter"] = json!([0.4, 0.4]);
    p["filament_map"] = json!([1, 2, 1]);
    p["enable_filament_dynamic_map"] = json!(true);
    assert_eq!(plan(&p, 3)["grouping"]["dynamic_eligible"], false);
    p["filament_type"] = json!(["PLA", "PETG", "PLA"]);
    assert!(
        Estimate::filament_order(&p, &[vec![2]])
            .unwrap_err()
            .contains("filament_type")
    );
    let plain = Estimate::filament_order(&p, &[vec![0, 1]]).unwrap();
    assert_eq!(plain["grouping"]["dynamic_eligible"], true);
    assert!(plain.get("mixing").is_none());
}
