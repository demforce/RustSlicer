mod support;
use orca_rust_core::{
    geometry::{self, Path},
    infill::Pattern,
    job::{Engine, Job, Role, Settings},
    mesh::{Mesh, Triangle},
    profile::{Filament, Printer, Profile},
};
use std::sync::Arc;
use support::{stock, stock_inner};
const SETTINGS: Settings = Settings {
    volume: Printer::MARLIN.volume,
    position: [10., 10.],
    height: 0.2,
    width: 0.4,
};

fn box_mesh(parts: &[([f64; 3], [f64; 3])]) -> Mesh {
    let unit = stock(8., false);
    let mut faces = Vec::<Triangle>::new();
    for &(lo, hi) in parts {
        faces.extend(
            unit.triangles()
                .iter()
                .map(|t| t.map(|p| std::array::from_fn(|i| lo[i] + p[i] * (hi[i] - lo[i]) / 8.))),
        );
    }
    let mut bytes = vec![0; 80];
    bytes.extend((faces.len() as u32).to_le_bytes());
    for face in faces {
        bytes.extend([0; 12]);
        for x in face.into_iter().flatten() {
            bytes.extend((x as f32).to_le_bytes());
        }
        bytes.extend([0; 2]);
    }
    Mesh::from_stl(&bytes).unwrap()
}

#[test]
fn clipping_preserves_concavity_multiple_holes_and_islands() {
    let outline = vec![
        [0., 0.],
        [20., 0.],
        [20., 12.],
        [15., 12.],
        [15., 8.],
        [0., 8.],
    ];
    let hole = |x: f64| -> Path {
        (0..50)
            .rev()
            .map(|i| {
                let angle = i as f64 * std::f64::consts::TAU / 50.;
                [x + angle.cos() * 2., 4. + angle.sin() * 2.]
            })
            .collect()
    };
    let area = geometry::normalize(&[
        outline,
        hole(4.),
        hole(11.),
        vec![[24., 0.], [27., 0.], [27., 8.], [24., 8.]],
    ]);
    assert_eq!(area.len(), 2);
    assert!(!geometry::contains(&area, [3., 10.]));
    assert!(geometry::contains(&area, [17., 10.]));
    let inner = geometry::inset(&area, 0.2);
    let cut = geometry::clip(&[vec![[-1., 4.], [30., 4.]]], &inner);
    assert_eq!(cut.len(), 4);
    for line in cut {
        for pair in line.windows(2) {
            for i in 0..=50 {
                let p = std::array::from_fn(|j| {
                    pair[0][j] + (pair[1][j] - pair[0][j]) * i as f64 / 50.
                });
                assert!(geometry::contains(&area, p));
            }
        }
    }
}

#[test]
fn rotated_hole_is_empty_for_all_patterns_even_between_vertices() {
    let m = stock(2., true).transformed([0., 0., 37.], 2.).unwrap();
    let mut profile = Profile::default();
    let (sin, cos) = 37f64.to_radians().sin_cos();
    for pattern in [Pattern::Rectilinear, Pattern::Grid, Pattern::Gyroid] {
        profile.process.pattern = pattern;
        let job = Job::with_profile(&m, SETTINGS, profile).unwrap();
        let layers = job.layers();
        assert_eq!(layers.len(), 20);
        for (index, role) in [
            (0, Role::Bottom),
            (9, Role::Infill),
            (19, Role::Top),
            (0, Role::Outer),
            (0, Role::Inner),
        ] {
            assert!(layers[index].moves.iter().any(|m| m.role == role));
        }
        let mut last = [0., 0.];
        for m in layers.iter().flat_map(|l| &l.moves) {
            assert_eq!(m.from, last);
            last = m.to;
            if !m.extrude {
                continue;
            }
            for j in 0..=16 {
                let [x, y]: [f64; 2] = std::array::from_fn(|k| {
                    m.from[k] + (m.to[k] - m.from[k]) * j as f64 / 16. - 14.
                });
                let d = (cos * x + sin * y).abs().max((cos * y - sin * x).abs());
                assert!((4.0..=8.).contains(&d), "{pattern:?} {d} {m:?}");
            }
        }
    }
}

#[test]
fn reduced_width_one_bead_and_tapered_widths() {
    let job = Job::with_profile(&stock_inner(2., Some(0.3)), SETTINGS, Profile::default()).unwrap();
    for l in job.layers() {
        let walls: Vec<_> = l.moves.iter().filter(|m| m.extrude).collect();
        assert_eq!(walls.len(), 4);
        assert!(
            walls
                .iter()
                .all(|m| m.role == Role::Thin && (m.width - 0.30).abs() < 1e-5)
        );
    }
    let region = vec![vec![[0., 0.], [8., 0.], [8., 0.48], [0., 0.30]]];
    let (line, widths) = geometry::tapered(&region, 0.26, 0.55).unwrap();
    assert_eq!(widths.len(), line.len() - 1);
    assert!((widths[0] - widths.last().unwrap()).abs() > 0.14);
    assert!(Job::with_profile(&stock_inner(2., Some(0.1)), SETTINGS, Profile::default()).is_err());
}

