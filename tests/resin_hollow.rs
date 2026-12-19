use orca_rust_core::{
    mesh::Mesh,
    profile::{Profile, resin::Plan},
};
use serde_json::{Value, json};
mod support;

fn plan(mesh: &Mesh, opts: Value, layer: Option<usize>) -> Result<Plan, String> {
    let mut cfg = json!({"initial_layer_height":0.1,"layer_height":0.1,"display_width":24,"display_height":24,
    "display_pixels_x":480,"display_pixels_y":480,"display_orientation":"landscape","display_mirror_x":false,"display_mirror_y":true,
    "supports_enable":false,"pad_enable":false,"hollowing_enable":true,"hollowing_min_thickness":1,"hollowing_closing_distance":0});
    cfg.as_object_mut()
        .unwrap()
        .extend(opts.as_object().unwrap().clone());
    Profile::from_json(&cfg.to_string())?.resin_plan(mesh, layer)
}
fn close(x: &Value, want: f64) {
    assert!((x.as_f64().unwrap() - want).abs() < 1e-5, "{x} vs {want}");
}
#[test]
fn box_keeps_floor_and_roof_and_reports_resin_savings() {
    let mesh = support::stock(8., false);
    let p = plan(
        &mesh,
        json!({"area_fill":6,"material_density":1.1,"bottle_cost":40,"bottle_volume":1000}),
        Some(40),
    )
    .unwrap();
    let r = p.report;
    assert_eq!(r["ignored"], json!([]));
    close(&r["cavity_mm3"], 216.);
    close(&r["model_mm3"], 296.);
    close(&r["resin_ml"], 0.296);
    close(&r["mass_g"], 0.3256);
    close(&r["cost"], 0.01184);
    assert_eq!(r["fast_layers"], 60);
    assert_eq!(r["slow_layers"], 20);
    for i in [0, 9, 70, 79] {
        close(&r["layers"][i]["cavity_mm2"], 0.)
    }
    for i in [10, 40, 69] {
        close(&r["layers"][i]["cavity_mm2"], 36.)
    }
    let mask = p.mask.unwrap();
    assert_eq!(mask[(240, 240)][0], 0);
    assert_eq!(mask[(170, 240)][0], 255);
    let top = plan(&mesh, json!({}), Some(71)).unwrap().mask.unwrap();
    assert_eq!(top[(240, 240)][0], 255);
}

#[test]
fn closing_rounds_corners_in_three_dimensions_and_can_exclude_a_cavity() {
    let mesh = support::stock(8., false);
    let r = plan(&mesh, json!({"hollowing_closing_distance":1}), None)
        .unwrap()
        .report;
    let mid = r["layers"][39]["cavity_mm2"].as_f64().unwrap();
    assert!((mid - (32. + std::f64::consts::PI)).abs() < 0.03);
    let edge = r["layers"][10]["cavity_mm2"].as_f64().unwrap();
    assert!(edge > 16. && edge < mid);
    let v = r["cavity_mm3"].as_f64().unwrap();
    // Minkowski sum of a 4 mm cube with a ball of radius 1.
    let exact = 64. + 96. + (12. + 4. / 3.) * std::f64::consts::PI;
    assert!((v - exact).abs() < 0.4, "{v} vs {exact}");
    let full = plan(&mesh, json!({"hollowing_closing_distance":3}), None)
        .unwrap()
        .report;
    close(&full["model_mm3"], 512.);
    assert_eq!(full["hollowing"]["generated"], false);
}

