use orca_rust_core::{mesh::Mesh, process::*};
fn cube() -> Mesh {
    Mesh::from_stl(include_bytes!("../samples/cube.stl")).unwrap()
}
fn part() -> Plate {
    Plate {
        skins: 1,
        ..Default::default()
    }
}
fn section(p: &Plate) -> Plan {
    p.slice(Some(&cube())).unwrap()
}
fn has(plan: &Plan, role: Role) -> bool {
    plan.layers
        .iter()
        .flat_map(|l| &l.lines)
        .any(|l| l.role == role)
}
#[test]
fn walls_and_scars() {
    let mut p = part();
    let original = section(&p);
    assert_eq!(p.wall_order(0), [2, 1, 0]);
    assert_eq!(p.wall_order(1), [1, 0, 2]);
    assert!(p.inset(1, 0.2) < 1.5 * p.width);
    assert!(original.layers[1].lines[0].role == Role::Wall(1));
    p.scarf = 3.;
    p.seam = Seam::Front;
    let plan = section(&p);
    let total = |s: &Plan| {
        s.layers
            .iter()
            .flat_map(|l| &l.lines)
            .map(|l| l.filament)
            .sum::<f64>()
    };
    assert!((total(&plan) - total(&original)).abs() < 1e-5);
    assert!(!plan.layers[0].lines.iter().any(|l| l.role == Role::Scarf));
    assert!(
        plan.layers[1]
            .lines
            .iter()
            .any(|l| l.role == Role::Scarf && l.a[2] < l.b[2])
    );
    p.precise = false;
    assert!(p.inset(1, 0.2) < 1.5 * p.width);
}
#[test]
fn infill_and_hole() {
    let mesh = Mesh::from_stl(include_bytes!("../samples/hole.stl")).unwrap();
    for &kind in Fill::ALL {
        let p = Plate {
            polyholes: true,
            fill: kind,
            density: 45.,
            walls: 1,
            ..part()
        };
        let plan = p.slice(Some(&mesh)).unwrap();
        assert_eq!(plan.holes, 0);
        assert!(has(&plan, Role::Fill), "{kind:?}");
        for l in &plan.layers {
            for m in &l.lines {
                for k in 0..=20 {
                    let f = k as f64 / 20.;
                    assert!((0..2).any(|j| (m.a[j] + f * (m.b[j] - m.a[j]) - 150.).abs() >= 1.99));
                }
            }
        }
    }
}
#[test]
fn polygon_has_nominal_apothem() {
    let mut pts: Vec<_> = (0..60)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / 60.;
            [3. * a.cos(), 3. * a.sin()]
        })
        .collect();
    pts.push(pts[0]);
    let ring = polyhole(&pts, 0.4, 0).unwrap();
    assert_eq!(ring.len(), 13);
    assert_ne!(ring, polyhole(&pts, 0.4, 1).unwrap());
    for edge in ring.windows(2) {
        let [x, y] = edge[0];
        let [a, b] = edge[1];
        assert!(((x + a).hypot(y + b) / 2. - 3.).abs() < 1e-6);
    }
}
#[test]
fn adhesion_probe_and_bed_limits() {
    let mut p = Plate {
        ears: 4.,
        adaptive: true,
        ..part()
    };
    let plan = section(&p);
    assert_eq!(plan.ears, 4);
    assert!(has(&plan, Role::Ear));
    assert!(
        plan.layers
            .iter()
            .skip(1)
            .all(|l| l.lines.iter().all(|l| l.role != Role::Ear))
    );
    assert!(
        plan.gcode()
            .unwrap()
            .contains("BED_MESH_CALIBRATE MESH_MIN=")
    );
    let [a, b, c, d] = plan.probe.unwrap();
    assert!(a < 140. && b < 140. && c > 160. && d > 160.);
    p.offset[0] = 145.;
    assert!(p.slice(Some(&cube())).is_err());
}
#[test]
fn real_calibration_sweeps() {
    for &kind in &Calibration::ALL[1..] {
        let mut p = part();
        p.sweep = Sweep::new(kind);
        let plan = p.slice(None).unwrap();
        let g = plan.gcode().unwrap();
        assert_eq!(g.matches("; BAND ").count(), 5);
        assert!(plan.layers.iter().all(|l| !l.lines.is_empty()));
        assert_ne!(plan.layers[0].tune.band, plan.layers[99].tune.band);
        match kind {
            Calibration::Temperature => assert!(g.contains("M104 S230") && g.contains("M104 S210")),
            Calibration::Retraction => assert!(g.contains("E-1.60000")),
            Calibration::Pressure => assert!(g.contains("ADVANCE=0.060000")),
            Calibration::Flow => assert_eq!(plan.layers[99].tune.flow, 1.1),
            Calibration::Speed => assert_eq!(plan.layers[99].lines[0].speed, 90.),
            Calibration::Volumetric => {
                let l = plan.layers[99].lines[0];
                let d = (l.a[0] - l.b[0]).hypot(l.a[1] - l.b[1]);
                assert!(
                    (l.filament * std::f64::consts::PI * 0.875_f64.powi(2) * l.speed / d - 13.)
                        .abs()
                        < 1e-5
                )
            }
            _ => unreachable!(),
        }
    }
}
#[test]
fn copy_mirror_zones_and_one_stream() {
    for heads in [2, 4] {
        let mut p = part();
        p.printer.heads = heads;
        p.mode = Mode::Mirror;
        p.adaptive = true;
        let plan = section(&p);
        assert_eq!(plan.zones.len(), heads);
        assert!(plan.gcode().is_err());
        let x = plan.layers[0].lines[0].a;
        assert!((plan.instance(x, 1)[0] + x[0] - 600. / heads as f64).abs() < 1e-6);
        for pair in plan.zones.windows(2) {
            assert!(pair[1][0] - pair[0][2] >= 20.);
        }
        p.mode = Mode::Copy;
        p.printer.parallel_codes = ["PRIMARY".into(), "COPY".into(), "MIRROR".into()];
        let plan = section(&p);
        let g = plan.gcode().unwrap();
        assert!(g.contains("\nCOPY\n"));
        assert!(g.ends_with("PRIMARY\n"));
        assert_eq!(
            g.matches("G1 X").count(),
            plan.layers.iter().map(|l| l.lines.len()).sum::<usize>()
        );
        assert!(plan.probe.unwrap()[2] > 225.);
        p.printer.clearance = 100.;
        assert!(p.slice(Some(&cube())).is_err());
    }
}
#[test]
fn tilted_slices_and_floor() {
    let mut p = part();
    p.printer.tilt = 45.;
    p.supports = true;
    let plan = section(&p);
    assert!(plan.layers.len() > 30);
    for q in plan
        .layers
        .iter()
        .flat_map(|l| &l.lines)
        .flat_map(|m| [m.a, m.b])
    {
        let [_, y, z] = plan.machine_point(q);
        assert!(y >= 0. && z >= 0.);
        assert!((y * 0.5_f64.sqrt() - (q[2] - q[1]) * 0.5_f64.sqrt()).abs() < 1e-7);
    }
    assert!(plan.gcode().unwrap().contains("G1 X"));
    p.mode = Mode::Copy;
    assert!(p.slice(Some(&cube())).is_err());
}
#[test]
fn settings_and_invalid_states() {
    let mut p = part();
    assert_eq!(Plate::from_json(&p.json().unwrap()).unwrap(), p);
    p.width = f64::NAN;
    assert!(p.slice(None).is_err());
    let presets = Printer::presets();
    assert!(presets.len() >= 25);
    for printer in presets {
        let p = Plate { printer, ..part() };
        assert!(p.slice(Some(&cube())).is_ok(), "{}", p.printer.name);
    }
}
#[test]
fn overhang_support_interface_block_and_trim() {
    let mut p = Plate {
        supports: true,
        sweep: Sweep::new(Calibration::Temperature),
        ..part()
    };
    let plan = p.slice(None).unwrap();
    assert!(has(&plan, Role::Support) && has(&plan, Role::Interface));
    assert!(plan.layers.iter().any(|l| l.unsupported > 0.));
    p.zones.push(Zone {
        kind: ZoneKind::Block,
        bounds: [100., 100., 200., 200.],
    });
    let blocked = p.slice(None).unwrap();
    assert!(!has(&blocked, Role::Support) && !has(&blocked, Role::Interface));
    p.optimize = true;
    let trimmed = p.slice(None).unwrap();
    assert!(trimmed.modified_area > 0.);
}
#[test]
fn circular_hole_end_to_end_and_belt_support() {
    let mesh = Mesh::from_stl(include_bytes!("../samples/polyhole.stl")).unwrap();
    let p = Plate {
        polyholes: true,
        twist: true,
        scarf: 3.,
        ears: 4.,
        ..part()
    };
    let plan = p.slice(Some(&mesh)).unwrap();
    assert_eq!(plan.holes, 25);
    assert_eq!(plan.ears, 4);
    let outer = |i: usize| {
        plan.layers[i]
            .lines
            .iter()
            .filter(|l| l.role == Role::Wall(0))
            .map(|l| l.a[0])
            .collect::<Vec<_>>()
    };
    assert_ne!(outer(2), outer(3));
    let mesh = Mesh::from_stl(include_bytes!("../samples/overhang.stl")).unwrap();
    let mut p = Plate {
        supports: true,
        ..part()
    };
    let plan = p.slice(Some(&mesh)).unwrap();
    assert!(has(&plan, Role::Support));
    assert!(
        !plan.layers[49]
            .lines
            .iter()
            .any(|l| l.role == Role::Interface)
    );
    assert!(
        plan.layers[48]
            .lines
            .iter()
            .any(|l| l.role == Role::Interface)
    );
    p.printer.tilt = 45.;
    let plan = p.slice(Some(&mesh)).unwrap();
    assert!(has(&plan, Role::Support));
    for line in plan.layers.iter().flat_map(|l| &l.lines) {
        for point in [line.a, line.b] {
            assert!(plan.machine_point(point)[1] >= 0.);
        }
    }
}

