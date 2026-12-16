use orca_rust_core::{
    job::{Settings, simulation::Simulation, toolpath::Extrusion},
    machine::BAMBU,
    mesh::Mesh,
};

fn demo() -> Simulation {
    let mesh = Mesh::from_stl(include_bytes!("../samples/ridge.stl")).unwrap();
    let m = BAMBU[0].with_cad(true).unwrap();
    Simulation::prepare(
        &mesh,
        Settings {
            volume: m.volume,
            position: [114., 114.],
            height: 0.2,
            width: 0.4,
        },
        Some(m),
    )
    .unwrap()
}

#[test]
fn full_a1_sequences_and_flow_models() {
    let sim = demo();
    let out = sim.export_a1(Extrusion::Projected).unwrap();
    let xyz = sim.export_a1(Extrusion::Spatial).unwrap();
    let g = out.gcode();
    assert!(g.contains("G29 A1 X124 Y124 I8 J8"));
    assert!(g.contains("G1 Z2.4 F900"));
    assert!(g.contains("M104 S0") && g.contains("M140 S0"));
    assert_eq!(g.matches("; CHANGE_LAYER\n").count(), 8);
    assert!(xyz.report().filament_mm > out.report().filament_mm);
    assert!(out.report().peak_flow <= 21. && out.report().peak_z <= 30.);
    assert_eq!(out.report().deposits, 320);
    assert!(out.report().volumes.spatial > out.report().volumes.projected);
}
#[test]
fn three_mf_preserves_machine_code_and_layer_metadata() {
    use std::io::{Cursor, Read};
    let out = demo().export_a1(Extrusion::Projected).unwrap();
    let bytes = out.three_mf().unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut read = |name: &str| {
        let mut data = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut data)
            .unwrap();
        data
    };
    assert_eq!(read("Metadata/plate_1.gcode"), out.gcode());
    let info = read("Metadata/slice_info.config");
    assert!(info.contains("layer_ranges=\"0 7\"") && !info.contains('@'));
    assert!(read("3D/3dmodel.model").contains("<triangle "));
}

#[test]
fn replay_uses_written_xyz_feed_and_extruder_only_time() {
    let sim = demo();
    let out = sim.export_a1(Extrusion::Projected).unwrap();
    let bytes = out.three_mf().unwrap();
    for file in [out.gcode().as_bytes(), bytes.as_slice()] {
        let view = Simulation::replay_a1(file).unwrap();
        assert!(view.is_replay() && view.exportable().is_none());
        assert_eq!(view.toolhead(), sim.toolhead());
        assert!(view.alerts().is_empty());
        assert!((view.duration() - out.report().seconds).abs() < 0.0001);
        assert!(view.steps()[0].end > 0. && view.steps()[0].to == [158., 1., 0.2]);
        let deposited = |s: &Simulation| {
            s.steps()
                .iter()
                .filter(|m| m.thickness > 0.)
                .map(|m| m.to)
                .collect::<Vec<_>>()
        };
        let actual = deposited(&view);
        assert_eq!(actual.len(), out.report().deposits);
        for (a, b) in actual.iter().zip(deposited(&sim)) {
            assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-6));
        }
    }
    let tampered = out.gcode().replacen("G21", "G20", 1);
    assert!(Simulation::replay_a1(tampered.as_bytes()).is_err());
    let unsafe_feed = out.gcode().replace("F600\n", "F999999\n");
    let (body, _) = unsafe_feed.rsplit_once("; ORCA_CRC32 ").unwrap();
    let modified = format!(
        "{body}; ORCA_CRC32 {:08X}\n",
        crc32fast::hash(body.as_bytes())
    );
    assert!(Simulation::replay_a1(modified.as_bytes()).is_err());
    assert!(Simulation::replay_a1(b"G1 X32 Y49 F3000").is_err());
    assert!(Simulation::replay_a1(&bytes[..bytes.len() / 2]).is_err());
}

#[test]
fn parametric_library_roundtrip_both_models() {
    use orca_rust_core::models::{Sample, Shape};
    let m = BAMBU[0].with_cad(true).unwrap();
    for shape in Shape::ALL {
        let sample = Sample {
            shape,
            ..Default::default()
        };
        let mesh = Mesh::from_stl(&sample.stl().unwrap()).unwrap();
        assert_eq!(mesh.face_count(), 96);
        let sim = Simulation::prepare(
            &mesh,
            Settings {
                volume: m.volume,
                position: [122.; 2],
                height: 0.2,
                width: 0.4,
            },
            Some(m),
        )
        .unwrap();
        assert_eq!(sim.layer_count(), 10);
        assert!(sim.slope(0) == 0. && sim.slope(9) > 0.);
        for mode in [Extrusion::Projected, Extrusion::Spatial] {
            let out = sim.export_a1(mode).unwrap();
            let report = out.report();
            assert!(report.volumes.spatial > report.volumes.projected);
            assert_eq!(report.bbox, [122., 122., 134., 134.]);
            let sim = Simulation::replay_a1(&out.three_mf().unwrap()).unwrap();
            assert_eq!(sim.steps().len(), 3238);
            assert!(sim.alerts().is_empty());
        }
    }
    assert!(
        Sample {
            relief: f64::NAN,
            ..Default::default()
        }
        .stl()
        .is_err()
    );
}
#[test]
fn rejects_planar_and_non_cad() {
    let mesh = Mesh::from_stl(include_bytes!("../samples/cube.stl")).unwrap();
    let m = BAMBU[0];
    let settings = Settings {
        volume: m.volume,
        position: [114.; 2],
        height: 0.2,
        width: 0.4,
    };
    for head in [None, Some(m)] {
        let sim = Simulation::prepare(&mesh, settings, head).unwrap();
        assert!(sim.export_a1(Extrusion::Projected).is_err());
    }
}

