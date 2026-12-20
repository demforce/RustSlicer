mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    mesh::{FilamentMap, Model, Pose, SeamPaint},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};
use support::stock;

fn painted(faces: std::ops::Range<usize>, slot: u8, options: Value) -> Result<Job, String> {
    let mut mesh = stock(2., false);
    let mut map = FilamentMap::default();
    for i in faces {
        map.set(i, slot)?;
    }
    mesh.set_filament_paint(map)?;
    let mut settings = Settings {
        volume: Volume {
            x: 220.,
            y: 220.,
            z: 250.,
        },
        height: 0.2,
        width: 0.4,
        position: [12., 35.],
    };
    let mut process = Process {
        density: 100,
        walls: 1,
        top: 3,
        bottom: 3,
        ..Default::default()
    };
    let mut walls = WallSettings::default();
    let (motion, inactive) =
        Profile::from_json(&options.to_string())?.apply(&mut settings, &mut process, &mut walls)?;
    assert!(inactive.is_empty());
    Job::prepare_profile(&mesh, settings, process, walls, motion)
}

#[test]
fn separate_paints_round_trip_extended_slots_and_subfaces() {
    let mut mesh = stock(2., false);
    let mut colors = FilamentMap::default();
    for (i, (slot, code)) in [
        (1, "4"),
        (2, "8"),
        (3, "0C"),
        (17, "EC"),
        (18, "0FC"),
        (32, "EFC"),
    ]
    .into_iter()
    .enumerate()
    {
        colors.set(i, slot).unwrap();
        assert_eq!(colors.code(i), Some(code));
    }
    colors.set_code(7, "481").unwrap();
    mesh.paint_face(7, SeamPaint::Blocked).unwrap();
    mesh.set_filament_paint(colors.clone()).unwrap();
    let pose = Pose {
        object: [90., 0., 0.],
        instance_z: 25.,
    };
    let bytes = mesh.to_3mf(pose, [20., 33.]).unwrap();
    let saved = Model::from_bytes(&bytes).unwrap();
    assert_eq!(saved.mesh.filament_map(), &colors);
    assert_eq!(saved.mesh.seam_map().uniform(7), Some(SeamPaint::Blocked));
    let rotated = saved.mesh.oriented(saved.pose).unwrap().unwrap();
    let mut slots = vec![];
    rotated.visit_filament_face(7, |_, s| slots.push(s));
    assert_eq!(slots, [2, 1]);
    rotated.visit_filament_face(5, |_, s| assert_eq!(s, 32));
    colors.set(7, 0).unwrap();
    assert_eq!(colors.code(7), None);
    assert_eq!(mesh.filament_map().code(7), Some("481"));
}