#[test]
fn thin_parts_and_disabled_profiles_stay_solid() {
    for (height, enabled) in [(1.9, true), (2., true), (8., false)] {
        let r = plan(
            &support::stock(height, false),
            json!({"hollowing_enable":enabled}),
            None,
        )
        .unwrap()
        .report;
        close(&r["model_mm3"], 64. * height);
        close(&r["cavity_mm3"], 0.);
        assert_eq!(r["hollowing"]["generated"], false);
    }
}
#[test]
fn inner_wall_of_through_bore_survives_hollowing() {
    let m = support::frame(8., 0., 14., Some((5., 9.)));
    let p = plan(&m, json!({}), Some(30)).unwrap();
    let mask = p.mask.unwrap();
    assert_eq!(mask[(240, 240)][0], 0);
    assert_eq!(mask[(290, 240)][0], 255);
    assert_eq!(mask[(330, 240)][0], 0);
    assert_eq!(mask[(370, 240)][0], 255);
    let area = p.report["layers"][29]["cavity_mm2"].as_f64().unwrap();
    assert!((area - (144. - 32. - std::f64::consts::PI)).abs() < 0.03);
}
#[test]
fn lifted_and_translated_shapes_keep_cavity_local_to_mesh() {
    let mesh = support::stock(8., false);
    let shifted = support::from_faces(
        mesh.triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x - 12., y + 10., z - 40.]))
            .collect(),
    );
    let p = plan(
        &shifted,
        json!({"pad_enable":true,"supports_enable":true,"support_buildplate_only":true}),
        None,
    )
    .unwrap()
    .report;
    close(&p["cavity_mm3"], 216.);
    close(&p["model_mm3"], 296.);
    close(&p["layers"][79]["cavity_mm2"], 0.);
    close(&p["layers"][80]["cavity_mm2"], 36.);
    assert_eq!(p["supports"]["contacts"], p["supports"]["grounded"]);
    assert!(p["supports"]["rejected"].as_u64().unwrap() > 0);
}
#[test]
fn internal_supports_reach_the_roof_and_are_costed_once() {
    let mesh = support::stock(8., false);
    let p = plan(
        &mesh,
        json!({"supports_enable":true,"pad_enable":true}),
        Some(100),
    )
    .unwrap();
    let r = p.report;
    assert!(r["supports"]["contacts"].as_u64() > r["supports"]["grounded"].as_u64());
    let l = &r["layers"][99];
    assert!(l["support_mm2"].as_f64().unwrap() > 0.);
    close(&l["model_mm2"], 28.);
    close(
        &r["resin_ml"],
        (296. + r["pad_mm3"].as_f64().unwrap() + r["support_mm3"].as_f64().unwrap()) / 1000.,
    );
}
#[test]
fn separate_shells_are_not_bridged_across_the_air_gap() {
    let mesh = support::stock(4., false);
    let faces = mesh.triangles();
    let stacked = support::from_faces(
        faces
            .iter()
            .copied()
            .chain(faces.iter().map(|t| t.map(|[x, y, z]| [x, y, z + 5.])))
            .collect(),
    );
    let r = plan(&stacked, json!({}), None).unwrap().report;
    close(&r["cavity_mm3"], 144.);
    close(&r["layers"][42]["area_mm2"], 0.);
    close(&r["layers"][52]["area_mm2"], 64.);
}
#[test]
fn quality_changes_sampling_on_sloped_walls() {
    let ring = |d: f64, z: f64| {
        vec![
            [d, d, z],
            [10. - d, d, z],
            [10. - d, 10. - d, z],
            [d, 10. - d, z],
        ]
    };
    let m = support::from_faces(support::loft(vec![ring(0., 0.), ring(2., 8.)], [5., 5.]));
    let low = plan(&m, json!({"hollowing_quality":0}), None)
        .unwrap()
        .report;
    let high = plan(&m, json!({"hollowing_quality":1}), None)
        .unwrap()
        .report;
    close(&low["hollowing"]["samples_per_mm"], 3.5);
    close(&high["hollowing"]["samples_per_mm"], 8.);
    let exact = 6. * ((8. - 2. * 1.0625_f64.sqrt()).powi(2) + 0.75);
    let err = |r: &Value| (r["cavity_mm3"].as_f64().unwrap() - exact).abs();
    assert!(
        err(&high) < err(&low) && err(&high) < 4.,
        "{exact} {} {}",
        low["cavity_mm3"],
        high["cavity_mm3"]
    );
}
#[test]
fn invalid_hollowing_settings_are_rejected() {
    for cfg in [
        json!({"hollowing_enable":"yes"}),
        json!({"hollowing_min_thickness":0.9}),
        json!({"hollowing_min_thickness":11}),
        json!({"hollowing_quality":"NaN"}),
        json!({"hollowing_quality":1.1}),
        json!({"hollowing_closing_distance":-1}),
        json!({"hollowing_closing_distance":11}),
    ] {
        assert!(
            plan(&support::stock(8., false), cfg.clone(), None).is_err(),
            "{cfg}"
        );
    }
}

#[test]
fn flat_profile_example_needs_no_special_defaults() {
    let cfg = include_str!("../examples/planning/resin-hollow.json");
    let r = Profile::from_json(cfg)
        .unwrap()
        .resin_plan(&support::stock(8., false), None)
        .unwrap()
        .report;
    assert_eq!(r["mode"], "sla_hollow_preview");
    assert_eq!(r["ignored"], json!([]));
    let removed = r["cavity_mm3"].as_f64().unwrap();
    assert!((121.9..122.1).contains(&removed));
    close(&r["model_mm3"], 512. - removed);
}

#[test]
fn dimensional_correction_is_applied_to_the_cavity_once() {
    let r = plan(
        &support::stock(8., false),
        json!({"absolute_correction":0.1,"hollowing_min_thickness":["1.0"]}),
        None,
    )
    .unwrap()
    .report;
    close(&r["layers"][39]["cavity_mm2"], 5.8 * 5.8);
    close(&r["layers"][39]["model_mm2"], 8.2 * 8.2 - 5.8 * 5.8);
}
