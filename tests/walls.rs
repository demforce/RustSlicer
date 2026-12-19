use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::Mesh,
    profile::{CATALOG, Profile, supported},
    slice::Volume,
    walls::{Generator, Seam, Sequence, WallSettings},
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

fn configured(mesh: &Mesh, opts: WallSettings) -> Job {
    Job::prepare_configured(mesh, SETTINGS, Process::default(), opts).unwrap()
}

// Stretch the existing watertight test block into a symmetric tapered rib.
fn rib(a: f64, b: f64) -> Mesh {
    let base = stock(2., false);
    let mut stl = vec![0; 80];
    stl.extend((base.face_count() as u32).to_le_bytes());
    for face in base.triangles() {
        stl.extend([0; 12]);
        for &[x, y, z] in face {
            let width = if x == 0. { a } else { b };
            for coord in [x * 15. / 8., 4. + (y - 4.) * width / 8., z] {
                stl.extend((coord as f32).to_le_bytes());
            }
        }
        stl.extend([0; 2]);
    }
    Mesh::from_stl(&stl).unwrap()
}

#[test]
fn thin_frame_has_one_continuous_wall_without_crossing_the_hole() {
    use geo::{Intersects, Line, Rect};
    let frame = stock_inner(2., Some(0.30));
    let job = configured(&frame, WallSettings::default());
    let hole = Rect::new((10.30, 10.30), (17.70, 17.70));
    for l in job.layers() {
        assert_eq!(l.moves.iter().filter(|m| m.seam).count(), 1);
        for m in l.moves.iter().filter(|m| m.extrude) {
            assert_eq!(m.role, Role::OuterWall);
            assert!((0.382..0.40).contains(&m.width));
            assert!(!hole.intersects(&Line::new(m.from, m.to)));
        }
    }
    assert!(
        Job::prepare_configured(
            &frame,
            SETTINGS,
            Process::default(),
            WallSettings::classic()
        )
        .is_err()
    );
    let classic = WallSettings {
        detect_thin_wall: true,
        ..WallSettings::classic()
    };
    assert!(configured(&frame, classic).distance(Role::OuterWall) > 300.);
}

#[test]
fn first_layer_minimum_and_feature_filter_are_independent() {
    let mesh = rib(0.30, 0.30);
    let opts = WallSettings {
        initial_layer_min_bead_width: 100.,
        ..WallSettings::default()
    };
    let job = configured(&mesh, opts);
    for (i, l) in job.layers().iter().enumerate() {
        let m = l.moves.iter().find(|m| m.extrude).unwrap();
        let pitch = if i == 0 { 0.4 } else { 0.34 };
        assert!((m.width - pitch - 0.04292037).abs() < 1e-6);
        assert!((m.to[1] - 14.).abs() < 1e-5 && !m.seam);
    }
    let reject = WallSettings {
        min_feature_size: 90.,
        ..opts
    };
    assert!(Job::prepare_configured(&mesh, SETTINGS, Process::default(), reject).is_err());
}

#[test]
fn taper_flow_and_width_are_consistent_with_export() {
    let job = configured(&rib(0.2, 0.58), WallSettings::default());
    let code = job.simulation_gcode();
    let mut exported = code
        .lines()
        .filter(|s| s.starts_with("G1 X") && s.contains(" E"));
    for l in job.layers() {
        let lines: Vec<_> = l.moves.iter().filter(|m| m.extrude).collect();
        assert!(lines.len() > 2);
        for m in lines {
            let distance = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
            let extrusion = exported
                .next()
                .unwrap()
                .split_whitespace()
                .find_map(|s| s.strip_prefix('E'))
                .unwrap()
                .parse::<f64>()
                .unwrap();
            let expected = distance * (m.width - 0.2 + std::f64::consts::PI * 0.05) * 0.2
                / (std::f64::consts::PI * 0.875_f64.powi(2));
            assert!((extrusion - expected).abs() < 1e-7);
        }
    }
    assert!(exported.next().is_none());
}

