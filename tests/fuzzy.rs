use orca_rust_core::{
    fuzzy::{Fuzzy, Mode, Noise, Scope},
    job::{Job, Process, Role, Settings},
    mesh::Mesh,
    profile::Profile,
    slice::Volume,
    walls::{Generator, WallSettings},
};
mod support;
use support::stock;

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

fn skin() -> Fuzzy {
    Fuzzy {
        scope: Scope::External,
        ..Fuzzy::default()
    }
}

fn slice(mesh: &Mesh, fuzzy: Fuzzy, generator: Generator) -> Job {
    Job::prepare_configured(
        mesh,
        SETTINGS,
        Process {
            walls: 2,
            ..Process::default()
        },
        WallSettings {
            generator,
            fuzzy,
            ..WallSettings::default()
        },
    )
    .unwrap()
}

fn samples(job: &Job, layer: usize) -> Vec<([f64; 2], f64)> {
    job.layers()[layer]
        .moves
        .iter()
        .filter(|m| m.role == Role::OuterWall)
        .map(|m| (m.to, m.width))
        .collect()
}

#[test]
fn scopes_classify_holes_before_final_direction_and_only_selected_depths() {
    let mesh = stock(2., true);
    for generator in [Generator::Classic, Generator::Arachne] {
        for (scope, outer, hole, inner) in [
            (Scope::Off, false, false, false),
            (Scope::External, true, false, false),
            (Scope::Hole, false, true, false),
            (Scope::All, true, true, false),
            (Scope::AllWalls, true, true, true),
        ] {
            let job = slice(&mesh, Fuzzy { scope, ..skin() }, generator);
            let (mut outside, mut bore, mut deep) = (0, 0, 0);
            for m in &job.layers()[1].moves {
                if m.role == Role::InnerWall {
                    deep += 1;
                }
                if m.role == Role::OuterWall {
                    if m.to.iter().all(|v| (11.0..17.).contains(v)) {
                        bore += 1;
                    } else {
                        outside += 1;
                    }
                }
            }
            assert_eq!(
                (outside > 25, bore > 25, deep > 50),
                (outer, hole, inner),
                "{generator:?} {scope:?} {outside} {bore} {deep}"
            );
            assert!(samples(&job, 0).len() < 25);
        }
    }
}

#[test]
fn seeded_texture_is_stable_across_jobs_but_never_copies_the_layer_cache() {
    let mesh = stock(2., false);
    let cfg = Fuzzy {
        first_layer: true,
        ..skin()
    };
    let a = slice(&mesh, cfg, Generator::Arachne);
    let b = slice(&mesh, cfg, Generator::Arachne);
    assert_eq!(a.simulation_gcode(), b.simulation_gcode());
    assert!(samples(&a, 0).len() > 90);
    for i in 2..10 {
        assert_ne!(samples(&a, i), samples(&a, i - 2));
        let seams = a.layers()[i]
            .moves
            .iter()
            .filter(|m| m.seam && m.role == Role::OuterWall)
            .collect::<Vec<_>>();
        assert_eq!(seams.len(), 1);
        assert!(seams[0].from.iter().all(|v| (v - 14.).abs() > 3.3));
    }
}

#[test]
fn width_modes_affect_deposition_and_obey_the_pitch_floor() {
    let mesh = stock(2., false);
    let plan = |mode, generator| {
        slice(
            &mesh,
            Fuzzy {
                mode,
                thickness: 0.6,
                ..skin()
            },
            generator,
        )
    };
    let classic = plan(Mode::Displacement, Generator::Classic);
    for mode in [Mode::Extrusion, Mode::Combined] {
        assert_eq!(
            samples(&classic, 1),
            samples(&plan(mode, Generator::Classic), 1)
        );
        let job = plan(mode, Generator::Arachne);
        let points = samples(&job, 1);
        assert!(
            points
                .iter()
                .all(|(_, w)| *w >= 2.05 * 0.2 * (1. - std::f64::consts::FRAC_PI_4) - 1e-8)
        );
        assert!(points.iter().any(|(_, w)| *w < 0.2));
        assert!(points.iter().any(|(_, w)| *w > 0.8));
        let displaced = points
            .iter()
            .any(|([x, y], _)| (11.0..17.).contains(x) && ((y - 14.).abs() - 3.8).abs() > 0.05);
        assert_eq!(displaced, mode == Mode::Combined);
    }
}

