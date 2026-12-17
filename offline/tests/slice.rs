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
fn stl_rounding_does_not_create_a_phantom_top_surface() {
    for (height, count) in [(4.8, 24), (4.8001, 25)] {
        let layers = contours(&stock(height, true), VOL, [0., 0.], 0.2).unwrap();
        assert_eq!(layers.len(), count);
        assert_eq!(layers.last().unwrap().top, height as f32 as f64);
    }
}
