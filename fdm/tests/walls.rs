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
fn thin_taper_starts_at_the_compensated_feature_threshold() {
    // Measured on 15 mm ribs in OrcaSlicer 2.5.4. The thin end may
    // disappear entirely on the inset outline before the first split.
    for (a, b, offset) in [
        (0.10, 0.25, 8.5875),
        (0.10, 0.58, 2.6863),
        (0.15, 0.40, 2.1536),
        (0.05, 0.90, 2.4013),
        (0.05, 1.30, 1.6349),
    ] {
        let job = configured(&rib(a, b), WallSettings::default());
        for layer in job.layers() {
            let outer = layer.moves.iter().filter(|m| m.role == Role::OuterWall);
            let start = outer
                .clone()
                .flat_map(|m| [m.from[0], m.to[0]])
                .fold(f64::INFINITY, f64::min);
            assert!(
                (start - SETTINGS.position[0] - offset).abs() < 0.005,
                "{a} {b} {start}"
            );
            if b <= 0.58 {
                assert!(
                    outer
                        .clone()
                        .all(|m| !m.seam && (m.from[1] - 14.).abs() < 1e-5)
                );
                assert!(
                    layer
                        .moves
                        .iter()
                        .filter(|m| m.extrude)
                        .all(|m| m.role == Role::OuterWall)
                );
            }
        }
    }
}

#[test]
fn thin_taper_filter_keeps_neighboring_islands_and_respects_wall_spacing() {
    // At 0.18 mm the wide end is below the 0.10 mm feature minimum
    // after the precise outer pair has reserved both margins.
    let tip = rib(0.12, 0.18);
    let opts = WallSettings::default();
    assert!(Job::prepare_configured(&tip, SETTINGS, Process::default(), opts).is_err());
    let regular = configured(
        &tip,
        WallSettings {
            precise_outer_wall: false,
            ..opts
        },
    );
    assert!(regular.distance(Role::OuterWall) > 50.);
    let finer = configured(
        &tip,
        WallSettings {
            min_feature_size: 10.,
            ..opts
        },
    );
    assert!(finer.distance(Role::OuterWall) > regular.distance(Role::OuterWall));

    let mut faces = tip.triangles().to_vec();
    let block = stock(2., false);
    faces.extend(
        block
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x + 20., y, z])),
    );
    let assembly = configured(&support::from_faces(faces), opts);
    let control = configured(&block, opts);
    assert!((assembly.distance(Role::OuterWall) - control.distance(Role::OuterWall)).abs() < 1e-4);
    assert!(
        assembly
            .layers()
            .iter()
            .flat_map(|l| &l.moves)
            .filter(|m| m.extrude)
            .all(|m| m.from[0] >= 30. && m.to[0] >= 30.)
    );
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

fn classic_taper(a: f64, b: f64, walls: u8, filter: f64) -> Job {
    Job::prepare_configured(
        &rib(a, b),
        SETTINGS,
        Process {
            walls,
            ..Process::default()
        },
        WallSettings {
            sequence: Sequence::InnerOuter,
            filter_out_gap_fill: filter,
            ..WallSettings::classic()
        },
    )
    .unwrap()
}

fn classic_pocket(a: f64, b: f64, detect: bool) -> Job {
    let profile = Profile::from_json(&format!(
        r#"{{
        "wall_generator":"classic", "wall_loops":1, "detect_thin_wall":0,
        "seam_gap":"0%", "resolution":0.001, "initial_layer_line_width":0.4,
        "sparse_infill_pattern":"rectilinear", "sparse_infill_density":"20%",
        "minimum_sparse_infill_area":0, "infill_direction":0, "solid_infill_direction":0,
        "detect_narrow_internal_solid_infill":{}
    }}"#,
        u8::from(detect)
    ))
    .unwrap();
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, inactive) = profile.apply(&mut s, &mut p, &mut w).unwrap();
    assert!(inactive.is_empty());
    Job::prepare_profile(&rib(a, b), s, p, w, motion).unwrap()
}

#[test]
fn classic_pocket_uses_a_variable_width_ring_and_centerline() {
    for (a, b, dir) in [(0.85, 2., 1.), (2., 0.85, -1.)] {
        let job = classic_pocket(a, b, true);
        for layer in &job.layers()[1..3] {
            let solid: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| m.role == Role::Solid)
                .collect();
            let axis: Vec<_> = solid
                .iter()
                .filter(|m| (m.from[1] - 14.).abs() < 1e-5 && (m.to[1] - 14.).abs() < 1e-5)
                .collect();
            assert_eq!(axis.len(), 3);
            let mut widths: Vec<_> = axis.iter().map(|m| m.width).collect();
            widths.sort_by(f64::total_cmp);
            // Width grouping in Orca follows the direction of extrusion.
            let expected = if dir > 0. {
                [0.39315, 0.43449, 0.45515]
            } else {
                [0.41382, 0.43448, 0.47582]
            };
            for (w, reference) in widths.iter().zip(expected) {
                assert!((w - reference).abs() < 0.001, "{a} {b} {widths:?}");
            }
            // The chosen entry point can split the cap into two moves.
            let cap: f64 = solid
                .iter()
                .filter(|m| {
                    ((m.from[0] - 17.5) * dir - 6.9429).abs() < 0.001
                        && (m.from[0] - m.to[0]).abs() < 1e-6
                        && (m.width - 0.40067).abs() < 0.001
                })
                .map(|m| (m.from[1] - m.to[1]).abs())
                .sum();
            assert!((cap - 0.8424).abs() < 0.001, "{a} {b} {cap}");
            assert!(solid.iter().any(|m| (m.width - 0.52821).abs() < 0.001));
        }
    }
}

#[test]
fn disabling_narrow_detection_keeps_the_raster_and_gap() {
    let plain = classic_pocket(0.85, 2., false);
    let fitted = classic_pocket(0.85, 2., true);
    assert!(plain.distance(Role::Gap) > 0.);
    assert!((plain.distance(Role::Gap) - fitted.distance(Role::Gap)).abs() < 1e-6);
    let mut rows = plain.layers()[1]
        .moves
        .iter()
        .filter(|m| m.role == Role::Solid);
    let width = rows.next().unwrap().width;
    assert!(rows.all(|m| (m.width - width).abs() < 1e-6));
}

#[test]
fn classic_pocket_keeps_long_rows_beside_the_tapered_solid() {
    for (a, b, ys, w) in [
        (0.95, 2.5, &[-0.3419, 0.0151, 0.3722][..], 0.4),
        (0.95, 2.8, &[-0.5524, -0.1954, 0.1617, 0.5188], 0.4),
        (1.6, 2.4, &[-0.5397, -0.1380, 0.2637, 0.6654], 0.44464),
        (1.34, 2.44, &[-0.5231, -0.1214, 0.2804, 0.6821], 0.44464),
        (0.82, 2.56, &[-0.3742, 0., 0.3743], 0.41717),
        (1.46, 2.39, &[-0.3899, -0.0329, 0.3242], 0.4),
    ] {
        let job = classic_pocket(a, b, true);
        let solid = job.layers()[2]
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid);
        let rows: Vec<_> = solid
            .clone()
            .filter(|m| (m.from[1] - m.to[1]).abs() < 1e-6 && (m.from[0] - m.to[0]).abs() > 4.)
            .collect();
        assert_eq!(rows.len(), ys.len());
        for (m, y) in rows.iter().zip(ys) {
            assert!((m.from[1] - 14. - y).abs() < 0.001, "{:?}", m.from);
            assert!((m.width - w).abs() < 0.001);
        }
        assert!(solid.clone().any(|m| m.width > 0.5));
        assert!(solid.clone().any(|m| (0.38..0.43).contains(&m.width)
            && m.to[0].max(m.from[0]) > 20.
            && (m.to[0] - m.from[0]).abs() > 0.5
            && (m.to[1] - m.from[1]).abs() > 0.005));
    }
}

#[test]
fn classic_gap_reaches_both_caps_before_filtering_and_subdivision() {
    let job = classic_taper(0.95, 1.1, 1, 14.19);
    for layer in job.layers() {
        let mut gaps: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::Gap)
            .map(|m| (m.from[0].min(m.to[0]), m.from[0].max(m.to[0]), m.width))
            .collect();
        gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(gaps.len(), 3);
        for (i, ((a, b, w), expected)) in gaps.iter().zip([0.24427, 0.26756, 0.31414]).enumerate() {
            assert!((a - (10.4 + i as f64 * 14.2 / 3.)).abs() < 0.001);
            assert!((b - a - 14.2 / 3.).abs() < 0.001);
            assert!((w - expected).abs() < 1e-4);
        }
    }
    assert_eq!(classic_taper(0.95, 1.1, 1, 14.21).distance(Role::Gap), 0.);
}

#[test]
fn classic_gap_clips_a_sharp_tip_on_either_side() {
    for (a, b, dir) in [(0.75, 1.1, 1.), (1.1, 0.75, -1.)] {
        let job = classic_taper(a, b, 1, 0.);
        for layer in job.layers() {
            let gaps: Vec<_> = layer.moves.iter().filter(|m| m.role == Role::Gap).collect();
            assert_eq!(gaps.len(), 5);
            let start = gaps
                .iter()
                .flat_map(|m| [m.from, m.to])
                .map(|p| (p[0] - 17.5) * dir)
                .fold(f64::INFINITY, f64::min);
            assert!((start + 3.3417).abs() < 0.001, "{start}");
            assert!(gaps.iter().all(|m| m.width > 0.1 && m.width < 0.34));
        }
    }
}

#[test]
fn classic_gap_stops_before_the_inner_wall_or_fill() {
    for count in [1, 2] {
        let job = classic_taper(0.9, 1.46, count, 0.);
        let first = &job.layers()[0].moves;
        let left = |role| {
            first
                .iter()
                .filter(|m| m.role == role)
                .map(|m| m.from[0].min(m.to[0]) - 17.5)
                .fold(f64::INFINITY, f64::min)
        };
        let end = first
            .iter()
            .filter(|m| m.role == Role::Gap)
            .map(|m| m.from[0].max(m.to[0]) - 17.5)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!((end - 5.9739).abs() < 0.001, "{end}");
        if count == 2 {
            assert!((left(Role::InnerWall) - end - 0.2).abs() < 0.001);
            assert_eq!(job.distance(Role::Bottom), 0.);
        } else {
            assert!(left(Role::Bottom).is_finite() && left(Role::Bottom) > end);
            assert_eq!(job.distance(Role::InnerWall), 0.);
        }
    }
}

#[test]
fn each_nested_classic_gap_has_its_own_length_filter() {
    for (filter, expected) in [(0., 3), (3., 2), (3.5, 1), (4.1, 0)] {
        let job = classic_taper(0.95, 2.8, 3, filter);
        for layer in job.layers() {
            let mut last = None;
            let mut starts = 0;
            for m in layer.moves.iter().filter(|m| m.role == Role::Gap) {
                if Some(m.from) != last {
                    starts += 1;
                }
                last = Some(m.to);
            }
            assert_eq!(starts, expected, "filter {filter}");
        }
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
    let mut transition = false;
    for m in &job.layers()[1].moves {
        if m.role == Role::InnerWall && m.from.iter().all(|q| (11.0..17.).contains(q)) {
            let [x, y] = m.from.map(|v| (v - 14.).abs());
            let marked = (x - 2.5705).abs() < 0.0001 && (y - 2.1355).abs() < 0.0001;
            transition |= marked;
            assert!(
                marked || (x.max(y) - 2.57854).abs() < 0.0001 || (x.min(y) > 2. && x.max(y) < 2.57)
            );
            let clearance = (x - 2.).max(0.).hypot((y - 2.).max(0.));
            assert!((0.55..0.61).contains(&clearance), "{x} {y}");
            bore += (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]);
        }
    }
    assert!(transition);
    assert!((bore - 19.61).abs() < 0.01, "{bore}");
    assert!((slice(Generator::Classic).distance(Role::InnerWall) - 479.2).abs() < 0.01);
}

#[test]
fn the_last_pair_in_a_rectangular_frame_tapers_toward_the_corner() {
    use geo::{Intersects, Line, Rect};
    let mesh = stock(2., true);
    for (outer, inner, low, high) in [(0.4, 0.46, 0.46, 0.650171), (0.5, 0.5, 0.54292, 0.70712)] {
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

fn wide_rib(end: f64, walls: u8, distribution: i32) -> Job {
    Job::prepare_configured(
        &rib(0.28, end),
        SETTINGS,
        Process {
            walls,
            ..Process::default()
        },
        WallSettings {
            seam_gap: 0.,
            wall_distribution_count: distribution,
            ..WallSettings::default()
        },
    )
    .unwrap()
}

#[test]
fn tapered_walls_add_each_bead_once_until_the_third_pair() {
    let job = wide_rib(2.4, 3, 1);
    for layer in job.layers() {
        let mut counts = Vec::new();
        for i in 10..=140 {
            let x = 10. + i as f64 / 10.;
            let mut count = 0;
            for m in layer.moves.iter().filter(|m| m.extrude) {
                assert!(matches!(m.role, Role::InnerWall | Role::OuterWall));
                assert!((0.3..0.7).contains(&m.width));
                let (a, b) = (m.from[0], m.to[0]);
                if a.min(b) <= x && x < a.max(b) {
                    count += 1;
                }
            }
            counts.push(count);
        }
        counts.dedup();
        assert_eq!(counts, [1, 2, 3, 4, 5, 6]);
    }
}

#[test]
fn distribution_shares_width_between_inner_walls_only() {
    let widths = |distribution| {
        let job = wide_rib(2.4, 3, distribution);
        let mut cuts: Vec<_> = job.layers()[1]
            .moves
            .iter()
            .filter(|m| {
                let (a, b) = (m.from[0], m.to[0]);
                m.extrude && a.min(b) <= 22. && a.max(b) > 22.
            })
            .map(|m| (m.from[1], m.width))
            .collect();
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        cuts.into_iter().map(|(_, w)| w).collect::<Vec<_>>()
    };
    let (one, three) = (widths(1), widths(3));
    assert_eq!(one.len(), 5);
    assert_eq!(three.len(), 5);
    for i in [0, 4] {
        assert!((one[i] - three[i]).abs() < 1e-6);
    }
    for i in [1, 3] {
        assert!((one[i] - 0.4).abs() < 1e-6);
        assert!(three[i] > one[i] + 0.01, "{one:?} {three:?}");
    }
    assert!(three[2] < one[2]);
}

#[test]
fn tapered_solid_splits_into_two_beads_inside_the_wall_limit() {
    let job = wide_rib(2.5, 2, 1);
    let mut found = false;
    for layer in job.layers() {
        let solid: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid)
            .collect();
        if solid.is_empty() {
            continue;
        }
        found = true;
        let mut counts: Vec<_> = (0..150)
            .map(|i| {
                let x = 10. + i as f64 / 10.;
                solid
                    .iter()
                    .filter(|m| {
                        let (a, b) = (m.from[0], m.to[0]);
                        a.min(b) <= x && x < a.max(b)
                    })
                    .count()
            })
            .collect();
        counts.dedup();
        assert_eq!(counts, [0, 1, 2, 0]);
        for m in solid {
            assert_ne!(m.from, m.to);
            assert!((0.3..0.7).contains(&m.width));
        }
    }
    assert!(found);
}

#[test]
fn steep_rib_uses_insets_and_keeps_the_isolated_odd_bead() {
    let job = wide_rib(3.7, 5, 1);
    for layer in job.layers() {
        let walls: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
        assert!(
            walls
                .iter()
                .all(|m| matches!(m.role, Role::InnerWall | Role::OuterWall))
        );
        // A triangular outer contour, followed by three inner triangles.
        let long = walls
            .iter()
            .filter(|m| (m.from[0] - m.to[0]).abs() > 1.)
            .collect::<Vec<_>>();
        assert_eq!(long.len(), 8);
        assert!(long.iter().all(|m| (m.width - 0.4).abs() < 1e-6));
        let dot = walls
            .iter()
            .filter(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) < 0.1)
            .collect::<Vec<_>>();
        assert!((3..=5).contains(&dot.len()));
        assert!(dot.iter().all(|m| m.role == Role::InnerWall
            && m.from[0] > 23.
            && (m.from[1] - 14.).abs() < 0.1));
    }
}

#[test]
fn steep_rib_with_one_less_wall_deposits_the_center_as_solid() {
    let job = wide_rib(3.7, 4, 1);
    let solid: Vec<_> = job.layers()[1]
        .moves
        .iter()
        .filter(|m| m.role == Role::Solid)
        .collect();
    assert!((3..=5).contains(&solid.len()));
    assert!(
        solid
            .iter()
            .all(|m| m.from[0] > 23. && (m.from[1] - 14.).abs() < 0.1)
    );
    assert!(
        job.layers()
            .iter()
            .flat_map(|l| &l.moves)
            .all(|m| m.role != Role::Gap)
    );
}

fn twenty_mm_rib(a: f64, b: f64) -> Mesh {
    let source = rib(a, b);
    support::from_faces(
        source
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x * 4. / 3., y, z]))
            .collect(),
    )
}

#[test]
fn zero_transition_simplifies_short_contacts_in_traversal_order() {
    // At 18 mm from the narrow end, only one of the two branches
    // loses its short contact, changing the width of the crossing.
    for (a, b, walls, distribution, default_widths) in [
        (0.75, 4., 5, 1, [0.46261, 0.50944]),
        (0.28, 3.15, 4, 4, [0.43571, 0.39922]),
    ] {
        // A tighter deviation or a shorter resolution limit keeps
        // both contacts. The other flank must not change in either case.
        for (deviation, resolution, simplified) in
            [(0.025, 0.5, true), (0.020, 0.5, false), (0.025, 0.3, false)]
        {
            let job = Job::prepare_configured(
                &twenty_mm_rib(a, b),
                SETTINGS,
                Process {
                    walls,
                    ..Process::default()
                },
                WallSettings {
                    wall_transition_length: 0.,
                    wall_distribution_count: distribution,
                    wall_maximum_resolution: resolution,
                    wall_maximum_deviation: deviation,
                    seam_gap: 0.,
                    ..WallSettings::default()
                },
            )
            .unwrap();
            for layer in job.layers() {
                let cuts: Vec<_> = layer
                    .moves
                    .iter()
                    .filter(|m| {
                        m.extrude
                            && m.role == Role::InnerWall
                            && m.from[0].min(m.to[0]) <= 28.
                            && m.from[0].max(m.to[0]) > 28.
                    })
                    .map(|m| m.width)
                    .collect();
                assert_eq!(cuts.len(), 2 * usize::from(walls - 1));
                for (w, n) in
                    default_widths
                        .into_iter()
                        .zip(if simplified { [1, 1] } else { [2, 0] })
                {
                    assert_eq!(
                        cuts.iter().filter(|&&v| (v - w).abs() < 0.001).count(),
                        n,
                        "{deviation} {resolution} {w}: {cuts:?}"
                    );
                }
            }
        }
    }
}

