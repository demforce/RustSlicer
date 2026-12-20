use orca_rust_core::{
    job::{Job, Settings},
    slice::Volume,
};
mod support;
use support::{stock, stock_inner};
const SETTINGS: Settings = Settings {
    volume: Volume {
        x: 100.,
        y: 100.,
        z: 100.,
    },
    position: [10., 10.],
    height: 0.2,
    width: 0.4,
};
#[test]
fn export_uses_exactly_the_preview_destinations_and_is_simulation_only() {
    let job = Job::prepare(&stock(2., true), SETTINGS).unwrap();
    assert_eq!(job.layers().len(), 10);
    assert!((job.layers()[0].z - 0.2).abs() < 1e-8);
    assert!((job.layers()[9].z - 2.).abs() < 1e-8);
    let code = job.simulation_gcode();
    assert!(code.starts_with("; SIMULATION ONLY"));
    assert!(
        !code
            .lines()
            .any(|l| l.starts_with("M104") || l.starts_with("M109") || l.starts_with("G28"))
    );
    let moves = code
        .lines()
        .filter(|l| l.starts_with("G1 X"))
        .collect::<Vec<_>>();
    let preview = job
        .layers()
        .iter()
        .flat_map(|l| &l.moves)
        .collect::<Vec<_>>();
    assert_eq!(moves.len(), preview.len());
    assert!(preview.iter().any(|m| m.extrude));
    for (line, m) in moves.iter().zip(preview) {
        assert!(line.starts_with(&format!("G1 X{:.6} Y{:.6}", m.to[0], m.to[1])));
        assert_eq!(line.contains(" E"), m.extrude);
        if m.extrude {
            let mid = [(m.from[0] + m.to[0]) / 2., (m.from[1] + m.to[1]) / 2.];
            assert!(!(12. ..16.).contains(&mid[0]) || !(12. ..16.).contains(&mid[1]));
        }
    }
}
#[test]
fn invalid_extrusion_width_and_volume_are_errors() {
    assert!(
        Job::prepare(
            &stock(2., false),
            Settings {
                width: 100.,
                ..SETTINGS
            }
        )
        .is_err()
    );
    assert!(
        Job::prepare(
            &stock(2., false),
            Settings {
                position: [95., 0.],
                ..SETTINGS
            }
        )
        .is_err()
    );
    assert!(
        Job::prepare(
            &stock(2., true),
            Settings {
                width: 0.4,
                ..SETTINGS
            }
        )
        .is_ok()
    );
}

#[test]
fn thin_wall_is_recovered_by_default_and_diagnosed_in_classic() {
    let mesh = stock_inner(2., Some(0.3));
    assert!(Job::prepare(&mesh, SETTINGS).is_ok());
    let result = Job::prepare_configured(
        &mesh,
        SETTINGS,
        Process::default(),
        orca_rust_core::walls::WallSettings::classic(),
    )
    .unwrap_err();
    assert!(result.contains("troppo sottile"));
}

use orca_rust_core::job::{Infill, Process, Role};

#[test]
fn walls_grid_and_independent_skin_depths() {
    let process = Process {
        walls: 2,
        density: 30,
        pattern: Infill::Grid,
        top: 2,
        bottom: 1,
        angle: 0.,
    };
    let job = Job::prepare_with(&stock(2., false), SETTINGS, process).unwrap();
    let mut last = [0., 0.];
    for (i, layer) in job.layers().iter().enumerate() {
        let skin = i == 0 || i >= 8;
        let has = |role| layer.moves.iter().any(|m| m.role == role);
        assert!(has(Role::OuterWall) && has(Role::InnerWall));
        assert_eq!(
            layer.moves.iter().any(|m| m.role.is_solid()),
            skin || i == 7
        );
        assert_eq!(has(Role::InternalBridge), i == 8);
        assert_eq!(has(Role::Sparse), !skin);
        if !skin {
            for axis in 0..2 {
                assert!(layer.moves.iter().any(|m|m.role==Role::Sparse && (m.from[axis]-m.to[axis]).abs()<1e-6));
            }
        }
        for m in &layer.moves {
            assert_eq!(m.from, last);
            assert_eq!(m.extrude, m.role != Role::Travel);
            last = m.to;
        }
    }
    assert!(job.simulation_gcode().contains(";TYPE:Inner wall"));
    assert!(job.distance(Role::Sparse) > 0.);
}