#[test]
fn probe_limits_are_independent_of_printer_bounds() {
    let mut p = Plate {
        adaptive: true,
        margin: 20.,
        probe_insets: [138., 140., 135., 130.],
        ..part()
    };
    let plan = section(&p);
    assert_eq!(plan.probe.unwrap(), [138., 140., 165., 170.]);
    p.offset[0] = 110.;
    assert!(p.slice(Some(&cube())).is_err());
    p.offset[0] = 0.;
    p.printer.dialect = Dialect::Marlin;
    assert!(
        section(&p)
            .gcode()
            .unwrap()
            .contains("G29 L138.000 F140.000 R165.000 B170.000")
    );
}

#[test]
fn classic_precise_wall_spacing_matches_stable_orca() {
    // Measured on layer five of this square, with Classic, 0.20 mm
    // initial/nominal height and 0.40 mm outer/inner width in Orca 2.5.4.
    for (order, expected_order) in [
        (Order::Inside, [2, 1, 0]),
        (Order::Outside, [0, 1, 2]),
        (Order::Sandwich, [1, 0, 2]),
    ] {
        for precise in [false, true] {
            let p = Plate {
                order,
                precise,
                width: 0.4,
                height: 0.2,
                walls: 3,
                ..part()
            };
            let plan = section(&p);
            let layer = &plan.layers[4];
            assert!((layer.z - 1.0).abs() < 1e-6);
            let mut left = [f64::INFINITY; 3];
            let mut order_seen = Vec::new();
            for line in &layer.lines {
                if let Role::Wall(i) = line.role {
                    if !order_seen.contains(&i) {
                        order_seen.push(i);
                    }
                    if (line.a[0] - line.b[0]).abs() < 1e-6
                        && (line.a[1] - line.b[1]).abs() > 1.0
                        && line.filament > 0.0
                    {
                        left[i] = left[i].min(line.a[0]);
                    }
                }
            }
            assert_eq!(order_seen, expected_order);
            let first_gap = if precise && order == Order::Inside {
                0.400
            } else {
                0.357
            };
            for (i, expected) in [first_gap, 0.357].into_iter().enumerate() {
                let actual = left[i + 1] - left[i];
                assert!(
                    (actual - expected).abs() < 0.001,
                    "{order:?}, precise={precise}, gap {i}: expected {expected}, got {actual}"
                );
            }
        }
    }
}

#[test]
fn a1_cad_preserves_experimental_precise_wall_spacing() {
    let p = Plate {
        non_planar_a1: true,
        order: Order::Sandwich,
        precise: true,
        width: 0.4,
        ..part()
    };
    assert!((p.inset(1, 0.2) - p.inset(0, 0.2) - 0.4).abs() < 1e-8);
}