fn tapered_profile(a: f64, b: f64, walls: u8, distribution: i32, deviation: f64) -> Job {
    let mesh = twenty_mm_rib(a, b);
    let profile=Profile::from_json(r#"{"wall_generator":"arachne","seam_gap":"0%","initial_layer_line_width":0.4,"sparse_infill_pattern":"rectilinear","sparse_infill_density":"20%","minimum_sparse_infill_area":0,"infill_direction":0,"solid_infill_direction":0,"bottom_surface_pattern":"monotonic","resolution":0.001}"#).unwrap();
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, inactive) = profile.apply(&mut s, &mut p, &mut w).unwrap();
    assert!(inactive.is_empty());
    p.walls = walls;
    w.wall_distribution_count = distribution;
    w.wall_maximum_deviation = deviation;
    Job::prepare_profile(&mesh, s, p, w, motion).unwrap()
}

#[test]
fn short_wall_junctions_are_simplified_before_subdivision() {
    // At 8 mm from the midpoint, the default simplification removes
    // the contact between the transition and the short final segment.
    for (deviation, expected) in [(0.025, 0.46983), (0.005, 0.4296)] {
        let job = tapered_profile(0.28, 3.15, 4, 3, deviation);
        for layer in job.layers() {
            let cuts: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| {
                    let (a, b) = (m.from[0], m.to[0]);
                    m.role == Role::InnerWall && a.min(b) <= 28. && a.max(b) > 28.
                })
                .map(|m| m.width)
                .collect();
            assert_eq!(cuts.len(), 6);
            let max = cuts.into_iter().fold(0., f64::max);
            assert!((max - expected).abs() < 0.001, "{deviation} {max}");
        }
    }
}

#[test]
fn relaxed_geometry_tolerance_preserves_flow_steps() {
    let job = tapered_profile(0.28, 3.15, 4, 3, 0.05);
    for layer in job.layers() {
        let mut cuts: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| {
                let (a, b) = (m.from[0], m.to[0]);
                m.role == Role::InnerWall && a.min(b) <= 23. && a.max(b) > 23.
            })
            .map(|m| m.width)
            .collect();
        cuts.sort_by(f64::total_cmp);
        assert_eq!(cuts.len(), 4);
        for (width, expected) in cuts.iter().zip([0.42958, 0.42958, 0.45445, 0.45445]) {
            assert!((width - expected).abs() < 0.001, "{cuts:?}");
        }
    }
}

#[test]
fn center_bead_survives_small_changes_to_distributed_ribs() {
    for distribution in [4, 5] {
        for end in [3.149, 3.15, 3.151] {
            let job = tapered_profile(0.28, end, 4, distribution, 0.025);
            for layer in job.layers() {
                let mut cuts: Vec<_> = layer
                    .moves
                    .iter()
                    .filter_map(|m| {
                        let (a, b) = (m.from[0], m.to[0]);
                        if !m.extrude || a.min(b) > 27. || a.max(b) <= 27. {
                            return None;
                        }
                        let y = m.from[1] + (27. - a) * (m.to[1] - m.from[1]) / (b - a);
                        Some((y, m.width))
                    })
                    .collect();
                cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
                assert_eq!(cuts.len(), 7);
                assert!((cuts[3].0 - 14.).abs() < 1e-4);
                for pair in cuts.windows(2) {
                    let [(a, w), (b, v)] = [pair[0], pair[1]];
                    assert!(b - a <= 0.5 * (w + v), "gap in {cuts:?}");
                }
            }
        }
    }
}

#[test]
fn bottom_rows_turn_at_the_wide_end_of_a_triangular_pocket() {
    for (a, b, dir) in [(0.28, 4., 1.), (4., 0.28, -1.)] {
        let job = tapered_profile(a, b, 4, 1, 0.025);
        let strokes: Vec<_> = job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.role == Role::Bottom)
            .collect();
        assert_eq!(strokes.len(), 3);
        assert_eq!(strokes[0].to, strokes[1].from);
        assert_eq!(strokes[1].to, strokes[2].from);
        assert!(((strokes[1].from[0] - 20.) * dir - 8.4395).abs() < 0.002);
        assert!(((strokes[1].to[1] - strokes[1].from[1]).abs() - 0.4285).abs() < 0.002);
        let left = (strokes[0].from[0] - 20.) * dir;
        let right = (strokes[2].to[0] - 20.) * dir;
        assert!((left.max(right) - 6.5066).abs() < 0.003, "{left} {right}");
        assert!((left.min(right) - 5.3609).abs() < 0.003, "{left} {right}");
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

fn rotated_rib(width: f64, end: f64, angle: f64) -> Mesh {
    rotated_rib_span(width, end, angle, 20.)
}

fn rotated_rib_span(width: f64, end: f64, angle: f64, span: f64) -> Mesh {
    let half = span * 0.5;
    let (sin, cos) = angle.to_radians().sin_cos();
    support::from_faces(support::loft(
        [0., 2.]
            .map(|z| {
                let at = |x: f64, y: f64| [30. + x * cos - y * sin, 30. + x * sin + y * cos, z];
                vec![
                    at(-half, -width / 2.),
                    at(half, -end / 2.),
                    at(half, end / 2.),
                    at(-half, width / 2.),
                ]
            })
            .into(),
        [30., 30.],
    ))
}

#[test]
fn compensated_rib_starts_the_inner_pair_after_the_inset_cap() {
    // Measured on the first layer of the A1 Standard profiles
    // with 0.075 mm elephant foot compensation and a 400% transition.
    for (nozzle, start) in [(0.6, -2.833), (0.8, -4.143)] {
        for angle in [0_f64, 37., 90., 180., -63.] {
            let mut motion = orca_rust_core::profile::Motion::default();
            motion.dimensions.foot = 0.075;
            let job = Job::prepare_profile(
                &rotated_rib_span(2. * nozzle, 6.75 * nozzle, angle, 30. * nozzle),
                Settings {
                    width: nozzle + 0.02,
                    height: nozzle * 0.5,
                    ..SETTINGS
                },
                Process {
                    walls: 2,
                    ..Process::default()
                },
                WallSettings {
                    nozzle,
                    wall_transition_length: 400.,
                    ..WallSettings::default()
                },
                motion,
            )
            .unwrap();
            let (s, c) = angle.to_radians().sin_cos();
            let first = job.layers()[0]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::InnerWall)
                .flat_map(|m| [m.from, m.to])
                .map(|[x, y]| (x - 40.) * c + (y - 40.) * s)
                .fold(f64::INFINITY, f64::min);
            assert!(
                (first - start).abs() < WallSettings::default().wall_maximum_deviation,
                "{nozzle} {angle} {first}"
            );
        }
    }
}

#[test]
fn compensated_rib_keeps_one_inner_line_on_the_first_layer() {
    // Measured on the first layer of the A1 Standard profiles
    // with 0.075 mm elephant foot compensation and a 500% transition.
    for (nozzle, start, end, tip) in [(0.6, 4.110, 5.644, -6.374), (0.8, 5.137, 7.526, -8.660)] {
        for angle in [0_f64, 37., 90., 180., -63.] {
            let mut motion = orca_rust_core::profile::Motion::default();
            motion.dimensions.foot = 0.075;
            let job = Job::prepare_profile(
                &rotated_rib_span(0.7 * nozzle, 4.55 * nozzle, angle, 23. * nozzle),
                Settings {
                    width: nozzle + 0.02,
                    height: nozzle * 0.5,
                    ..SETTINGS
                },
                Process {
                    walls: 2,
                    ..Process::default()
                },
                WallSettings {
                    nozzle,
                    wall_transition_length: 500.,
                    ..WallSettings::default()
                },
                motion,
            )
            .unwrap();
            let (s, c) = angle.to_radians().sin_cos();
            let first = job.layers()[0]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::OuterWall)
                .flat_map(|m| [m.from, m.to])
                .map(|[x, y]| (x - 40.) * c + (y - 40.) * s)
                .fold(f64::INFINITY, f64::min);
            assert!((first - tip).abs() < 0.003, "{nozzle} {angle} {first}");
            let mut span = (f64::INFINITY, f64::NEG_INFINITY);
            let mut length = 0.;
            for m in job.layers()[0]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::InnerWall)
            {
                for [x, y] in [m.from, m.to] {
                    let (x, y) = (x - 40., y - 40.);
                    assert!((x * s - y * c).abs() < 0.001, "{nozzle} {angle} {m:?}");
                    let pos = x * c + y * s;
                    span = (span.0.min(pos), span.1.max(pos));
                }
                length += (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]);
            }
            assert!(
                (span.0 - start).abs() < WallSettings::default().wall_maximum_deviation
                    && (span.1 - end).abs() < 0.001,
                "{nozzle} {angle} {span:?}"
            );
            assert!(
                (length - (span.1 - span.0)).abs() < 1e-5,
                "{nozzle} {angle} {length}"
            );
        }
    }
}

#[test]
fn compensated_rib_follows_the_per_layer_reduction() {
    let mesh = rotated_rib_span(0.42, 2.73, 0., 13.8);
    let spans = |foot, layers| {
        let mut motion = orca_rust_core::profile::Motion::default();
        motion.dimensions.foot = foot;
        motion.dimensions.layers = layers;
        let job = Job::prepare_profile(
            &mesh,
            Settings {
                width: 0.62,
                height: 0.3,
                ..SETTINGS
            },
            Process {
                walls: 2,
                ..Process::default()
            },
            WallSettings {
                nozzle: 0.6,
                wall_transition_length: 500.,
                ..WallSettings::default()
            },
            motion,
        )
        .unwrap();
        std::array::from_fn::<_, 3, _>(|i| {
            job.layers()[i]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::InnerWall)
                .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
                .sum::<f64>()
        })
    };
    let [base, half, normal] = spans(0.15, 2);
    let [once, plain, _] = spans(0.075, 1);
    assert!(base < half && half < normal, "{base} {half} {normal}");
    assert!((half - once).abs() < 1e-5);
    assert!((normal - plain).abs() < 1e-5);
}

#[test]
fn pointed_pocket_does_not_replace_a_filtered_center_with_raster() {
    // At 400% the available length crosses the open-line cutoff between
    // these two widths on the A1 0.4 mm Standard profile.
    for angle in [0., 37., 90.] {
        for (end, expected) in [(6., false), (6.021, false), (6.022, true), (6.04, true)] {
            let job = Job::prepare_configured(
                &rotated_rib_span(0.88, 0.4 * end, angle, 10.8),
                Settings {
                    width: 0.42,
                    ..SETTINGS
                },
                Process {
                    walls: 2,
                    ..Process::default()
                },
                WallSettings {
                    nozzle: 0.4,
                    inner_width: Some(0.45),
                    wall_transition_length: 400.,
                    ..WallSettings::default()
                },
            )
            .unwrap();
            let solid = job.layers()[1]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::Solid)
                .count();
            assert_eq!(solid, usize::from(expected), "{end} {angle}");
        }
    }
}

#[test]
fn pointed_pocket_measures_the_opened_tip_before_choosing_solid_fill() {
    // OrcaSlicer 2.5.4 switches to solid at 14.971 and 14.738 mm².
    for (ramp, threshold) in [(300., 14.971), (400., 14.738)] {
        for angle in [0., 37., 90.] {
            for (area, expected) in [(threshold - 0.01, false), (threshold + 0.01, true)] {
                let mut motion = orca_rust_core::profile::Motion::default();
                motion.surface.min_sparse_area = area;
                motion.surface.overlap = 15.;
                let job = Job::prepare_profile(
                    &rotated_rib_span(1.92, 5.2, angle, 28.),
                    Settings {
                        width: 0.82,
                        height: 0.4,
                        ..SETTINGS
                    },
                    Process {
                        walls: 2,
                        density: 15,
                        top: 0,
                        bottom: 0,
                        ..Process::default()
                    },
                    WallSettings {
                        nozzle: 0.8,
                        wall_transition_length: ramp,
                        ..WallSettings::default()
                    },
                    motion,
                )
                .unwrap();
                let solid = job.layers()[2]
                    .moves
                    .iter()
                    .any(|m| m.extrude && m.role == Role::Solid);
                assert_eq!(solid, expected, "{angle} {ramp} {area}");
            }
        }
    }
}

#[test]
fn pointed_pocket_classification_is_independent_of_other_islands() {
    // At 15 mm² only the shorter of these two pockets fits.
    let mut faces = rotated_rib_span(1.92, 5.2, 0., 28.).triangles().to_vec();
    faces.extend(
        rotated_rib_span(1.92, 5.2, 0., 32.)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x, y + 10., z])),
    );
    let mut motion = orca_rust_core::profile::Motion::default();
    motion.surface.min_sparse_area = 15.;
    motion.surface.overlap = 15.;
    let job = Job::prepare_profile(
        &support::from_faces(faces),
        Settings {
            width: 0.82,
            height: 0.4,
            ..SETTINGS
        },
        Process {
            walls: 2,
            density: 15,
            top: 0,
            bottom: 0,
            ..Process::default()
        },
        WallSettings {
            nozzle: 0.8,
            wall_transition_length: 300.,
            ..WallSettings::default()
        },
        motion,
    )
    .unwrap();
    let mut solid = job.layers()[2]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::Solid)
        .peekable();
    assert!(solid.peek().is_some());
    assert!(solid.all(|m| m.from[1] < 45. && m.to[1] < 45.));
}

#[test]
fn pointed_solid_keeps_the_third_bead_with_a_large_nozzle() {
    // The A1 0.6 mm Standard profile uses 0.62 mm lines. OrcaSlicer
    // starts the central infill bead at X + 8.704 mm for both settings.
    for ramp in [400., 500.] {
        let job = Job::prepare_configured(
            &rotated_rib_span(0.42, 4.68, 0., 25.8),
            Settings {
                width: 0.62,
                height: 0.3,
                ..SETTINGS
            },
            Process {
                walls: 2,
                top: 0,
                bottom: 0,
                ..Process::default()
            },
            WallSettings {
                nozzle: 0.6,
                wall_transition_length: ramp,
                ..WallSettings::default()
            },
        )
        .unwrap();
        let solid = job.layers()[1]
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid && m.extrude);
        let mut spans = Vec::new();
        for m in solid {
            if (m.from[1] - 40.).abs() < 1e-5 && (m.to[1] - 40.).abs() < 1e-5 {
                spans.extend([m.from[0] - 40., m.to[0] - 40.]);
            }
        }
        let start = spans.iter().copied().fold(f64::INFINITY, f64::min);
        let end = spans.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!(
            (start - 8.704).abs() < 0.001 && (end - 10.685).abs() < 0.001,
            "{ramp} {spans:?}"
        );
    }
}

#[test]
fn overlapping_arachne_transitions_keep_the_short_center_beads() {
    // Measured on 0.4 mm Arachne ribs in OrcaSlicer 2.5.4. The
    // endpoints are relative to the center of the unrotated rib.
    for (length, end, walls, ramp, spans) in [
        (9., 1.8, 2, 400., &[][..]),
        (9., 1.8, 2, 450., &[(1.6629, 1.9293)][..]),
        (9., 1.8, 2, 500., &[(1.6029, 2.0993)][..]),
        (
            17.,
            3.15,
            4,
            500.,
            &[(-2.3945, -1.8988), (1.8507, 2.3465), (6.5917, 7.0523)][..],
        ),
    ] {
        let mesh = rotated_rib_span(0.28, end, 0., length);
        let job = Job::prepare_configured(
            &mesh,
            SETTINGS,
            Process {
                walls,
                ..Process::default()
            },
            WallSettings {
                seam_gap: 0.,
                wall_transition_length: ramp,
                ..WallSettings::default()
            },
        )
        .unwrap();
        for layer in job.layers() {
            let mut pieces: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| {
                    m.role == Role::InnerWall
                        && (m.from[1] - 40.).abs() < 1e-5
                        && (m.to[1] - 40.).abs() < 1e-5
                })
                .map(|m| (m.from[0].min(m.to[0]) - 40., m.from[0].max(m.to[0]) - 40.))
                .collect();
            pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut actual: Vec<(f64, f64)> = Vec::new();
            for (a, b) in pieces {
                if let Some(last) = actual.last_mut()
                    && (last.1 - a).abs() < 1e-5
                {
                    last.1 = b;
                } else {
                    actual.push((a, b));
                }
            }
            assert_eq!(actual.len(), spans.len(), "{length} {ramp} {actual:?}");
            for ((a, b), &(x, y)) in actual.into_iter().zip(spans) {
                assert!(
                    (a - x).abs() < 0.001 && (b - y).abs() < 0.001,
                    "{length} {ramp} {a} {b}"
                );
            }
        }
    }
}

fn fork_job(width: f64, angle: f64, detect: bool) -> Job {
    let mesh = rotated_rib(width, 2.35, angle);
    let mut motion = orca_rust_core::profile::Motion::default();
    motion.surface.external.detect_walls = detect;
    Job::prepare_profile(
        &mesh,
        SETTINGS,
        Process {
            walls: 3,
            ..Process::default()
        },
        WallSettings {
            wall_transition_length: 0.,
            seam_gap: 0.,
            ..WallSettings::default()
        },
        motion,
    )
    .unwrap()
}

#[test]
fn zero_transition_clips_only_the_incoming_branch_above_the_first_layer() {
    // At 188 degrees the last supported stroke approaches the tip
    // with the split width. The opposite side still uses the center.
    for detect in [false, true] {
        let job = fork_job(1.65, 188., detect);
        for (index, layer) in job.layers().iter().enumerate() {
            let count = |width: f64| {
                layer
                    .moves
                    .iter()
                    .filter(|m| {
                        m.extrude && m.role == Role::InnerWall && (m.width - width).abs() < 0.001
                    })
                    .count()
            };
            let clipped = detect && index > 0;
            assert_eq!(count(0.3935), usize::from(clipped), "{detect} {index}");
            assert_eq!(
                count(0.6500),
                if clipped { 1 } else { 2 },
                "{detect} {index}"
            );
        }
    }
}

#[test]
fn zero_transition_checks_the_inner_contact_before_extending_a_fork() {
    // At 1.65 mm OrcaSlicer 2.5.4 first intersects the third pair
    // 13.472 mm from the narrow end. The adjacent widths still
    // connect to the preceding transition on the medial axis.
    for (width, x, expected) in [(1.60, 9., 6), (1.65, 9., 4), (1.70, 9., 6), (1.04, 4., 2)] {
        let job = fork_job(width, 0., true);
        for layer in job.layers() {
            let at = |offset| {
                layer
                    .moves
                    .iter()
                    .filter(|m| {
                        m.extrude
                            && matches!(m.role, Role::InnerWall | Role::OuterWall)
                            && m.from[0].min(m.to[0]) <= 30. + offset
                            && m.from[0].max(m.to[0]) > 30. + offset
                    })
                    .count()
            };
            assert_eq!(at(x), expected, "narrow end {width}");
            if width == 1.65 {
                assert_eq!(at(13.47), 4);
                assert_eq!(at(13.48), 6);
            }
        }
    }
}