#[test]
fn gap_is_filled_once_or_absorbed_by_adaptive_walls() {
    let mesh = rib(1.1, 1.1);
    let adaptive = configured(&mesh, WallSettings::default());
    assert!(
        adaptive.layers()[0]
            .moves
            .iter()
            .filter(|m| m.extrude)
            .all(|m| m.role == Role::OuterWall && (m.width - 0.55).abs() < 1e-5)
    );
    let legacy = configured(&mesh, WallSettings::classic());
    assert!((legacy.distance(Role::Gap) - 142.4292).abs() < 0.0001);
    let classic = WallSettings {
        sequence: Sequence::InnerOuter,
        ..WallSettings::classic()
    };
    let job = configured(&mesh, classic);
    assert_eq!(job.distance(Role::Solid), 0.);
    for layer in job.layers() {
        let gaps: Vec<_> = layer.moves.iter().filter(|m| m.role == Role::Gap).collect();
        assert_eq!(gaps.len(), 1);
        assert!((gaps[0].width - 0.34292).abs() < 1e-5);
    }
    assert!(job.simulation_gcode().contains(";TYPE:Gap infill"));
    assert!((job.distance(Role::Gap) - 142.).abs() < 0.0001);
    let filtered = configured(
        &mesh,
        WallSettings {
            filter_out_gap_fill: 14.1,
            ..classic
        },
    );
    assert_eq!(job.distance(Role::Gap), filtered.distance(Role::Gap));
    let hollow = Job::prepare_configured(
        &mesh,
        SETTINGS,
        Process {
            density: 0,
            top: 0,
            bottom: 0,
            ..Process::default()
        },
        classic,
    )
    .unwrap();
    assert_eq!(hollow.distance(Role::Gap), 0.);
    for options in [
        WallSettings {
            gap_fill: false,
            ..classic
        },
        WallSettings {
            filter_out_gap_fill: 20.,
            ..classic
        },
    ] {
        assert_eq!(configured(&mesh, options).distance(Role::Gap), 0.);
    }
}

#[test]
fn seam_policies_order_direction_and_cache() {
    let mesh = stock(2., false);
    let opts = WallSettings::default();
    let aligned = configured(&mesh, opts);
    for l in aligned.layers() {
        let start = l.moves.iter().find(|m| m.seam).unwrap();
        assert_eq!(start.from, aligned.layers()[0].moves[1].from);
        assert!(start.from[1] > 17.7);
        let last = l.moves.iter().rfind(|m| m.role == Role::OuterWall).unwrap();
        assert!(((last.to[1] - start.from[1]).abs() - 0.04).abs() < 1e-5);
    }
    let nearest = configured(
        &mesh,
        WallSettings {
            seam: Seam::Nearest,
            ..opts
        },
    );
    assert!(nearest.layers()[0].moves[1].from[1] < 10.3);
    let random = WallSettings {
        seam: Seam::Random,
        ..opts
    };
    let job = configured(&mesh, random);
    assert_eq!(
        job.simulation_gcode(),
        configured(&mesh, random).simulation_gcode()
    );
    assert!(
        job.layers()
            .iter()
            .any(|l| l.moves[1].from != job.layers()[0].moves[1].from)
    );
    let process = Process {
        walls: 3,
        ..Process::default()
    };
    let opts = WallSettings {
        sequence: Sequence::InnerOuterInner,
        clockwise: true,
        staggered_inner_seams: true,
        ..opts
    };
    let job = Job::prepare_configured(&mesh, SETTINGS, process, opts).unwrap();
    let roles: Vec<_> = job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.seam)
        .map(|m| m.role)
        .collect();
    assert_eq!(roles, [Role::InnerWall, Role::InnerWall, Role::OuterWall]);
    let seams: Vec<_> = job.layers()[1].moves.iter().filter(|m| m.seam).collect();
    assert_eq!(
        seams.iter().map(|m| m.role).collect::<Vec<_>>(),
        [Role::InnerWall, Role::OuterWall, Role::InnerWall]
    );
    // The innermost loop starts the layer, leaving the neighbouring
    // perimeter to fill the space after the outer wall.
    let radius =
        |m: &orca_rust_core::job::Move| (m.from[0] - 14.).abs().max((m.from[1] - 14.).abs());
    assert!(radius(seams[0]) < radius(seams[2]));
}

#[test]
fn profile_roundtrip_and_motion_limits() {
    assert_eq!(CATALOG.lines().count(), 882);
    assert_eq!(
        CATALOG
            .lines()
            .filter(|r| supported(r.split('\t').next().unwrap()))
            .count(),
        882
    );
    let mut profile=Profile::from_json(r#"{"filament_max_volumetric_speed":["1.0"],"outer_wall_speed":["90"],"wall_generator":"classic","initial_layer_print_height":0.3,"initial_layer_line_width":"125%","support_filament":"1","machine_start_gcode":"G28"}"#).unwrap();
    profile.edit("wall_loops", "2").unwrap();
    let data = profile.json();
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, ignored) = Profile::from_json(&data)
        .unwrap()
        .apply(&mut s, &mut p, &mut w)
        .unwrap();
    assert_eq!(ignored, ["machine_start_gcode"]);
    assert_eq!(
        motion.details.filament_assignments().next(),
        Some(("support_filament", 1, 1))
    );
    assert_eq!(w.generator, Generator::Classic);
    assert_eq!(p.walls, 2);
    let job = Job::prepare_profile(&stock(2., false), s, p, w, motion).unwrap();
    assert_eq!(job.layers()[0].thickness, 0.3);
    assert_eq!(job.layers()[0].moves[1].width, 0.5);
    assert_eq!(job.layers()[1].moves[1].width, 0.4);
    let code = job.simulation_gcode();
    assert!(!code.contains("G28"));
    let speed = code
        .lines()
        .find(|l| l.contains(" E"))
        .unwrap()
        .split(" F")
        .last()
        .unwrap()
        .parse::<f64>()
        .unwrap()
        / 60.;
    assert!((speed * (0.5 - 0.3 + std::f64::consts::PI * 0.075) * 0.3 - 1.).abs() < 1e-5);
}