#[test]
fn ripple_profile_tracks_phase_groups_and_object_center() {
    let profile = Profile::from_json(include_str!("../examples/fuzzy.json")).unwrap();
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, inactive) = profile.apply(&mut s, &mut p, &mut w).unwrap();
    assert!(inactive.is_empty());
    let mesh = stock(2., false);
    let job = Job::prepare_profile(&mesh, s, p, w, motion).unwrap();
    assert_eq!(samples(&job, 2), samples(&job, 3));
    assert_ne!(samples(&job, 2), samples(&job, 4));
    assert_eq!(samples(&job, 1), samples(&job, 9));
    for (i, layer) in job.layers().iter().enumerate().skip(1) {
        let mut count = 0;
        for m in &layer.moves {
            let [x, y] = m.from;
            if m.role == Role::OuterWall && y > 17. && (11.0..17.).contains(&x) {
                let arc = 22.8 - (x - 14.);
                let dy = 0.14
                    * (std::f64::consts::TAU * (12. * arc / 30.4 - 0.25 * (i / 2) as f64)).sin();
                assert!((17.8 - y - dy).abs() < 1e-6);
                count += 1;
            }
        }
        assert!(count >= 29);
    }
}

#[test]
fn coherent_noise_responds_to_scale_octaves_and_persistence() {
    let mesh = stock(2., false);
    let render = |cfg| samples(&slice(&mesh, cfg, Generator::Arachne), 1);
    let random = render(skin());
    for noise in [
        Noise::Perlin,
        Noise::Billow,
        Noise::RidgedMulti,
        Noise::Voronoi,
    ] {
        let cfg = Fuzzy { noise, ..skin() };
        let result = render(cfg);
        assert_ne!(result, random);
        assert_ne!(result, render(Fuzzy { scale: 2., ..cfg }));
        if noise != Noise::Voronoi {
            assert_ne!(result, render(Fuzzy { octaves: 1, ..cfg }));
        }
        if matches!(noise, Noise::Billow | Noise::Perlin) {
            assert_ne!(
                result,
                render(Fuzzy {
                    persistence: 0.2,
                    ..cfg
                })
            );
        }
    }
}

#[test]
fn unpainted_mesh_and_zero_thickness_match_default_and_invalid_inputs_fail() {
    let mesh = stock(1., false);
    let baseline = slice(&mesh, Fuzzy::default(), Generator::Arachne).simulation_gcode();
    assert_eq!(
        baseline,
        slice(
            &mesh,
            Fuzzy {
                thickness: 0.,
                ..skin()
            },
            Generator::Arachne
        )
        .simulation_gcode()
    );
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    for v in ["none", "disabled_fuzzy"] {
        let mut profile = Profile::default();
        profile.put("fuzzy_skin", v);
        w.fuzzy = skin();
        profile.apply(&mut s, &mut p, &mut w).unwrap();
        assert_eq!(
            w.fuzzy.scope,
            if v == "none" {
                Scope::Painted
            } else {
                Scope::Off
            }
        );
        assert_eq!(
            baseline,
            slice(&mesh, w.fuzzy, Generator::Arachne).simulation_gcode()
        );
    }
    for (suffix, v) in [
        ("point_distance", "0"),
        ("point_distance", "5.1"),
        ("octaves", "11"),
        ("scale", "0"),
        ("persistence", "nan"),
        ("thickness", "2.1"),
        ("noise_type", "random"),
        ("mode", "bad"),
        ("ripples_per_layer", "0"),
        ("ripple_offset", "101%"),
        ("layers_between_ripple_offset", "0"),
    ] {
        let mut profile = Profile::default();
        profile.put(&format!("fuzzy_skin_{suffix}"), v);
        assert!(profile.apply(&mut s, &mut p, &mut w).is_err(), "{suffix}");
    }
}

#[test]
fn generated_coordinates_are_checked_at_the_plate_edge() {
    let options = WallSettings {
        fuzzy: Fuzzy {
            thickness: 1.,
            ..skin()
        },
        ..WallSettings::default()
    };
    let result = Job::prepare_configured(
        &stock(1., false),
        Settings {
            position: [0.; 2],
            ..SETTINGS
        },
        Process::default(),
        options,
    );
    assert!(result.err().unwrap().contains("fuori volume"));
}

#[test]
fn reverse_alternates_the_full_contour_stack_and_respects_the_inner_only_switch() {
    for inner_only in [false, true] {
        let w = WallSettings {
            fuzzy: skin(),
            overhang_reverse: true,
            reverse_inner_only: inner_only,
            ..WallSettings::default()
        };
        let job = Job::prepare_configured(
            &stock(2., true),
            SETTINGS,
            Process {
                walls: 2,
                ..Process::default()
            },
            w,
        )
        .unwrap();
        for (i, l) in job.layers().iter().enumerate() {
            let mut n = 0;
            for (j, m) in l.moves.iter().enumerate().filter(|(_, m)| m.seam) {
                let bore = m.from.iter().all(|v| (11.0..17.).contains(v));
                let area: f64 = l.moves[j..]
                    .iter()
                    .take_while(|v| v.role == m.role)
                    .map(|v| {
                        (v.from[0] - 14.) * (v.to[1] - 14.) - (v.from[1] - 14.) * (v.to[0] - 14.)
                    })
                    .sum();
                assert_eq!(
                    area < 0.,
                    bore || i % 2 == 1 && (!inner_only || m.role == Role::InnerWall)
                );
                n += 1;
            }
            assert_eq!(n, 4);
        }
    }
}