#[test]
fn zero_transition_keeps_both_contacts_when_the_pair_splits() {
    let slice = |a, b| {
        Job::prepare_configured(
            &rib(a, b),
            SETTINGS,
            Process {
                walls: 2,
                ..Process::default()
            },
            WallSettings {
                wall_transition_length: 0.,
                seam_gap: 0.,
                ..WallSettings::default()
            },
        )
        .unwrap()
    };
    // OrcaSlicer 2.5.4, 0.4 mm nozzle. The narrow end belongs to
    // both sides of the loop. No separate partial center line.
    let outer = slice(0.28, 1.30);
    for layer in outer.layers() {
        for (x, expected) in [(12., 0.38292), (20., 0.5), (23., 0.51382)] {
            let beads: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| m.extrude && m.from[0].min(m.to[0]) <= x && m.from[0].max(m.to[0]) > x)
                .map(|m| (m.role, m.width))
                .collect();
            assert_eq!(beads.len(), 2, "{x}: {beads:?}");
            assert!(
                beads
                    .iter()
                    .all(|&(role, w)| role == Role::OuterWall && (w - expected).abs() < 0.001),
                "{x}: {beads:?}"
            );
        }
    }
    assert_eq!(outer.distance(Role::InnerWall), 0.);
    assert_eq!(outer.distance(Role::Gap), 0.);
    // The next split creates an inner pair. A single inner line
    // spanning both ends also survives at zero length.
    for (a, b, count) in [(0.28, 1.60, 2), (1.2, 1.35, 1)] {
        let job = slice(a, b);
        for layer in job.layers() {
            assert_eq!(
                layer
                    .moves
                    .iter()
                    .filter(|m| m.extrude
                        && m.role == Role::InnerWall
                        && m.from[0].min(m.to[0]) <= 21.
                        && m.from[0].max(m.to[0]) > 21.)
                    .count(),
                count
            );
        }
    }
}

#[test]
fn zero_transition_keeps_the_open_tip_when_the_wide_cap_faces_up() {
    let source = rib(0.28, 1.30);
    let mesh = support::from_faces(
        source
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [8. - y, x, z]))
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
            wall_transition_length: 0.,
            seam_gap: 0.,
            ..WallSettings::default()
        },
    )
    .unwrap();
    for layer in job.layers() {
        for (y, outer, inner) in [(12., 1, 0), (20., 2, 0), (23., 2, 1)] {
            let count = |role| {
                layer
                    .moves
                    .iter()
                    .filter(|m| {
                        m.extrude
                            && m.role == role
                            && m.from[1].min(m.to[1]) <= y
                            && m.from[1].max(m.to[1]) > y
                    })
                    .count()
            };
            assert_eq!(count(Role::OuterWall), outer);
            assert_eq!(count(Role::InnerWall), inner);
        }
    }
}

#[test]
fn zero_transition_shares_the_middle_bead_and_respects_the_wall_limit() {
    let slice = |end, walls, distribution| {
        let mesh = support::from_faces(
            rib(0.28, end)
                .triangles()
                .iter()
                .map(|t| t.map(|[x, y, z]| [x * 4. / 3., y, z]))
                .collect(),
        );
        Job::prepare_configured(
            &mesh,
            SETTINGS,
            Process {
                walls,
                ..Process::default()
            },
            WallSettings {
                wall_transition_length: 0.,
                wall_distribution_count: distribution,
                seam_gap: 0.,
                ..WallSettings::default()
            },
        )
        .unwrap()
    };
    for (distribution, count) in [(2, 6), (3, 4)] {
        let job = slice(3.15, 4, distribution);
        for layer in job.layers() {
            assert_eq!(
                layer
                    .moves
                    .iter()
                    .filter(|m| m.extrude
                        && m.from[0].min(m.to[0]) <= 21.5
                        && m.from[0].max(m.to[0]) > 21.5)
                    .count(),
                count
            );
        }
    }
    let job = slice(2.35, 2, 1);
    let moves = &job.layers()[0].moves;
    assert!(
        moves
            .iter()
            .any(|m| m.extrude && m.role == Role::InnerWall && m.width > 0.64)
    );
    assert!(moves.iter().any(|m| m.extrude
        && !matches!(m.role, Role::InnerWall | Role::OuterWall)
        && m.from[0] > 25.
        && m.to[0] > 25.));
}

fn split_pocket_job(a: f64, b: f64, solid_width: f64) -> Job {
    pocket_profile(&twenty_mm_rib(a, b), 2, Some(solid_width))
}

fn pocket_profile(mesh: &Mesh, loops: u8, solid_width: Option<f64>) -> Job {
    pocket_with_overlap(mesh, loops, solid_width, 15)
}

fn pocket_with_overlap(mesh: &Mesh, loops: u8, solid_width: Option<f64>, overlap: u8) -> Job {
    let mut profile = Profile::from_json(&format!(
        r#"{{
            "wall_generator":"arachne", "wall_loops":{loops}, "wall_transition_length":"0%",
            "initial_layer_line_width":0.4, "infill_wall_overlap":"{overlap}%",
            "sparse_infill_pattern":"rectilinear", "sparse_infill_density":"20%",
            "minimum_sparse_infill_area":0, "seam_gap":"0%", "resolution":0.001,
            "infill_direction":0, "solid_infill_direction":0,
            "bottom_shell_layers":3, "top_shell_layers":3
        }}"#
    ))
    .unwrap();
    if let Some(width) = solid_width {
        profile.put("internal_solid_infill_line_width", &width.to_string());
    }
    let (mut settings, mut process, mut walls) =
        (SETTINGS, Process::default(), WallSettings::default());
    let (motion, inactive) = profile
        .apply(&mut settings, &mut process, &mut walls)
        .unwrap();
    assert!(inactive.is_empty());
    Job::prepare_profile(mesh, settings, process, walls, motion).unwrap()
}

#[test]
fn zero_transition_keeps_the_axial_marker_for_surface_rows() {
    // At 15 degrees the last horizontal row only crosses the inner
    // contour with the 20% spacing cap. At 5 degrees the marker
    // removes a grazing row on the perpendicular top surface.
    let job = pocket_profile(&rotated_rib(0.28, 2.35, 15.), 2, None);
    let mut bottom: Vec<_> = job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::Bottom && (m.from[1] - m.to[1]).abs() < 1e-6)
        .map(|m| m.from[1])
        .collect();
    bottom.sort_by(f64::total_cmp);
    assert_eq!(bottom.len(), 4, "{bottom:?}");
    assert!(
        bottom
            .windows(2)
            .all(|p| (p[1] - p[0] - 0.428496).abs() < 0.0001)
    );

    let job = pocket_profile(&rotated_rib(0.28, 3.15, 5.), 3, None);
    let top: Vec<_> = job.layers()[9]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::Top)
        .collect();
    assert_eq!(top.len(), 6);
    assert!(top.iter().all(|m| (m.width - 0.429552).abs() < 0.0001));
}

#[test]
fn zero_transition_keeps_an_unbroken_top_stroke_past_the_tip() {
    // At 180 degrees only the half-bead contour cuts the first row.
    // The free-end contour still spans its entire length.
    let job = pocket_profile(&rotated_rib(0.28, 2.35, 180.), 2, None);
    let rows: Vec<_> = job.layers()[9]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::Top)
        .collect();
    assert_eq!(rows.len(), 11);
    let tip = rows
        .iter()
        .max_by(|a, b| a.from[0].total_cmp(&b.from[0]))
        .unwrap();
    assert!((tip.from[0] - 34.6131).abs() < 0.0002);
    assert!(((tip.from[1] - tip.to[1]).abs() - 0.4994).abs() < 0.0002);
}

#[test]
fn zero_transition_keeps_the_first_sparse_row_above_the_floor() {
    // The first layer has its own wall plan but the same footprint.
    // The first sparse layer and the next parallel layer should reach
    // equally far into the narrow end of the larger pocket.
    let job = pocket_profile(&rotated_rib(1.2, 2.5, 0.), 2, Some(0.45));
    for index in [3, 5] {
        let mut rows: Vec<_> = job.layers()[index]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Sparse && (m.from[0] - m.to[0]).abs() < 1e-6)
            .map(|m| m.from[0] - 40.)
            .collect();
        rows.sort_by(f64::total_cmp);
        let expected = [0., 3.5708, 5.3562, 7.1416, 8.927];
        assert_eq!(rows.len(), expected.len(), "layer {index}: {rows:?}");
        for (x, want) in rows.iter().zip(expected) {
            assert!((x - want).abs() < 0.0002, "layer {index}: {rows:?}");
        }
    }
}

#[test]
fn zero_transition_sparse_line_stops_at_the_indented_tip() {
    let job = pocket_profile(&rotated_rib(0.28, 3.15, 90.), 3, None);
    for index in [3, 5] {
        let rows: Vec<_> = job.layers()[index]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Sparse)
            .collect();
        assert_eq!(rows.len(), 1);
        let row = rows[0];
        let y = row.from[1].min(row.to[1]);
        assert!((y - 46.0061).abs() < 0.0002, "{y}");
    }
}

#[test]
fn pinched_pocket_sparse_row_respects_the_miter_limit() {
    // At 18 mm the rear pocket retains its point. One millimetre
    // longer and the sharper tip is cut off, leaving a real gap.
    for (length, overlap, expected) in [
        (16., 5, &[(46.2638, 46.8858)][..]),
        (19., 5, &[(47.6777, 48.3859)][..]),
        (18., 15, &[(45.9641, 47.9216)][..]),
        (19., 15, &[(46.2986, 47.4561), (47.6420, 48.4216)][..]),
    ] {
        let job = pocket_with_overlap(
            &rotated_rib_span(0.28, 2.8642, 0., length),
            3,
            None,
            overlap,
        );
        for layer in [4, 6] {
            let mut rows: Vec<_> = job.layers()[layer]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::Sparse)
                .map(|m| {
                    assert!((m.from[1] - 40.).abs() < 0.0002 && (m.to[1] - 40.).abs() < 0.0002);
                    (m.from[0].min(m.to[0]), m.from[0].max(m.to[0]))
                })
                .collect();
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert_eq!(rows.len(), expected.len(), "{length} {layer} {rows:?}");
            for ((a, b), (lo, hi)) in rows.iter().zip(expected) {
                assert!(
                    (a - lo).abs() < 0.0005 && (b - hi).abs() < 0.0005,
                    "{rows:?}"
                );
            }
        }
    }
}

#[test]
fn pinched_pocket_clips_each_bottom_interval_once() {
    // At 2.8 mm the free-end contour still has a break on this row.
    // At 3.5 mm the same row can reach across the narrow neck.
    for (a, b, loops, left, right, y) in [
        (0.75, 2.8, 3, 47.9671, 48.9573, 39.8931),
        (1.65, 3.5, 4, 46.1468, 48.6002, 39.9117),
        (0.28, 2.8, 3, 47.0231, 48.9573, 39.9058),
    ] {
        let job = pocket_profile(&rotated_rib(a, b, 0.), loops, None);
        let rows: Vec<_> = job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Bottom)
            .collect();
        assert_eq!(rows.len(), 1, "{a} {b}");
        let m = rows[0];
        assert!(
            (m.from[0].min(m.to[0]) - left).abs() < 0.0005,
            "{a} {b} {m:?}"
        );
        assert!(
            (m.from[0].max(m.to[0]) - right).abs() < 0.0005,
            "{a} {b} {m:?}"
        );
        assert!(
            (m.from[1] - y).abs() < 0.0002 && (m.to[1] - y).abs() < 0.0002,
            "{a} {b} {m:?}"
        );
    }
}

#[test]
fn pinched_pocket_extends_independent_top_rows_on_both_islands() {
    let job = pocket_profile(&rotated_rib(0.75, 2.8, 0.), 3, None);
    let rows: Vec<_> = job.layers()[9]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::Top)
        .collect();
    assert_eq!(rows.len(), 6);
    let length: f64 = rows.iter().map(|m| (m.from[1] - m.to[1]).abs()).sum();
    assert!((length - 2.6936).abs() < 0.001, "{length}");
    assert!(rows.iter().all(|m| (m.from[0] - m.to[0]).abs() < 1e-6));
}

#[test]
fn pinched_pocket_refits_the_isolated_solid_after_a_short_shoulder() {
    // At 2.8242 mm the chord deviates too far. At 2.8842 mm the
    // outgoing edge is too long. Both preserve the symmetric profile.
    for (a, b, angle, width, count, end) in [
        (0.28, 2.8242, 0., 0.499800, 5, [51.7145, 40.]),
        (0.28, 2.8642, 0., 0.517336, 5, [51.7079, 39.9883]),
        (0.28, 2.8842, 0., 0.555604, 5, [51.6936, 40.]),
        (1.25, 2.7142, 0., 0.429402, 3, [51.7409, 39.9880]),
        (1.25, 2.7142, 270., 0.429398, 3, [40.0363, 28.3074]),
    ] {
        let job = pocket_profile(&rotated_rib_span(a, b, angle, 26.), 3, None);
        for layer in [1, 2, 7, 8] {
            let dot: Vec<_> = job.layers()[layer]
                .moves
                .iter()
                .filter(|m| {
                    m.extrude
                        && m.role == Role::Solid
                        && (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) < 0.15
                })
                .collect();
            assert_eq!(dot.len(), count, "{a} {b} {angle} {layer}");
            assert!(dot.iter().all(|m| (m.width - width).abs() < 0.00002));
            let last = dot.last().unwrap().to;
            assert!(
                (last[0] - end[0]).hypot(last[1] - end[1]) < 0.0002,
                "{a} {b} {angle} {layer} {last:?}"
            );
        }
    }
}

#[test]
fn pinched_pocket_keeps_the_axis_when_the_extended_cap_is_longer() {
    let job = pocket_profile(&rotated_rib_span(1.25, 2.6742, 0., 26.), 3, None);
    let dot: Vec<_> = job.layers()[1]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::Solid && m.from[0].min(m.to[0]) > 51.5)
        .collect();
    assert_eq!(dot.len(), 3);
    assert!(dot.iter().all(|m| (m.width - 0.400166).abs() < 0.0005));
    assert!((dot[0].from[1] - 39.9613).abs() < 0.0002);
    assert!((dot[0].to[0] - 51.6626).abs() < 0.0005);
}

#[test]
fn triangular_solid_traverses_the_dot_before_simplifying_it() {
    // At the smaller diameter two alternating junctions disappear.
    // Reversing after simplification would leave the wrong diagonals.
    for (a, count, start, next) in [
        (0.28, 3, [47.9995, 39.9574], [47.9257, 40.]),
        (0.75, 5, [47.9787, 39.9522], [47.9235, 39.9522]),
    ] {
        let job = pocket_profile(&rotated_rib(a, 4.5, 0.), 5, None);
        let dot: Vec<_> = job.layers()[1]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Solid)
            .collect();
        assert_eq!(dot.len(), count);
        let m = dot[0];
        for (p, q) in [(m.from, start), (m.to, next)] {
            assert!((p[0] - q[0]).hypot(p[1] - q[1]) < 0.0002, "{p:?}");
        }
    }
}

#[test]
fn pinched_pocket_has_two_separate_solids_and_no_extrusion_across_the_neck() {
    let job = split_pocket_job(0.28, 2.35, 0.4);
    for index in [1, 2, 7, 8] {
        let moves: Vec<_> = job.layers()[index]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Solid)
            .collect();
        assert!(
            moves
                .iter()
                .all(|m| m.from[0].max(m.to[0]) < 25.2 || m.from[0].min(m.to[0]) > 27.)
        );
        assert!(
            moves
                .iter()
                .any(|m| (m.width - 0.38292).abs() < 0.001 && m.from[0].min(m.to[0]) < 24.02)
        );
        assert!(
            moves
                .iter()
                .any(|m| (m.width - 0.4012).abs() < 0.001 && m.from[0].max(m.to[0]) > 29.)
        );
    }
    let narrow = split_pocket_job(1.25, 1.9, 0.4);
    assert!(
        narrow
            .layers()
            .iter()
            .flat_map(|l| &l.moves)
            .all(|m| !m.extrude || matches!(m.role, Role::InnerWall | Role::OuterWall))
    );
}