fn flat_case(stl: &[u8]) -> Simulation {
    let m = BAMBU[0].with_cad(true).unwrap();
    Simulation::prepare(
        &Mesh::from_stl(stl).unwrap(),
        Settings {
            volume: m.volume,
            position: [114., 114.],
            height: 0.2,
            width: 0.4,
        },
        Some(m),
    )
    .unwrap()
}

#[test]
fn short_links_and_first_layer_outline_volume() {
    for (stl, pulls, reference) in [
        (
            include_bytes!("../samples/cube.stl").as_slice(),
            21,
            12.409811,
        ),
        (
            include_bytes!("../samples/hole.stl").as_slice(),
            61,
            8.912387,
        ),
    ] {
        let sim = flat_case(stl);
        let output = sim.export_a1(Extrusion::Projected).unwrap();
        let body = output
            .gcode()
            .split_once("; ORCA_RUST_A1_MODEL_BEGIN v2\n")
            .unwrap()
            .1
            .split_once("; ORCA_RUST_A1_MODEL_END")
            .unwrap()
            .0;
        assert_eq!(body.matches("G1 E-").count(), pulls);
        assert_eq!(body.matches("G1 E0.80000000").count(), pulls - 1);
        let first = body.split("; CHANGE_LAYER\n").nth(1).unwrap();
        let e: f64 = first
            .lines()
            .filter(|l| l.starts_with("G1 X"))
            .flat_map(str::split_ascii_whitespace)
            .filter_map(|s| s.strip_prefix('E'))
            .map(|s| s.parse::<f64>().unwrap())
            .sum();
        let volume = e * std::f64::consts::PI * 0.875_f64.powi(2);
        assert!((volume / reference - 1.).abs() < 0.03);
    }
}

#[test]
fn conditional_service_and_recovery_cannot_be_substituted() {
    let out = demo().export_a1(Extrusion::Projected).unwrap();
    let (body, _) = out.gcode().rsplit_once("; ORCA_CRC32 ").unwrap();
    assert_eq!(body.matches("\nG39 S1\n").count(), 1);
    assert_eq!(body.matches("\nG39.3 S1\n").count(), 5);
    assert_eq!(body.matches("\n; SKIPTYPE: timelapse\n").count(), 8);
    for (from, to) in [
        ("\nM1003 S1\n", "\n"),
        ("\nM1003 S0\n", "\n"),
        ("\nG39 S1\n", "\nG39 S0\n"),
        ("\nG0 X261 Y250 F20000\n", "\nG0 X262 Y250 F20000\n"),
        ("\n; SKIPPABLE_END\nG90\n", "\n; SKIPPABLE_END\nG91\n"),
        ("\nM991 S0 P1\n", "\n"),
        ("\n; ORCA_FIRST_WALLS ", "\n; ORCA_FIRST_WALLS 9"),
    ] {
        let changed = body.replacen(from, to, 1);
        assert!(body != changed);
        let candidate = format!(
            "{changed}; ORCA_CRC32 {:08X}\n",
            crc32fast::hash(changed.as_bytes())
        );
        assert!(
            Simulation::replay_a1(candidate.as_bytes()).is_err(),
            "{from}"
        );
    }
}

#[test]
fn xyz_diagonal_ramp_from_stl_to_machine_replay() {
    use orca_rust_core::models::Sample;
    let settings = Settings {
        volume: BAMBU[0].volume,
        position: [122.; 2],
        height: 0.2,
        width: 0.4,
    };
    let hole = Mesh::from_stl(include_bytes!("../samples/hole.stl")).unwrap();
    assert!(Simulation::a1_diagonal_test(&hole, settings).is_err());
    let mesh = Mesh::from_stl(&Sample::default().stl().unwrap()).unwrap();
    let sim = Simulation::a1_diagonal_test(&mesh, settings).unwrap();
    assert!(sim.alerts().is_empty());
    for mode in [Extrusion::Projected, Extrusion::Spatial] {
        let out = sim.export_a1(mode).unwrap();
        let body = out
            .gcode()
            .split_once("; ORCA_RUST_A1_MODEL_BEGIN v2\n")
            .unwrap()
            .1
            .split_once("; ORCA_RUST_A1_MODEL_END")
            .unwrap()
            .0;
        assert_eq!(body.matches("G1 E-").count(), 21);
        let replay = Simulation::replay_a1(&out.three_mf().unwrap()).unwrap();
        assert!(replay.alerts().is_empty());
        let mut counts = [[0; 2]; 10];
        for (i, step) in replay.steps().iter().enumerate() {
            if step.thickness == 0. {
                continue;
            }
            let [x, y, z] = step.to;
            let [a, b, c] = replay.from(i);
            let target = 0.2 + step.layer as f64 * (1.4 + (x - 122.) / 30.) / 9.;
            assert!((target - z).abs() < 0.000002);
            if x != a && y != b {
                assert!(((x - a) + (y - b)).abs() < 0.000002);
                if step.layer == 0 {
                    assert_eq!(c, z);
                } else {
                    assert!((x - a) * (z - c) > 0.);
                    counts[step.layer][usize::from(z > c)] += 1;
                }
            }
        }
        assert_eq!(counts[0], [0, 0]);
        for [up, down] in &counts[1..] {
            assert!(*up > 0 && *down > 0);
            assert_eq!(up + down, 312);
        }
    }
}