#[test]
fn distribution_spreads_width_change_over_innermost_walls() {
    let mesh = rib(1.7, 1.7);
    let p = Process {
        walls: 2,
        ..Process::default()
    };
    let outer_width = |count| {
        let opts = WallSettings {
            wall_distribution_count: count,
            precise_outer_wall: false,
            ..WallSettings::default()
        };
        let job = Job::prepare_configured(&mesh, SETTINGS, p, opts).unwrap();
        job.layers()[0]
            .moves
            .iter()
            .find(|m| m.role == Role::OuterWall)
            .unwrap()
            .width
    };
    assert_eq!(outer_width(1), 0.4);
    assert!((outer_width(2) - 0.44646).abs() < 0.0001);
}

#[test]
fn transitions_join_the_loop_and_use_multiple_widths() {
    use geo::{Distance, Euclidean, Line, Point};
    let job = configured(&rib(0.28, 1.30), WallSettings::default());
    for layer in job.layers() {
        let mut runs = layer
            .moves
            .split(|m| m.role != Role::OuterWall)
            .filter(|s| !s.is_empty());
        let a = runs.next().unwrap();
        let b = runs.next().unwrap();
        assert!(runs.next().is_none());
        let (rib, wall) = if a[0].seam { (b, a) } else { (a, b) };
        let end = if rib[0].from[0] > rib.last().unwrap().to[0] {
            rib[0].from
        } else {
            rib.last().unwrap().to
        };
        assert!(
            wall.iter()
                .any(|m| Euclidean.distance(&Point::from(end), &Line::new(m.from, m.to)) < 0.05)
        );
        assert!(wall.iter().any(|m| m.width > 0.50));
        assert!(wall.iter().any(|m| m.width < 0.41));
    }
}

#[test]
fn solid_gap_targets_and_ironing_do_not_reuse_interior_layers() {
    use orca_rust_core::{
        profile::Motion,
        surface::{GapTarget, Ironing, Surface},
    };
    let mesh = stock(2., false);
    let slice = |target| {
        Job::prepare_profile(
            &mesh,
            SETTINGS,
            Process::default(),
            WallSettings::default(),
            Motion {
                surface: Surface {
                    gap_target: target,
                    // Leave the corners open so this test isolates gap recovery.
                    face_overlap: 0.,
                    overlap: 0.,
                    solid_angle: Some(5.),
                    ironing: Ironing::Topmost,
                    ..Surface::default()
                },
                ..Motion::default()
            },
        )
        .unwrap()
    };
    let boundary = slice(GapTarget::TopBottom);
    for (i, l) in boundary.layers().iter().enumerate() {
        assert_eq!(
            l.moves.iter().any(|m| m.role == Role::Gap),
            i == 0 || i == 9
        );
        assert_eq!(l.moves.iter().any(|m| m.role == Role::Ironing), i == 9);
    }
    assert!(slice(GapTarget::Everywhere).distance(Role::Gap) > boundary.distance(Role::Gap));
    assert_eq!(slice(GapTarget::Nowhere).distance(Role::Gap), 0.);
}

#[test]
fn profile_drives_ironing_overrides_and_patterns() {
    let mesh = stock(2., false);
    for pattern in ["triangles", "concentric"] {
        let mut profile=Profile::from_json(r#"{"ironing_type":"top","ironing_pattern":"concentric","ironing_speed":"10","filament_ironing_speed":["30"],"sparse_infill_density":"25%"}"#).unwrap();
        profile.put("sparse_infill_pattern", pattern);
        let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
        let (motion, inactive) = profile.apply(&mut s, &mut p, &mut w).unwrap();
        assert!(inactive.is_empty());
        assert_eq!(motion.surface.speed, 30.);
        let job = Job::prepare_profile(&mesh, s, p, w, motion).unwrap();
        assert!(job.distance(Role::Ironing) > 0. && job.distance(Role::Sparse) > 0.);
        assert!(
            job.simulation_gcode()
                .split(";TYPE:Ironing")
                .nth(1)
                .unwrap()
                .contains("F1800.")
        );
    }
}

#[test]
fn wall_widths_and_layer_overrides_do_not_leak_into_cached_sections() {
    let profile = Profile::from_json(include_str!("../examples/walls.json")).unwrap();
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, inactive) = profile.apply(&mut s, &mut p, &mut w).unwrap();
    assert!(inactive.is_empty());
    let job = Job::prepare_profile(&stock(2., false), s, p, w, motion).unwrap();
    for (i, layer) in job.layers().iter().enumerate() {
        let seams: Vec<_> = layer.moves.iter().filter(|m| m.seam).collect();
        let count = if i == 0 || i == 9 { 1 } else { 2 + i % 2 };
        assert_eq!(seams.len(), count);
        let outer = seams.last().unwrap();
        assert_eq!(outer.width, if i == 0 { 0.6 } else { 0.44 });
        if count > 1 {
            let inner = seams[count - 2];
            assert_eq!(inner.width, 0.5);
            assert!(
                (outer.from[1] - inner.from[1] - (0.47 - 0.1 * (1. - std::f64::consts::FRAC_PI_4)))
                    .abs()
                    < 1e-5
            );
        }
    }
}

