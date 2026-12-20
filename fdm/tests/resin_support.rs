use orca_rust_core::{
    mesh::Mesh,
    profile::{Profile, resin::Plan},
};
use serde_json::{Value, json};
mod support;
fn plan(m: &Mesh, opts: Value, layer: Option<usize>) -> Result<Plan, String> {
    let mut cfg = json!({"initial_layer_height":0.1,"layer_height":0.1,"display_width":24,"display_height":24,
    "display_pixels_x":480,"display_pixels_y":480,"display_orientation":"landscape","display_mirror_x":false,"display_mirror_y":true});
    cfg.as_object_mut()
        .unwrap()
        .extend(opts.as_object().unwrap().clone());
    Profile::from_json(&cfg.to_string())?.resin_plan(m, layer)
}
fn report(opts: Value) -> Value {
    plan(&support::stock(2., false), opts, None).unwrap().report
}
fn supports(r: &Value) -> f64 {
    r["support_mm3"].as_f64().unwrap()
}

#[test]
fn single_pillar_has_a_tapered_foot_a_straight_stem_and_a_pin() {
    let p = plan(
        &support::stock(2., false),
        json!({"pad_enable":false,"support_points_density_relative":10}),
        Some(22),
    )
    .unwrap();
    let r = p.report;
    assert_eq!(r["supports"]["contacts"], 1);
    assert_eq!(r["layers"].as_array().unwrap().len(), 70);
    let area = |i: usize| r["layers"][i]["support_mm2"].as_f64().unwrap();
    assert!(area(0) > 10. && area(9) > area(10));
    assert!((area(21) - 45. * (std::f64::consts::TAU / 45.).sin() / 8.).abs() < 1e-6);
    assert!(area(37) > area(49) && area(49) > 0.);
    assert_eq!(area(50), 0.);
    assert!((r["resin_ml"].as_f64().unwrap() * 1000. - supports(&r) - 128.).abs() < 1e-6);
    let image = p.mask.unwrap();
    assert_eq!(image[(240, 240)][0], 255);
    assert_eq!(image[(258, 240)][0], 0);
}

#[test]
fn default_pad_uses_feet_and_model_lift_includes_both_components() {
    let r = report(json!({}));
    assert_eq!(r["layers"].as_array().unwrap().len(), 90);
    assert_eq!(r["supports"]["grounded"], 4);
    assert!(supports(&r) > 0.);
    assert_eq!(r["layers"][19]["support_mm2"], 0.);
    assert_eq!(r["layers"][20]["pad_mm2"], 0.);
    assert!(r["layers"][20]["support_mm2"].as_f64().unwrap() > 30.);
    assert_eq!(r["layers"][70]["model_mm2"], 64.);
    let sparse = report(json!({"support_points_density_relative":10}));
    assert!(sparse["pad_mm3"].as_f64() < r["pad_mm3"].as_f64());
    let off = report(json!({"supports_enable":false}));
    assert_eq!(supports(&off), 0.);
    assert_eq!(off["layers"].as_array().unwrap().len(), 40);
}

#[test]
fn density_spacing_and_widening_change_printed_geometry() {
    let regular = report(json!({"pad_enable":false}));
    let dense = report(json!({"pad_enable":false,"support_points_density_relative":200}));
    let spaced = report(
        json!({"pad_enable":false,"support_points_density_relative":200,"support_points_minimal_distance":9}),
    );
    let wide = report(json!({"pad_enable":false,"support_pillar_widening_factor":0.6}));
    assert!(supports(&dense) > supports(&regular));
    assert!(supports(&wide) > supports(&regular));
    assert_eq!(spaced["supports"]["contacts"], 1);
    assert_eq!(regular["supports"]["contacts"], 4);
    let hole = plan(
        &support::stock(2., true),
        json!({"pad_enable":false,"support_points_density_relative":10}),
        Some(20),
    )
    .unwrap();
    assert_eq!(hole.mask.unwrap()[(240, 240)][0], 0);
    assert_eq!(hole.report["supports"]["contacts"], 1);
}

