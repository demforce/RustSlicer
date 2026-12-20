mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::Mesh,
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};
use support::stock;

fn prepare(mesh: &Mesh, profile: Value) -> Result<Job, String> {
    let mut settings = Settings {
        position: [10., 10.],
        volume: Volume {
            x: 25.,
            y: 25.,
            z: 3.,
        },
        width: 0.4,
        height: 0.2,
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (motion, inactive) =
        Profile::from_json(&profile.to_string())?.apply(&mut settings, &mut p, &mut w)?;
    assert!(inactive.is_empty());
    Job::prepare_profile(mesh, settings, p, w, motion)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} vs {b}");
}

#[test]
fn scale_local_xy_and_bores_before_applying_the_plate_offset() {
    let mesh = stock(2., true);
    let unchanged = prepare(&mesh, json!({})).unwrap().simulation_gcode();
    let result = prepare(
        &mesh,
        json!({"filament_shrink":["80%"],"xy_hole_compensation":0.1}),
    )
    .unwrap();
    for layer in result.layers() {
        let mut edges = Vec::new();
        for m in layer.moves.iter().filter(|m| m.role == Role::OuterWall) {
            if (m.from[1] - m.to[1]).abs() > 2. {
                edges.push(m.from[0]);
            }
        }
        edges.sort_by(f64::total_cmp);
        assert_eq!(edges.len(), 4);
        for (x, expected) in edges.into_iter().zip([10.2, 12.2, 17.8, 19.8]) {
            close(x, expected);
        }
    }
    let identity = prepare(
        &mesh,
        json!({"filament_shrink":100,"filament_shrinkage_compensation_z":"100%"}),
    )
    .unwrap();
    assert_eq!(identity.simulation_gcode(), unchanged);
}

#[test]
fn z_uses_the_model_base_and_precise_height_is_optional() {
    let mesh = support::from_faces(
        stock(2., false)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x, y, z + 22.]))
            .collect(),
    );
    close(mesh.base(), 22.);
    for mode in [None, Some(false), Some(true)] {
        let mut cfg = json!({"filament_shrinkage_compensation_z":["95%"]});
        if let Some(value) = mode {
            cfg["precise_z_height"] = json!(value);
        }
        let result = prepare(&mesh, cfg).unwrap();
        assert_eq!(result.layers().len(), 11);
        close(result.layers()[0].z, 0.2);
        close(
            result.layers()[10].z,
            if mode == Some(true) { 2. / 0.95 } else { 2.2 },
        );
    }
}

#[test]
fn compensated_volume_and_material_parameters_are_validated() {
    let mesh = stock(2., false);
    for cfg in [
        json!({"filament_shrink":"50%"}),
        json!({"filament_shrinkage_compensation_z":50}),
        json!({"filament_shrink":"151%"}),
        json!({"filament_shrinkage_compensation_z":0}),
        json!({"filament_density":-1}),
        json!({"filament_cost":-1}),
        json!({"filament_density":"NaN"}),
        json!({"pellet_modded_printer":true,"pellet_flow_coefficient":0}),
        json!({"pellet_modded_printer":1,"pellet_flow_coefficient":20}),
    ] {
        assert!(prepare(&mesh, cfg.clone()).is_err(), "{cfg}");
    }
}

#[test]
fn pellet_feed_matches_the_desktop_equivalent_diameter_without_changing_volume() {
    let mesh = stock(2., false);
    let pellet = prepare(
        &mesh,
        json!({"pellet_modded_printer":true,"pellet_flow_coefficient":0.5,
        "filament_density":["1.24"],"filament_cost":[25]}),
    )
    .unwrap();
    let usage = pellet.usage();
    let filament = prepare(
        &mesh,
        json!({"filament_diameter":(8./std::f64::consts::PI).sqrt()}),
    )
    .unwrap();
    close(filament.usage().length, usage.length);
    close(usage.volume_cm3, usage.length * 2. / 1000.);
    close(usage.mass_g, usage.volume_cm3 * 1.24);
    close(usage.cost, usage.mass_g * 0.025);
    assert!(
        pellet
            .simulation_gcode()
            .contains(&format!("; total filament cost = {:.6}", usage.cost))
    );
    let plain = prepare(&mesh, json!({})).unwrap();
    close(usage.volume_cm3, plain.usage().volume_cm3);
    assert!(!plain.simulation_gcode().contains("total filament cost"));
}

