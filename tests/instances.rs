mod support;
use orca_rust_core::{
    job::{
        Process, Role, Settings,
        plate::{Instance, Plate},
    },
    mesh::Mesh,
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};
use support::stock;

fn part(mesh: &Mesh, x: f64, y: f64) -> Instance<'_> {
    Instance {
        mesh,
        position: [x, y],
    }
}
fn plan(parts: &[Instance<'_>], params: Value) -> Result<Plate, String> {
    let mut s = Settings {
        volume: Volume {
            x: 220.,
            y: 220.,
            z: 250.,
        },
        position: [0.; 2],
        height: 0.2,
        width: 0.4,
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (motion, inactive) =
        Profile::from_json(&params.to_string())?.apply(&mut s, &mut p, &mut w)?;
    assert!(inactive.is_empty(), "{inactive:?}");
    Plate::prepare(parts, s, p, w, motion)
}

#[test]
fn sequential_program_preserves_machine_state_and_restarts_at_new_xy() {
    let mesh = stock(0.6, false);
    let parts = [
        part(&mesh, 10., 10.),
        part(&mesh, 70., 10.),
        part(&mesh, 130., 10.),
    ];
    let cfg = json!({"print_sequence":"by object","machine_start_gcode":"M117 begin","machine_end_gcode":"M117 end","printing_by_object_gcode":"M117 next {current_object_idx}","gcode_label_objects":"1","use_relative_e_distances":"0"});
    let plate = plan(&parts, cfg).unwrap();
    let code = plate.simulation_gcode();
    assert_eq!(plate.passes().len(), 3);
    assert_eq!(code.matches(";LAYER:").count(), 9);
    for marker in [
        "M117 begin",
        "M117 end",
        "M117 next 1",
        "M117 next 2",
        ";LAYER:8\n",
        "G21",
    ] {
        assert_eq!(code.matches(marker).count(), 1, "{marker}");
    }
    assert!(code.contains("id:2 copy 0"));
    let transfer = code
        .split(";OBJECT:1\n")
        .nth(1)
        .unwrap()
        .split(";LAYER:3")
        .next()
        .unwrap();
    assert!(transfer.contains("G1 Z1.0") && transfer.contains("G1 X7"));
    assert!(transfer.find("G1 Z").unwrap() < transfer.find("G1 X").unwrap());
    assert!(transfer.find("G1 X").unwrap() < transfer.find("M117 next 1").unwrap());
    assert_eq!(plate.simulation_gcode(), code);
    assert!(!plate.passes()[1].simulation_gcode().contains("M117 next"));
}

#[test]
fn vendor_reset_works_in_absolute_extrusion_mode() {
    let m = stock(0.4, false);
    let parts = [part(&m, 10., 10.), part(&m, 25., 10.)];
    let cfg = json!({"print_sequence":"by object","printing_by_object_gcode":";BETWEEN_OBJECTS\nG92 E0","use_relative_e_distances":"0"});
    let code = plan(&parts, cfg).unwrap().simulation_gcode();
    let (first, second) = code.split_once(";BETWEEN_OBJECTS\nG92 E0").unwrap();
    let values = |text: &str| {
        text.lines()
            .filter(|l| l.starts_with("G1 X"))
            .filter_map(|l| {
                l.split_whitespace()
                    .find_map(|s| s.strip_prefix('E')?.parse::<f64>().ok())
            })
            .collect::<Vec<_>>()
    };
    let a = values(first);
    let b = values(second);
    assert!(!a.is_empty() && !b.is_empty());
    assert!((a.last().unwrap() - b.last().unwrap()).abs() < 0.001);
}

#[test]
fn separate_and_combined_brims_change_only_the_shared_base() {
    let m = stock(0.6, false);
    let parts = [part(&m, 10., 10.), part(&m, 22., 10.)];
    let mut cfg = json!({"printing_by_object_gcode":"M117 next","brim_type":"outer_only","brim_width":"3","combine_brims":"0"});
    let a = plan(&parts, cfg.clone()).unwrap();
    cfg["combine_brims"] = json!("1");
    let b = plan(&parts, cfg).unwrap();
    assert_eq!(b.passes().len(), 1);
    assert_eq!(b.passes()[0].layers().len(), 3);
    assert!(!b.simulation_gcode().contains("M117 next"));
    let distance = |p: &Plate, r| p.passes()[0].distance(r);
    assert!((distance(&a, Role::Brim) - distance(&b, Role::Brim)).abs() > 0.1);
    assert_eq!(distance(&a, Role::OuterWall), distance(&b, Role::OuterWall));
    assert_eq!(a.report()["combine_brims"], false);
    assert_eq!(b.report()["combine_brims"], true);
}
#[test]
fn individual_skirts_and_sequential_jobs_disable_combining() {
    let m = stock(0.4, false);
    let parts = [part(&m, 10., 10.), part(&m, 45., 10.)];
    let mut cfg = json!({"skirt_type":"perobject","skirt_loops":"1","combine_brims":"1"});
    for sequence in ["by layer", "by object"] {
        cfg["print_sequence"] = json!(sequence);
        let plate = plan(&parts, cfg.clone()).unwrap();
        assert_eq!(plate.report()["combine_brims"], false);
        let length = plate
            .passes()
            .iter()
            .map(|j| j.distance(Role::Skirt))
            .sum::<f64>();
        assert!((80.0..100.).contains(&length), "{length}");
    }
}
#[test]
fn rejects_overlap_and_unsafe_order_but_last_object_can_be_tall() {
    let short = stock(0.4, false);
    let tall = stock(3., false);
    let seq = json!({"print_sequence":"by object","extruder_clearance_height_to_rod":"2","extruder_clearance_height_to_lid":"4"});
    let a = part(&short, 10., 10.);
    assert!(plan(&[a, a], json!({})).is_err());
    assert!(plan(&[a, part(&short, 21., 10.)], seq.clone()).is_err());
    assert!(plan(&[a, part(&short, 22., 10.)], seq.clone()).is_ok());
    assert!(plan(&[a, part(&tall, 22., 10.)], seq.clone()).is_err());
    let b = part(&tall, 60., 10.);
    assert!(plan(&[a, b], seq.clone()).is_ok());
    assert!(
        plan(&[b, a], seq.clone())
            .unwrap_err()
            .contains("height_to_rod")
    );
    assert!(plan(&[b, part(&short, 10., 70.)], seq).is_ok());
}
#[test]
fn layer_printing_preserves_offsets_with_material_shrinkage() {
    let m = stock(0.4, false);
    let parts = [part(&m, 10., 10.), part(&m, 80., 10.)];
    let plate = plan(&parts, json!({"filament_shrink":"98%"})).unwrap();
    let mut xs: Vec<_> = plate.passes()[0].layers()[0]
        .moves
        .iter()
        .filter(|m| m.role == Role::OuterWall)
        .map(|m| m.to[0])
        .collect();
    xs.sort_by(f64::total_cmp);
    let right = *xs.iter().find(|&&x| x > 70.).unwrap();
    assert!((right - xs[0] - 70.).abs() < 1e-5);
}

#[test]
fn shared_layers_switch_firmware_labels_without_merging_objects() {
    let mesh = stock(0.6, false);
    let parts = [part(&mesh, 10., 10.), part(&mesh, 70., 10.)];
    let cfg = json!({"gcode_label_objects":"1","exclude_object":"1","gcode_flavor":"klipper"});
    let plate = plan(&parts, cfg).unwrap();
    let code = plate.simulation_gcode();
    assert_eq!(code.matches("EXCLUDE_OBJECT_DEFINE ").count(), 2);
    for layer in code.split(";LAYER:").skip(1) {
        for i in [0, 1] {
            assert!(layer.contains(&format!("EXCLUDE_OBJECT_START NAME=Modello_id_{i}_copy_0")));
        }
    }
    assert_eq!(
        code.matches("EXCLUDE_OBJECT_START ").count(),
        code.matches("EXCLUDE_OBJECT_END ").count()
    );
}
