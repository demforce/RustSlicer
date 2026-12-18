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