#[test]
fn pinched_pocket_updates_solid_spacing_after_first_layer() {
    // All three jobs have the same wall width and model on every layer.
    // The opening changes with the solid pitch starting on layer two.
    for (width, expected) in [(0.36, 23.7844), (0.4, 24.0166), (0.45, 24.3069)] {
        let job = split_pocket_job(0.28, 2.35, width);
        for (index, role, x) in [(0, Role::Bottom, 23.8381), (1, Role::Solid, expected)] {
            let start = job.layers()[index]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == role)
                .map(|m| m.from[0].min(m.to[0]))
                .fold(f64::INFINITY, f64::min);
            assert!((start - x).abs() < 0.002, "{width} {index} {start}");
        }
    }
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
fn aligned_rectangle_scores_the_rounded_generator_corners() {
    let source = support::from_faces(
        stock(2., false)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x * 0.5 - 2., y - 4., z]))
            .collect(),
    );
    // OrcaSlicer 2.5.4, 4 x 8 mm. The sweep order alone misses both
    // adjacent and opposite winners. At +/-26 degrees the rear point
    // crosses the centre line between outline and bead projection.
    for (generator, rotation, [tx, ty]) in [
        (Generator::Classic, -52.5, [1.919, 3.741]),
        (Generator::Classic, 52.5, [-1.919, 3.741]),
        (Generator::Classic, -127.5, [-1.919, 3.741]),
        (Generator::Arachne, -40., [-1.064, -4.068]),
        (Generator::Arachne, -26., [3.284, 2.626]),
        (Generator::Arachne, 26., [-0.048, 4.204]),
        (Generator::Arachne, 52., [-4.103, 0.921]),
    ] {
        let mesh = source
            .oriented(orca_rust_core::mesh::Pose {
                instance_z: rotation,
                ..Default::default()
            })
            .unwrap()
            .unwrap();
        let job = Job::prepare_configured(
            &mesh,
            SETTINGS,
            Process {
                walls: 1,
                top: 0,
                bottom: 0,
                density: 0,
                ..Default::default()
            },
            WallSettings {
                generator,
                seam_gap: 0.,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(job.layers().len(), 10);
        for layer in job.layers() {
            let [x, y] = layer.moves.iter().find(|m| m.seam).unwrap().from;
            assert!(
                (x - 10. - tx).hypot(y - 10. - ty) < 0.001,
                "{generator:?} {rotation} {x} {y}"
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

#[test]
fn single_bead_direction_follows_the_sweep_and_overhang_pass() {
    for (a, b) in [(0.3, 0.3), (0.50, 0.50), (0.20, 0.58), (0.58, 0.20)] {
        let mesh = rib(a, b);
        for detect in [false, true] {
            let mut motion = orca_rust_core::profile::Motion::default();
            motion.surface.external.detect_walls = detect;
            motion.retraction.length = 0.8;
            motion.retraction.minimum = 2.;
            let job = Job::prepare_profile(
                &mesh,
                SETTINGS,
                Process::default(),
                WallSettings::default(),
                motion,
            )
            .unwrap();
            assert_eq!(job.layers().len(), 10);
            for (i, layer) in job.layers().iter().enumerate() {
                let mut wall = layer.moves.iter().filter(|m| m.extrude);
                let first = wall.next().unwrap();
                let last = wall.next_back().unwrap_or(first);
                assert_eq!(
                    last.to[0] > first.from[0],
                    i == 0 || !detect,
                    "{a} {b} {detect} {i}"
                );
                assert!(!first.seam);
                if i > 0 {
                    assert_eq!(layer.retractions.len(), usize::from(i > 1 || !detect));
                }
            }
        }
    }
}

#[test]
fn near_vertical_ribs_start_at_the_upper_end_when_cap_projections_overlap() {
    for (angle, rightward) in [
        (85_f64, true),
        (89., true),
        (89.5, false),
        (90., false),
        (91., false),
        (-90., true),
    ] {
        let (s, c) = angle.to_radians().sin_cos();
        let mesh = support::from_faces(
            rib(0.3, 0.3)
                .triangles()
                .iter()
                .map(|t| t.map(|[x, y, z]| [20. + c * x - s * y, 20. + s * x + c * y, z]))
                .collect(),
        );
        let job = configured(&mesh, WallSettings::default());
        for (i, layer) in job.layers().iter().enumerate() {
            let first = layer.moves.iter().find(|m| m.extrude).unwrap();
            let last = layer.moves.iter().rfind(|m| m.extrude).unwrap();
            let along = (last.to[0] - first.from[0]) * c + (last.to[1] - first.from[1]) * s;
            assert_eq!(along > 0., rightward == (i == 0), "{angle} {i}");
        }
    }
}

#[test]
fn overhanging_rib_starts_at_the_supported_end() {
    for left in [true, false] {
        let cap = |lo, hi, z| vec![[lo, 4., z], [hi, 4., z], [hi, 4.3, z], [lo, 4.3, z]];
        let (lo, hi) = if left { (0., 10.) } else { (5., 15.) };
        let mesh = support::from_faces(support::loft(
            vec![
                cap(lo, hi, 0.),
                cap(lo, hi, 0.98),
                cap(0., 15., 1.02),
                cap(0., 15., 2.),
            ],
            [7.5, 4.15],
        ));
        let job = configured(&mesh, WallSettings::default());
        let mut path = job.layers()[5].moves.iter().filter(|m| m.extrude);
        let first = path.next().unwrap();
        let last = path.next_back().unwrap();
        assert_eq!(first.role, Role::OuterWall);
        assert_eq!(last.role, Role::Overhang);
        assert_eq!(first.from[0] < last.to[0], left);
    }
}

#[test]
fn direct_layer_approach_restarts_extrusion_and_respects_the_z_component() {
    for (vertical, hop, combined) in [(10., 0., true), (1., 0., false), (10., 0.6, false)] {
        let mut motion = orca_rust_core::profile::Motion {
            travel: 120.,
            travel_z: vertical,
            ..Default::default()
        };
        motion.gcode.comments = true;
        motion.retraction.length = 0.8;
        motion.retraction.hop = hop;
        let job = Job::prepare_profile(
            &rib(0.3, 0.3),
            SETTINGS,
            Process::default(),
            WallSettings::default(),
            motion,
        )
        .unwrap();
        let code = job.simulation_gcode();
        let third = code.split(";LAYER:").nth(3).unwrap();
        let step = third
            .lines()
            .find(|line| line.ends_with("; change layer"))
            .unwrap();
        assert_eq!(step.starts_with("G1 X"), combined, "{third}");
        assert!(step.contains("Z0.600000"));
        assert_eq!(third.matches("; unretract").count(), 1);
        assert!(third.find("; retract").unwrap() < third.find("; change layer").unwrap());
        assert!(third.find("; change layer").unwrap() < third.find("; unretract").unwrap());
    }
}

// Both outlines are star-shaped about the origin. Use a fan on each face
// so rotation also exercises the STL sectioner's rounding on short caps.
fn branched_rib(cross: bool, bar: f64, stem: f64, rotation: f64, shift: f64) -> Mesh {
    let (a, b) = (bar / 2., stem / 2.);
    let mut rim = vec![(-7., -a)];
    if cross {
        rim.extend([(-b, -a), (-b, -7.), (b, -7.), (b, -a)]);
    }
    rim.extend([
        (7., -a),
        (7., a),
        (b, a),
        (b, 7.),
        (-b, 7.),
        (-b, a),
        (-7., a),
    ]);
    let (s, c) = rotation.to_radians().sin_cos();
    let point = |(x, y): (f64, f64), z| {
        let x = if x.abs() == 7. { x } else { x + shift };
        [30. + c * x - s * y, 30. + s * x + c * y, z]
    };
    let mut faces = Vec::new();
    for (i, &p) in rim.iter().enumerate() {
        let q = rim[(i + 1) % rim.len()];
        let (a, b, c, d) = (point(p, 0.), point(q, 0.), point(q, 2.), point(p, 2.));
        faces.extend([
            [a, b, c],
            [c, d, a],
            [a, point((0., 0.), 0.), b],
            [c, point((0., 0.), 2.), d],
        ]);
    }
    support::from_faces(faces)
}

#[test]
fn thin_cross_has_four_arms_without_a_second_deposit_on_any_arm() {
    for rotation in [0., 37., 90., 210., 330.] {
        let mesh = branched_rib(true, 0.5, 0.5, rotation, 0.);
        let job = configured(&mesh, WallSettings::default());
        assert_eq!(job.layers().len(), 10);
        for layer in job.layers() {
            let arms: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(arms.len(), 4);
            let mut ends = Vec::new();
            for arm in arms {
                assert_eq!(arm.role, Role::OuterWall);
                assert!((arm.width - 0.45708).abs() < 0.001);
                let mut pts = [arm.from, arm.to];
                let radius = |p: [f64; 2]| (p[0] - 40.).hypot(p[1] - 40.);
                if radius(pts[0]) > radius(pts[1]) {
                    pts.swap(0, 1);
                }
                assert!(radius(pts[0]) < 0.001, "{:?}", pts);
                assert!((radius(pts[1]) - 6.75).abs() < 0.001);
                ends.push(pts[1]);
            }
            for (i, p) in ends.iter().enumerate() {
                assert!(
                    ends[..i]
                        .iter()
                        .all(|q| (p[0] - q[0]).hypot(p[1] - q[1]) > 9.)
                );
            }
        }
    }
}

#[test]
fn tee_ramps_meet_at_the_disk_tangent_to_both_shoulders() {
    for (bar, stem, expected) in [
        (0.5, 0.5, 12),
        (0.4, 0.5, 10),
        (0.5, 0.4, 9),
        (0.3, 0.55, 9),
    ] {
        let mesh = branched_rib(false, bar, stem, 0., 0.);
        let job = configured(&mesh, WallSettings::default());
        let a = bar - 0.085842;
        let b = stem - 0.085842;
        let rise = if b >= 2. * a {
            (b - a) * 0.5
        } else {
            b * b / (8. * a)
        };
        let peak = a + 2. * rise + 0.042921;
        for layer in job.layers() {
            let paths: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(paths.len(), expected, "bar {bar} stem {stem}");
            let apex = |p: [f64; 2]| (p[0] - 40.).hypot(p[1] - 40. - rise) < 0.001;
            let contacts: Vec<_> = paths
                .iter()
                .filter(|m| apex(m.from) || apex(m.to))
                .collect();
            assert_eq!(contacts.len(), 3);
            assert!(contacts.iter().all(|m| (m.width - peak).abs() < 0.001));
        }
    }
}

#[test]
fn offset_cross_keeps_the_long_ramp_on_the_correct_arm() {
    for offset in [-1., 1.] {
        let mesh = branched_rib(true, 0.5, 0.5, 0., offset);
        let job = configured(&mesh, WallSettings::default());
        for layer in job.layers() {
            let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(moves.len(), if offset < 0. { 10 } else { 11 });
            assert!(moves.iter().any(|m| (m.width - 0.62863).abs() < 0.001));
            let end = 40. + offset.signum() * 6.75;
            let tip = moves
                .iter()
                .find(|m| (m.from[0] - end).abs() < 0.001 || (m.to[0] - end).abs() < 0.001)
                .unwrap();
            assert!((tip.width - 0.49996).abs() < 0.001);
        }
    }
}

#[test]
fn half_grid_contact_keeps_the_ramp_at_the_crossing() {
    // At 43 degrees, rounding the center in the opposite direction
    // spreads this ramp over the entire 5.88 mm approach.
    let mesh = branched_rib(true, 0.535, 0.535, 43., 0.85);
    let job = configured(&mesh, WallSettings::default());
    let (sin, cos) = 43_f64.to_radians().sin_cos();
    let along = |p: [f64; 2]| (p[0] - 40.) * cos + (p[1] - 40.) * sin - 0.85;
    for layer in job.layers() {
        let mut arm: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| m.extrude)
            .filter_map(|m| {
                let (a, b) = (along(m.from), along(m.to));
                (a.max(b) > 0.001).then_some((a.max(b), a.min(b), m.width))
            })
            .collect();
        arm.sort_by(|a, b| b.0.total_cmp(&a.0));
        assert_eq!(arm.len(), 5);
        assert!((arm[0].0 - 5.8825).abs() < 0.001);
        assert!((arm[0].1 - 0.22458).abs() < 0.001);
        for ((start, end, width), expected) in arm
            .iter()
            .zip([0.49208, 0.53859, 0.58510, 0.63161, 0.67813])
        {
            assert!((width - expected).abs() < 0.001);
            if *start < 1. {
                assert!((start - end - 0.05614).abs() < 0.001);
            }
        }
    }
}

#[test]
fn wall_only_sections_reuse_moves_without_losing_variable_widths() {
    let mesh = branched_rib(true, 0.52, 0.52, 12., 1.25);
    for density in [0, 20, 75] {
        let prepare = |seam| {
            Job::prepare_configured(
                &mesh,
                SETTINGS,
                Process {
                    density,
                    ..Process::default()
                },
                WallSettings {
                    seam,
                    ..WallSettings::default()
                },
            )
            .unwrap()
        };
        let cached = prepare(Seam::Aligned);
        // Random seams disable replay but leave open tracks unchanged.
        let reference = prepare(Seam::Random);
        let same_buffer = |job: &Job| {
            std::ptr::eq(
                job.layers()[6].moves.as_ptr(),
                job.layers()[4].moves.as_ptr(),
            )
        };
        assert!(same_buffer(&cached), "{density}");
        assert!(!same_buffer(&reference));
        for (layer, expected) in cached.layers().iter().zip(reference.layers()) {
            assert_eq!(layer.moves.len(), expected.moves.len());
            for (m, r) in layer.moves.iter().zip(&expected.moves) {
                assert_eq!(
                    (m.from, m.to, m.role, m.width),
                    (r.from, r.to, r.role, r.width)
                );
            }
        }
    }
}

#[test]
fn single_bead_cross_keeps_the_approach_contact_before_a_long_exit() {
    for (angle, shift, exit) in [(12., 1.25, 5.49), (133., 0.75, 7.49)] {
        let mesh = branched_rib(true, 0.52, 0.52, angle, shift);
        let job = configured(&mesh, WallSettings::default());
        for layer in job.layers() {
            let paths: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(paths.len(), 11, "{angle}");
            for i in 1..=4 {
                let w = 0.47708 + 0.04496 * f64::from(i);
                let mut lengths: Vec<_> = paths
                    .iter()
                    .filter(|m| (m.width - w).abs() < 0.001)
                    .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
                    .collect();
                lengths.sort_by(f64::total_cmp);
                assert_eq!(lengths.len(), 2, "{angle} {w}");
                assert!((lengths[0] - 0.21708 / 4.).abs() < 0.001);
                assert!((lengths[1] - exit / 4.).abs() < 0.001);
            }
        }
    }
}

#[test]
fn equal_height_cross_tips_keep_the_long_ramp_on_the_leading_pair() {
    for angle in [45., 135., 225., 315.] {
        let mesh = branched_rib(true, 0.535, 0.535, angle, 0.);
        let job = configured(&mesh, WallSettings::default());
        for layer in job.layers() {
            let paths: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(paths.len(), 17);
            let flat: Vec<_> = paths
                .iter()
                .filter(|m| (m.width - 0.49208).abs() < 0.001)
                .collect();
            assert_eq!(flat.len(), 1);
            let m = flat[0];
            // Only the lower right tip retains a long uniform approach.
            assert!(m.from[0].max(m.to[0]) > 44.7 && m.from[1].min(m.to[1]) < 35.3);
            assert!(((m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) - 6.508).abs() < 0.001);
        }
    }
}

#[test]
fn tee_disk_preserves_flow_on_incoming_and_outgoing_stems() {
    for (width, angle, shift, count, peak, length) in [
        (0.475, 12., 1.25, 8, 0.52937, 3.357),
        (0.5, 315., 0., 11, 0.56062, 2.233),
    ] {
        let mesh = branched_rib(false, width, width, angle, shift);
        let job = configured(&mesh, WallSettings::default());
        for layer in job.layers() {
            let paths: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(paths.len(), count, "{angle}");
            let wide: Vec<_> = paths
                .iter()
                .filter(|m| (m.width - peak).abs() < 0.001)
                .collect();
            assert_eq!(wide.len(), 3);
            assert!(wide.iter().any(|m| {
                ((m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) - length).abs() < 0.001
            }));
        }
    }
}

#[test]
fn rotated_offset_cross_pairs_the_last_cap_with_its_neighbor() {
    // The longer bar enters the sweep last despite its steeper neighbor.
    let mesh = branched_rib(true, 0.475, 0.475, 133., 0.75);
    let job = configured(&mesh, WallSettings::default());
    for layer in job.layers() {
        let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
        assert_eq!(moves.len(), 11);
        assert_eq!(moves.iter().filter(|m| m.width > 0.59).count(), 2);
        let straight: f64 = moves
            .iter()
            .filter(|m| m.width < 0.44)
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum();
        assert!(
            (straight - (6.7625 + 7.5125 + 6.7625 - 0.19458)).abs() < 0.001,
            "{straight}"
        );
    }
}

#[test]
fn a_second_bead_at_the_center_of_a_cross_forms_one_closed_wall() {
    let opts = WallSettings {
        precise_outer_wall: false,
        seam_gap: 0.,
        ..WallSettings::default()
    };
    let mesh = branched_rib(true, 0.55, 0.55, 0., 0.);
    let job = configured(&mesh, opts);
    for layer in job.layers() {
        let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
        assert_eq!(moves.len(), 9);
        assert!(moves.iter().all(|m| m.role == Role::OuterWall));
        let seams: Vec<_> = moves.iter().enumerate().filter(|(_, m)| m.seam).collect();
        assert_eq!(seams.len(), 1);
        let ring = &moves[seams[0].0..][..4];
        assert_eq!(ring[0].from, ring[3].to);
        for (x, y) in [(-0.25354, 0.), (0., -0.23136), (0.23136, 0.), (0., 0.25354)] {
            assert!(
                ring.iter()
                    .any(|m| (m.from[0] - 40. - x).hypot(m.from[1] - 40. - y) < 0.001)
            );
        }
        // Three marked edges and one with the nominal width.
        assert_eq!(
            ring.iter()
                .filter(|m| (m.width - 0.55194).abs() < 0.0001)
                .count(),
            3
        );
    }
    let narrow = configured(&mesh, WallSettings::default());
    assert!(
        narrow
            .layers()
            .iter()
            .all(|l| l.moves.iter().all(|m| !m.seam))
    );
}

#[test]
fn aligned_cross_seams_keep_their_width_and_cut_only_the_return_edge() {
    // Relative starts of the first and subsequent layers in OrcaSlicer
    // 2.5.4. The central ring can touch the tips of several open arms.
    for (width, precise, base, above) in [
        (0.55, false, [-0.25354, 0.], [-0.25354, 0.]),
        (0.56, false, [0.25854, 0.], [-0.25854, 0.]),
        (0.58, false, [-0.26854, 0.0119], [-0.26854, 0.0119]),
        (0.62, true, [0.26708, 0.], [0.26708, 0.]),
    ] {
        let mesh = branched_rib(true, width, width, 0., 0.);
        let simulate = |gap| {
            configured(
                &mesh,
                WallSettings {
                    precise_outer_wall: precise,
                    seam: Seam::Aligned,
                    seam_gap: gap,
                    ..WallSettings::default()
                },
            )
        };
        let (full, trimmed) = (simulate(0.), simulate(10.));
        assert_eq!(trimmed.layers().len(), 10);
        for (z, (a, b)) in full.layers().iter().zip(trimmed.layers()).enumerate() {
            let expected = if z == 0 { base } else { above };
            let mut closed = a.moves.iter().filter(|m| m.extrude).skip_while(|m| !m.seam);
            let mut open = b.moves.iter().filter(|m| m.extrude).skip_while(|m| !m.seam);
            for edge in 0..4 {
                let (x, y) = (closed.next().unwrap(), open.next().unwrap());
                assert_eq!(x.from, y.from);
                assert_eq!(x.width, y.width);
                if edge == 0 {
                    assert!(
                        (x.from[0] - 40. - expected[0]).hypot(x.from[1] - 40. - expected[1])
                            < 0.001,
                        "width {width}, layer {z}, start {:?}",
                        x.from
                    );
                }
                if edge == 3 {
                    assert!(((x.to[0] - y.to[0]).hypot(x.to[1] - y.to[1]) - 0.04).abs() < 1e-6);
                } else {
                    assert_eq!(x.to, y.to);
                }
            }
        }
    }
}

#[test]
fn displaced_hub_follows_the_last_cap_entering_the_sweep() {
    // Loop contacts from OrcaSlicer 2.5.4, relative to the arm axes.
    // The sweep switches sides between each pair of nearby angles.
    for (angle, shift, contact) in [
        (38.87_f64, 1.4, [0.22291, 0.17967]),
        (38.88, 1.4, [0.21051, 0.15844]),
        (50.05, -1.4, [0.18384, 0.21948]),
        (50.06, -1.4, [0.17580, 0.19625]),
    ] {
        let mesh = branched_rib(true, 0.6125, 0.6125, angle, shift);
        let job = configured(
            &mesh,
            WallSettings {
                seam: Seam::Aligned,
                seam_gap: 11.,
                ..WallSettings::default()
            },
        );
        let (s, c) = angle.to_radians().sin_cos();
        let x = 40. + shift * c + contact[0];
        let y = 40. + shift * s + contact[1];
        for layer in job.layers() {
            let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(moves.len(), 8);
            let start = moves.iter().position(|m| m.seam).unwrap();
            let ring = &moves[start..start + 4];
            assert!(
                ring.iter()
                    .any(|m| (m.from[0] - x).hypot(m.from[1] - y) < 0.001),
                "{angle} {shift}"
            );
        }
    }
}

#[test]
fn shared_spokes_keep_the_base_and_upper_layer_contacts_separate() {
    // Relative to the crossing of the axes. The clipping pass reverses
    // the open paths above the first layer in OrcaSlicer 2.5.4.
    for (width, angle, shift, base, above) in [
        (0.616, 12., 0., [0.2859, 0.0608], [-0.2593, -0.0551]),
        (0.577, 11., 0., [0.2935, 0.057], [-0.2621, -0.051]),
        (0.611, 5., 0., [0.2827, 0.0247], [-0.2616, -0.0229]),
        (0.616, 66., 0., [-0.267, 0.1189], [0.2422, -0.1078]),
        (0.553, 12., 0., [-0.2276, -0.0484], [0.2495, 0.053]),
        (0.627, 37., 0., [0.1549, -0.2221], [0.2484, 0.1872]),
        (0.613, 15., 0., [0.2774, 0.0743], [0.2774, 0.0743]),
        (0.566, 75., 0., [-0.2526, 0.0677], [-0.2526, 0.0677]),
        (0.621, 15., 0., [0.2906, 0.0779], [-0.2585, -0.0693]),
        (0.613, 0., -2.5, [-0.2872, 0.], [0.2636, 0.]),
        (0.566, 0., -2.5, [-0.2615, 0.], [0.2615, 0.]),
    ] {
        let mesh = branched_rib(true, width, width, angle, shift);
        for position in [[10., 10.], [13.75, 21.5]] {
            let job = Job::prepare_configured(
                &mesh,
                Settings {
                    position,
                    ..SETTINGS
                },
                Process::default(),
                WallSettings {
                    precise_outer_wall: width > 0.6,
                    seam: Seam::Aligned,
                    seam_gap: 10.,
                    ..WallSettings::default()
                },
            )
            .unwrap();
            assert_eq!(job.layers().len(), 10);
            for (z, layer) in job.layers().iter().enumerate() {
                let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
                assert_eq!(moves.len(), 8);
                let idx = moves.iter().position(|m| m.seam).unwrap();
                let p = moves[idx].from;
                let q = moves[idx + 3].to;
                let [x, y] = if z == 0 { base } else { above };
                assert!(
                    (p[0] - position[0] - 30. - shift - x).hypot(p[1] - position[1] - 30. - y)
                        < 0.001,
                    "{width} {angle} {position:?} layer {z} {p:?}"
                );
                assert!(((p[0] - q[0]).hypot(p[1] - q[1]) - 0.04).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn oblique_spokes_choose_the_next_tip_from_the_transition_end() {
    // OrcaSlicer 2.5.4. The two vertical caps before rotation are
    // equidistant from the intersection, even on an offset cross.
    for (width, angle, shift, base, above) in [
        (0.6125, 38.0, 1.4, [0.2256, 0.1763], [-0.2075, -0.162]),
        (0.6125, 41.0, -1.4, [0.216, 0.1878], [-0.1988, -0.1727]),
        (0.6125, 38.85, 1.4, [0.223, 0.1796], [-0.2051, -0.1652]),
        (0.6125, 38.86, 1.4, [0.2229, 0.1796], [-0.2051, -0.1652]),
        (0.6125, 50.04, -1.4, [-0.1691, -0.2018], [0.1839, 0.2194]),
        (0.62, 212., 1.65, [0.2536, 0.1585], [0.2536, 0.1585]),
        (0.57, 34.0, 1.85, [-0.2064, -0.1259], [0.2379, 0.1605]),
        (0.621, 34.0, -2.1, [0.2494, 0.1683], [-0.2219, -0.1496]),
        (0.61625, 208.0, -1.55, [0.2584, 0.1375], [-0.2342, -0.1244]),
    ] {
        let mesh = branched_rib(true, width, width, angle, shift);
        let job = configured(
            &mesh,
            WallSettings {
                precise_outer_wall: width > 0.6,
                seam: Seam::Aligned,
                seam_gap: 10.,
                ..WallSettings::default()
            },
        );
        let (sin, cos) = angle.to_radians().sin_cos();
        assert_eq!(job.layers().len(), 10);
        for (z, layer) in job.layers().iter().enumerate() {
            let paths: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(paths.len(), 8);
            let start = paths.iter().find(|m| m.seam).unwrap().from;
            let [x, y] = if z == 0 { base } else { above };
            let dx = start[0] - SETTINGS.position[0] - 30. - shift * cos;
            let dy = start[1] - SETTINGS.position[1] - 30. - shift * sin;
            assert!(
                (dx - x).hypot(dy - y) < 0.001,
                "{width} {angle} {shift} layer {z} {dx} {dy}"
            );
        }
    }
}

#[test]
fn extra_flank_vertices_keep_the_shared_seam_above_the_base() {
    // Measured from the intersection of the axes in OrcaSlicer 2.5.4.
    // The 45 degree case keeps the same shared hit on every layer.
    for (width, angle, shift, edges, base, above) in [
        (
            0.629,
            66.,
            -2.15,
            5,
            [-0.28728, 0.12791],
            [0.27325, -0.12166],
        ),
        (0.633, 15., 0., 6, [-0.08316, 0.31035], [0.31035, 0.08316]),
        (0.633, 45., 0., 6, [0.2272, 0.2272], [0.2272, 0.2272]),
        (0.636, 12., 0., 8, [-0.06787, 0.31929], [0.31928, 0.06787]),
        (
            0.636,
            115.,
            -1.3,
            8,
            [-0.13795, 0.29584],
            [0.29584, 0.13795],
        ),
        (
            0.649,
            315.75,
            0.,
            8,
            [-0.24971, 0.24326],
            [0.23678, -0.23066],
        ),
    ] {
        let mesh = branched_rib(true, width, width, angle, shift);
        let (sin, cos) = angle.to_radians().sin_cos();
        for gap in [5., 15.] {
            let job = configured(
                &mesh,
                WallSettings {
                    seam: Seam::Aligned,
                    seam_gap: gap,
                    ..WallSettings::default()
                },
            );
            assert_eq!(job.layers().len(), 10);
            for (z, layer) in job.layers().iter().enumerate() {
                let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
                assert_eq!(moves.len(), edges + 4);
                let first = moves.iter().position(|m| m.seam).unwrap();
                let p = moves[first].from;
                let q = moves[first + edges - 1].to;
                let [x, y] = if z == 0 { base } else { above };
                assert!(
                    (p[0] - 40. - shift * cos - x).hypot(p[1] - 40. - shift * sin - y) < 0.001,
                    "{width} {angle} {z} {p:?}"
                );
                assert!(((p[0] - q[0]).hypot(p[1] - q[1]) - 0.4 * gap / 100.).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn three_shared_contacts_preserve_the_original_corner_of_the_shorter_turn() {
    for (width, angle, shift, expected) in [
        (0.545, 47., -2.1, [-0.15623, -0.16754]),
        (0.548, 51., -2.1, [-0.14503, -0.17909]),
        (0.545, 132., 1.85, [-0.16798, 0.18656]),
        (0.54525, 134., 1.25, [-0.17447, 0.18067]),
        (0.54525, 144., 1.25, [0.14763, 0.2032]),
    ] {
        let mesh = branched_rib(true, width, width, angle, shift);
        let (sin, cos) = angle.to_radians().sin_cos();
        let job = configured(
            &mesh,
            WallSettings {
                precise_outer_wall: false,
                seam: Seam::Aligned,
                seam_gap: 9.,
                ..WallSettings::default()
            },
        );
        assert_eq!(job.layers().len(), 10);
        for layer in job.layers() {
            let p = layer.moves.iter().find(|m| m.seam).unwrap().from;
            assert!(
                (p[0] - 40. - shift * cos - expected[0])
                    .hypot(p[1] - 40. - shift * sin - expected[1])
                    < 0.001,
                "{width} {angle} {p:?}"
            );
        }
    }
}

#[test]
fn repeated_hub_switches_to_the_best_visible_vertex_without_splitting_a_bead() {
    // Match the triangle order in the OrcaSlicer fixture. The uniform
    // surface samples use cumulative area in file order.
    let half = 0.592 / 2.;
    let rim = [
        (-7., half),
        (-7., -half),
        (-half, -half),
        (-half, -7.),
        (half, -7.),
        (half, -half),
        (7., -half),
        (7., half),
        (half, half),
        (half, 7.),
        (-half, 7.),
        (-half, half),
    ];
    let rings = [0., 2.]
        .into_iter()
        .map(|z| rim.iter().map(|(x, y)| [30. + x, 30. + y, z]).collect())
        .collect();
    let mesh = support::from_faces(support::loft(rings, [30., 30.]));
    let job = configured(
        &mesh,
        WallSettings {
            precise_outer_wall: false,
            wall_transition_length: 125.,
            seam: Seam::Aligned,
            seam_gap: 0.,
            ..WallSettings::default()
        },
    );
    let a = [0.1830, 0.0974];
    let b = [0.0686, 0.2459];
    let c = [-0.1373, 0.1373];
    let expected = [a, a, b, b, b, a, a, c, c, c];
    assert_eq!(job.layers().len(), expected.len());
    for (layer, [x, y]) in job.layers().iter().zip(expected) {
        let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
        assert_eq!(moves.len(), 26);
        let start = moves.iter().find(|m| m.seam).unwrap().from;
        assert!(
            (start[0] - 40. - x).hypot(start[1] - 40. - y) < 0.001,
            "{start:?}"
        );
    }
}

#[test]
fn rotated_stitched_cross_uses_the_contact_of_the_preferred_arm() {
    // OrcaSlicer 2.5.4 positions relative to the crossing of the two axes.
    for (angle, shift, x, y) in [
        (12_f64, 0., -0.0522, 0.2456),
        (37., 0., -0.1829, -0.1379),
        (115., -1.3, -0.1061, 0.2275),
        (306., 2., -0.1854, -0.1347),
    ] {
        let mesh = branched_rib(true, 0.545, 0.545, angle, shift);
        let (s, c) = angle.to_radians().sin_cos();
        for gap in [5., 15.] {
            let job = configured(
                &mesh,
                WallSettings {
                    precise_outer_wall: false,
                    seam: Seam::Aligned,
                    seam_gap: gap,
                    ..WallSettings::default()
                },
            );
            assert_eq!(job.layers().len(), 10);
            for layer in job.layers() {
                let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
                assert_eq!(moves.len(), 10);
                let idx = moves.iter().position(|m| m.seam).unwrap();
                let p = moves[idx].from;
                let q = moves[idx + 3].to;
                assert!(
                    (p[0] - 40. - c * shift - x).hypot(p[1] - 40. - s * shift - y) < 0.001,
                    "{angle} {p:?}"
                );
                assert!(((p[0] - q[0]).hypot(p[1] - q[1]) - 0.004 * gap).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn stitched_turn_preserves_the_width_of_the_surviving_contact() {
    // At 68 degrees the two southern arms join. Moving the crossing
    // switches the widened leg from the exit to the approach.
    for (shift, wide, seam) in [(1.3, [0., -1.], [0., 1.]), (-1.6, [-1., 0.], [1., 0.])] {
        let angle = 68_f64;
        let mesh = branched_rib(true, 0.545, 0.545, angle, shift);
        let job = configured(
            &mesh,
            WallSettings {
                precise_outer_wall: false,
                ..WallSettings::default()
            },
        );
        let (s, c) = angle.to_radians().sin_cos();
        let local = |p: [f64; 2]| {
            let (x, y) = (p[0] - 40., p[1] - 40.);
            [c * x + s * y - shift, c * y - s * x]
        };
        for layer in job.layers() {
            let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(moves.len(), 10);
            let start = moves.iter().position(|m| m.seam).unwrap();
            let [x, y] = local(moves[start].from);
            assert!(
                (x - seam[0] * 0.25104).hypot(y - seam[1] * 0.25104) < 0.001,
                "{shift} {x} {y}"
            );
            let mut legs = 0;
            for m in moves {
                let [x, y] = local(m.from);
                let [u, v] = local(m.to);
                if (u - x).hypot(v - y) > 1. {
                    legs += 1;
                    let width = if (x + u) * wide[0] + (y + v) * wide[1] > 1. {
                        0.54692
                    } else {
                        0.545
                    };
                    assert!((m.width - width).abs() < 0.00002, "{shift} {width} {m:?}");
                }
            }
            assert_eq!(legs, 4);
        }
    }
}

#[test]
fn one_stitched_turn_leaves_two_competing_seam_contacts() {
    // At 68 degrees the free tips are north and east in local axes.
    // The base and subsequent layers can choose different contacts.
    for (shift, base, above) in [
        (1.3, [1., 0.], [0., 1.]),
        (-1.6, [1., 0.], [1., 0.]),
        (-2., [0., 1.], [1., 0.]),
        (0., [0., 1.], [0., 1.]),
    ] {
        let angle = 68_f64;
        let mesh = branched_rib(true, 0.548, 0.548, angle, shift);
        let (s, c) = angle.to_radians().sin_cos();
        for position in [[10., 10.], [14.5, 23.75]] {
            let job = Job::prepare_configured(
                &mesh,
                Settings {
                    position,
                    ..SETTINGS
                },
                Process::default(),
                WallSettings {
                    precise_outer_wall: false,
                    ..WallSettings::default()
                },
            )
            .unwrap();
            assert_eq!(job.layers().len(), 10);
            for (z, layer) in job.layers().iter().enumerate() {
                let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
                assert_eq!(moves.len(), 9);
                let start = moves.iter().position(|m| m.seam).unwrap();
                let p = moves[start].from;
                let (x, y) = (p[0] - position[0] - 30., p[1] - position[1] - 30.);
                let [u, v] = if z == 0 { base } else { above };
                assert!(
                    (c * x + s * y - shift - u * 0.25254).hypot(c * y - s * x - v * 0.25254)
                        < 0.001,
                    "{shift} {position:?} {z} {p:?}"
                );
            }
        }
    }
}

#[test]
fn axis_aligned_partial_contacts_keep_the_left_seam() {
    for (width, angle, shift, transition, gap, radius) in [
        (0.556, 0_f64, 0., 90., 10., 0.2565),
        (0.54575, 270., 1.65, 100., 6., 0.2514),
    ] {
        let mesh = branched_rib(true, width, width, angle, shift);
        let job = configured(
            &mesh,
            WallSettings {
                precise_outer_wall: false,
                wall_transition_length: transition,
                seam_gap: gap,
                ..WallSettings::default()
            },
        );
        let (s, c) = angle.to_radians().sin_cos();
        assert_eq!(job.layers().len(), 10);
        for layer in job.layers() {
            let p = layer.moves.iter().find(|m| m.seam).unwrap().from;
            assert!(
                (p[0] - 40. - shift * c + radius).hypot(p[1] - 40. - shift * s) < 0.001,
                "{width} {p:?}"
            );
        }
    }
}

#[test]
fn nearly_equal_stitched_arms_use_the_grid_angle_before_bed_placement() {
    // Measured on OrcaSlicer 2.5.4. Include both winners, the alternate
    // sweep quadrant and a pair of nearly coincident skeletal nodes.
    for (width, angle, gap, x, y) in [
        (0.547, 24., 10., -0.2101, -0.0935),
        (0.547, 27., 10., -0.2049, -0.1044),
        (0.549, 12., 10., -0.2259, -0.0480),
        (0.5475, 14., 8., -0.2234, -0.0557),
        (0.546, 3., 10., -0.0132, 0.2512),
        (0.546, 87., 10., -0.2512, 0.0132),
        (0.548, 30., 10., -0.1996, -0.1152),
        (0.545, 57., 10., 0.1367, 0.2105),
        (0.546, 6., 10., -0.0263, 0.2502),
        (0.5475, 101., 8., -0.0481, 0.2477),
        (0.54675, 88., 12., -0.2518, 0.0088),
        (0.54775, 26., 12., -0.2070, -0.1010),
    ] {
        let mesh = branched_rib(true, width, width, angle, 0.);
        for position in [[10., 10.], [21.25, 5.75]] {
            let job = Job::prepare_configured(
                &mesh,
                Settings {
                    position,
                    ..SETTINGS
                },
                Process::default(),
                WallSettings {
                    precise_outer_wall: false,
                    seam: Seam::Aligned,
                    seam_gap: gap,
                    ..WallSettings::default()
                },
            )
            .unwrap();
            assert_eq!(job.layers().len(), 10);
            for layer in job.layers() {
                let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
                assert_eq!(moves.len(), 10);
                let idx = moves.iter().position(|m| m.seam).unwrap();
                let p = moves[idx].from;
                let q = moves[idx + 3].to;
                assert!(
                    (p[0] - position[0] - 30. - x).hypot(p[1] - position[1] - 30. - y) < 0.001,
                    "{width} {angle} {position:?} {p:?}"
                );
                assert!(((p[0] - q[0]).hypot(p[1] - q[1]) - 0.004 * gap).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn small_junctions_follow_the_recess_even_when_the_mesh_is_translated() {
    let mesh = branched_rib(true, 0.6, 0.6, 0., 0.);
    for position in [[10., 10.], [21., 5.]] {
        let job = Job::prepare_configured(
            &mesh,
            Settings {
                position,
                ..SETTINGS
            },
            Process::default(),
            WallSettings {
                seam: Seam::Aligned,
                seam_gap: 10.,
                ..WallSettings::default()
            },
        )
        .unwrap();
        assert_eq!(job.layers().len(), 10);
        for layer in job.layers() {
            let starts: Vec<_> = layer.moves.iter().filter(|m| m.extrude && m.seam).collect();
            assert_eq!(starts.len(), 1);
            let p = starts[0].from;
            assert!(
                (p[0] - position[0] - 30.1437).hypot(p[1] - position[1] - 30.1437) < 0.001,
                "{p:?}"
            );
        }
    }
}

#[test]
fn transition_filter_controls_the_center_without_dropping_an_arm() {
    let mesh = branched_rib(true, 0.59, 0.59, 0., 0.);
    for (deviation, segments, loops) in [(25., 25, 1), (30., 4, 0)] {
        let job = configured(
            &mesh,
            WallSettings {
                wall_transition_filter_deviation: deviation,
                seam_gap: 0.,
                ..WallSettings::default()
            },
        );
        for layer in job.layers() {
            let paths: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(paths.len(), segments);
            assert_eq!(paths.iter().filter(|m| m.seam).count(), loops);
            assert_eq!(
                paths
                    .iter()
                    .filter(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) > 6.)
                    .count(),
                4
            );
        }
    }
}

#[test]
fn rotated_hub_subdivides_flow_before_extrusion_and_trims_only_the_loop() {
    for (angle, count) in [(0., 15), (45., 25), (315., 25)] {
        let mesh = branched_rib(true, 0.6, 0.6, angle, 0.);
        let simulate = |seam_gap| {
            configured(
                &mesh,
                WallSettings {
                    seam_gap,
                    ..WallSettings::default()
                },
            )
        };
        let full = simulate(0.);
        let trimmed = simulate(10.);
        for layer in full.layers() {
            let paths: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(paths.len(), count, "angle {angle}");
            assert!(paths.iter().all(|m| (0.4..0.56).contains(&m.width)));
            assert!(paths.iter().any(|m| (m.width - 0.44413).abs() < 0.001));
            assert_eq!(paths.iter().filter(|m| m.seam).count(), 1);
        }
        let removed = full.distance(Role::OuterWall) - trimmed.distance(Role::OuterWall);
        assert!((removed - 0.04 * full.layers().len() as f64).abs() < 0.001);
    }
}

#[test]
fn short_and_long_transitions_change_the_number_of_segments_in_the_hub() {
    let mesh = branched_rib(true, 0.59, 0.59, 0., 0.);
    for (length, count) in [(75., 38), (100., 25), (125., 9)] {
        let job = configured(
            &mesh,
            WallSettings {
                wall_transition_length: length,
                seam_gap: 0.,
                ..WallSettings::default()
            },
        );
        for layer in job.layers() {
            let lines: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(lines.len(), count);
            assert_eq!(lines.iter().filter(|m| m.seam).count(), 1);
            assert!(lines.iter().all(|m| m.width.is_finite()
                && m.width >= SETTINGS.height
                && (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) > 0.001));
        }
    }
}

#[test]
fn tilted_tees_keep_the_stem_ramp_when_approaching_the_contact() {
    for (width, angle, shift, peak) in [(0.555, 43., 0.85, 0.62937), (0.539, 38., 1.9, 0.60937)] {
        let mesh = branched_rib(false, width, width, angle, shift);
        let job = configured(&mesh, WallSettings::default());
        for layer in job.layers() {
            let beads: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(beads.len(), 11, "{angle} {beads:?}");
            assert_eq!(
                beads
                    .iter()
                    .filter(|m| (m.width - peak).abs() < 0.001)
                    .count(),
                3
            );
        }
    }
}

#[test]
fn tee_stems_keep_the_tangent_disk_on_entry_and_exit() {
    for (width, angle, shift, count, peak) in [
        (0.495, 0., -2.5, 11, 0.55437),
        (0.495, 244., -1.5, 11, 0.55437),
        (0.447, 82., 2.1, 9, 0.49437),
        (0.374, 38., 1.9, 5, 0.40312),
    ] {
        let mesh = branched_rib(false, width, width, angle, shift);
        let job = configured(&mesh, WallSettings::default());
        for layer in job.layers() {
            let beads: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(beads.len(), count, "{angle} {beads:?}");
            assert_eq!(
                beads
                    .iter()
                    .filter(|m| (m.width - peak).abs() < 0.0001)
                    .count(),
                3,
                "each arm reaches the disk at {angle} degrees"
            );
        }
    }
}

#[test]
fn tee_exit_splits_only_above_the_integer_flow_step() {
    // At nominally the same 0.05 mm change, one grid contact needs
    // an intermediate width and another fits exactly in one step.
    for (angle, shift, count, split) in [
        (235., -1.3, 7, true),
        (279., 1., 6, false),
        (311.5, 1.75, 6, false),
    ] {
        let mesh = branched_rib(false, 0.54, 0.49, angle, shift);
        let job = configured(&mesh, WallSettings::default());
        for layer in job.layers() {
            let beads: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(beads.len(), count, "{angle} {beads:?}");
            assert_eq!(
                beads.iter().any(|m| (m.width - 0.47208).abs() < 0.0001),
                split
            );
        }
    }
}

#[test]
fn longer_bar_can_reverse_the_tee_stem_traversal() {
    let mesh = branched_rib(false, 0.5, 0.45, 314., -2.14);
    let job = configured(&mesh, WallSettings::default());
    for layer in job.layers() {
        let beads: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
        assert_eq!(beads.len(), 10);
        assert!(beads.iter().any(|m| (m.width - 0.45043).abs() < 0.0001));
        assert_eq!(
            beads
                .iter()
                .filter(|m| (m.width - 0.53712).abs() < 0.0001)
                .count(),
            3
        );
    }
}

#[test]
fn closing_radius_changes_the_grid_contact_before_tee_simplification() {
    let mesh = branched_rib(false, 0.531, 0.481, 327.5, 1.72);
    for (radius, count) in [
        (None, 9),
        (Some(0.049), 9),
        (Some(0.), 10),
        (Some(0.025), 10),
    ] {
        let mut motion = orca_rust_core::profile::Motion::default();
        motion.dimensions.slicing.closing_radius = radius;
        let job = Job::prepare_profile(
            &mesh,
            SETTINGS,
            Process::default(),
            WallSettings::default(),
            motion,
        )
        .unwrap();
        for layer in job.layers() {
            assert_eq!(
                layer.moves.iter().filter(|m| m.extrude).count(),
                count,
                "{radius:?}"
            );
        }
    }
}

#[test]
fn closing_the_cross_keeps_the_two_short_contacts_for_both_profiles() {
    let mesh = branched_rib(true, 0.541, 0.541, 213.5, 0.67);
    for (angle, minimum) in [(14., 85.), (22., 87.)] {
        let options = WallSettings {
            wall_transition_angle: angle,
            min_bead_width: minimum,
            initial_layer_min_bead_width: minimum,
            ..WallSettings::default()
        };
        let job = configured(&mesh, options);
        for layer in job.layers() {
            let beads: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(beads.len(), 18, "{angle}");
            assert!(beads.iter().any(|m| m.width > 0.65));
        }
    }
}

#[test]
fn tee_transition_sample_obeys_the_configured_angle() {
    let mesh = branched_rib(false, 0.395, 0.395, 121., -1.55);
    let job = configured(
        &mesh,
        WallSettings {
            wall_transition_angle: 18.,
            ..WallSettings::default()
        },
    );
    for layer in job.layers() {
        let beads: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
        assert_eq!(beads.len(), 5);
        assert_eq!(
            beads
                .iter()
                .filter(|m| (m.width - 0.42937).abs() < 0.0001)
                .count(),
            3
        );
    }
}

#[test]
fn grid_contacts_keep_both_arm_pairs_after_bed_translation() {
    for (width, angle, shift, count) in [
        (0.386, 78., 1.15, 9),
        (0.4205, 37.9, 0.825, 8),
        (0.425, 41., 0.85, 9),
        (0.425, 315., -1.56, 9),
        (0.527, 45., -0.5, 11),
        (0.529, 43.5, 0.85, 11),
        (0.535, 43., 0.85, 17),
        (0.399, 45., 0., 13),
        (0.495, 114., 1.25, 4),
        (0.535, 305., 2.25, 18),
        (0.538, 97., -1.6, 4),
        (0.555, 133., 0.75, 11),
    ] {
        let mesh = branched_rib(true, width, width, angle, shift);
        for position in [[0., 0.], [10., 10.], [52.125, 41.25]] {
            let job = Job::prepare_configured(
                &mesh,
                Settings {
                    position,
                    ..SETTINGS
                },
                Process::default(),
                WallSettings::default(),
            )
            .unwrap();
            for layer in job.layers() {
                let moves: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
                assert_eq!(moves.len(), count, "{width} {angle} {position:?}");
                assert!(moves.iter().all(|m| m.role == Role::OuterWall && !m.seam));
                let widest = moves.iter().map(|m| m.width).fold(0., f64::max);
                let correction = 0.2 * (1. - std::f64::consts::FRAC_PI_4);
                let flat = (width - 2. * correction).max(0.34);
                let expected = if count == 4 {
                    flat
                } else {
                    (width - 2. * correction) * std::f64::consts::SQRT_2
                };
                assert!(
                    (widest - expected - correction).abs() < 0.001,
                    "{width} {angle} {widest}"
                );
            }
        }
    }
}

#[test]
fn projected_transition_mark_tracks_the_requested_angle() {
    let mesh = branched_rib(true, 0.46, 0.46, 267., -2.25);
    for (angle, count) in [(6., 17), (19., 16)] {
        let job = configured(
            &mesh,
            WallSettings {
                wall_transition_angle: angle,
                ..WallSettings::default()
            },
        );
        for layer in job.layers() {
            assert_eq!(layer.moves.iter().filter(|m| m.extrude).count(), count);
        }
    }
}

#[test]
fn centered_grid_preserves_half_unit_contacts_with_custom_angles() {
    let mesh = branched_rib(true, 0.505, 0.505, 87., -1.85);
    for angle in [6., 19.] {
        let job = configured(
            &mesh,
            WallSettings {
                wall_transition_angle: angle,
                ..WallSettings::default()
            },
        );
        for layer in job.layers() {
            let beads: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(beads.len(), 17);
            assert_eq!(
                beads
                    .iter()
                    .filter(|m| (m.width - 0.63570).abs() < 0.001)
                    .count(),
                4
            );
        }
    }
}

#[test]
fn local_width_change_preserves_the_paired_frame_transition() {
    let mut mesh = stock(2., true);
    mesh.set_layer_ranges(vec![
        "0.2,1.4,0.15,wall_loops=2,outer_wall_line_width=0.46,inner_wall_line_width=0.42"
            .parse()
            .unwrap(),
    ])
    .unwrap();
    let job = Job::prepare_configured(
        &mesh,
        SETTINGS,
        Process {
            walls: 1,
            top: 0,
            bottom: 0,
            density: 0,
            ..Default::default()
        },
        WallSettings {
            seam_gap: 0.,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(job.layers().len(), 12);
    for (i, layer) in job.layers().iter().enumerate() {
        let inner: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::InnerWall)
            .collect();
        if !(1..=8).contains(&i) {
            assert!(inner.is_empty());
            continue;
        }
        assert_eq!(inner.len(), 82);
        let seams = layer
            .moves
            .iter()
            .filter(|m| m.seam)
            .map(|m| m.role)
            .collect::<Vec<_>>();
        assert_eq!(
            seams,
            [
                Role::InnerWall,
                Role::InnerWall,
                Role::OuterWall,
                Role::OuterWall
            ]
        );
        assert_eq!(
            inner
                .iter()
                .filter(|m| (m.width - 0.579523).abs() < 0.000002)
                .count(),
            2
        );
        let total: f64 = inner
            .iter()
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum();
        assert!((total - 47.20988).abs() < 0.002, "{total}");
    }
}

fn hollow_frame(span: f64, walls: u8, options: WallSettings) -> Job {
    Job::prepare_configured(
        &stock_inner(2., Some(span)),
        SETTINGS,
        Process {
            walls,
            density: 0,
            top: 0,
            bottom: 0,
            ..Process::default()
        },
        options,
    )
    .unwrap()
}

#[test]
fn aligned_outer_pair_follows_the_bore_sweep_only_on_ties() {
    // OrcaSlicer 2.5.4, one Arachne loop at 0.4 mm, 8 mm square.
    // The thin chamfer starts at the cut itself. The wider ramp wins
    // two vertices after it. With three open tips the opposite corner
    // has a better score and must still win.
    for (span, expected) in [
        (0.8, [10.600, 10.757]),
        (1.1185, [10.877, 10.877]),
        (1.14, [17.106, 17.106]),
    ] {
        let job = hollow_frame(
            span,
            1,
            WallSettings {
                seam_gap: 0.,
                ..WallSettings::default()
            },
        );
        assert_eq!(job.layers().len(), 10);
        for layer in job.layers() {
            let seams: Vec<_> = layer.moves.iter().filter(|m| m.seam).collect();
            assert_eq!(seams.len(), 2);
            let start = seams
                .iter()
                .find(|m| m.from.iter().all(|v| (v - 14.).abs() < 3.5))
                .unwrap()
                .from;
            assert!(
                (start[0] - expected[0]).hypot(start[1] - expected[1]) < 0.002,
                "{span}: {start:?}"
            );
        }
    }
}

#[test]
fn classic_recovers_the_space_between_requested_walls_even_without_infill() {
    for clockwise in [false, true] {
        for sequence in [
            Sequence::InnerOuter,
            Sequence::OuterInner,
            Sequence::InnerOuterInner,
        ] {
            let options = WallSettings {
                clockwise,
                sequence,
                ..WallSettings::classic()
            };
            let pair = hollow_frame(2., 2, options);
            let triple = hollow_frame(2., 3, options);
            assert_eq!(pair.distance(Role::Gap), 0.);
            for role in [Role::OuterWall, Role::InnerWall] {
                assert!((pair.distance(role) - triple.distance(role)).abs() < 1e-5);
            }
            for (index, layer) in triple.layers().iter().enumerate() {
                let gaps: Vec<_> = layer.moves.iter().filter(|m| m.role == Role::Gap).collect();
                let precise = sequence == Sequence::InnerOuter;
                let inside_last = sequence == Sequence::OuterInner
                    || (sequence == Sequence::InnerOuterInner && index > 0);
                assert_eq!(gaps.len(), 17 + usize::from(inside_last));
                assert_eq!(gaps[0].from, gaps.last().unwrap().to);
                let mut widths: Vec<_> = gaps.iter().map(|m| m.width).collect();
                widths.sort_by(f64::total_cmp);
                let (flat, peak) = if precise {
                    (0.485841, 0.542836)
                } else {
                    (0.571683, 0.639725)
                };
                assert!((widths[0] - flat).abs() < 4e-6);
                assert!((widths.last().unwrap() - peak).abs() < 4e-6);
            }
        }
    }
}

#[test]
fn classic_rejects_overlapping_inner_loops_even_when_gap_fill_is_filtered() {
    let opts = WallSettings::classic();
    let pair = hollow_frame(2., 2, opts);
    for o in [
        WallSettings {
            gap_fill: false,
            ..opts
        },
        WallSettings {
            filter_out_gap_fill: 24.,
            ..opts
        },
    ] {
        let job = hollow_frame(2., 3, o);
        assert_eq!(job.distance(Role::Gap), 0.);
        assert!((job.distance(Role::InnerWall) - pair.distance(Role::InnerWall)).abs() < 1e-5);
    }
    let wider = hollow_frame(2.2, 3, opts);
    assert_eq!(wider.distance(Role::Gap), 0.);
    assert!(wider.distance(Role::InnerWall) > 1.5 * pair.distance(Role::InnerWall));
}

#[test]
fn an_odd_arachne_wall_forks_at_the_corners_of_a_hollow_frame() {
    for clockwise in [true, false] {
        for sequence in [
            Sequence::InnerOuter,
            Sequence::OuterInner,
            Sequence::InnerOuterInner,
        ] {
            let options = WallSettings {
                clockwise,
                sequence,
                seam_gap: 0.,
                ..WallSettings::default()
            };
            let job = hollow_frame(2., 3, options);
            assert_eq!(job.distance(Role::Gap), 0.);
            let precise = sequence == Sequence::InnerOuter;
            let (flat, peak) = if precise {
                (0.528762, 0.543266)
            } else {
                (0.571684, 0.586512)
            };
            for layer in job.layers() {
                let beads: Vec<_> = layer
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::InnerWall && m.width > 0.41)
                    .collect();
                assert_eq!(
                    beads.len(),
                    if precise { 44 } else { 52 } + usize::from(!clockwise)
                );
                let straights: Vec<_> = beads
                    .iter()
                    .filter(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) > 3.)
                    .collect();
                assert_eq!(straights.len(), 4);
                assert!(straights.iter().all(|m| (m.width - flat).abs() < 4e-6));
                assert!(beads.iter().all(|m| m.width <= peak + 4e-6));
                assert!(beads.iter().any(|m| (m.width - peak).abs() < 4e-6));
                assert_eq!(beads.iter().filter(|m| m.seam).count(), 4);
            }
        }
    }
}

#[test]
fn hollow_taper_retains_the_gap_before_the_last_inner_loop() {
    let settings = WallSettings {
        sequence: Sequence::InnerOuter,
        ..WallSettings::classic()
    };
    let mesh = rib(0.9, 1.46);
    let slice = |walls| {
        Job::prepare_configured(
            &mesh,
            SETTINGS,
            Process {
                walls,
                density: 0,
                top: 0,
                bottom: 0,
                ..Process::default()
            },
            settings,
        )
        .unwrap()
    };
    assert_eq!(slice(1).distance(Role::Gap), 0.);
    let job = slice(2);
    let filled = classic_taper(0.9, 1.46, 2, 0.);
    assert!(job.distance(Role::Gap) > 0.);
    for role in [Role::OuterWall, Role::InnerWall, Role::Gap] {
        assert!((job.distance(role) - filled.distance(role)).abs() < 1e-5);
    }
}

#[test]
fn the_middle_bead_uses_the_nominal_width_when_only_inner_walls_are_overridden() {
    let opts = WallSettings {
        inner_width: Some(0.42),
        seam_gap: 0.,
        ..WallSettings::default()
    };
    let implicit = hollow_frame(2., 3, opts);
    let explicit = hollow_frame(
        2.,
        3,
        WallSettings {
            outer_width: Some(SETTINGS.width),
            ..opts
        },
    );
    let widths = |job: &Job| {
        job.layers()[1]
            .moves
            .iter()
            .filter(|m| m.role == Role::InnerWall)
            .map(|m| m.width)
            .collect::<Vec<_>>()
    };
    assert_eq!(widths(&implicit), widths(&explicit));
    assert!(
        widths(&implicit)
            .iter()
            .any(|w| (w - 0.488762).abs() < 2e-6)
    );
}

#[test]
fn the_third_pair_follows_the_rounded_bore_when_the_sides_widen() {
    for (span, sequence, peak) in [
        (2.10, Sequence::OuterInner, 0.533771),
        (2.15, Sequence::InnerOuter, 0.537918),
    ] {
        let options = WallSettings {
            sequence,
            seam_gap: 0.,
            ..WallSettings::default()
        };
        let job = hollow_frame(span, 3, options);
        for layer in job.layers() {
            let inner: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| m.role == Role::InnerWall)
                .collect();
            assert_eq!(inner.iter().filter(|m| m.seam).count(), 4);
            assert!(inner.iter().any(|m| (m.width - peak).abs() < 4e-6));
            assert!(inner.iter().all(|m| m.width <= peak + 4e-6));
            assert_eq!(
                inner
                    .iter()
                    .filter(
                        |m| m.width < 0.37 && (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) > 3.
                    )
                    .count(),
                8
            );
        }
    }
}

#[test]
fn hollow_classic_slots_keep_the_center_bead_until_gap_speed_is_zero() {
    for (width, bead) in [(0.85, 0.09292), (0.9, 0.14292), (1.1, 0.34292)] {
        let mut mesh = rib(width, width);
        mesh.set_layer_ranges(vec!["0.4,1.2,0.2,gap_infill_speed=0".parse().unwrap()])
            .unwrap();
        let job = Job::prepare_configured(
            &mesh,
            SETTINGS,
            Process {
                density: 0,
                top: 0,
                bottom: 0,
                walls: 3,
                ..Process::default()
            },
            WallSettings {
                sequence: Sequence::InnerOuter,
                ..WallSettings::classic()
            },
        )
        .unwrap();
        for (i, l) in job.layers().iter().enumerate() {
            let gaps: Vec<_> = l
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::Gap)
                .collect();
            if (2..6).contains(&i) {
                assert!(gaps.is_empty());
            } else {
                assert_eq!(gaps.len(), 1);
                assert!((gaps[0].width - bead).abs() < 1e-5);
                assert!(((gaps[0].to[0] - gaps[0].from[0]).abs() - 14.2).abs() < 1e-5);
            }
        }
    }
}

#[test]
fn zero_transition_oblique_sweeps_enter_from_the_matching_flank() {
    // Signed first bottom stroke from OrcaSlicer 2.5.4.
    for (a, b, angle, length, loops, expected) in [
        (0.28, 2.35, 120., 20., 2, -0.4197),
        (0.85, 2.1, 235., 20., 2, 0.5869),
        (0.28, 2.8642, 135., 26., 3, -0.5136),
    ] {
        let job = pocket_profile(&rotated_rib_span(a, b, angle, length), loops, None);
        let mut moves = job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Bottom);
        let first = moves.next().unwrap();
        let link = moves.next().unwrap();
        let dx = first.to[0] - first.from[0];
        assert!((first.to[1] - first.from[1]).abs() < 1e-6);
        assert!(
            (dx - expected).abs() < 0.0005,
            "{angle}° {length} mm {first:?}"
        );
        assert!(dx * (link.to[0] - link.from[0]) > 0.);
    }
}

fn distributed_fork(angle: f64, detect: bool, precise: bool) -> Job {
    distributed_rib(angle, detect, precise, 4, 4, (0.28, 3.15))
}

fn distributed_rib(
    angle: f64,
    detect: bool,
    precise: bool,
    walls: u8,
    distribution: i32,
    widths: (f64, f64),
) -> Job {
    let mesh = rotated_rib(widths.0, widths.1, angle);
    arranged_taper(
        &mesh,
        detect,
        walls,
        WallSettings {
            wall_distribution_count: distribution,
            precise_outer_wall: precise,
            wall_transition_length: 0.,
            seam_gap: 0.,
            ..WallSettings::default()
        },
    )
}

fn arranged_taper(mesh: &Mesh, detect: bool, walls: u8, options: WallSettings) -> Job {
    let mut settings = SETTINGS;
    settings.volume.x = 200.;
    settings.volume.y = 200.;
    let mut motion = orca_rust_core::profile::Motion::default();
    motion.surface.external.detect_walls = detect;
    settings.position = motion.try_arranged_position(mesh, settings.volume).unwrap();
    Job::prepare_profile(
        mesh,
        settings,
        Process {
            walls,
            ..Process::default()
        },
        options,
        motion,
    )
    .unwrap()
}

#[test]
fn distributed_fork_checks_the_first_pair_even_when_deeper_beads_share_width() {
    // At 200° the first inner pair misses its preceding contact. The
    // adjacent taper still extends back to that contact at 190°.
    for (angle, extended) in [(190., true), (200., false)] {
        for detect in [false, true] {
            let job = distributed_fork(angle, detect, true);
            for (index, layer) in job.layers().iter().enumerate() {
                let count = |width: f64| {
                    layer
                        .moves
                        .iter()
                        .filter(|m| {
                            m.extrude
                                && m.role == Role::InnerWall
                                && (m.width - width).abs() < 0.00025
                        })
                        .count()
                };
                let clipped = detect && index > 0;
                let tip = clipped && !extended;
                assert_eq!(count(0.38292), usize::from(tip), "{angle}° layer {index}");
                assert_eq!(
                    count(0.65),
                    if extended {
                        4
                    } else if tip {
                        1
                    } else {
                        2
                    }
                );
                assert_eq!(count(0.38776), usize::from(clipped));
                assert_eq!(count(0.39751), 3 + usize::from(clipped));
            }
        }
    }
}

#[test]
fn distributed_fork_uses_inset_cap_order_for_every_inner_pair() {
    // On the 20 mm rib the cap projections first overlap near 265.32°
    // with precise outer walls. Reducing the inset shifts that threshold.
    for (angle, precise, clip) in [
        (260., true, true),
        (265.25, true, true),
        (265.25, false, false),
        (266., true, false),
    ] {
        let job = distributed_fork(angle, true, precise);
        let counts: Vec<_> = job
            .layers()
            .iter()
            .map(|layer| {
                layer
                    .moves
                    .iter()
                    .filter(|m| m.extrude && m.role == Role::InnerWall)
                    .count()
            })
            .collect();
        let delta = if clip { 3 } else { 0 };
        assert!(
            counts[1..].iter().all(|n| *n + delta == counts[0]),
            "{angle}° {precise} {counts:?}"
        );
    }
}

fn five_wall_sections(angle: f64, distribution: i32, station: f64) -> Vec<Vec<f64>> {
    let job = distributed_rib(angle, true, true, 5, distribution, (1.2, 3.8));
    inner_wall_sections(&job, angle, station)
}

fn inner_wall_sections(job: &Job, angle: f64, station: f64) -> Vec<Vec<f64>> {
    let (sin, cos) = angle.to_radians().sin_cos();
    let axis = |p: [f64; 2]| (p[0] - 100.) * cos + (p[1] - 100.) * sin;
    assert!(!job.layers().is_empty());
    job.layers()
        .iter()
        .map(|layer| {
            let mut widths: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| {
                    let (a, b) = (axis(m.from), axis(m.to));
                    m.extrude
                        && m.role == Role::InnerWall
                        && a.min(b) <= station
                        && station < a.max(b)
                })
                .map(|m| m.width)
                .collect();
            widths.sort_by(f64::total_cmp);
            widths
        })
        .collect()
}

#[test]
fn distributed_center_uses_the_second_integer_projection() {
    // At 157 degrees the ninth bead falls outside the node for two
    // distributions. A smaller spread or a rotated grid keeps it.
    for (angle, distribution, count) in [(157., 5, 6), (157., 8, 6), (157., 4, 7), (144., 5, 7)] {
        for widths in five_wall_sections(angle, distribution, 6.) {
            assert_eq!(
                widths.len(),
                count,
                "{angle}° spread {distribution}: {widths:?}"
            );
        }
    }
}

#[test]
fn distributed_center_extends_the_long_sides_of_a_short_link() {
    // The correction acts on just one side in the first case. Compare
    // both sides downstream, after interpolation of the new junction.
    for (angle, distribution, expected) in [
        (267., 4, [0.39280, 0.4, 0.4, 0.42403, 0.42647, 0.42647]),
        (
            269.,
            8,
            [0.38996, 0.38996, 0.41912, 0.41912, 0.41960, 0.41960],
        ),
    ] {
        for widths in five_wall_sections(angle, distribution, 8.) {
            assert_eq!(widths.len(), expected.len());
            for (width, reference) in widths.iter().zip(expected) {
                assert!((width - reference).abs() < 0.00025, "{angle}°: {widths:?}");
            }
        }
    }
}

fn check_fork_returns(job: &Job, angle: f64, expected: &[f64]) {
    let (sin, cos) = angle.to_radians().sin_cos();
    assert!(!job.layers().is_empty());
    for (index, layer) in job.layers().iter().enumerate() {
        // Count only short bases across the fork, excluding the wide cap.
        let mut widths: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| {
                let dx = m.to[0] - m.from[0];
                let dy = m.to[1] - m.from[1];
                m.extrude
                    && m.role == Role::InnerWall
                    && (dx * cos + dy * sin).abs() < 0.00025
                    && (0.32..0.35).contains(&dx.hypot(dy))
            })
            .map(|m| m.width)
            .collect();
        widths.sort_by(f64::total_cmp);
        assert_eq!(
            widths.len(),
            expected.len(),
            "{angle}° layer {index}: {widths:?}"
        );
        for (width, reference) in widths.iter().zip(expected) {
            assert!(
                (width - reference).abs() < 0.00025,
                "{angle}° layer {index}: {widths:?}"
            );
        }
    }
}

#[test]
fn fork_return_depends_on_both_simplification_limits() {
    let both = &[0.36976, 0.37432][..];
    for (widths, resolution, deviation, expected) in [
        ((0.75, 4.), 0.5, 0.026, both),
        ((0.75, 4.), 0.5, 0.027, &[]),
        ((1.2, 3.8), 0.16, 0.025, both),
        ((1.2, 3.8), 0.164, 0.025, &[0.37432]),
        ((1.2, 3.8), 0.17, 0.025, &[]),
    ] {
        let job = arranged_taper(
            &rotated_rib(widths.0, widths.1, 270.),
            true,
            5,
            WallSettings {
                wall_distribution_count: 4,
                wall_transition_length: 0.,
                seam_gap: 0.,
                wall_maximum_resolution: resolution,
                wall_maximum_deviation: deviation,
                ..WallSettings::default()
            },
        );
        check_fork_returns(&job, 270., expected);
    }
}

#[test]
fn fork_return_closes_at_the_requested_wall_limit() {
    // Only five pairs fit. When six are requested the fifth has no
    // infill marker, so it too retains its triangular return.
    for detect in [false, true] {
        let rib = |walls| distributed_rib(270., detect, true, walls, 4, (0.75, 4.));
        check_fork_returns(&rib(5), 270., &[0.36976, 0.37432]);
        check_fork_returns(&rib(6), 270., &[0.36976, 0.37432, 0.37432]);
    }
}

#[test]
fn fork_return_checks_the_integer_position_of_the_infill_marker() {
    // The marker is one grid unit beyond the radius at 268 degrees
    // and two at 252 degrees. Only the former closes the split.
    let rib = |angle| distributed_rib(angle, true, true, 5, 6, (0.75, 4.));
    check_fork_returns(&rib(268.), 268., &[0.3721, 0.3800]);
    check_fork_returns(&rib(252.), 252., &[0.3721, 0.3800, 0.38322]);
}

fn check_inner_section(job: &Job, angle: f64, station: f64, expected: &[f64]) {
    for widths in inner_wall_sections(job, angle, station) {
        assert_eq!(widths.len(), expected.len(), "{angle}°: {widths:?}");
        for (width, reference) in widths.iter().zip(expected) {
            assert!((width - reference).abs() < 0.00025, "{angle}°: {widths:?}");
        }
    }
}

#[test]
fn wide_end_preserves_the_start_width_when_the_closing_foot_is_removed() {
    // At 268° the inset caps overlap in X. At 252° the closure is
    // elsewhere, so the two flanks retain different approach widths.
    for (angle, station, expected) in [
        (268., 6.75, [0.39572, 0.39572]),
        (252., 6.35, [0.39572, 0.44285]),
    ] {
        let job = arranged_taper(
            &rotated_rib_span(0.75, 3.15, angle, 15.),
            true,
            4,
            WallSettings {
                wall_transition_length: 0.,
                wall_distribution_count: 5,
                seam_gap: 0.,
                ..WallSettings::default()
            },
        );
        check_inner_section(&job, angle, station, &expected);
    }
}

#[test]
fn wide_end_limits_displacement_from_both_ends_of_a_short_edge() {
    // The short edge fits under 0.5 mm but its extended approach
    // would move the foot past that limit.
    let job = arranged_taper(
        &rotated_rib_span(1.2, 3.8, 268., 16.),
        true,
        5,
        WallSettings {
            wall_transition_length: 0.,
            wall_distribution_count: 1,
            seam_gap: 0.,
            ..WallSettings::default()
        },
    );
    check_inner_section(&job, 268., 5.6, &[0.4, 0.4, 0.4, 0.4, 0.47588, 0.47588]);
}

#[test]
fn wide_end_snaps_only_the_higher_bead_count_to_the_cap() {
    // This small change in end width moves the tenth bead across
    // the 0.02 mm snap distance. Check the preceding pairs too.
    for (end, middle, inner) in [(3.8, 0.45613, 0.47276), (3.801, 0.42403, 0.42647)] {
        let job = distributed_rib(270., true, true, 5, 4, (1.1, end));
        check_inner_section(
            &job,
            270.,
            7.8,
            &[0.42287, 0.42287, middle, middle, inner, inner],
        );
        if end == 3.8 {
            assert!(job.layers().iter().all(|l| l.moves.iter().any(|m| {
                m.extrude
                    && m.role == Role::InnerWall
                    && (m.width - 0.37495).abs() < 0.00025
                    && (m.from[1] - 91.7873).abs() < 0.00025
                    && (m.to[1] - 91.7873).abs() < 0.00025
                    && ((m.to[0] - m.from[0]).abs() - 0.3312).abs() < 0.00025
            })));
        }
    }
}

#[test]
fn face_rows_clip_both_skins_to_the_inner_triangle() {
    // At 30° the last stroke needs a turn around the cap. At 75°
    // the bounding box alone would admit two extra bottom rows.
    for (angle, bottom_count, top_count, first, last) in
        [(30., 6, 6, 0.7276, 1.0095), (75., 11, 2, 0.2754, 0.6506)]
    {
        let job = pocket_profile(&rotated_rib_span(0.28, 3.15, angle, 16.), 3, None);
        let bottom: Vec<_> = job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Bottom)
            .collect();
        assert_eq!(bottom.len(), bottom_count, "{angle}°");
        assert!(bottom.windows(2).all(|pair| pair[0].to == pair[1].from));
        for (m, expected) in [(bottom[0], first), (bottom[bottom_count - 1], last)] {
            assert!((m.from[1] - m.to[1]).abs() < 1e-6);
            assert!(
                ((m.from[0] - m.to[0]).abs() - expected).abs() < 0.0005,
                "{m:?}"
            );
        }
        let top = job.layers()[9]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Top)
            .count();
        assert_eq!(top, top_count, "{angle}°");
    }
}

#[test]
fn face_rows_follow_the_flanks_for_equal_triangular_returns() {
    for (angle, first, last) in [
        (70., 0.2697, 0.7651),
        (110., -0.2697, -0.7651),
        (250., -0.7527, -0.2821),
    ] {
        let job = pocket_profile(&rotated_rib_span(0.28, 3.25, angle, 15.), 3, None);
        let bottom: Vec<_> = job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Bottom)
            .collect();
        assert_eq!(bottom.len(), 13);
        for (i, dx) in [(0, first), (12, last)] {
            assert!(
                (bottom[i].to[0] - bottom[i].from[0] - dx).abs() < 0.0005,
                "{:?}",
                bottom[i]
            );
        }
    }
}

#[test]
fn face_rows_extend_free_ends_on_separate_islands_without_linking_them() {
    // At 240° the first stroke is on the isolated island. One row
    // misses both islands before the connected sweep starts.
    let job = pocket_profile(&rotated_rib_span(1.25, 2.6942, 240., 26.), 3, None);
    let bottom: Vec<_> = job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::Bottom)
        .collect();
    assert_eq!(bottom.len(), 10);
    assert!((bottom[1].from[1] - bottom[0].to[1] - 0.763).abs() < 0.0005);
    assert!(
        bottom[1..]
            .windows(2)
            .all(|pair| pair[0].to == pair[1].from)
    );
    for (i, width) in [(0, 0.5198), (1, 0.3656), (9, 0.2467)] {
        let m = bottom[i];
        assert!((m.from[1] - m.to[1]).abs() < 1e-6);
        assert!(
            ((m.from[0] - m.to[0]).abs() - width).abs() < 0.0005,
            "{m:?}"
        );
    }
}

#[test]
fn arachne_uses_the_physical_thickness_of_rotated_ribs() {
    for rotation in [30., 45., -70.] {
        let mesh = rib(1.1, 1.1)
            .oriented(orca_rust_core::mesh::Pose {
                instance_z: rotation,
                ..Default::default()
            })
            .unwrap()
            .unwrap();
        let job = Job::prepare_with(
            &mesh,
            SETTINGS,
            Process {
                walls: 2,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(job.distance(Role::InnerWall), 0., "rotation {rotation}");
        assert!(job.distance(Role::OuterWall) > 250.);
        for m in job
            .layers()
            .iter()
            .flat_map(|l| &l.moves)
            .filter(|m| m.extrude)
        {
            assert_eq!(m.role, Role::OuterWall);
            assert!((m.width - 0.55).abs() < 1e-5);
        }
    }
}

#[test]
fn rotating_a_thin_tee_does_not_duplicate_the_stem() {
    for rotation in [0_f64, 33., 90.] {
        let perimeter = |span, options| {
            let job = configured(&branched_rib(false, 4., span, rotation, 0.), options);
            job.layers()[2]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::OuterWall)
                .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
                .sum::<f64>()
        };
        let classic = WallSettings::classic();
        assert!((perimeter(0.4, classic) - 34.4).abs() < 0.001);
        assert!((perimeter(0.45, classic) - 44.4).abs() < 0.001);
        let adaptive = WallSettings {
            seam_gap: 0.,
            ..WallSettings::default()
        };
        for span in [0.29, 0.52, 0.62] {
            let len = perimeter(span, adaptive);
            assert!((39.0..39.6).contains(&len), "{rotation} {span} {len}");
        }
    }
}

#[test]
fn inner_pair_on_a_thin_tee_consumes_the_rib_without_a_gap_or_raster() {
    let process = Process {
        walls: 2,
        top: 0,
        bottom: 0,
        density: 20,
        ..Process::default()
    };
    for (angle, span, bead) in [
        (0., 1.48, 0.38292),
        (33., 1.62, 0.45292),
        (90., 1.84, 0.56292),
    ] {
        let mesh = branched_rib(false, 4., span, angle, 0.);
        let job = Job::prepare_configured(
            &mesh,
            SETTINGS,
            process,
            WallSettings {
                seam_gap: 0.,
                ..WallSettings::default()
            },
        )
        .unwrap();
        let (sin, cos) = angle.to_radians().sin_cos();
        let moves = &job.layers()[3].moves;
        let mut walls = 0;
        for m in moves.iter().filter(|m| m.extrude) {
            let at = |p: [f64; 2]| (p[1] - 40.) * cos - (p[0] - 40.) * sin;
            if (at(m.from) - 4.) * (at(m.to) - 4.) >= 0. {
                continue;
            }
            if m.role == Role::OuterWall {
                continue;
            }
            assert_eq!(m.role, Role::InnerWall);
            assert!(
                (m.width - bead).abs() < 0.0001,
                "{angle} {span} {}",
                m.width
            );
            walls += 1;
        }
        assert_eq!(walls, 2);
        assert_eq!(job.distance(Role::Gap), 0.);
    }
}

fn classic_strip(width: f64, bend: bool, angle: f64, filter: f64, density: u8) -> Job {
    let (sin, cos) = angle.to_radians().sin_cos();
    let mut contour = vec![(0., 0.), (22., 0.), (22., width)];
    if bend {
        contour.extend([(width, width), (width, 8.), (0., 8.)]);
    } else {
        contour.push((0., width));
    }
    let rotate = |x: f64, y: f64| [x * cos - y * sin, x * sin + y * cos];
    let section = |z| {
        contour
            .iter()
            .map(|&(x, y)| {
                let [x, y] = rotate(x, y);
                [x, y, z]
            })
            .collect()
    };
    let mesh = support::from_faces(support::loft(
        vec![section(0.), section(2.)],
        rotate(1., 1.),
    ));
    Job::prepare_configured(
        &mesh,
        SETTINGS,
        Process {
            walls: 2,
            density,
            top: 0,
            bottom: 0,
            ..Process::default()
        },
        WallSettings {
            outer_width: Some(0.42),
            inner_width: Some(0.45),
            precise_outer_wall: true,
            sequence: Sequence::InnerOuter,
            filter_out_gap_fill: filter,
            ..WallSettings::classic()
        },
    )
    .unwrap()
}

#[test]
fn classic_last_offset_fills_straight_and_bent_slots_without_raster() {
    for angle in [0., 33., 90.] {
        for width in [1.9, 2.1, 2.3] {
            let bead = width - 2. * (0.42 + 0.45) + 0.4 * (1. - std::f64::consts::FRAC_PI_4);
            for bend in [false, true] {
                let job = classic_strip(width, bend, angle, 0., 15);
                for layer in job.layers() {
                    let gaps: Vec<_> = layer
                        .moves
                        .iter()
                        .filter(|m| m.extrude && m.role == Role::Gap)
                        .collect();
                    assert!(!gaps.is_empty(), "{width} {bend} {angle}");
                    assert!(
                        layer.moves.iter().filter(|m| m.extrude).all(|m| matches!(
                            m.role,
                            Role::InnerWall | Role::OuterWall | Role::Gap
                        ))
                    );
                    assert!(
                        (gaps[0].width - bead).abs() < 0.004,
                        "{width} {bend} {angle} {}",
                        gaps[0].width
                    );
                    if bend {
                        assert!(gaps.windows(2).all(|p| p[0].to == p[1].from));
                        if width > 2.2 {
                            assert!(gaps.iter().any(|m| m.width > bead + 0.05));
                        }
                    } else {
                        assert_eq!(gaps.len(), 1);
                    }
                }
            }
        }
    }
}

#[test]
fn classic_final_gap_checks_the_opening_density_and_full_path_length() {
    for bend in [false, true] {
        assert_eq!(classic_strip(2.4, bend, 0., 0., 15).distance(Role::Gap), 0.);
        assert_eq!(classic_strip(2.3, bend, 0., 0., 0).distance(Role::Gap), 0.);
        assert_eq!(
            classic_strip(2.3, bend, 0., 30., 15).distance(Role::Gap),
            0.
        );
    }
    assert!(classic_strip(2.3, true, 0., 24., 15).distance(Role::Gap) > 240.);
    assert_eq!(
        classic_strip(2.3, false, 0., 24., 15).distance(Role::Gap),
        0.
    );
}

#[test]
fn pointed_face_requires_a_crossing_of_the_inner_offset() {
    // A1 Standard, 37 degree rib and 45 degree bottom lines. A return
    // stroke near the tip would fit only inside the perimeter overlap.
    for (nozzle, width, foot, ramp, start, end, length, count) in [
        (0.6, 0.62, 0.075, 400., 1.14, 3.9, 18.6, 1),
        (0.4, 0.50, 0.1, 300., 0.84, 2.9, 14.4, 0),
    ] {
        let mut motion = orca_rust_core::profile::Motion::default();
        motion.dimensions.foot = foot;
        motion.surface.bottom_angle = Some(45.);
        motion.surface.face_overlap = 25.;
        let job = Job::prepare_profile(
            &rotated_rib_span(start, end, 37., length),
            Settings {
                width,
                height: nozzle * 0.5,
                ..SETTINGS
            },
            Process {
                walls: 2,
                ..Process::default()
            },
            WallSettings {
                nozzle,
                wall_transition_length: ramp,
                ..WallSettings::default()
            },
            motion,
        )
        .unwrap();
        let bottom: Vec<_> = job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Bottom)
            .collect();
        assert_eq!(bottom.len(), count, "{nozzle} {bottom:?}");
        if let [line] = bottom.as_slice() {
            let [x, y] = line.from;
            let [u, v] = line.to;
            assert!(((x - u).hypot(y - v) - 3.967).abs() < 0.02, "{line:?}");
            assert!((line.width - 0.731124).abs() < 0.001);
        }
    }
}

#[test]
fn compensated_rib_interpolates_the_outer_pair_inside_a_long_split() {
    // Before the first change of slope the fork still carries the width
    // of the middle bead. The two sides have begun to separate.
    for (nozzle, start, end, offset, expected_width) in [
        (0.6, -4.222, -2.369, 0.180, 0.800893),
        (0.8, -5.582, -3.212, 0.232, 1.07563),
    ] {
        let mut motion = orca_rust_core::profile::Motion::default();
        motion.dimensions.foot = 0.075;
        let job = Job::prepare_profile(
            &rotated_rib_span(0.7 * nozzle, 4.55 * nozzle, 0., 23. * nozzle),
            Settings {
                width: nozzle + 0.02,
                height: nozzle * 0.5,
                ..SETTINGS
            },
            Process {
                walls: 2,
                ..Process::default()
            },
            WallSettings {
                nozzle,
                wall_transition_length: 500.,
                ..WallSettings::default()
            },
            motion,
        )
        .unwrap();
        let x = 40. + start + 0.9 * (end - start);
        let hit = job.layers()[0].moves.iter().any(|m| {
            let [a, b] = m.from;
            let [c, d] = m.to;
            if !m.extrude
                || m.role != Role::OuterWall
                || a == c
                || !(a.min(c)..=a.max(c)).contains(&x)
            {
                return false;
            }
            let y = b + (d - b) * (x - a) / (c - a);
            ((y - 40.).abs() - 0.9 * offset).abs() < 0.01
                && (m.width - expected_width).abs() < 0.001
        });
        assert!(hit, "{nozzle}");
    }
}

#[test]
fn arachne_profile_accepts_long_transitions_and_wide_distribution() {
    let source = Profile::from_json(
        r#"{
        "wall_generator": "arachne",
        "wall_transition_length": "525%",
        "wall_transition_filter_deviation": "125%",
        "wall_distribution_count": "12"
    }"#,
    )
    .unwrap();
    let (mut settings, mut process, mut walls) =
        (SETTINGS, Process::default(), WallSettings::default());
    let (motion, ignored) = Profile::from_json(&source.json())
        .unwrap()
        .apply(&mut settings, &mut process, &mut walls)
        .unwrap();
    assert!(ignored.is_empty());
    assert_eq!(walls.wall_transition_length, 525.);
    assert_eq!(walls.wall_transition_filter_deviation, 125.);
    assert_eq!(walls.wall_distribution_count, 12);
    let mesh = rib(0.7, 2.8);
    let job = Job::prepare_profile(&mesh, settings, process, walls, motion).unwrap();
    assert!(job.distance(Role::OuterWall) > 0.);
    for invalid in [
        WallSettings {
            wall_transition_length: f64::INFINITY,
            ..walls
        },
        WallSettings {
            wall_transition_filter_deviation: -0.1,
            ..walls
        },
        WallSettings {
            wall_distribution_count: 0,
            ..walls
        },
    ] {
        assert!(Job::prepare_configured(&mesh, settings, process, invalid).is_err());
    }
}

#[test]
fn compensated_rib_uses_the_local_flank_width_on_the_small_nozzle() {
    // A1 Standard, 0.2 mm nozzle, 0.25 mm initial extrusion and
    // 0.075 mm compensation. Check the first shoulder after the fork.
    let mut motion = orca_rust_core::profile::Motion::default();
    motion.dimensions.foot = 0.075;
    let job = Job::prepare_profile(
        &rotated_rib_span(0.14, 0.91, 0., 4.6),
        Settings {
            width: 0.25,
            height: 0.1,
            ..SETTINGS
        },
        Process {
            walls: 2,
            ..Process::default()
        },
        WallSettings {
            nozzle: 0.2,
            wall_transition_length: 500.,
            ..WallSettings::default()
        },
        motion,
    )
    .unwrap();
    assert!(job.layers()[0].moves.iter().any(|m| {
        m.extrude
            && m.role == Role::OuterWall
            && (m.width - 0.249666).abs() < 0.002
            && [m.from, m.to]
                .into_iter()
                .any(|[x, y]| (x - 40.471).hypot(y - 39.875) < 0.025)
    }));
}

#[test]
fn arachne_minimum_width_accepts_zero_and_widening_above_150_percent() {
    // At 0% Orca leaves the spacing of the inset outline unchanged.
    let mesh = rib(0.30, 0.30);
    let loss = SETTINGS.height * (1. - std::f64::consts::FRAC_PI_4);
    for (first, later, widths) in [
        (0., 155., [0.30 - loss, 0.62 + loss]),
        (165., 0., [0.66 + loss, 0.30 - loss]),
        (0.5, 0.5, [0.30 - loss; 2]),
    ] {
        let options = WallSettings {
            initial_layer_min_bead_width: first,
            min_bead_width: later,
            ..WallSettings::default()
        };
        let job = configured(&mesh, options);
        for (i, layer) in job.layers().iter().enumerate() {
            let beads: Vec<_> = layer.moves.iter().filter(|m| m.extrude).collect();
            assert_eq!(beads.len(), 1);
            assert!(
                (beads[0].width - widths[i.min(1)]).abs() < 1e-5,
                "{first} {later} {i} {beads:?}"
            );
        }
    }
}

#[test]
fn arachne_minimum_feature_above_one_nozzle_filters_the_inset_rib() {
    let opts = WallSettings {
        min_feature_size: 115.,
        ..WallSettings::default()
    };
    let thin = rib(0.51, 0.51);
    assert!(Job::prepare_configured(&thin, SETTINGS, Process::default(), opts).is_err());
    let thick = rib(0.56, 0.56);
    assert!(configured(&thick, opts).distance(Role::OuterWall) > 0.);
}

#[test]
fn arachne_profile_preserves_large_distribution_and_minimums() {
    let source = Profile::from_json(
        r#"{
        "wall_generator": "arachne",
        "min_feature_size": "110%",
        "initial_layer_min_bead_width": "0%",
        "min_bead_width": "160%",
        "wall_distribution_count": "1024"
    }"#,
    )
    .unwrap();
    let (mut settings, mut process, mut walls) =
        (SETTINGS, Process::default(), WallSettings::default());
    let (motion, ignored) = Profile::from_json(&source.json())
        .unwrap()
        .apply(&mut settings, &mut process, &mut walls)
        .unwrap();
    assert!(ignored.is_empty());
    assert_eq!(walls.wall_distribution_count, 1024);
    assert_eq!(walls.min_feature_size, 110.);
    assert_eq!(walls.initial_layer_min_bead_width, 0.);
    assert_eq!(walls.min_bead_width, 160.);
    let mesh = rib(0.65, 3.);
    let job = Job::prepare_profile(&mesh, settings, process, walls, motion).unwrap();
    assert!(job.distance(Role::OuterWall) > 0.);
    for invalid in [
        WallSettings {
            wall_distribution_count: -1,
            ..walls
        },
        WallSettings {
            min_feature_size: -0.5,
            ..walls
        },
        WallSettings {
            min_bead_width: f64::NAN,
            ..walls
        },
        WallSettings {
            initial_layer_min_bead_width: f64::INFINITY,
            ..walls
        },
        WallSettings {
            min_bead_width: 1e30,
            ..walls
        },
    ] {
        assert!(Job::prepare_configured(&mesh, settings, process, invalid).is_err());
    }
    let mut invalid = source;
    invalid.put("wall_distribution_count", "2147483648");
    assert!(
        invalid
            .apply(&mut settings, &mut process, &mut walls)
            .is_err()
    );
}

#[test]
fn arachne_zero_floor_preserves_positive_flow_below_layer_height() {
    // Measured on A1 Standard with a 0.4 mm nozzle, 0.2 mm layers,
    // a 0.5 mm first layer line width and no foot compensation.
    let first = |mesh: &Mesh| {
        Job::prepare_configured(
            mesh,
            Settings {
                width: 0.5,
                ..SETTINGS
            },
            Process {
                walls: 2,
                ..Process::default()
            },
            WallSettings {
                initial_layer_min_bead_width: 0.,
                ..WallSettings::default()
            },
        )
        .unwrap()
    };
    let straight = first(&rib(0.20, 0.20));
    let line = straight.layers()[0]
        .moves
        .iter()
        .find(|m| m.extrude)
        .unwrap();
    assert!((line.width - 0.15708).abs() < 0.00002, "{line:?}");
    let tapered = first(&rotated_rib_span(0.32, 1.68, 0., 11.2));
    let inner = tapered.layers()[0]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::InnerWall);
    let loss = SETTINGS.height * (1. - std::f64::consts::FRAC_PI_4);
    let minimum = inner.map(|m| m.width).fold(f64::INFINITY, f64::min);
    assert!(
        minimum > loss && (minimum - 0.09337).abs() < 0.0001,
        "{minimum}"
    );
}

#[test]
fn arachne_filters_each_rotated_island_after_the_outer_inset() {
    // At 25% of 0.4 mm, the 0.1 mm feature cutoff applies after
    // subtracting 0.04292 mm (regular) or 0.08584 mm (precise).
    for angle in [0_f64, 37.] {
        let (sin, cos) = angle.to_radians().sin_cos();
        let mut faces = Vec::new();
        for (i, width) in [0.092, 0.108, 0.132, 0.15, 0.172, 0.188, 0.204, 0.24, 0.32]
            .into_iter()
            .enumerate()
        {
            let offset = 2. * i as f64;
            let rib = rotated_rib_span(width, width, angle, 12.);
            faces.extend(
                rib.triangles()
                    .iter()
                    .map(|t| t.map(|[x, y, z]| [x - offset * sin, y + offset * cos, z])),
            );
        }
        let mesh = support::from_faces(faces);
        for (precise_outer_wall, expected) in [(true, 4), (false, 6)] {
            let job = configured(
                &mesh,
                WallSettings {
                    precise_outer_wall,
                    ..WallSettings::default()
                },
            );
            for layer in job.layers() {
                let paths = layer
                    .moves
                    .iter()
                    .filter(|m| m.extrude && m.role == Role::OuterWall)
                    .count();
                assert_eq!(paths, expected, "{angle}° precise={precise_outer_wall}");
            }
        }
    }
}

#[test]
fn arachne_short_caps_keep_the_pair_width_after_stl_rounding() {
    // At 100 mm in single precision the two ends of the same cap
    // can shift by several microns relative to the long sides.
    let (sin, cos) = 37_f64.to_radians().sin_cos();
    let mut faces = Vec::new();
    for (offset, width) in [(-1., 0.335), (3., 0.38)] {
        let at = |x: f64, y: f64, z: f64| {
            [
                100. + x * cos - (offset + y) * sin,
                100. + x * sin + (offset + y) * cos,
                z,
            ]
        };
        let h = width * 0.5;
        let rings =
            [0., 1.].map(|z| vec![at(-3., -h, z), at(3., -h, z), at(3., h, z), at(-3., h, z)]);
        faces.extend(support::loft(
            rings.into(),
            [100. - offset * sin, 100. + offset * cos],
        ));
    }
    let job = Job::prepare_configured(
        &support::from_faces(faces),
        Settings {
            height: 0.1,
            width: 0.25,
            position: [-60., -60.],
            ..SETTINGS
        },
        Process {
            walls: 2,
            ..Process::default()
        },
        WallSettings {
            nozzle: 0.2,
            precise_outer_wall: false,
            min_feature_size: 155.,
            ..WallSettings::default()
        },
    )
    .unwrap();
    let mut widths: Vec<_> = job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.extrude)
        .map(|m| m.width)
        .collect();
    widths.sort_by(f64::total_cmp);
    assert_eq!(widths.len(), 8);
    for (group, expected) in widths.chunks_exact(4).zip([0.17823, 0.20073]) {
        assert!(
            group.iter().all(|w| (w - expected).abs() < 0.00002),
            "{widths:?}"
        );
    }
}

fn a1_distributed_section(
    angle: f64,
    distribution: i32,
    ramp: f64,
    [length, narrow, wide]: [f64; 3],
) -> Job {
    let x = 0.5 * length;
    let (sin, cos) = angle.to_radians().sin_cos();
    let at = |x: f64, y: f64, z: f64| [100. + x * cos - y * sin, 100. + x * sin + y * cos, z];
    let rings = [0., 1.2].map(|z| {
        vec![
            at(-x, -narrow * 0.5, z),
            at(x, -wide * 0.5, z),
            at(x, wide * 0.5, z),
            at(-x, narrow * 0.5, z),
        ]
    });
    let mesh = support::from_faces(support::loft(rings.into(), [100., 100.]));
    Job::prepare_configured(
        &mesh,
        Settings {
            volume: Volume {
                x: 256.,
                y: 256.,
                z: 256.,
            },
            position: [0., 0.],
            width: 0.82,
            height: 0.4,
        },
        Process {
            walls: 5,
            ..Process::default()
        },
        WallSettings {
            nozzle: 0.8,
            wall_distribution_count: distribution,
            wall_transition_length: ramp,
            ..WallSettings::default()
        },
    )
    .unwrap()
}

#[test]
fn positive_ramp_tests_the_integer_contact_of_the_seventh_bead() {
    // OrcaSlicer 2.5.4, A1 Standard 0.8, 34.4 mm taper. On the
    // horizontal rib the center of the 7th bead can be two grid units
    // beyond its node. The four flanking inner lines remain printable.
    for (angle, distribution, count) in [
        (0., 4, 4),
        (0., 256, 4),
        (0., 1024, 4),
        (0., 8, 5),
        (37., 4, 5),
        (115., 4, 5),
        (225., 4, 5),
    ] {
        let job = a1_distributed_section(angle, distribution, 100., [34.4, 1.12, 6.24]);
        for widths in inner_wall_sections(&job, angle, 12.) {
            assert_eq!(widths.len(), count, "{angle} {distribution} {widths:?}");
        }
        for widths in inner_wall_sections(&job, angle, 2.) {
            assert_eq!(widths.len(), 3);
        }
    }
}

#[test]
fn positive_ramp_length_moves_the_center_contact() {
    for length in [50., 175.] {
        let job = a1_distributed_section(0., 4, length, [34.4, 1.12, 6.24]);
        for widths in inner_wall_sections(&job, 0., 12.) {
            assert_eq!(widths.len(), 5);
        }
    }
}

#[test]
fn positive_ramp_checks_the_ninth_bead_independently() {
    for (distribution, count) in [(4, 7), (256, 6)] {
        let job = a1_distributed_section(225., distribution, 100., [40., 1.16, 7.52]);
        for widths in inner_wall_sections(&job, 225., 16.) {
            assert_eq!(widths.len(), count, "{distribution} {widths:?}");
        }
        for widths in inner_wall_sections(&job, 225., 7.) {
            assert_eq!(widths.len(), 5);
        }
    }
}

#[test]
fn positive_ramp_translates_the_volume_before_rounding_contacts() {
    // At 321 degrees the seventh bead must survive. At 115 degrees the
    // other end of the same rib loses one or both medial contacts.
    for (angle, length, distribution, seventh, ninth) in [
        (321., 75., 4, 5, 7),
        (321., 75., 9, 5, 7),
        (321., 75., 40, 5, 6),
        (115., 100., 8, 4, 7),
        (115., 100., 256, 4, 6),
    ] {
        let job = a1_distributed_section(angle, distribution, length, [40., 1.16, 7.52]);
        for (station, expected) in [(7., seventh), (16., ninth)] {
            for widths in inner_wall_sections(&job, angle, station) {
                assert_eq!(
                    widths.len(),
                    expected,
                    "{angle}° {station} mm {distribution} {widths:?}"
                );
            }
        }
    }
}
