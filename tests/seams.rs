mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::Mesh,
    slice::Volume,
    walls::{Generator, Seam, WallSettings},
};
use std::f64::consts::TAU;
use support::loft;

fn guard(height: f64) -> Mesh {
    let outline = [
        [7., 7.],
        [29., 7.],
        [29., 9.3],
        [9.3, 9.3],
        [9.3, 15.],
        [7., 15.],
    ];
    let mut faces = loft(
        [0., height]
            .map(|z| outline.map(|[x, y]| [x, y, z - 4.]).to_vec())
            .to_vec(),
        [8., 8.],
    );
    faces.extend(
        support::stock(6., false)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [10. + x, 10. + y, z - 4.])),
    );
    support::from_faces(faces)
}

fn slice(mesh: &Mesh, opts: WallSettings, walls: u8) -> Job {
    slice_at(mesh, opts, walls, [6., 8.])
}

fn slice_at(mesh: &Mesh, opts: WallSettings, walls: u8, position: [f64; 2]) -> Job {
    slice_with_gap(
        mesh,
        WallSettings {
            seam_gap: 0.,
            ..opts
        },
        walls,
        position,
    )
}

fn slice_with_gap(mesh: &Mesh, opts: WallSettings, walls: u8, position: [f64; 2]) -> Job {
    Job::prepare_configured(
        mesh,
        Settings {
            position,
            volume: Volume {
                x: 80.,
                y: 80.,
                z: 20.,
            },
            width: 0.4,
            height: 0.2,
        },
        Process {
            density: 0,
            top: 0,
            bottom: 0,
            walls,
            ..Process::default()
        },
        opts,
    )
    .unwrap()
}

#[test]
fn the_guard_height_changes_the_preferred_corner_on_identical_sections() {
    for generator in [Generator::Classic, Generator::Arachne] {
        for (height, seam, expected) in [
            (9., Seam::AlignedBack, [16.2, 18.2]),
            (1.2, Seam::AlignedBack, [23.8, 25.8]),
            (1.2, Seam::Aligned, [16.2, 18.2]),
            (9., Seam::Back, [23.8, 25.8]),
        ] {
            let job = slice(
                &guard(height),
                WallSettings {
                    generator,
                    seam,
                    ..WallSettings::default()
                },
                1,
            );
            // The shorter guard disappears after layer 6. Its seam must
            // never continue on the opposite face of the post.
            for layer in &job.layers()[..30] {
                let p = layer
                    .moves
                    .iter()
                    .find(|m| m.seam && m.from[0] > 16. && m.from[1] > 18.)
                    .unwrap()
                    .from;
                assert!(
                    (p[0] - expected[0]).hypot(p[1] - expected[1]) < 1e-4,
                    "{generator:?} {seam:?} {height} {p:?}"
                );
            }
        }
    }
}

#[test]
fn rotating_facets_keep_a_continuous_seam_and_preserve_wall_length() {
    let mesh = support::from_faces(loft(
        (0..=8)
            .map(|k| {
                (0..48)
                    .map(|i| {
                        let angle = i as f64 * TAU / 48. + k as f64 * 0.045;
                        [
                            15. + 6. * angle.cos(),
                            15. + 6. * angle.sin(),
                            k as f64 * 0.5,
                        ]
                    })
                    .collect()
            })
            .collect(),
        [15., 15.],
    ));
    let opts = WallSettings::classic();
    let job = slice(&mesh, opts, 1);
    let random = slice(
        &mesh,
        WallSettings {
            seam: Seam::Random,
            ..opts
        },
        1,
    );
    assert!((job.distance(Role::OuterWall) - random.distance(Role::OuterWall)).abs() < 1e-6);
    let starts: Vec<_> = job
        .layers()
        .iter()
        .map(|l| {
            let mut seams = l.moves.iter().filter(|m| m.seam);
            let point = seams.next().unwrap().from;
            assert!(seams.next().is_none());
            point
        })
        .collect();
    for w in starts.windows(2) {
        assert!((w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]) < 0.25, "{w:?}");
    }
}

#[test]
fn inner_stagger_walks_one_width_on_a_long_edge() {
    for generator in [Generator::Arachne, Generator::Classic] {
        let mesh = support::stock(2., false);
        let opts = WallSettings {
            generator,
            ..WallSettings::default()
        };
        let plain = slice(&mesh, opts, 2);
        let stagger = slice(
            &mesh,
            WallSettings {
                staggered_inner_seams: true,
                ..opts
            },
            2,
        );
        for role in [Role::OuterWall, Role::InnerWall] {
            assert!((plain.distance(role) - stagger.distance(role)).abs() < 1e-6);
            let start = |job: &Job| {
                job.layers()[1]
                    .moves
                    .iter()
                    .find(|m| m.role == role && m.seam)
                    .unwrap()
                    .from
            };
            let (a, b) = (start(&plain), start(&stagger));
            let shift = (a[0] - b[0]).hypot(a[1] - b[1]);
            assert!(
                (shift - if role == Role::InnerWall { 0.4 } else { 0. }).abs() < 1e-5,
                "{shift}"
            );
        }
    }
}

