mod support;
use orca_rust_core::{
    job::Job,
    mesh::Transform,
    profile::Profile,
    slice::{Volume, contours},
};

const BED: Volume = Volume {
    x: 220.,
    y: 180.,
    z: 250.,
};

#[test]
fn quarter_turn_and_scale_change_dimensions_and_z_layers() {
    let source = support::stock(2., false);
    let mesh = source
        .transformed(Transform {
            rotation_deg: [90., 0., 0.],
            scale_percent: 150.,
        })
        .unwrap();
    assert_eq!(mesh.bounds().size(), [12., 3., 12.]);
    assert_eq!(mesh.bounds().center(), source.bounds().center());
    let offset = BED.center_offset(&mesh);
    assert_eq!(offset, [106., 86.]);
    let layers = contours(&mesh, BED, offset, 0.2).unwrap();
    assert_eq!(layers.len(), 60);
    assert_eq!(layers[0].top, 0.2);
    assert!(layers[0].contours[0].contains(&[104., 88.5]));
    assert_eq!(layers.last().unwrap().top, 12.);
    assert_eq!(source.bounds().size(), [8., 8., 2.]);
}

#[test]
fn angled_hole_can_be_centered_and_sliced() {
    let mesh = support::stock(2., true)
        .transformed(Transform {
            rotation_deg: [0., 0., 45.],
            scale_percent: 200.,
        })
        .unwrap();
    let bounds = mesh.bounds();
    assert!((bounds.size()[0] - 16. * 2f64.sqrt()).abs() < 1e-8);
    let profile = Profile::default();
    let offset = profile.printer.volume_mm.center_offset(&mesh);
    let job = Job::prepare_with_profile(&mesh, &profile, offset).unwrap();
    assert_eq!(job.layers().len(), 20);
    assert!(job.layers().iter().all(|l| {
        l.moves
            .iter()
            .all(|m| !m.extrude || (m.to[0] - 128.).hypot(m.to[1] - 128.) >= 4.)
    }));
}

#[test]
fn invalid_transforms_and_oversized_placements_are_rejected() {
    let source = support::stock(3., false);
    for scale_percent in [0., -10., f64::INFINITY, f64::NAN, 10001.] {
        assert!(
            source
                .transformed(Transform {
                    scale_percent,
                    ..Transform::default()
                })
                .is_err()
        );
    }
    assert!(
        source
            .transformed(Transform {
                rotation_deg: [0., f64::NAN, 0.],
                ..Transform::default()
            })
            .is_err()
    );
    let large = source
        .transformed(Transform {
            scale_percent: 3000.,
            ..Transform::default()
        })
        .unwrap();
    assert!(
        BED.check_placement(&large, BED.center_offset(&large))
            .is_err()
    );
    let short = Volume { z: 1., ..BED };
    assert!(
        short
            .check_placement(&source, short.center_offset(&source))
            .is_err()
    );
}

#[test]
fn rotations_compose_in_xyz_order_and_full_turns_preserve_input() {
    let source = support::stock(2., false);
    let mesh = source
        .transformed(Transform {
            rotation_deg: [90., 90., -90.],
            ..Transform::default()
        })
        .unwrap();
    // In centered coordinates X then Y then -Z maps (x,y,z) to (-z,-y,-x).
    for (a, b) in source
        .triangles()
        .iter()
        .flatten()
        .zip(mesh.triangles().iter().flatten())
    {
        assert_eq!(*b, [5. - a[2], 8. - a[1], 5. - a[0]]);
    }
    let unchanged = source
        .transformed(Transform {
            rotation_deg: [360., 720., -360.],
            ..Transform::default()
        })
        .unwrap();
    assert_eq!(source.triangles(), unchanged.triangles());
}