#[test]
fn infill_first_preserves_open_ribs_and_irons_last() {
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let profile =
        Profile::from_json(r#"{"is_infill_first":true,"ironing_type":"topmost"}"#).unwrap();
    let (motion, _) = profile.apply(&mut s, &mut p, &mut w).unwrap();
    let job = Job::prepare_profile(&stock(2., false), s, p, w, motion).unwrap();
    for layer in job.layers() {
        assert!(
            layer
                .moves
                .iter()
                .find(|m| m.extrude)
                .unwrap()
                .role
                .is_solid()
        );
    }
    assert_eq!(
        job.layers().last().unwrap().moves.last().unwrap().role,
        Role::Ironing
    );
    assert!(configured(&rib(0.3, 0.3), w).distance(Role::OuterWall) > 0.);
}

#[test]
fn precise_and_regular_ribs_split_at_the_bead_threshold() {
    // Measured on 0.2 mm layers with a 0.4 mm nozzle in OrcaSlicer 2.5.4.
    for (precise, thickness, width, pair) in [
        (true, 0.40, 0.38292, false),
        (true, 0.50, 0.45708, false),
        (true, 0.68, 0.63708, false),
        (true, 0.70, 0.35, true),
        (false, 0.50, 0.5, false),
        (false, 0.65, 0.34646, true),
    ] {
        let job = configured(
            &rib(thickness, thickness),
            WallSettings {
                precise_outer_wall: precise,
                ..WallSettings::default()
            },
        );
        let moves = &job.layers()[0].moves;
        assert_eq!(moves.iter().any(|m| m.seam), pair);
        for m in moves.iter().filter(|m| m.extrude) {
            assert!(
                (m.width - width).abs() < 1e-5,
                "{thickness}: {} vs {width}",
                m.width
            );
        }
    }
}

#[test]
fn scarf_profile_splits_ramp_and_overlap_after_first_layer() {
    let profile = Profile::from_json(include_str!("../examples/scarf.json")).unwrap();
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, ignored) = profile.apply(&mut s, &mut p, &mut w).unwrap();
    assert!(ignored.is_empty(), "{ignored:?}");
    let job = Job::prepare_profile(&stock(2., false), s, p, w, motion).unwrap();
    for (i, layer) in job.layers().iter().enumerate() {
        let wall: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::OuterWall)
            .collect();
        let distance: f64 = wall
            .iter()
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum();
        assert_eq!(wall.iter().filter(|m| m.seam).count(), 1);
        assert!(
            (distance - if i == 0 { 30.36 } else { 36.24 }).abs() < 1e-5,
            "{distance}"
        );
    }
    let gcode = job.simulation_gcode();
    let second = gcode
        .split(";LAYER:1\n")
        .nth(1)
        .unwrap()
        .split(";TYPE:Internal")
        .next()
        .unwrap();
    assert!(second.contains("Z0.240000"));
    assert_eq!(
        second
            .lines()
            .filter(|l| l.contains(" E") && l.contains(" F600."))
            .count(),
        16
    );
}

#[test]
fn scarf_scope_conditions_and_open_walls() {
    use orca_rust_core::scarf::{Scarf, Scope};
    let frame = stock(2., true);
    let slice = |mesh: &Mesh, scarf: Scarf| {
        Job::prepare_configured(
            mesh,
            SETTINGS,
            Process {
                walls: 2,
                ..Process::default()
            },
            WallSettings {
                scarf,
                ..WallSettings::default()
            },
        )
        .unwrap()
    };
    let count = |scarf| {
        slice(&frame, scarf).layers()[1]
            .moves
            .iter()
            .filter(|m| m.seam && m.scarf.is_some())
            .count()
    };
    let mut scarf = Scarf {
        scope: Scope::External,
        length: 3.,
        ..Scarf::default()
    };
    assert_eq!(count(scarf), 1);
    scarf.scope = Scope::All;
    assert_eq!(count(scarf), 2);
    scarf.inner = true;
    assert_eq!(count(scarf), 4);
    assert!(
        slice(&rib(0.3, 0.3), scarf)
            .layers()
            .iter()
            .all(|l| l.moves.iter().all(|m| m.scarf.is_none()))
    );
    scarf.conditional = true;
    assert_eq!(count(scarf), 0);
    scarf.angle = 80;
    assert_eq!(count(scarf), 4);
    scarf.length = 0.;
    assert_eq!(count(scarf), 0);
    scarf.entire = true;
    assert_eq!(count(scarf), 4);
}

