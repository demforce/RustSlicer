mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};

fn profile(data: Value) -> Profile {
    Profile::from_json(&data.to_string()).unwrap()
}

fn wide() -> Value {
    json!({"nozzle_diameter":["4"],"layer_height":2.5,"initial_layer_print_height":3.,
        "min_layer_height":[2],"max_layer_height":[3],"line_width":"120%","outer_wall_line_width":"120%",
        "inner_wall_line_width":"120%","initial_layer_line_width":"130%","top_surface_line_width":"120%",
        "internal_solid_infill_line_width":"120%","sparse_infill_line_width":"120%","support_line_width":"120%",
        "filament_diameter":[31.22],"wall_loops":1,"top_shell_layers":0,"bottom_shell_layers":0,
        "sparse_infill_density":"0%"})
}

#[test]
fn large_beads_preserve_first_layer_width_and_deposited_volume() {
    for mode in ["classic", "arachne"] {
        let mut data = wide();
        data["wall_generator"] = json!(mode);
        let mut s = Settings {
            volume: Volume {
                x: 100.,
                y: 100.,
                z: 100.,
            },
            position: [10., 10.],
            height: 0.2,
            width: 0.4,
        };
        let (mut p, mut w) = (Process::default(), WallSettings::default());
        let (motion, _) = profile(data).apply(&mut s, &mut p, &mut w).unwrap();
        assert_eq!(s.width, 4.8);
        assert_eq!(motion.support.width, Some(4.8));
        let job =
            Job::prepare_profile(&support::frame(10.5, 0., 48., None), s, p, w, motion).unwrap();
        assert_eq!(job.layers().len(), 4);
        let mut volume = 0.;
        for (i, layer) in job.layers().iter().enumerate() {
            let (width, h) = if i == 0 { (5.2, 3.) } else { (4.8, 2.5) };
            assert_eq!(layer.thickness, h);
            let mut length = 0.;
            for m in layer.moves.iter().filter(|m| m.extrude) {
                assert_eq!(m.role, Role::OuterWall);
                assert!((m.width - width).abs() < 1e-6);
                length += (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
            }
            assert!((length - (4. * (48. - width) - 0.4)).abs() < 0.001);
            volume += length * h * (width - h + std::f64::consts::FRAC_PI_4 * h);
        }
        assert!((job.usage().volume_cm3 * 1000. - volume).abs() < 1e-5);
    }
}

#[test]
fn width_limits_follow_the_nozzle_across_roles() {
    for key in [
        "line_width",
        "outer_wall_line_width",
        "inner_wall_line_width",
        "initial_layer_line_width",
        "support_line_width",
        "internal_solid_infill_line_width",
        "sparse_infill_line_width",
        "top_surface_line_width",
    ] {
        for (value, valid) in [
            ("500%", true),
            ("500.1%", false),
            ("20", true),
            ("20.1", false),
            ("0", true),
        ] {
            let mut data = wide();
            data[key] = json!(value);
            assert_eq!(profile(data).check().is_ok(), valid, "{key} {value}");
        }
    }
}

#[test]
fn nozzle_limits_reject_oversized_layers_and_bridges() {
    for (key, value) in [
        ("nozzle_diameter", 8.01),
        ("initial_layer_print_height", 4.1),
        ("layer_height", 4.1),
        ("max_layer_height", 8.1),
        ("bridge_line_width", 4.1),
    ] {
        let mut data = wide();
        data[key] = json!(value);
        assert!(profile(data).check().is_err(), "{key}");
    }
    let mut data = wide();
    data["bridge_line_width"] = json!("100%");
    profile(data).check().unwrap();
    assert!(
        profile(json!({"nozzle_diameter":0.2,"line_width":1.1}))
            .check()
            .is_err()
    );
    profile(json!({"nozzle_diameter":8,"line_width":9.6,"layer_height":6}))
        .check()
        .unwrap();
}

#[test]
fn wide_passes_can_follow_small_parts_without_losing_all_layers() {
    let settings = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        position: [10., 10.],
        height: 0.6,
        width: 1.4,
    };
    let walls = WallSettings {
        nozzle: 1.2,
        ..WallSettings::default()
    };
    let job = Job::prepare_configured(
        &support::stock(2.4, false),
        settings,
        Process::default(),
        walls,
    )
    .unwrap();
    assert_eq!(job.layers().len(), 4);
    for layer in job.layers() {
        assert!(
            layer
                .moves
                .iter()
                .any(|m| m.extrude && m.role == Role::OuterWall)
        );
    }
}