#[test]
fn usage_ignores_pullbacks_and_includes_adhesion_and_small_area_corrections() {
    let mesh = stock(2., false);
    let mut cfg = json!({"filament_density":1.1,"small_area_infill_flow_compensation":1,
        "max_volumetric_extrusion_rate_slope":10,"use_relative_e_distances":0});
    let bare = prepare(&mesh, cfg.clone()).unwrap().usage();
    cfg["brim_type"] = json!("outer_only");
    cfg["brim_width"] = json!(2);
    let first = prepare(&mesh, cfg.clone()).unwrap();
    let preview = first.usage();
    assert!(preview.length > bare.length);
    let exported = first.simulation_gcode();
    let last = exported
        .lines()
        .rev()
        .find_map(|s| {
            s.split_whitespace()
                .find_map(|w| w.strip_prefix('E')?.parse::<f64>().ok())
        })
        .unwrap();
    assert!((last - preview.length).abs() < 1e-5);
    cfg["retraction_length"] = json!(1.2);
    cfg["use_relative_e_distances"] = json!(1);
    let second = prepare(&mesh, cfg).unwrap();
    assert!(second.simulation_gcode().contains(" E-1.2"));
    close(preview.length, second.usage().length);
}

#[test]
fn precise_z_preserves_the_sparse_lattice_and_half_step_bridge_phase() {
    let mut cfg: Value = serde_json::from_str(include_str!("../examples/material.json")).unwrap();
    cfg["filament_shrink"] = json!("105%");
    let job = prepare(&stock(2., false), cfg).unwrap();
    let pitch = (0.4 - 0.2 * (1. - std::f64::consts::FRAC_PI_4)) / 0.2;
    for (i, role, period, shift) in [
        (6, Role::Sparse, pitch, 0.),
        (8, Role::InternalBridge, 0.45, 0.5),
    ] {
        let layer = &job.layers()[i];
        assert!(layer.thickness < 0.2);
        let mut count = 0;
        for m in layer.moves.iter().filter(|m| m.role == role) {
            let axis = usize::from((m.from[0] - m.to[0]).abs() > 4.);
            if (m.from[1 - axis] - m.to[1 - axis]).abs() < 4. {
                continue;
            }
            let coordinate = (m.from[axis] - 14.) / period - shift;
            close(coordinate, coordinate.round());
            count += 1;
        }
        assert!(count >= 3);
    }
}

#[test]
fn syringe_feed_uses_piston_area_and_preserves_deposited_volume() {
    let mesh = stock(2., false);
    let reference = prepare(&mesh, json!({})).unwrap().usage();
    for diameter in [25.4_f64, 31.22, 100.] {
        let job = prepare(
            &mesh,
            json!({"filament_diameter":[diameter],"use_relative_e_distances":0}),
        )
        .unwrap();
        let usage = job.usage();
        close(usage.volume_cm3, reference.volume_cm3);
        close(usage.length, reference.length * (1.75 / diameter).powi(2));
        let code = job.simulation_gcode();
        let last = code
            .lines()
            .rev()
            .filter(|s| s.starts_with("G1 X"))
            .find_map(|s| {
                s.split_whitespace()
                    .find_map(|w| w.strip_prefix('E')?.parse::<f64>().ok())
            })
            .unwrap();
        close(last, usage.length);
    }
    for diameter in [0., 0.49, 100.01, 1e99] {
        assert!(prepare(&mesh, json!({"filament_diameter":diameter})).is_err());
    }
}

#[test]
fn transition_estimate_accepts_the_same_piston_sizes_as_slicing() {
    for (diameter, valid) in [(31.22, true), (100., true), (100.01, false)] {
        let config = json!({"filament_map":[1,2],"filament_diameter":[25.4,diameter]});
        assert_eq!(
            orca_rust_core::job::gcode::Estimate::transitions(&config, "T0\nT1").is_ok(),
            valid
        );
    }
}