#[test]
fn rotated_fill_avoids_the_entire_hole_and_alternates() {
    use geo::{Intersects, Line, Rect};
    let void = Rect::new((12., 12.), (16., 16.));
    let p = Process {
        angle: 27.,
        density: 40,
        top: 0,
        bottom: 0,
        ..Process::default()
    };
    let mesh = stock(2., true);
    let mut motion = orca_rust_core::profile::Motion::default();
    motion.surface.anchor_max.value = 0.;
    let job = Job::prepare_profile(&mesh, SETTINGS, p, Default::default(), motion).unwrap();
    let linked = Job::prepare_with(&mesh, SETTINGS, p).unwrap();
    assert!(linked.distance(Role::Travel) < job.distance(Role::Travel));
    assert!(linked.distance(Role::Sparse) > job.distance(Role::Sparse));
    for layer in linked.layers() {
        for m in layer.moves.iter().filter(|m| m.extrude) {
            assert!(!void.intersects(&Line::new(m.from, m.to)));
        }
    }
    for (i, layer) in job.layers().iter().enumerate() {
        let angle = (27. + 90. * (i % 2) as f64).to_radians();
        for m in layer.moves.iter().filter(|m| m.extrude) {
            assert!(!void.intersects(&Line::new(m.from, m.to)));
            if m.role == Role::Sparse {
                let [x, y] = m.from;
                assert!(((m.to[0] - x) * angle.sin() - (m.to[1] - y) * angle.cos()).abs() < 1e-6);
            }
        }
    }
    assert!(job.distance(Role::Sparse) > 0.);
    let hollow = Job::prepare_with(&mesh, SETTINGS, Process { density: 0, ..p }).unwrap();
    assert_eq!(
        hollow.distance(Role::Solid) + hollow.distance(Role::Sparse),
        0.
    );
    assert_eq!(
        linked.simulation_gcode(),
        Job::prepare_with(&mesh, SETTINGS, p)
            .unwrap()
            .simulation_gcode()
    );
}

#[test]
fn rejects_bad_process_settings() {
    let p = Process::default();
    for bad in [
        Process { walls: 0, ..p },
        Process { walls: 11, ..p },
        Process { density: 101, ..p },
        Process {
            angle: f64::NAN,
            ..p
        },
        Process {
            bottom: Process::MAX_SHELL_LAYERS + 1,
            ..p
        },
        Process {
            top: Process::MAX_SHELL_LAYERS + 1,
            ..p
        },
    ] {
        assert!(Job::prepare_with(&stock(1., false), SETTINGS, bad).is_err());
    }
}

#[test]
fn reused_paths_are_continuous_and_respect_the_move_limit() {
    let mesh = stock(100., true);
    let job = Job::prepare(&mesh, SETTINGS).unwrap();
    assert!(
        job.layers()
            .windows(2)
            .all(|pair| pair[0].moves.last().unwrap().to == pair[1].moves[0].from)
    );
    let settings = Settings {
        height: 0.02,
        width: 0.15,
        ..SETTINGS
    };
    // Force the raster. Adaptive narrow fill needs far fewer moves on this frame.
    let mut motion = orca_rust_core::profile::Motion::default();
    motion.surface.detect_narrow = false;
    let result = Job::prepare_profile(
        &mesh,
        settings,
        Process {
            walls: 6,
            ..Process::default()
        },
        Default::default(),
        motion,
    );
    assert!(matches!(result, Err(error) if error.contains("Troppi movimenti")));
}

#[test]
fn export_uses_rounded_bead_area_and_actual_layer_thickness() {
    let job = Job::prepare(&stock(0.5, false), SETTINGS).unwrap();
    let code = job.simulation_gcode();
    for (layer, block) in job.layers().iter().zip(code.split(";LAYER:").skip(1)) {
        let first = block
            .lines()
            .find(|line| line.starts_with("G1 X") && line.contains(" E"))
            .unwrap();
        let e: f64 = first
            .split_whitespace()
            .find_map(|s| s.strip_prefix('E'))
            .unwrap()
            .parse()
            .unwrap();
        let h = layer.thickness;
        let area = (0.4 - h) * h + std::f64::consts::PI * (h / 2.).powi(2);
        let filament = std::f64::consts::PI * 0.875_f64.powi(2);
        assert!((e - 7.6 * area / filament).abs() < 1e-7);
    }
}

#[test]
fn shell_depth_beyond_a_byte_keeps_the_exact_sparse_boundary() {
    let mesh = stock(54., false);
    for (top, bottom) in [(0, 257), (257, 0), (0, 999), (Process::MAX_SHELL_LAYERS, 0)] {
        let p = Process {
            density: 0,
            top,
            bottom,
            ..Default::default()
        };
        let job = Job::prepare_with(&mesh, SETTINGS, p).unwrap();
        let layers = job.layers();
        assert_eq!(layers.len(), 270);
        for (i, layer) in layers.iter().enumerate() {
            // On a hollow part the first roof layer bridges the void.
            // Orca anchors it with one support ring on the preceding layer.
            let has = |role| layer.moves.iter().any(|m| m.extrude && m.role == role);
            if top > 0 && i + top + 1 == layers.len() {
                let length: f64 = layer
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::Solid)
                    .map(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]))
                    .sum();
                assert!((24.0..32.0).contains(&length), "support ring {length}");
            } else if top > 0 && i + top == layers.len() {
                assert!(has(Role::InternalBridge));
            } else {
                assert_eq!(
                    [Role::Solid, Role::Top, Role::Bottom, Role::InternalBridge]
                        .into_iter()
                        .any(has),
                    i < bottom || i + top >= layers.len(),
                    "layer {i}, top {top}, bottom {bottom}"
                );
            }
        }
    }
}

#[test]
fn overlapping_deep_shells_never_double_fill_the_center() {
    let mesh = stock(8., false);
    let slice = |top, bottom| {
        Job::prepare_with(
            &mesh,
            SETTINGS,
            Process {
                density: 15,
                top,
                bottom,
                ..Default::default()
            },
        )
        .unwrap()
    };
    let overlap = slice(21, 30);
    let full = slice(999, 999);
    assert_eq!(overlap.distance(Role::Sparse), 0.);
    assert_eq!(overlap.simulation_gcode(), full.simulation_gcode());
}
