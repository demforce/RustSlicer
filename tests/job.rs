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

#[test]
fn triangular_prism_has_inset_perimeter_and_infill_inside_all_three_edges() {
    let job = Job::prepare(&support::prism(&[[0., 0.], [8., 0.], [0., 8.]]), SETTINGS).unwrap();
    assert_eq!(job.layers().len(), 10);
    for layer in job.layers() {
        let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
        assert!(moves.len() > 5);
        let diagonal = moves
            .iter()
            .find(|m| (m.to[0] - m.from[0]).abs() > 1. && (m.to[1] - m.from[1]).abs() > 1.)
            .unwrap();
        assert!((diagonal.to.iter().sum::<f64>() - (28. - 0.2 * 2_f64.sqrt())).abs() < 1e-6);
        for p in moves.iter().flat_map(|m| [m.from, m.to]) {
            assert!(p[0] >= 10.2 - 1e-6 && p[1] >= 10.2 - 1e-6);
            assert!(p[0] + p[1] <= 28. - 0.2 * 2_f64.sqrt() + 1e-6);
        }
    }
}

#[test]
fn rotated_square_is_sliced_without_filling_its_bounding_box() {
    let job = Job::prepare(
        &support::prism(&[[0., 4.], [4., 0.], [8., 4.], [4., 8.]]),
        SETTINGS,
    )
    .unwrap();
    let layer = &job.layers()[0];
    assert!(layer.moves.iter().filter(|m| m.extrude).count() > 6);
    for p in layer
        .moves
        .iter()
        .filter(|m| m.extrude)
        .flat_map(|m| [m.from, m.to])
    {
        assert!((p[0] - 14.).abs() + (p[1] - 14.).abs() <= 4. - 0.2 * 2_f64.sqrt() + 1e-6);
    }
}

#[test]
fn triangle_that_cannot_fit_a_perimeter_is_rejected() {
    let result = Job::prepare(&support::prism(&[[0., 0.], [0.5, 0.], [0., 0.5]]), SETTINGS);
    assert!(result.unwrap_err().contains("troppo sottile"));
}

#[test]
fn unsupported_concavity_is_not_silently_filled() {
    let result = Job::prepare(
        &support::prism(&[[0., 0.], [8., 0.], [8., 3.], [3., 3.], [3., 8.], [0., 8.]]),
        SETTINGS,
    );
    assert!(result.unwrap_err().contains("convesse"));
}