#[test]
fn bore_only_texture_checks_the_displaced_wall_before_printing_inner_loops() {
    for threshold in [10., 100.] {
        let mut w = WallSettings {
            fuzzy: Fuzzy {
                scope: Scope::Hole,
                ..skin()
            },
            overhang_reverse: true,
            ..WallSettings::default()
        };
        w.reverse_threshold.value = threshold;
        let job = Job::prepare_configured(
            &stock(2., true),
            SETTINGS,
            Process {
                walls: 2,
                ..Process::default()
            },
            w,
        )
        .unwrap();
        let layer = &job.layers()[1];
        for role in [Role::OuterWall, Role::InnerWall] {
            let area: f64 = layer
                .moves
                .iter()
                .filter(|v| v.role == role && v.from.iter().all(|q| (11.0..17.).contains(q)))
                .map(|v| (v.from[0] - 14.) * (v.to[1] - 14.) - (v.from[1] - 14.) * (v.to[0] - 14.))
                .sum();
            assert!(area.abs() > 30.);
            assert_eq!(area > 0., threshold == 10.);
        }
    }
}

#[test]
fn painted_triangle_selects_only_its_span_at_the_current_height() {
    use orca_rust_core::mesh::{PaintTarget, SeamPaint};
    let mut mesh = stock(2., false);
    // The first triangle covers x >= 4*z along the front of the cube.
    mesh.paint_facet(PaintTarget::FuzzySkin, 0, SeamPaint::Enforced)
        .unwrap();
    let cfg = Fuzzy {
        scope: Scope::Painted,
        distance: 0.12,
        thickness: 0.09,
        ..skin()
    };
    for generator in [Generator::Classic, Generator::Arachne] {
        let j = slice(&mesh, cfg, generator);
        let plain = slice(&mesh, Fuzzy::default(), generator);
        assert_eq!(samples(&j, 0), samples(&plain, 0));
        for (i, boundary) in [(1, 11.2), (4, 13.6), (7, 16.)] {
            let outer = samples(&j, i);
            let interior: Vec<_> = outer
                .iter()
                .filter(|(p, _)| p[0] > 10.3 && p[0] < 17.7 && p[1] < 11.)
                .collect();
            assert!(interior.len() >= 8, "{generator:?} {i} {outer:?}");
            assert!(
                interior.iter().all(|(p, _)| p[0] >= boundary - 0.001),
                "{i} {interior:?}"
            );
            assert!(interior.iter().any(|(p, _)| p[0] < boundary + 0.2));
            assert!(outer.iter().filter(|(p, _)| p[1] > 11.).count() <= 3);
            assert!(
                j.layers()[i]
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::InnerWall)
                    .count()
                    <= 6
            );
        }
        let off = slice(&mesh, Fuzzy::default(), generator);
        assert_eq!(
            off.simulation_gcode(),
            slice(&stock(2., false), Fuzzy::default(), generator).simulation_gcode()
        );
    }
}

#[test]
fn fuzzy_paint_on_bore_extends_contours_without_texturing_inner_passes() {
    use orca_rust_core::mesh::{PaintTarget, SeamPaint};
    let mut mesh = stock(2., true);
    for face in [2, 3] {
        mesh.paint_facet(PaintTarget::FuzzySkin, face, SeamPaint::Enforced)
            .unwrap();
    }
    for scope in [Scope::Painted, Scope::External] {
        let cfg = Fuzzy {
            scope,
            distance: 0.12,
            first_layer: true,
            ..skin()
        };
        let job = slice(&mesh, cfg, Generator::Arachne);
        let points = samples(&job, 0);
        let bore = points
            .iter()
            .filter(|(p, _)| p.iter().all(|v| (11.0..17.).contains(v)))
            .collect::<Vec<_>>();
        assert!(bore.iter().filter(|(p, _)| p[1] < 12.5).count() > 15);
        // The bore has rounded corners, so compare the actual vertices
        // on its far side with those of the untextured contour.
        let far_side = |job: &Job| {
            samples(job, 0)
                .into_iter()
                .filter(|(p, _)| p[1] > 13. && p.iter().all(|v| (11.0..17.).contains(v)))
                .collect::<Vec<_>>()
        };
        let plain = slice(&mesh, Fuzzy::default(), Generator::Arachne);
        let reference = far_side(&plain);
        assert!(reference.len() >= 4);
        assert_eq!(far_side(&job), reference);
        let inner = |job: &Job| {
            job.layers()[0]
                .moves
                .iter()
                .filter(|m| m.role == Role::InnerWall)
                .map(|m| (m.from, m.to, m.width))
                .collect::<Vec<_>>()
        };
        assert_eq!(inner(&job), inner(&plain));
        assert_eq!(points.len() - bore.len() > 25, scope == Scope::External);
    }
}