#[test]
fn shallow_facets_are_reduced_before_alignment_without_opening_the_loop() {
    let mesh = support::from_faces(loft(
        (0..=4)
            .map(|k| {
                (0..48)
                    .map(|i| {
                        let a = i as f64 * TAU / 48. + k as f64 * 0.045;
                        [15. + 6. * a.cos(), 15. + 6. * a.sin(), k as f64 * 0.5]
                    })
                    .collect()
            })
            .collect(),
        [15., 15.],
    ));
    for generator in [Generator::Classic, Generator::Arachne] {
        let job = slice(
            &mesh,
            WallSettings {
                generator,
                seam: Seam::Back,
                ..Default::default()
            },
            1,
        );
        for (i, layer) in job.layers().iter().enumerate() {
            let wall: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| m.role == Role::OuterWall)
                .collect();
            let count = if generator == Generator::Arachne || i % 5 == 2 {
                48
            } else {
                96
            };
            // A seam that splits a segment introduces exactly one extra move.
            assert!(
                (count..=count + 1).contains(&wall.len()),
                "{generator:?} {i} {}",
                wall.len()
            );
            assert!(wall[0].seam);
            assert_eq!(wall[0].from, wall.last().unwrap().to);
            for m in wall {
                let r = (m.from[0] - 21.).hypot(m.from[1] - 23.);
                assert!((5.75..5.81).contains(&r), "{r}");
            }
        }
    }
}

#[test]
fn classic_rear_corner_ties_follow_the_loop_winding() {
    let mesh = support::stock(2., true);
    for seam in [Seam::Aligned, Seam::Back, Seam::AlignedBack] {
        let job = slice(
            &mesh,
            WallSettings {
                seam,
                ..WallSettings::classic()
            },
            1,
        );
        for layer in job.layers() {
            let starts: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| m.seam)
                .map(|m| m.from)
                .collect();
            assert_eq!(starts.len(), 2);
            for [x, y] in [[7.8, 14.2], [13.8, 15.8]] {
                assert!(
                    starts.iter().any(|p| (p[0] - x).hypot(p[1] - y) < 1e-4),
                    "{seam:?} {starts:?}"
                );
            }
        }
    }
}

