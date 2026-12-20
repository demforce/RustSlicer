use orca_rust_core::{
    job::{Process, Settings},
    profile::{Profile, resin},
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};
mod support;

fn profile(mut cfg: Value) -> Profile {
    cfg["supports_enable"] = false.into();
    cfg["pad_enable"] = false.into();
    Profile::from_json(&cfg.to_string()).unwrap()
}
fn close(v: &Value, target: f64) {
    assert!(
        (v.as_f64().unwrap() - target).abs() < 1e-6,
        "{v} != {target}"
    );
}

#[test]
fn example_covers_resin_options_and_prices_a_solid() {
    let cfg = include_str!("../examples/planning/resin.json");
    let values: Value = serde_json::from_str(cfg).unwrap();
    let mut keys = orca_rust_core::profile::CATALOG
        .lines()
        .filter_map(|s| s.split_once('\t'))
        .filter(|(k, _)| resin::supports(k));
    assert_eq!(keys.clone().count(), 76);
    assert!(keys.all(|(k, row)| row.ends_with("sla") && values.get(k).is_some()));
    let plan = Profile::from_json(cfg)
        .unwrap()
        .resin_plan(&support::stock(2., false), None)
        .unwrap();
    let r = plan.report;
    assert_eq!(r["ignored"], json!([]));
    assert_eq!(r["fast_layers"], 39);
    close(&r["model_mm3"], 128.);
    close(&r["resin_ml"], 0.128);
    close(&r["mass_g"], 0.1408);
    close(&r["cost"], 0.004608);
    close(&r["time_s"], 405.);
    assert_eq!(r["profile"]["sla_print_settings_id"], "50 microns");
    assert!(plan.mask.is_none());
}

#[test]
fn area_threshold_is_inclusive_and_exposure_has_three_initial_layers() {
    let model = support::stock(2., false);
    let mut p = profile(
        json!({"display_width":16,"display_height":16,"area_fill":25,"faded_layers":3,"initial_exposure_time":"20","exposure_time":4}),
    );
    let r = p.resin_plan(&model, None).unwrap().report;
    assert_eq!(r["fast_layers"], 9);
    close(&r["layers"][8]["top_mm"], 1.9);
    for (i, t) in [20., 20., 20., 16., 12., 8., 4., 4., 4.]
        .into_iter()
        .enumerate()
    {
        close(&r["layers"][i]["exposure_s"], t);
        close(&r["layers"][i]["tilt_s"], 5.);
    }
    p.put("area_fill", "24.999");
    p.put("initial_exposure_time", "1");
    let r = p.resin_plan(&model, None).unwrap().report;
    assert_eq!(r["slow_layers"], 9);
    close(&r["layers"][3]["exposure_s"], 4.);
    close(&r["layers"][3]["tilt_s"], 8.);
}

#[test]
fn old_scale_vectors_apply_xy_then_z_and_per_axis_values_override() {
    let p = profile(
        json!({"relative_correction":[2,0.5],"relative_correction_y":"0.5","material_correction":"1,2,3","material_correction_x":1.5,"initial_layer_height":0.2}),
    );
    let r = p
        .resin_plan(&support::stock(2., false), None)
        .unwrap()
        .report;
    assert_eq!(r["scale"], json!([3., 0.5, 1.]));
    close(&r["model_mm3"], 192.);
    assert!(p.resin_plan(&support::stock(2., false), Some(11)).is_err());
}

#[test]
fn corrections_shrink_holes_fade_out_and_keep_thin_parts() {
    let mut p = profile(json!({"absolute_correction":0.5}));
    let r = p
        .resin_plan(&support::stock(2., true), None)
        .unwrap()
        .report;
    close(&r["layers"][0]["area_mm2"], 72.);
    p.put("absolute_correction", "0");
    p.put("faded_layers", "3");
    p.put("elefant_foot_compensation", "0.5");
    let model = support::stock(2., false);
    let r = p.resin_plan(&model, None).unwrap().report;
    for (i, a) in [49., 56.25, 64.].iter().enumerate() {
        close(&r["layers"][i]["area_mm2"], *a);
    }
    p.put("elefant_foot_min_width", "16");
    let r = p.resin_plan(&model, None).unwrap().report;
    close(&r["layers"][0]["area_mm2"], 64.);
}

#[test]
fn asymmetric_hole_mirrors_and_portrait_follow_raster_transform() {
    let model = support::frame(2., 0., 8., Some((1., 3.)));
    for portrait in [false, true] {
        for mx in [true, false] {
            for my in [true, false] {
                let p = profile(
                    json!({"display_width":20,"display_height":12,"display_pixels_x":200,"display_pixels_y":120,"display_orientation":if portrait {"portrait"}else{"landscape"},"display_mirror_x":mx,"display_mirror_y":my}),
                );
                let image = p.resin_plan(&model, Some(1)).unwrap().mask.unwrap();
                let (w, h) = if portrait { (120, 200) } else { (200, 120) };
                assert_eq!(image.dimensions(), (w, h));
                let x = if mx != portrait {
                    w / 2 + 20
                } else {
                    w / 2 - 20
                };
                let y = if my { h / 2 - 20 } else { h / 2 + 20 };
                assert_eq!(image[(x, y)][0], 0);
                assert_eq!(image[(w - x, h - y)][0], 255);
                assert_eq!(image.iter().filter(|v| **v > 0).count(), 6000);
            }
        }
    }
}