#[test]
fn painted_extrusion_mode_does_not_change_flow_on_the_opposite_wall() {
    use orca_rust_core::mesh::{PaintTarget, SeamPaint};
    let mut mesh = stock(2., false);
    for face in [0, 1] {
        mesh.paint_facet(PaintTarget::FuzzySkin, face, SeamPaint::Enforced)
            .unwrap();
    }
    let cfg = Fuzzy {
        scope: Scope::Painted,
        mode: Mode::Extrusion,
        distance: 0.1,
        ..skin()
    };
    let job = slice(&mesh, cfg, Generator::Arachne);
    let outer: Vec<_> = job.layers()[2]
        .moves
        .iter()
        .filter(|m| m.role == Role::OuterWall)
        .collect();
    assert!(
        outer
            .iter()
            .any(|m| m.to[1] < 11. && (m.width - 0.4).abs() > 0.05)
    );
    assert!(
        outer
            .iter()
            .filter(|m| m.to[1] > 17. || m.from[1] > 17.)
            .all(|m| (m.width - 0.4).abs() < 0.001)
    );
}

#[test]
fn separate_strokes_on_subtriangles_keep_the_middle_smooth_after_3mf_export() {
    use orca_rust_core::mesh::{Model, PaintTarget, SeamBrush, SeamPaint};
    let mut mesh = stock(2., false);
    let channel = PaintTarget::FuzzySkin;
    for x in [2., 6.] {
        let brush = SeamBrush {
            from: [x, 0.],
            to: [x, 2.],
            radius: 0.65,
            color: SeamPaint::Enforced,
        };
        let paint = mesh
            .facet_stroke(channel, brush, [0, 1], |p| [p[0], p[2]], |_, _| true)
            .unwrap()
            .unwrap();
        mesh.set_facet_paint(channel, paint).unwrap();
    }
    let bytes = mesh.to_3mf(Default::default(), [0., 0.]).unwrap();
    let loaded = Model::from_bytes(&bytes).unwrap();
    assert_eq!(
        loaded.mesh.facet_paint_json(channel),
        mesh.facet_paint_json(channel)
    );
    let cfg = Fuzzy {
        scope: Scope::Painted,
        distance: 0.14,
        thickness: 0.08,
        ..skin()
    };
    for generator in [Generator::Classic, Generator::Arachne] {
        let job = slice(&loaded.mesh, cfg, generator);
        for i in 1..10 {
            let outer = samples(&job, i);
            let mut bands = [0; 2];
            for (p, _) in outer
                .iter()
                .filter(|(p, _)| p[1] < 11. && (10.3..17.7).contains(&p[0]))
            {
                let index = usize::from(p[0] > 14.);
                assert!((p[0] - [12., 16.][index]).abs() <= 0.626, "{p:?}");
                bands[index] += 1;
            }
            assert!(bands.iter().all(|n| *n >= 6), "{generator:?} {i} {bands:?}");
        }
    }
}

#[test]
fn a_painted_face_can_be_enabled_or_erased_by_a_local_texture() {
    use orca_rust_core::mesh::{InfillVolume, PaintTarget, SeamPaint};
    let mut mesh = stock(2., false);
    for face in [0, 1] {
        mesh.paint_facet(PaintTarget::FuzzySkin, face, SeamPaint::Enforced)
            .unwrap();
    }
    for (setting, scope, left) in [
        ("none", Scope::Off, true),
        ("disabled_fuzzy", Scope::Painted, false),
    ] {
        mesh.set_infill_volumes(vec![InfillVolume {
            faces: support::frame(2., -1., 4., None).triangles().to_vec(),
            options: [("fuzzy_skin".into(), setting.into())]
                .into_iter()
                .collect(),
        }])
        .unwrap();
        let cfg = Fuzzy {
            scope,
            distance: 0.1,
            thickness: 0.08,
            ..skin()
        };
        for generator in [Generator::Classic, Generator::Arachne] {
            let job = slice(&mesh, cfg, generator);
            let front: Vec<_> = samples(&job, 3)
                .into_iter()
                .filter(|(p, _)| p[1] < 11. && (10.3..17.7).contains(&p[0]))
                .collect();
            assert!(front.len() > 25, "{generator:?} {setting} {front:?}");
            assert!(
                front.iter().all(|(p, _)| if left {
                    p[0] <= 14.00001
                } else {
                    p[0] >= 13.99999
                }),
                "{generator:?} {setting} {front:?}"
            );
        }
    }
}