#[test]
fn bridge_is_anchored_and_overhangs_use_bridge_speed() {
    let m = box_mesh(&[
        ([0., 0., 0.], [4., 8., 1.]),
        ([12., 0., 0.], [16., 8., 1.]),
        ([-1., -1., 1.], [17., 9., 2.]),
    ]);
    let job = Job::with_profile(&m, SETTINGS, Profile::default()).unwrap();
    let moves = &job.layers()[5].moves;
    assert!(moves.iter().any(|m| m.role == Role::Overhang));
    assert!(moves.iter().any(|m| m.role == Role::Overhang && m.contour));
    assert!(job.simulation_gcode().contains(";TYPE:Sbalzo interno"));
    let bridges: Vec<_> = moves.iter().filter(|m| m.role == Role::Bridge).collect();
    assert!(!bridges.is_empty());
    for m in bridges {
        assert!(m.from[0].min(m.to[0]) < 14. && m.from[0].max(m.to[0]) > 22.);
        assert_eq!(job.speed(5, m), job.profile().process.bridge);
    }
    assert!(job.marlin_gcode().unwrap().contains("M106 S255"));
}

#[test]
fn incomplete_regions_are_reported_and_simulation_only() {
    let m = box_mesh(&[([0., 0., 0.], [5., 5., 1.]), ([7., 0., 0.], [7.1, 2., 1.])]);
    let job = Job::with_profile(&m, SETTINGS, Profile::default()).unwrap();
    assert_eq!(job.estimate().omitted, 5);
    for layer in job.layers() {
        assert_eq!(layer.omitted_bounds.len(), 1);
        let [lo, hi] = layer.omitted_bounds[0];
        assert!((lo[0] - SETTINGS.position[0] - 7.).abs() < 1e-5);
        assert!((hi[0] - lo[0] - 0.1).abs() < 1e-5);
        assert!((hi[1] - lo[1] - 2.).abs() < 1e-5);
    }
    assert!(job.simulation_gcode().contains("WARNING"));
    assert!(job.marlin_gcode().is_err());
}

#[test]
fn marlin_lifecycle_limits_retraction_estimates_and_preview() {
    let mut profile = Profile {
        filament: Filament::PETG,
        ..Profile::default()
    };
    profile.filament.max_flow = 2.;
    let model = stock(2., true);
    let job = Job::with_profile(&model, SETTINGS, profile).unwrap();
    let code = job.marlin_gcode().unwrap();
    assert!(code.contains("M190 S75\nG28\nG1 Z5 F300\nM104 S235\nM109 S235\nM204 P500 T500"));
    if let Some(path) = std::env::var_os("ORCARUST_TEST_MARLIN") {
        use std::io::Write;
        std::fs::File::create_new(path)
            .unwrap()
            .write_all(code.as_bytes())
            .unwrap();
    }
    assert!(code.contains("M106 S102"));
    assert!(code.ends_with("M104 S0\nM140 S0\nM107\nG1 Z7.000000 F300\nM400\nM84\n"));
    assert!(code.contains("G1 E-0.8000"));
    assert_eq!(
        code.matches("G1 E-").count(),
        code.matches("G1 E0.8000").count()
    );
    let mut lines = code.lines().filter(|l| l.starts_with("G1 X"));
    let mut filament = 0.;
    for (i, l) in job.layers().iter().enumerate() {
        for m in &l.moves {
            assert!(job.flow(i, m) <= 2. + 1e-8);
            let line = lines.next().unwrap();
            assert!(line.starts_with(&format!("G1 X{:.6} Y{:.6}", m.to[0], m.to[1])));
            assert!(line.ends_with(&format!(" F{:.2}", job.speed(i, m) * 60.)));
            if m.extrude {
                filament += line.split_whitespace().nth(3).unwrap()[1..]
                    .parse::<f64>()
                    .unwrap();
            }
        }
    }
    assert!(lines.next().is_none());
    let e = job.estimate();
    assert!((e.filament_mm - filament).abs() < 0.0001 && e.seconds > 0. && e.grams > 0.);
    profile.printer.nozzle = 0.6;
    assert!(
        Job::with_profile(&model, SETTINGS, profile)
            .unwrap()
            .marlin_gcode()
            .is_err()
    );
    profile.process.density = f64::NAN;
    assert!(Job::with_profile(&model, SETTINGS, profile).is_err());
}
#[test]
fn deterministic_parallelism_and_stage_invalidation() {
    let mesh = Arc::new(stock(2., false));
    let mut engine = Engine::default();
    let mut s = SETTINGS;
    let mut p = Profile::default();
    let serial = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(|| Job::with_profile(&mesh, s, p).unwrap().simulation_gcode());
    let first = engine
        .prepare(mesh.clone(), s, p)
        .unwrap()
        .simulation_gcode();
    assert_eq!(serial, first);
    p.process.speed = 28.;
    let changed = engine
        .prepare(mesh.clone(), s, p)
        .unwrap()
        .simulation_gcode();
    assert_ne!(first, changed);
    assert_eq!((engine.slices, engine.plans), (1, 1));
    p.process.density = 0.;
    let job = engine.prepare(mesh.clone(), s, p).unwrap();
    assert!(!job.layers()[4].moves.iter().any(|m| m.role == Role::Infill));
    assert_eq!((engine.slices, engine.plans), (1, 2));
    s.height = 0.1;
    assert_eq!(engine.prepare(mesh, s, p).unwrap().layers().len(), 20);
    assert_eq!((engine.slices, engine.plans), (2, 3));
}

#[test]
fn horizontal_step_at_midplane_keeps_both_closed_sides() {
    let m = box_mesh(&[([0., 0., 0.], [4., 4., 0.3]), ([1., 1., 0.3], [6., 6., 1.])]);
    let layers = orca_rust_core::slice::contours(&m, SETTINGS.volume, [0., 0.], 0.2).unwrap();
    let section = geometry::normalize(&layers[1].contours);
    assert!(geometry::contains(&section, [0.5, 0.5]));
    assert!(geometry::contains(&section, [5., 5.]));
    assert!(geometry::contains(&section, [2., 2.]));
    assert!(!geometry::contains(&section, [5., 0.5]));
}
