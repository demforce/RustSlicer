use orca_rust_core::slice::{Volume, contours};
mod support;
use support::stock;
const VOL: Volume = Volume {
    x: 100.,
    y: 100.,
    z: 100.,
};
#[test]
fn cube_at_offset_has_10_closed_square_layers() {
    let layers = contours(&stock(2., false), VOL, [10., 20.], 0.2).unwrap();
    assert_eq!(layers.len(), 10);
    assert!((layers[0].z - 0.1).abs() < 1e-8);
    for layer in layers {
        assert_eq!(layer.contours.len(), 1);
        let c = &layer.contours[0];
        assert_eq!(c.first(), c.last());
        assert_eq!(c.len(), 5);
        assert!(c.contains(&[10., 20.]) && c.contains(&[18., 28.]));
    }
}
#[test]
fn preserves_the_inner_contour_and_opposite_winding() {
    let layers = contours(&stock(2., true), VOL, [0., 0.], 0.2).unwrap();
    for l in layers {
        let mut area = l
            .contours
            .iter()
            .map(|c| {
                c.windows(2)
                    .map(|p| p[0][0] * p[1][1] - p[1][0] * p[0][1])
                    .sum::<f64>()
                    / 2.
            })
            .collect::<Vec<_>>();
        area.sort_by(f64::total_cmp);
        assert_eq!(area, [-16., 64.]);
    }
}
#[test]
fn rejects_moves_off_the_plate_and_bad_layer_heights() {
    let mesh = stock(2., false);
    assert!(contours(&mesh, VOL, [95., 0.], 0.2).is_err());
    assert!(contours(&mesh, VOL, [0., 0.], f64::NAN).is_err());
    assert!(contours(&mesh, VOL, [0., 0.], 1e-9).is_err());
}

#[test]
fn indexed_planes_include_partial_last_layer() {
    let layers = contours(&stock(0.5, false), VOL, [0., 0.], 0.2).unwrap();
    assert_eq!(layers.len(), 3);
    assert!((layers[2].z - 0.45).abs() < 1e-9);
    assert!((layers[2].thickness - 0.1).abs() < 1e-9);
    assert_eq!(layers[2].contours, layers[0].contours);
}

#[test]
fn binary_stl_rounding_cannot_add_a_vanishing_layer() {
    for n in [1, 2, 3, 6, 9, 41, 101] {
        let mesh = stock(n as f64 * 0.2, false);
        let layers = contours(&mesh, VOL, [0., 0.], 0.2).unwrap();
        assert_eq!(layers.len(), n);
        assert!(layers.iter().all(|l| (l.thickness - 0.2).abs() < 1e-6));
    }
    let partial = contours(&stock(0.4001, false), VOL, [0., 0.], 0.2).unwrap();
    assert_eq!(partial.len(), 3);
    assert!((partial[2].thickness - 0.0001).abs() < 1e-7);
}

#[test]
fn height_profile_respects_slope_and_preserves_the_base_during_smoothing() {
    let square = |a, b, z| vec![[a, a, z], [b, a, z], [b, b, z], [a, b, z]];
    let mesh = support::from_faces(support::loft(
        vec![square(10., 22., 0.), square(12., 20., 4.)],
        [16., 16.],
    ));
    let heights = orca_rust_core::slice::LayerHeights::default();
    let fine = heights.adaptive(&mesh, 0.2, 0.2, 0.4, 0.).unwrap();
    let fast = heights.adaptive(&mesh, 0.2, 0.2, 0.4, 1.).unwrap();
    assert!(fine.points().len() > fast.points().len());
    assert_eq!(&fine.points()[..2], &[[0., 0.2], [0.2, 0.2]]);
    assert_eq!(fine.points().last().unwrap()[0], mesh.height());
    for (profile, expected) in [(&fine, 28), (&fast, 14)] {
        let mut part = mesh.clone();
        part.set_layer_height_profile(Some(profile.clone()));
        let layers = contours(&part, VOL, [10., 10.], 0.2).unwrap();
        assert_eq!(layers.len(), expected);
        assert!(
            layers
                .iter()
                .all(|l| (0.069999..=0.300001).contains(&l.thickness))
        );
    }
    let smooth = heights.smooth(&fine, 0.2, 0.4, 3, true).unwrap();
    assert_eq!(&smooth.points()[..2], &fine.points()[..2]);
    assert_ne!(smooth, fine);
    for (a, b) in smooth.points().iter().zip(fine.points()) {
        assert_eq!(a[0], b[0]);
        assert!(a[1] <= b[1]);
    }
    assert!(heights.smooth(&fine, 0.2, 0.4, 11, true).is_err());
    assert!(heights.adaptive(&mesh, 0.2, 0.2, 0.4, f64::NAN).is_err());
}

