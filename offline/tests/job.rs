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
            // Any part of a horizontal or vertical extrusion could enter the hole.
            assert!(m.from[0] == m.to[0] || m.from[1] == m.to[1]);
            assert!(
                (0..2).any(|axis| {
                    m.from[axis].max(m.to[axis]) <= 12. || m.from[axis].min(m.to[axis]) >= 16.
                }),
                "extrusion enters the hole: {m:?}"
            );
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
fn thin_wall_is_diagnosed_instead_of_generating_bad_toolpaths() {
    let result = Job::prepare(&stock_inner(2., Some(0.3)), SETTINGS).unwrap_err();
    assert!(result.contains("troppo sottile"));
}

use orca_rust_core::{job::MoveRole, profile::Profile};

#[test]
fn wall_offsets_and_infill_density_follow_profile() {
    let mut profile = Profile::default();
    let mesh = stock(2., false);
    for density in [0, 15, 50, 100] {
        profile.process.infill_density_percent = density;
        let job = Job::prepare_with_profile(&mesh, &profile, [0., 0.]).unwrap();
        assert!(job.warnings().is_empty());
        for (i, layer) in job.layers().iter().enumerate() {
            let solid = !(3..7).contains(&i) || density == 100;
            let mut rows = vec![];
            let mut walls = [0; 2];
            for m in &layer.moves {
                assert_eq!(m.extrude, m.role != MoveRole::Travel);
                match m.role {
                    MoveRole::Travel => continue,
                    MoveRole::OuterWall | MoveRole::InnerWall => {
                        let j = usize::from(m.role == MoveRole::InnerWall);
                        walls[j] += 1;
                        let depth = 0.2 + j as f64 * 0.4;
                        for c in m.to {
                            assert!((c.min(8. - c) - depth).abs() < 1e-5);
                        }
                    }
                    role => {
                        assert_eq!(
                            role,
                            if solid {
                                MoveRole::SolidInfill
                            } else {
                                MoveRole::SparseInfill
                            }
                        );
                        let axis = i % 2;
                        assert!((m.from[axis] - 0.8).abs() < 1e-5);
                        assert!((m.to[axis] - 7.2).abs() < 1e-5);
                        assert_eq!(m.from[1 - axis], m.to[1 - axis]);
                        rows.push(m.to[1 - axis]);
                    }
                }
            }
            assert_eq!(walls, [4, 4]);
            if solid {
                assert!(rows.len() >= 16);
                assert!(rows.windows(2).all(|p| p[1] - p[0] <= 0.40001));
            } else if density == 0 {
                assert!(rows.is_empty());
            } else {
                assert_eq!(rows.len(), if density == 15 { 2 } else { 8 });
                for p in rows.windows(2) {
                    assert!((p[1] - p[0] - 40. / f64::from(density)).abs() < 1e-5);
                }
            }
        }
    }
}

#[test]
fn overlapping_skins_are_emitted_once_and_can_be_disabled() {
    let mut profile = Profile::default();
    let mesh = stock(1., false);
    let code = |p: &Profile| {
        Job::prepare_with_profile(&mesh, p, [0., 0.])
            .unwrap()
            .simulation_gcode()
    };
    let overlap = code(&profile);
    profile.process.infill_density_percent = 100;
    assert_eq!(overlap, code(&profile));
    profile.process.infill_density_percent = 0;
    profile.process.top_solid_layers = 0;
    profile.process.bottom_solid_layers = 0;
    profile.process.wall_count = 3;
    let job = Job::prepare_with_profile(&mesh, &profile, [0., 0.]).unwrap();
    for layer in job.layers() {
        assert_eq!(layer.moves.iter().filter(|m| m.extrude).count(), 12);
        assert_eq!(
            layer
                .moves
                .iter()
                .filter(|m| m.role == MoveRole::InnerWall)
                .count(),
            8
        );
    }
}

#[test]
fn narrow_ring_reduces_wall_count_and_fills_from_actual_wall() {
    let profile = Profile::default();
    let job = Job::prepare_with_profile(&stock_inner(2., Some(1.4)), &profile, [0., 0.]).unwrap();
    assert_eq!(job.warnings().len(), 1);
    let moves = &job.layers()[0].moves;
    assert!(!moves.iter().any(|m| m.role == MoveRole::InnerWall));
    assert!(
        moves
            .iter()
            .any(|m| m.role == MoveRole::SolidInfill && (m.from[0] - 0.4).abs() < 1e-5)
    );
    let thin = stock_inner(2., Some(0.3));
    assert!(Job::prepare_with_profile(&thin, &profile, [0., 0.]).is_err());
    let mut variable = profile;
    variable.process.wall_mode = orca_rust_core::job::WallMode::Variable;
    let job = Job::prepare_with_profile(&thin, &variable, [0., 0.]).unwrap();
    assert_eq!(job.warnings().len(), 1);
    assert!(
        job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.extrude)
            .all(|m| m.role == MoveRole::OuterWall && (m.width - 0.3).abs() < 1e-5)
    );
}