#[test]
fn links_obey_angle_span_degree_and_crossing_mode() {
    let links = |options: Value| {
        let mut cfg = json!({"pad_enable":false,"support_object_elevation":9});
        cfg.as_object_mut()
            .unwrap()
            .extend(options.as_object().unwrap().clone());
        let r = report(cfg);
        (r["supports"]["links"].as_u64().unwrap(), supports(&r))
    };
    let zig = links(json!({"support_pillar_connection_mode":"zigzag"}));
    let cross = links(json!({"support_pillar_connection_mode":"cross"}));
    assert!(zig.0 > 0 && cross.0 == 2 * zig.0 && cross.1 > zig.1);
    let dynamic = links(json!({}));
    assert!(dynamic.0 > zig.0 && dynamic.0 < cross.0);
    assert!(links(json!({"support_max_bridges_on_pillar":1})).0 < dynamic.0);
    assert_eq!(links(json!({"support_max_pillar_link_distance":3})).0, 0);
    assert_eq!(links(json!({"support_max_bridge_length":5})).0, 0);
    assert_eq!(links(json!({"support_critical_angle":80})).0, 0);
    assert_eq!(links(json!({"support_critical_angle":0})).0, 0);
}

fn stacked(gap: f64) -> Mesh {
    let m = support::stock(1., false);
    let faces = m.triangles();
    support::from_faces(
        faces
            .iter()
            .copied()
            .chain(
                faces
                    .iter()
                    .map(|t| t.map(|[x, y, z]| [x, y, z + 1. + gap])),
            )
            .collect(),
    )
}
#[test]
fn embedded_part_supports_an_island_from_the_model_unless_plate_only() {
    let m = stacked(4.);
    let regular = plan(&m, json!({"pad_around_object":true}), None)
        .unwrap()
        .report;
    assert_eq!(regular["supports"]["elevation_mm"], 0.);
    assert_eq!(regular["supports"]["grounded"], 0);
    assert_eq!(regular["supports"]["contacts"], 4);
    assert_eq!(regular["pad"]["generated"], false);
    assert!(supports(&regular) > 0.);
    let plate = plan(
        &m,
        json!({"pad_around_object":true,"support_buildplate_only":true}),
        None,
    )
    .unwrap()
    .report;
    assert_eq!(supports(&plate), 0.);
    assert_eq!(plate["supports"]["rejected"], 4);
}

#[test]
fn shallow_gap_requires_smaller_pillars() {
    let m = stacked(1.9);
    let reduced = plan(
        &m,
        json!({"pad_around_object":true,"support_small_pillar_diameter_percent":["50%"]}),
        None,
    )
    .unwrap()
    .report;
    assert_eq!(reduced["supports"]["reduced"], 4);
    assert!(supports(&reduced) > 0.);
    let full = plan(
        &m,
        json!({"pad_around_object":true,"support_small_pillar_diameter_percent":100}),
        None,
    )
    .unwrap()
    .report;
    assert_eq!(supports(&full), 0.);
}
#[test]
fn invalid_dimensions_and_degenerate_heads_return_errors() {
    let mesh = support::stock(2., false);
    for cfg in [
        json!({"support_object_elevation":2}),
        json!({"support_head_penetration":4}),
        json!({"pad_around_object":true,"support_base_safety_distance":0.4}),
        json!({"support_points_density_relative":0.5}),
        json!({"support_pillar_connection_mode":"other"}),
        json!({"support_max_bridges_on_pillar":51}),
        json!({"support_pillar_diameter":0}),
        json!({"support_small_pillar_diameter_percent":"200%"}),
        json!({"support_critical_angle":91}),
        json!({"support_pillar_widening_factor":1.1}),
        json!({"support_head_width":21}),
    ] {
        assert!(plan(&mesh, cfg.clone(), None).is_err(), "{cfg}");
    }
}
#[test]
fn embedded_pad_retains_only_islands_with_feet_and_obeys_clearance() {
    let a = support::frame(1., 0., 3., None);
    let b = support::frame(1., 8., 11., None);
    let mesh = support::from_faces(
        a.triangles()
            .iter()
            .copied()
            .chain(
                b.triangles()
                    .iter()
                    .map(|t| t.map(|[x, y, z]| [x, y, z + 5.])),
            )
            .collect(),
    );
    let cfg = json!({"pad_around_object":true,"pad_max_merge_distance":0,"pad_wall_thickness":1});
    let r = plan(&mesh, cfg.clone(), None).unwrap().report;
    assert_eq!(r["supports"]["grounded"], 1);
    assert_eq!(r["pad"]["islands"], 1);
    assert!(r["pad_mm3"].as_f64().unwrap() > 0.);
    let mut far = cfg;
    far["support_base_safety_distance"] = json!(10);
    let no_feet = plan(&mesh, far, None).unwrap().report;
    assert_eq!(no_feet["supports"]["grounded"], 0);
    assert_eq!(no_feet["pad"]["generated"], false);
}

#[test]
fn elevated_object_requires_a_printable_anchor() {
    let m = support::stock(2., false);
    assert!(plan(&m, json!({"support_base_diameter":30}), None).is_err());
}