#[test]
fn small_perimeters_use_untrimmed_length_and_override_scarf_speed() {
    let mut profile = Profile::from_json(include_str!("../examples/scarf.json")).unwrap();
    profile.edit("small_perimeter_speed", r#"["70%"]"#).unwrap();
    for (threshold, expected) in [("4.83", false), ("4.84", true)] {
        profile.put("small_perimeter_threshold", threshold);
        let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
        let (motion, ignored) = profile.apply(&mut s, &mut p, &mut w).unwrap();
        assert!(ignored.is_empty());
        let job = Job::prepare_profile(&stock(2., false), s, p, w, motion).unwrap();
        assert!(
            job.layers()[1]
                .moves
                .iter()
                .filter(|m| m.role == Role::OuterWall)
                .all(|m| m.small_perimeter == expected)
        );
        assert_eq!(job.simulation_gcode().contains(" F840.000"), expected);
    }
}

#[test]
fn short_scarfs_and_invalid_parameters_do_not_drop_a_loop() {
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let mut profile = Profile::from_json(include_str!("../examples/scarf.json")).unwrap();
    profile.put("seam_slope_steps", "0");
    assert!(profile.apply(&mut s, &mut p, &mut w).is_err());
    assert_eq!(w, WallSettings::default());
    profile.put("seam_slope_steps", "65535");
    profile.put("seam_slope_min_length", "0.001");
    let (motion, _) = profile.apply(&mut s, &mut p, &mut w).unwrap();
    let job = Job::prepare_profile(&stock(2., false), s, p, w, motion.clone()).unwrap();
    assert!(
        job.layers()
            .iter()
            .all(|l| l.moves.iter().all(|m| m.scarf.is_none()))
    );
    w.seam_gap = 0.;
    let job = Job::prepare_profile(&stock(2., false), s, p, w, motion).unwrap();
    assert!(job.layers()[1].moves.iter().any(|m| m.scarf.is_some()));
    assert!((job.distance(Role::OuterWall) - 304.009).abs() < 0.00001);
}

#[test]
fn short_open_ribs_use_pitch_and_preserve_bottom_and_top_layers() {
    let base = stock(2., false);
    let mut faces = base.triangles().to_vec();
    // Two 0.30 mm ribs. At a length factor of one, the 0.10 mm
    // centerline disappears inside the part and the 0.18 mm one remains.
    for (dy, length) in [(0., 0.1), (2., 0.18)] {
        faces.extend(
            base.triangles()
                .iter()
                .map(|t| t.map(|[x, y, z]| [11. + x * (length + 0.3) / 8., dy + y * 0.3 / 8., z])),
        );
    }
    let mesh = support::from_faces(faces);
    for (factor, expected) in [(0., 2), (0.5, 2), (1., 1), (2., 0)] {
        let options = WallSettings {
            min_length_factor: factor,
            ..WallSettings::default()
        };
        let job = configured(&mesh, options);
        for (i, l) in job.layers().iter().enumerate() {
            let small = l
                .moves
                .iter()
                .filter(|m| m.extrude && m.from[0] > 20.)
                .count();
            assert_eq!(
                small,
                if i == 0 || i == 9 { 2 } else { expected },
                "layer {i} factor {factor}"
            );
        }
    }
}

#[test]
fn high_minimum_length_never_removes_closed_single_wall_frames() {
    let frame = stock_inner(2., Some(0.3));
    let regular = configured(&frame, WallSettings::default());
    let strict = configured(
        &frame,
        WallSettings {
            min_length_factor: 25.,
            ..WallSettings::default()
        },
    );
    assert_eq!(regular.simulation_gcode(), strict.simulation_gcode());
}

#[test]
fn inner_bore_follows_the_outer_fillet_and_keeps_the_flat_side_spacing() {
    let mesh = stock(2., true);
    let slice = |generator| {
        Job::prepare_configured(
            &mesh,
            SETTINGS,
            Process {
                walls: 2,
                density: 0,
                top: 0,
                bottom: 0,
                ..Process::default()
            },
            WallSettings {
                generator,
                ..WallSettings::default()
            },
        )
        .unwrap()
    };
    let job = slice(Generator::Arachne);
    let mut bore = 0.;
    for m in &job.layers()[1].moves {
        if m.role == Role::InnerWall && m.from.iter().all(|q| (11.0..17.).contains(q)) {
            let [x, y] = m.from.map(|v| (v - 14.).abs());
            assert!((x.max(y) - 2.57854).abs() < 0.0001 || (x.min(y) > 2. && x.max(y) < 2.57));
            let clearance = (x - 2.).max(0.).hypot((y - 2.).max(0.));
            assert!((0.55..0.61).contains(&clearance), "{x} {y}");
            bore += (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]);
        }
    }
    assert!((bore - 19.61).abs() < 0.1, "{bore}");
    assert!((slice(Generator::Classic).distance(Role::InnerWall) - 479.2).abs() < 0.01);
}

