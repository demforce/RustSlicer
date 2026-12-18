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
fn zero_thickness_and_both_off_values_match_default_and_invalid_inputs_fail() {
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
        assert_eq!(w.fuzzy.scope, Scope::Off);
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
