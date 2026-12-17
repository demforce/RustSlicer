#[path = "support/polygons.rs"]
mod polygons;

use orca_rust_core::{
    job::{Job, Settings, WallMode},
    mesh::Mesh,
    slice::Volume,
};
use polygons::{Prism, stl};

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

fn ring(w: [f64; 4]) -> Prism {
    let [bottom, right, top, left] = w;
    Prism {
        outer: vec![[0., 0.], [8., 0.], [8., 8.], [0., 8.]],
        hole: vec![
            [left, bottom],
            [8. - right, bottom],
            [8. - right, 8. - top],
            [left, 8. - top],
        ],
    }
}
fn adaptive(parts: &[Prism]) -> Result<Job, String> {
    let mesh = Mesh::from_stl(&stl(parts))?;
    Job::prepare_with_mode(&mesh, SETTINGS, WallMode::Variable)
}

#[test]
fn single_centerline_has_one_width_and_flow_per_side() {
    let job = adaptive(&[ring([0.3, 0.35, 0.25, 0.32])]).unwrap();
    assert_eq!(job.layers().len(), 10);
    let code = job.simulation_gcode();
    let mut exported = code.lines().filter(|l| l.starts_with("G1 X"));
    for layer in job.layers() {
        let moves = &layer.moves;
        let walls: Vec<_> = moves.iter().filter(|m| m.extrude).collect();
        assert_eq!(walls.len(), 4);
        assert_eq!(walls[0].from, walls[3].to);
        for m in moves {
            let line = exported.next().unwrap();
            if !m.extrude {
                assert_eq!(m.width, 0.);
                assert!(!line.contains(" E"));
                continue;
            }
            let (axis, boundary, width) = if m.from[0] == m.to[0] {
                if m.to[0] < 14. {
                    (0, 10., 0.32)
                } else {
                    (0, 18., 0.35)
                }
            } else if m.to[1] < 14. {
                (1, 10., 0.3)
            } else {
                (1, 18., 0.25)
            };
            assert!((m.width - width).abs() < 1e-5);
            assert!(((m.to[axis] - boundary).abs() - width / 2.).abs() < 1e-5);
            let e: f64 = line
                .split_whitespace()
                .find_map(|s| s.strip_prefix('E'))
                .unwrap()
                .parse()
                .unwrap();
            let length = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
            assert!(
                (e - length * m.width * layer.thickness
                    / (std::f64::consts::PI * 0.875_f64.powi(2)))
                .abs()
                    < 5.1e-8
            );
        }
    }
    assert!(exported.next().is_none());
}

#[test]
fn supports_rotated_walls_and_mixed_islands() {
    let diamond = Prism {
        outer: vec![[10., 16.], [16., 10.], [22., 16.], [16., 22.]],
        hole: vec![[10.45, 16.], [16., 10.45], [21.55, 16.], [16., 21.55]],
    };
    let strip = Prism {
        outer: vec![[0., 0.], [8., 0.], [8., 0.3], [0., 0.3]],
        hole: vec![],
    };
    let block = Prism {
        outer: vec![[1., 5.], [5., 5.], [5., 9.], [1., 9.]],
        hole: vec![],
    };
    let job = adaptive(&[diamond, strip, block]).unwrap();
    for layer in job.layers() {
        let count = |w: f64| {
            layer
                .moves
                .iter()
                .filter(|m| (m.width - w).abs() < 1e-5)
                .count()
        };
        assert_eq!(count(0.45 / std::f64::consts::SQRT_2), 4);
        assert_eq!(count(0.3), 1);
        assert!(count(0.4) > 4);
    }
}

#[test]
fn refuses_subminimum_or_partially_recoverable_walls() {
    for widths in [[0.1; 4], [0.18; 4], [0.3, 0.3, 2., 0.3]] {
        assert!(adaptive(&[ring(widths)]).is_err());
    }
}

#[test]
fn ordinary_models_are_unchanged() {
    for (_, parts) in polygons::models()
        .into_iter()
        .chain([("square", vec![ring([2.; 4])])])
    {
        let mesh = Mesh::from_stl(&stl(&parts)).unwrap();
        assert_eq!(
            adaptive(&parts).unwrap().simulation_gcode(),
            Job::prepare(&mesh, SETTINGS).unwrap().simulation_gcode()
        );
    }
}

#[test]
fn tapered_strip_uses_local_width_without_travel_between_segments() {
    let taper = |w: f64| Prism {
        outer: vec![
            [0., 1. - w / 2.],
            [12., 0.81],
            [12., 1.19],
            [0., 1. + w / 2.],
        ],
        hole: vec![],
    };
    assert!(adaptive(&[taper(0.199)]).is_err());
    let job = adaptive(&[taper(0.22)]).unwrap();
    for layer in job.layers() {
        assert!(!layer.moves[0].extrude);
        let segments = &layer.moves[1..];
        assert!(segments.len() >= 16);
        for m in segments {
            assert!(m.extrude);
            assert!((m.to[1] - 11.).abs() < 1e-5);
            let x = (m.from[0] + m.to[0]) / 2. - 10.;
            assert!((m.width - (0.22 + x * 0.16 / 12.)).abs() < 1e-5);
        }
        assert!(
            segments
                .windows(2)
                .all(|p| (p[0].width - p[1].width).abs() <= 0.01)
        );
    }
}

#[test]
fn nominal_and_minimum_width_rings_use_one_pass() {
    for w in [0.2, 0.3, 0.4] {
        let job = adaptive(&[ring([w; 4])]).unwrap();
        for layer in job.layers() {
            let count = layer
                .moves
                .iter()
                .filter(|m| m.extrude && (m.width - w).abs() < 1e-5)
                .count();
            assert_eq!(count, 4);
        }
    }
}

#[test]
fn variable_mode_keeps_the_solid_surfaces_of_ordinary_parts() {
    let mesh = Mesh::from_stl(&polygons::terrace(true, false)).unwrap();
    let mut profile = orca_rust_core::profile::Profile::default();
    let fixed = Job::prepare_with_profile(&mesh, &profile, [0., 0.]).unwrap();
    profile.process.wall_mode = WallMode::Variable;
    let variable = Job::prepare_with_profile(&mesh, &profile, [0., 0.]).unwrap();
    assert!(variable.warnings().is_empty());
    assert_eq!(fixed.simulation_gcode(), variable.simulation_gcode());
}
