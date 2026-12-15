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

fn split_at_axes(m: &orca_rust_core::job::Move, x: f64, y: f64) -> Vec<[f64; 2]> {
    let [a, b] = [m.from, m.to];
    let mut t = vec![0., 1.];
    for (i, threshold) in [x, y].into_iter().enumerate() {
        let crossing = (threshold - a[i]) / (b[i] - a[i]);
        if (0. ..=1.).contains(&crossing) {
            t.push(crossing);
        }
    }
    t.sort_by(f64::total_cmp);
    let midpoints = t.windows(2).map(|p| (p[0] + p[1]) / 2.).collect::<Vec<_>>();
    t.into_iter()
        .chain(midpoints)
        .map(|t| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])
        .collect()
}

#[test]
fn concave_prism_keeps_infill_and_perimeters_out_of_the_notch() {
    let mesh = support::prism(&[[0., 0.], [8., 0.], [8., 3.], [3., 3.], [3., 8.], [0., 8.]]);
    let job = Job::prepare(&mesh, SETTINGS).unwrap();
    assert_eq!(job.layers().len(), 10);
    for layer in job.layers() {
        let paths = layer.moves.iter().filter(|m| m.extrude).collect::<Vec<_>>();
        assert!(paths.len() > 15);
        assert!(paths.iter().any(|m| m.to[0] > 17.));
        assert!(paths.iter().any(|m| m.to[1] > 17.));
        for p in paths.into_iter().flat_map(|m| split_at_axes(m, 13., 13.)) {
            assert!(p[0] <= 13.000001 || p[1] <= 13.000001, "{p:?} in notch");
        }
    }
}

#[test]
fn diamond_hole_is_kept_clear_even_where_a_segment_could_cross_it() {
    let job = Job::prepare(
        &support::from_faces(support::diamond_hole_faces()),
        SETTINGS,
    )
    .unwrap();
    for layer in job.layers() {
        let mut paths = layer.moves.iter().filter(|m| m.extrude).peekable();
        assert!(paths.peek().is_some());
        // Along a segment the L1 distance is piecewise linear, with breakpoints on those axes.
        assert!(
            paths
                .flat_map(|m| split_at_axes(m, 14., 14.))
                .all(|p| (p[0] - 14.).abs() + (p[1] - 14.).abs() > 2.01)
        );
    }
}

#[test]
fn material_island_inside_hole_stays_separate() {
    let mut faces = support::diamond_hole_faces();
    faces.extend(support::prism_faces(&[
        [3.5, 3.5],
        [4.5, 3.5],
        [4.5, 4.5],
        [3.5, 4.5],
    ]));
    let job = Job::prepare(&support::from_faces(faces), SETTINGS).unwrap();
    for layer in job.layers() {
        let island = |p: [f64; 2]| p.into_iter().all(|v| (13.5..=14.5).contains(&v));
        let paths = layer.moves.iter().filter(|m| m.extrude).collect::<Vec<_>>();
        assert!(paths.iter().any(|m| island(m.from) && island(m.to)));
        for m in paths {
            if island(m.from) && island(m.to) {
                continue;
            }
            assert!(
                split_at_axes(m, 14., 14.)
                    .into_iter()
                    .all(|p| (p[0] - 14.).abs() + (p[1] - 14.).abs() > 2.01)
            );
        }
    }
}

#[test]
fn polygon_layer_rejects_an_isolated_component_that_disappears_at_shell_offset() {
    let mut faces = support::diamond_hole_faces();
    faces.extend(support::prism_faces(&[[9., 0.], [9.5, 0.], [9., 0.5]]));
    let error = Job::prepare(&support::from_faces(faces), SETTINGS).unwrap_err();
    assert!(error.contains("troppo sottile"), "{error}");
}