#[test]
fn malformed_paint_is_rejected_before_application() {
    let mut mesh = stock(2., false);
    let mut map = FilamentMap::default();
    for invalid in ["", "C", "FC", "FFC", "44", "11", "8D", "Z", "4081"] {
        assert!(map.set_code(0, invalid).is_err(), "{invalid}");
    }
    assert!(map.set(0, 33).is_err());
    map.set(12, 2).unwrap();
    assert!(mesh.set_filament_paint(map).is_err());
    for bad in [
        json!({"top_color_penetration_layers":0.5}),
        json!({"bottom_color_penetration_layers":-1}),
        json!({"mmu_segmented_region_max_width":-0.1}),
        json!({"mmu_segmented_region_interlocking_depth":"30%"}),
    ] {
        assert!(painted(0..1, 2, bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn explicit_and_inherited_shell_depths() {
    let caps = painted(
        8..12,
        2,
        serde_json::from_str(include_str!("../examples/planning/paint.json")).unwrap(),
    )
    .unwrap();
    let inherited = painted(
        8..12,
        2,
        json!({"top_color_penetration_layers":0,"bottom_color_penetration_layers":0}),
    )
    .unwrap();
    for i in 0..10 {
        assert_eq!(caps.painted(i).is_empty(), (4..8).contains(&i));
        assert_eq!(inherited.painted(i).is_empty(), (3..7).contains(&i));
    }
    assert!(caps.warning().unwrap().contains("utensile singolo"));
    assert!(caps.material_plan(&json!({"filament_map":[1]})).is_err());
    assert!(caps.painted(10).is_empty());
}

fn report(job: &Job) -> Value {
    job.material_plan(&json!({"filament_map":[1,1]})).unwrap()
}

#[test]
fn clear_caps_override_sides_and_even_layers_use_the_second_cut() {
    let job=painted(0..8,2,json!({"mmu_segmented_region_max_width":0.55,"mmu_segmented_region_interlocking_depth":1.3})).unwrap();
    let plan = report(&job);
    let unlimited = report(&painted(0..8, 2, json!({})).unwrap());
    assert!(job.painted(0).is_empty() && job.painted(9).is_empty());
    let amount = |i: usize| {
        plan["layers"][i]["model_mm3_by_slot"]["1"]
            .as_f64()
            .unwrap()
    };
    assert!(amount(4) > amount(5) * 1.5);
    assert!(
        unlimited["layers"][4]["model_mm3_by_slot"]
            .get("0")
            .is_none()
    );
    assert!(
        unlimited["layers"][1]["model_mm3_by_slot"]
            .get("0")
            .is_some()
    );
    // Each region now has its own wall plan and owns whole moves.
    assert!(job.painted(4).iter().all(|s| s.range == [0., 1.]));
    assert!(job.layers()[4].moves.iter().filter(|m| m.seam).count() >= 3);
    for i in 0..10 {
        let w = if i % 2 == 0 { 1.3 } else { 0.55 };
        for s in job.painted(i) {
            assert_eq!(s.filament, 2);
            let m = &job.layers()[i].moves[s.movement];
            let [a, b] = s.range;
            assert!(m.extrude && 0. <= a && a < b && b <= 1.);
            let [x, y] = std::array::from_fn(|j| m.from[j] + (m.to[j] - m.from[j]) * a.midpoint(b));
            assert!((x - 12.).min(20. - x).min(y - 35.).min(43. - y) < w + 1e-4);
        }
    }
    let painted_volume: f64 = (1..9).map(amount).sum();
    assert!((painted_volume - plan["painted_mm3_by_slot"]["1"].as_f64().unwrap()).abs() < 1e-7);
    // The added perimeters change flow. Both layouts must account for
    // all model extrusion independently.
    for result in [&plan, &unlimited] {
        let sum: f64 = result["layers"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|l| l["model_mm3_by_slot"].as_object().unwrap().values())
            .map(|v| v.as_f64().unwrap())
            .sum();
        assert!((sum - result["model_mm3"].as_f64().unwrap()).abs() < 1e-7);
    }
}

#[test]
fn coverage_of_a_mixed_slot_survives_physical_assignment() {
    let job = painted(0..12, 3, json!({})).unwrap();
    let p = json!({"filament_map":[1,1,1],"filament_is_mixed":[0,0,1],"filament_mixed_components":["","","1,2"],"filament_mixed_sublayer_ratios":["","","1,1"],"enable_mixed_color_sublayer":true});
    let report = job.material_plan(&p).unwrap();
    let amount = report["painted_mm3_by_slot"]["2"].as_f64().unwrap();
    assert!((amount - report["model_mm3"].as_f64().unwrap()).abs() < 1e-7);
    assert_eq!(report["layers"][0]["order"], json!([0]));
    for row in &report["layers"].as_array().unwrap()[1..] {
        let volumes = row["model_mm3_by_slot"].as_object().unwrap();
        assert!(
            volumes.contains_key("0") && volumes.contains_key("1") && !volumes.contains_key("2")
        );
    }
}

#[test]
fn painting_one_copy_does_not_color_the_other_copy() {
    use orca_rust_core::{
        job::plate::{Instance, Plate},
        profile::Motion,
    };
    let a = stock(0.6, false);
    let mut b = stock(0.6, false);
    let mut colors = FilamentMap::default();
    for i in 0..12 {
        colors.set(i, 2).unwrap();
    }
    b.set_filament_paint(colors).unwrap();
    let plate = Plate::prepare(
        &[
            Instance {
                mesh: &a,
                position: [10., 10.],
            },
            Instance {
                mesh: &b,
                position: [40., 10.],
            },
        ],
        Settings {
            volume: Volume {
                x: 220.,
                y: 220.,
                z: 250.,
            },
            height: 0.2,
            width: 0.4,
            position: [0.; 2],
        },
        Process::default(),
        WallSettings::default(),
        Motion::default(),
    )
    .unwrap();
    let job = &plate.passes()[0];
    for (i, layer) in job.layers().iter().enumerate() {
        let spans = job.painted(i);
        assert!(!spans.is_empty());
        for s in spans {
            let m = &layer.moves[s.movement];
            assert!(m.from[0] > 39. && m.to[0] > 39.);
            assert_eq!(s.range, [0., 1.]);
        }
    }
}

#[test]
fn shell_interfaces_replace_sparse_infill_on_both_sides_of_the_contact() {
    use orca_rust_core::job::Role;
    let build = |enabled: bool| {
        painted(8..10,2,json!({"top_color_penetration_layers":4,"top_shell_layers":1,"bottom_shell_layers":1,"top_shell_thickness":0,"bottom_shell_thickness":0,"sparse_infill_density":"15%","interface_shells":enabled})).unwrap()
    };
    let (a, b) = (build(false), build(true));
    for (i, role) in [(5, Role::Top), (6, Role::Bottom)] {
        let any = |j: &Job| {
            j.layers()[i]
                .moves
                .iter()
                .any(|m| m.extrude && m.role == role)
        };
        assert!(!any(&a));
        assert!(any(&b), "{i} {role:?}");
        assert!(!b.layers()[i].moves.iter().any(|m| m.role == Role::Bridge));
    }
    assert!(report(&b)["model_mm3"].as_f64().unwrap() > report(&a)["model_mm3"].as_f64().unwrap());
}

#[test]
fn beams_supersede_lateral_limits_and_produce_repeatable_partitions() {
    let mut profile: Value =
        serde_json::from_str(include_str!("../examples/planning/joints.json")).unwrap();
    let a = painted(0..4, 2, profile.clone()).unwrap();
    profile["mmu_segmented_region_max_width"] = json!(0.3);
    profile["mmu_segmented_region_interlocking_depth"] = json!(0.6);
    let b = painted(0..4, 2, profile.clone()).unwrap();
    assert_eq!(report(&a), report(&b));
    profile["interlocking_beam"] = json!(false);
    let c = painted(0..4, 2, profile).unwrap();
    assert_ne!(report(&b), report(&c));
    for layer in b.layers() {
        for m in layer.moves.iter().filter(|m| m.extrude) {
            for [x, y] in [m.from, m.to] {
                assert!(
                    (11.999..=20.001).contains(&x) && (34.999..=43.001).contains(&y),
                    "{m:?}"
                );
            }
        }
    }
}

#[test]
fn invalid_joint_options_are_rejected_even_without_paint() {
    for (k, v) in [
        ("interlocking_beam", 2.),
        ("interface_shells", 3.),
        ("interlocking_beam_width", 0.009),
        ("interlocking_beam_layer_count", 0.),
        ("interlocking_depth", 0.),
        ("interlocking_depth", 1.3),
        ("interlocking_boundary_avoidance", -1.),
        ("interlocking_orientation", -1.),
        ("interlocking_orientation", 360.1),
    ] {
        assert!(
            painted(0..0, 0, json!({k:v.to_string()})).is_err(),
            "{k} {v}"
        );
    }
}

#[test]
fn small_painted_roof_bridges_in_the_upper_filament() {
    use orca_rust_core::job::Role;
    for mode in ["classic", "arachne"] {
        for limit in [0, 15] {
            let job = painted(
                8..10,
                2,
                json!({
                    "wall_generator":mode, "top_color_penetration_layers":4,
                    "top_shell_layers":1,"bottom_shell_layers":1,
                    "top_shell_thickness":0,"bottom_shell_thickness":0,
                    "sparse_infill_density":"20%","sparse_infill_pattern":"rectilinear",
                    "infill_direction":0, "solid_infill_direction":0,
                    "minimum_sparse_infill_area":limit,"infill_wall_overlap":"15%",
                    "top_bottom_infill_wall_overlap":"25%"
                }),
            )
            .unwrap();
            let mut found = false;
            for (i, m) in job.layers()[6].moves.iter().enumerate() {
                if m.extrude && m.role == Role::InternalBridge {
                    found = true;
                    assert!(
                        job.painted(6)
                            .iter()
                            .any(|span| span.movement == i && span.filament == 2)
                    );
                }
            }
            assert_eq!(found, limit > 0, "{mode} {limit}");
        }
    }
}

#[test]
fn bridge_ends_cross_the_frame_without_repainting_its_walls() {
    use orca_rust_core::job::Role;
    for mode in ["classic", "arachne"] {
        for (faces, layer, axis) in [(8..10, 6, 0), (10..12, 3, 1)] {
            let job = painted(
                faces,
                2,
                json!({
                    "wall_generator":mode, "top_color_penetration_layers":4,
                    "bottom_color_penetration_layers":4,
                    "top_shell_layers":1,"bottom_shell_layers":1,
                    "top_shell_thickness":0,"bottom_shell_thickness":0,
                    "sparse_infill_density":"20%","sparse_infill_pattern":"rectilinear",
                    "infill_direction":0, "solid_infill_direction":0,
                    "infill_anchor_max":0, "minimum_sparse_infill_area":15,
                    "infill_wall_overlap":"15%", "top_bottom_infill_wall_overlap":"25%"
                }),
            )
            .unwrap();
            let origin = [16., 39.][axis];
            let mut rows = [0; 3];
            let mut frame_wall = false;
            for (i, m) in job.layers()[layer]
                .moves
                .iter()
                .enumerate()
                .filter(|(_, m)| m.extrude)
            {
                let painted = job
                    .painted(layer)
                    .iter()
                    .any(|span| span.movement == i && span.filament == 2);
                let a = m.from[axis] - origin;
                let b = m.to[axis] - origin;
                if m.role == Role::InternalBridge {
                    assert!(painted);
                    let strip = if a.max(b) < -2. {
                        0
                    } else if a.min(b) > 2. {
                        2
                    } else {
                        assert!(
                            a.abs().max(b.abs()) < 1.5,
                            "bridge crosses the inner wall {m:?}"
                        );
                        1
                    };
                    if (a - b).abs() > 0.5 {
                        rows[strip] += 1;
                    }
                } else if a.abs().max(b.abs()) > 3.7 {
                    assert!(!painted);
                    frame_wall = true;
                }
                assert_ne!(m.role, Role::Sparse);
            }
            assert!(frame_wall);
            assert_eq!(rows, [7, 6, 7], "{mode} on layer {layer}");
            let supports = job.layers()[layer - 1]
                .moves
                .iter()
                .filter(|m| {
                    m.extrude && m.role == Role::Solid && (m.from[axis] - origin).abs() > 3.
                })
                .count();
            assert_eq!(supports, 2);
        }
    }
}

#[test]
fn diagonal_bridge_ignores_rows_hidden_under_the_painted_boundary() {
    use orca_rust_core::job::Role;
    let job = painted(
        8..10,
        2,
        json!({
            "wall_generator":"arachne", "top_color_penetration_layers":4,
            "top_shell_layers":1,"bottom_shell_layers":1,
            "top_shell_thickness":0,"bottom_shell_thickness":0,
            "sparse_infill_density":"30%","sparse_infill_pattern":"rectilinear",
            "infill_direction":45,"solid_infill_direction":0, "infill_anchor_max":0,
            "minimum_sparse_infill_area":15,"infill_wall_overlap":"15%",
            "top_bottom_infill_wall_overlap":"25%"
        }),
    )
    .unwrap();
    let mut length = 0.;
    let mut sides = [false; 2];
    for m in job.layers()[6]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::InternalBridge)
    {
        let [x, y] = m.to;
        length += (x - m.from[0]).hypot(y - m.from[1]);
        if (x - 16.).abs() > 2. && (y - 39.).abs() > 2. {
            sides[usize::from(x > 16.)] = true;
        }
    }
    assert_eq!(sides, [true; 2]);
    // Orca 2.5.4 deposits 6.16 mm³ with a round 0.4 mm bead.
    let volume = length * std::f64::consts::PI * 0.2_f64.powi(2);
    assert!((volume - 6.16).abs() < 0.25, "{volume}");
}

#[test]
fn painted_bridges_follow_the_lower_infill_across_materials() {
    use orca_rust_core::job::Role;
    // Internal bridge volumes in Orca 2.5.4 with a round 0.4 mm bead.
    for (pattern, faces, layer, expected) in [
        ("crosshatch", 8..10, 6, 7.011),
        ("crosshatch", 10..12, 3, 7.845),
        ("grid", 8..10, 6, 7.906),
        ("gyroid", 10..12, 3, 7.840),
    ] {
        let job = painted(
            faces,
            2,
            json!({
                "wall_generator":"arachne", "top_color_penetration_layers":4,
                "bottom_color_penetration_layers":4,
                "top_shell_layers":1,"bottom_shell_layers":1,
                "top_shell_thickness":0,"bottom_shell_thickness":0,
                "sparse_infill_density":"15%","sparse_infill_pattern":pattern,
                "infill_direction":45,"solid_infill_direction":0, "infill_anchor_max":0,
                "minimum_sparse_infill_area":15,"infill_wall_overlap":"15%",
                "top_bottom_infill_wall_overlap":"25%"
            }),
        )
        .unwrap();
        let mut length = 0.;
        let mut direction = None;
        let mut ends = false;
        for (i, m) in job.layers()[layer]
            .moves
            .iter()
            .enumerate()
            .filter(|(_, m)| m.extrude && m.role == Role::InternalBridge)
        {
            assert!(
                job.painted(layer)
                    .iter()
                    .any(|span| span.movement == i && span.filament == 2)
            );
            ends |= (m.to[0] - 16.).abs().max((m.to[1] - 39.).abs()) > 2.;
            let dx = m.to[0] - m.from[0];
            let dy = m.to[1] - m.from[1];
            let dist = dx.hypot(dy);
            length += dist;
            // Ignore short connectors between the parallel bridge strands.
            if dist > 1.2 {
                let (x, y) = *direction.get_or_insert((dx / dist, dy / dist));
                assert!((x * dy - y * dx).abs() < 0.002, "{pattern} {layer} {m:?}");
            }
        }
        let volume = length * std::f64::consts::PI * 0.2_f64.powi(2);
        assert!(ends && direction.is_some());
        assert!(
            (volume - expected).abs() < 0.1,
            "{pattern} {layer} {volume}"
        );
    }
}

#[test]
fn painted_crossed_infill_uses_the_dominant_bridge_direction() {
    use orca_rust_core::job::Role;
    // OrcaSlicer 2.5.4. The central crossing remains in both Grid cases.
    // The wider frame exposes additional anchors at depth four.
    for mode in ["classic", "arachne"] {
        for (pattern, depth, angle, density, expected) in [
            ("grid", 3, 0, "20%", 90_f64),
            ("grid", 4, 0, "20%", 0.),
            ("grid", 4, 30, "20%", 30.),
            ("triangles", 4, 45, "15%", 15.),
            ("cubic", 4, 45, "15%", 15.),
            ("tri-hexagon", 4, 0, "20%", 150.),
            // These forecasts must precede the final short stitches.
            // Voting on the joined extrusion paths gives 170° and 169.5°.
            ("honeycomb", 4, 45, "15%", 105.),
            ("tpmsfk", 4, 0, "20%", 124.476),
        ] {
            let job = painted(
                10..12,
                2,
                json!({
                    "wall_generator":mode,"bottom_color_penetration_layers":depth,
                    "top_shell_layers":1,"bottom_shell_layers":1,
                    "top_shell_thickness":0,"bottom_shell_thickness":0,
                    "sparse_infill_density":density,"sparse_infill_pattern":pattern,
                    "infill_direction":angle,"solid_infill_direction":0,"infill_anchor_max":0,
                    "minimum_sparse_infill_area":(if depth==3 {20}else{15}),
                    "infill_wall_overlap":"15%","top_bottom_infill_wall_overlap":"25%"
                }),
            )
            .unwrap();
            let (sin, cos) = expected.to_radians().sin_cos();
            let mut aligned = 0.;
            let mut total = 0.;
            for m in job.layers()[depth - 1]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::InternalBridge)
            {
                let dx = m.to[0] - m.from[0];
                let dy = m.to[1] - m.from[1];
                let length = dx.hypot(dy);
                if length > 1.2 {
                    total += length;
                    if (dx * sin - dy * cos).abs() < 0.002 {
                        aligned += length;
                    }
                }
            }
            assert!(
                aligned > 0.8 * total,
                "{mode} {pattern} {depth} {angle}: {aligned} / {total}"
            );
        }
    }
}
