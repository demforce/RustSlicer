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
fn thin_wall_is_diagnosed_instead_of_generating_bad_toolpaths() {
    let result = Job::prepare(&stock_inner(2., Some(0.3)), SETTINGS).unwrap_err();
    assert!(result.contains("troppo sottile"));
}