#[test]
fn local_height_brush_matches_orca_center_and_respects_protected_regions() {
    let mut mesh = stock(2., false);
    let limits = orca_rust_core::slice::LayerHeights::default();
    let profile = "0;0.2;0.2;0.2;0.2;0.12;0.6;0.22;1;0.18;1.4;0.1;1.7;0.25;2;0.15"
        .parse()
        .unwrap();
    for (action, center) in [
        ("increase", 0.23),
        ("decrease", 0.13),
        ("restore", 0.2),
        ("smooth", 0.17332600816485993),
    ] {
        let brush = format!("{action},1,2,0.05").parse().unwrap();
        let next = limits
            .paint(&profile, &mesh, 0.2, 0.4, brush)
            .unwrap()
            .unwrap();
        assert_eq!(next.points().len(), 20);
        assert_eq!(next.points()[0], [0., 0.2]);
        assert_eq!(next.points()[19], [2., 0.15]);
        assert!((next.points()[9][1] - center).abs() < 1e-10);
    }
    mesh.set_layer_ranges(vec!["1.1,1.4,0.1".parse().unwrap()])
        .unwrap();
    for z in [0.1, 1., 1.3, 2.1] {
        let brush = format!("increase,{z},2,0.05").parse().unwrap();
        assert!(
            limits
                .paint(&profile, &mesh, 0.2, 0.4, brush)
                .unwrap()
                .is_none()
        );
    }
    let invalid = "decrease,0.8,NaN,0.05".parse().unwrap();
    assert!(limits.paint(&profile, &mesh, 0.2, 0.4, invalid).is_err());
}

#[test]
fn overlapping_steps_are_sorted_clipped_and_applied_to_adaptive_layers() {
    let mut mesh = stock(2., false);
    mesh.set_layer_ranges(vec![
        "0.5,2.4,0.25".parse().unwrap(),
        "0,0.8,0.1".parse().unwrap(),
    ])
    .unwrap();
    let curve = mesh.range_profile(0.2, 0.2).unwrap();
    assert_eq!(
        curve.points(),
        &[
            [0., 0.2],
            [0.2, 0.2],
            [0.2, 0.1],
            [0.8, 0.1],
            [0.8, 0.25],
            [2., 0.25]
        ]
    );
    let adaptive = orca_rust_core::slice::LayerHeights::default()
        .adaptive(&mesh, 0.2, 0.2, 0.4, 0.5)
        .unwrap();
    for &[z, h] in &adaptive.points()[2..adaptive.points().len() - 1] {
        let expected = if z <= 0.8 { 0.1 } else { 0.25 };
        assert!((h - expected).abs() < 1e-6);
    }
}

fn cutter(x: f64, y: f64, z: f64, side: f64, height: f64) -> Vec<orca_rust_core::mesh::Triangle> {
    stock(height, false)
        .triangles()
        .iter()
        .map(|t| t.map(|[u, v, w]| [x + u * side / 8., y + v * side / 8., z + w]))
        .collect()
}

fn material_area(layer: &orca_rust_core::slice::Layer) -> f64 {
    layer
        .contours
        .iter()
        .flat_map(|c| c.windows(2))
        .map(|p| p[0][0] * p[1][1] - p[1][0] * p[0][1])
        .sum::<f64>()
        * 0.5
}

#[test]
fn negative_volumes_cut_first_and_last_layer_and_union_overlaps() {
    let mut mesh = stock(2., false);
    mesh.set_negative_volumes(vec![
        cutter(1., 1., -1., 4., 4.),
        cutter(3., 3., 1., 4., 1.),
    ])
    .unwrap();
    let layers = contours(&mesh, VOL, [10., 20.], 0.2).unwrap();
    assert_eq!(mesh.base(), 0.);
    assert_eq!(mesh.height(), 2.);
    assert_eq!(layers.len(), 10);
    for (i, l) in layers.iter().enumerate() {
        assert_eq!(l.contours.len(), 2);
        assert!((material_area(l) - if i < 5 { 48. } else { 36. }).abs() < 1e-5);
        assert!(l.contours.iter().flatten().any(|&p| p == [11., 21.]));
    }
}

#[test]
fn negative_volumes_split_a_solid_keep_islands_and_ignore_outside_cuts() {
    let mut mesh = stock(2., false);
    let offset = [10., 10.];
    let full = contours(&mesh, VOL, offset, 0.2).unwrap();
    mesh.set_negative_volumes(vec![cutter(40., 40., 0., 5., 4.)])
        .unwrap();
    let untouched = contours(&mesh, VOL, offset, 0.2).unwrap();
    assert_eq!(untouched[0].contours, full[0].contours);
    let slit: Vec<_> = cutter(3., -1., 0., 10., 4.)
        .into_iter()
        .map(|t| t.map(|[x, y, z]| [3. + (x - 3.) / 5., y, z]))
        .collect();
    mesh.set_negative_volumes(vec![slit]).unwrap();
    let halves = contours(&mesh, VOL, offset, 0.2).unwrap();
    assert_eq!(halves[0].contours.len(), 2);
    assert!((material_area(&halves[0]) - 48.).abs() < 1e-5);
    mesh.set_negative_volumes(vec![stock(2., true).triangles().to_vec()])
        .unwrap();
    let core = contours(&mesh, VOL, offset, 0.2).unwrap();
    assert!((material_area(&core[0]) - 16.).abs() < 1e-5);
    mesh.set_negative_volumes(vec![cutter(-1., -1., 0., 10., 4.)])
        .unwrap();
    assert!(contours(&mesh, VOL, offset, 0.2).is_err());
}
