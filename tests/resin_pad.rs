use orca_rust_core::{
    mesh::Mesh,
    profile::{Profile, resin::Plan},
};
use serde_json::{Value, json};
mod support;

fn plan(model: &Mesh, cfg: Value, layer: Option<usize>) -> Result<Plan, String> {
    let mut values = json!({"supports_enable":false,"initial_layer_height":0.1,"layer_height":0.1,"display_width":20,
        "display_height":20,"display_pixels_x":200,"display_pixels_y":200,
        "display_orientation":"landscape","display_mirror_x":false,"display_mirror_y":true});
    values
        .as_object_mut()
        .unwrap()
        .extend(cfg.as_object().unwrap().clone());
    Profile::from_json(&values.to_string())?.resin_plan(model, layer)
}
fn close(x: &Value, expected: f64) {
    assert!(
        (x.as_f64().unwrap() - expected).abs() < 1e-6,
        "{x} vs {expected}"
    );
}

#[test]
fn default_base_raises_the_model_and_adds_slow_layers() {
    let mesh = support::stock(2., false);
    let r = plan(&mesh, json!({"area_fill":25}), Some(1)).unwrap();
    let data = &r.report;
    assert_eq!(data["pad"]["generated"], true);
    close(&data["pad"]["elevation_mm"], 2.);
    assert_eq!(data["slow_layers"], 20);
    assert_eq!(data["fast_layers"], 20);
    close(&data["layers"][19]["model_mm2"], 0.);
    close(&data["layers"][20]["model_mm2"], 64.);
    close(&data["layers"][20]["pad_mm2"], 0.);
    close(&data["model_mm3"], 128.);
    let pad = data["pad_mm3"].as_f64().unwrap();
    assert!((245.0..247.).contains(&pad));
    close(&data["resin_ml"], (128. + pad) / 1000.);
    let mask = r.mask.unwrap();
    assert_eq!(mask[(50, 100)][0], 255);
    let bare = plan(&mesh, json!({"pad_enable":false}), Some(1)).unwrap();
    assert_eq!(bare.mask.unwrap()[(50, 100)][0], 0);
    close(&bare.report["pad_mm3"], 0.);
}

#[test]
fn embedded_base_respects_support_filter_and_clearance() {
    let mesh = support::stock(2., false);
    let mut cfg = json!({"pad_around_object":true,"pad_object_connector_stride":0});
    let empty = plan(&mesh, cfg.clone(), None).unwrap().report;
    assert_eq!(empty["pad"]["generated"], false);
    close(&empty["pad_mm3"], 0.);
    cfg["pad_around_object_everywhere"] = true.into();
    let filled = plan(&mesh, cfg, Some(1)).unwrap();
    let data = filled.report;
    close(&data["pad"]["elevation_mm"], 0.);
    assert_eq!(data["layers"].as_array().unwrap().len(), 20);
    assert_eq!(data["pad"]["connectors"], 0);
    close(&data["model_mm3"], 128.);
    let image = filled.mask.unwrap();
    assert_eq!(image[(40, 100)][0], 255);
    assert_eq!(image[(55, 100)][0], 0);
    assert_eq!(image[(65, 100)][0], 255);
}

#[test]
fn embedded_connectors_follow_the_whole_edge_and_exclude_overlap() {
    let mesh = support::stock(2., false);
    let mut cfg = json!({"pad_around_object":true,"pad_around_object_everywhere":true,
        "pad_object_connector_stride":4,"pad_object_connector_width":0.8,
        "pad_object_connector_penetration":0.3,"pad_object_gap":1});
    let r = plan(&mesh, cfg.clone(), None).unwrap().report;
    assert_eq!(r["pad"]["connectors"], 10);
    // Reference area from breakstick_holes and Clipper2, with a square
    // subtracted from the tabbed pad before adding the model volume.
    assert!((r["pad_mm3"].as_f64().unwrap() / 2. - 80.4387).abs() < 0.01);
    cfg["pad_object_connector_width"] = 0.into();
    let bare = plan(&mesh, cfg.clone(), None).unwrap().report;
    assert_eq!(bare["pad"]["connectors"], 0);
    assert!(r["pad_mm3"].as_f64() > bare["pad_mm3"].as_f64());
    cfg["pad_object_connector_width"] = 0.8.into();
    cfg["pad_object_gap"] = 0.into();
    assert_eq!(
        plan(&mesh, cfg, None).unwrap().report["pad"]["connectors"],
        0
    );
}

#[test]
fn sloped_wall_grows_and_opens_above_the_floor() {
    let cfg = include_str!("../examples/planning/resin-pad.json");
    let r = Profile::from_json(cfg)
        .unwrap()
        .resin_plan(&support::stock(2., true), None)
        .unwrap()
        .report;
    let layers = r["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 59);
    close(&r["model_mm3"], 96.);
    assert!(layers[0]["pad_mm2"].as_f64() < layers[18]["pad_mm2"].as_f64());
    assert!(layers[19]["pad_mm2"].as_f64() < Some(45.));
    close(&layers[19]["model_mm2"], 48.);
    close(&layers[29]["pad_mm2"], 0.);
    close(&r["pad"]["height_mm"], 1.5);
}

#[test]
fn merging_connects_nearby_islands_only_above_the_distance_limit() {
    let a = support::frame(2., 0., 3., None);
    let b = support::frame(2., 10., 13., None);
    let mesh = support::from_faces(a.triangles().iter().chain(b.triangles()).copied().collect());
    let mut cfg = json!({"pad_wall_thickness":1,"pad_max_merge_distance":0});
    let separate = plan(&mesh, cfg.clone(), None).unwrap().report;
    assert_eq!(separate["pad"]["islands"], 2);
    cfg["pad_max_merge_distance"] = 20.into();
    let merged = plan(&mesh, cfg, None).unwrap().report;
    assert_eq!(merged["pad"]["islands"], 1);
    assert!(merged["pad_mm3"].as_f64() > separate["pad_mm3"].as_f64());
}

#[test]
fn invalid_pad_geometry_and_overflow_are_rejected() {
    let mesh = support::stock(2., false);
    for cfg in [
        json!({"pad_wall_slope":44}),
        json!({"pad_wall_slope":45,"pad_brim_size":1}),
        json!({"pad_brim_size":0.09}),
        json!({"pad_wall_thickness":0}),
        json!({"pad_wall_height":31}),
        json!({"pad_object_gap":11}),
        json!({"pad_object_connector_stride":-1}),
        json!({"display_width":10}),
        json!({"printable_height":3.99}),
        json!({"pad_enable":"yes"}),
    ] {
        assert!(plan(&mesh, cfg.clone(), None).is_err(), "{cfg}");
    }
}

#[test]
fn blueprint_includes_the_wider_slices_of_a_flared_part() {
    let mesh = support::from_faces(support::loft(
        vec![
            vec![[0., 0., 0.], [8., 0., 0.], [8., 8., 0.], [0., 8., 0.]],
            vec![
                [-2., -2., 2.],
                [10., -2., 2.],
                [10., 10., 2.],
                [-2., 10., 2.],
            ],
        ],
        [4., 4.],
    ));
    let thick = plan(&mesh, json!({"pad_wall_thickness":1.5}), None)
        .unwrap()
        .report;
    let thin = plan(&mesh, json!({"pad_wall_thickness":0.5}), None)
        .unwrap()
        .report;
    assert!(
        thick["layers"][0]["pad_mm2"].as_f64().unwrap()
            > thin["layers"][0]["pad_mm2"].as_f64().unwrap() + 40.
    );
    close(&thick["model_mm3"], thin["model_mm3"].as_f64().unwrap());
}
