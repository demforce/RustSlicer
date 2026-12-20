use orca_rust_core::{
    job::{Job, Settings},
    slice::Volume,
};
#[allow(dead_code)]
mod support;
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
fn subthreshold_island_does_not_remove_or_change_the_polygon_beside_it() {
    // The early polygon generator rejected the whole layer. The FDM
    // planner filters subthreshold islands independently.
    let mut faces = support::diamond_hole_faces();
    let reference = Job::prepare(&support::from_faces(faces.clone()), SETTINGS).unwrap();
    faces.extend(support::prism_faces(&[[9., 0.], [9.5, 0.], [9., 0.5]]));
    let job = Job::prepare(&support::from_faces(faces), SETTINGS).unwrap();
    assert_eq!(job.layers().len(), reference.layers().len());
    for (layer, expected) in job.layers().iter().zip(reference.layers()) {
        // Placement bounds can move the seam. Compare deposited length
        // independently of the starting vertex and check the whole segment.
        let deposited = |layer: &orca_rust_core::job::PrintLayer| {
            layer
                .moves
                .iter()
                .filter(|m| m.extrude)
                .map(|m| {
                    assert!(m.from[0].max(m.to[0]) < 18.);
                    assert!(
                        split_at_axes(m, 14., 14.)
                            .into_iter()
                            .all(|p| (p[0] - 14.).abs() + (p[1] - 14.).abs() > 2.01)
                    );
                    (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1])
                })
                .sum::<f64>()
        };
        let reference = deposited(expected);
        assert!(reference > 0.);
        assert!((deposited(layer) - reference).abs() < 0.001);
    }
}