#[test]
fn the_last_pair_in_a_rectangular_frame_tapers_toward_the_corner() {
    use geo::{Intersects, Line, Rect};
    let mesh = stock(2., true);
    for (outer, inner, low, high) in [(0.4, 0.46, 0.46, 0.64292), (0.5, 0.5, 0.54292, 0.70712)] {
        let options = WallSettings {
            outer_width: Some(outer),
            inner_width: Some(inner),
            ..WallSettings::default()
        };
        let job = Job::prepare_configured(
            &mesh,
            SETTINGS,
            Process {
                walls: 2,
                density: 0,
                top: 0,
                bottom: 0,
                ..Process::default()
            },
            options,
        )
        .unwrap();
        let mut last: Option<f64> = None;
        let mut min = f64::INFINITY;
        let mut max = 0.0_f64;
        let opening = Rect::new((12., 12.), (16., 16.));
        for m in &job.layers()[1].moves {
            if m.role != Role::InnerWall {
                last = None;
                continue;
            }
            assert!(!opening.intersects(&Line::new(m.from, m.to)));
            if let Some(w) = last {
                assert!((m.width - w).abs() <= 0.050001);
            }
            last = Some(m.width);
            min = min.min(m.width);
            max = max.max(m.width);
        }
        assert!(
            (min - low).abs() < 0.0001 && (max - high).abs() < 0.0001,
            "{min}, {max}"
        );
    }
}

#[test]
fn requested_second_wall_waits_until_a_center_bead_fits() {
    for (span, outer, inner) in [
        (0.7, 0.35, None),
        (0.85, 0.425, None),
        (1.1, 0.55, None),
        (1.11, 0.4, Some(0.35292)),
        (1.35, 0.4, Some(0.59292)),
    ] {
        let job = Job::prepare_with(
            &rib(span, span),
            SETTINGS,
            Process {
                walls: 2,
                ..Default::default()
            },
        )
        .unwrap();
        for l in job.layers() {
            let mut center = false;
            for m in l.moves.iter().filter(|m| m.extrude) {
                let expected = match m.role {
                    Role::OuterWall => outer,
                    Role::InnerWall => {
                        center = true;
                        inner.unwrap()
                    }
                    _ => panic!("Unexpected {:?} at {span} mm", m.role),
                };
                assert!((m.width - expected).abs() < 1e-5, "span {span}: {m:?}");
            }
            assert_eq!(center, inner.is_some());
        }
    }
}

#[test]
fn pressure_inside_a_taper_is_optional_and_retains_all_extrusions() {
    let mesh = rib(0.20, 0.58);
    let slice = |within: &str| {
        let mut profile = Profile::from_json(include_str!("../examples/flow.json")).unwrap();
        profile.put("adaptive_pressure_advance_overhangs", within);
        let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
        let (m, _) = profile.apply(&mut s, &mut p, &mut w).unwrap();
        Job::prepare_profile(&mesh, s, p, w, m)
            .unwrap()
            .simulation_gcode()
    };
    let (a, b) = (slice("0"), slice("1"));
    assert_eq!(a.matches("M900 K").count(), 3);
    assert!(b.matches("M900 K").count() > 10);
    assert!(
        a.lines()
            .filter(|l| l.starts_with("G1 "))
            .eq(b.lines().filter(|l| l.starts_with("G1 ")))
    );
}

#[test]
fn tapered_walls_reserve_the_third_bead_until_it_fits() {
    let opts = WallSettings {
        seam_gap: 0.,
        ..WallSettings::default()
    };
    let mesh = rib(0.28, 1.30);
    let p = Process {
        walls: 2,
        ..Process::default()
    };
    let job = Job::prepare_configured(&mesh, SETTINGS, p, opts).unwrap();
    // In the intermediate two-line region both perimeters widen. The
    // middle line starts only after the pair has tapered back to nominal.
    for layer in job.layers() {
        for (x, roles) in [
            (12., vec![Role::OuterWall]),
            (20., vec![Role::OuterWall, Role::OuterWall]),
            (23., vec![Role::InnerWall, Role::OuterWall, Role::OuterWall]),
        ] {
            let crossings: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| m.extrude && m.from[0].min(m.to[0]) <= x && m.from[0].max(m.to[0]) > x)
                .collect();
            assert_eq!(crossings.iter().map(|m| m.role).collect::<Vec<_>>(), roles);
            if x == 20. {
                assert!(crossings.iter().all(|m| m.width > 0.46));
            }
        }
        let start = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::InnerWall)
            .flat_map(|m| [m.from[0], m.to[0]])
            .fold(f64::INFINITY, f64::min);
        assert!((start - 22.46).abs() < 0.03, "{start}");
    }
}