#[test]
fn aligned_classic_bore_prefers_the_corner_hidden_through_more_layers() {
    // All four sides of the bore are symmetric. A sample is missing
    // near the rear left corner at mid-height. The front corner has
    // an uninterrupted run of low visibility through the stack.
    let mesh = support::frame(2., 0., 10., Some((2., 8.)));
    for position in [[6., 8.], [46., 38.]] {
        use orca_rust_core::walls::Sequence;
        for (sequence, expected) in [
            (Sequence::OuterInner, [9.8, 1.8]),
            (Sequence::InnerOuter, [1.8, 9.8]),
        ] {
            let job = slice_at(
                &mesh,
                WallSettings {
                    sequence,
                    ..WallSettings::classic()
                },
                1,
                position,
            );
            for layer in job.layers() {
                let starts: Vec<_> = layer
                    .moves
                    .iter()
                    .filter(|m| m.seam)
                    .map(|m| m.from)
                    .collect();
                assert_eq!(starts.len(), 2);
                for (p, v) in starts.iter().zip(expected) {
                    assert!(
                        (p[0] - position[0] - v).hypot(p[1] - position[1] - v) < 0.0001,
                        "{starts:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn inner_seam_on_a_rounded_bore_leaves_room_for_the_wipe_entry() {
    use orca_rust_core::profile::Profile;
    let mut settings = Settings {
        position: [10.; 2],
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 10.,
        },
        width: 0.4,
        height: 0.2,
    };
    let mut process = Process {
        density: 0,
        top: 0,
        bottom: 0,
        ..Default::default()
    };
    let mut opts = WallSettings::default();
    let (motion, _) = Profile::from_json(include_str!("../examples/loop_wipe.json"))
        .unwrap()
        .apply(&mut settings, &mut process, &mut opts)
        .unwrap();
    let job =
        Job::prepare_profile(&support::stock(2., true), settings, process, opts, motion).unwrap();
    // Two loops per side of the frame. Projecting across a whole fillet
    // shortens the move to the wipe entry below the 0.1 mm travel limit.
    assert_eq!(
        job.simulation_gcode().matches(";WIPE_START").count(),
        4 * job.layers().len()
    );
}

mod precise {
    use super::*;
    use orca_rust_core::{
        mesh::{Pose, SeamBox, SeamTarget},
        profile::Motion,
    };
    const BOX: SeamBox = SeamBox {
        target: SeamTarget::Center,
        min: [2., 7., 0.],
        max: [5., 9., 2.],
    };

    fn check(a: [f64; 2], b: [f64; 2]) {
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.00001, "{a:?} vs {b:?}");
    }

    #[test]
    fn pins_override_automatic_starts_without_altering_extrusion() {
        let mut mesh = support::stock(2., false);
        for generator in [Generator::Classic, Generator::Arachne] {
            for (target, x) in [
                (SeamTarget::Left, 5.),
                (SeamTarget::Center, 3.5),
                (SeamTarget::Right, 2.),
            ] {
                mesh.set_seam_boxes(&[SeamBox { target, ..BOX }]).unwrap();
                for clockwise in [true, false] {
                    let job = slice(
                        &mesh,
                        WallSettings {
                            generator,
                            clockwise,
                            seam: Seam::Random,
                            ..Default::default()
                        },
                        1,
                    );
                    assert!(job.warning().is_none());
                    for layer in job.layers() {
                        let wall: Vec<_> = layer
                            .moves
                            .iter()
                            .filter(|m| m.role == Role::OuterWall)
                            .collect();
                        check(wall[0].from, [x + 6., 15.8]);
                        assert_eq!(wall[0].from, wall.last().unwrap().to);
                        assert_eq!(wall.iter().filter(|m| m.seam).count(), 1);
                        assert!(wall[0].seam);
                        assert_eq!(wall[0].width, wall.last().unwrap().width);
                    }
                    assert!((job.distance(Role::OuterWall) - 304.).abs() < 1e-4);
                }
            }
        }
    }

    #[test]
    fn a_rotated_corner_is_one_arc_even_across_vertex_zero() {
        let mut mesh = support::stock(2., false);
        mesh.set_seam_boxes(&[SeamBox {
            min: [6., 5., 0.],
            max: [9., 9., 2.],
            ..BOX
        }])
        .unwrap();
        for degrees in [30., -40., 90., -127.5] {
            let placed = mesh
                .oriented(Pose {
                    instance_z: degrees,
                    ..Default::default()
                })
                .unwrap()
                .unwrap();
            let (s, c) = degrees.to_radians().sin_cos();
            let job = slice(&placed, WallSettings::default(), 1);
            let start = job.layers()[0].moves.iter().find(|m| m.seam).unwrap();
            check(
                start.from,
                [10. + 3.8 * c - 3.3 * s, 12. + 3.8 * s + 3.3 * c],
            );
        }
    }

    #[test]
    fn whole_loop_is_skipped_and_the_first_partial_volume_wins_by_height() {
        let mut mesh = support::stock(2., false);
        mesh.set_seam_boxes(&[
            SeamBox {
                min: [-1.; 3],
                max: [9.; 3],
                ..BOX
            },
            SeamBox {
                min: [1., 7., 0.5],
                max: [3., 9., 1.5],
                ..BOX
            },
            BOX,
        ])
        .unwrap();
        let job = slice(&mesh, WallSettings::default(), 1);
        assert!(job.warning().unwrap().contains("effetto: 1"));
        for (i, layer) in job.layers().iter().enumerate() {
            let start = layer.moves.iter().find(|m| m.seam).unwrap();
            check(
                start.from,
                [if (3..8).contains(&i) { 8. } else { 9.5 }, 15.8],
            );
        }
    }

    #[test]
    fn opposite_winding_bores_share_the_same_left_edge() {
        let mut mesh = support::stock(2., true);
        mesh.set_seam_boxes(&[SeamBox {
            target: SeamTarget::Left,
            min: [3., 5., 0.],
            ..BOX
        }])
        .unwrap();
        for generator in [Generator::Classic, Generator::Arachne] {
            let job = slice(
                &mesh,
                WallSettings {
                    generator,
                    ..Default::default()
                },
                1,
            );
            let mut starts: Vec<_> = job.layers()[0]
                .moves
                .iter()
                .filter(|m| m.seam)
                .map(|m| m.from)
                .collect();
            starts.sort_by(|a, b| a[1].total_cmp(&b[1]));
            assert_eq!(starts.len(), 2);
            check(starts[0], [11., 14.2]);
            check(starts[1], [11., 15.8]);
        }
    }

    #[test]
    fn a_rebased_tilted_model_scales_boxes_in_the_same_frame_as_the_part() {
        let mut mesh = support::stock(2., false);
        // X rotation maps the underside to the rear and Y to the new height.
        mesh.set_seam_boxes(&[SeamBox {
            min: [2., 2., -1.],
            max: [5., 6., 1.],
            ..BOX
        }])
        .unwrap();
        let placed = mesh
            .oriented(Pose {
                object: [90., 0., 0.],
                ..Default::default()
            })
            .unwrap()
            .unwrap();
        assert_eq!(placed.base(), -3.);
        let mut motion = Motion::default();
        motion.material.xy = 80.;
        motion.material.z = 125.;
        let job = Job::prepare_profile(
            &placed,
            Settings {
                volume: Volume {
                    x: 80.,
                    y: 80.,
                    z: 40.,
                },
                position: [6., 8.],
                width: 0.4,
                height: 0.2,
            },
            Process {
                walls: 1,
                density: 100,
                ..Default::default()
            },
            WallSettings::default(),
            motion,
        )
        .unwrap();
        assert_eq!(job.layers().len(), 32);
        for (i, layer) in job.layers().iter().enumerate() {
            let a = layer
                .moves
                .iter()
                .find(|m| m.seam && m.role == Role::OuterWall)
                .unwrap();
            if (8..24).contains(&i) {
                check(a.from, [6. + 3.5 * 1.25, 8. + 5. * 1.25 - 0.2]);
            } else {
                assert!((a.from[0] - 10.375).abs() > 1.);
            }
        }
    }

    #[test]
    fn bad_volume_coordinates_do_not_replace_valid_modifiers() {
        let mut mesh = support::stock(2., false);
        mesh.set_seam_boxes(&[BOX]).unwrap();
        for bad in [2., 1., f64::NAN, f64::INFINITY, 1e7] {
            let spec = SeamBox {
                max: [bad, 9., 2.],
                ..BOX
            };
            assert!(mesh.set_seam_boxes(&[BOX, spec]).is_err());
            assert_eq!(mesh.seam_boxes().len(), 1);
        }
    }
    const ENFORCE: SeamBox = SeamBox {
        target: SeamTarget::Enforced,
        ..BOX
    };
    const BLOCK: SeamBox = SeamBox {
        target: SeamTarget::Blocked,
        min: [-1.; 3],
        max: [9.; 3],
    };
    const NEUTRAL: SeamBox = SeamBox {
        target: SeamTarget::Neutral,
        ..BOX
    };

    #[test]
    fn enforced_prefers_the_middle_sample_or_a_sharp_corner() {
        let mut mesh = support::stock(2., false);
        for generator in [Generator::Classic, Generator::Arachne] {
            for clockwise in [true, false] {
                for (b, expected) in [
                    (ENFORCE, [9.4, 15.8]),
                    (
                        SeamBox {
                            min: [6., 5., 0.],
                            max: [9., 9., 2.],
                            ..ENFORCE
                        },
                        [13.8, 15.8],
                    ),
                    (
                        SeamBox {
                            min: [3., 7., 0.],
                            max: [3.25, 9., 2.],
                            ..ENFORCE
                        },
                        [9.125, 15.8],
                    ),
                ] {
                    mesh.set_seam_boxes(&[b]).unwrap();
                    for seam in [Seam::Aligned, Seam::AlignedBack] {
                        let job = slice(
                            &mesh,
                            WallSettings {
                                generator,
                                clockwise,
                                seam,
                                ..Default::default()
                            },
                            1,
                        );
                        for layer in job.layers() {
                            let track: Vec<_> = layer
                                .moves
                                .iter()
                                .filter(|m| m.role == Role::OuterWall)
                                .collect();
                            check(track[0].from, expected);
                            assert!(track[0].seam && track.len() <= 5);
                            assert_eq!(track.last().unwrap().to, track[0].from);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn weak_zones_respect_priority_and_an_exact_position_overrides_them() {
        let mut mesh = support::stock(2., false);
        for (boxes, x) in [
            (vec![NEUTRAL, BLOCK], 11.),
            (vec![ENFORCE, BLOCK], 9.4),
            (vec![BLOCK, ENFORCE, BOX], 9.5),
            (
                vec![
                    SeamBox {
                        min: [4., 7., 0.],
                        ..NEUTRAL
                    },
                    ENFORCE,
                ],
                // The last permitted sample is 0.001 mm outside the overriding zone.
                8.9995,
            ),
            (
                vec![
                    SeamBox {
                        min: [4., 7., 0.],
                        max: [9., 9., 2.],
                        ..BLOCK
                    },
                    ENFORCE,
                ],
                // The last permitted sample is 0.001 mm outside the overriding zone.
                8.9995,
            ),
        ] {
            mesh.set_seam_boxes(&boxes).unwrap();
            let job = slice(&mesh, WallSettings::default(), 1);
            for layer in job.layers() {
                let wall = layer.moves.iter().find(|m| m.seam).unwrap();
                check(wall.from, [x, 15.8]);
            }
        }
    }

    #[test]
    fn wholly_blocked_contours_warn_and_retain_the_automatic_seam() {
        let mut mesh = support::stock(2., true);
        let reference = slice(&mesh, WallSettings::default(), 2);
        mesh.set_seam_boxes(&[BLOCK, NEUTRAL]).unwrap();
        let job = slice(&mesh, WallSettings::default(), 2);
        assert!(job.warning().unwrap().contains("interamente bloccato"));
        assert_eq!(job.simulation_gcode(), reference.simulation_gcode());
    }

    #[test]
    fn nearest_and_back_choose_different_ends_and_follow_inner_loops() {
        let mut mesh = support::stock(2., false);
        mesh.set_seam_boxes(&[ENFORCE]).unwrap();
        for (mode, x) in [(Seam::Nearest, 8.), (Seam::Back, 11.)] {
            let job = slice(
                &mesh,
                WallSettings {
                    seam: mode,
                    ..Default::default()
                },
                3,
            );
            let mut count = 0;
            for m in job.layers()[0].moves.iter().filter(|m| m.seam) {
                assert!((m.from[0] - x).abs() < 0.00001, "{mode:?} {:?}", m.from);
                count += 1;
            }
            assert_eq!(count, 3);
        }
    }

    #[test]
    fn random_is_repeatable_and_never_escapes_a_neutral_window() {
        let mut mesh = support::stock(2., false);
        mesh.set_seam_boxes(&[NEUTRAL, BLOCK]).unwrap();
        let opts = WallSettings {
            seam: Seam::Random,
            ..Default::default()
        };
        let job = slice(&mesh, opts, 1);
        assert_eq!(
            job.simulation_gcode(),
            slice(&mesh, opts, 1).simulation_gcode()
        );
        let xs: Vec<_> = job
            .layers()
            .iter()
            .map(|l| {
                let [x, y] = l.moves.iter().find(|m| m.seam).unwrap().from;
                assert!((y - 15.8).abs() < 1e-5 && (8.0..=11.).contains(&x));
                x
            })
            .collect();
        assert!(xs.windows(2).any(|p| (p[1] - p[0]).abs() > 0.1));
    }

    #[test]
    fn a_height_limited_zone_preserves_other_layers_and_respects_the_closed_boundary() {
        let mut mesh = support::stock(2., false);
        mesh.set_seam_boxes(&[
            SeamBox {
                min: [2., 7., 0.6],
                max: [5., 9., 1.6],
                ..ENFORCE
            },
            SeamBox {
                min: [6., 5., 0.],
                ..BLOCK
            },
        ])
        .unwrap();
        for mode in [Seam::Aligned, Seam::Nearest, Seam::Back, Seam::Random] {
            let job = slice(
                &mesh,
                WallSettings {
                    seam: mode,
                    ..Default::default()
                },
                1,
            );
            for (i, l) in job.layers().iter().enumerate() {
                let [x, y] = l.moves.iter().find(|m| m.seam).unwrap().from;
                assert!(x < 12. || y < 13.);
                if (3..8).contains(&i) {
                    assert!((8. - 1e-6..=11. + 1e-6).contains(&x) && (y - 15.8).abs() < 1e-5);
                }
            }
        }
    }

    #[test]
    fn bore_and_shell_use_the_same_counterclockwise_zone_direction() {
        let mut mesh = support::stock(2., true);
        mesh.set_seam_boxes(&[SeamBox {
            min: [3., 5., 0.],
            max: [4.8, 9., 2.],
            ..ENFORCE
        }])
        .unwrap();
        for clockwise in [true, false] {
            let job = slice(
                &mesh,
                WallSettings {
                    clockwise,
                    ..Default::default()
                },
                1,
            );
            let mut starts: Vec<_> = job.layers()[0]
                .moves
                .iter()
                .filter(|m| m.seam)
                .map(|m| m.from)
                .collect();
            starts.sort_by(|a, b| a[1].total_cmp(&b[1]));
            assert_eq!(starts.len(), 2);
            check(starts[0], [9.8, 14.2]);
            check(starts[1], [9.8, 15.8]);
        }
    }

    #[test]
    fn a_blocker_at_the_top_excludes_both_boundary_points() {
        let mut mesh = support::stock(2., false);
        mesh.set_seam_boxes(&[SeamBox {
            min: [-1., 7., 0.],
            ..BLOCK
        }])
        .unwrap();
        let job = slice(
            &mesh,
            WallSettings {
                seam: Seam::Back,
                ..Default::default()
            },
            1,
        );
        for layer in job.layers() {
            let wall = layer.moves.iter().find(|m| m.seam).unwrap();
            assert!((wall.from[1] - 14.999).abs() < 1e-5);
        }
    }
}

#[test]
fn aligned_seams_stay_on_one_corner_through_a_long_unchanged_frame() {
    let square = support::frame(2., -4., 4., Some((-2., 2.)));
    for (axis, degrees) in [(0, -40_f64), (1, 0.), (1, 5.)] {
        let mesh = support::from_faces(
            square
                .triangles()
                .iter()
                .map(|face| {
                    face.map(|mut p| {
                        p[axis] += p[axis].signum() * 4.;
                        p
                    })
                })
                .collect(),
        );
        let (s, c) = degrees.to_radians().sin_cos();
        let angle = f64::from(s as f32).atan2(f64::from(c as f32));
        let placed = mesh
            .oriented(orca_rust_core::mesh::Pose {
                instance_z: angle.to_degrees(),
                ..Default::default()
            })
            .unwrap()
            .unwrap_or(mesh);
        let job = slice_at(
            &placed,
            WallSettings {
                generator: Generator::Classic,
                seam: Seam::Aligned,
                ..Default::default()
            },
            1,
            [20., 20.],
        );
        let mut seams = job.layers().iter().map(|l| {
            let mut points = l
                .moves
                .iter()
                .filter(|m| m.seam)
                .map(|m| m.from)
                .collect::<Vec<_>>();
            assert_eq!(points.len(), 2);
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            points
        });
        let first = seams.next().unwrap();
        for points in seams {
            assert_eq!(first, points, "angle {degrees}");
        }
    }
}

mod painted {
    use super::*;
    use SeamPaint::{Blocked, Clear, Enforced};
    use orca_rust_core::mesh::{Pose, SeamBox, SeamPaint, SeamTarget};

    fn stripe() -> Mesh {
        let rings = [0., 2.].map(|z| {
            vec![
                [0., 0., z],
                [2. + z, 0., z],
                [4. + z, 0., z],
                [8., 0., z],
                [8., 8., z],
                [0., 8., z],
            ]
        });
        let mut mesh = support::from_faces(loft(rings.into(), [4., 4.]));
        mesh.paint_face(2, Enforced).unwrap();
        mesh.paint_face(3, Enforced).unwrap();
        mesh
    }

    #[test]
    fn paint_is_bound_to_source_geometry_and_order() {
        let mesh = stripe();
        let data = mesh.seam_paint_json();
        let mut other = stripe();
        other.set_seam_paint(Vec::new()).unwrap();
        let colors = other.decode_seam_paint(data.as_bytes()).unwrap();
        other.set_seam_paint(colors).unwrap();
        assert_eq!(other.seam_paint(), mesh.seam_paint());
        let mut faces = mesh.triangles().to_vec();
        faces.swap(0, 1);
        assert!(
            support::from_faces(faces)
                .decode_seam_paint(data.as_bytes())
                .is_err()
        );
        assert!(
            mesh.decode_seam_paint(data.replace("0440", "0A40").as_bytes())
                .is_err()
        );
        assert!(other.paint_face(mesh.face_count(), Blocked).is_err());
        assert!(other.set_seam_paint(vec![Blocked]).is_err());
        assert_eq!(other.seam_paint_json(), data);
        other
            .set_seam_paint(vec![Clear; mesh.face_count()])
            .unwrap();
        assert!(other.seam_paint().is_empty());
    }

    #[test]
    fn slanted_stripe_is_aligned_in_physical_z_and_stays_inside_paint() {
        let mesh = stripe();
        for generator in [Generator::Classic, Generator::Arachne] {
            for seam in [
                Seam::Aligned,
                Seam::AlignedBack,
                Seam::Back,
                Seam::Nearest,
                Seam::Random,
            ] {
                let opts = WallSettings {
                    seam,
                    generator,
                    ..Default::default()
                };
                let job = slice(&mesh, opts, 1);
                for (i, l) in job.layers().iter().enumerate() {
                    let wall = l.moves.iter().find(|m| m.seam).unwrap();
                    let [x, y] = wall.from;
                    let lo = 8.1 + i as f64 * 0.2;
                    assert!(
                        x >= lo - 1e-5 && x <= lo + 2.00001,
                        "{generator:?} {seam:?} {i} {x}"
                    );
                    assert!((y - 8.2).abs() < 1e-5);
                    if matches!(seam, Seam::Aligned | Seam::AlignedBack) {
                        let reference = [
                            9.131, 9.291, 9.476, 9.678, 9.892, 10.108, 10.322, 10.524, 10.709,
                            10.869,
                        ];
                        assert!((x - reference[i]).abs() < 0.001, "{i}: {x}");
                    }
                }
                assert!((job.distance(Role::OuterWall) - 304.).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn all_blocked_warns_and_full_green_or_cap_paint_keeps_the_automatic_seam() {
        let mut mesh = support::stock(2., false);
        let reference = slice(&mesh, WallSettings::default(), 1).simulation_gcode();
        for color in [Enforced, Blocked] {
            mesh.set_seam_paint(vec![color; mesh.face_count()]).unwrap();
            let job = slice(&mesh, WallSettings::default(), 1);
            assert_eq!(job.warning().is_some(), color == Blocked);
            assert_eq!(job.simulation_gcode(), reference);
        }
        mesh.set_seam_paint(Vec::new()).unwrap();
        mesh.paint_face(9, Enforced).unwrap();
        assert_eq!(
            slice(&mesh, WallSettings::default(), 1).simulation_gcode(),
            reference
        );
    }

    #[test]
    fn paint_survives_pose_and_precise_points_override_it() {
        let mut mesh = stripe();
        for exact in [false, true] {
            if exact {
                mesh.set_seam_boxes(&[SeamBox {
                    min: [2., 7., 0.],
                    max: [4., 9., 2.],
                    target: SeamTarget::Center,
                }])
                .unwrap();
            }
            let placed = mesh
                .oriented(Pose {
                    instance_z: 90.,
                    ..Default::default()
                })
                .unwrap()
                .unwrap();
            assert_eq!(placed.seam_paint(), mesh.seam_paint());
            let job = slice(&placed, WallSettings::default(), 2);
            for l in job.layers() {
                let [x, y] = l
                    .moves
                    .iter()
                    .find(|m| m.seam && m.role == Role::OuterWall)
                    .unwrap()
                    .from;
                if exact {
                    assert!((x - 6.2).hypot(y - 11.) < 1e-5);
                } else {
                    assert!((x - 13.8).abs() < 1e-5 && (11.0..13.0).contains(&y));
                }
            }
        }
    }

    #[test]
    fn weak_boxes_reclassify_paint_before_selection() {
        let mut mesh = stripe();
        mesh.set_seam_boxes(&[
            SeamBox {
                min: [0., -1., 0.],
                max: [8., 1., 2.],
                target: SeamTarget::Neutral,
            },
            SeamBox {
                min: [1., 7., 0.],
                max: [3., 9., 2.],
                target: SeamTarget::Enforced,
            },
        ])
        .unwrap();
        for layer in slice(&mesh, WallSettings::default(), 1).layers() {
            let [x, y] = layer.moves.iter().find(|m| m.seam).unwrap().from;
            assert!((x - 8.).hypot(y - 15.8) < 1e-5);
        }
    }

    #[test]
    fn only_a_true_corner_can_pin_a_diagonal_patch() {
        let mut mesh = support::stock(2., false);
        mesh.paint_face(5, Enforced).unwrap();
        for generator in [Generator::Classic, Generator::Arachne] {
            for seam in [Seam::Aligned, Seam::AlignedBack] {
                let job = slice(
                    &mesh,
                    WallSettings {
                        seam,
                        generator,
                        ..Default::default()
                    },
                    1,
                );
                for l in job.layers() {
                    let [x, y] = l.moves.iter().find(|m| m.seam).unwrap().from;
                    assert!((x - 13.8).hypot(y - 15.8) < 1e-5);
                }
            }
        }
    }

    fn rotated_starts(
        mesh: &Mesh,
        degrees: f64,
        generator: Generator,
        seam: Seam,
    ) -> Vec<Vec<[f64; 2]>> {
        // The rotation coefficients of a 3MF build item are single precision.
        let (s, c) = degrees.to_radians().sin_cos();
        let angle = f64::from(s as f32).atan2(f64::from(c as f32));
        let placed = mesh
            .oriented(Pose {
                instance_z: angle.to_degrees(),
                ..Default::default()
            })
            .unwrap()
            .unwrap();
        let job = slice(
            &placed,
            WallSettings {
                generator,
                seam,
                ..Default::default()
            },
            1,
        );
        let (s, c) = angle.sin_cos();
        job.layers()
            .iter()
            .map(|layer| {
                let mut corners: Vec<_> = layer
                    .moves
                    .iter()
                    .filter(|m| m.seam)
                    .map(|m| {
                        let [x, y] = [m.from[0] - 10., m.from[1] - 12.];
                        [c * x + s * y, c * y - s * x]
                    })
                    .collect();
                corners.sort_by(|a, b| b[0].hypot(b[1]).total_cmp(&a[0].hypot(a[1])));
                corners
            })
            .collect()
    }

    #[test]
    fn a_single_arachne_bore_is_scored_in_its_print_direction() {
        let mesh = support::stock(2., true);
        for degrees in [10., 30., 60., 90.] {
            for pair in rotated_starts(&mesh, degrees, Generator::Arachne, Seam::Aligned) {
                let [_, [x, y]] = pair[..] else {
                    panic!("expected two seams")
                };
                assert!((x - 2.043).hypot(y - 2.2) < 0.002, "{degrees} {pair:?}");
            }
        }
    }

    #[test]
    fn aligned_bore_reuses_the_corner_hidden_on_more_layers() {
        let mesh = support::stock_inner(2., Some(3.));
        for degrees in [10., 15., 30., 60., 70., 80., 90.] {
            for pair in rotated_starts(&mesh, degrees, Generator::Arachne, Seam::Aligned) {
                let [_, [x, y]] = pair[..] else {
                    panic!("expected two seams")
                };
                assert!((x + 1.154).hypot(y - 1.154) < 0.002, "{degrees} {pair:?}");
            }
        }
    }

    #[test]
    fn aligned_frame_cut_depends_on_horizontal_sweep_order() {
        // Preserve the two millimetre border while widening just one axis.
        for (axis, degrees, expected) in [(0, 75., [-7.8, 3.8]), (1, 10., [-3.8, 7.8])] {
            let square = support::stock(2., true);
            let mesh = support::from_faces(
                square
                    .triangles()
                    .iter()
                    .map(|t| {
                        t.map(|mut p| {
                            p[axis] += (p[axis] - 4.).signum() * 4.;
                            p
                        })
                    })
                    .collect(),
            );
            for pair in rotated_starts(&mesh, degrees, Generator::Arachne, Seam::Aligned) {
                let [[x, y], _] = pair[..] else {
                    panic!("expected two seams")
                };
                assert!(
                    (x - expected[0]).hypot(y - expected[1]) < 0.002,
                    "{degrees} {pair:?}"
                );
            }
        }
    }

    #[test]
    fn the_sweep_tangent_tracks_the_transition_angle_in_both_directions() {
        let mesh = support::stock(2., true)
            .oriented(Pose {
                instance_z: 45.,
                ..Default::default()
            })
            .unwrap()
            .unwrap();
        let k = std::f64::consts::FRAC_1_SQRT_2;
        for (transition, y) in [(5., -2.055), (10., -2.0655), (15., -2.075), (20., -2.082)] {
            for clockwise in [true, false] {
                let opts = WallSettings {
                    clockwise,
                    wall_transition_angle: transition,
                    ..Default::default()
                };
                let job = slice(&mesh, opts, 1);
                for l in job.layers() {
                    let points: Vec<_> = l
                        .moves
                        .iter()
                        .filter(|m| m.role == Role::OuterWall)
                        .map(|m| {
                            let (a, b) = (m.from[0] - 10., m.from[1] - 12.);
                            [k * (a + b), k * (b - a)]
                        })
                        .collect();
                    assert_eq!(points.len(), 16);
                    for [u, v] in [[2.2, y], [2.043, -2.2], [-2.2, -2.043]] {
                        assert!(
                            points.iter().any(|[a, b]| (a - u).hypot(b - v) < 0.002),
                            "{transition} {points:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn paint_across_a_corner_preserves_the_original_angle_and_cut() {
        let mut mesh = support::stock(2., false);
        for f in 2..6 {
            mesh.paint_face(f, Enforced).unwrap();
        }
        for generator in [Generator::Classic, Generator::Arachne] {
            for seam in [Seam::Aligned, Seam::AlignedBack] {
                for (angle, expected) in [(-40., 3.8), (-127.5, -3.8), (30., 3.8)] {
                    for corners in rotated_starts(&mesh, angle, generator, seam) {
                        let [[x, y]] = corners[..] else {
                            panic!("expected one perimeter")
                        };
                        assert!(
                            (x - expected).hypot(y - 3.8) < 0.002,
                            "{generator:?} {seam:?} {angle} {corners:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn rotating_an_enforced_bore_keeps_both_seams_on_their_own_perimeter() {
        let mut mesh = support::stock(2., true);
        for f in 2..4 {
            mesh.paint_face(f, Enforced).unwrap();
        }
        for (angle, classic, arachne) in [
            (30., [3.8, -3.8, 2.2], [-3.8, 3.8, 2.043]),
            (-40., [3.8, 3.8, -2.2], [-3.8, -3.8, 2.043]),
            (-127.5, [-3.8, 3.8, 2.2], [3.8, -3.8, 2.043]),
        ] {
            for (generator, [u, v, w]) in
                [(Generator::Classic, classic), (Generator::Arachne, arachne)]
            {
                for corners in rotated_starts(&mesh, angle, generator, Seam::Aligned) {
                    let [[x, y], [a, b]] = corners[..] else {
                        panic!("expected two perimeters")
                    };
                    assert!(
                        (x - u).hypot(y - v) < 0.002,
                        "{generator:?} {angle} {corners:?}"
                    );
                    assert!(
                        (a - w).hypot(b + 2.2) < 0.002,
                        "{generator:?} {angle} {corners:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_painted_bore_does_not_move_the_outer_wall() {
        for generator in [Generator::Classic, Generator::Arachne] {
            let mut mesh = support::stock(2., true);
            let opts = WallSettings {
                generator,
                ..Default::default()
            };
            let original = slice(&mesh, opts, 1);
            for f in [2, 3] {
                mesh.paint_face(f, Enforced).unwrap();
            }
            let painted = slice(&mesh, opts, 1);
            let outer = |job: &Job| {
                job.layers()
                    .iter()
                    .map(|l| {
                        l.moves
                            .iter()
                            .find(|m| m.seam && (m.from[1] - 12.).abs() > 3.)
                            .unwrap()
                            .from
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(outer(&original), outer(&painted));
            for layer in painted.layers() {
                let [_, y] = layer
                    .moves
                    .iter()
                    .find(|m| m.seam && (m.from[1] - 12.).abs() < 3.)
                    .unwrap()
                    .from;
                assert!((y - 9.8).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn full_green_respects_local_neutral_and_blocking_overrides() {
        let mut mesh = support::stock(2., false);
        mesh.set_seam_paint(vec![Enforced; mesh.face_count()])
            .unwrap();
        mesh.set_seam_boxes(&[
            SeamBox {
                min: [-1., 1., 0.],
                max: [9., 9., 2.],
                target: SeamTarget::Neutral,
            },
            SeamBox {
                min: [1., -1., 0.],
                max: [9., 1., 2.],
                target: SeamTarget::Blocked,
            },
        ])
        .unwrap();
        let job = slice(
            &mesh,
            WallSettings {
                seam: Seam::Random,
                ..Default::default()
            },
            1,
        );
        for layer in job.layers() {
            let [x, y] = layer.moves.iter().find(|m| m.seam).unwrap().from;
            assert!(x < 7. && y < 9.);
        }
    }
}

#[test]
fn aligned_medial_wall_stays_on_one_corner_and_clips_a_single_gap() {
    for thickness in [0.3, 0.5, 0.6] {
        let frame = support::stock_inner(2., Some(thickness));
        for rotation in [0., 30., 45.] {
            let placed = frame
                .oriented(orca_rust_core::mesh::Pose {
                    instance_z: rotation,
                    ..Default::default()
                })
                .unwrap();
            let job = slice_with_gap(
                placed.as_ref().unwrap_or(&frame),
                WallSettings::default(),
                1,
                [6., 8.],
            );
            let mut first = None;
            for layer in job.layers() {
                let mut extrusion = layer.moves.iter().filter(|m| m.extrude);
                let start = extrusion.next().unwrap();
                assert!(start.seam);
                assert_eq!(*first.get_or_insert(start.from), start.from);
                let mut last = start.to;
                for m in extrusion {
                    assert!(!m.seam);
                    assert_eq!(last, m.from);
                    last = m.to;
                }
                let gap = (start.from[0] - last[0]).hypot(start.from[1] - last[1]);
                assert!((gap - 0.04).abs() < 1e-5);
            }
        }
    }
}

#[test]
fn classic_inner_wall_projects_at_the_bore_cut_in_print_direction() {
    use orca_rust_core::walls::Sequence;
    let mesh = support::stock(2., true);
    for (clockwise, expected) in [(false, [1.8, 6.6]), (true, [1.4, 6.2])] {
        let options = WallSettings {
            clockwise,
            sequence: Sequence::InnerOuter,
            ..WallSettings::classic()
        };
        let job = slice_at(&mesh, options, 2, [10., 10.]);
        for layer in job.layers() {
            let seams: Vec<_> = layer.moves.iter().filter(|m| m.seam).collect();
            assert_eq!(seams.len(), 4);
            for (movement, (role, p)) in seams.iter().zip([
                (Role::InnerWall, expected),
                (Role::OuterWall, [1.8, 6.2]),
                (Role::InnerWall, [7.4, 7.4]),
                (Role::OuterWall, [7.8, 7.8]),
            ]) {
                assert_eq!(movement.role, role);
                for (value, local) in movement.from.into_iter().zip(p) {
                    assert!(
                        (value - 10. - local).abs() < 0.00001,
                        "{:?} {p:?}",
                        movement.from
                    );
                }
            }
        }
    }
}