#[test]
fn gamma_zero_thresholds_only_the_image() {
    let mut p = profile(
        json!({"display_width":10,"display_height":10,"display_pixels_x":100,"display_pixels_y":100}),
    );
    let model = support::frame(2., 0., 8.06, None);
    let mut total = vec![];
    let mut geometry = None;
    for gamma in ["0", "1", "0.5"] {
        p.put("gamma_correction", gamma);
        let plan = p.resin_plan(&model, Some(1)).unwrap();
        let mask = plan.mask.unwrap();
        let area = &plan.report["layers"][0]["area_mm2"];
        // The contour sweep snaps both sides to a micrometre grid.
        close(area, 8.06 * 8.06);
        assert_eq!(geometry.get_or_insert_with(|| area.clone()), area);
        if gamma == "0" {
            assert!(mask.iter().all(|v| matches!(v, 0 | 255)))
        }
        total.push(mask.iter().map(|v| u64::from(*v)).sum::<u64>());
    }
    assert!(total[0] < total[1] && total[1] < total[2]);
}

#[test]
fn preset_fallback_speed_and_weight_are_reported() {
    let p = profile(
        json!({"default_sla_print_profile":"Fine","default_sla_material_profile":"Matte","material_print_speed":"slow","bottle_weight":1.2,"wall_loops":2}),
    );
    let r = p
        .resin_plan(&support::stock(1., false), None)
        .unwrap()
        .report;
    assert_eq!(r["profile"]["sla_print_settings_id"], "Fine");
    assert_eq!(r["profile"]["sla_material_settings_id"], "Matte");
    assert_eq!(r["profile"]["expUserProfile"], 1);
    assert_eq!(r["ignored"], json!(["wall_loops"]));
    close(&r["bottle_mass_difference_g"], 200.);
}

#[test]
fn invalid_resin_parameters_do_not_pass_through_to_filament_jobs() {
    let model = support::stock(2., false);
    for input in [
        json!({"material_print_speed":"faster"}),
        json!({"display_width":7}),
        json!({"min_exposure_time":11}),
        json!({"max_initial_exposure_time":14}),
        json!({"faded_layers":2}),
        json!({"faded_layers":3.2}),
        json!({"gamma_correction":"NaN"}),
        json!({"bottle_volume":49}),
        json!({"relative_correction":[1]}),
        json!({"display_pixels_x":50000}),
        json!({"initial_layer_height":0}),
        json!({"printer_technology":"FFF"}),
    ] {
        assert!(
            profile(input.clone()).resin_plan(&model, None).is_err(),
            "{input}"
        );
    }
    let p = profile(json!({"exposure_time":-1}));
    let mut s = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        position: [0., 0.],
        height: 0.2,
        width: 0.4,
    };
    let (_, ignored) = p
        .apply(
            &mut s,
            &mut Process::default(),
            &mut WallSettings::default(),
        )
        .unwrap();
    assert_eq!(ignored, ["exposure_time", "pad_enable", "supports_enable"]);
    assert!(Profile::default().resin_plan(&model, Some(0)).is_err());
}

#[test]
fn subpixel_diagonal_matches_reference_grayscale_totals() {
    // See scripts/resin_benchmark.py, triangle at 203 x 121, portrait, X mirror.
    let rings = [0., 2.]
        .into_iter()
        .map(|z| vec![[0., 0., z], [8., 0., z], [1., 6., z]])
        .collect();
    let mesh = support::from_faces(support::loft(rings, [3., 2.]));
    for (gamma, expected) in [(0., 636225), (0.5, 637696), (1., 626564)] {
        let p = profile(
            json!({"display_width":20,"display_height":12,"display_pixels_x":203,
            "display_pixels_y":121,"gamma_correction":gamma}),
        );
        let image = p.resin_plan(&mesh, Some(1)).unwrap().mask.unwrap();
        assert_eq!(image.dimensions(), (121, 203));
        assert_eq!(image.iter().map(|v| u32::from(*v)).sum::<u32>(), expected);
    }
}

#[test]
fn negative_volumes_change_resin_exposure_area_from_the_first_layer() {
    let mut mesh = support::stock(2., false);
    mesh.set_negative_volumes(vec![support::frame(2., 2., 6., None).triangles().to_vec()])
        .unwrap();
    let p = Profile::from_json(include_str!("../examples/planning/resin.json")).unwrap();
    let cut = p.resin_plan(&mesh, Some(1)).unwrap();
    close(&cut.report["model_mm3"], 96.);
    assert!(cut.mask.is_some());
}