#[test]
fn inner_pair_splits_on_axis_for_skewed_and_rotated_ribs() {
    let source = rib(0.28, 1.60);
    for angle in [0_f64, 0.27, 1.57, 2.4, 4.35] {
        let (s, c) = angle.sin_cos();
        let mesh = support::from_faces(
            source
                .triangles()
                .iter()
                .map(|t| {
                    t.map(|[x, y, z]| {
                        let y = y - 4. + 0.04 * x;
                        [20. + x * c - y * s, 20. + x * s + y * c, z]
                    })
                })
                .collect(),
        );
        let job = Job::prepare_configured(
            &mesh,
            SETTINGS,
            Process {
                walls: 2,
                ..Process::default()
            },
            WallSettings {
                seam_gap: 0.,
                ..WallSettings::default()
            },
        )
        .unwrap();
        let along = |[x, y]: [f64; 2]| (x - 30.) * c + (y - 30.) * s;
        for layer in job.layers() {
            let count = |cut| {
                layer
                    .moves
                    .iter()
                    .filter(|m| {
                        let (a, b) = (along(m.from), along(m.to));
                        m.extrude && a.min(b) <= cut && a.max(b) > cut
                    })
                    .count()
            };
            assert_eq!([count(2.), count(7.), count(11.), count(14.)], [1, 2, 3, 4]);
            for m in layer.moves.iter().filter(|m| m.extrude) {
                assert!(matches!(m.role, Role::InnerWall | Role::OuterWall));
                assert!((0.3..0.7).contains(&m.width));
                assert_ne!(m.from, m.to);
            }
        }
    }
}

#[test]
fn tapered_island_and_neighbor_keep_independent_fill_and_walls() {
    let taper = rib(0.28, 1.30);
    let block = stock(2., false);
    let mut faces = taper.triangles().to_vec();
    faces.extend(
        block
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x + 20., y, z])),
    );
    let assembly = support::from_faces(faces);
    let slice = |m| {
        Job::prepare_configured(
            m,
            SETTINGS,
            Process {
                walls: 2,
                ..Process::default()
            },
            WallSettings {
                seam_gap: 0.,
                ..WallSettings::default()
            },
        )
        .unwrap()
    };
    let (a, b, both) = (slice(&block), slice(&taper), slice(&assembly));
    for role in [
        Role::OuterWall,
        Role::InnerWall,
        Role::Gap,
        Role::Solid,
        Role::Top,
        Role::Bottom,
    ] {
        assert!(
            (a.distance(role) + b.distance(role) - both.distance(role)).abs() < 0.0001,
            "{role:?}"
        );
    }
    assert!(
        both.layers()
            .iter()
            .flat_map(|l| &l.moves)
            .all(|m| !m.extrude || m.from[0].max(m.to[0]) < 26. || m.from[0].min(m.to[0]) > 29.)
    );
}

#[test]
fn transition_length_changes_advance_and_exit_distances() {
    let mesh = rib(0.28, 1.30);
    let positions = |pct| {
        let job = Job::prepare_configured(
            &mesh,
            SETTINGS,
            Process {
                walls: 2,
                ..Process::default()
            },
            WallSettings {
                wall_transition_length: pct,
                seam_gap: 0.,
                ..WallSettings::default()
            },
        )
        .unwrap();
        let moves = &job.layers()[1].moves;
        let x = |role| {
            moves
                .iter()
                .filter(|m| m.role == role)
                .flat_map(|m| [m.from[0], m.to[0]])
                .fold(f64::INFINITY, f64::min)
        };
        (x(Role::InnerWall), x(Role::OuterWall))
    };
    let (short, tip) = positions(50.);
    let (long, other) = positions(200.);
    assert!((long - short - 0.85 * 0.6).abs() < 0.00001);
    assert!((tip - other).abs() < 0.00001);
}

#[test]
fn aligned_rectangle_ties_depend_on_generator_and_bed_axes() {
    for (generator, rotation, expected) in [
        (Generator::Classic, 30., -15_f64),
        (Generator::Arachne, 30., 75.),
        (Generator::Classic, -40., 5.),
        (Generator::Arachne, -40., 5.),
    ] {
        let mesh = stock(2., false)
            .oriented(orca_rust_core::mesh::Pose {
                instance_z: rotation,
                ..Default::default()
            })
            .unwrap()
            .unwrap();
        let job = configured(
            &mesh,
            WallSettings {
                generator,
                ..Default::default()
            },
        );
        for layer in job.layers() {
            let [x, y] = layer.moves.iter().find(|m| m.seam).unwrap().from;
            let angle = (y - 14.).atan2(x - 14.).to_degrees();
            assert!(
                (angle - expected).abs() < 0.001,
                "{generator:?} {rotation} {angle}"
            );
        }
    }
}

#[test]
fn single_wall_transition_reserves_a_tapered_solid_bead() {
    let source = rib(0.28, 1.30);
    let p = Process {
        top: 0,
        bottom: 0,
        ..Process::default()
    };
    for angle in [30_f64, -40., 90., -127.5] {
        let (s, c) = angle.to_radians().sin_cos();
        let mesh = source
            .oriented(orca_rust_core::mesh::Pose {
                instance_z: angle,
                ..Default::default()
            })
            .unwrap()
            .unwrap();
        let job = Job::prepare_with(&mesh, SETTINGS, p).unwrap();
        for l in job.layers() {
            let mut rows: Vec<_> = l.moves.iter().filter(|m| m.role == Role::Solid).collect();
            assert_eq!(rows.len(), 2, "{angle} {rows:?}");
            rows.sort_by(|a, b| a.width.total_cmp(&b.width));
            let expected = if c.abs() < 1e-6 && s > 0. || c < -1e-6 {
                [0.5007, 0.5215]
            } else {
                [0.4798, 0.5007]
            };
            for (m, w) in rows.iter().zip(expected) {
                assert!((m.width - w).abs() < 0.001, "{angle} {m:?}");
                for [x, y] in [m.from, m.to] {
                    let (u, v) = (x - 17.5, y - 14.);
                    assert!((u * s - v * c).abs() < 1e-5);
                    assert!((5.64..6.88).contains(&(u * c + v * s)));
                }
            }
        }
        let empty = Job::prepare_with(&mesh, SETTINGS, Process { density: 0, ..p }).unwrap();
        assert_eq!(empty.distance(Role::Solid), 0.);
        assert!((job.distance(Role::OuterWall) - empty.distance(Role::OuterWall)).abs() < 0.0001);
    }
}

#[test]
fn thin_frame_corner_ramp_uses_the_corrected_medial_diameter() {
    let frame = stock_inner(2., Some(0.5));
    let correction = SETTINGS.height * (1. - std::f64::consts::FRAC_PI_4);
    for precise in [false, true] {
        let inset = if precise {
            correction
        } else {
            0.5 * correction
        };
        let depth = 0.5 - 2. * inset;
        let flat = depth + correction;
        let radius = depth * (2. - std::f64::consts::SQRT_2);
        let peak = 2. * radius + correction;
        let job = configured(
            &frame,
            WallSettings {
                precise_outer_wall: precise,
                seam_gap: 0.,
                ..Default::default()
            },
        );
        for layer in job.layers() {
            let beads: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(beads.len(), 20);
            assert_eq!(beads[0].from, beads.last().unwrap().to);
            for (width, n) in [(flat, 4), (flat.midpoint(peak), 8), (peak, 8)] {
                assert_eq!(
                    beads
                        .iter()
                        .filter(|m| (m.width - width).abs() < 1e-5)
                        .count(),
                    n
                );
            }
            assert!(beads.iter().any(|m| {
                m.to.iter()
                    .all(|&x| (x - 10. - radius - inset).abs() < 1e-5)
            }));
        }
    }
}

#[test]
fn narrow_frame_keeps_a_continuous_wall_through_rotation_and_reversal() {
    use orca_rust_core::mesh::Pose;
    for (angle, ccw, expected) in [
        (0., true, 31.1379),
        (15., false, 31.0782),
        (45., false, 31.0981),
        (67.5, false, 31.0981),
    ] {
        let mesh = stock_inner(2., Some(0.2));
        let placed = mesh
            .oriented(Pose {
                instance_z: angle,
                ..Default::default()
            })
            .unwrap();
        for clockwise in [false, true] {
            let job = configured(
                placed.as_ref().unwrap_or(&mesh),
                WallSettings {
                    clockwise,
                    seam_gap: 0.,
                    ..Default::default()
                },
            );
            for layer in job.layers() {
                let mut area = 0.;
                let mut distance = 0.;
                let mut last = None;
                for m in layer.moves.iter().filter(|m| m.extrude) {
                    assert_eq!(m.role, Role::OuterWall);
                    assert!(last.is_none_or(|p| m.from == p));
                    last = Some(m.to);
                    area += m.from[0] * m.to[1] - m.from[1] * m.to[0];
                    distance += (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]);
                }
                assert_eq!(area > 0., ccw ^ clockwise);
                assert!((distance - expected).abs() < 0.003, "{angle} {distance}");
            }
        }
    }
}

#[test]
fn frame_parabola_respects_resolution_and_deviation() {
    let mesh = stock_inner(2., Some(0.3));
    for (resolution, deviation, count) in [(0.5, 0.025, 8), (0.5, 0.005, 12), (0.005, 0.025, 16)] {
        let job = configured(
            &mesh,
            WallSettings {
                wall_maximum_resolution: resolution,
                wall_maximum_deviation: deviation,
                seam_gap: 0.,
                ..Default::default()
            },
        );
        assert_eq!(
            job.layers()[0].moves.iter().filter(|m| m.extrude).count(),
            count
        );
    }
}
