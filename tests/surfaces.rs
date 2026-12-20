use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::Mesh,
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
mod support;
use support::stock;

fn slice(mesh: &Mesh, profile: &Profile) -> Job {
    let mut s = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        position: [10., 10.],
        height: 0.2,
        width: 0.4,
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (motion, ignored) = profile.apply(&mut s, &mut p, &mut w).unwrap();
    assert!(ignored.is_empty(), "{ignored:?}");
    Job::prepare_profile(mesh, s, p, w, motion).unwrap()
}

#[test]
fn separate_exposed_faces_shells_and_interior() {
    let profile = Profile::from_json(include_str!("../examples/surfaces.json")).unwrap();
    let job = slice(&stock(2., false), &profile);
    for (i, l) in job.layers().iter().enumerate() {
        let role = match i {
            0 => "Bottom surface",
            1 => "Internal solid infill",
            8 => "Internal Bridge",
            9 => "Top surface",
            _ => "Sparse infill",
        };
        let lines: Vec<_> = l
            .moves
            .iter()
            .filter(|m| m.extrude && m.role.label() != "Outer wall")
            .collect();
        assert!(!lines.is_empty());
        assert!(lines.iter().any(|m| m.role.label() == role));
        if i == 7 {
            assert!(lines.iter().any(|m| m.role == Role::Solid));
        }
        for m in lines {
            if i == 7 && m.role == Role::Solid {
                continue;
            }
            assert_eq!(m.role.label(), role);
            if i == 0 && (m.from[0] - m.to[0]).abs() > 1. {
                assert!((m.from[1] - m.to[1]).abs() < 1e-6);
            }
            if (2..8).contains(&i) {
                assert!((m.width - 0.44).abs() < 1e-6);
            }
            if i == 9 {
                assert!((m.width - 0.5).abs() < 1e-6);
                assert!(
                    ((m.from[1] - m.to[1]) / (m.from[0] - m.to[0]) - 30f64.to_radians().tan())
                        .abs()
                        < 1e-6
                );
            }
        }
    }
    let code = job.simulation_gcode();
    assert!(
        code.split(";TYPE:Top surface")
            .nth(1)
            .unwrap()
            .contains(" F840.000")
    );
    assert!(
        code.split(";TYPE:Bottom surface")
            .nth(1)
            .unwrap()
            .contains(" F1080.000")
    );
}

#[test]
fn zero_top_density_suppresses_gap_and_ironing_only_on_exposed_layer() {
    let profile = Profile::from_json(
        r#"{"top_surface_density":"0%","gap_fill_target":"everywhere","ironing_type":"topmost"}"#,
    )
    .unwrap();
    let job = slice(&stock(2., false), &profile);
    let last = job.layers().last().unwrap();
    assert!(
        last.moves
            .iter()
            .all(|m| !m.extrude || m.role.label() == "Outer wall")
    );
    assert!(
        job.layers()[8]
            .moves
            .iter()
            .any(|m| m.role.label() == "Internal solid infill")
    );
}

#[test]
fn concentric_surfaces_follow_opposite_orders() {
    let profile=Profile::from_json(r#"{"top_surface_pattern":"concentric","bottom_surface_pattern":"concentric","top_surface_fill_order":"outward","bottom_surface_fill_order":"inward"}"#).unwrap();
    let job = slice(&stock(2., false), &profile);
    for i in [0, 9] {
        let spans: Vec<_> = job.layers()[i]
            .moves
            .iter()
            .filter(|m| m.role.is_solid())
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .collect();
        assert!(spans.len() > 10);
        assert_eq!(spans.first() < spans.last(), i == 9);
    }
}

#[test]
fn sparse_threshold_and_partial_last_layer_extend_the_shell() {
    let mut profile=Profile::from_json(r#"{"sparse_infill_density":"25%","top_shell_layers":"1","bottom_shell_layers":"1","top_shell_thickness":"0.4"}"#).unwrap();
    let mesh = stock(1.91, false);
    let job = slice(&mesh, &profile);
    for (i, layer) in job.layers().iter().enumerate() {
        assert_eq!(
            layer.moves.iter().any(|m| m.role.is_solid()),
            i == 0 || i >= 6
        );
        assert_eq!(
            layer.moves.iter().any(|m| m.role == Role::Sparse),
            (1..=6).contains(&i)
        );
        assert_eq!(
            layer.moves.iter().any(|m| m.role == Role::InternalBridge),
            i == 7
        );
    }
    profile.put("minimum_sparse_infill_area", "60");
    let promoted = slice(&mesh, &profile);
    assert!(
        promoted
            .layers()
            .iter()
            .all(|l| l.moves.iter().any(|m| m.role.is_solid()))
    );
}

#[test]
fn overlap_and_connected_turns_stay_out_of_holes() {
    use geo::{Intersects, Line, Rect};
    let hole = Rect::new((12., 12.), (16., 16.));
    for pattern in [
        "rectilinear",
        "alignedrectilinear",
        "monotonic",
        "monotonicline",
        "concentric",
        "spiralinset",
        "archimedeanchords",
        "hilbertcurve",
        "octagramspiral",
    ] {
        let mut profile=Profile::from_json(r#"{"top_bottom_infill_wall_overlap":"40%","infill_wall_overlap":"30%","solid_infill_direction":"37"}"#).unwrap();
        for key in [
            "top_surface_pattern",
            "bottom_surface_pattern",
            "internal_solid_infill_pattern",
        ] {
            profile.put(key, pattern);
        }
        let job = slice(&stock(2., true), &profile);
        for layer in job.layers() {
            assert!(
                layer
                    .moves
                    .iter()
                    .filter(|m| m.role.is_solid())
                    .all(|m| !hole.intersects(&Line::new(m.from, m.to)))
            );
        }
    }
}

#[test]
fn rejects_invalid_surface_parameters_before_mutating_the_process() {
    let mut settings = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        position: [10., 10.],
        height: 0.2,
        width: 0.4,
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    for (key, value) in [
        ("ensure_vertical_shell_thickness", "critical"),
        ("center_of_surface_pattern", "each_island"),
        ("separated_infills", "sometimes"),
        ("infill_shift_step", "-0.1"),
        ("infill_shift_step", "10.1"),
        ("symmetric_infill_y_axis", "sometimes"),
        ("skin_infill_depth", "100.1"),
        ("infill_lock_depth", "-1"),
        ("skin_infill_density", "101%"),
        ("skeleton_infill_density", "NaN"),
        ("skeleton_infill_line_width", "-1%"),
        ("skin_infill_line_width", "NaN"),
        ("infill_complete_top", "sometimes"),
        ("infill_overhang_angle", "14.99"),
        ("infill_overhang_angle", "75.01"),
        ("lateral_lattice_angle_1", "-75.01"),
        ("lateral_lattice_angle_2", "75.01"),
        ("gyroid_optimized", "sometimes"),
        ("sparse_infill_pattern", "gyroid_z"),
        ("calib_flowrate_topinfill_special_order", "perhaps"),
        ("bottom_surface_density", "5%"),
        ("fill_multiline", "0"),
        ("fill_multiline", "11"),
        ("fill_multiline", "1.5"),
        ("infill_anchor", "1001"),
        ("infill_anchor_max", "1001"),
        ("infill_anchor", "-1%"),
        ("infill_anchor_max", "-1%"),
        ("sparse_infill_smooth_factor", "NaN"),
        ("sparse_infill_smooth_factor", "-0.1%"),
        ("sparse_infill_smooth_factor", "101%"),
        ("sparse_infill_smooth_factor", "20%%"),
        ("internal_bridge_flow", "0"),
        ("dont_filter_internal_bridges", "enabled"),
        ("bridge_line_width", "0.5"),
        ("internal_bridge_density", "150%"),
        ("internal_bridge_angle", "181"),
        ("internal_bridge_speed", "NaN"),
        ("top_surface_density", "110%"),
        ("min_width_top_surface", "-1%"),
        ("min_width_top_surface", "NaN"),
        ("top_surface_expansion", "-0.01"),
        ("top_surface_expansion_direction", "unknown"),
        ("top_surface_expansion_margin", "11"),
        ("top_shell_thickness", "-1"),
        ("top_surface_line_width", "0.1"),
        ("internal_solid_infill_pattern", "unknown"),
        ("top_solid_infill_flow_ratio", "NaN"),
    ] {
        let mut profile = Profile::default();
        profile.put("wall_loops", "2");
        profile.put(key, value);
        assert!(profile.apply(&mut settings, &mut p, &mut w).is_err());
        assert_eq!(p, Process::default());
    }
}

#[test]
fn internal_bridges_use_the_selected_cross_section_flow_and_speed() {
    let mut profile = Profile::from_json(include_str!("../examples/surfaces.json")).unwrap();
    profile.put("bridge_speed", "20");
    profile.put("internal_bridge_speed", "125%");
    profile.put("internal_bridge_flow", "0.8");
    profile.put("internal_bridge_angle", "30");
    profile.put("internal_bridge_density", "90%");
    for thick in [true, false] {
        profile.put("thick_internal_bridges", if thick { "1" } else { "0" });
        let job = slice(&stock(2., false), &profile);
        let moves = &job.layers()[8].moves;
        let longest = moves
            .iter()
            .filter(|m| m.role == Role::InternalBridge)
            .max_by(|a, b| {
                (a.from[0] - a.to[0])
                    .abs()
                    .total_cmp(&(b.from[0] - b.to[0]).abs())
            })
            .unwrap();
        let slope = (longest.from[1] - longest.to[1]) / (longest.from[0] - longest.to[0]);
        assert!((slope - 30f64.to_radians().tan()).abs() < 1e-6);
        let code = job.simulation_gcode();
        let part = code.split_once(";TYPE:Internal Bridge\n").unwrap().1;
        let (bridge, next) = part.split_once(";LAYER:9").unwrap();
        assert_eq!(bridge.contains(";HEIGHT:0.400000"), thick);
        assert!(next.contains(";HEIGHT:0.200000"));
        let filament = bridge
            .lines()
            .filter_map(|line| {
                let e = line.split_once(" E")?.1;
                let (amount, feed) = e.split_once(" F").unwrap();
                assert_eq!(feed, "1500.000");
                Some(amount.parse::<f64>().unwrap())
            })
            .sum::<f64>();
        let pi = std::f64::consts::PI;
        let area = if thick {
            pi * 0.04
        } else {
            0.2 * (0.4 - 0.2 * (1. - pi / 4.))
        };
        let expected = 0.8 * area * job.distance(Role::InternalBridge) / (pi * 1.75 * 1.75 / 4.);
        assert!((expected - filament).abs() < 1e-5);
    }
}

fn roof_block(side: f64, offset: f64) -> Vec<orca_rust_core::mesh::Triangle> {
    stock(2., false)
        .triangles()
        .iter()
        .map(|t| t.map(|[x, y, z]| [offset + x * side / 8., y * side / 8., z]))
        .collect()
}

fn sparse_roof(filter: &str) -> Profile {
    let mut profile = Profile::default();
    profile.put("sparse_infill_density", "20%");
    profile.put("dont_filter_internal_bridges", filter);
    profile
}

#[test]
fn small_roofs_keep_solid_fill_and_only_anchor_real_bridges() {
    for (diameter, side, expected) in [
        ("0.4", 3.34, [false, false, false]),
        ("0.4", 3.36, [false, true, true]),
        ("0.4", 3.85, [false, true, true]),
        ("0.4", 3.88, [true, true, true]),
        ("0.2", 2.3, [false, false, true]),
        ("0.2", 2.45, [false, true, true]),
    ] {
        let mesh = support::from_faces(roof_block(side, 0.));
        for (filter, want) in ["disabled", "limited", "nofilter"]
            .into_iter()
            .zip(expected)
        {
            let mut profile = sparse_roof(filter);
            profile.put("bridge_line_width", diameter);
            let job = slice(&mesh, &profile);
            let has = |i: usize, role| job.layers()[i].moves.iter().any(|m| m.role == role);
            assert_eq!(
                has(7, Role::InternalBridge),
                want,
                "{filter} {diameter} {side}"
            );
            assert_eq!(has(7, Role::Solid), !want);
            assert_eq!(has(6, Role::Solid), want);
            assert!(has(6, Role::Sparse));
        }
    }
}

#[test]
fn bridge_filter_keeps_anchor_and_second_pass_on_the_eligible_island() {
    let mut faces = roof_block(3.6, 0.);
    faces.extend(roof_block(8., 8.));
    let mesh = support::from_faces(faces);
    let mut profile = sparse_roof("disabled");
    profile.put("enable_extra_bridge_layer", "internal_bridge_only");
    let job = slice(&mesh, &profile);
    for (index, left, right) in [
        (6, Role::Sparse, Role::Solid),
        (7, Role::Solid, Role::InternalBridge),
        (8, Role::Solid, Role::InternalBridge),
    ] {
        let moves = &job.layers()[index].moves;
        assert!(moves.iter().any(|m| m.to[0] < 14. && m.role == left));
        let selected = moves.iter().filter(|m| m.role == right);
        assert!(selected.clone().any(|m| m.to[0] > 18.));
        assert!(selected.into_iter().all(|m| m.to[0] >= 18.));
    }
}

#[test]
fn narrow_frame_keeps_its_bore_without_a_bridge_or_support_ring() {
    let mesh = stock(2., true);
    for filter in ["disabled", "limited", "nofilter"] {
        let job = slice(&mesh, &sparse_roof(filter));
        assert_eq!(job.distance(Role::InternalBridge), 0.);
        assert!(!job.layers()[6].moves.iter().any(|m| m.role == Role::Solid));
        assert!(job.layers()[7].moves.iter().any(|m| m.role == Role::Solid));
    }
}

#[test]
fn anchor_and_bridge_do_not_cross_the_bore() {
    use geo::{Intersects, Line, Rect};
    let mut profile = Profile::from_json(include_str!("../examples/surfaces.json")).unwrap();
    profile.put("internal_bridge_angle", "47");
    // Give the sparse frame room for bridge anchors on both sides.
    let mesh = support::from_faces(
        stock(2., true)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x * 2., y * 2., z]))
            .collect(),
    );
    let job = slice(&mesh, &profile);
    let bore = Rect::new((14., 14.), (22., 22.));
    for (index, role) in [(7, Role::Solid), (8, Role::InternalBridge)] {
        assert!(job.layers()[index].moves.iter().any(|m| m.role == role));
        for m in job.layers()[index].moves.iter().filter(|m| m.extrude) {
            assert!(!bore.intersects(&Line::new(m.from, m.to)));
        }
    }
}

#[test]
fn aligned_sparse_fill_keeps_its_direction_and_respects_the_anchor_limit() {
    let mut profile = Profile::from_json(include_str!("../examples/surfaces.json")).unwrap();
    profile.put("sparse_infill_pattern", "alignedrectilinear");
    let mesh = stock(2., false);
    for (limit, turns) in [("1", 2), ("500%", 2), ("0", 0), ("0.04", 0), ("0.05", 2)] {
        profile.put("infill_anchor_max", limit);
        let job = slice(&mesh, &profile);
        for layer in &job.layers()[2..8] {
            let sparse: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| m.role == Role::Sparse)
                .collect();
            assert_eq!(sparse.len(), 3 + turns);
            assert_eq!(
                sparse
                    .iter()
                    .filter(|m| (m.from[1] - m.to[1]).abs() < 1e-6)
                    .count(),
                3
            );
        }
        let bridge = job.layers()[8]
            .moves
            .iter()
            .filter(|m| m.role == Role::InternalBridge);
        assert!(bridge.clone().any(|m| (m.from[1] - m.to[1]).abs() > 5.));
        assert!(bridge.clone().all(|m| (m.from[0] - m.to[0]).abs() < 1.));
    }
}

#[test]
fn classic_narrow_detector_replaces_only_the_internal_raster_with_fitted_rings() {
    let mesh = stock(2., true);
    let mut settings = Profile::default();
    settings.put("wall_generator", "classic");
    let fitted = slice(&mesh, &settings);
    settings.put("detect_narrow_internal_solid_infill", "0");
    let raster = slice(&mesh, &settings);
    assert_eq!(
        fitted.distance(Role::OuterWall),
        raster.distance(Role::OuterWall)
    );
    for role in [Role::Top, Role::Bottom] {
        assert!((fitted.distance(role) - raster.distance(role)).abs() < 1e-4);
    }
    for layer in &fitted.layers()[1..9] {
        let lines: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid)
            .collect();
        assert_eq!(lines.len(), 12);
        assert!(lines.iter().all(|m| m.width > 0.4 && m.width < 0.5));
    }
    assert!(fitted.distance(Role::Solid) < raster.distance(Role::Solid));
    assert!(fitted.layers()[1].moves.len() < raster.layers()[1].moves.len());
}

// Extrude an inverted U across Y. The gap is longer than its depth,
// so the short axis of the bounding box is the wrong bridge direction.
fn arch() -> Mesh {
    elevated_arch(2.)
}

fn elevated_arch(height: f64) -> Mesh {
    let cross = [
        (0., 0.),
        (4., 0.),
        (4., height),
        (16., height),
        (16., 0.),
        (20., 0.),
        (20., height + 2.),
        (16., height + 2.),
        (4., height + 2.),
        (0., height + 2.),
    ];
    let mut triangles = Vec::new();
    let mut quad = |indices: [(usize, f64); 4]| {
        let [a, b, c, d] = indices.map(|(i, y)| [cross[i].0, y, cross[i].1]);
        triangles.extend([[a, b, c], [a, c, d]]);
    };
    for i in 0..cross.len() {
        let j = (i + 1) % cross.len();
        quad([(j, 0.), (i, 0.), (i, 8.), (j, 8.)]);
    }
    for [a, b, c] in [
        [0, 1, 2],
        [0, 2, 9],
        [2, 8, 9],
        [2, 3, 7],
        [2, 7, 8],
        [4, 5, 3],
        [3, 5, 6],
        [3, 6, 7],
    ] {
        let point = |i: usize, y| [cross[i].0, y, cross[i].1];
        triangles.push([point(a, 0.), point(b, 0.), point(c, 0.)]);
        triangles.push([point(c, 8.), point(b, 8.), point(a, 8.)]);
    }
    support::from_faces(triangles)
}

#[test]
fn shadowed_pillars_and_exposed_roof_keep_independent_seams() {
    use orca_rust_core::mesh::Pose;
    for angle in [0., 30., 150.] {
        let mesh = arch();
        let oriented = mesh
            .oriented(Pose {
                instance_z: angle,
                ..Pose::default()
            })
            .unwrap();
        let mesh = oriented.as_ref().unwrap_or(&mesh);
        let (s, c) = angle.to_radians().sin_cos();
        // Undo rotation and translation to identify each inner corner.
        let local =
            |[x, y]: [f64; 2]| [c * (x - 20.) + s * (y - 14.), c * (y - 14.) - s * (x - 20.)];
        for generator in ["classic", "arachne"] {
            let mut profile = Profile::from_json(include_str!("../examples/seams.json")).unwrap();
            profile.put("wall_generator", generator);
            let job = slice(mesh, &profile);
            assert_eq!(job.layers().len(), 20);
            let starts = |index: usize| {
                job.layers()[index]
                    .moves
                    .iter()
                    .filter(|m| m.seam)
                    .map(|m| m.from)
                    .collect::<Vec<_>>()
            };
            let pillars = starts(0);
            assert_eq!(pillars.len(), 2);
            let first = if angle == 0. { -6.2 } else { 6.2 };
            for (&p, expected) in pillars.iter().zip([first, -first]) {
                let [x, y] = local(p);
                assert!(
                    (x - expected).abs() < 0.001 && (y.abs() - 3.8).abs() < 0.001,
                    "{angle} {generator} {pillars:?}"
                );
            }
            let roof = starts(10);
            assert_eq!(roof.len(), 1);
            let [x, y] = local(roof[0]);
            let rear = angle == 0. || (angle == 30. && generator == "arachne");
            let right = angle != 150.;
            assert!(
                (x - if right { 9.8 } else { -9.8 }).hypot(y - if rear { 3.8 } else { -3.8 })
                    < 0.001,
                "{generator} {angle} {roof:?}"
            );
            for i in 1..10 {
                for (a, b) in starts(i)
                    .iter()
                    .chain(starts(10 + i).iter())
                    .zip(pillars.iter().chain(&roof))
                {
                    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.001);
                }
            }
        }
    }
}

#[test]
fn bridge_spans_both_supports_once_and_leaves_the_walls_continuous() {
    let job = slice(&arch(), &Profile::default());
    let mut last = [0., 0.];
    for (i, l) in job.layers().iter().enumerate() {
        for role in [Role::Bridge, Role::Overhang] {
            assert_eq!(l.moves.iter().any(|m| m.role == role), i == 10);
        }
        for m in &l.moves {
            assert_eq!(m.from, last);
            last = m.to;
            if m.role == Role::Bridge && (m.from[0] - m.to[0]).abs() > 1. {
                assert!(m.from[0].min(m.to[0]) < 14. && m.from[0].max(m.to[0]) > 26.);
                assert!((m.from[1] - m.to[1]).abs() < 1e-6);
            }
            if i == 10 && m.role == Role::Solid {
                assert!(m.from[0].max(m.to[0]) < 14. || m.from[0].min(m.to[0]) > 26.);
            }
        }
    }
    assert!((job.distance(Role::Overhang) - 23.2).abs() < 1e-6);
    assert!((job.distance(Role::Bridge) - 271.466).abs() < 0.02);
}

#[test]
fn extra_passes_do_not_repeat_through_cached_layers_or_replace_top_faces() {
    let profile = Profile::from_json(include_str!("../examples/bridges.json")).unwrap();
    let job = slice(&arch(), &profile);
    for (i, l) in job.layers().iter().enumerate() {
        assert_eq!(
            l.moves.iter().any(|m| m.role == Role::Bridge),
            [10, 11].contains(&i)
        );
        assert_eq!(l.moves.iter().any(|m| m.role == Role::Overhang), i == 10);
    }
    let mut profile = Profile::from_json(include_str!("../examples/surfaces.json")).unwrap();
    profile.put("enable_extra_bridge_layer", "apply_to_all");
    let single = slice(&stock(2., false), &profile);
    assert!(
        single.layers()[9]
            .moves
            .iter()
            .all(|m| m.role != Role::InternalBridge)
    );
    profile.put("top_shell_layers", "3");
    let two = slice(&stock(2., false), &profile);
    for (i, axis) in [(7, 1), (8, 0)] {
        assert!(
            two.layers()[i]
                .moves
                .iter()
                .any(|m| m.role == Role::InternalBridge && (m.from[axis] - m.to[axis]).abs() > 5.)
        );
    }
}

#[test]
fn interpolated_overhang_speeds_and_detection_are_independent_of_bridge_fill() {
    let mut profile = Profile::from_json(include_str!("../examples/bridges.json")).unwrap();
    let mesh = arch();
    let job = slice(&mesh, &profile);
    let code = job.simulation_gcode();
    let layer = code
        .split(";LAYER:10\n")
        .nth(1)
        .unwrap()
        .split(";LAYER:11")
        .next()
        .unwrap();
    // OrcaSlicer 2.5.4 prints the approaches to the span at 15 mm/s
    // and the suspended walls and bridge infill at 23 mm/s. Compare
    // speed changes in order, ignoring consecutive equal-speed moves.
    let runs = |role: &str| {
        let mut rates: Vec<_> = layer
            .split(";TYPE:")
            .filter(|chunk| chunk.lines().next() == Some(role))
            .flat_map(str::lines)
            .filter(|line| line.starts_with("G1 X") && line.contains(" E"))
            .map(|line| line.split_once(" F").unwrap().1.parse::<f64>().unwrap())
            .collect();
        rates.dedup();
        rates
    };
    assert_eq!(runs("Outer wall"), [1200., 900., 1200., 900., 1200.]);
    assert_eq!(runs("Overhang wall"), [1380.]);
    assert_eq!(runs("Bridge"), [1380.]);
    profile.put("enable_overhang_speed", "0");
    let constant = slice(&mesh, &profile);
    assert!(constant.layers()[10].moves.iter().all(|m| m.overhang == 0));
    assert!((constant.distance(Role::Overhang) - 23.2).abs() < 1e-6);
    profile.put("detect_overhang_wall", "0");
    let plain = slice(&mesh, &profile);
    assert_eq!(plain.distance(Role::Overhang), 0.);
    assert_eq!(plain.distance(Role::Bridge), job.distance(Role::Bridge));
    assert!((plain.distance(Role::OuterWall) - job.distance(Role::OuterWall) - 23.2).abs() < 1e-6);
}

#[test]
fn reverse_even_inner_loops_preserves_outer_direction_and_entry_points() {
    let profile=Profile::from_json(r#"{"overhang_reverse":true,"overhang_reverse_threshold":"0%","overhang_reverse_internal_only":true,"wall_loops":2}"#).unwrap();
    let job = slice(&stock(2., false), &profile);
    let direction = |index: usize, role| {
        let start = job.layers()[index]
            .moves
            .iter()
            .find(|m| m.seam && m.role == role)
            .unwrap();
        (
            start.from,
            [start.to[0] - start.from[0], start.to[1] - start.from[1]],
        )
    };
    for i in 1..10 {
        for role in [Role::OuterWall, Role::InnerWall] {
            let (origin, dir) = direction(0, role);
            let (from, next) = direction(i, role);
            assert_eq!(origin, from);
            assert_eq!(dir != next, role == Role::InnerWall && i % 2 == 1);
        }
    }
}

#[test]
fn invalid_bridge_options_rejected_atomically() {
    for (name, value) in [
        ("bridge_angle", "-1"),
        ("bridge_density", "126%"),
        ("bridge_flow", "NaN"),
        ("overhang_reverse_threshold", "-1%"),
        ("overhang_1_4_speed", "-15%"),
        ("thick_bridges", "unknown"),
        ("enable_extra_bridge_layer", "all"),
    ] {
        let mut settings = Settings {
            position: [10., 10.],
            volume: Volume {
                x: 100.,
                y: 100.,
                z: 100.,
            },
            width: 0.4,
            height: 0.2,
        };
        let (mut p, mut w) = (Process::default(), WallSettings::default());
        let mut profile = Profile::from_json(include_str!("../examples/bridges.json")).unwrap();
        profile.put("wall_loops", "2");
        profile.put(name, value);
        assert!(
            profile.apply(&mut settings, &mut p, &mut w).is_err(),
            "{name}"
        );
        assert_eq!(p, Process::default());
        assert_eq!(w, WallSettings::default());
    }
}

#[test]
fn normal_support_has_separate_base_and_interface_paths_and_top_clearance() {
    let profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    let job = slice(&arch(), &profile);
    // Sparse snug supports use half the bead spacing, including the
    // rounded shoulders of a 0.4 mm bead, for their centerline inset.
    let inset = (0.4 - 0.2 * (1. - std::f64::consts::FRAC_PI_4)) / 2.;
    let mut last = [0., 0.];
    for (i, l) in job.layers().iter().enumerate() {
        let has = |role| l.moves.iter().any(|m| m.role == role);
        assert_eq!(has(Role::Support), i < 6);
        assert_eq!(has(Role::SupportInterface), (6..9).contains(&i));
        for m in &l.moves {
            assert_eq!(m.from, last);
            last = m.to;
            if matches!(m.role, Role::Support | Role::SupportInterface) {
                assert!(!m.seam && m.scarf.is_none() && m.extrude);
                assert_eq!(m.width, 0.4);
                if i > 0 {
                    for [x, y] in [m.from, m.to] {
                        assert!((14.35 + inset - 1e-5..=25.65 - inset + 1e-5).contains(&x));
                        assert!((10. + inset - 1e-5..=18. - inset + 1e-5).contains(&y));
                    }
                }
            }
        }
    }
    let y_max = job.layers()[8]
        .moves
        .iter()
        .filter(|m| m.role == Role::SupportInterface)
        .flat_map(|m| [m.from[1], m.to[1]])
        .fold(0., f64::max);
    assert!((y_max - (18. - inset)).abs() < 1e-5);
    let code = job.simulation_gcode();
    for (name, feed) in [("Support", "F2100."), ("Support interface", "F1320.")] {
        assert!(
            code.split(&format!(";TYPE:{name}\n"))
                .nth(1)
                .unwrap()
                .split(";TYPE:")
                .next()
                .unwrap()
                .contains(feed)
        );
    }
}

#[test]
fn support_disabled_or_skipped_preserves_ordinary_toolpaths() {
    let mesh = arch();
    let ordinary = slice(&mesh, &Profile::default()).simulation_gcode();
    for json in [
        r#"{"enable_support":0,"support_angle":90}"#,
        r#"{"enable_support":1,"bridge_no_support":true}"#,
    ] {
        assert_eq!(
            ordinary,
            slice(&mesh, &Profile::from_json(json).unwrap()).simulation_gcode()
        );
    }
}

#[test]
fn support_patterns_and_width_overrides_stay_local() {
    for name in [
        "auto",
        "rectilinear",
        "grid",
        "rectilinear_interlaced",
        "concentric",
        "spiralinset",
    ] {
        let mut profile=Profile::from_json(r#"{"enable_support":1,"support_style":"snug","support_base_pattern":"rectilinear-grid","support_line_width":"125%","initial_layer_line_width":0.4,"support_top_z_distance":0.4,"support_interface_top_layers":2}"#).unwrap();
        profile.put("support_interface_pattern", name);
        let job = slice(&arch(), &profile);
        for (i, l) in job.layers().iter().enumerate() {
            assert_eq!(
                l.moves.iter().any(|m| m.role == Role::SupportInterface),
                (6..8).contains(&i)
            );
            for m in &l.moves {
                match m.role {
                    Role::Support | Role::SupportInterface => {
                        assert_eq!(m.width, if i == 0 { 0.4 } else { 0.5 })
                    }
                    Role::OuterWall => assert!((m.width - 0.4).abs() < 1e-5),
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn invalid_support_options_do_not_replace_settings() {
    for (key, value) in [
        ("support_type", "tree(invalid)"),
        ("tree_support_branch_angle", "61"),
        ("tree_support_wall_count", "3"),
        ("support_base_pattern", "gyroid"),
        ("tree_support_top_rate", "0%"),
        ("support_type", "normal(unsupported)"),
        ("support_style", "organic"),
        ("support_interface_top_layers", "-1"),
        ("support_interface_bottom_layers", "-2"),
        ("support_threshold_angle", "91"),
        ("build_plate_tilt_x", "-89.01"),
        ("build_plate_tilt_y", "89.01"),
        ("build_plate_tilt_y", "NaN"),
        ("support_speed", "0"),
        ("raft_layers", "101"),
        ("raft_expansion", "-0.1"),
        ("raft_contact_distance", "NaN"),
        ("independent_support_layer_height", "2"),
        ("support_ironing_pattern", "unknown"),
        ("support_ironing_flow", "101%"),
        ("support_ironing_flow", "0%"),
        ("support_ironing_spacing", "1.1"),
        ("small_support_perimeter_threshold", "-0.1"),
        ("small_support_perimeter_speed", "-1%"),
        ("support_base_pattern_spacing", "NaN"),
        ("support_line_width", "0.15"),
    ] {
        let mut profile =
            Profile::from_json(r#"{"enable_support":1,"support_ironing":1,"wall_loops":2}"#)
                .unwrap();
        profile.put(key, value);
        let mut settings = Settings {
            volume: Volume {
                x: 50.,
                y: 50.,
                z: 10.,
            },
            position: [0., 0.],
            height: 0.2,
            width: 0.4,
        };
        let (mut process, mut walls) = (Process::default(), WallSettings::default());
        assert!(
            profile
                .apply(&mut settings, &mut process, &mut walls)
                .is_err(),
            "{key}"
        );
        assert_eq!(process, Process::default());
    }
}

#[test]
fn tree_roofs_follow_the_z_gap_and_every_branch_clears_the_pillars() {
    use geo::{Distance, Euclidean, Line, Rect};
    let mut profile = Profile::from_json(include_str!("../examples/trees.json")).unwrap();
    let mesh = arch();
    let pillars = [10., 26.].map(|x| Rect::new((x, 10.), (x + 4., 18.)).to_polygon());
    for style in ["organic", "tree_slim", "tree_strong", "tree_hybrid"] {
        profile.put("support_style", style);
        let job = slice(&mesh, &profile);
        let mut last = [0., 0.];
        for (i, l) in job.layers().iter().enumerate() {
            let has = |role| l.moves.iter().any(|m| m.role == role);
            assert_eq!(has(Role::Support), i < 6, "{style} {i}");
            assert_eq!(has(Role::SupportInterface), (6..9).contains(&i));
            for m in &l.moves {
                assert_eq!(m.from, last);
                last = m.to;
                if !matches!(m.role, Role::Support | Role::SupportInterface) {
                    continue;
                }
                let line = Line::new(m.from, m.to);
                let gap = if i == 0 { 0.2 } else { 0.35 };
                for p in &pillars {
                    assert!(
                        Euclidean.distance(&line, p) >= gap + m.width * 0.5 - 0.002,
                        "{style} {i} {m:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn tree_defaults_bridge_limit_and_wall_controls_are_independent() {
    let mesh = arch();
    let mut profile =
        Profile::from_json(r#"{"enable_support":true,"support_type":"tree(auto)"}"#).unwrap();
    let job = slice(&mesh, &profile);
    let code = job.simulation_gcode();
    assert!(job.distance(Role::Support) > 0.);
    profile.put("support_style", "organic");
    profile.put("bridge_no_support", "1");
    assert_eq!(code, slice(&mesh, &profile).simulation_gcode());
    profile.put("tree_support_wall_count", "2");
    let double = slice(&mesh, &profile);
    profile.put("tree_support_wall_count", "1");
    let single = slice(&mesh, &profile);
    assert!(double.distance(Role::Support) > single.distance(Role::Support));
    assert_eq!(
        double.distance(Role::SupportInterface),
        single.distance(Role::SupportInterface)
    );
    profile.put("tree_support_with_infill", "1");
    assert!(slice(&mesh, &profile).distance(Role::Support) > single.distance(Role::Support));
    profile.put("max_bridge_length", "15");
    let no_trees = slice(&mesh, &profile);
    assert_eq!(no_trees.distance(Role::Support), 0.);
    assert_eq!(no_trees.distance(Role::SupportInterface), 0.);
}

#[test]
fn tree_branch_paths_are_deterministic_without_roof_layers() {
    let profile=Profile::from_json(r#"{"enable_support":1,"support_type":"tree(auto)","support_interface_top_layers":0,"tree_support_branch_distance_organic":2,"tree_support_auto_brim":0,"tree_support_brim_width":1}"#).unwrap();
    let mesh = arch();
    let job = slice(&mesh, &profile);
    assert_eq!(job.distance(Role::SupportInterface), 0.);
    assert_eq!(
        job.simulation_gcode(),
        slice(&mesh, &profile).simulation_gcode()
    );
    for (i, l) in job.layers().iter().enumerate() {
        assert_eq!(l.moves.iter().any(|m| m.role == Role::Support), i < 9);
    }
}

fn ironing_profile() -> Profile {
    Profile::from_json(include_str!("../examples/support_ironing.json")).unwrap()
}

#[test]
fn ironing_covers_only_the_last_support_contact_and_densifies_its_roof() {
    let mesh = arch();
    let mut profile = ironing_profile();
    let job = slice(&mesh, &profile);
    assert!((job.distance(Role::SupportIroning) - 896.).abs() < 1.);
    for (i, l) in job.layers().iter().enumerate() {
        let has = |role| l.moves.iter().any(|m| m.role == role);
        assert_eq!(has(Role::SupportInterface), (6..9).contains(&i));
        assert_eq!(has(Role::SupportIroning), i == 8);
        assert!(!has(Role::Ironing));
        for m in l.moves.iter().filter(|m| m.role == Role::SupportIroning) {
            assert!(m.extrude && !m.small_perimeter && m.scarf.is_none());
            assert_eq!(m.width, 0.4);
            for [x, y] in [m.from, m.to] {
                assert!((14.35..=25.65).contains(&x));
                assert!((10.0..=18.0).contains(&y));
            }
        }
    }
    profile.put("support_ironing", "0");
    let plain = slice(&mesh, &profile);
    assert_eq!(plain.distance(Role::SupportIroning), 0.);
    assert_eq!(plain.distance(Role::Support), job.distance(Role::Support));
    assert!(job.distance(Role::SupportInterface) > 1.8 * plain.distance(Role::SupportInterface));
    profile.put("support_ironing", "1");
    profile.put("support_interface_top_layers", "0");
    let no_roof = slice(&mesh, &profile);
    assert_eq!(no_roof.distance(Role::SupportIroning), 0.);
    assert_eq!(no_roof.distance(Role::SupportInterface), 0.);
}

#[test]
fn ironing_has_independent_beads_and_shared_speed() {
    let mesh = arch();
    let mut profile = ironing_profile();
    profile.put("ironing_type", "top");
    profile.put("ironing_speed", "17");
    profile.put("ironing_flow", "33%");
    profile.put("ironing_spacing", "0.22");
    profile.put("support_ironing_flow", "20%");
    profile.put("support_ironing_spacing", "0.25");
    let job = slice(&mesh, &profile);
    assert!((job.distance(Role::SupportIroning) - 352.).abs() < 1.);
    let code = job.simulation_gcode();
    let mut passes = code.split(";TYPE:Ironing\n").skip(1);
    let contact = passes.next().unwrap().split(";TYPE:").next().unwrap();
    assert!(contact.starts_with(";SUPPORT_IRONING\n;HEIGHT:0.040000"));
    assert!(contact.contains(" F1020."));
    assert!(passes.any(|m| !m.starts_with(";SUPPORT_IRONING") && m.contains(" F1020.")));
    profile.put("support_ironing_pattern", "concentric");
    profile.put("support_ironing_spacing", "0.05");
    let concentric = slice(&mesh, &profile);
    assert!(concentric.distance(Role::SupportIroning) > 4. * job.distance(Role::SupportIroning));
    assert_eq!(
        concentric.distance(Role::Ironing),
        job.distance(Role::Ironing)
    );
}

#[test]
fn loop_only_changes_top_contact_and_small_speed_is_per_connected_path() {
    let mesh = arch();
    let mut profile = ironing_profile();
    profile.put("support_ironing", "0");
    let plain = slice(&mesh, &profile);
    profile.put("support_interface_loop_pattern", "1");
    let loops = slice(&mesh, &profile);
    let paths = |job: &Job, i: usize| {
        job.layers()[i]
            .moves
            .iter()
            .filter(|m| m.role == Role::SupportInterface)
            .map(|m| (m.from, m.to))
            .collect::<Vec<_>>()
    };
    assert_eq!(paths(&loops, 7), paths(&plain, 7));
    assert_ne!(paths(&loops, 8), paths(&plain, 8));
    profile.put("small_support_perimeter_speed", "25%");
    profile.put("small_support_perimeter_threshold", "1");
    let short = slice(&mesh, &profile);
    assert!(
        short.layers()[8]
            .moves
            .iter()
            .any(|m| m.role == Role::SupportInterface
                && (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) < 1.
                && !m.small_perimeter)
    );
    profile.put("small_support_perimeter_threshold", "100");
    profile.put("support_speed", "20");
    profile.put("support_interface_speed", "12");
    let slow = slice(&mesh, &profile);
    for (i, l) in slow.layers().iter().enumerate() {
        for m in l
            .moves
            .iter()
            .filter(|m| matches!(m.role, Role::SupportInterface | Role::Support))
        {
            assert_eq!(m.small_perimeter, i > 0);
        }
    }
    let code = slow.simulation_gcode();
    assert!(code.contains(" F300.000\n") && code.contains(" F180.000\n"));
    profile.put("small_support_perimeter_speed", "7");
    assert!(
        slice(&mesh, &profile)
            .simulation_gcode()
            .contains(" F420.000\n")
    );
}

fn raft_profile() -> Profile {
    Profile::from_json(include_str!("../examples/raft.json")).unwrap()
}

#[test]
fn raft_preserves_shells_and_only_the_plate_uses_first_layer_overrides() {
    let mesh = stock(2., false);
    let mut profile = raft_profile();
    profile.put("initial_layer_print_height", "0.25");
    profile.put("initial_layer_line_width", "0.5");
    profile.put("outer_wall_line_width", "0.42");
    profile.put("initial_layer_speed", "9");
    profile.put("outer_wall_speed", "22");
    let job = slice(&mesh, &profile);
    let layers = job.layers();
    assert_eq!(layers.len(), 13);
    let mut last = [0., 0.];
    for (i, l) in layers.iter().enumerate() {
        let (z, h) = match i {
            0 => (0.25, 0.25),
            1 => (0.55, 0.3),
            2 => (0.85, 0.3),
            _ => (1.15 + 0.2 * (i - 3) as f64, 0.2),
        };
        assert!((l.z - z).abs() < 1e-6 && (l.thickness - h).abs() < 1e-6);
        for m in &l.moves {
            assert_eq!(last, m.from);
            last = m.to;
            if m.extrude {
                match i {
                    0 => assert_eq!((m.role, m.width), (Role::Support, 0.5)),
                    1 | 2 => assert_eq!((m.role, m.width), (Role::SupportInterface, 0.4)),
                    _ => {
                        assert!(!matches!(m.role, Role::Support | Role::SupportInterface));
                        if m.role == Role::OuterWall {
                            assert_eq!(m.width, 0.42);
                        }
                    }
                }
            }
        }
    }
    assert!(layers[3].moves.iter().any(|m| m.role == Role::Bottom));
    let code = job.simulation_gcode();
    assert!(
        code.split(";LAYER:1\n")
            .next()
            .unwrap()
            .contains(" F540.000")
    );
    assert!(
        code.split(";TYPE:Outer wall\n")
            .nth(1)
            .unwrap()
            .contains(" F1320.000")
    );
}

#[test]
fn raft_contact_gap_is_exact_or_rounded_and_support_zero_has_priority() {
    let mesh = stock(2., false);
    let mut profile = raft_profile();
    profile.put("raft_layers", "1");
    profile.put("raft_contact_distance", "0.31");
    for (independent, top, z) in [("1", "0.2", 0.71), ("0", "0.2", 0.8), ("1", "0", 0.4)] {
        profile.put("independent_support_layer_height", independent);
        profile.put("support_top_z_distance", top);
        let job = slice(&mesh, &profile);
        assert_eq!(job.layers().len(), 11);
        assert!((job.layers()[1].z - z).abs() < 1e-6);
        assert_eq!(job.distance(Role::Support), 0.);
        assert!(job.distance(Role::SupportInterface) > 0.);
    }
    profile.put("raft_layers", "0");
    assert_eq!(
        slice(&mesh, &profile).simulation_gcode(),
        slice(&mesh, &Profile::default()).simulation_gcode()
    );
}

#[test]
fn raft_under_columns_keeps_the_gap_free_below_the_object() {
    let mut profile = raft_profile();
    profile.put("enable_support", "1");
    profile.put("support_style", "snug");
    profile.put("raft_contact_distance", "0.4");
    profile.put("support_ironing", "1");
    let job = slice(&arch(), &profile);
    let layers = job.layers();
    assert_eq!(layers.len(), 25);
    for (i, layer) in layers.iter().take(5).enumerate() {
        assert_eq!(
            layer.moves.iter().any(|m| m.role == Role::SupportIroning),
            i == 2
        );
        if i >= 3 {
            for m in layer.moves.iter().filter(|m| m.extrude) {
                assert_eq!(m.role, Role::Support);
                for [x, _] in [m.from, m.to] {
                    assert!((14.35..=25.65).contains(&x));
                }
            }
        }
    }
    assert!((layers[5].z - 1.4).abs() < 1e-6);
    assert!(layers[5].moves.iter().any(|m| m.role == Role::OuterWall));
    assert!(
        job.simulation_gcode()
            .contains(";SUPPORT_IRONING\n;HEIGHT:0.020000")
    );
}

#[test]
fn raft_respects_plate_limits_and_total_print_height() {
    let mut s = Settings {
        volume: Volume {
            x: 10.,
            y: 10.,
            z: 3.,
        },
        position: [0., 0.],
        width: 0.4,
        height: 0.2,
    };
    let mesh = stock(2., false);
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (motion, _) = raft_profile().apply(&mut s, &mut p, &mut w).unwrap();
    let job = Job::prepare_profile(&mesh, s, p, w, motion.clone()).unwrap();
    for m in job.layers()[..3].iter().flat_map(|l| &l.moves) {
        for x in m.to {
            assert!((0.0..=10.).contains(&x));
        }
    }
    s.volume.z = 2.89;
    assert!(Job::prepare_profile(&mesh, s, p, w, motion.clone()).is_err());
    s.volume.z = 110.;
    s.height = 0.02;
    assert!(Job::prepare_profile(&stock(100., false), s, p, w, motion).is_err());
}

#[test]
fn synchronized_columns_split_beads_at_the_raft_boundary() {
    let mut profile = raft_profile();
    profile.put("enable_support", "1");
    profile.put("support_style", "snug");
    profile.put("independent_support_layer_height", "0");
    let job = slice(&arch(), &profile);
    let mut last = [0., 0.];
    let mut deep = 0.;
    let mut normal = 0.;
    for (i, layer) in job.layers().iter().enumerate() {
        for m in &layer.moves {
            assert_eq!(last, m.from);
            last = m.to;
            if m.extra_height > 0. {
                assert_eq!((i, m.role), (3, Role::Support));
                assert!((m.extra_height - 0.3).abs() < 1e-6);
                for [x, _] in [m.from, m.to] {
                    assert!((15.69999..=24.30001).contains(&x));
                }
                deep += (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
            } else if i == 3 && m.extrude {
                normal += (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
            }
        }
    }
    assert!((deep - 43.).abs() < 1e-4);
    assert!(normal > 10.);
    assert!(job.simulation_gcode().contains(";HEIGHT:0.500000"));
}

fn terrace(inset: f64) -> Mesh {
    let ring = |d: f64, z| {
        [
            [d, d, z],
            [16. - d, d, z],
            [16. - d, 16. - d, z],
            [d, 16. - d, z],
        ]
    };
    let layers = [ring(0., 0.), ring(0., 2.), ring(inset, 2.), ring(inset, 4.)];
    let mut faces = Vec::new();
    let mut quad = |[a, b, c, d]: [[f64; 3]; 4]| faces.extend([[a, b, c], [a, c, d]]);
    let mut bottom = layers[0];
    bottom.reverse();
    quad(bottom);
    for pair in layers.windows(2) {
        for i in 0..4 {
            let j = (i + 1) % 4;
            quad([pair[0][i], pair[0][j], pair[1][j], pair[1][i]]);
        }
    }
    quad(layers[3]);
    support::from_faces(faces)
}
fn ledge_profile() -> Profile {
    Profile::from_json(include_str!("../examples/terrace.json")).unwrap()
}
fn inner_min(job: &Job, layer: usize) -> f64 {
    job.layers()[layer]
        .moves
        .iter()
        .filter(|m| m.role == Role::InnerWall)
        .map(|m| m.to[0])
        .fold(f64::INFINITY, f64::min)
}
fn top_distance(job: &Job, layer: usize) -> f64 {
    job.layers()[layer]
        .moves
        .iter()
        .filter(|m| m.role == Role::Top)
        .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
        .sum()
}

#[test]
fn ledge_changes_only_the_exposed_layer_and_honours_the_width_threshold() {
    let shape = terrace(1.);
    for (mode, low, high, x) in [
        ("arachne", "300%", "1.3", 11.54),
        ("classic", "0.7", "300%", 11.58146),
    ] {
        let mut profile = ledge_profile();
        profile.put("wall_generator", mode);
        profile.put("top_surface_expansion", "0");
        profile.put("min_width_top_surface", low);
        let ledge = slice(&shape, &profile);
        profile.put("min_width_top_surface", high);
        let regular = slice(&shape, &profile);
        assert!((inner_min(&ledge, 9) - x).abs() < 0.001);
        assert!(inner_min(&regular, 9) < 10.61);
        for i in [1, 7, 8, 10, 11, 18] {
            assert_eq!(inner_min(&regular, i), inner_min(&ledge, i));
        }
        assert!(inner_min(&ledge, 19).is_infinite());
        assert!(top_distance(&ledge, 9) > 0.);
        assert_eq!(top_distance(&ledge, 8), 0.);
    }
}

#[test]
fn top_expansion_grows_inside_a_raised_outline_and_respects_the_margin() {
    let shape = terrace(4.);
    let mut profile = ledge_profile();
    let expanded = slice(&shape, &profile);
    assert!(inner_min(&expanded, 9).is_infinite());
    assert!(inner_min(&expanded, 8).is_finite());
    profile.put("top_surface_expansion_direction", "inward");
    let inward = slice(&shape, &profile);
    assert!((top_distance(&inward, 9) - top_distance(&expanded, 9)).abs() < 0.001);
    profile.put("top_surface_expansion_direction", "outward");
    let outward = slice(&shape, &profile);
    assert!(top_distance(&outward, 9) + 35. < top_distance(&expanded, 9));
    profile.put("top_surface_expansion_direction", "inward_and_outward");
    profile.put("top_surface_expansion_margin", "8");
    let limited = slice(&shape, &profile);
    assert!((top_distance(&limited, 9) - top_distance(&outward, 9)).abs() < 0.001);
}

#[test]
fn no_shell_disables_both_features_while_zero_density_keeps_the_ledge_wall() {
    let mesh = terrace(4.);
    let mut profile = ledge_profile();
    profile.put("top_surface_density", "0%");
    let empty = slice(&mesh, &profile);
    assert!((inner_min(&empty, 9) - 14.54).abs() < 0.001);
    assert_eq!(empty.distance(Role::Top), 0.);
    profile.put("top_shell_layers", "0");
    profile.put("top_surface_density", "100%");
    let off = slice(&mesh, &profile);
    assert_eq!(off.distance(Role::Top), 0.);
    assert_eq!(inner_min(&off, 8), inner_min(&off, 9));
    assert!(inner_min(&off, 19).is_finite());
    profile.put("only_one_wall_top", "0");
    profile.put("top_surface_expansion", "0");
    assert_eq!(
        off.simulation_gcode(),
        slice(&mesh, &profile).simulation_gcode()
    );
}

#[test]
fn exposed_stair_clips_the_loop_without_leaving_a_seam_or_detached_stubs() {
    let mesh = support::from_faces(
        arch()
            .triangles()
            .iter()
            .map(|t| {
                let mut f = t.map(|[x, y, z]| [x, y, 4. - z]);
                f.reverse();
                f
            })
            .collect(),
    );
    let mut profile = ledge_profile();
    profile.put("top_surface_expansion_direction", "outward");
    let grown = slice(&mesh, &profile);
    let moves = &grown.layers()[9].moves;
    let runs: Vec<_> = moves
        .split(|m| m.role != Role::InnerWall)
        .filter(|r| !r.is_empty())
        .collect();
    assert_eq!(runs.len(), 2);
    for run in runs {
        assert!(run.iter().all(|m| !m.seam && (m.width - 0.4).abs() < 1e-6));
        assert!(run.iter().all(|m| m.from[0] < 14. || m.from[0] > 26.));
        assert!(run.len() >= 3);
    }
    profile.put("top_surface_expansion_direction", "inward");
    let inside = slice(&mesh, &profile);
    assert!(top_distance(&grown, 9) > top_distance(&inside, 9) + 12.);
}

// A single pillar ending at x=4 under a roof extending out to x=16.
fn cantilever() -> Mesh {
    let cross = [(0., 0.), (4., 0.), (4., 2.), (16., 2.), (16., 4.), (0., 4.)];
    let point = |i: usize, y| [cross[i].0, y, cross[i].1];
    let mut faces = Vec::new();
    for [i, j, k] in [[0, 1, 2], [0, 2, 5], [2, 3, 4], [2, 4, 5]] {
        faces.push([point(i, 0.), point(j, 0.), point(k, 0.)]);
        faces.push([point(k, 8.), point(j, 8.), point(i, 8.)]);
    }
    for i in 0..cross.len() {
        let j = (i + 1) % cross.len();
        faces.push([point(j, 0.), point(i, 0.), point(i, 8.)]);
        faces.push([point(j, 0.), point(i, 8.), point(j, 8.)]);
    }
    support::from_faces(faces)
}

#[test]
fn overhang_reinforcement_starts_on_land_and_replaces_the_bridge_once() {
    let mesh = cantilever();
    let mut profile = Profile::from_json(include_str!("../examples/overhangs.json")).unwrap();
    for generator in ["classic", "arachne"] {
        profile.put("wall_generator", generator);
        let job = slice(&mesh, &profile);
        assert_eq!(job.distance(Role::Bridge), 0.);
        assert!((282.0..291.).contains(&job.distance(Role::Overhang)));
        let steps = &job.layers()[10].moves;
        let first = steps.iter().find(|m| m.extrude).unwrap();
        assert_eq!(first.role, Role::Overhang);
        assert!(first.from[0] < 14. && !first.seam);
        let mut seams = 0;
        for (i, layer) in job.layers().iter().enumerate() {
            assert_eq!(
                layer.moves.iter().any(|m| m.role == Role::Overhang),
                i == 10
            );
            if i == 10 {
                for m in &layer.moves {
                    if m.seam {
                        seams += 1;
                        assert!(m.from[0] < 14.);
                    }
                    if m.role == Role::Solid {
                        assert!(m.from[0].max(m.to[0]) < first.from[0]);
                    }
                }
            }
        }
        assert_eq!(seams, 2);
        assert!(
            steps
                .iter()
                .any(|m| m.role == Role::Solid && m.width > 0.45)
        );
        assert!(job.simulation_gcode().contains(" F1380.000"));
    }
}

#[test]
fn ordinary_bridges_and_disabled_detection_bypass_reinforcement() {
    let mut profile = Profile::default();
    let mesh = arch();
    let ordinary = slice(&mesh, &profile);
    profile.put("extra_perimeters_on_overhangs", "1");
    assert_eq!(
        slice(&mesh, &profile).simulation_gcode(),
        ordinary.simulation_gcode()
    );
    let mesh = cantilever();
    profile.put("detect_overhang_wall", "0");
    let plain = slice(&mesh, &profile);
    assert_eq!(plain.distance(Role::Overhang), 0.);
    assert!(plain.distance(Role::Bridge) > 200.);
    profile.put("extra_perimeters_on_overhangs", "0");
    assert_eq!(
        slice(&mesh, &profile).simulation_gcode(),
        plain.simulation_gcode()
    );
}

#[test]
fn reinforcement_respects_infill_order_density_and_narrow_detection() {
    let mesh = cantilever();
    let mut p =
        Profile::from_json(r#"{"is_infill_first":1,"extra_perimeters_on_overhangs":1}"#).unwrap();
    let a = slice(&mesh, &p);
    let first = |job: &Job| {
        job.layers()[10]
            .moves
            .iter()
            .find(|m| m.extrude)
            .unwrap()
            .role
    };
    assert_eq!(first(&a), Role::Solid);
    let count = |job: &Job| {
        job.layers()[10]
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid)
            .count()
    };
    assert_eq!(count(&a), 16);
    p.put("detect_narrow_internal_solid_infill", "0");
    let b = slice(&mesh, &p);
    assert!(count(&b) > count(&a));
    p.put("sparse_infill_density", "0%");
    p.put("top_shell_layers", "0");
    p.put("bottom_shell_layers", "0");
    let c = slice(&mesh, &p);
    assert_eq!(count(&c), 0);
    assert_eq!(first(&c), Role::Overhang);
    assert_eq!(c.distance(Role::Overhang), a.distance(Role::Overhang));
    assert_eq!(b.distance(Role::Overhang), a.distance(Role::Overhang));
}

#[test]
fn the_strip_along_the_pillar_does_not_expand_into_the_reinforcement() {
    let mesh = cantilever();
    let mut profile =
        Profile::from_json(r#"{"extra_perimeters_on_overhangs":1,"solid_infill_direction":90}"#)
            .unwrap();
    let parts = mesh
        .triangles()
        .iter()
        .copied()
        .chain(
            mesh.triangles()
                .iter()
                .map(|t| t.map(|[x, y, z]| [x + 20., y, z])),
        )
        .collect();
    for (model, count) in [(mesh, 1), (support::from_faces(parts), 2)] {
        for generator in ["classic", "arachne"] {
            profile.put("wall_generator", generator);
            let job = slice(&model, &profile);
            let mut rows = 0;
            for m in &job.layers()[10].moves {
                if m.role == Role::Solid {
                    assert!((m.width - 0.43303).abs() < 0.0001);
                    if (m.from[1] - m.to[1]).abs() > 6. {
                        rows += 1;
                    }
                }
                if m.extrude {
                    assert!((m.from[0] - 28.) * (m.to[0] - 28.) > 0.);
                }
            }
            assert_eq!(rows, 8 * count);
            assert!((job.distance(Role::Overhang) - 285.66 * count as f64).abs() < 0.1);
        }
    }
}

#[test]
fn conical_overhangs_change_the_part_before_generating_bridges_and_supports() {
    let mesh = arch();
    let mut profile = Profile::from_json(r#"{"enable_support":1,"support_style":"snug"}"#).unwrap();
    let original = slice(&mesh, &profile);
    assert!(original.distance(Role::Bridge) > 0. && original.distance(Role::Support) > 0.);
    profile.put("make_overhang_printable", "1");
    profile.put("make_overhang_printable_angle", "90");
    assert_eq!(
        slice(&mesh, &profile).simulation_gcode(),
        original.simulation_gcode()
    );
    profile.put("make_overhang_printable_angle", "0");
    let column = slice(&mesh, &profile);
    for role in [
        Role::Overhang,
        Role::Support,
        Role::SupportInterface,
        Role::Bridge,
    ] {
        assert_eq!(column.distance(role), 0.);
    }
    assert!(
        column
            .layers()
            .iter()
            .all(|l| l.moves.iter().filter(|m| m.seam).count() == 1)
    );
    profile.put("make_overhang_printable", "0");
    assert_eq!(
        slice(&mesh, &profile).simulation_gcode(),
        original.simulation_gcode()
    );
}

#[test]
fn taper_is_cumulative_and_precedes_first_layer_and_xy_compensation() {
    let mesh = support::from_faces(
        terrace(4.)
            .triangles()
            .iter()
            .map(|t| {
                let mut f = t.map(|[x, y, z]| [x, y, 4. - z]);
                f.reverse();
                f
            })
            .collect(),
    );
    let mut p = Profile::from_json(include_str!("../examples/conical.json")).unwrap();
    p.put("xy_contour_compensation", "0.1");
    p.put("elefant_foot_compensation", "0.05");
    p.put("detect_overhang_wall", "0");
    let job = slice(&mesh, &p);
    for (i, l) in job.layers().iter().enumerate() {
        let x = l
            .moves
            .iter()
            .filter(|m| m.role == Role::OuterWall)
            .flat_map(|m| [m.from[0], m.to[0]]);
        let span = x.clone().fold(f64::NEG_INFINITY, f64::max) - x.fold(f64::INFINITY, f64::min);
        let shrink = (10usize.saturating_sub(i)) as f64 * (0.2 * 55f64.to_radians().tan() - 0.0001);
        let expected = 15.8 - 2. * shrink - if i == 0 { 0.1 } else { 0. };
        assert!((span - expected).abs() < 0.0001, "{i} {span} vs {expected}");
    }
}

#[test]
fn projected_neck_tapers_to_one_bead_and_classic_keeps_both_pillars() {
    let mesh = support::from_faces(
        arch()
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x, y, if z > 0. { z + 14. } else { z }]))
            .collect(),
    );
    let mut p=Profile::from_json(r#"{"make_overhang_printable":1,"detect_overhang_wall":0,"top_shell_layers":0,"bottom_shell_layers":0,"sparse_infill_density":"0%"}"#).unwrap();
    let job = slice(&mesh, &p);
    let neck = &job.layers()[67].moves;
    assert!(
        neck.iter()
            .any(|m| m.extrude && m.width > 0.52 && (m.from[0] - m.to[0]).abs() > 11.)
    );
    assert!(
        neck.iter()
            .filter(|m| m.extrude && (0.44..0.5).contains(&m.width))
            .count()
            >= 8
    );
    p.put("wall_generator", "classic");
    let classic = slice(&mesh, &p);
    assert!(classic.warning().is_some());
    assert_eq!(
        classic.layers()[66].moves.iter().filter(|m| m.seam).count(),
        2
    );
    assert_eq!(
        classic.layers()[67].moves.iter().filter(|m| m.seam).count(),
        1
    );
}

fn shelf() -> Mesh {
    support::from_faces(
        terrace(4.)
            .triangles()
            .iter()
            .map(|t| {
                let mut f = t.map(|[x, y, z]| [x, y, if z == 2. { 1.8 } else { 4. - z }]);
                f.reverse();
                f
            })
            .collect(),
    )
}

#[test]
fn a_horizontal_step_on_the_sampling_plane_uses_the_section_below() {
    // The binary STL stores 1.8 as 1.7999999523. The ninth sampling
    // plane must still coincide with the ledge at that same height.
    let mesh = shelf();
    let p = Profile::from_json(
        r#"{"initial_layer_print_height":0.3,"precise_z_height":0,"detect_overhang_wall":0}"#,
    )
    .unwrap();
    let job = slice(&mesh, &p);
    for (i, w) in [(8, 7.6), (9, 15.6)] {
        let x = job.layers()[i]
            .moves
            .iter()
            .filter(|m| m.role == Role::OuterWall)
            .flat_map(|m| [m.from[0], m.to[0]]);
        let span = x.clone().fold(f64::NEG_INFINITY, f64::max) - x.fold(f64::INFINITY, f64::min);
        assert!((span - w).abs() < 0.0001);
    }
}

#[test]
fn snug_ramp_contacts_follow_the_grid_and_the_vertical_gap() {
    let mut p = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    p.put("make_overhang_printable", "1");
    p.put("independent_support_layer_height", "0");
    p.put("high_precision_gcode", "1");
    for (model, angle, base, roof) in [
        (shelf(), "55", 1, 7),
        (shelf(), "70", 3, 8),
        (arch(), "70", 4, 8),
        (arch(), "71", 4, 9),
    ] {
        p.put("make_overhang_printable_angle", angle);
        let job = slice(&model, &p);
        for (i, l) in job.layers().iter().enumerate() {
            for (role, end) in [(Role::Support, base), (Role::SupportInterface, roof)] {
                assert_eq!(
                    l.moves.iter().any(|m| m.role == role),
                    i < end,
                    "angle {angle}, layer {i}, {role:?}"
                );
                for m in l.moves.iter().filter(|m| m.role == role) {
                    assert!(m.from.iter().zip(m.to).any(|(a, b)| (a - b).abs() >= 0.001));
                }
            }
        }
        assert_eq!(job.simulation_gcode(), slice(&model, &p).simulation_gcode());
    }
}

#[test]
fn normal_support_drops_a_single_narrow_bridge_but_respects_the_switch() {
    let mesh = support::from_faces(
        arch()
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x, y, if z > 0. { z + 14. } else { z }]))
            .collect(),
    );
    let mut p = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    p.put("make_overhang_printable", "1");
    p.put("make_overhang_printable_angle", "30");
    assert_eq!(slice(&mesh, &p).distance(Role::Support), 0.);
    p.put("support_remove_small_overhang", "0");
    assert!(slice(&mesh, &p).distance(Role::Support) > 0.);
}

#[test]
fn snug_interface_can_extend_below_a_contact_clipped_by_the_xy_gap() {
    let mut p = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    p.put("make_overhang_printable", "1");
    p.put("make_overhang_printable_angle", "78");
    let job = slice(&shelf(), &p);
    for (i, l) in job.layers().iter().enumerate() {
        assert_eq!(
            l.moves.iter().any(|m| m.role == Role::SupportInterface),
            (1..8).contains(&i)
        );
    }
}

#[test]
fn snug_anchors_wrap_both_sides_of_a_hole_without_crossing_it() {
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    profile.put("make_overhang_printable", "1");
    profile.put("make_overhang_printable_angle", "72");
    let job = slice(&shelf(), &profile);
    // The thin section at layer 8 previously had two unsupported sides.
    // OrcaSlicer v2.5.4 traces ~104 mm and ~96 mm on these layers.
    for (layer, role, expected) in [(2, Role::Support, 104.), (7, Role::SupportInterface, 96.)] {
        let mut length = 0.;
        let mut edges = [0.; 4];
        for m in job.layers()[layer].moves.iter().filter(|m| m.role == role) {
            let d = (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]);
            length += d;
            // Each whole span must lie outside the central square.
            let mut outside = false;
            for (i, total) in edges.iter_mut().enumerate() {
                let sign = if i < 2 { 1. } else { -1. };
                if [m.from, m.to]
                    .into_iter()
                    .all(|p| sign * (p[i % 2] - 18.) > 6.5)
                {
                    outside = true;
                    *total += d;
                }
            }
            assert!(outside, "{m:?}");
        }
        assert!(edges.into_iter().all(|len| len > 10.), "{edges:?}");
        assert!((length - expected).abs() < expected * 0.1, "{length}");
    }
}

#[test]
fn snug_first_layer_expansion_preserves_the_contact_region() {
    let mut p = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    p.put("make_overhang_printable", "1");
    p.put("make_overhang_printable_angle", "55");
    let expanded = slice(&shelf(), &p);
    p.put("raft_first_layer_expansion", "0");
    let plain = slice(&shelf(), &p);
    assert!(expanded.distance(Role::Support) > plain.distance(Role::Support) * 10.);
    let interface = |job: &Job| {
        job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.role == Role::SupportInterface)
            .map(|m| (m.from, m.to))
            .collect::<Vec<_>>()
    };
    assert!(!interface(&plain).is_empty());
    assert_eq!(interface(&plain), interface(&expanded));
    for m in expanded.layers()[0]
        .moves
        .iter()
        .filter(|m| m.role == Role::Support)
    {
        for p in [m.from, m.to] {
            assert!(p.into_iter().all(|v| (v - 18.).abs() <= 9.801), "{m:?}");
        }
    }
}

#[test]
fn snug_xy_expansion_widens_columns_below_the_actual_contact() {
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    profile.put("support_expansion", "1");
    let job = slice(&arch(), &profile);
    let half_depth = |layer: usize, role| {
        job.layers()[layer]
            .moves
            .iter()
            .filter(|m| m.role == role)
            .flat_map(|m| [m.from, m.to])
            .map(|p| (p[1] - 14.).abs())
            .fold(0., f64::max)
    };
    // The arch is eight mm deep. The support terminates at the
    // underside of the arch, with a wider base and intermediate roof.
    for (layer, role, edge) in [
        (2, Role::Support, 4.821),
        (7, Role::SupportInterface, 4.821),
        (8, Role::SupportInterface, 3.821),
    ] {
        let measured = half_depth(layer, role);
        assert!((measured - edge).abs() < 0.002, "{layer}: {measured}");
    }
}

#[test]
fn excluding_bridge_fill_preserves_the_four_unsupported_corners() {
    let mut profile = Profile::from_json(include_str!("../examples/bridge_supports.json")).unwrap();
    let mesh = shelf();
    for generator in ["classic", "arachne"] {
        profile.put("wall_generator", generator);
        let job = slice(&mesh, &profile);
        for (i, role) in [(2, Role::Support), (5, Role::SupportInterface)] {
            let mut corners = [false; 4];
            for m in job.layers()[i].moves.iter().filter(|m| m.role == role) {
                let quadrant = |[x, y]: [f64; 2]| {
                    assert!((x - 18.).abs() > 6. && (y - 18.).abs() > 6.);
                    usize::from(x > 18.) + 2 * usize::from(y > 18.)
                };
                assert_eq!(quadrant(m.from), quadrant(m.to));
                corners[quadrant(m.from)] = true;
            }
            assert_eq!(corners, [true; 4]);
        }
    }
}

#[test]
fn excluding_anchored_walls_keeps_support_under_infill_without_a_bottom_shell() {
    let profile = Profile::from_json(r#"{"enable_support":1,"support_style":"snug","bridge_no_support":1,"bottom_shell_layers":0}"#).unwrap();
    let job = slice(&arch(), &profile);
    let extent = job.layers()[8]
        .moves
        .iter()
        .filter(|m| m.role == Role::SupportInterface)
        .flat_map(|m| [m.from, m.to])
        .map(|p| (p[1] - 14.).abs())
        .fold(0., f64::max);
    assert!((3.41..3.43).contains(&extent), "{extent}");
    assert!(
        !job.layers()[10]
            .moves
            .iter()
            .any(|m| m.role == Role::Bridge)
    );
}

#[test]
fn larger_round_bridge_strands_trim_the_support_roof_without_lowering_it() {
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    profile.put("thick_bridges", "1");
    let mesh = arch();
    for (flow, end) in [("0.8", 8), ("1", 8), ("1.2", 7)] {
        profile.put("bridge_flow", flow);
        let job = slice(&mesh, &profile);
        for (i, layer) in job.layers().iter().enumerate() {
            let has = |role| layer.moves.iter().any(|m| m.role == role);
            assert_eq!(has(Role::Support), i < 6);
            assert_eq!(has(Role::SupportInterface), (6..end).contains(&i));
            assert_eq!(has(Role::Bridge), i == 10);
        }
    }
}

#[test]
fn zero_top_gap_uses_bottom_surface_only_when_the_bridge_is_supported() {
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    profile.put("support_top_z_distance", "0");
    let mesh = arch();
    for (enabled, skip, supported) in [("1", "0", true), ("1", "1", false), ("0", "0", false)] {
        profile.put("enable_support", enabled);
        profile.put("bridge_no_support", skip);
        let job = slice(&mesh, &profile);
        let has = |role| job.layers()[10].moves.iter().any(|m| m.role == role);
        assert_eq!(has(Role::Bottom), supported);
        assert_eq!(has(Role::Bridge), !supported);
        assert!(has(Role::Overhang));
    }
}

fn rotated_cantilever() -> Mesh {
    let (sin, cos) = 30f64.to_radians().sin_cos();
    support::from_faces(
        cantilever()
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x * cos - y * sin, x * sin + y * cos, z]))
            .collect(),
    )
}

#[test]
fn short_adjacent_interface_rows_join_around_a_rotated_tip() {
    let mesh = rotated_cantilever();
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    profile.put("bridge_no_support", "1");
    let job = slice(&mesh, &profile);
    for layer in &job.layers()[6..9] {
        let chains = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::SupportInterface)
            .fold((0, None), |(n, prev), m| {
                (n + usize::from(prev != Some(m.from)), Some(m.to))
            })
            .0;
        assert_eq!(chains, 2);
    }
}

#[test]
fn zero_gap_tree_needs_a_roof_and_no_bridge_exclusion_for_bottom_skin() {
    let mut profile = Profile::from_json(
        r#"{"enable_support":1,"support_type":"tree(auto)","support_top_z_distance":0}"#,
    )
    .unwrap();
    let mesh = arch();
    for (limit, roof, supported) in [("0", "3", true), ("10", "3", false), ("0", "0", false)] {
        profile.put("max_bridge_length", limit);
        profile.put("support_interface_top_layers", roof);
        let job = slice(&mesh, &profile);
        let has = |role| job.layers()[10].moves.iter().any(|m| m.role == role);
        assert_eq!(has(Role::Bottom), supported);
        assert_eq!(has(Role::Bridge), !supported);
    }
}

#[test]
fn a_two_wall_shelf_has_one_long_interface_line_on_each_side() {
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    profile.put("wall_loops", "2");
    profile.put("bridge_no_support", "1");
    let mesh = shelf();
    for mode in ["classic", "arachne"] {
        profile.put("wall_generator", mode);
        let job = slice(&mesh, &profile);
        for layer in &job.layers()[5..8] {
            let mut sides = [0; 2];
            let mut distance = 0.;
            for m in layer
                .moves
                .iter()
                .filter(|m| m.role == Role::SupportInterface)
            {
                let dx = m.to[0] - m.from[0];
                let dy = m.to[1] - m.from[1];
                distance += dx.hypot(dy);
                if (m.from[1] - 18.) * (m.to[1] - 18.) < 0. {
                    let x = m.from[0] - 18.;
                    assert!(dx.abs() < 1e-5 && x.abs() > 7.6 && dy.abs() > 15.);
                    sides[usize::from(x > 0.)] += 1;
                }
            }
            assert_eq!(sides, [1, 1]);
            assert!((76.5..78.).contains(&distance), "{mode} {distance}");
        }
    }
}

#[test]
fn a_partial_turn_stops_short_of_the_next_row() {
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    profile.put("wall_loops", "4");
    profile.put("bridge_no_support", "1");
    let job = slice(&cantilever(), &profile);
    let pitch = 0.4 - 0.2 * (1. - std::f64::consts::FRAC_PI_4);
    let y = 14. + 2.5 + pitch;
    let mut tip = false;
    for m in job.layers()[2]
        .moves
        .iter()
        .filter(|m| m.role == Role::Support)
    {
        // The chamfer leading into the long horizontal row must remain,
        // with no second extrusion on the nearby parallel edge.
        for [x, v] in [m.from, m.to] {
            if x > 23. && x < 24. && (v - (y - 0.8 * pitch)).abs() < 0.001 {
                tip = true;
            }
        }
        if (m.from[0] - m.to[0]).abs() > 5. {
            assert!(
                ((m.from[1] - 14.).abs() - (y - 14.)).abs() < 0.001
                    || (m.from[1] - 14.).abs() > 3.8
            );
        }
    }
    assert!(tip);
}

#[test]
fn a_deep_free_edge_is_printed_even_when_both_rows_are_connected() {
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    profile.put("wall_loops", "3");
    profile.put("bridge_no_support", "1");
    profile.put("support_interface_spacing", "0.3");
    let job = slice(&cantilever(), &profile);
    let row = job.layers()[8]
        .moves
        .windows(3)
        .find(|group| {
            let middle = &group[1];
            group.iter().all(|m| m.role == Role::SupportInterface)
                && middle.from[0] > 25.8
                && middle.to[0] > 25.8
                && (middle.to[1] - middle.from[1]).abs() > 7.6
        })
        .expect("return around the unfilled outer edge");
    for p in [row[0].from, row[2].to] {
        assert!((p[0] - 25.406).abs() < 0.001);
    }
}

// Lengths of the continuous support paths on layer 3 of cantilever-30
// from OrcaSlicer 2.5.4. Path direction and travel order may differ.
fn check_rotated_paths(style: &str, walls: &str, angle: &str, expected: &[f64], tolerance: f64) {
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    profile.put("support_style", style);
    profile.put("wall_loops", walls);
    profile.put("bridge_no_support", "1");
    profile.put("support_angle", angle);
    let mesh = rotated_cantilever();
    let job = slice(&mesh, &profile);
    for layer in &job.layers()[1..6] {
        let mut lengths = Vec::<f64>::new();
        let mut last = None;
        for m in layer.moves.iter().filter(|m| m.role == Role::Support) {
            if Some(m.from) != last {
                lengths.push(0.);
            }
            *lengths.last_mut().unwrap() += (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]);
            last = Some(m.to);
        }
        lengths.sort_by(f64::total_cmp);
        assert_eq!(lengths.len(), expected.len(), "{lengths:?}");
        for (got, want) in lengths.iter().zip(expected) {
            assert!((got - want).abs() < tolerance, "{lengths:?}");
        }
    }
}

#[test]
fn rotated_row_gap_keeps_its_trimmed_return_and_two_separate_caps() {
    check_rotated_paths("snug", "3", "0", &[4.39, 6.70, 39.68], 0.25);
}

#[test]
fn rotated_vertical_rows_extend_to_the_nearby_corner() {
    check_rotated_paths("snug", "3", "90", &[11.51, 34.80], 0.25);
}

#[test]
fn oblique_turns_have_short_anchors_at_both_ends() {
    check_rotated_paths("snug", "4", "45", &[21.39, 23.99], 0.25);
}

#[test]
fn grid_skip_bridge_keeps_anchored_rows_at_the_edge_of_the_column() {
    let p =
        Profile::from_json(r#"{"enable_support":1,"support_style":"grid","bridge_no_support":1}"#)
            .unwrap();
    let job = slice(&cantilever(), &p);
    for layer in &job.layers()[1..6] {
        let paths = layer.moves.iter().filter(|m| m.role == Role::Support);
        let length = paths
            .clone()
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum::<f64>();
        assert!((length - 68.71).abs() < 0.05, "{length}");
        for dy in [-2.857, 2.857] {
            assert!(paths.clone().any(|m| {
                (m.from[1] - 14. - dy).abs() < 0.001
                    && (m.to[1] - 14. - dy).abs() < 0.001
                    && (m.from[0].min(m.to[0]) - 14.529).abs() < 0.001
                    && (m.from[0].max(m.to[0]) - 26.571).abs() < 0.001
            }));
        }
    }
}

#[test]
fn grid_columns_can_be_wider_than_the_contact_below_a_bridge() {
    let p = Profile::from_json(
        r#"{"enable_support":1,"support_style":"grid","support_line_width":0.5}"#,
    )
    .unwrap();
    let job = slice(&arch(), &p);
    for (i, layer) in job.layers().iter().enumerate().take(10) {
        let has = |role| layer.moves.iter().any(|m| m.role == role);
        assert_eq!(has(Role::Support), i < 8);
        assert_eq!(has(Role::SupportInterface), (6..9).contains(&i));
        if i >= 6 {
            for m in layer.moves.iter().filter(|m| m.role == Role::Support) {
                assert!((m.from[0] - 20.).abs() > 6.3 && (m.to[0] - 20.).abs() > 6.3);
            }
        }
    }
}

#[test]
fn crossed_interface_shares_boundaries_around_the_center_post() {
    let p = Profile::from_json(
        r#"{"enable_support":1,"support_style":"grid","support_interface_pattern":"grid"}"#,
    )
    .unwrap();
    let job = slice(&shelf(), &p);
    let paths = job.layers()[7]
        .moves
        .iter()
        .filter(|m| m.role == Role::SupportInterface);
    for axis in 0..2 {
        assert_eq!(
            paths
                .clone()
                .filter(|m| (m.from[axis] - m.to[axis]).abs() > 17.)
                .count(),
            4
        );
    }
    let length = paths
        .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
        .sum::<f64>();
    // OrcaSlicer 2.5.4 prints 275.79 mm. The order of connections can vary.
    assert!((length / 275.79 - 1.).abs() < 0.02, "{length}");
}

#[test]
fn grid_foot_bevels_the_acute_intersection_of_model_and_cell() {
    let p = Profile::from_json(r#"{"enable_support":1,"support_style":"grid","support_angle":45}"#)
        .unwrap();
    let job = slice(&rotated_cantilever(), &p);
    let left = job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.role == Role::Support)
        .flat_map(|m| [m.from[0], m.to[0]])
        .fold(f64::INFINITY, f64::min);
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let center = 10. + 8. * cos - 4. * sin;
    assert!((left - center + 10.222).abs() < 0.01, "{left}");
}

#[test]
fn grid_rows_at_the_edge_of_a_raft_do_not_double_back() {
    let mut profile = raft_profile();
    profile.put("enable_support", "1");
    profile.put("independent_support_layer_height", "0");
    let job = slice(&arch(), &profile);
    let paths = job.layers()[1]
        .moves
        .iter()
        .filter(|m| m.role == Role::Support);
    // Five horizontal rows across the gap, joined by four turns.
    assert_eq!(paths.clone().count(), 9);
    let length = paths
        .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
        .sum::<f64>();
    assert!((length - 31.43).abs() < 0.01, "{length}");
}

#[test]
fn vertical_grid_follows_both_sides_of_a_hole_before_turning() {
    check_rotated_paths("grid", "3", "90", &[8., 14.93, 31.74, 39.71], 0.02);
}

fn critical_trees() -> Profile {
    Profile::from_json(include_str!("../examples/critical_trees.json")).unwrap()
}

fn supported_layers(job: &Job) -> Vec<usize> {
    job.layers()
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            l.moves
                .iter()
                .any(|m| matches!(m.role, Role::Support | Role::SupportInterface))
                .then_some(i + 1)
        })
        .collect()
}

fn sloping_wall(end: f64) -> Mesh {
    let ring = |x, z| vec![[0., 0., z], [x, 0., z], [x, 8., z], [0., 8., z]];
    support::from_faces(support::loft(
        vec![ring(8., 0.), ring(8., 1.), ring(end, 5.), ring(end, 6.)],
        [4., 4.],
    ))
}

#[test]
fn tilted_grid_trims_the_shadow_before_snapping_to_a_cell() {
    let mut profile = Profile::from_json(include_str!("../examples/tilt.json")).unwrap();
    profile.put("support_style", "grid");
    profile.put("build_plate_tilt_y", "-45");
    let job = slice(&sloping_wall(16.), &profile);
    // The projected overhang crosses a cell boundary inside the
    // vertical foot. The first unoccupied cell starts at x=18 mm.
    let left = job.layers()[1]
        .moves
        .iter()
        .filter(|m| m.role == Role::Support)
        .flat_map(|m| [m.from[0], m.to[0]])
        .reduce(f64::min)
        .unwrap();
    assert!((left - 18.).abs() < 0.002, "{left}");
}

#[test]
fn tilted_plate_routes_a_shallow_slope_to_grid_snug_and_tree_contacts() {
    let mesh = sloping_wall(13.6);
    let mut profile = Profile::from_json(include_str!("../examples/tilt.json")).unwrap();
    for (x, y) in [("0", "0"), ("0", "30"), ("-30", "0"), ("30", "0")] {
        profile.put("build_plate_tilt_x", x);
        profile.put("build_plate_tilt_y", y);
        assert!(supported_layers(&slice(&mesh, &profile)).is_empty());
    }
    profile.put("build_plate_tilt_x", "0");
    profile.put("build_plate_tilt_y", "-30");
    assert_eq!(
        supported_layers(&slice(&mesh, &profile)),
        (1..=22).collect::<Vec<_>>()
    );
    profile.put("support_style", "grid");
    let grid = slice(&mesh, &profile);
    assert_eq!(supported_layers(&grid), (1..=23).collect::<Vec<_>>());
    for i in [10, 21] {
        let moves = &grid.layers()[i - 1].moves;
        assert!(moves.iter().any(|m| m.role == Role::Support));
        assert!(moves.iter().any(|m| m.role == Role::SupportInterface));
    }
    profile.put("support_type", "tree(auto)");
    profile.put("max_bridge_length", "0");
    for style in ["organic", "tree_slim"] {
        profile.put("support_style", style);
        let tree = slice(&mesh, &profile);
        assert_eq!(supported_layers(&tree), (1..=23).collect::<Vec<_>>());
        if style == "organic" {
            // The final unsupported strip runs from Y=10 to Y=18.
            // A tip should straddle each end after clearance clipping.
            let ends = tree.layers()[22]
                .moves
                .iter()
                .filter(|m| m.role == Role::Support)
                .flat_map(|m| [m.from[1], m.to[1]]);
            assert!(ends.clone().any(|y| y < 9.8));
            assert!(ends.clone().any(|y| y > 18.2));
        }
        assert!(
            tree.layers()
                .iter()
                .flat_map(|l| &l.moves)
                .all(|m| m.role != Role::SupportInterface)
        );
    }
}

#[test]
fn critical_trees_separate_bridges_from_free_corners_in_every_style() {
    let mut p = critical_trees();
    p.put("max_bridge_length", "0");
    for style in ["organic", "tree_slim", "tree_strong", "tree_hybrid"] {
        p.put("support_style", style);
        assert!(supported_layers(&slice(&arch(), &p)).is_empty());
        assert_eq!(
            supported_layers(&slice(&rotated_cantilever(), &p)),
            (1..=9).collect::<Vec<_>>()
        );
    }
    p.put("support_critical_regions_only", "0");
    assert!(!supported_layers(&slice(&arch(), &p)).is_empty());
}

fn free_ledge(reach: f64) -> Mesh {
    support::from_faces(
        cantilever()
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [if x == 16. { 4. + reach } else { x }, y, z]))
            .collect(),
    )
}

#[test]
fn critical_reach_starts_at_the_boundary_of_the_supported_strip() {
    let mut p = critical_trees();
    p.put("support_remove_small_overhang", "0");
    for (reach, needed) in [(3.49, false), (3.51, true)] {
        assert_eq!(
            !supported_layers(&slice(&free_ledge(reach), &p)).is_empty(),
            needed
        );
    }
}

#[test]
fn tree_bridge_limit_tests_anchored_walls_and_fill_independently() {
    let mesh = arch();
    let mut p = critical_trees();
    p.put("support_critical_regions_only", "0");
    let mut roof = |limit: &str| {
        p.put("max_bridge_length", limit);
        let job = slice(&mesh, &p);
        (
            job.distance(Role::Support),
            job.distance(Role::SupportInterface),
        )
    };
    let full = roof("0");
    // A 12 mm opening has 12.4 mm extended wall spans. The fill
    // anchors reach farther into both pillars, to about 13.576 mm.
    assert_eq!(roof("12.39"), full);
    let partial = roof("12.41");
    assert!(partial.0 > 0. && partial.1 > 0. && partial.1 < full.1);
    assert_eq!(roof("13.55"), partial);
    assert_eq!(roof("13.6"), (0., 0.));
    p.put("wall_loops", "2");
    assert!(slice(&mesh, &p).distance(Role::SupportInterface) > 0.);
    p.put("max_bridge_length", "14.7");
    assert!(supported_layers(&slice(&mesh, &p)).is_empty());
}

#[test]
fn overhang_splits_can_leave_only_one_free_edge_on_a_rotated_bridge() {
    // Match the source coordinates of the binary arch-30 fixture.
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let mesh = support::from_faces(
        arch()
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [30. + x * cos - y * sin, 30. + x * sin + y * cos, z]))
            .collect(),
    );
    let mut profile = critical_trees();
    profile.put("support_critical_regions_only", "0");
    profile.put("max_bridge_length", "16");
    profile.put("detect_overhang_wall", "0");
    assert!(supported_layers(&slice(&mesh, &profile)).is_empty());
    profile.put("detect_overhang_wall", "1");
    let job = slice(&mesh, &profile);
    assert_eq!(supported_layers(&job), (1..=9).collect::<Vec<_>>());
    assert_eq!(job.distance(Role::SupportInterface), 0.);
    // In the local coordinates of the bridge, the unsupported side
    // runs along y = 8. The rest of the contact should be clear.
    for tip in job.layers()[8]
        .moves
        .iter()
        .filter(|m| m.role == Role::Support)
    {
        let [x, y] = tip.to;
        assert!(((y - 40.) * cos - (x - 40.) * sin - 8.).abs() < 1.);
    }
    profile.put("wall_loops", "2");
    let two = slice(&mesh, &profile);
    assert!(two.distance(Role::SupportInterface) > 0.);
    assert!(
        two.layers()[8]
            .moves
            .iter()
            .any(|m| m.role == Role::Support)
    );
}

#[test]
fn tree_bridge_limit_checks_both_dimensions_and_respects_bottom_shells() {
    let mut p = critical_trees();
    for (reach, below, above) in [(3.51, "7.35", "7.36"), (9., "9.46", "9.47")] {
        let mesh = free_ledge(reach);
        p.put("bottom_shell_layers", "3");
        p.put("max_bridge_length", below);
        assert!(slice(&mesh, &p).distance(Role::SupportInterface) > 0.);
        p.put("max_bridge_length", above);
        let direct = slice(&mesh, &p);
        assert_eq!(supported_layers(&direct), (1..=9).collect::<Vec<_>>());
        assert_eq!(direct.distance(Role::SupportInterface), 0.);
        // The middle is bridged. Branches must cover both side walls
        // and the free end, leaving the center open on the contact layer.
        let points = direct.layers()[8]
            .moves
            .iter()
            .filter(|m| m.role == Role::Support)
            .map(|m| m.to)
            .collect::<Vec<_>>();
        assert!(points.iter().any(|q| q[1] < 11.));
        assert!(points.iter().any(|q| q[1] > 17.));
        assert!(points.iter().any(|q| q[0] > 13. + reach));
        assert!(
            points
                .iter()
                .all(|q| q[0] > 13. + reach || (q[1] - 14.).abs() > 3.)
        );
        p.put("bottom_shell_layers", "0");
        assert!(slice(&mesh, &p).distance(Role::SupportInterface) > 0.);
    }
}

#[test]
fn organic_edges_restore_interfaces_for_narrow_beads_and_large_tips() {
    let mesh = free_ledge(3.51);
    for (key, value, contact) in [
        ("wall_loops", "2", 9),
        ("support_line_width", "0.35", 9),
        ("tree_support_tip_diameter", "1.2", 9),
        ("support_top_z_distance", "0", 10),
    ] {
        let mut p = critical_trees();
        p.put(key, value);
        let job = slice(&mesh, &p);
        for (i, l) in job.layers().iter().enumerate() {
            let has = |role| l.moves.iter().any(|m| m.role == role);
            assert_eq!(
                has(Role::SupportInterface),
                (contact - 3..contact).contains(&i),
                "{key} {i}"
            );
            assert_eq!(has(Role::Support), i < contact - 3, "{key} {i}");
        }
        let tips = job.layers()[contact - 4]
            .moves
            .iter()
            .filter(|m| m.role == Role::Support);
        assert!(tips.clone().any(|m| m.to[1] < 11.));
        assert!(tips.into_iter().any(|m| m.to[1] > 17.));
    }
}

#[test]
fn normal_support_expansion_does_not_change_tree_contacts() {
    let mesh = free_ledge(3.51);
    for style in ["organic", "tree_slim", "tree_strong", "tree_hybrid"] {
        let mut p = critical_trees();
        p.put("support_style", style);
        let baseline = slice(&mesh, &p).simulation_gcode();
        for expansion in ["-1", "1"] {
            p.put("support_expansion", expansion);
            assert_eq!(slice(&mesh, &p).simulation_gcode(), baseline);
        }
    }
}

fn with_floating_tip(base: &Mesh, y0: f64) -> Mesh {
    let mut faces = base.triangles().to_vec();
    faces.extend(
        stock(2., false)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [10. + 0.5 * x, y0 + 0.5 * y, 2. + z])),
    );
    support::from_faces(faces)
}

#[test]
fn floating_tip_gets_an_expanded_organic_contact_in_critical_only_mode() {
    let mesh = with_floating_tip(&stock(4., false), 10.);
    let mut p = critical_trees();
    p.put("max_bridge_length", "50");
    let job = slice(&mesh, &p);
    assert_eq!(supported_layers(&job), (1..=9).collect::<Vec<_>>());
    let contact = job.layers()[8]
        .moves
        .iter()
        .filter(|m| m.role == Role::SupportInterface);
    // A 0.2 mm expansion minus half the bead pitch at either end.
    let ys = contact.clone().flat_map(|m| [m.from[1], m.to[1]]);
    let span = ys.clone().fold(f64::NEG_INFINITY, f64::max) - ys.fold(f64::INFINITY, f64::min);
    assert!((span - 4.043).abs() < 0.005, "{span}");
    assert!(contact.into_iter().all(|m| m.to[0] > 19. && m.to[1] > 19.));
    p.put("tree_support_auto_brim", "0");
    p.put("tree_support_brim_width", "1");
    assert_eq!(job.simulation_gcode(), slice(&mesh, &p).simulation_gcode());
}

#[test]
fn shelf_has_no_isolated_anchors_around_microscopic_holes() {
    let mut profile = critical_trees();
    profile.put("support_style", "tree_slim");
    let job = slice(&shelf(), &profile);
    let pitch = 0.4 - 0.2 * (1. - std::f64::consts::FRAC_PI_4);
    let dist = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    for layer in &job.layers()[1..5] {
        let mut anchors = 0;
        for path in layer
            .moves
            .split(|m| m.role != Role::Support)
            .filter(|s| !s.is_empty())
        {
            if dist(path[0].from, path.last().unwrap().to) > 0.3 {
                // A real loop remains after the six-pitch lead. Before
                // cleaning the offset, some loops were under 0.02 mm.
                let length: f64 = path.iter().map(|m| dist(m.from, m.to)).sum();
                assert!(length > 6. * pitch + 0.1, "short anchored wall: {length}");
                anchors += 1;
            }
        }
        assert!(anchors > 0);
    }
}

#[test]
fn tree_cross_sections_are_identical_across_thread_counts() {
    let mesh = sloping_wall(13.6);
    let mut profile = Profile::from_json(include_str!("../examples/tilt.json")).unwrap();
    profile.put("support_type", "tree(auto)");
    profile.put("support_style", "tree_slim");
    profile.put("max_bridge_length", "0");
    profile.put("tree_support_wall_count", "2");
    let run = |threads| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(|| {
                let job = slice(&mesh, &profile);
                assert!(job.distance(Role::Support) > 0.);
                job.simulation_gcode()
            })
    };
    assert!(run(1) == run(4));
}

#[test]
fn hybrid_wall_batches_preserve_full_moves_across_widths_and_raft_layers() {
    let mesh = elevated_arch(8.);
    let mut profile = Profile::from_json(include_str!("../examples/hybrid.json")).unwrap();
    profile.put("support_line_width", "0.5");
    profile.put("initial_layer_line_width", "0.55");
    profile.put("small_support_perimeter_threshold", "100");
    profile.put("infill_combination", "1");
    for (count, raft) in [("0", "0"), ("1", "2"), ("2", "0")] {
        profile.put("tree_support_wall_count", count);
        profile.put("raft_layers", raft);
        let run = |threads| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(|| {
                    let job = slice(&mesh, &profile);
                    let support: Vec<_> = job
                        .layers()
                        .iter()
                        .filter(|layer| {
                            layer
                                .moves
                                .iter()
                                .any(|m| m.role == Role::Support && m.small_perimeter)
                        })
                        .collect();
                    assert!(support.len() > 32);
                    assert!(
                        support[20]
                            .moves
                            .iter()
                            .filter(|m| m.role == Role::Support)
                            .all(|m| (m.width - 0.5).abs() < 1e-8)
                    );
                    job.simulation_gcode()
                })
        };
        assert!(run(1) == run(4), "walls={count}, raft={raft}");
    }
}

#[test]
fn hollow_tree_walls_start_inside_and_leave_a_pitch_scaled_seam() {
    let mesh = with_floating_tip(&stock(4., false), 10.);
    let mut profile = critical_trees();
    profile.put("support_style", "tree_slim");
    for width in [0.4, 0.5] {
        profile.put("support_line_width", &width.to_string());
        let pitch = width - 0.2 * (1. - std::f64::consts::FRAC_PI_4);
        for count in [1, 2] {
            profile.put("tree_support_wall_count", &count.to_string());
            let job = slice(&mesh, &profile);
            let paths: Vec<_> = job.layers()[8]
                .moves
                .split(|m| m.role != Role::Support)
                .filter(|s| !s.is_empty())
                .collect();
            assert_eq!(paths.len(), count);
            let dist = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
            for (i, path) in paths.into_iter().enumerate() {
                let end = path.last().unwrap().to;
                let start = path[0].from;
                if i == 0 {
                    assert!(dist(start, end) > width);
                    // The internal lead, including its radial connector,
                    // starts six spacings before the wall.
                    let mut lead = 0.;
                    for m in path {
                        lead += dist(m.from, m.to);
                        if lead >= 6. * pitch - 0.002 {
                            assert!((lead - 6. * pitch).abs() < 0.002, "{lead}");
                            assert!((dist(m.to, end) - 0.15 * pitch).abs() < 0.003);
                            break;
                        }
                    }
                    assert!(lead >= 6. * pitch - 0.002);
                } else {
                    assert!((dist(start, end) - 0.15 * pitch).abs() < 0.003);
                }
            }
        }
    }
}

#[test]
fn direct_branches_follow_floating_corners_without_an_interface() {
    let mesh = with_floating_tip(&stock(4., false), 10.);
    for style in ["tree_slim", "tree_strong", "tree_hybrid"] {
        let mut p = critical_trees();
        p.put("support_style", style);
        p.put("support_ironing", "1");
        let job = slice(&mesh, &p);
        assert_eq!(supported_layers(&job), (1..=9).collect::<Vec<_>>());
        assert_eq!(job.distance(Role::SupportInterface), 0.);
        assert_eq!(job.distance(Role::SupportIroning), 0.);
        for (i, want) in [(0, 12.916), (1, 8.88), (8, 8.634)] {
            let xs = job.layers()[i]
                .moves
                .iter()
                .filter(|m| m.role == Role::Support)
                .flat_map(|m| [m.from[0], m.to[0]]);
            let width =
                xs.clone().fold(f64::NEG_INFINITY, f64::max) - xs.fold(f64::INFINITY, f64::min);
            assert!((width - want).abs() < 0.03, "{style} {i} {width}");
        }
        // With regular detection the overhang takes priority at the same XY.
        p.put("support_critical_regions_only", "0");
        let regular = slice(&mesh, &p);
        assert!(regular.distance(Role::SupportInterface) > 0.);
        assert!(regular.distance(Role::SupportIroning) > 0.);
    }
}

#[test]
fn hybrid_tree_keeps_both_kinds_of_contact_on_the_same_layer() {
    let mesh = with_floating_tip(&cantilever(), 20.);
    let mut p = critical_trees();
    p.put("support_style", "tree_hybrid");
    let job = slice(&mesh, &p);
    let moves = &job.layers()[8].moves;
    assert!(
        moves
            .iter()
            .any(|m| m.role == Role::Support && m.to[1] > 25.)
    );
    assert!(moves.iter().any(|m| m.role == Role::SupportInterface));
    assert!(
        moves
            .iter()
            .filter(|m| m.role == Role::SupportInterface)
            .all(|m| m.to[1] < 25.)
    );
}

#[test]
fn organic_roof_uses_the_model_grid_and_tip_clearance() {
    let mut p = critical_trees();
    p.put("support_critical_regions_only", "0");
    p.put("max_bridge_length", "0");
    let mesh = arch();
    let job = slice(&mesh, &p);
    // Thirteen rows per layer with twelve short turns. The model
    // clearance excludes a full return along each of the pillars.
    let expected = 3. * (13. * (8. - 0.35708) + 12. * 0.85708);
    assert!((job.distance(Role::SupportInterface) - expected).abs() < 0.01);
    p.put("tree_support_tip_diameter", "1.6");
    let wide = slice(&mesh, &p);
    let xs = wide.layers()[8]
        .moves
        .iter()
        .filter(|m| m.role == Role::SupportInterface)
        .flat_map(|m| [m.from[0], m.to[0]]);
    let span = xs.clone().fold(f64::NEG_INFINITY, f64::max) - xs.fold(f64::INFINITY, f64::min);
    assert!((span - 9.633).abs() < 0.005, "{span}");
}

#[test]
fn critical_only_at_zero_gap_keeps_the_bridge_and_ignores_normal_supports() {
    let mut p = critical_trees();
    p.put("max_bridge_length", "0");
    p.put("support_top_z_distance", "0");
    let mesh = arch();
    let job = slice(&mesh, &p);
    let underside = &job.layers()[10].moves;
    assert!(underside.iter().any(|m| m.role == Role::Bridge));
    assert!(!underside.iter().any(|m| m.role == Role::Bottom));
    p.put("support_type", "normal(auto)");
    p.put("support_style", "snug");
    let normal = slice(&mesh, &p);
    assert!(!supported_layers(&normal).is_empty());
    p.put("support_critical_regions_only", "0");
    assert_eq!(
        normal.simulation_gcode(),
        slice(&mesh, &p).simulation_gcode()
    );
}

#[test]
fn narrow_tip_growth_respects_height_and_sampling_interval() {
    let p = critical_trees();
    // After 1.8 mm the first expanded section ends at 2 mm. The small
    // shoulder has no corner beyond the ordinary cantilever threshold.
    for (z, expected) in [(1.8, true), (2., false), (16.8, false)] {
        let mesh = support::from_faces(
            cantilever()
                .triangles()
                .iter()
                .map(|t| {
                    t.map(|[x, y, h]| {
                        [
                            if x == 16. { 6.5 } else { x },
                            y,
                            if h == 0. { 0. } else { h - 2. + z },
                        ]
                    })
                })
                .collect(),
        );
        let job = slice(&mesh, &p);
        assert_eq!(!supported_layers(&job).is_empty(), expected, "{z}");
    }
}

#[test]
fn sparse_returns_follow_the_bore_and_respect_the_anchor_limit() {
    use geo::{Intersects, Line, Rect};
    let mesh = stock(2., true);
    let bore = Rect::new((12., 12.), (16., 16.));
    for (limit, chains) in [("20", 1), ("0", 6)] {
        let mut profile = sparse_roof("limited");
        profile.put("infill_anchor_max", limit);
        let job = slice(&mesh, &profile);
        for layer in &job.layers()[3..7] {
            let paths: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| m.role == Role::Sparse)
                .collect();
            assert!(paths.len() >= 6);
            for m in &paths {
                assert!(!bore.intersects(&Line::new(m.from, m.to)));
            }
            assert_eq!(
                1 + paths.windows(2).filter(|p| p[0].to != p[1].from).count(),
                chains,
                "limit {limit}"
            );
        }
    }
}

#[test]
fn intermediate_ledges_filter_the_bridge_and_its_anchor_together() {
    for inset in [1., 1.5, 4.] {
        let mesh = terrace(inset);
        for filter in ["disabled", "limited", "nofilter"] {
            let job = slice(&mesh, &sparse_roof(filter));
            let expected = inset > 1. || filter == "nofilter";
            let has = |i: usize, role| job.layers()[i].moves.iter().any(|m| m.role == role);
            assert_eq!(has(7, Role::InternalBridge), expected, "{inset} {filter}");
            assert_eq!(has(6, Role::Solid), expected, "{inset} {filter}");
            assert_eq!(has(7, Role::Solid), !expected, "{inset} {filter}");
        }
    }
}

#[test]
fn compact_roofs_fit_two_loops_instead_of_short_rows() {
    let mesh = support::from_faces(roof_block(2.4, 0.));
    for (enabled, loops) in [("1", true), ("0", false)] {
        let mut profile = sparse_roof("disabled");
        profile.put("detect_narrow_internal_solid_infill", enabled);
        let job = slice(&mesh, &profile);
        let paths: Vec<_> = job.layers()[7]
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid)
            .collect();
        assert_eq!(paths.len() == 8, loops, "{enabled} {paths:?}");
    }
}

#[test]
fn terrace_bridges_overlap_the_actual_rows_and_keep_the_centre_clear() {
    let mesh = terrace(4.);
    for (angle, axis) in [("0", 1), ("90", 0)] {
        for density in [10, 20, 21, 30] {
            let mut profile = sparse_roof("disabled");
            profile.put("sparse_infill_density", &format!("{density}%"));
            profile.put("infill_direction", angle);
            let job = slice(&mesh, &profile);
            let anchor = job.layers()[6]
                .moves
                .iter()
                .filter(|m| {
                    m.role == Role::Sparse && (m.from[1 - axis] - m.to[1 - axis]).abs() > 10.
                })
                .map(|m| (m.from[axis] - 18.).abs())
                .filter(|&x| x < 3.46)
                .fold(0., f64::max);
            let mut count = 0;
            for m in &job.layers()[7].moves {
                if m.role != Role::InternalBridge
                    || (m.from[1 - axis] - 18.).abs() > 0.45
                    || (m.to[axis] - m.from[axis]).abs() < 1.
                {
                    continue;
                }
                count += 1;
                let (a, b) = (m.from[axis] - 18., m.to[axis] - 18.);
                if density == 10 {
                    assert!(anchor < 1e-5 && a * b < 0.);
                } else {
                    assert!(a * b > 0.);
                    let overlap = anchor - a.abs().min(b.abs());
                    assert!(
                        (0.174..0.38).contains(&overlap),
                        "{angle} {density} {overlap}"
                    );
                }
            }
            assert_eq!(count, if density == 10 { 2 } else { 4 });
        }
    }
}

#[test]
fn sparse_islands_share_the_model_origin_even_when_rows_are_not_paired() {
    let job = slice(&arch(), &sparse_roof("limited"));
    let pitch = 5. * (0.4 - 0.2 * (1. - std::f64::consts::FRAC_PI_4));
    let mut rows: Vec<_> = job.layers()[7]
        .moves
        .iter()
        .filter(|m| m.role == Role::Sparse && (m.to[1] - m.from[1]).abs() > 5.)
        .map(|m| m.to[0] - 20.)
        .collect();
    rows.sort_by(f64::total_cmp);
    assert_eq!(rows.len(), 4);
    for (x, k) in rows.iter().zip([-5., -4., 4., 5.]) {
        assert!((x - pitch * k).abs() < 1e-5);
    }
}

#[test]
fn thin_ledge_gets_one_bridge_and_the_raised_perimeter_rests_on_the_shell() {
    let job = slice(&terrace(0.6), &sparse_roof("nofilter"));
    let bridges: Vec<_> = job
        .layers()
        .iter()
        .enumerate()
        .filter(|(_, l)| l.moves.iter().any(|m| m.role == Role::InternalBridge))
        .map(|(i, _)| i + 1)
        .collect();
    assert_eq!(bridges, [8, 18]);
    for layer in &job.layers()[8..10] {
        let edge = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
            .flat_map(|m| [m.from, m.to])
            .flatten()
            .map(|x| (x - 18.).abs())
            .fold(0., f64::max);
        assert!((6.95..7.).contains(&edge), "{edge}");
    }
}

fn combined_profile() -> Profile {
    Profile::from_json(include_str!("../examples/combined_infill.json")).unwrap()
}

fn deep_passes(job: &Job, role: Role) -> Vec<usize> {
    job.layers()
        .iter()
        .enumerate()
        .filter_map(|(i, layer)| {
            layer
                .moves
                .iter()
                .any(|m| m.role == role && m.extra_height > 0.)
                .then_some(i + 1)
        })
        .collect()
}

#[test]
fn combined_sparse_fill_stays_below_the_bridge_ring_and_preserves_every_wall() {
    let mesh = stock(2., false);
    let mut profile = combined_profile();
    let job = slice(&mesh, &profile);
    assert_eq!(deep_passes(&job, Role::Sparse), [5, 7]);
    for (i, layer) in job.layers().iter().enumerate() {
        assert!(layer.moves.iter().any(|m| m.role == Role::OuterWall));
        assert_eq!(
            layer.moves.iter().any(|m| m.role == Role::Sparse),
            matches!(i, 4 | 6)
        );
        for m in &layer.moves {
            if m.role == Role::Sparse {
                assert!((m.extra_height - 0.2).abs() < 1e-6);
                if (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) > 5. {
                    let axis = usize::from(i == 4);
                    assert!((m.to[axis] - m.from[axis]).abs() < 1e-6);
                }
            } else {
                assert_eq!(m.extra_height, 0.);
            }
        }
    }
    assert!(job.layers()[6].moves.iter().any(|m| m.role == Role::Solid));
    assert!(
        job.layers()[7]
            .moves
            .iter()
            .any(|m| m.role == Role::InternalBridge)
    );
    profile.put("infill_combination", "0");
    let plain = slice(&mesh, &profile);
    assert!((job.distance(Role::OuterWall) - plain.distance(Role::OuterWall)).abs() < 1e-5);
    assert!(job.distance(Role::Sparse) < 0.52 * plain.distance(Role::Sparse));
    profile.put("infill_combination", "1");
    profile.put("infill_combination_max_layer_height", "80%");
    assert_eq!(
        slice(&mesh, &profile).simulation_gcode(),
        plain.simulation_gcode()
    );
}

#[test]
fn combined_infill_respects_physical_group_boundaries_and_partial_groups() {
    let mut p = combined_profile();
    p.put("layer_height", "0.1");
    p.put("initial_layer_print_height", "0.1");
    let mesh = stock(2., false);
    for (limit, expected) in [
        ("75%", vec![7, 10, 13, 16]),
        ("0.3", vec![7, 10, 13, 16]),
        ("0", vec![9, 13, 17]),
        ("150%", vec![9, 13, 17]),
        ("0.19", vec![]),
    ] {
        p.put("infill_combination_max_layer_height", limit);
        assert_eq!(deep_passes(&slice(&mesh, &p), Role::Sparse), expected);
    }
    p.put("infill_combination_max_layer_height", "100%");
    p.put("top_shell_layers", "0");
    let job = slice(&stock(1.86, false), &p);
    let last = job.layers().last().unwrap();
    assert!((last.thickness - 0.06).abs() < 1e-5);
    assert!(
        last.moves
            .iter()
            .any(|m| m.role == Role::Sparse && (m.extra_height - 0.1).abs() < 1e-5)
    );
}

#[test]
fn combined_solid_pitch_and_flow_use_the_full_depth() {
    let mut p = combined_profile();
    p.put("sparse_infill_density", "100%");
    p.put("filament_max_volumetric_speed", "1");
    let job = slice(&stock(2., false), &p);
    assert_eq!(deep_passes(&job, Role::Solid), [3, 5, 7, 9]);
    assert!(job.layers()[1].moves.iter().all(|m| m.role != Role::Solid));
    let m = job.layers()[2]
        .moves
        .iter()
        .find(|m| m.role == Role::Solid)
        .unwrap();
    assert!((m.width - 0.4054).abs() < 0.0001);
    let code = job.simulation_gcode();
    let part = code
        .split(";TYPE:Internal solid infill\n;HEIGHT:0.400000")
        .nth(1)
        .unwrap();
    let line = part.lines().find(|l| l.contains(" E")).unwrap();
    let field = |key| {
        line.split_whitespace()
            .find_map(|s| s.strip_prefix(key))
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    let area = 0.4 * (m.width - 0.4 * (1. - std::f64::consts::PI / 4.));
    let length = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
    assert!((field('E') - area * length / (std::f64::consts::PI * 0.875_f64.powi(2))).abs() < 1e-6);
    assert!((field('F') - 60. / area).abs() < 0.001);
    p.put("internal_solid_infill_line_width", "0.32");
    assert!(deep_passes(&slice(&stock(2., false), &p), Role::Solid).is_empty());
}

#[test]
fn combination_protects_the_terrace_and_internal_holes() {
    let mut p = combined_profile();
    p.put("sparse_infill_density", "100%");
    let job = slice(&terrace(4.), &p);
    let top = &job.layers()[9];
    assert!(
        top.moves
            .iter()
            .any(|m| m.role == Role::Top && m.extra_height == 0.)
    );
    let raised = &job.layers()[10];
    let deep: Vec<_> = raised
        .moves
        .iter()
        .filter(|m| m.extra_height > 0.)
        .collect();
    assert!(!deep.is_empty());
    assert!(deep.iter().all(|m| {
        m.role == Role::Solid
            && m.from
                .into_iter()
                .chain(m.to)
                .all(|x| (14.0..=22.0).contains(&x))
    }));
    for density in ["20%", "100%"] {
        p.put("sparse_infill_density", density);
        let job = slice(&stock(2., true), &p);
        assert!(
            job.layers()
                .iter()
                .flat_map(|l| &l.moves)
                .any(|m| m.extra_height > 0.)
        );
        for m in job
            .layers()
            .iter()
            .flat_map(|l| &l.moves)
            .filter(|m| m.extra_height > 0.)
        {
            for i in 0..=40 {
                let v = i as f64 / 40.;
                assert!(
                    (0..2).any(|a| (m.from[a] * (1. - v) + m.to[a] * v - 14.).abs() >= 2. - 1e-6)
                );
            }
        }
    }
}

#[test]
fn combined_fill_uses_model_groups_above_raft_and_keeps_supports_separate() {
    let mut p = combined_profile();
    p.put("raft_layers", "2");
    p.put("independent_support_layer_height", "0");
    let job = slice(&stock(2., false), &p);
    assert_eq!(deep_passes(&job, Role::Sparse), [8]);
    p.put("raft_layers", "0");
    p.put("enable_support", "1");
    let mesh = arch();
    let job = slice(&mesh, &p);
    assert!(!deep_passes(&job, Role::Sparse).is_empty());
    assert!(job.distance(Role::Support) > 0.);
    assert!(deep_passes(&job, Role::Support).is_empty());
    assert!(deep_passes(&job, Role::SupportInterface).is_empty());
}

#[test]
fn narrow_combined_solids_keep_fitted_loops_and_respect_the_small_area_threshold() {
    let mesh = support::from_faces(roof_block(3., 0.));
    let mut profile = combined_profile();
    profile.put("minimum_sparse_infill_area", "15");
    let plain = slice(&mesh, &profile);
    assert_eq!(plain.distance(Role::Sparse), 0.);
    assert!(deep_passes(&plain, Role::Solid).is_empty());
    profile.put("sparse_infill_density", "100%");
    let job = slice(&mesh, &profile);
    assert_eq!(deep_passes(&job, Role::Solid), [3, 5, 7, 9]);
    for axis in 0..2 {
        assert!(
            job.layers()[2]
                .moves
                .iter()
                .any(|m| m.role == Role::Solid && (m.from[axis] - m.to[axis]).abs() > 1.8)
        );
    }
}

#[test]
fn solid_ironing_skips_the_empty_layers_of_a_combined_group() {
    let mut profile = combined_profile();
    profile.put("sparse_infill_density", "100%");
    profile.put("ironing_type", "solid");
    let job = slice(&stock(2., false), &profile);
    let ironed: Vec<_> = job
        .layers()
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            l.moves
                .iter()
                .any(|m| m.role == Role::Ironing)
                .then_some(i + 1)
        })
        .collect();
    assert_eq!(ironed, [1, 3, 5, 7, 9, 10]);
}

#[test]
fn grid_anchor_lengths_and_join_limits_use_unadjusted_bead_pitch() {
    let mesh = stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    // Two perpendicular spans at the fifth layer. A long limit joins
    // them on a pair of boundary edges, leaving two free tips.
    for (anchor, limit, chains, expected) in [
        ("400%", "20", 1, 23.832),
        ("400%", "0", 2, 13.984),
        ("0", "1", 2, 13.984),
        ("0", "20", 1, 20.976),
        ("400%", "1", 2, 17.984),
        ("0.3", "1", 2, 15.184),
        ("400%", "2", 2, 19.696),
        ("400%", "100%", 2, 15.412),
    ] {
        profile.put("infill_anchor", anchor);
        profile.put("infill_anchor_max", limit);
        let job = slice(&mesh, &profile);
        let paths: Vec<_> = job.layers()[4]
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
            .collect();
        assert_eq!(
            1 + paths.windows(2).filter(|p| p[0].to != p[1].from).count(),
            chains
        );
        let xy: f64 = paths
            .iter()
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum();
        assert!((xy - expected).abs() < 0.005, "{anchor} {limit} {xy}");
    }
}

#[test]
fn crossed_patterns_keep_links_outside_the_bore() {
    use geo::{Intersects, Line, Rect};
    let mesh = stock(2., true);
    let bore = Rect::new((12., 12.), (16., 16.));
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("sparse_infill_density", "40%");
    profile.put("sparse_infill_rotate_template", "0,27,45");
    for pattern in [
        "grid",
        "triangles",
        "tri-hexagon",
        "cubic",
        "quartercubic",
        "archimedeanchords",
        "octagramspiral",
        "hilbertcurve",
    ] {
        profile.put("sparse_infill_pattern", pattern);
        for limit in ["0", "1", "20"] {
            profile.put("infill_anchor_max", limit);
            let job = slice(&mesh, &profile);
            assert!(job.distance(Role::Sparse) > 0.);
            for m in job
                .layers()
                .iter()
                .flat_map(|l| l.moves.iter())
                .filter(|m| m.role == Role::Sparse)
            {
                assert!(
                    !bore.intersects(&Line::new(m.from, m.to)),
                    "{pattern} {limit} {m:?}"
                );
            }
            assert_eq!(
                job.simulation_gcode(),
                slice(&mesh, &profile).simulation_gcode()
            );
        }
    }
}

#[test]
fn sparse_cubic_displacement_uses_print_z_and_quarter_cubic_mirrors_it() {
    let mesh = stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("infill_anchor_max", "0");
    for pattern in ["cubic", "quartercubic"] {
        profile.put("sparse_infill_pattern", pattern);
        let job = slice(&mesh, &profile);
        for (i, layer) in job.layers()[3..7].iter().enumerate() {
            let mut rows: Vec<_> = layer
                .moves
                .iter()
                .filter(|m| {
                    m.role == Role::Sparse
                        && (m.from[0] - m.to[0]).abs() > 5.
                        && (m.from[1] - m.to[1]).abs() < 1e-6
                })
                .map(|m| m.from[1] - 14.)
                .collect();
            rows.sort_by(f64::total_cmp);
            let d = 0.2 * (4 + i) as f64 * std::f64::consts::FRAC_1_SQRT_2;
            assert_eq!(rows.len(), if pattern == "cubic" { 1 } else { 2 });
            assert!((rows[0] + d).abs() < 1e-6);
            if pattern == "quartercubic" {
                assert!((rows[1] - d).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn disconnected_grid_rows_start_at_the_closest_free_tip() {
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("infill_anchor_max", "0");
    profile.put("sparse_infill_density", "35%");
    let job = slice(&stock(2., false), &profile);
    let moves = &job.layers()[4].moves;
    let mut rows = 0;
    for (i, m) in moves.iter().enumerate() {
        if m.role != Role::Sparse {
            continue;
        }
        rows += 1;
        let before = &moves[i - 1];
        assert_eq!(before.role, Role::Travel);
        let distance = |p: [f64; 2]| (p[0] - before.from[0]).hypot(p[1] - before.from[1]);
        for row in moves[i..].iter().filter(|m| m.role == Role::Sparse) {
            assert!(distance(m.from) <= distance(row.from).min(distance(row.to)) + 1e-6);
        }
    }
    assert_eq!(rows, 6);
}

fn pocket_paths(pattern: &str, rotation: &str, angle: &str, relative: bool) -> (f64, f64) {
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("sparse_infill_pattern", pattern);
    profile.put("infill_direction", rotation);
    profile.put("internal_bridge_angle", angle);
    profile.put("relative_bridge_angle", if relative { "1" } else { "0" });
    let job = slice(&terrace(4.), &profile);
    let mut longest = 0.;
    let mut direction = f64::NAN;
    let mut sparse = 0.;
    for m in &job.layers()[7].moves {
        let dx = m.to[0] - m.from[0];
        let dy = m.to[1] - m.from[1];
        let length = dx.hypot(dy);
        if m.role == Role::InternalBridge && length > longest {
            longest = length;
            direction = dy.atan2(dx).to_degrees().rem_euclid(180.);
        } else if m.role == Role::Sparse {
            sparse += length;
        }
    }
    (direction, sparse)
}

#[test]
fn terrace_pockets_follow_oblique_and_crossed_rows() {
    // Layer eight, longest bridge direction and remaining sparse XY in Orca 2.5.4.
    for (pattern, rotation, angle, xy) in [
        ("rectilinear", "30", 120., 29.69),
        ("alignedrectilinear", "30", 120., 21.91),
        ("grid", "30", 30., 13.25),
        ("triangles", "30", 120., 8.19),
        ("tri-hexagon", "0", 30., 14.98),
        ("cubic", "0", 90., 5.19),
        ("quartercubic", "30", 30., 7.21),
    ] {
        let (actual, sparse) = pocket_paths(pattern, rotation, "0", false);
        assert!((actual - angle).abs() < 0.02, "{pattern} {actual}");
        assert!((sparse - xy).abs() < 0.02, "{pattern} {sparse}");
    }
}

#[test]
fn pocket_projection_and_bridge_raster_share_the_overridden_angle() {
    let fixed = pocket_paths("grid", "30", "17", false);
    let relative = pocket_paths("grid", "30", "17", true);
    let equivalent = pocket_paths("grid", "30", "47", false);
    assert!((fixed.0 - 17.).abs() < 0.02);
    assert!((relative.0 - 47.).abs() < 0.02);
    assert!((relative.1 - equivalent.1).abs() < 1e-4);
    assert!((relative.1 - fixed.1).abs() > 0.1, "{fixed:?} {relative:?}");
}

#[test]
fn terrace_bridges_use_the_sparse_pattern_before_combination() {
    for inset in [1.5, 4.] {
        let mesh = terrace(inset);
        for angle in ["0", "30", "45"] {
            let mut profile = combined_profile();
            profile.put("infill_direction", angle);
            let job = slice(&mesh, &profile);
            assert!(
                deep_passes(&job, Role::Sparse).contains(&9),
                "{inset} {angle}"
            );
            profile.put("infill_combination", "0");
            let single = slice(&mesh, &profile);
            let bridge = |job: &Job| {
                job.layers()[7]
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::InternalBridge)
                    .map(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]))
                    .sum::<f64>()
            };
            assert!(bridge(&job) > 0.);
            assert!((bridge(&job) - bridge(&single)).abs() < 0.001);
        }
    }
}

#[test]
fn angled_grid_follows_the_innermost_arachne_wall_at_a_square_bore() {
    use geo::{Distance, Euclidean, Intersects, Line, Rect};
    let mesh = stock(2., true);
    let bore = Rect::new((12., 12.), (16., 16.)).to_polygon();
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("infill_direction", "30");
    for (generator, expected) in [("arachne", 2), ("classic", 4)] {
        profile.put("wall_generator", generator);
        let job = slice(&mesh, &profile);
        let moves = &job.layers()[4].moves;
        let walls: Vec<_> = moves
            .iter()
            .filter(|m| m.role == Role::OuterWall)
            .map(|m| Line::new(m.from, m.to))
            .collect();
        let paths: Vec<_> = moves.iter().filter(|m| m.role == Role::Sparse).collect();
        assert_eq!(
            1 + paths.windows(2).filter(|p| p[0].to != p[1].from).count(),
            expected
        );
        let mut xy = 0.;
        let mut closest = f64::INFINITY;
        for m in paths {
            let segment = Line::new(m.from, m.to);
            assert!(!bore.intersects(&segment));
            for wall in &walls {
                let gap = Euclidean.distance(wall, &segment);
                closest = closest.min(gap);
                // Straight exterior and Classic bore have no fillets.
                if generator == "classic"
                    || (wall.start.x - 14.).abs().max((wall.start.y - 14.).abs()) > 3.
                {
                    assert!(gap >= 0.303);
                }
            }
            xy += segment.dx().hypot(segment.dy());
        }
        // On each 45 degree fillet chord only the normal component
        // of the radial half pitch contributes to clearance. Orca's
        // exported minimum is 0.28990 mm at the rounded bore.
        let pitch = 0.4 - 0.2 * (1. - std::f64::consts::FRAC_PI_4);
        let radial = if generator == "arachne" {
            std::f64::consts::FRAC_PI_8.cos()
        } else {
            1.
        };
        let expected_gap = pitch * (0.5 * radial + 0.5 - 0.15);
        assert!((closest - expected_gap).abs() < 0.00001, "{closest}");
        if generator == "arachne" {
            // OrcaSlicer 2.5.4, layer 5. The square mask blocks both
            // returns that connect the four chains into two.
            assert!((xy - 34.766).abs() < 0.05, "{xy}");
        }
    }
}

#[test]
fn sharp_pockets_keep_the_neighboring_sparse_rows_connected() {
    let mesh = terrace(4.);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    // The ninth layer includes both ordinary and double-height spans.
    for (pattern, angle, combined, length) in [
        ("triangles", "30", true, 31.415),
        ("cubic", "0", true, 43.740),
        ("tri-hexagon", "30", false, 3.441),
    ] {
        profile.put("sparse_infill_pattern", pattern);
        profile.put("infill_direction", angle);
        profile.put("infill_combination", if combined { "1" } else { "0" });
        let job = slice(&mesh, &profile);
        let sparse = job.layers()[if combined { 8 } else { 7 }]
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse);
        let xy: f64 = sparse
            .clone()
            .map(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]))
            .sum();
        assert!((xy - length).abs() < 0.02, "{pattern} {xy}");
        assert_eq!(sparse.clone().any(|m| m.extra_height > 0.), combined);
        assert!(sparse.clone().any(|m| m.extra_height == 0.));
    }
}

#[test]
fn multiline_pitch_and_count_follow_the_sparse_bead_only() {
    let mesh = stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("sparse_infill_pattern", "alignedrectilinear");
    profile.put("sparse_infill_line_width", "0.45");
    profile.put("infill_direction", "0");
    profile.put("infill_anchor_max", "0");
    let plain = slice(&mesh, &profile);
    profile.put("fill_multiline", "1");
    assert_eq!(
        slice(&mesh, &profile).simulation_gcode(),
        plain.simulation_gcode()
    );
    let pitch = 0.45 - 0.2 * (1. - std::f64::consts::FRAC_PI_4);
    for count in 2..=10 {
        profile.put("fill_multiline", &count.to_string());
        let job = slice(&mesh, &profile);
        let mut offsets: Vec<_> = job.layers()[4]
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse && (m.from[0] - m.to[0]).abs() > 6.)
            .map(|m| {
                assert!((m.width - 0.45).abs() < 1e-6);
                m.from[1] - 14.
            })
            .collect();
        offsets.sort_by(f64::total_cmp);
        assert_eq!(offsets.len(), count);
        for (i, y) in offsets.iter().enumerate() {
            let expected = (i as f64 - (count - 1) as f64 * 0.5) * pitch;
            assert!((y - expected).abs() < 0.00001);
        }
        let bottom = |j: &Job| {
            j.layers()[0]
                .moves
                .iter()
                .map(|m| (m.from, m.to, m.role, m.width))
                .collect::<Vec<_>>()
        };
        assert_eq!(bottom(&plain), bottom(&job));
    }
}

#[test]
fn multiline_bends_follow_the_layer_and_do_not_create_crossings() {
    use geo::{
        Line,
        algorithm::line_intersection::{LineIntersection, line_intersection},
    };
    let mesh = stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("fill_multiline", "2");
    profile.put("infill_direction", "0");
    profile.put("infill_anchor_max", "0");
    // Sparse path lengths in mm, layers four and five of the 8 mm
    // cube from the reference CLI, including short end stitches.
    for (pattern, expected) in [
        ("grid", [27.501, 27.501]),
        ("triangles", [44.161, 44.165]),
        ("tri-hexagon", [40.989, 39.880]),
        ("cubic", [44.283, 44.278]),
        ("quartercubic", [28.682, 28.682]),
        ("concentric", [52.924, 52.924]),
    ] {
        profile.put("sparse_infill_pattern", pattern);
        let job = slice(&mesh, &profile);
        for (layer, target) in job.layers()[3..5].iter().zip(expected) {
            let lines: Vec<Line> = layer
                .moves
                .iter()
                .filter(|m| m.role == Role::Sparse)
                .map(|m| Line::new(m.from, m.to))
                .collect();
            let xy: f64 = lines.iter().map(|l| l.dx().hypot(l.dy())).sum();
            assert!((xy - target).abs() < 0.1, "{pattern}: {xy}");
            for (i, a) in lines.iter().enumerate() {
                for b in &lines[..i] {
                    assert!(
                        !matches!(
                            line_intersection(*a, *b),
                            Some(
                                LineIntersection::SinglePoint {
                                    is_proper: true,
                                    ..
                                } | LineIntersection::Collinear { .. }
                            )
                        ),
                        "{pattern} {a:?} {b:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn grouped_rows_use_the_rotation_template_and_combined_height() {
    let mut profile = Profile::from_json(include_str!("../examples/combined_infill.json")).unwrap();
    profile.put("fill_multiline", "3");
    profile.put("infill_anchor_max", "0");
    profile.put("sparse_infill_rotate_template", "30");
    let job = slice(&stock(2., false), &profile);
    let mut rows = 0;
    for m in job.layers().iter().flat_map(|l| &l.moves) {
        if m.role == Role::Sparse && m.extra_height > 0. {
            let dx = m.to[0] - m.from[0];
            let dy = m.to[1] - m.from[1];
            assert!((m.extra_height - 0.2).abs() < 1e-5);
            if dx.hypot(dy) > 4. {
                rows += 1;
                assert!((dy.atan2(dx).to_degrees().rem_euclid(180.) - 30.).abs() < 1e-4);
            }
        }
    }
    assert!(rows >= 3);
}

#[test]
fn multiline_hooks_stop_before_a_parallel_copy() {
    let mesh = stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("sparse_infill_pattern", "alignedrectilinear");
    profile.put("infill_direction", "0");
    // All long strokes span the square. A pair leaves room for two
    // outward hooks, a triplet leaves room for one in this traversal.
    for (count, target) in [("2", 17.198), ("3", 23.118)] {
        profile.put("fill_multiline", count);
        let job = slice(&mesh, &profile);
        let moves: Vec<_> = job.layers()[4]
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
            .collect();
        assert!(moves.windows(2).all(|m| m[0].to == m[1].from));
        let xy: f64 = moves
            .iter()
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum();
        assert!((xy - target).abs() < 0.01, "{xy}");
    }
}

#[test]
fn smoothing_only_changes_eligible_sparse_patterns() {
    let mesh = stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("infill_direction", "0");
    profile.put("infill_anchor_max", "0");
    for (pattern, lines, target) in [
        ("grid", "2", 27.215),
        ("triangles", "2", 43.586),
        ("tri-hexagon", "2", 40.702),
        ("cubic", "2", 43.656),
        ("concentric", "1", 38.812),
        ("concentric", "2", 47.456),
        ("rectilinear", "2", 0.),
        ("alignedrectilinear", "3", 0.),
        ("quartercubic", "2", 0.),
        ("grid", "1", 0.),
        ("triangles", "1", 0.),
        ("tri-hexagon", "1", 0.),
        ("cubic", "1", 0.),
    ] {
        profile.put("sparse_infill_pattern", pattern);
        profile.put("fill_multiline", lines);
        profile.put("sparse_infill_smooth_factor", "0%");
        let sharp = slice(&mesh, &profile);
        profile.put("sparse_infill_smooth_factor", "100%");
        let round = slice(&mesh, &profile);
        if target == 0. {
            assert_eq!(
                sharp.simulation_gcode(),
                round.simulation_gcode(),
                "{pattern}"
            );
            continue;
        }
        let length = |job: &Job| {
            job.layers()[3]
                .moves
                .iter()
                .filter(|m| m.role == Role::Sparse)
                .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
                .sum::<f64>()
        };
        assert!(
            (length(&round) - target).abs() < 0.01,
            "{pattern} {}",
            length(&round)
        );
        assert!(length(&round) < length(&sharp));
        assert_eq!(sharp.distance(Role::Bottom), round.distance(Role::Bottom));
        assert_eq!(sharp.distance(Role::Top), round.distance(Role::Top));
    }
}

#[test]
fn sparse_concentric_starts_half_a_bead_from_the_wall_even_without_smoothing() {
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("sparse_infill_pattern", "concentric");
    let mesh = stock(2., false);
    let job = slice(&mesh, &profile);
    assert!((job.distance(Role::Sparse) - 160.592).abs() < 0.03);
    let frame = slice(&stock(2., true), &profile);
    assert!(frame.distance(Role::Sparse) > 180.);
    profile.put("sparse_infill_smooth_factor", "100");
    let rounded = slice(&stock(2., true), &profile);
    assert!(rounded.distance(Role::Sparse) > 0.);
    for m in rounded
        .layers()
        .iter()
        .flat_map(|l| &l.moves)
        .filter(|m| m.role == Role::Sparse)
    {
        let line: geo::Line = geo::Line::new(m.from, m.to);
        let hole = geo::Rect::new([12., 12.], [16., 16.]);
        assert!(!geo::Intersects::intersects(&hole, &line));
    }
}

#[test]
fn sparse_smoothing_uses_the_profile_resolution_and_five_micron_floor() {
    let mesh = stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("fill_multiline", "2");
    profile.put("sparse_infill_smooth_factor", "100");
    let mut segments = |resolution: &str| {
        profile.put("resolution", resolution);
        slice(&mesh, &profile).layers()[3]
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
            .count()
    };
    assert_eq!(segments("0.001"), segments("0.005"));
    assert!(segments("0.005") > segments("0.025"));
}

#[test]
fn smoothed_stars_keep_stitches_exactly_two_pitches_long() {
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("infill_direction", "0");
    profile.put("infill_anchor_max", "0");
    profile.put("fill_multiline", "3");
    profile.put("sparse_infill_pattern", "tri-hexagon");
    profile.put("sparse_infill_smooth_factor", "50%");
    let job = slice(&stock(2., false), &profile);
    for layer in &job.layers()[3..7] {
        let segments: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
            .collect();
        let chains = 1 + segments.windows(2).filter(|m| m[0].to != m[1].from).count();
        assert_eq!(chains, 3);
    }
}

fn plane_moves(job: &Job, layer: usize, role: Role) -> Vec<([f64; 2], [f64; 2])> {
    job.layers()[layer]
        .moves
        .iter()
        .filter(|m| m.role == role)
        .map(|m| (m.from, m.to))
        .collect()
}

#[test]
fn plane_paths_match_reference_lengths_and_keep_the_same_sparse_phase() {
    let mesh = stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("infill_direction", "0");
    profile.put("solid_infill_direction", "0");
    profile.put("resolution", "0.001");
    profile.put("infill_anchor_max", "0");
    for (pattern, sparse, top) in [
        ("hilbertcurve", 27.663, 134.167),
        ("archimedeanchords", 23.448, 138.973),
        ("octagramspiral", 25.830, 139.243),
    ] {
        for key in [
            "sparse_infill_pattern",
            "top_surface_pattern",
            "bottom_surface_pattern",
            "internal_solid_infill_pattern",
        ] {
            profile.put(key, pattern);
        }
        let job = slice(&mesh, &profile);
        for (i, role, expected) in [
            (0, Role::Bottom, top),
            (3, Role::Sparse, sparse),
            (4, Role::Sparse, sparse),
            (9, Role::Top, top),
        ] {
            let d = plane_moves(&job, i, role)
                .into_iter()
                .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]))
                .sum::<f64>();
            assert!((d - expected).abs() < 0.03, "{pattern} {role:?} {d}");
        }
        assert!(job.distance(Role::Solid) > 0.);
        profile.put("sparse_infill_smooth_factor", "75%");
        let smoothed = slice(&mesh, &profile);
        assert_eq!(
            job.distance(Role::Sparse) == smoothed.distance(Role::Sparse),
            pattern == "archimedeanchords"
        );
        assert_eq!(job.distance(Role::Top), smoothed.distance(Role::Top));
        profile.put("sparse_infill_smooth_factor", "0");
    }
}

#[test]
fn plane_forced_order_reverses_the_whole_path_and_overrides_calibration() {
    let mesh = stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/plane_paths.json")).unwrap();
    profile.put("calib_flowrate_topinfill_special_order", "1");
    for (key, i, role) in [
        ("top_surface_fill_order", 9, Role::Top),
        ("bottom_surface_fill_order", 0, Role::Bottom),
    ] {
        profile.put(key, "outward");
        let out = plane_moves(&slice(&mesh, &profile), i, role);
        assert!(near_center(out[0].0, [14., 14.]));
        profile.put(key, "inward");
        let inside = plane_moves(&slice(&mesh, &profile), i, role);
        assert_eq!(
            inside,
            out.into_iter()
                .rev()
                .map(|(a, b)| (b, a))
                .collect::<Vec<_>>()
        );
    }
    profile.put("top_surface_fill_order", "default");
    let job = slice(&mesh, &profile);
    let top = plane_moves(&job, 9, Role::Top);
    let spiral = top
        .iter()
        .position(|(a, _)| near_center(*a, [14., 14.]))
        .unwrap();
    assert!(spiral > 0 && spiral < top.len() / 2);
    assert!(top[spiral..].windows(2).all(|p| p[0].1 == p[1].0));
}

#[test]
fn plane_model_center_joins_future_arch_but_keeps_separate_bodies_apart() {
    let block = stock(2., false);
    let pair = support::from_faces(
        [0., 12.]
            .into_iter()
            .flat_map(|x| {
                block
                    .triangles()
                    .iter()
                    .map(move |t| t.map(|[u, v, z]| [u + x, v, z]))
            })
            .collect(),
    );
    let mut profile = Profile::from_json(include_str!("../examples/plane_paths.json")).unwrap();
    let mut paths = |mesh: &Mesh, scope: &str| {
        profile.put("center_of_surface_pattern", scope);
        plane_moves(&slice(mesh, &profile), 0, Role::Bottom)
    };
    let arch = arch();
    let both = paths(&arch, "each_model");
    assert_eq!(both, paths(&arch, "each_assembly"));
    assert_ne!(both, paths(&arch, "each_surface"));
    let separate = paths(&pair, "each_model");
    for center in [[14., 14.], [26., 14.]] {
        assert!(separate.iter().any(|(_, b)| near_center(*b, center)));
    }
    assert_ne!(separate, paths(&pair, "each_assembly"));
}

#[test]
fn plane_resolution_controls_chords_and_rotation_moves_the_first_step() {
    let mut profile = Profile::from_json(include_str!("../examples/plane_paths.json")).unwrap();
    let mesh = stock(2., false);
    let coarse = plane_moves(&slice(&mesh, &profile), 9, Role::Top);
    profile.put("resolution", "0.001");
    let fine = plane_moves(&slice(&mesh, &profile), 9, Role::Top);
    assert!(fine.len() > 2 * coarse.len());
    assert!((fine[0].1[0] - 14.).abs() < 1e-6);
    assert!(fine[0].1[1] > 14.);
    profile.put("top_layer_direction", "90");
    let rotated = plane_moves(&slice(&mesh, &profile), 9, Role::Top);
    assert!((rotated[0].1[1] - 14.).abs() < 1e-6);
    assert!(rotated[0].1[0] < 14.);
}

fn near_center(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6
}

#[test]
fn plane_solid_preserves_the_curve_when_a_frame_has_a_two_pitch_core() {
    let mesh = stock(2., true);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("solid_infill_direction", "30");
    for curve in ["hilbertcurve", "archimedeanchords", "octagramspiral"] {
        profile.put("internal_solid_infill_pattern", curve);
        profile.put("detect_narrow_internal_solid_infill", "1");
        let job = slice(&mesh, &profile);
        profile.put("detect_narrow_internal_solid_infill", "0");
        let regular = slice(&mesh, &profile);
        let moves = plane_moves(&job, 1, Role::Solid);
        assert!(moves.len() > 20);
        assert_eq!(moves, plane_moves(&regular, 1, Role::Solid));
    }
}

#[test]
fn plane_bridge_direction_uses_lower_rotation_or_actual_chords() {
    let mesh = terrace(4.);
    let mut profile = Profile::from_json(include_str!("../examples/anchors.json")).unwrap();
    profile.put("infill_direction", "30");
    profile.put("resolution", "0.001");
    profile.put("infill_anchor_max", "0");
    for (pattern, expected) in [
        ("archimedeanchords", [126.2, 41.8]),
        ("hilbertcurve", [120., 120.]),
        ("octagramspiral", [120., 120.]),
    ] {
        profile.put("sparse_infill_pattern", pattern);
        let job = slice(&mesh, &profile);
        for (i, direction) in [7, 17].into_iter().zip(expected) {
            let rows = plane_moves(&job, i, Role::InternalBridge);
            let (a, b) = rows
                .iter()
                .max_by(|(a, b), (c, d)| {
                    let length = |p: &[f64; 2], q: &[f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
                    length(a, b).total_cmp(&length(c, d))
                })
                .unwrap();
            let angle = (b[1] - a[1])
                .atan2(b[0] - a[0])
                .to_degrees()
                .rem_euclid(180.);
            assert!((angle - direction).abs() < 0.1, "{pattern} {i} {angle}");
        }
        let residual = plane_moves(&job, 7, Role::Sparse)
            .into_iter()
            .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
            .sum::<f64>();
        assert!((2.9..5.).contains(&residual), "{pattern} {residual}");
    }
}

fn sparse_segments(job: &Job, layer: usize, offset: [f64; 2]) -> Vec<[[i64; 2]; 2]> {
    let mut segments: Vec<_> = plane_moves(job, layer, Role::Sparse)
        .into_iter()
        .map(|(a, b)| {
            let mut segment = [a, b].map(|point| {
                std::array::from_fn(|i| ((point[i] - offset[i]) * 10000.).round() as i64)
            });
            segment.sort_unstable();
            segment
        })
        .collect();
    segments.sort_unstable();
    segments
}

#[test]
fn separated_infills_match_individually_sliced_copies() {
    let block = stock(2., false);
    let mut faces = block.triangles().to_vec();
    faces.extend(roof_block(8., 11.25));
    let pair = support::from_faces(faces);
    let mut profile =
        Profile::from_json(include_str!("../examples/separated_infills.json")).unwrap();
    for pattern in [
        "rectilinear",
        "alignedrectilinear",
        "grid",
        "triangles",
        "tri-hexagon",
        "cubic",
        "quartercubic",
        "hilbertcurve",
        "archimedeanchords",
        "octagramspiral",
    ] {
        profile.put("sparse_infill_pattern", pattern);
        let single = slice(&block, &profile);
        let mut expected = sparse_segments(&single, 3, [0., 0.]);
        assert!(!expected.is_empty());
        expected.extend(sparse_segments(&single, 3, [-11.25, 0.]));
        expected.sort_unstable();
        let actual = sparse_segments(&slice(&pair, &profile), 3, [0., 0.]);
        assert_eq!(actual, expected, "{pattern}");
    }
    profile.put("sparse_infill_pattern", "grid");
    let separate = sparse_segments(&slice(&pair, &profile), 3, [0., 0.]);
    profile.put("separated_infills", "0");
    assert_ne!(
        separate,
        sparse_segments(&slice(&pair, &profile), 3, [0., 0.])
    );
}

#[test]
fn sparse_origin_follows_connected_material_through_roofs_and_around_holes() {
    let profile = Profile::from_json(include_str!("../examples/separated_infills.json")).unwrap();
    let frame = support::from_faces(
        stock(2., true)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [2.5 * x, 2.5 * y, z]))
            .collect(),
    );
    let cube = stock(1.6, false);
    for (body, dx, dy) in [(arch(), 5., 0.), (frame, 5.5, 5.5)] {
        let mut faces = body.triangles().to_vec();
        faces.extend(
            cube.triangles()
                .iter()
                .map(|t| t.map(|[x, y, z]| [x + dx, y + dy, z])),
        );
        let mesh = support::from_faces(faces);
        let mut expected = sparse_segments(&slice(&body, &profile), 3, [0., 0.]);
        assert!(!expected.is_empty());
        expected.extend(sparse_segments(&slice(&cube, &profile), 3, [-dx, -dy]));
        expected.sort_unstable();
        assert_eq!(
            sparse_segments(&slice(&mesh, &profile), 3, [0., 0.]),
            expected
        );
    }
}

#[test]
fn bottom_shell_reserves_the_lower_walls_beside_a_bridge() {
    let mut profile =
        Profile::from_json(include_str!("../examples/separated_infills.json")).unwrap();
    profile.put("sparse_infill_pattern", "alignedrectilinear");
    profile.put("sparse_infill_density", "32%");
    profile.put("infill_direction", "0");
    for (walls, outer, layers, expected) in [
        ("1", "0.4", "1", &[0.468][..]),
        ("1", "0.48", "3", &[0.486, 0.486, 0.111]),
        ("2", "0.4", "3", &[0.796, 0.796, 0.111]),
    ] {
        profile.put("wall_loops", walls);
        profile.put("outer_wall_line_width", outer);
        profile.put("bottom_shell_layers", layers);
        let job = slice(&arch(), &profile);
        for (i, &margin) in expected.iter().enumerate() {
            let actual = plane_moves(&job, 10 + i, Role::Sparse)
                .into_iter()
                .flat_map(|(a, b)| [a, b])
                .map(|p| (p[0] - 20.).abs() - 6.)
                .fold(f64::INFINITY, f64::min);
            assert!(
                (actual - margin).abs() < 0.001,
                "wall count {walls}, layer {i}: {actual}"
            );
        }
    }
}

#[test]
fn concentric_infill_ignores_origin_and_keeps_pitch_when_combined() {
    let mut profile =
        Profile::from_json(include_str!("../examples/separated_infills.json")).unwrap();
    profile.put("sparse_infill_pattern", "concentric");
    profile.put("infill_combination", "1");
    let mut pair = roof_block(8., 0.);
    pair.extend(roof_block(8., 11.25));
    let pair = support::from_faces(pair);
    let separate = slice(&pair, &profile);
    profile.put("separated_infills", "0");
    let together = slice(&pair, &profile);
    assert_eq!(deep_passes(&separate, Role::Sparse), [5, 7]);
    for layer in [4, 6] {
        assert_eq!(
            plane_moves(&separate, layer, Role::Sparse),
            plane_moves(&together, layer, Role::Sparse)
        );
        for m in separate.layers()[layer]
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
        {
            assert!((m.width - 0.4429204).abs() < 1e-6);
        }
    }
}

#[test]
fn wall_overlap_uses_the_generator_and_innermost_width() {
    let mesh = stock(2., false);
    let mut profile =
        Profile::from_json(include_str!("../examples/separated_infills.json")).unwrap();
    profile.put("sparse_infill_pattern", "alignedrectilinear");
    profile.put("infill_direction", "0");
    profile.put("sparse_infill_density", "32%");
    profile.put("internal_solid_infill_line_width", "0.44");
    profile.put("outer_wall_line_width", "0.48");
    profile.put("inner_wall_line_width", "0.52");
    for (generator, walls, half_span) in [
        ("arachne", "1", [3.524, 3.589, 3.742]),
        ("arachne", "2", [3.025, 3.097, 3.264]),
        ("classic", "1", [3.524, 3.586, 3.732]),
        ("classic", "2", [3.004, 3.069, 3.222]),
    ] {
        profile.put("wall_generator", generator);
        profile.put("wall_loops", walls);
        for (overlap, expected) in ["0%", "15%", "50%"].into_iter().zip(half_span) {
            profile.put("infill_wall_overlap", overlap);
            let actual = plane_moves(&slice(&mesh, &profile), 3, Role::Sparse)
                .into_iter()
                .flat_map(|(a, b)| [a, b])
                .map(|p| (p[0] - 14.).abs())
                .fold(0., f64::max);
            assert!(
                (actual - expected).abs() < 0.001,
                "{generator} {walls} {overlap}: {actual}"
            );
        }
    }
}

fn periodic_profile(pattern: &str, optimized: bool) -> Profile {
    let mut profile = Profile::from_json(include_str!("../examples/gyroid.json")).unwrap();
    profile.put("sparse_infill_pattern", pattern);
    if pattern == "lockedzag" {
        profile.put("skin_infill_density", "20%");
        profile.put("skeleton_infill_density", "20%");
    }
    profile.put("gyroid_optimized", if optimized { "1" } else { "0" });
    profile
}

const PERIODIC: [(&str, bool); 15] = [
    ("gyroid", false),
    ("gyroid", true),
    ("tpmsd", false),
    ("tpmsfk", false),
    ("honeycomb", false),
    ("3dhoneycomb", false),
    ("lateral-honeycomb", false),
    ("lateral-lattice", false),
    ("zigzag", false),
    ("crosszag", false),
    ("lockedzag", false),
    ("line", false),
    ("crosshatch", false),
    ("adaptivecubic", false),
    ("supportcubic", false),
];

#[test]
fn periodic_sections_follow_print_z_and_support_the_next_bridge() {
    // Layer lengths and automatic roof directions in the 2.5.4 CLI.
    let mesh = stock(2., false);
    for ((pattern, optimized), (expected, angle)) in PERIODIC.into_iter().zip([
        ([25.5307, 24.2445, 24.0472, 22.5012], 65.627),
        ([25.2067, 24.4165, 25.181, 21.6345], 132.413),
        ([26.4546, 28.6742, 32.509, 30.7029], 168.882),
        ([33.2492, 32.48, 33.5116, 22.5118], 75.964),
        ([35.5583, 35.2454, 34.1101, 26.955], 45.),
        ([24.2579, 25.4981, 26.8857, 24.4614], 0.),
        ([20.8766, 20.8766, 20.8766, 34.3939], 45.),
        ([27.5659, 26.7654, 25.9678, 21.2302], 45.),
        ([30.2925, 30.2925, 30.2925, 25.2437], 135.),
        ([29.4948, 29.9276, 29.9276, 24.0727], 135.),
        ([37.5658, 38.8697, 38.8697, 31.5539], 135.),
        ([33.7066, 33.7066, 33.7066, 29.2706], 125.214),
        ([26.3072, 26.3072, 26.3072, 21.2556], 135.),
        ([23.1395, 23.1405, 23.1395, 20.77681], 150.),
        ([23.1395, 23.1405, 23.1395, 20.77681], 150.),
    ]) {
        let job = slice(&mesh, &periodic_profile(pattern, optimized));
        for (i, d) in expected.into_iter().enumerate() {
            let paths = plane_moves(&job, i + 3, Role::Sparse);
            let xy: f64 = paths
                .iter()
                .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]))
                .sum();
            assert!(
                (xy - d).abs() < 0.02,
                "{pattern} {optimized} {i}: {xy} vs {d}"
            );
        }
        let (a, b) = plane_moves(&job, 7, Role::InternalBridge)
            .into_iter()
            .max_by(|(a, b), (c, d)| {
                (a[0] - b[0])
                    .hypot(a[1] - b[1])
                    .total_cmp(&(c[0] - d[0]).hypot(c[1] - d[1]))
            })
            .unwrap();
        let actual = (b[1] - a[1])
            .atan2(b[0] - a[0])
            .to_degrees()
            .rem_euclid(180.);
        assert!(
            (actual - angle).abs() < 0.1,
            "{pattern} {optimized}: {actual}"
        );
    }
}

#[test]
fn periodic_sparse_paths_stay_inside_material_with_or_without_anchors() {
    use geo::{Intersects, Line, Rect};
    let hole = Rect::new((12., 12.), (16., 16.));
    let frame = stock(2., true);
    for (pattern, optimized) in PERIODIC {
        let mut profile = periodic_profile(pattern, optimized);
        profile.put("infill_direction", "17");
        profile.put("sparse_infill_density", "35%");
        for (count, anchor) in [("1", "0"), ("2", "20")] {
            profile.put("infill_anchor_max", anchor);
            profile.put("fill_multiline", count);
            let job = slice(&frame, &profile);
            assert!(job.distance(Role::Sparse) > 0.);
            for m in job
                .layers()
                .iter()
                .flat_map(|l| &l.moves)
                .filter(|m| m.role == Role::Sparse)
            {
                assert!(!hole.intersects(&Line::new(m.from, m.to)));
                assert!((m.width - 0.4).abs() < 1e-6);
            }
            assert_eq!(
                job.simulation_gcode(),
                slice(&frame, &profile).simulation_gcode()
            );
        }
    }
}

#[test]
fn periodic_infill_tracks_bodies_and_combined_layers() {
    let cube = stock(2., false);
    let mut faces = roof_block(8., 0.);
    faces.extend(roof_block(8., 11.25));
    let pair = support::from_faces(faces);
    for (pattern, optimized) in PERIODIC {
        let mut profile = periodic_profile(pattern, optimized);
        profile.put("separated_infills", "1");
        profile.put("infill_combination", "1");
        let single = slice(&cube, &profile);
        let both = slice(&pair, &profile);
        assert_eq!(deep_passes(&both, Role::Sparse), [5, 7]);
        for i in [4, 6] {
            let mut segments = sparse_segments(&single, i, [0., 0.]);
            segments.extend(sparse_segments(&single, i, [-11.25, 0.]));
            segments.sort_unstable();
            assert_eq!(
                segments,
                sparse_segments(&both, i, [0., 0.]),
                "{pattern} {optimized}"
            );
        }
        if pattern != "gyroid" {
            profile.put("gyroid_optimized", "1");
            assert_eq!(
                single.simulation_gcode(),
                slice(&cube, &profile).simulation_gcode()
            );
        }
    }
}

#[test]
fn periodic_stitches_follow_the_fitted_wall_around_square_bores() {
    let frame = stock(2., true);
    for (pattern, angle, layer, expected) in
        [("gyroid", "30", 3, 11.9223), ("tpmsd", "45", 5, 22.6208)]
    {
        let mut profile = periodic_profile(pattern, false);
        profile.put("infill_direction", angle);
        let job = slice(&frame, &profile);
        let xy: f64 = plane_moves(&job, layer, Role::Sparse)
            .iter()
            .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]))
            .sum();
        assert!((xy - expected).abs() < 0.03, "{pattern} {xy}");
    }
}

#[test]
fn crosshatch_changes_axis_through_a_smoothed_transition() {
    let mesh = stock(4., false);
    let mut profile = Profile::from_json(include_str!("../examples/crosshatch.json")).unwrap();
    profile.put("infill_direction", "0");
    let sharp = slice(&mesh, &profile);
    profile.put("sparse_infill_smooth_factor", "100%");
    let smooth = slice(&mesh, &profile);
    for i in 3..17 {
        let segments = plane_moves(&sharp, i, Role::Sparse);
        assert!(!segments.is_empty());
        let rounded = plane_moves(&smooth, i, Role::Sparse);
        if (9..12).contains(&i) {
            assert!(rounded.len() > segments.len(), "layer {}", i + 1);
            assert!(
                segments
                    .iter()
                    .any(|(a, b)| (a[0] - b[0]).abs() > 0.01 && (a[1] - b[1]).abs() > 0.01)
            );
        } else {
            assert_eq!(rounded, segments);
            let fixed = usize::from(i < 9);
            assert!(
                segments
                    .iter()
                    .all(|(a, b)| (a[fixed] - b[fixed]).abs() < 1e-6)
            );
        }
    }
}

#[test]
fn crosshatch_switches_vertical_period_at_thirty_percent() {
    let mesh = stock(4., false);
    let mut profile = periodic_profile("crosshatch", false);
    for (density, expected) in [("29%", &[8, 9, 10, 16, 17][..]), ("30%", &[10, 11, 12][..])] {
        profile.put("sparse_infill_density", density);
        let job = slice(&mesh, &profile);
        let folded = (3..17)
            .filter(|&i| plane_moves(&job, i, Role::Sparse).len() > 12)
            .map(|i| i + 1)
            .collect::<Vec<_>>();
        assert_eq!(folded, expected);
    }
}

#[test]
fn periodic_patterns_retain_short_ribs_and_track_multiline_corners() {
    let mesh = stock(2., false);
    for (pattern, angle, density, lines, lengths) in [
        (
            "adaptivecubic",
            "0",
            "20%",
            "2",
            [44.2361, 44.165, 44.23478, 39.4727],
        ),
        (
            "supportcubic",
            "45",
            "20%",
            "3",
            [64.35914, 64.3625, 64.3625, 57.46092],
        ),
        (
            "crosshatch",
            "0",
            "60%",
            "1",
            [83.34, 84.66636, 83.73079, 61.644],
        ),
        (
            "crosshatch",
            "30",
            "20%",
            "2",
            [25.48577, 27.23077, 25.82038, 19.7278],
        ),
        (
            "crosshatch",
            "30",
            "20%",
            "3",
            [29.65064, 30.32449, 29.86608, 25.98937],
        ),
        (
            "honeycomb",
            "0",
            "35%",
            "1",
            [61.2348, 62.5992, 63.6851, 49.3294],
        ),
        (
            "3dhoneycomb",
            "45",
            "20%",
            "2",
            [28.7229, 27.709, 27.1306, 18.7466],
        ),
        (
            "3dhoneycomb",
            "45",
            "60%",
            "1",
            [85.4214, 85.4214, 85.4214, 67.9111],
        ),
        (
            "lateral-honeycomb",
            "45",
            "20%",
            "2",
            [21.8979, 21.8979, 21.8979, 17.4005],
        ),
        (
            "lateral-lattice",
            "45",
            "20%",
            "2",
            [34.1677, 32.5668, 30.9659, 25.326],
        ),
    ] {
        let mut p = periodic_profile(pattern, false);
        p.put("infill_direction", angle);
        p.put("sparse_infill_density", density);
        p.put("fill_multiline", lines);
        let job = slice(&mesh, &p);
        for (i, d) in lengths.into_iter().enumerate() {
            let xy: f64 = plane_moves(&job, i + 3, Role::Sparse)
                .iter()
                .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]))
                .sum();
            assert!((xy - d).abs() < 0.03, "{pattern} {i} {xy} vs {d}");
        }
    }
}

#[test]
fn complete_tops_only_fill_the_horizontal_faces_of_3d_cells() {
    let mesh = stock(4., false);
    let mut profile = Profile::from_json(include_str!("../examples/honeycomb.json")).unwrap();
    let open = slice(&mesh, &profile);
    profile.put("infill_complete_top", "1");
    let capped = slice(&mesh, &profile);
    for i in 0..open.layers().len() {
        let a = sparse_segments(&open, i, [0., 0.]);
        let b = sparse_segments(&capped, i, [0., 0.]);
        if i == 7 || i == 14 {
            assert!(b.len() > a.len());
        } else {
            assert_eq!(a, b, "layer {}", i + 1);
        }
    }
    for key in ["honeycomb", "3dhoneycomb"] {
        profile.put("sparse_infill_pattern", key);
        profile.put("sparse_infill_smooth_factor", "0%");
        let sharp = slice(&mesh, &profile);
        profile.put("sparse_infill_smooth_factor", "60%");
        let rounded = slice(&mesh, &profile);
        assert!(rounded.distance(Role::Sparse) < sharp.distance(Role::Sparse));
    }
}

#[test]
fn lateral_inclination_is_independent_of_xy_rotation() {
    let mesh = stock(2., false);
    let mut p = periodic_profile("lateral-lattice", false);
    p.put("infill_direction", "0");
    p.put("lateral_lattice_angle_1", "0");
    p.put("lateral_lattice_angle_2", "30");
    let job = slice(&mesh, &p);
    for i in 3..6 {
        let dx = job.layers()[i].z * 30_f64.to_radians().tan();
        let paths = plane_moves(&job, i, Role::Sparse);
        for x in [14., 14. + dx] {
            assert!(
                paths
                    .iter()
                    .any(|(a, b)| (a[0] - x).abs() < 1e-5 && (b[0] - x).abs() < 1e-5)
            );
        }
    }
    p.put("sparse_infill_pattern", "lateral-honeycomb");
    p.put("infill_overhang_angle", "15");
    let low = slice(&mesh, &p);
    p.put("infill_overhang_angle", "75");
    let high = slice(&mesh, &p);
    assert_eq!(
        sparse_segments(&low, 3, [0., 0.]),
        sparse_segments(&low, 5, [0., 0.])
    );
    assert_ne!(
        sparse_segments(&low, 3, [0., 0.]),
        sparse_segments(&high, 3, [0., 0.])
    );
}

#[test]
fn zigzag_turns_keep_row_parity_and_mirror_about_the_body_center() {
    let mesh = stock(2., false);
    for name in ["zigzag", "crosszag", "lockedzag"] {
        let mut p = periodic_profile(name, false);
        p.put("infill_direction", "30");
        p.put("infill_anchor_max", "20");
        let job = slice(&mesh, &p);
        p.put("fill_multiline", "3");
        assert_eq!(slice(&mesh, &p).simulation_gcode(), job.simulation_gcode());
        p.put("symmetric_infill_y_axis", "1");
        let mirrored = slice(&mesh, &p);
        for i in 3..7 {
            let mut expected = sparse_segments(&job, i, [0., 0.]);
            for segment in &mut expected {
                for point in segment.iter_mut() {
                    point[0] = 280000 - point[0];
                }
                segment.sort_unstable();
            }
            expected.sort_unstable();
            assert_eq!(
                sparse_segments(&mirrored, i, [0., 0.]),
                expected,
                "{name} layer {i}"
            );
        }
    }
}

#[test]
fn locked_zag_splits_perpendicular_core_and_shifted_skin_with_distinct_flows() {
    let mesh = stock(2., false);
    let mut profile = Profile::from_json(include_str!("../examples/lockedzag.json")).unwrap();
    profile.put("infill_direction", "0");
    profile.put("skin_infill_line_width", "125%");
    profile.put("skeleton_infill_line_width", "0.36");
    let job = slice(&mesh, &profile);
    let verify = |job: &Job| {
        let mut counts = [0usize; 2];
        for m in job.layers()[3]
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
        {
            if (m.width - 0.5).abs() < 1e-6 {
                assert!((m.from[0] - m.to[0]).abs() < 1e-6);
                counts[0] += 1;
            } else {
                assert!((m.width - 0.36).abs() < 1e-6);
                assert!((m.from[1] - m.to[1]).abs() < 1e-6);
                counts[1] += 1;
            }
        }
        counts
    };
    let [skin, core] = verify(&job);
    assert!(skin > 0 && core > 0);
    profile.put("infill_lock_depth", "0");
    assert!(slice(&mesh, &profile).distance(Role::Sparse) < job.distance(Role::Sparse));
    profile.put("skin_infill_density", "0%");
    assert_eq!(verify(&slice(&mesh, &profile)), [0, core]);
    profile.put("skin_infill_density", "25%");
    profile.put("skeleton_infill_density", "0%");
    assert_eq!(verify(&slice(&mesh, &profile)), [skin, 0]);
    profile.put("skin_infill_density", "100%");
    assert!(verify(&slice(&mesh, &profile))[0] > skin);
}

#[test]
fn cross_zag_moves_once_per_pair_and_respects_the_layer_rotation_template() {
    let mesh = stock(2., false);
    let mut p = periodic_profile("crosszag", false);
    p.put("infill_shift_step", "0.3");
    p.put("infill_direction", "0");
    p.put("sparse_infill_rotate_template", "0");
    let job = slice(&mesh, &p);
    for (i, offset) in [(3, 0.3), (4, -0.6), (5, 0.6), (6, -0.9)] {
        let strokes = plane_moves(&job, i, Role::Sparse);
        assert!(strokes.iter().all(|(a, b)| (a[1] - b[1]).abs() < 1e-6));
        assert!(
            strokes
                .iter()
                .any(|(a, _)| (a[1] - 14. - offset).abs() < 1e-6)
        );
    }
    p.put("infill_shift_step", "0");
    let unshifted = slice(&mesh, &p);
    p.put("sparse_infill_pattern", "zigzag");
    assert_eq!(
        slice(&mesh, &p).simulation_gcode(),
        unshifted.simulation_gcode()
    );
}

#[test]
fn cubic_refinement_concentrates_under_roofs_and_anchors_internal_tips() {
    // Same 24 x 24 x 20 mm block and role lengths as the CLI comparison.
    let mesh = support::from_faces(
        roof_block(24., 0.)
            .into_iter()
            .map(|t| t.map(|[x, y, z]| [x, y, z * 10.]))
            .collect(),
    );
    let mut profile = Profile::from_json(include_str!("../examples/adaptivecubic.json")).unwrap();
    profile.put("sparse_infill_density", "25%");
    let xy = |job: &Job, i| {
        plane_moves(job, i, Role::Sparse)
            .iter()
            .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
            .sum::<f64>()
    };
    let adaptive = slice(&mesh, &profile);
    profile.put("sparse_infill_pattern", "supportcubic");
    let support = slice(&mesh, &profile);
    assert!((xy(&adaptive, 3) - 229.7259).abs() < 0.02);
    assert!((xy(&support, 3) - 97.9489).abs() < 0.02);
    assert!((xy(&adaptive, 89) - 230.13817).abs() < 0.02);
    assert!((xy(&support, 89) - 230.13817).abs() < 0.02);
    assert!(support.distance(Role::Sparse) < 0.75 * adaptive.distance(Role::Sparse));
    assert_eq!(support.distance(Role::Support), 0.);
    profile.put("infill_anchor_max", "20");
    let anchored = slice(&mesh, &profile);
    assert!((xy(&anchored, 3) - 145.11187).abs() < 0.02);
    assert!(anchored.distance(Role::Sparse) > support.distance(Role::Sparse));
}

#[test]
fn cubic_grid_follows_width_but_not_raster_angles() {
    for name in ["adaptivecubic", "supportcubic"] {
        let mesh = stock(2., false);
        let mut profile = periodic_profile(name, false);
        profile.put("sparse_infill_density", "60%");
        let first = slice(&mesh, &profile);
        profile.put("infill_direction", "0");
        profile.put("sparse_infill_rotate_template", "10,20,30");
        let same = slice(&mesh, &profile);
        for i in 3..7 {
            assert_eq!(
                sparse_segments(&first, i, [0., 0.]),
                sparse_segments(&same, i, [0., 0.])
            );
        }
        profile.put("sparse_infill_line_width", "125%");
        let wider = slice(&mesh, &profile);
        assert!(wider.distance(Role::Sparse) < first.distance(Role::Sparse));
        assert!(
            wider.layers()[3]
                .moves
                .iter()
                .filter(|m| m.role == Role::Sparse)
                .all(|m| (m.width - 0.5).abs() < 1e-6)
        );
    }
}

fn sparse_length(job: &Job, i: usize) -> f64 {
    plane_moves(job, i, Role::Sparse)
        .iter()
        .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
        .sum()
}

#[test]
fn lightning_angles_control_roof_sampling_pruning_and_straightening() {
    // Layer lengths in the official 2.5.4 Linux CLI on the 8 mm square.
    let mesh = stock(2., false);
    for (name, angle, expected) in [
        ("overhang", "45", [12.8563, 14.17687, 15.63982, 15.23581]),
        ("overhang", "60", [10.85982, 11.86542, 12.92105, 13.60153]),
        ("prune", "85", [0.22584, 2.79767, 9.91035, 15.23581]),
        (
            "straightening",
            "25",
            [13.99591, 15.02657, 16.10028, 15.23581],
        ),
    ] {
        let mut p = Profile::from_json(include_str!("../examples/lightning.json")).unwrap();
        p.put(&format!("lightning_{name}_angle"), angle);
        let job = slice(&mesh, &p);
        assert_eq!(job.distance(Role::Support), 0.);
        for (i, d) in expected.iter().enumerate() {
            let actual = sparse_length(&job, 3 + i);
            assert!(
                (actual - d).abs() < 0.02,
                "{name} {angle}, layer {i}: {actual}"
            );
        }
        let (a, b) = plane_moves(&job, 7, Role::InternalBridge)
            .into_iter()
            .max_by(|(a, b), (c, d)| {
                (a[0] - b[0])
                    .hypot(a[1] - b[1])
                    .total_cmp(&(c[0] - d[0]).hypot(c[1] - d[1]))
            })
            .unwrap();
        let normal = (b[1] - a[1])
            .atan2(b[0] - a[0])
            .to_degrees()
            .rem_euclid(180.);
        let expected = if angle == "60" { 90. } else { 47.596 };
        assert!((normal - expected).abs() < 0.1);
    }
}

#[test]
fn lightning_positions_are_relative_to_the_model_and_not_the_bed() {
    let a = stock(2., false);
    let b = support::from_faces(roof_block(8., 13.25));
    let mut profile = Profile::from_json(include_str!("../examples/lightning.json")).unwrap();
    let first = slice(&a, &profile);
    profile.put("sparse_infill_rotate_template", "10,20,30");
    profile.put("infill_direction", "0");
    let other = slice(&b, &profile);
    for i in 3..7 {
        assert_eq!(
            sparse_segments(&first, i, [0., 0.]),
            sparse_segments(&other, i, [13.25, 0.])
        );
    }
    profile.put("raft_layers", "2");
    profile.put("independent_support_layer_height", "0");
    let raised = slice(&a, &profile);
    assert!((sparse_length(&raised, 5) - 15.63982).abs() < 0.02);
    assert!((sparse_length(&raised, 6) - 17.37895).abs() < 0.02);
    assert_eq!(sparse_length(&raised, 7), 0.);
    assert_eq!(sparse_length(&raised, 8), 0.);
}

#[test]
fn lightning_tapers_away_from_the_roof_and_respects_the_combined_height() {
    let mesh = support::from_faces(
        roof_block(24., 0.)
            .into_iter()
            .map(|t| t.map(|[x, y, z]| [x, y, z * 10.]))
            .collect(),
    );
    let mut p = Profile::from_json(include_str!("../examples/lightning.json")).unwrap();
    let job = slice(&mesh, &p);
    assert_eq!(
        job.layers()
            .iter()
            .filter(|l| l.moves.iter().any(|m| m.role == Role::Sparse))
            .count(),
        66
    );
    assert_eq!(sparse_length(&job, 3), 0.);
    assert!(sparse_length(&job, 59) > 10.);
    assert!(sparse_length(&job, 95) > 8. * sparse_length(&job, 59));
    p.put("infill_combination", "1");
    let combined = slice(&stock(2., false), &p);
    assert!(
        combined
            .layers()
            .iter()
            .flat_map(|l| l.moves.iter())
            .any(|m| m.role == Role::Sparse && m.extra_height > 0.19)
    );
    for density in ["0%", "100%"] {
        p.put("sparse_infill_density", density);
        assert_eq!(slice(&stock(2., false), &p).distance(Role::Sparse), 0.);
    }
}

#[test]
fn lightning_multiline_and_smoothing_keep_branches_out_of_the_bore() {
    use geo::{Intersects, Line, Rect};
    let hole = Rect::new((12., 12.), (16., 16.));
    let mesh = stock(2., true);
    let mut profile = Profile::from_json(include_str!("../examples/lightning.json")).unwrap();
    profile.put("sparse_infill_density", "45%");
    for count in ["1", "2", "3"] {
        profile.put("fill_multiline", count);
        for smooth in ["0%", "100%"] {
            profile.put("sparse_infill_smooth_factor", smooth);
            let job = slice(&mesh, &profile);
            assert!(job.distance(Role::Sparse) > 0.);
            for m in job
                .layers()
                .iter()
                .flat_map(|l| l.moves.iter())
                .filter(|m| m.role == Role::Sparse)
            {
                assert!(!hole.intersects(&Line::new(m.from, m.to)));
            }
        }
    }
}

const DENSITY_MODES: [&str; 7] = [
    "distance_warp",
    "smooth_blend",
    "stepped_shells",
    "lobes",
    "normal_z",
    "normal_y",
    "normal_x",
];

#[test]
fn adaptive_density_tracks_the_reference_on_both_sides_of_the_midplane() {
    // Official 2.5.4 Linux CLI, 8 × 8 × 2 mm. The grid's Z origin
    // includes a padding cell and the fill is sampled at layer midpoints.
    let mesh = stock(2., false);
    let mut profile =
        Profile::from_json(include_str!("../examples/adaptive_density.json")).unwrap();
    for (mode, lengths) in DENSITY_MODES.into_iter().zip([
        [15.52031, 14.34529, 14.26262, 10.72528],
        [17.32508, 14.47616, 15.14986, 12.47728],
        [11.16836, 7.59501, 7.87389, 12.24918],
        [21.40311, 20.961, 20.96688, 17.17313],
        [18.44339, 18.53494, 18.47639, 12.21895],
        [14.11633, 13.10092, 12.88441, 11.96135],
        [16.28391, 16.57776, 17.12482, 10.82004],
    ]) {
        profile.put("adaptive_infill_mode", mode);
        let job = slice(&mesh, &profile);
        for (i, d) in lengths.into_iter().enumerate() {
            let actual = sparse_length(&job, i + 3);
            assert!((actual - d).abs() < 0.02, "{mode} {i}: {actual} vs {d}");
        }
    }
}

#[test]
fn adaptive_tpms_respects_gradient_and_translation() {
    let a = stock(2., false);
    let b = support::from_faces(roof_block(8., 13.25));
    for (pattern, mode, gradient, expected) in [
        (
            "tpmsd",
            "smooth_blend",
            "quadratic",
            [25.10144, 21.146, 20.80414, 22.49235],
        ),
        (
            "tpmsfk",
            "normal_z",
            "exponential",
            [13.71914, 13.83483, 14.01177, 11.34129],
        ),
        (
            "gyroid",
            "distance_warp",
            "linear",
            [15.52031, 14.34529, 14.26262, 10.72528],
        ),
    ] {
        let mut profile = periodic_profile(pattern, false);
        profile.put("adaptive_infill_mode", mode);
        profile.put("adaptive_infill_gradient", gradient);
        let first = slice(&a, &profile);
        profile.put("gyroid_optimized", "1");
        let other = slice(&b, &profile);
        for (i, d) in expected.into_iter().enumerate() {
            assert!((sparse_length(&first, i + 3) - d).abs() < 0.02);
            assert_eq!(
                sparse_segments(&first, i + 3, [0., 0.]),
                sparse_segments(&other, i + 3, [13.25, 0.])
            );
        }
    }
}

#[test]
fn adaptive_density_keeps_holes_clear_even_when_the_interior_is_denser() {
    use geo::{Intersects, Line, Rect};
    let hole = Rect::new((12., 12.), (16., 16.));
    let mesh = stock(2., true);
    let mut profile = periodic_profile("gyroid", false);
    profile.put("adaptive_infill_interior_density", "47.5%");
    profile.put("infill_anchor_max", "20");
    for mode in DENSITY_MODES {
        profile.put("adaptive_infill_mode", mode);
        let job = slice(&mesh, &profile);
        assert!(job.distance(Role::Sparse) > 0.);
        for layer in 3..7 {
            for (a, b) in plane_moves(&job, layer, Role::Sparse) {
                assert!(!hole.intersects(&Line::new(a, b)), "{mode} {a:?} {b:?}");
            }
        }
    }
}

#[test]
fn adaptive_field_only_applies_to_sparse_tpms() {
    let mesh = stock(2., false);
    for (pattern, density) in [
        ("gyroid", "0%"),
        ("tpmsd", "100%"),
        ("grid", "20%"),
        ("crosshatch", "20%"),
    ] {
        let mut p = periodic_profile(pattern, false);
        p.put("sparse_infill_density", density);
        let plain = slice(&mesh, &p);
        p.put("adaptive_infill_mode", "distance_warp");
        assert_eq!(
            plain.simulation_gcode(),
            slice(&mesh, &p).simulation_gcode()
        );
    }
}

#[test]
fn exposed_sparse_overlap_is_not_reused_inside_the_prism() {
    let mesh = stock(2., false);
    for generator in ["classic", "arachne"] {
        let mut profile = Profile::from_json(include_str!("../examples/arcs.json")).unwrap();
        profile.put("wall_generator", generator);
        profile.put("sparse_infill_pattern", "alignedrectilinear");
        profile.put("sparse_infill_density", "30%");
        profile.put("infill_direction", "0");
        profile.put("infill_anchor_max", "0");
        for (outer, inner) in [("0%", "50%"), ("50%", "0%")] {
            profile.put("top_bottom_infill_wall_overlap", outer);
            profile.put("infill_wall_overlap", inner);
            let mixed = slice(&mesh, &profile);
            for (pct, indices) in [(outer, vec![0, 9]), (inner, vec![1, 3, 8])] {
                profile.put("top_bottom_infill_wall_overlap", pct);
                profile.put("infill_wall_overlap", pct);
                let uniform = slice(&mesh, &profile);
                for i in indices {
                    assert_eq!(
                        plane_moves(&mixed, i, Role::Sparse),
                        plane_moves(&uniform, i, Role::Sparse)
                    );
                }
            }
            assert_ne!(
                plane_moves(&mixed, 0, Role::Sparse),
                plane_moves(&mixed, 1, Role::Sparse)
            );
        }
    }
}

#[test]
fn external_bridges_and_overhangs_use_the_configured_pressure_override() {
    let mut profile = Profile::from_json(include_str!("../examples/flow.json")).unwrap();
    profile.put("adaptive_pressure_advance_bridges", "0.125");
    let g = slice(&arch(), &profile).simulation_gcode();
    assert!(g.contains(";TYPE:Bridge\n"));
    let mut role = "";
    let mut pressure = "";
    let mut count = 0;
    for line in g.lines() {
        if let Some(label) = line.strip_prefix(";TYPE:") {
            role = label;
        }
        if let Some(pa) = line.strip_prefix("M900 K") {
            pressure = pa.split_whitespace().next().unwrap();
        }
        if line.starts_with("G1 X") && line.contains(" E") {
            let external = matches!(role, "Overhang wall" | "Bridge");
            assert_eq!(pressure == "0.125", external, "{role}: {line}");
            count += usize::from(external);
        }
    }
    assert!(count > 2);
}

#[test]
fn narrow_bore_splits_only_the_solid_bead_and_preserves_its_widths() {
    let mut profile = Profile::from_json(include_str!("../examples/flow.json")).unwrap();
    let mesh = stock(2., true);
    let fitted = slice(&mesh, &profile);
    let solid = |job: &Job| {
        job.layers()[1]
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid)
            .map(|m| (m.from, m.to, m.width))
            .collect::<Vec<_>>()
    };
    let lines = solid(&fitted);
    let length = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let flat = lines
        .iter()
        .filter(|(a, b, _)| length(*a, *b) > 2.)
        .collect::<Vec<_>>();
    assert_eq!(flat.len(), 4);
    assert!(flat.iter().all(|(_, _, w)| (*w - 0.52876).abs() < 0.00001));
    assert!(lines.iter().all(|(_, _, w)| (0.45..0.529).contains(w)));
    let xy = lines.iter().map(|(a, b, _)| length(*a, *b)).sum::<f64>();
    assert!((xy - 29.4703).abs() < 0.03);
    let mut split = [false; 4];
    for (a, b, w) in &lines {
        for t in [0., 0.5, 1.] {
            let x = a[0] + (b[0] - a[0]) * t - 14.;
            let y = a[1] + (b[1] - a[1]) * t - 14.;
            let bore = (x.abs() - 2.).max(0.).hypot((y.abs() - 2.).max(0.));
            assert!(bore > w * 0.5 && x.abs().max(y.abs()) + 0.5 * w < 4.);
            if *w < 0.451 {
                split[usize::from(x > 0.) + 2 * usize::from(y > 0.)] = true;
            }
        }
    }
    assert!(split.iter().all(|v| *v));
    let gcode = fitted.simulation_gcode();
    assert!(gcode.contains(";WIDTH:0.45005") && gcode.contains(";WIDTH:0.52876"));
    profile.put("detect_narrow_internal_solid_infill", "0");
    let raster = slice(&mesh, &profile);
    assert!(solid(&raster).iter().all(|(_, _, w)| *w < 0.41));
    for role in [
        Role::OuterWall,
        Role::InnerWall,
        Role::Top,
        Role::Bottom,
        Role::Sparse,
    ] {
        assert!((fitted.distance(role) - raster.distance(role)).abs() < 1e-5);
    }
}

#[test]
fn narrow_frame_switches_bead_count_without_swallowing_the_core() {
    let profile = Profile::from_json(include_str!("../examples/flow.json")).unwrap();
    for (span, count) in [
        (1.90, 1),
        (2.05, 1),
        (2.1, 1),
        (2.15, 2),
        (2.35, 2),
        (2.45, 2),
    ] {
        let job = slice(&support::stock_inner(2., Some(span)), &profile);
        for i in [1, 2, 7, 8] {
            let mut widths = Vec::new();
            for m in job.layers()[i]
                .moves
                .iter()
                .filter(|m| m.role == Role::Solid)
            {
                for k in 0..2 {
                    if m.from[k].min(m.to[k]) <= 14. && m.from[k].max(m.to[k]) > 14. {
                        widths.push(m.width);
                    }
                }
            }
            assert_eq!(widths.len(), 4 * count, "{span}, layer {i}");
            let expected = (span - 1.514159265) / count as f64 + 0.042920367;
            assert!(widths.iter().all(|w| (*w - expected).abs() < 0.00001));
        }
    }
}

#[test]
fn three_solid_lines_split_the_middle_bead_at_each_bore_corner() {
    let mut profile = Profile::from_json(include_str!("../examples/flow.json")).unwrap();
    profile.put("wall_loops", "1");
    profile.put("seam_gap", "10%");
    let mesh = stock(2., true);
    let fitted = slice(&mesh, &profile);
    for layer in [1, 2, 7, 8] {
        let mut length = 0.;
        let mut crossings = Vec::new();
        let mut split = [false; 4];
        for m in fitted.layers()[layer]
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid)
        {
            let [x, y] = m.from.map(|v| v - 14.);
            let [a, b] = m.to.map(|v| v - 14.);
            length += (x - a).hypot(y - b);
            if x.min(a) < 0. && x.max(a) >= 0. || y.min(b) < 0. && y.max(b) >= 0. {
                crossings.push(m.width);
            }
            if (0.44..0.51).contains(&m.width) && x.abs().min(y.abs()) > 2.6 {
                split[usize::from(x > 0.) + 2 * usize::from(y > 0.)] = true;
            }
            for t in [0., 0.5, 1.] {
                let x = (x + (a - x) * t).abs();
                let y = (y + (b - y) * t).abs();
                assert!((x - 2.).max(0.).hypot((y - 2.).max(0.)) > 0.5 * m.width);
                assert!(x.max(y) + 0.5 * m.width < 4.);
            }
        }
        assert_eq!(crossings.len(), 12);
        assert_eq!(
            crossings
                .iter()
                .filter(|w| (**w - 0.4).abs() < 1e-5)
                .count(),
            8
        );
        assert_eq!(
            crossings
                .iter()
                .filter(|w| (**w - 0.5717).abs() < 0.001)
                .count(),
            4
        );
        assert_eq!(split, [true; 4]);
        // OrcaSlicer 2.5.4, with a 0.04 mm cut on each path.
        assert!((length - 76.392).abs() < 0.2, "{length}");
    }
    profile.put("detect_narrow_internal_solid_infill", "0");
    let raster = slice(&mesh, &profile);
    assert!((fitted.distance(Role::OuterWall) - raster.distance(Role::OuterWall)).abs() < 1e-5);
    let mut raster_widths = raster.layers()[1]
        .moves
        .iter()
        .filter(|m| m.role == Role::Solid)
        .map(|m| m.width);
    let uniform = raster_widths.next().unwrap();
    assert!(raster_widths.all(|w| (w - uniform).abs() < 1e-6));
}

#[test]
fn isolated_fifth_beads_follow_the_four_rotated_diagonals() {
    let mut profile = Profile::from_json(include_str!("../examples/flow.json")).unwrap();
    profile.put("wall_loops", "3");
    let t = 3.42832;
    let stock = support::frame(2., 0., 4. + 2. * t, Some((t, t + 4.)));
    for angle in [0_f64, 30., 45.] {
        let (sin, cos) = angle.to_radians().sin_cos();
        let mesh = support::from_faces(
            stock
                .triangles()
                .iter()
                .map(|tri| tri.map(|[x, y, z]| [x * cos - y * sin, x * sin + y * cos, z]))
                .collect(),
        );
        let job = slice(&mesh, &profile);
        let center = [0, 1].map(|i| {
            let axis = job.layers()[1]
                .moves
                .iter()
                .filter(|m| m.role == Role::OuterWall)
                .map(|m| m.from[i]);
            (axis.clone().reduce(f64::min).unwrap() + axis.reduce(f64::max).unwrap()) * 0.5
        });
        let mut segments = [0; 4];
        let mut length = 0.;
        for m in job.layers()[1]
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid)
        {
            let [u, v] = [m.from[0] - center[0], m.from[1] - center[1]];
            let (x, y) = (u * cos + v * sin, v * cos - u * sin);
            let d = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
            assert!(d > 1e-6);
            length += d;
            if (m.width - 0.38808).abs() < 0.0001 {
                assert!((x.abs() - 3.4274).hypot(y.abs() - 3.4274) < 0.044);
                assert!(d < 0.08);
                segments[usize::from(x > 0.) + 2 * usize::from(y > 0.)] += 1;
            }
        }
        assert_eq!(segments, [3; 4], "{angle}");
        assert!((length - 97.389).abs() < 1.5, "{angle} {length}");
    }
}

#[test]
fn monotonic_bottom_finishes_both_bore_strips_before_the_far_edge() {
    let mut profile = Profile::from_json(include_str!("../examples/flow.json")).unwrap();
    profile.put("wall_loops", "1");
    let job = slice(&stock(2., true), &profile);
    let moves: Vec<_> = job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.role == Role::Bottom)
        .collect();
    let first = moves.first().unwrap();
    let last = moves.last().unwrap();
    assert!(first.from[0] > 17. && first.from[1] < 11.);
    assert!(last.to[0] < 11. && last.to[1] > 17.);
    let mut strips = Vec::new();
    for m in moves {
        let [x, y] = m.from;
        if (y - 14.).abs() < 1.8 {
            assert!(x.max(m.to[0]) < 12. || x.min(m.to[0]) > 16.);
            let right = x > 14.;
            if strips.last() != Some(&right) {
                strips.push(right);
            }
        }
    }
    assert_eq!(strips, [true, false]);
}

#[test]
fn solid_forks_follow_the_local_axes_of_an_oblique_rectangular_bore() {
    let profile = Profile::from_json(include_str!("../examples/flow.json")).unwrap();
    let frame = stock(2., true);
    for angle in [0_f64, 30., 45.] {
        let (s, c) = angle.to_radians().sin_cos();
        let mesh = support::from_faces(
            frame
                .triangles()
                .iter()
                .map(|face| {
                    face.map(|[x, y, z]| {
                        let x = if x >= 6. { x + 3. } else { x };
                        [10. + x * c - y * s, 10. + x * s + y * c, z]
                    })
                })
                .collect(),
        );
        let job = slice(&mesh, &profile);
        let distance = job.layers()[1]
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid)
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum::<f64>();
        assert!((distance - 35.477).abs() < 0.01, "{angle} {distance}");
    }
}

#[test]
fn monotonic_rows_can_return_along_the_fillet_without_entering_the_bore() {
    let mesh = support::stock_inner(2., Some(2.1));
    let mut profile = Profile::from_json(include_str!("../examples/flow.json")).unwrap();
    // The full row at each end lies outside the half-pitch contour.
    // The next row can connect both halves by following that contour.
    for angle in ["0", "90"] {
        profile.put("solid_infill_direction", angle);
        let job = slice(&mesh, &profile);
        let mut returns = 0;
        for m in job.layers()[0]
            .moves
            .iter()
            .filter(|m| m.role == Role::Bottom)
        {
            let axis = usize::from(angle == "90");
            let other = 1 - axis;
            if (m.from[axis] - m.to[axis]).abs() > 3.5 && (m.from[other] - 14.).abs() < 2.76 {
                returns += 1;
            }
            for t in [0., 0.25, 0.5, 0.75, 1.] {
                let x = (m.from[0] + (m.to[0] - m.from[0]) * t - 14.).abs();
                let y = (m.from[1] + (m.to[1] - m.from[1]) * t - 14.).abs();
                assert!((x - 1.9).max(0.).hypot((y - 1.9).max(0.)) > 0.6);
            }
        }
        assert_eq!(returns, 2);
    }
    profile.put("bottom_surface_pattern", "monotonicline");
    let free = slice(&mesh, &profile);
    assert!((free.distance(Role::Bottom) - free.distance(Role::Top)).abs() < 0.001);
}

#[test]
fn cooling_restores_part_fan_between_interfaces_overhangs_and_walls() {
    let profile = Profile::from_json(
        r#"{
        "enable_support":1, "support_style":"snug", "support_interface_top_layers":2,
        "support_material_interface_fan_speed":67, "overhang_fan_speed":80,
        "fan_min_speed":40, "fan_max_speed":40, "reduce_fan_stop_start_freq":true,
        "slow_down_for_layer_cooling":false, "close_fan_the_first_x_layers":0
    }"#,
    )
    .unwrap();
    let job = slice(&arch(), &profile);
    let code = job.simulation_gcode();
    let mut depositions = job
        .layers()
        .iter()
        .flat_map(|l| &l.moves)
        .filter(|m| m.extrude)
        .peekable();
    let mut role = "";
    let mut speed = "";
    let mut seen = [false; 4];
    for line in code.lines() {
        if let Some(name) = line.strip_prefix(";TYPE:") {
            role = name;
        }
        if let Some(s) = line.strip_prefix("M106 S") {
            speed = s;
        }
        if line.starts_with("G1 X") && line.contains(" E") {
            let m = depositions.next().unwrap();
            let (i, expected) = match role {
                "Outer wall"
                    if depositions
                        .peek()
                        .is_some_and(|next| next.role == Role::Overhang) =>
                {
                    assert!((m.from[0] - m.to[0]).abs() <= 0.201);
                    (3, "204")
                }
                "Support interface" => (0, "171"),
                "Overhang wall" | "Bridge" => (1, "204"),
                "Outer wall" => (2, "102"),
                _ => continue,
            };
            seen[i] = true;
            assert_eq!(speed, expected, "{role}");
        }
    }
    assert!(seen.into_iter().all(|v| v));
}

#[test]
fn partial_overhang_fan_can_split_a_wall_without_changing_its_speed() {
    let mut profile = Profile::from_json(include_str!("../examples/bridges.json")).unwrap();
    profile.put("enable_overhang_speed", "0");
    profile.put("slow_down_for_layer_cooling", "0");
    profile.put("overhang_fan_threshold", "25%");
    profile.put("overhang_fan_speed", "80");
    profile.put("fan_max_speed", "40");
    let job = slice(&arch(), &profile);
    let moves = &job.layers()[10].moves;
    assert!((1..=4).all(|band| moves.iter().any(|m| m.overhang == band)));
    let code = job.simulation_gcode();
    let mut fan = 0;
    let mut depositions = moves.iter().filter(|m| m.extrude);
    for line in code
        .split(";LAYER:10\n")
        .nth(1)
        .unwrap()
        .split(";LAYER:11")
        .next()
        .unwrap()
        .lines()
    {
        if let Some(s) = line.strip_prefix("M106 S") {
            fan = s.parse::<u32>().unwrap();
        }
        if line.starts_with("G1 X") && line.contains(" E") {
            let m = depositions.next().unwrap();
            if m.overhang > 0 {
                assert_eq!(fan == 204, m.overhang >= 2);
                assert!(line.ends_with(" F1200.000"));
            }
        }
    }
    assert!(depositions.next().is_none());
}

fn angle_bracket(tee: bool, angle: f64) -> Mesh {
    arm_bracket(tee, angle, 5.)
}

fn arm_bracket(tee: bool, angle: f64, arm: f64) -> Mesh {
    let a = if tee { (14. - arm) * 0.5 } else { 0. };
    let mut outline = vec![
        [0., 0.],
        [14., 0.],
        [14., arm],
        [a + arm, arm],
        [a + arm, 14.],
        [a, 14.],
    ];
    if tee {
        outline.extend([[a, arm], [0., arm]]);
    }
    let (sin, cos) = angle.to_radians().sin_cos();
    let rotate = |[x, y]: [f64; 2]| [20. + x * cos - y * sin, 20. + x * sin + y * cos];
    let rings = [0., 2.]
        .into_iter()
        .map(|z| {
            outline
                .iter()
                .map(|&p| {
                    let [x, y] = rotate(p);
                    [x, y, z]
                })
                .collect()
        })
        .collect();
    support::from_faces(support::loft(rings, rotate([a + arm * 0.5, arm * 0.5])))
}

#[test]
fn inner_wall_and_bottom_turn_share_the_reentrant_fillet() {
    let profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    let job = slice(&angle_bracket(false, 0.), &profile);
    let moves = &job.layers()[0].moves;
    let length = |role| {
        moves
            .iter()
            .filter(|m| m.role == role)
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum::<f64>()
    };
    assert!((length(Role::InnerWall) - 53.466).abs() < 0.01);
    assert!((length(Role::Bottom) - 237.839).abs() < 0.1);
    let rows = moves
        .iter()
        .filter(|m| m.role == Role::Bottom && (m.from[0] - m.to[0]).abs() > 10.);
    assert_eq!(rows.count(), 10);
    assert!(moves.iter().any(|m| m.role == Role::Bottom
        && (m.from[0] - m.to[0]).abs() > 0.05
        && (m.from[1] - m.to[1]).abs() > 0.05));
}

#[test]
fn short_strokes_become_loops_only_on_the_narrow_arm() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    for angle in [0., 30., 90.] {
        profile.put("solid_infill_direction", &angle.to_string());
        let mesh = angle_bracket(false, angle);
        for detect in ["1", "0"] {
            profile.put("detect_narrow_internal_solid_infill", detect);
            let job = slice(&mesh, &profile);
            let (sin, cos) = angle.to_radians().sin_cos();
            let mut along = 0;
            let mut across = 0;
            for m in job.layers()[1]
                .moves
                .iter()
                .filter(|m| m.role == Role::Solid)
            {
                let (x, y) = (m.to[0] - m.from[0], m.to[1] - m.from[1]);
                if (x * cos + y * sin).abs() > 4. {
                    along += 1;
                }
                if (y * cos - x * sin).abs() > 10. {
                    across += 1;
                }
            }
            assert!(across >= 8, "missing long raster at {angle}");
            assert_eq!(
                along,
                if detect == "1" { 10 } else { 0 },
                "angle={angle} detect={detect}"
            );
        }
    }
}

#[test]
fn monotonic_tee_keeps_the_crossbar_and_alternates_free_lines() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    let job = slice(&angle_bracket(true, 0.), &profile);
    let top: Vec<_> = job
        .layers()
        .last()
        .unwrap()
        .moves
        .iter()
        .filter(|m| m.role == Role::Top)
        .collect();
    assert_eq!(
        top.iter()
            .filter(|m| (m.to[1] - m.from[1]).abs() > 10.)
            .count(),
        11
    );
    assert!(
        top.windows(2)
            .all(|p| (p[0].to[1] - p[0].from[1]) * (p[1].to[1] - p[1].from[1]) < 0.)
    );
    let mut bottom = job.layers()[0]
        .moves
        .iter()
        .filter(|m| m.role == Role::Bottom);
    let mut end = bottom.next().unwrap().to;
    for m in bottom {
        assert_eq!(end, m.from);
        end = m.to;
    }
}

#[test]
fn thin_solid_strips_survive_next_to_an_internal_bridge() {
    let square = |d: f64, z| {
        vec![
            [d, d, z],
            [8. - d, d, z],
            [8. - d, 8. - d, z],
            [d, 8. - d, z],
        ]
    };
    let mesh = support::from_faces(support::loft(
        vec![
            square(0., 0.),
            square(0., 1.8),
            square(-0.6, 1.8),
            square(-0.6, 4.),
        ],
        [4., 4.],
    ));
    let job = slice(&mesh, &sparse_roof("nofilter"));
    for role in [Role::Solid, Role::InternalBridge] {
        assert!(
            job.layers()[10].moves.iter().any(|m| m.role == role),
            "{role:?}"
        );
    }
}

#[test]
fn oblique_turns_do_not_extrude_at_a_stationary_xy_after_rounding() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    profile.put("solid_infill_direction", "30");
    profile.put("infill_direction", "30");
    let job = slice(&angle_bracket(false, 0.), &profile);
    let at_export = |point: [f64; 2]| point.map(|p| (p * 1000.).round());
    let mut count = 0;
    for m in job
        .layers()
        .iter()
        .flat_map(|l| &l.moves)
        .filter(|m| m.role == Role::Solid)
    {
        assert_ne!(at_export(m.from), at_export(m.to));
        count += 1;
    }
    assert!(count > 100);
}

#[test]
fn narrow_solid_recovers_only_printable_shoulders() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    for tee in [false, true] {
        for angle in [0_f64, 30., 90.] {
            profile.put("solid_infill_direction", &angle.to_string());
            let (sin, cos) = angle.to_radians().sin_cos();
            for (arm, detect, recover) in [
                (2.90, "1", false),
                (2.95, "1", true),
                (3., "1", true),
                (3., "0", false),
            ] {
                profile.put("detect_narrow_internal_solid_infill", detect);
                let job = slice(&arm_bracket(tee, angle, arm), &profile);
                for i in [2, 8] {
                    let shoulders: Vec<_> = job.layers()[i]
                        .moves
                        .iter()
                        .filter(|m| {
                            m.role == Role::Solid
                                && (m.width - 0.38292).abs() < 0.0001
                                && ((m.to[0] - m.from[0]) * cos + (m.to[1] - m.from[1]) * sin).abs()
                                    > 3.5
                        })
                        .collect();
                    assert_eq!(
                        shoulders.len(),
                        if recover { 1 + usize::from(tee) } else { 0 },
                        "tee={tee} angle={angle} arm={arm} detect={detect} layer={i}"
                    );
                    for m in shoulders {
                        let cross = (m.to[1] - m.from[1]) * cos - (m.to[0] - m.from[0]) * sin;
                        assert!(cross.abs() < 0.00001);
                    }
                }
            }
        }
    }
}

#[test]
fn probes_near_a_tangent_measure_the_rounded_notch() {
    // The test mesh starts at (20, 20) and slice() translates it by (10, 10).
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    for (tee, arm, y, length) in [(true, 4.5, 33.6099, 3.9028), (false, 5.2, 34.3169, 7.9598)] {
        let job = slice(&arm_bracket(tee, 0., arm), &profile);
        let matches = job.layers()[2]
            .moves
            .iter()
            .filter(|m| {
                m.role == Role::Solid
                    && (m.width - 0.38292).abs() < 0.0001
                    && (m.from[1] - y).abs() < 0.001
                    && (m.to[1] - y).abs() < 0.001
                    && ((m.from[0] - m.to[0]).abs() - length).abs() < 0.025
            })
            .count();
        assert_eq!(matches, 1 + usize::from(tee));
    }
}

#[test]
fn shoulder_floor_depends_on_nozzle_not_wall_thresholds() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    profile.put("nozzle_diameter", "0.5");
    profile.put("min_bead_width", "65%");
    profile.put("min_feature_size", "15%");
    for (arm, expected) in [(2.92, 0), (3., 1)] {
        let job = slice(&arm_bracket(false, 0., arm), &profile);
        let matches = job.layers()[2]
            .moves
            .iter()
            .filter(|m| {
                m.role == Role::Solid
                    && (m.width - 0.46792).abs() < 0.0001
                    && (m.from[0] - m.to[0]).abs() > 10.
            })
            .count();
        assert_eq!(matches, expected, "arm={arm}");
    }
}

#[test]
fn narrow_arms_distribute_solid_across_one_two_or_three_beads() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    // Lines at a plane 2 mm in from the right end. Both scan
    // directions and both shoulders must survive grid rounding.
    for tee in [false, true] {
        for (angle, scan) in [(0_f64, 0.), (30., 30.), (90., 90.), (0., 45.)] {
            profile.put("solid_infill_direction", &scan.to_string());
            let (sin, cos) = angle.to_radians().sin_cos();
            let local = |[x, y]: [f64; 2]| {
                [
                    (x - 30.) * cos + (y - 30.) * sin,
                    (y - 30.) * cos - (x - 30.) * sin,
                ]
            };
            for (arm, count) in [
                (1.90, 1),
                (2.12, 1),
                (2.13, 2),
                (2.53, 2),
                (2.54, 3),
                (2.80, 3),
            ] {
                let mesh = arm_bracket(tee, angle, arm);
                let job = slice(&mesh, &profile);
                for i in [1, 2, 7, 8] {
                    let mut rows = Vec::new();
                    for m in job.layers()[i]
                        .moves
                        .iter()
                        .filter(|m| m.role == Role::Solid)
                    {
                        let [x, y] = local(m.from);
                        let [u, v] = local(m.to);
                        if x.min(u) <= 12. && x.max(u) > 12. {
                            rows.push((y + (12. - x) * (v - y) / (u - x), m.width));
                        }
                    }
                    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
                    assert_eq!(
                        rows.len(),
                        count,
                        "tee={tee} arm={arm} angle={angle} scan={scan} layer={i}"
                    );
                    let correction = 0.2 * (1. - std::f64::consts::FRAC_PI_4);
                    let pitch = 0.4 - correction;
                    let span = arm - 2. * (0.4 + pitch);
                    let mut y = 0.4 + pitch;
                    for (n, (pos, w)) in rows.into_iter().enumerate() {
                        let step = match (count, n) {
                            (3, 1) => span - 2. * pitch,
                            (3, _) => pitch,
                            _ => span / count as f64,
                        };
                        assert!(
                            (pos - y - 0.5 * step).abs() < 0.001,
                            "{pos} at {angle} arm {arm}"
                        );
                        assert!((w - step - correction).abs() < 0.001);
                        y += step;
                    }
                }
            }
        }
    }
}

#[test]
fn narrow_tee_keeps_a_central_raster_between_the_three_tips() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    let tee = arm_bracket(true, 0., 2.8);
    for detect in ["1", "0"] {
        profile.put("detect_narrow_internal_solid_infill", detect);
        let job = slice(&tee, &profile);
        let moves = &job.layers()[2].moves;
        let tips = moves
            .iter()
            .filter(|m| {
                m.role == Role::Solid
                    && (m.width - 0.6146).abs() < 0.0001
                    && (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) > 2.5
            })
            .count();
        assert_eq!(tips, if detect == "1" { 3 } else { 0 });
        if detect == "1" {
            let rows = moves
                .iter()
                .filter(|m| {
                    m.role == Role::Solid
                        && (m.width - 0.4).abs() < 0.0001
                        && (m.from[0] - 37.) * (m.to[0] - 37.) < 0.
                        && m.from[1] < 33.3
                        && (m.from[1] - m.to[1]).abs() < 0.001
                })
                .count();
            assert_eq!(rows, 6);
        }
    }
}

#[test]
fn paired_arms_adjust_the_long_rows_through_the_stem() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    // Sample across the stem 9 mm above the base. The last row may
    // follow a short section of the inset before reaching the far end.
    for angle in [0_f64, 30., 90.] {
        profile.put("solid_infill_direction", &angle.to_string());
        let (sin, cos) = angle.to_radians().sin_cos();
        let local = |[x, y]: [f64; 2]| {
            [
                (x - 30.) * cos + (y - 30.) * sin,
                (y - 30.) * cos - (x - 30.) * sin,
            ]
        };
        for (arm, n, left, right, width) in [
            (3.10, 4, 6.5953, 7.6665, 0.4000),
            (3.20, 5, 6.2500, 7.7179, 0.4236),
            (3.30, 5, 6.1727, 7.4052, 0.4274),
            (3.40, 6, 6.1477, 7.7897, 0.4274),
            (4.10, 8, 5.7941, 8.1114, 0.4135),
            (4.80, 10, 5.4406, 8.4721, 0.4108),
        ] {
            let job = slice(&arm_bracket(true, angle, arm), &profile);
            let mut rows = Vec::new();
            for m in job.layers()[1]
                .moves
                .iter()
                .filter(|m| m.role == Role::Solid)
            {
                let [x, y] = local(m.from);
                let [u, v] = local(m.to);
                if y.min(v) <= 9. && y.max(v) > 9. {
                    rows.push((x + (9. - y) * (u - x) / (v - y), m.width));
                }
            }
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert_eq!(rows.len(), n, "angle {angle} arm {arm}, {rows:?}");
            assert!((rows[0].0 - left).abs() < 0.005);
            assert!((rows[n - 1].0 - right).abs() < 0.005);
            assert!((rows[n - 1].1 - width).abs() < 0.001);
        }
    }
}

#[test]
fn tee_junction_does_not_change_bridge_clearance() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    for (arm, bridge) in [(3.5, false), (3.55, true), (3.60, true)] {
        let job = slice(&arm_bracket(true, 0., arm), &profile);
        assert_eq!(
            job.layers()[7]
                .moves
                .iter()
                .any(|m| m.role == Role::InternalBridge),
            bridge
        );
    }
}

#[test]
fn inserted_solid_reserves_the_top_face_and_does_not_anchor_an_interior_bridge() {
    let profile = Profile::from_json(include_str!("../examples/solid_layers.json")).unwrap();
    let job = slice(&terrace(4.), &profile);
    let anchor = &job.layers()[8].moves;
    assert!(anchor.iter().any(|m| m.role == Role::InternalBridge));
    assert!(!anchor.iter().any(|m| m.role == Role::Solid));
    let inserted = &job.layers()[9].moves;
    let radius = |m: &orca_rust_core::job::Move| (m.to[0] - 18.).abs().max((m.to[1] - 18.).abs());
    let edge = inserted
        .iter()
        .filter(|m| m.role == Role::Top)
        .map(radius)
        .fold(f64::INFINITY, f64::min);
    assert!((2.70..2.78).contains(&edge), "{edge}");
    assert!(inserted.iter().any(|m| m.role == Role::InternalBridge));
    assert!(
        inserted
            .iter()
            .filter(|m| m.role == Role::InternalBridge)
            .all(|m| radius(m) < edge)
    );
}

#[test]
fn a_step_hidden_by_two_walls_still_has_solid_backing() {
    let mut profile = Profile::from_json(include_str!("../examples/solid_layers.json")).unwrap();
    profile.put("extra_solid_infills", "3,7#2,12");
    let mesh = terrace(0.6);
    for reverse in [false, true] {
        let part = support::from_faces(
            mesh.triangles()
                .iter()
                .map(|t| {
                    let mut f = *t;
                    if reverse {
                        f = f.map(|[x, y, z]| [x, y, 4. - z]);
                        f.reverse();
                    }
                    f
                })
                .collect(),
        );
        let job = slice(&part, &profile);
        let moves = &job.layers()[if reverse { 10 } else { 9 }].moves;
        assert!(moves.iter().any(|m| m.role == Role::Solid));
        assert!(moves.iter().any(|m| m.role == Role::Sparse));
        assert!(
            !moves
                .iter()
                .any(|m| matches!(m.role, Role::Top | Role::Bridge | Role::InternalBridge))
        );
    }
}

fn inverted_cantilever() -> Mesh {
    support::from_faces(
        cantilever()
            .triangles()
            .iter()
            .map(|t| {
                let mut f = t.map(|[x, y, z]| [x, y, 4. - z]);
                f.reverse();
                f
            })
            .collect(),
    )
}

#[test]
fn a_single_step_lands_beyond_a_sparse_line_before_adding_the_next_solid() {
    let step = inverted_cantilever();
    let mut profile = Profile::from_json(include_str!("../examples/solid_layers.json")).unwrap();
    for (density, reference) in [(12, 1.874), (15, 3.064), (20, 2.469), (25, 2.112)] {
        profile.put("sparse_infill_density", &format!("{density}%"));
        let job = slice(&step, &profile);
        let end = job.layers()[8]
            .moves
            .iter()
            .find(|m| {
                m.role == Role::InternalBridge
                    && (m.from[1] - 14.).abs() < 0.3
                    && (m.from[0] - m.to[0]).abs() > 8.
            })
            .map(|m| m.from[0].min(m.to[0]) - 10.)
            .unwrap();
        assert!((end - reference).abs() < 0.001, "{density} {end}");
        assert!(
            !job.layers()[8].moves.iter().any(|m| m.role == Role::Solid),
            "A bridge ending at the wall must leave no extra solid strokes at {density}%"
        );
        if density == 20 {
            let next = &job.layers()[9].moves;
            assert!(next.iter().any(|m| m.role == Role::Solid));
            assert!(!next.iter().any(|m| m.role == Role::InternalBridge));
        }
    }
}

#[test]
fn a_cached_seam_cannot_extend_a_new_inner_loop_over_a_top_face() {
    // At the step the smaller rectangle can share its vertex count and
    // first edge with the original full inner loop, but not its rear seam.
    let mesh = inverted_cantilever();
    let mut profile = ledge_profile();
    profile.put("top_surface_expansion", "0");
    for (generator, walls, expected) in [
        ("arachne", "2", 19.406),
        ("arachne", "3", 35.956),
        ("classic", "2", 19.198),
        ("classic", "3", 35.538),
    ] {
        profile.put("wall_generator", generator);
        profile.put("wall_loops", walls);
        for mode in ["aligned", "aligned_back", "back", "nearest"] {
            profile.put("seam_position", mode);
            let job = slice(&mesh, &profile);
            let mut lines = job.layers()[9]
                .moves
                .iter()
                .filter(|m| m.role == Role::InnerWall);
            let length = lines
                .clone()
                .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
                .sum::<f64>();
            assert!(
                (length - expected).abs() < 0.01,
                "{generator} {walls} {mode} {length}"
            );
            assert!(lines.all(|m| m.from[0] < 14. && m.to[0] < 14.));
        }
    }
}

fn shell_ramp(shift: f64, bottom: bool) -> Mesh {
    let edge = |z: f64| {
        let w = 10. + shift * (if bottom { z } else { 4. - z }) / 0.2;
        vec![[0., 0., z], [w, 0., z], [w, 10., z], [0., 10., z]]
    };
    support::from_faces(support::loft(vec![edge(0.), edge(4.)], [5., 5.]))
}

#[test]
fn vertical_shell_modes_filter_slope_projections_on_either_face() {
    let mut profile = Profile::from_json(include_str!("../examples/vertical_shells.json")).unwrap();
    for (mode, expected) in [
        ("ensure_all", [true, true, true, true, true]),
        ("ensure_moderate", [false, true, true, true, true]),
        ("ensure_critical_only", [false, false, false, true, true]),
        ("none", [false, false, false, false, true]),
    ] {
        profile.put("ensure_vertical_shell_thickness", mode);
        for bottom in [false, true] {
            for (shift, solid) in [0.1, 0.2, 0.4, 0.5, 0.6].into_iter().zip(expected) {
                let mesh = shell_ramp(shift, bottom);
                let job = slice(&mesh, &profile);
                let paths = &job.layers()[8].moves;
                assert_eq!(
                    paths.iter().any(|m| m.role == Role::Solid),
                    solid,
                    "{mode} {bottom} {shift}"
                );
                assert!(paths.iter().any(|m| m.role == Role::Sparse));
            }
        }
    }
}

#[test]
fn legacy_shell_modes_and_minimum_height_match_the_equivalent_layer_count() {
    let mut p = Profile::from_json(include_str!("../examples/vertical_shells.json")).unwrap();
    let mesh = shell_ramp(0.3, false);
    for (legacy, mode) in [("0", "ensure_moderate"), ("1", "ensure_all")] {
        p.put("ensure_vertical_shell_thickness", mode);
        p.put("top_shell_layers", "4");
        p.put("top_shell_thickness", "0");
        let reference = slice(&mesh, &p);
        p.put("ensure_vertical_shell_thickness", legacy);
        assert_eq!(
            reference.simulation_gcode(),
            slice(&mesh, &p).simulation_gcode()
        );
        p.put("top_shell_layers", "2");
        p.put("top_shell_thickness", "0.8");
        let path = |job: &Job| {
            job.layers()[8]
                .moves
                .iter()
                .map(|m| (m.role, m.to, m.width))
                .collect::<Vec<_>>()
        };
        assert_eq!(path(&slice(&mesh, &p)), path(&reference));
    }
}

#[test]
fn narrow_shell_beside_a_bridge_uses_one_contained_bead_or_no_subfeature_strokes() {
    let mut profile = Profile::from_json(include_str!("../examples/vertical_shells.json")).unwrap();
    profile.put("ensure_vertical_shell_thickness", "none");
    for (shift, x) in [(0.8, None), (0.9, Some(11.2375)), (1., Some(11.3375))] {
        let job = slice(&shell_ramp(shift, false), &profile);
        let moves = &job.layers()[16].moves;
        let tracks: Vec<_> = moves.iter().filter(|m| m.role == Role::Solid).collect();
        assert_eq!(tracks.len(), usize::from(x.is_some()), "{shift}");
        if let Some(center) = x {
            let path = tracks[0];
            assert!((path.from[1] - path.to[1]).abs() > 8.);
            assert!((path.width - 0.383).abs() < 0.001);
            for p in [path.from, path.to] {
                assert!((p[0] - 10. - center).abs() < 0.001);
                assert!((10.757..19.243).contains(&p[1]));
            }
        }
        assert!(moves.iter().any(|m| m.role == Role::InternalBridge));
        assert!(moves.iter().any(|m| m.role == Role::Top));
    }
}

#[test]
fn narrow_underside_runs_parallel_to_the_floating_edge_and_ends_in_top_skin() {
    let p = Profile::from_json(include_str!("../examples/vertical_shells.json")).unwrap();
    let mesh = shell_ramp(0.9, true);
    let job = slice(&mesh, &p);
    let layer = &job.layers()[8];
    let long = layer
        .moves
        .iter()
        .filter(|m| m.role == Role::Bridge && (m.from[1] - m.to[1]).abs() > 8.)
        .count();
    assert_eq!(long, 3);
    let last = &job.layers()[19].moves;
    assert!(!last.iter().any(|m| m.role == Role::Bridge));
    assert!(last.iter().any(|m| m.role == Role::Top));
}

#[test]
fn an_enclosed_square_recess_keeps_solid_backing_in_each_corner() {
    // Close the inner walls at 1.2 mm and keep the outer roof at 2 mm.
    let mut faces = Vec::new();
    let mut quad = |[a, b, c, d]: [[f64; 3]; 4]| faces.extend([[a, b, c], [a, c, d]]);
    let square = |a: f64, z| {
        [
            [a, a, z],
            [8. - a, a, z],
            [8. - a, 8. - a, z],
            [a, 8. - a, z],
        ]
    };
    let (b, t) = (square(0., 0.), square(0., 2.));
    let (ib, it) = (square(2., 0.), square(2., 1.2));
    for i in 0..4 {
        let j = (i + 1) % 4;
        quad([b[i], b[j], t[j], t[i]]);
        quad([ib[j], ib[i], it[i], it[j]]);
        quad([b[j], b[i], ib[i], ib[j]]);
    }
    quad(t);
    quad([it[3], it[2], it[1], it[0]]);
    let mesh = support::from_faces(faces);
    let mut p = Profile::from_json(include_str!("../examples/vertical_shells.json")).unwrap();
    for mode in [
        "none",
        "ensure_critical_only",
        "ensure_moderate",
        "ensure_all",
    ] {
        p.put("ensure_vertical_shell_thickness", mode);
        let job = slice(&mesh, &p);
        let mut corners = [false; 4];
        let moves = &job.layers()[6].moves;
        assert!(moves.iter().any(|m| m.role == Role::Bridge));
        for m in moves.iter().filter(|m| m.role == Role::Solid) {
            for [x, y] in [m.from, m.to] {
                assert!((x - 14.).abs() > 2.5 && (y - 14.).abs() > 2.5);
                corners[usize::from(x > 14.) + 2 * usize::from(y > 14.)] = true;
            }
        }
        assert!(corners.into_iter().all(|filled| filled), "{mode}");
    }
}

#[test]
fn isolated_rows_stop_at_the_bore_but_shallow_cuts_stay_continuous() {
    use geo::{Intersects, Line, Rect};
    let frame = stock(2., true);
    let bore = Rect::new((12., 12.), (16., 16.));
    for (density, full_rows) in [("10%", 0), ("15%", 2), ("30%", 2)] {
        for limit in ["0", "20"] {
            let mut profile =
                Profile::from_json(include_str!("../examples/frame_wipe.json")).unwrap();
            profile.put("sparse_infill_pattern", "rectilinear");
            profile.put("sparse_infill_density", density);
            profile.put("infill_anchor_max", limit);
            let job = slice(&frame, &profile);
            for layer in &job.layers()[1..9] {
                let paths: Vec<_> = layer
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::Sparse)
                    .collect();
                for m in &paths {
                    assert!(!bore.intersects(&Line::new(m.from, m.to)));
                }
                let span = |i: usize| {
                    let m = paths[i];
                    (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1])
                };
                assert_eq!(
                    (0..paths.len()).filter(|&i| span(i) > 7.).count(),
                    full_rows
                );
                if density == "10%" {
                    assert_eq!(paths.len(), 2);
                    assert!((span(0) - 1.314).abs() < 0.001 && (span(1) - 1.314).abs() < 0.001);
                }
            }
        }
    }
}

#[test]
fn rectilinear_returns_turn_along_the_fitted_arachne_bore() {
    let mut profile = Profile::from_json(include_str!("../examples/frame_wipe.json")).unwrap();
    profile.put("sparse_infill_pattern", "rectilinear");
    profile.put("sparse_infill_density", "25%");
    let job = slice(&stock(2., true), &profile);
    for (i, layer) in job.layers().iter().enumerate().take(9).skip(1) {
        // The hole is clipped before wall simplification. The original
        // four identical 45-degree facets lost the transition samples.
        let turns: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| m.role == Role::Sparse)
            .map(|m| m.to.map(|v| v - 14.))
            .filter(|p| p.iter().all(|v| (2.35..2.4).contains(&v.abs())))
            .collect();
        assert_eq!(turns.len(), 2);
        let other = if i % 2 == 1 {
            [-2.378, -2.370]
        } else {
            [2.373, 2.373]
        };
        for [x, y] in [[-2.370, 2.378], other] {
            assert!(
                turns.iter().any(|p| (p[0] - x).hypot(p[1] - y) < 0.001),
                "{i} {turns:?}"
            );
        }
    }
}

#[test]
fn symmetric_sparse_returns_distribute_diagonals_between_the_two_sides() {
    let mut profile = Profile::from_json(include_str!("../examples/frame_wipe.json")).unwrap();
    profile.put("sparse_infill_pattern", "triangles");
    let job = slice(&stock(2., true), &profile);
    for i in 1..9 {
        let spans = plane_moves(&job, i, Role::Sparse);
        let paths: Vec<_> = spans.chunk_by(|a, b| a.1 == b.0).collect();
        assert_eq!(paths.len(), 2);
        for path in paths {
            let distance: f64 = path
                .iter()
                .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]))
                .sum();
            assert!(
                (distance - 0.5 * sparse_length(&job, i)).abs() < 1e-5,
                "{distance}"
            );
            // Opposing anchors both leave their vertical edge towards -Y.
            let (a, b) = *path.last().unwrap();
            assert!((a[1] - b[1] - 1.4283).abs() < 0.001);
        }
    }
}

fn stepped_bore(bore: f64, offset: f64) -> Mesh {
    let square = |r: f64, z: f64, dx: f64| {
        [[-r, -r], [r, -r], [r, r], [-r, r]].map(|[x, y]| [8. + x + dx, 8. + y, z])
    };
    let rings = [
        square(8., 0., 0.),
        square(8., 2., 0.),
        square(bore, 2., offset),
        square(bore, 1.2, offset),
        square(4., 1.2, 0.),
        square(4., 0., 0.),
    ];
    let mut faces = Vec::new();
    for i in 0..rings.len() {
        let (a, b) = (rings[i], rings[(i + 1) % rings.len()]);
        for k in 0..4 {
            let j = (k + 1) % 4;
            faces.extend([[a[k], a[j], b[j]], [a[k], b[j], b[k]]]);
        }
    }
    support::from_faces(faces)
}

#[test]
fn counterbore_replaces_floating_walls_for_one_layer_only() {
    let mesh = stepped_bore(1.5, 0.);
    for generator in ["classic", "arachne"] {
        for mode in ["partiallybridge", "sacrificiallayer"] {
            let mut profile =
                Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
            profile.put("wall_generator", generator);
            profile.put("counterbore_hole_bridging", mode);
            let job = slice(&mesh, &profile);
            assert_eq!(job.layers().len(), 10);
            for (i, l) in job.layers().iter().enumerate() {
                let radius = |p: [f64; 2]| (p[0] - 18.).abs().max((p[1] - 18.).abs());
                let nearest = l
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::OuterWall)
                    .map(|m| radius(m.to))
                    .fold(f64::INFINITY, f64::min);
                assert!(
                    (nearest - if i <= 6 { 4. } else { 1.5 }).abs() < 0.65,
                    "layer {i} {nearest}"
                );
                let rows: Vec<_> = l
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::Bridge && (m.from[1] - m.to[1]).abs() > 2.)
                    .collect();
                if i != 6 {
                    assert!(rows.is_empty());
                    continue;
                }
                assert!(!l.moves.iter().any(|m| m.role == Role::Overhang));
                assert!(rows.iter().all(|m| (m.from[0] - m.to[0]).abs() < 1e-5
                    && radius(m.from) > 4.
                    && radius(m.to) > 4.));
                assert_eq!(
                    rows.iter().any(|m| (m.from[0] - 18.).abs() < 1.5),
                    mode == "sacrificiallayer"
                );
                assert_eq!(rows.len(), if mode == "sacrificiallayer" { 24 } else { 15 });
            }
        }
    }
}

#[test]
fn counterbore_leaves_supported_bores_and_small_steps_alone() {
    for mesh in [stock(2., true), stepped_bore(3.8, 0.)] {
        let mut p = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
        p.put("counterbore_hole_bridging", "none");
        let before = slice(&mesh, &p).simulation_gcode();
        for mode in ["partiallybridge", "sacrificiallayer"] {
            p.put("counterbore_hole_bridging", mode);
            assert!(slice(&mesh, &p).simulation_gcode() == before);
        }
    }
}

#[test]
fn partial_counterbore_keeps_offset_through_hole_open() {
    use geo::{Intersects, Line, Rect};
    let hole = Rect::new((17.0, 16.5), (20., 19.5));
    let mesh = stepped_bore(1.5, 0.5);
    let mut profile = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    for angle in ["0", "30", "45", "90", "135", "180"] {
        profile.put("bridge_angle", angle);
        let job = slice(&mesh, &profile);
        for m in job
            .layers()
            .iter()
            .skip(6)
            .flat_map(|l| &l.moves)
            .filter(|m| m.extrude)
        {
            assert!(!hole.intersects(&Line::new(m.from, m.to)), "{angle}° {m:?}");
        }
        let roof = &job.layers()[6].moves;
        assert!(roof.iter().any(|m| m.role == Role::Bridge));
        assert!(!roof.iter().any(|m| m.role == Role::Overhang));
    }
}

#[test]
fn low_density_counterbore_still_prints_both_strips() {
    let mut p = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    p.put("bridge_density", "10%");
    let job = slice(&stepped_bore(2., 0.), &p);
    for sign in [-1., 1.] {
        assert!(job.layers()[6].moves.iter().any(|m| m.role == Role::Bridge
            && sign * (m.from[0] - 18.) > 2.
            && (m.from[1] - m.to[1]).abs() > 8.));
    }
}

#[test]
fn adjacent_counterbores_each_get_their_own_sacrificial_layer() {
    let original = stepped_bore(1.5, 0.);
    let faces = [0., 20.]
        .into_iter()
        .flat_map(|dx| {
            original
                .triangles()
                .iter()
                .map(move |t| t.map(|[x, y, z]| [x + dx, y, z]))
        })
        .collect();
    let mut p = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    p.put("counterbore_hole_bridging", "sacrificiallayer");
    let job = slice(&support::from_faces(faces), &p);
    for x in [18., 38.] {
        assert!(job.layers()[6].moves.iter().any(|m| m.role == Role::Bridge
            && (m.from[0] - x).abs() < 0.3
            && (m.from[1] - m.to[1]).abs() > 8.));
    }
    for m in job.layers()[6].moves.iter().filter(|m| m.extrude) {
        assert!((m.from[0].max(m.to[0]) < 26.) || (m.from[0].min(m.to[0]) > 30.));
    }
}

fn transformed_counterbore(aspect: f64, angle: f64) -> Mesh {
    let (sin, cos) = angle.to_radians().sin_cos();
    let mesh = stepped_bore(1.5, 0.);
    support::from_faces(
        mesh.triangles()
            .iter()
            .map(|t| {
                t.map(|[x, y, z]| {
                    let (x, y) = (x - 8., (y - 8.) * aspect);
                    [14. + cos * x - sin * y, 14. + sin * x + cos * y, z]
                })
            })
            .collect(),
    )
}

#[test]
fn counterbore_direction_follows_the_rotated_pocket() {
    let mut profile = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    profile.put("bridge_angle", "0");
    for (aspect, angle) in [(0.75, 30.), (1.2, 65.)] {
        let mesh = transformed_counterbore(aspect, angle);
        for (mode, expected) in [
            (
                "sacrificiallayer",
                if aspect < 1. { angle + 90. } else { angle },
            ),
            ("partiallybridge", angle),
        ] {
            profile.put("counterbore_hole_bridging", mode);
            let job = slice(&mesh, &profile);
            let (sin, cos) = expected.to_radians().sin_cos();
            let rows = job.layers()[6]
                .moves
                .iter()
                .filter(|m| {
                    m.role == Role::Bridge && (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) > 2.
                })
                .collect::<Vec<_>>();
            assert!(rows.len() > 8);
            for row in rows {
                let error = (row.from[0] - row.to[0]) * sin - (row.from[1] - row.to[1]) * cos;
                assert!(error.abs() < 0.001, "{mode} {aspect} {angle} {error}");
            }
        }
    }
}

#[test]
fn counterbore_relative_angle_rotates_rows_inside_the_automatic_strips() {
    use geo::{Intersects, Line, Rect};
    let mesh = stepped_bore(1.5, 0.);
    let mut p = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    p.put("bridge_angle", "0");
    let automatic = slice(&mesh, &p);
    p.put("relative_bridge_angle", "1");
    let hole = Rect::new((16.501, 16.501), (19.499, 19.499));
    for angle in [30_f64, 45., 90.] {
        p.put("bridge_angle", &angle.to_string());
        let job = slice(&mesh, &p);
        let wall = |job: &Job| {
            job.layers()[6]
                .moves
                .iter()
                .filter(|m| matches!(m.role, Role::OuterWall | Role::InnerWall))
                .map(|m| (m.from, m.to))
                .collect::<Vec<_>>()
        };
        assert_eq!(wall(&job), wall(&automatic));
        let (sin, cos) = angle.to_radians().sin_cos();
        let mut rows = 0;
        for m in job.layers()[6]
            .moves
            .iter()
            .filter(|m| m.role == Role::Bridge)
        {
            assert!(!hole.intersects(&Line::new(m.from, m.to)));
            let (x, y) = (m.from[0] - m.to[0], m.from[1] - m.to[1]);
            if x.hypot(y) > 1.5 {
                assert!((x * sin - y * cos).abs() < 0.001);
                assert!((m.from[1] - 18.) * (m.to[1] - 18.) > 0.);
                rows += 1;
            }
        }
        assert!(rows > 20);
    }
}

fn oval_counterbore(angle: f64, aspect: f64) -> Mesh {
    let (sin, cos) = angle.to_radians().sin_cos();
    let section = |r: f64, z: f64| -> [[f64; 3]; 48] {
        std::array::from_fn(|i| {
            let (y, x) = (std::f64::consts::TAU * i as f64 / 48.).sin_cos();
            [
                20. + r * (cos * x - sin * y * aspect),
                20. + r * (sin * x + cos * y * aspect),
                z,
            ]
        })
    };
    let rings = [
        section(8., 0.),
        section(8., 2.),
        section(1.5, 2.),
        section(1.5, 1.2),
        section(4., 1.2),
        section(4., 0.),
    ];
    let mut faces = Vec::new();
    for i in 0..rings.len() {
        let (a, b) = (&rings[i], &rings[(i + 1) % rings.len()]);
        for j in 0..a.len() {
            let k = (j + 1) % a.len();
            faces.extend([[a[j], a[k], b[k]], [a[j], b[k], b[j]]]);
        }
    }
    support::from_faces(faces)
}

fn bridge_angles(job: &Job) -> Vec<f64> {
    let mut rows: Vec<_> = job.layers()[6]
        .moves
        .iter()
        .filter(|m| m.role == Role::Bridge)
        .filter_map(|m| {
            let (x, y) = (m.to[0] - m.from[0], m.to[1] - m.from[1]);
            (x.hypot(y) > 1.5).then(|| y.atan2(x).to_degrees().rem_euclid(180.))
        })
        .collect();
    rows.sort_by(f64::total_cmp);
    rows
}

#[test]
fn oval_counterbore_aligns_each_bridge_to_its_own_free_edge() {
    let mut profile = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    profile.put("bridge_angle", "0");
    let mesh = oval_counterbore(30., 0.75);
    for generator in ["arachne", "classic"] {
        profile.put("wall_generator", generator);
        let job = slice(&mesh, &profile);
        let rows = bridge_angles(&job);
        assert_eq!(rows.len(), 10, "{generator}: {rows:?}");
        for (i, angle) in rows.iter().enumerate() {
            let expected = if i < 5 { 14.3 } else { 15. };
            assert!((angle - expected).abs() < 0.03, "{generator}: {rows:?}");
        }
    }
}

#[test]
fn round_counterbore_preserves_the_reference_direction_after_translation() {
    let mut profile = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    profile.put("bridge_angle", "0");
    let mesh = oval_counterbore(0., 1.);
    for shift in [[0., 0.], [1.25, 2.5]] {
        let faces = mesh
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x + shift[0], y + shift[1], z]))
            .collect();
        let job = slice(&support::from_faces(faces), &profile);
        let angles = bridge_angles(&job);
        assert_eq!(angles.len(), 15);
        assert!(
            (angles[0] - 63.06).abs() < 0.03 && (angles[14] - 63.75).abs() < 0.03,
            "{angles:?}"
        );
    }
}

#[test]
fn clipped_oval_walls_do_not_double_back_at_the_shoulder() {
    let mut profile = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    profile.put("bridge_angle", "0");
    let mesh = oval_counterbore(30., 0.75);
    let job = slice(&mesh, &profile);
    let mut turns = 0;
    for pair in job.layers()[6].moves.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if a.role != b.role || !matches!(a.role, Role::InnerWall | Role::OuterWall) {
            continue;
        }
        let (u, v) = (a.to[0] - a.from[0], a.to[1] - a.from[1]);
        let (x, y) = (b.to[0] - b.from[0], b.to[1] - b.from[1]);
        if u.hypot(v).min(x.hypot(y)) > 0.02 {
            let cosine = (u * x + v * y) / (u.hypot(v) * x.hypot(y));
            assert!(
                cosine > -0.75,
                "{:?} at {:?}, cosine {cosine}",
                a.role,
                a.to
            );
            turns += 1;
        }
    }
    assert!(turns > 100);
}

#[test]
fn collision_volume_under_a_bridge_removes_only_lower_support_material() {
    use geo::{Distance, Euclidean, Line, Rect};
    let patch = Rect::new((19., 12.), (21., 16.)).to_polygon();
    for style in ["snug", "grid", "tree_slim", "organic"] {
        let mut p = Profile::default();
        p.put(
            "support_type",
            if matches!(style, "snug" | "grid") {
                "normal(auto)"
            } else {
                "tree(auto)"
            },
        );
        p.put("support_style", style);
        p.put("enable_support", "1");
        p.put("bed_exclude_volumes", "..0.65;19x12,21x12,21x16,19x16");
        let job = slice(&arch(), &p);
        assert!(job.distance(Role::Support) > 0.);
        for layer in job.layers().iter().filter(|l| l.z - l.thickness <= 0.65) {
            for m in layer.moves.iter().filter(|m| m.extrude) {
                assert!(
                    Euclidean.distance(&Line::new(m.from, m.to), &patch) >= m.width / 2. - 0.00001
                );
            }
        }
    }
}

#[test]
fn overhang_seam_uses_the_pillar_even_when_wall_classification_is_off() {
    let mesh = cantilever();
    let mut profile = Profile::from_json(include_str!("../examples/seams.json")).unwrap();
    for generator in ["classic", "arachne"] {
        profile.put("wall_generator", generator);
        for position in ["aligned", "aligned_back", "back", "nearest"] {
            profile.put("seam_position", position);
            let job = slice(&mesh, &profile);
            let moves = &job.layers()[10].moves;
            let wall = moves.iter().find(|m| m.seam).unwrap();
            assert!(wall.from[0] < 14., "{generator} {position} {:?}", wall.from);
            assert!(!moves.iter().any(|m| m.role == Role::Overhang));
        }
    }
}

#[test]
fn bridge_and_narrow_pillar_use_the_shorter_connected_route() {
    let mut profile = Profile::from_json(include_str!("../examples/roles.json")).unwrap();
    profile.put("sparse_infill_density", "100%");
    profile.put("resolution", "0.001");
    for generator in ["classic", "arachne"] {
        profile.put("wall_generator", generator);
        for gap in ["0%", "10%"] {
            profile.put("seam_gap", gap);
            for detect in ["1", "0"] {
                profile.put("detect_overhang_wall", detect);
                let job = slice(&cantilever(), &profile);
                let steps = &job.layers()[10].moves;
                let start = steps.iter().position(|m| m.role == Role::Solid).unwrap();
                let bridge = steps.iter().position(|m| m.role == Role::Bridge).unwrap();
                assert!(start < bridge, "{generator} {gap} {detect}");
                let next = job.layers()[11].moves.iter().find(|m| m.seam).unwrap();
                assert!(next.from[0] > 25., "roof seam moved with the cantilever");
                assert!(steps[bridge..].iter().all(|m| m.role == Role::Bridge));
                let rings: Vec<_> = steps[start - 1..bridge]
                    .windows(2)
                    .filter(|p| !p[0].extrude)
                    .map(|p| &p[1])
                    .collect();
                assert_eq!(rings.len(), 4);
                assert!(rings.windows(2).all(|p| p[0].from[0] < p[1].from[0]));
                assert!((rings[0].from[1] - 17.443).abs() < 0.001);
                assert!(rings[3].width < rings[0].width);
                assert!(steps.windows(2).all(|p| p[0].to == p[1].from));
                let distance: f64 = steps[start - 1..bridge]
                    .iter()
                    .filter(|m| !m.extrude)
                    .map(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]))
                    .sum();
                assert!(distance < 4.2, "{distance}");
                assert!(
                    job.simulation_gcode()
                        .contains("; ROLE 11 2.2 SolidInfill BridgeInfill")
                );
            }
        }
    }
}

#[test]
fn continuous_solid_raster_can_precede_a_bridge_without_reversing_rows() {
    let mut profile = Profile::from_json(include_str!("../examples/roles.json")).unwrap();
    profile.put("sparse_infill_density", "100%");
    profile.put("seam_gap", "0%");
    profile.put("detect_overhang_wall", "0");
    for sign in [1., -1.] {
        let mesh = support::from_faces(
            cantilever()
                .triangles()
                .iter()
                .map(|t| t.map(|[x, y, z]| [sign * (8. - y), 16. + sign * x, z]))
                .collect(),
        );
        for generator in ["classic", "arachne"] {
            profile.put("wall_generator", generator);
            let job = slice(&mesh, &profile);
            let pillar = &job.layers()[9].moves;
            let center = pillar.iter().position(|m| m.role == Role::Solid).unwrap();
            let transfers: Vec<_> = pillar[center..].iter().filter(|m| !m.extrude).collect();
            assert_eq!(transfers.len(), 4);
            assert!(
                transfers
                    .iter()
                    .all(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) < 0.4)
            );
            let steps = &job.layers()[10].moves;
            let fills: Vec<_> = steps
                .iter()
                .filter(|m| matches!(m.role, Role::Solid | Role::Bridge))
                .collect();
            assert_eq!(fills.first().unwrap().role, Role::Solid);
            assert_eq!(fills.last().unwrap().role, Role::Bridge);
            assert!(fills[0].to[0] < fills[0].from[0] - 7.);
            assert!(steps.windows(2).all(|p| p[0].to == p[1].from));
            assert!(steps.iter().filter(|m| !m.extrude).all(|m| m.from != m.to));
        }
    }
}

#[test]
fn bridge_route_prices_the_nearest_seam_from_each_exit() {
    let mesh = support::from_faces(
        cantilever()
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [16. - x, 8. - y, z]))
            .collect(),
    );
    let mut profile = Profile::from_json(include_str!("../examples/roles.json")).unwrap();
    profile.put("sparse_infill_density", "100%");
    profile.put("resolution", "0.001");
    profile.put("seam_gap", "0%");
    profile.put("seam_position", "nearest");
    for generator in ["classic", "arachne"] {
        profile.put("wall_generator", generator);
        for detect in ["1", "0"] {
            profile.put("detect_overhang_wall", detect);
            let job = slice(&mesh, &profile);
            let paths = &job.layers()[10].moves;
            let solid = paths.iter().position(|m| m.role == Role::Solid).unwrap();
            let bridge = paths.iter().position(|m| m.role == Role::Bridge).unwrap();
            assert!(bridge < solid, "{generator} {detect}");
            let entry = paths[solid - 1].from;
            let exit = paths.last().unwrap().to;
            let runs = &paths[solid - 1..];
            let length = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
            assert_eq!(runs.iter().filter(|m| !m.extrude).count(), 4);
            let travel: f64 = runs
                .iter()
                .filter(|m| !m.extrude)
                .map(|m| length(m.from, m.to))
                .sum();
            assert!((travel - length(entry, exit)).abs() < 1e-6);
            assert!(paths.windows(2).all(|p| p[0].to == p[1].from));
            let next = &job.layers()[11].moves;
            assert_eq!(next[0].from, exit);
            assert!(length(next.iter().find(|m| m.seam).unwrap().from, exit) < 2.3);
        }
    }
}

#[test]
fn mirrored_pillar_finishes_on_the_rings_before_returning_to_the_fixed_seam() {
    let mesh = support::from_faces(
        cantilever()
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [16. - x, 8. - y, z]))
            .collect(),
    );
    let mut profile = Profile::from_json(include_str!("../examples/roles.json")).unwrap();
    profile.put("sparse_infill_density", "100%");
    profile.put("resolution", "0.001");
    profile.put("seam_gap", "0%");
    profile.put("seam_position", "aligned");
    for generator in ["classic", "arachne"] {
        profile.put("wall_generator", generator);
        for detect in ["1", "0"] {
            profile.put("detect_overhang_wall", detect);
            let job = slice(&mesh, &profile);
            let steps = &job.layers()[10].moves;
            let solid = steps.iter().position(|m| m.role == Role::Solid).unwrap();
            let bridge = steps.iter().position(|m| m.role == Role::Bridge).unwrap();
            assert!(bridge < solid, "{generator} {detect}");
            assert!(
                steps[solid..]
                    .iter()
                    .filter(|m| m.extrude)
                    .all(|m| m.role == Role::Solid)
            );
            assert!(steps.windows(2).all(|p| p[0].to == p[1].from));
            let next = &job.layers()[11].moves;
            assert_eq!(steps.last().unwrap().to, next[0].from);
            let seam = next.iter().find(|m| m.seam).unwrap().from;
            let travel = |p: [f64; 2]| (p[0] - seam[0]).hypot(p[1] - seam[1]);
            assert!(travel(next[0].from) < travel(steps[solid - 1].from));
        }
    }
}

#[test]
fn reinforcement_with_zero_overlap_cannot_leave_a_second_bead_at_the_tip() {
    let mesh = cantilever();
    let mut profile = Profile::default();
    profile.put("wall_loops", "1");
    profile.put("extra_perimeters_on_overhangs", "1");
    profile.put("infill_wall_overlap", "0%");
    for generator in ["classic", "arachne"] {
        profile.put("wall_generator", generator);
        let job = slice(&mesh, &profile);
        assert!(job.distance(Role::Overhang) > 270.);
        assert_eq!(job.distance(Role::Bridge), 0.);
    }
}

fn base_pattern(mesh: &Mesh, style: &str, pattern: &str) -> Job {
    let mut profile = Profile::from_json(r#"{"enable_support":1,"support_style":"snug"}"#).unwrap();
    if style.starts_with("tree") || style == "organic" {
        profile.put("support_type", "tree(auto)");
    }
    profile.put("support_style", style);
    profile.put("support_base_pattern", pattern);
    slice(mesh, &profile)
}

#[test]
fn support_base_fallbacks_match_their_effective_paths() {
    let mesh = arch();
    for style in ["snug", "organic"] {
        let plain = base_pattern(&mesh, style, "rectilinear");
        let lightning = base_pattern(&mesh, style, "lightning");
        assert_eq!(lightning.simulation_gcode(), plain.simulation_gcode());
        assert!(lightning.warning().unwrap().contains("Lightning"));
        let hollow = base_pattern(&mesh, style, "hollow");
        assert_eq!(
            hollow.simulation_gcode(),
            base_pattern(&mesh, style, "none").simulation_gcode()
        );
        if style == "organic" {
            assert_eq!(
                hollow.simulation_gcode(),
                base_pattern(&mesh, style, "default").simulation_gcode()
            );
            assert_ne!(
                hollow.distance(Role::Support),
                plain.distance(Role::Support)
            );
        } else {
            assert_eq!(hollow.simulation_gcode(), plain.simulation_gcode());
            assert!(hollow.warning().unwrap().contains("Hollow"));
        }
    }
}

#[test]
fn support_base_honeycomb_keeps_hexagons_aligned_and_contacts_separate() {
    let mesh = arch();
    let job = base_pattern(&mesh, "snug", "honeycomb");
    let plain = base_pattern(&mesh, "snug", "default");
    let rows = |job: &Job, i: usize| {
        job.layers()[i]
            .moves
            .iter()
            .filter(|m| m.role == Role::Support)
            .map(|m| (m.from, m.to))
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(&job, 0), rows(&plain, 0));
    assert_eq!(
        job.distance(Role::SupportInterface),
        plain.distance(Role::SupportInterface)
    );
    let hex = rows(&job, 1);
    assert_eq!(hex, rows(&job, 2));
    assert!(
        hex.iter()
            .any(|(a, b)| ((a[1] - b[1]).abs() - 2.5).abs() < 0.001
                && ((a[0] - b[0]).abs() - 2.5 / 3f64.sqrt()).abs() < 0.001)
    );
    let length = hex
        .iter()
        .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]))
        .sum::<f64>();
    assert!((length - 64.58).abs() < 1.0, "{length}");
    assert!(
        hex.iter()
            .flat_map(|(a, b)| [a, b])
            .all(|p| p[0] >= 14.52 && p[0] <= 25.48 && p[1] >= 10.17 && p[1] <= 17.83)
    );
}

#[test]
fn support_base_lightning_branches_do_not_replace_hybrid_shells() {
    let mesh = shelf();
    let hollow = base_pattern(&mesh, "tree_hybrid", "hollow");
    let lightning = base_pattern(&mesh, "tree_hybrid", "lightning");
    let hex = base_pattern(&mesh, "tree_hybrid", "honeycomb");
    assert!(lightning.distance(Role::Support) > hollow.distance(Role::Support) + 1.);
    assert_ne!(
        hex.distance(Role::Support),
        lightning.distance(Role::Support)
    );
    assert_eq!(
        lightning.distance(Role::SupportInterface),
        hollow.distance(Role::SupportInterface)
    );
    assert_eq!(
        lightning.simulation_gcode(),
        base_pattern(&mesh, "tree_hybrid", "lightning").simulation_gcode()
    );
}

#[test]
fn support_base_is_independent_of_model_infill_settings() {
    let mesh = shelf();
    for pattern in ["honeycomb", "lightning"] {
        let mut p = Profile::from_json(
            r#"{"enable_support":1,"support_type":"hybrid(auto)","support_style":"tree_hybrid"}"#,
        )
        .unwrap();
        p.put("support_base_pattern", pattern);
        let moves = |profile: &Profile| {
            slice(&mesh, profile)
                .layers()
                .iter()
                .map(|l| {
                    l.moves
                        .iter()
                        .filter(|m| m.role == Role::Support)
                        .map(|m| (m.from, m.to))
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        let expected = moves(&p);
        assert!(expected[1].len() > 10);
        p.put("support_type", "tree(auto)");
        p.put("fill_multiline", "2");
        p.put("lightning_overhang_angle", "35");
        p.put("lightning_prune_angle", "20");
        p.put("lightning_straightening_angle", "30");
        p.put("tree_support_with_infill", "1");
        assert_eq!(moves(&p), expected);
        p.put("support_base_pattern_spacing", "1");
        assert_ne!(moves(&p), expected);
    }
}

#[test]
fn support_base_honeycomb_varies_with_rotation_and_fills_sparse_raft() {
    let mut p =
        Profile::from_json(r#"{"raft_layers":4,"support_base_pattern":"honeycomb"}"#).unwrap();
    let mesh = stock(2., false);
    let paths = |profile: &Profile| {
        slice(&mesh, profile).layers()[1]
            .moves
            .iter()
            .filter(|m| m.role == Role::Support)
            .map(|m| (m.from, m.to))
            .collect::<Vec<_>>()
    };
    let hex = paths(&p);
    assert!(
        hex.iter()
            .any(|(a, b)| (a[0] - b[0]).abs() > 0.5 && (a[1] - b[1]).abs() > 0.5)
    );
    p.put("support_angle", "30");
    assert_ne!(paths(&p), hex);
}

#[test]
fn support_base_hybrid_columns_allow_clearance_and_reinforce_first_contact() {
    let job = base_pattern(&shelf(), "tree_hybrid", "honeycomb");
    let span = |i: usize, role| {
        job.layers()[i]
            .moves
            .iter()
            .filter(|m| m.role == role)
            .flat_map(|m| [m.to[0], m.from[0]])
            .fold(0., f64::max)
    };
    assert!((span(1, Role::Support) - 26.171).abs() < 0.01);
    assert!((span(6, Role::SupportInterface) - 26.171).abs() < 0.01);
    let lengths: Vec<f64> = job.layers()[5..8]
        .iter()
        .map(|l| {
            l.moves
                .iter()
                .filter(|m| m.role == Role::SupportInterface)
                .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
                .sum()
        })
        .collect();
    assert!(
        lengths[0] > lengths[1] && lengths[1] == lengths[2],
        "{lengths:?}"
    );
}

#[test]
fn automatic_support_only_receives_spill_when_not_pinned_or_protected() {
    use serde_json::json;
    let job = slice(
        &arch(),
        &Profile::from_json(r#"{"enable_support":1,"support_style":"snug","wall_loops":2}"#)
            .unwrap(),
    );
    let mut cfg = json!({"filament_map":[1,1],"outer_wall_filament_id":2,"enable_prime_tower":1,
        "single_extruder_multi_material":1,"support_interface_filament":2,"support_interface_not_for_body":0,
        "flush_into_support":1,"wipe_tower_type":"type1"});
    let credit = |cfg: &serde_json::Value| {
        job.material_plan(cfg).unwrap()["credited_mm3"]
            .as_f64()
            .unwrap()
    };
    assert!(credit(&cfg) > 0.);
    cfg["support_interface_not_for_body"] = json!(true);
    assert_eq!(credit(&cfg), 0.);
    cfg["support_interface_not_for_body"] = json!(false);
    cfg["support_filament"] = json!(1);
    assert_eq!(credit(&cfg), 0.);
    cfg["support_filament"] = json!(0);
    cfg["flush_into_support"] = json!(false);
    assert_eq!(credit(&cfg), 0.);
}

#[test]
fn manual_contacts_require_paint_or_enforced_layers_and_preserve_unpainted_bridges() {
    use orca_rust_core::mesh::{PaintTarget::Support, SeamPaint};
    for (mode, style) in [
        ("normal", "snug"),
        ("normal", "grid"),
        ("tree", "organic"),
        ("tree", "tree_slim"),
    ] {
        let mut mesh = arch();
        let mut p = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
        p.put("support_type", &format!("{mode}(manual)"));
        p.put("support_style", style);
        let empty = slice(&mesh, &p);
        assert_eq!(empty.distance(Role::Support), 0.);
        assert_eq!(empty.distance(Role::SupportInterface), 0.);
        assert!(empty.distance(Role::Bridge) > 0.);
        mesh.paint_facet(Support, 12, SeamPaint::Enforced).unwrap(); // top face
        assert_eq!(slice(&mesh, &p).distance(Role::Support), 0.);
        for face in [4, 5] {
            mesh.paint_facet(Support, face, SeamPaint::Enforced)
                .unwrap();
        }
        let job = slice(&mesh, &p);
        assert!(job.distance(Role::Support) > 0., "{mode} {style}");
        assert!(job.layers().iter().skip(9).all(|l| {
            l.moves
                .iter()
                .all(|m| !matches!(m.role, Role::Support | Role::SupportInterface))
        }));
        p.put("enable_support", "0");
        assert_eq!(slice(&mesh, &p).distance(Role::Support), 0.);
        p.put("enable_support", "1");
        p.put("support_type", &format!("{mode}(auto)"));
        for face in [4, 5] {
            mesh.paint_facet(Support, face, SeamPaint::Blocked).unwrap();
        }
        assert_eq!(slice(&mesh, &p).distance(Role::Support), 0.);
    }
    let p = Profile::from_json(
        r#"{"enable_support":1,"support_type":"normal(manual)","enforce_support_layers":11}"#,
    )
    .unwrap();
    assert!(slice(&arch(), &p).distance(Role::Support) > 0.);
}

#[test]
fn manual_paint_limits_contact_area_even_when_bridge_filter_is_on() {
    use orca_rust_core::mesh::{PaintTarget::Support, Pose, SeamPaint};
    let mut mesh = arch();
    let mut p = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    p.put("support_type", "normal(manual)");
    p.put("bridge_no_support", "1");
    mesh.paint_facet(Support, 4, SeamPaint::Enforced).unwrap();
    let first = slice(&mesh, &p).distance(Role::SupportInterface);
    let rotated = mesh
        .oriented(Pose {
            instance_z: 90.,
            ..Default::default()
        })
        .unwrap()
        .unwrap();
    assert!(slice(&rotated, &p).distance(Role::SupportInterface) > 0.);
    mesh.paint_facet(Support, 5, SeamPaint::Enforced).unwrap();
    let both = slice(&mesh, &p).distance(Role::SupportInterface);
    assert!(first > 0. && both > 1.5 * first, "{first} {both}");
}

#[test]
fn legacy_manual_styles_keep_the_bridge_at_zero_top_gap() {
    use orca_rust_core::mesh::{PaintTarget, SeamPaint};
    let mut mesh = arch();
    mesh.paint_facet(PaintTarget::Support, 4, SeamPaint::Enforced)
        .unwrap();
    for kind in ["normal", "tree"] {
        let mut profile =
            Profile::from_json(r#"{"enable_support":1,"support_top_z_distance":0}"#).unwrap();
        profile.put("support_type", kind);
        let job = slice(&mesh, &profile);
        assert!(job.distance(Role::Bridge) > 0.);
        profile.put("support_type", &format!("{kind}(manual)"));
        assert_eq!(
            job.simulation_gcode(),
            slice(&mesh, &profile).simulation_gcode()
        );
    }
}

fn regional_profile() -> Profile {
    Profile::from_json(r#"{"bottom_shell_layers":0,"top_shell_layers":0,"sparse_infill_density":"25%","seam_gap":"0%"}"#).unwrap()
}

#[test]
fn regional_fill_is_half_open_and_returns_to_the_process_after_overlap() {
    let mut mesh = stock(2., false);
    let mut profile = regional_profile();
    profile.put("nozzle_diameter", "0.5");
    profile.put("sparse_infill_line_width", "0.41");
    profile.put("sparse_infill_pattern", "alignedrectilinear");
    mesh.set_layer_ranges(vec![
        "0.6,1.4,0.2,sparse_infill_density=0%".parse().unwrap(),
        "0.5,0.875,0.2,sparse_infill_line_width=110%,infill_direction=90"
            .parse()
            .unwrap(),
    ])
    .unwrap();
    let job = slice(&mesh, &profile);
    for (i, l) in job.layers().iter().enumerate() {
        let local = (2..4).contains(&i);
        let lines: Vec<_> = l
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Sparse)
            .collect();
        if (4..7).contains(&i) {
            assert!(lines.is_empty(), "{i}");
            continue;
        }
        let width = if local { 0.55 } else { 0.41 };
        assert!(!lines.is_empty(), "{i}");
        assert!(lines.iter().all(|m| (m.width - width).abs() < 1e-6), "{i}");
        assert!(
            lines
                .iter()
                .any(|m| (m.to[usize::from(local)] - m.from[usize::from(local)]).abs() > 5.),
            "{i}"
        );
    }
}

#[test]
fn local_combination_preserves_global_phase_and_rejects_mixed_groups() {
    let mut mesh = stock(2., false);
    mesh.set_layer_ranges(vec!["0.4,1.2,0.2,infill_combination=1".parse().unwrap()])
        .unwrap();
    let job = slice(&mesh, &regional_profile());
    for (i, l) in job.layers().iter().enumerate() {
        let rows: Vec<_> = l
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Sparse)
            .collect();
        assert_eq!(rows.is_empty(), i == 3, "{i}");
        assert!(
            rows.iter()
                .all(|m| (m.extra_height - if i == 4 { 0.2 } else { 0. }).abs() < 1e-6)
        );
    }
}

#[test]
fn all_sparse_patterns_use_the_same_engine_inside_a_full_height_range() {
    for &(key, _) in orca_rust_core::job::Infill::CHOICES {
        let mut mesh = stock(2., false);
        let mut global = regional_profile();
        global.put("sparse_infill_pattern", key);
        let expected = slice(&mesh, &global).simulation_gcode();
        mesh.set_layer_ranges(vec![
            format!("0,2,0.2,sparse_infill_pattern={key}")
                .parse()
                .unwrap(),
        ])
        .unwrap();
        let actual = slice(&mesh, &regional_profile()).simulation_gcode();
        let moves = |code: &str| {
            code.lines()
                .filter(|l| l.starts_with("G1 "))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert!(moves(&actual) == moves(&expected), "{key}");
    }
}

#[test]
fn invalid_local_infill_does_not_replace_the_existing_ranges() {
    let mut mesh = stock(2., false);
    let saved = vec!["0,2,0.2,sparse_infill_density=30%".parse().unwrap()];
    mesh.set_layer_ranges(saved.clone()).unwrap();
    for setting in [
        "sparse_infill_density=101%",
        "sparse_infill_density=20%%",
        "sparse_infill_pattern=invalid",
        "gyroid_optimized=2",
        "infill_anchor=NaN%",
        "infill_direction=181",
        "infill_combination_max_layer_height=-1",
        "fill_multiline=0",
        "sparse_infill_line_width=-1",
        "infill_wall_overlap=inf",
    ] {
        let range = format!("0,2,0.2,{setting}").parse().unwrap();
        assert!(mesh.set_layer_ranges(vec![range]).is_err(), "{setting}");
        assert_eq!(mesh.layer_ranges(), saved);
    }
}

#[test]
fn local_face_patterns_and_orders_use_the_same_geometry_as_process_options() {
    use orca_rust_core::surface::Surface;
    for key in [
        "top_surface_pattern",
        "bottom_surface_pattern",
        "internal_solid_infill_pattern",
        "top_surface_fill_order",
        "bottom_surface_fill_order",
        "ironing_pattern",
        "ironing_type",
        "center_of_surface_pattern",
    ] {
        for value in Surface::choices(key).unwrap() {
            let mut mesh = stock(2., false);
            let global=Profile::from_json(r#"{"sparse_infill_density":"100%","top_surface_pattern":"concentric","bottom_surface_pattern":"concentric","ironing_type":"top","ironing_spacing":0.15}"#).unwrap();
            // Keep the plane schedule identical. Equal-distance Hilbert
            // strokes may otherwise reorder after sub-micron Z rounding.
            mesh.set_layer_ranges(vec!["0,2,0.2".parse().unwrap()])
                .unwrap();
            let mut profile = global.clone();
            profile.put(key, value);
            let expected = slice(&mesh, &profile).simulation_gcode();
            mesh.set_layer_ranges(vec![format!("0,2,0.2,{key}={value}").parse().unwrap()])
                .unwrap();
            let actual = slice(&mesh, &global).simulation_gcode();
            let moves = |text: &str| {
                text.lines()
                    .filter(|l| l.starts_with("G1 "))
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            };
            assert!(moves(&actual) == moves(&expected), "{key}={value}");
        }
    }
}

#[test]
fn local_solid_ironing_stops_at_the_range_and_uses_nominal_layer_height() {
    let mut mesh = stock(2., false);
    mesh.set_layer_ranges(vec!["0.4,1.4,0.1,ironing_type=solid,ironing_pattern=concentric,ironing_spacing=0.1,ironing_flow=10%,ironing_inset=0.2".parse().unwrap()]).unwrap();
    let job = slice(
        &mesh,
        &Profile::from_json(r#"{"sparse_infill_density":"100%","min_layer_height":0.07}"#).unwrap(),
    );
    assert_eq!(job.layers().len(), 15);
    for (i, l) in job.layers().iter().enumerate() {
        let passes = l.moves.iter().filter(|m| m.role == Role::Ironing).count();
        assert_eq!(
            passes,
            if (2..12).contains(&i) { 148 } else { 0 },
            "layer {i}"
        );
    }
    let code = job.simulation_gcode();
    assert_eq!(code.matches(";HEIGHT:0.005000").count(), 10);
}

#[test]
fn filament_ironing_values_take_priority_over_height_range_values_unless_nil() {
    let mut mesh = stock(2., false);
    let model=Profile::from_json(r#"{"ironing_type":"top","ironing_speed":17,"ironing_spacing":0.12,"ironing_flow":"11%","ironing_inset":0.4}"#).unwrap();
    let expected = slice(&mesh, &model);
    let profile=Profile::from_json(r#"{"filament_ironing_speed":["17"],"filament_ironing_spacing":["0.12"],"filament_ironing_flow":["11%"],"filament_ironing_inset":["0.4"]}"#).unwrap();
    mesh.set_layer_ranges(vec!["1.6,2,0.2,ironing_type=top,ironing_speed=27,ironing_spacing=0.2,ironing_flow=5%,ironing_inset=0.8".parse().unwrap()]).unwrap();
    let actual = slice(&mesh, &profile);
    let iron = |j: &Job| {
        j.simulation_gcode()
            .split_once(";TYPE:Ironing")
            .unwrap()
            .1
            .to_owned()
    };
    assert!(iron(&actual) == iron(&expected));
    let mut inherit = profile;
    inherit.put("filament_ironing_speed", "nil");
    assert!(iron(&slice(&mesh, &inherit)).contains(" F1620.000"));
}

#[test]
fn solid_ironing_follows_the_bridge_anchor_and_keeps_its_sparse_opening_clear() {
    let mut mesh = stock(2., false);
    mesh.set_layer_ranges(vec!["1.2,1.4,0.2,ironing_type=solid".parse().unwrap()])
        .unwrap();
    let mut profile=Profile::from_json(r#"{"wall_loops":2,"top_shell_layers":3,"bottom_shell_layers":3,"sparse_infill_density":"25%","sparse_infill_pattern":"rectilinear","infill_direction":0,"solid_infill_direction":0,"ironing_spacing":0.1,"ironing_angle":90,"ironing_inset":0.2,"seam_gap":"0%"}"#).unwrap();
    for (walls, count) in [("1", 272), ("2", 240), ("3", 216)] {
        profile.put("wall_loops", walls);
        let job = slice(&mesh, &profile);
        let passes = job.layers()[6]
            .moves
            .iter()
            .filter(|m| m.role == Role::Ironing)
            .collect::<Vec<_>>();
        assert_eq!(passes.len(), count, "{walls} walls");
        for m in passes {
            let from = m.from.map(|x| x - 14.);
            let to = m.to.map(|x| x - 14.);
            // Each axis-aligned pass must stay outside the sparse centre.
            assert!((0..2).any(
                |axis| from[axis] * to[axis] > 0. && from[axis].abs().min(to[axis].abs()) > 2.5
            ));
        }
    }
}

#[test]
fn spiral_inset_connects_the_laps_and_reverses_the_width_transition() {
    for generator in ["classic", "arachne"] {
        let mut profile=Profile::from_json(r#"{"wall_loops":2,"seam_gap":"0%","top_surface_pattern":"spiralinset","sparse_infill_density":"100%"}"#).unwrap();
        profile.put("wall_generator", generator);
        let mesh = stock(2., false);
        let paths = ["inward", "outward", "default"].map(|order| {
            profile.put("top_surface_fill_order", order);
            let job = slice(&mesh, &profile);
            let moves: Vec<_> = job
                .layers()
                .last()
                .unwrap()
                .moves
                .iter()
                .filter(|m| m.role == Role::Top)
                .collect();
            assert!(moves.windows(2).all(|p| p[0].to == p[1].from));
            let (mut first, mut last) = (moves[0], *moves.last().unwrap());
            if order != "inward" {
                std::mem::swap(&mut first, &mut last);
            }
            assert!((first.width - 0.4).abs() < 0.001);
            assert!(last.width > 0.45);
            moves
                .into_iter()
                .map(|m| (m.from, m.to))
                .collect::<Vec<_>>()
        });
        assert_eq!(paths[0].len(), paths[1].len());
        assert_eq!(paths[1], paths[2]);
        for ((a, b), (d, c)) in paths[0].iter().zip(paths[1].iter().rev()) {
            for i in 0..2 {
                assert!((a[i] - c[i]).abs() < 1e-6 && (b[i] - d[i]).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn spiral_inset_uses_constant_pitch_at_partial_density_and_reaches_the_center() {
    let profile=Profile::from_json(r#"{"wall_generator":"arachne","wall_loops":2,"top_surface_pattern":"spiralinset","top_surface_density":"55%","top_surface_fill_order":"inward","sparse_infill_density":"100%"}"#).unwrap();
    let job = slice(&stock(2., false), &profile);
    let moves: Vec<_> = job
        .layers()
        .last()
        .unwrap()
        .moves
        .iter()
        .filter(|m| m.role == Role::Top)
        .collect();
    assert_eq!(moves.len(), 21);
    assert!(moves.iter().all(|m| m.width == 0.4));
    assert!((moves[0].from[1] - moves[4].from[1] - 0.64924).abs() < 0.001);
    for v in moves.last().unwrap().to {
        assert!((v - 14.).abs() < 0.001);
    }
}

#[test]
fn spiral_inset_tracks_the_rounded_bore_without_crossing_it() {
    use geo::{Intersects, Line, Rect};
    let hole = Rect::new((12., 12.), (16., 16.));
    let mut profile=Profile::from_json(r#"{"wall_generator":"arachne","wall_loops":2,"seam_gap":"0%","top_surface_pattern":"spiralinset","sparse_infill_density":"100%"}"#).unwrap();
    let mesh = stock(2., true);
    for order in ["inward", "outward"] {
        profile.put("top_surface_fill_order", order);
        let job = slice(&mesh, &profile);
        let moves: Vec<_> = job
            .layers()
            .last()
            .unwrap()
            .moves
            .iter()
            .filter(|m| m.role == Role::Top)
            .collect();
        assert!(moves.len() > 50);
        assert!(moves.windows(2).all(|p| p[0].to == p[1].from));
        assert!(
            moves
                .iter()
                .all(|m| !hole.intersects(&Line::new(m.from, m.to)))
        );
        assert!(moves.iter().any(|m| m.width > 0.5));
        assert!(moves.iter().any(|m| m.width < 0.39));
    }
}

#[test]
fn spiral_inset_cylinder_keeps_separate_material_at_the_axis() {
    let edge = |z: f64| {
        (0..64)
            .map(|i| {
                let (sin, cos) = (std::f64::consts::TAU * i as f64 / 64.).sin_cos();
                [8. * cos, 8. * sin, z]
            })
            .collect()
    };
    let mesh = support::from_faces(support::loft(vec![edge(0.), edge(2.)], [0., 0.]));
    let profile=Profile::from_json(r#"{"wall_generator":"arachne","wall_loops":2,"top_surface_pattern":"spiralinset","top_surface_fill_order":"inward","sparse_infill_density":"100%"}"#).unwrap();
    let job = slice(&mesh, &profile);
    let moves: Vec<_> = job
        .layers()
        .last()
        .unwrap()
        .moves
        .iter()
        .filter(|m| m.role == Role::Top)
        .collect();
    assert!(moves.len() > 750);
    let dist = |p: [f64; 2]| (p[0] - 10.).hypot(p[1] - 10.);
    assert!(
        moves
            .iter()
            .all(|m| dist(m.from) < 7.16 && dist(m.to) < 7.16)
    );
    let groups: Vec<_> = moves.chunk_by(|a, b| a.to == b.from).collect();
    assert_eq!(groups.len(), 2);
    assert!(groups[1].iter().all(|m| dist(m.to) < 0.06 && m.width > 0.4));
}

fn corner_profile() -> Profile {
    Profile::from_json(
        r#"{
        "wall_generator":"arachne", "wall_loops":1, "precise_outer_wall":1,
        "outer_wall_line_width":0.4, "inner_wall_line_width":0.4, "seam_gap":"0%",
        "top_surface_pattern":"spiralinset", "sparse_infill_density":"100%",
        "internal_solid_infill_pattern":"monotonic"
    }"#,
    )
    .unwrap()
}

#[test]
fn opposing_outer_walls_only_release_fill_where_the_corner_can_hold_it() {
    use geo::{Intersects, Line, Rect};
    for (span, pockets) in [
        (0.8, 0),
        (0.9, 0),
        (1.025, 0),
        (1.04, 1),
        (1.1185, 1),
        (1.14, 3),
    ] {
        let job = slice(&support::stock_inner(2., Some(span)), &corner_profile());
        let hole = Rect::new((10. + span, 10. + span), (18. - span, 18. - span));
        for layer in job.layers() {
            assert!(
                layer
                    .moves
                    .iter()
                    .filter(|m| matches!(
                        m.role,
                        Role::OuterWall | Role::Top | Role::Bottom | Role::Solid
                    ))
                    .all(|m| !hole.intersects(&Line::new(m.from, m.to))),
                "{span}"
            );
        }
        let top = &job.layers().last().unwrap().moves;
        let walls: Vec<_> = top.iter().filter(|m| m.role == Role::OuterWall).collect();
        assert!(walls.iter().any(|m| (m.width - 0.5 * span).abs() < 0.0001));
        assert!(walls.iter().any(|m| m.width > 0.5 * span + 0.05));
        assert_eq!(
            job.layers()[3]
                .moves
                .iter()
                .filter(|m| m.role == Role::Solid)
                .count(),
            5 * pockets,
            "{span}"
        );
        assert_eq!(
            top.iter().filter(|m| m.role == Role::Top).count(),
            5 * pockets,
            "{span}"
        );
    }
}

#[test]
fn corner_spiral_reverses_without_retracing_the_bore() {
    let mesh = support::stock_inner(2., Some(1.1185));
    let roof = |order: &str| {
        let mut p = corner_profile();
        p.put("top_surface_fill_order", order);
        let job = slice(&mesh, &p);
        let top = &job.layers().last().unwrap().moves;
        assert_eq!(top.iter().filter(|m| m.role == Role::OuterWall).count(), 43);
        top.iter()
            .filter(|m| m.role == Role::Top)
            .map(|m| {
                assert!((m.width - 0.38947).abs() < 0.001);
                assert!(m.to[0] > 16.8 && m.to[1] < 11.2);
                (m.from, m.to)
            })
            .collect::<Vec<_>>()
    };
    let inward = roof("inward");
    let outward = roof("outward");
    assert_eq!(inward.len(), 5);
    assert_eq!(
        inward,
        outward
            .into_iter()
            .rev()
            .map(|(a, b)| (b, a))
            .collect::<Vec<_>>()
    );
}

#[test]
fn transition_length_changes_corner_fill_but_preserves_a_continuous_core() {
    let mut profile = corner_profile();
    profile.put("wall_transition_length", "150%");
    let thin = slice(&support::stock_inner(2., Some(1.1185)), &profile);
    assert_eq!(thin.distance(Role::Solid), 0.);
    assert_eq!(thin.distance(Role::Top), 0.);
    for (width, span) in [("0.4", 1.15), ("0.37", 1.065), ("0.45", 1.30)] {
        profile.put("outer_wall_line_width", width);
        profile.put("inner_wall_line_width", width);
        let thick = slice(&support::stock_inner(2., Some(span)), &profile);
        assert!(thick.distance(Role::Top) > 10., "{width}");
        assert!(thick.distance(Role::Solid) > 80., "{width}");
    }
}

fn support_slab(
    start: f64,
    end: f64,
    bottom: f64,
    top: f64,
) -> Vec<orca_rust_core::mesh::Triangle> {
    stock(top - bottom, false)
        .triangles()
        .iter()
        .map(|face| face.map(|[x, y, z]| [start + x * (end - start) / 8., y, bottom + z]))
        .collect()
}

#[test]
fn support_volumes_follow_the_sample_height_and_the_placed_arch() {
    use orca_rust_core::mesh::{
        Pose,
        SupportVolumeKind::{Blocker, Enforcer},
    };
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    let mut mesh = arch();
    let plain = slice(&mesh, &profile);
    assert!(plain.distance(Role::Support) > 0.);
    for (mode, style) in [
        ("normal", "snug"),
        ("normal", "grid"),
        ("tree", "organic"),
        ("tree", "tree_slim"),
    ] {
        profile.put("support_style", style);
        profile.put("support_type", &format!("{mode}(manual)"));
        mesh.set_support_volumes(vec![(Enforcer, support_slab(4., 16., 1., 2.05))])
            .unwrap();
        assert_eq!(slice(&mesh, &profile).distance(Role::Support), 0.);
        mesh.set_support_volumes(vec![(Enforcer, support_slab(4., 16., 2.05, 2.15))])
            .unwrap();
        let rotated = mesh
            .oriented(Pose {
                instance_z: 90.,
                ..Default::default()
            })
            .unwrap()
            .unwrap();
        for m in [&mesh, &rotated] {
            assert!(
                slice(m, &profile).distance(Role::Support) > 0.,
                "{mode} {style}"
            );
        }
        profile.put("support_type", &format!("{mode}(auto)"));
        mesh.set_support_volumes(vec![(Blocker, support_slab(3., 17., 1., 3.))])
            .unwrap();
        assert_eq!(
            slice(&mesh, &profile).distance(Role::Support),
            0.,
            "{mode} {style}"
        );
    }
}

#[test]
fn support_volumes_merge_with_paint_and_keep_the_actual_section() {
    use orca_rust_core::mesh::{PaintTarget, SeamPaint, SupportVolumeKind::Enforcer};
    let mut mesh = arch();
    let profile = Profile::from_json(
        r#"{"enable_support":1,"support_type":"normal(manual)","support_style":"snug"}"#,
    )
    .unwrap();
    let full = support_slab(4., 16., 1., 3.);
    mesh.set_support_volumes(vec![(Enforcer, full.clone())])
        .unwrap();
    let area = |m: &Mesh| slice(m, &profile).distance(Role::SupportInterface);
    let all = area(&mesh);
    assert!(all > 0.);
    // The projected bounding box covers the entire gap. At z=2.1 the
    // slanted volume only reaches x=10.6, leaving the right half free.
    let sloping = support_slab(0., 4., 1., 3.)
        .into_iter()
        .map(|t| t.map(|[x, y, z]| [x + 6. * (z - 1.), y, z]))
        .collect();
    mesh.set_support_volumes(vec![(Enforcer, sloping)]).unwrap();
    let strip = area(&mesh);
    assert!(strip > 0. && strip < 0.7 * all, "{strip} {all}");
    mesh.paint_facet(PaintTarget::Support, 4, SeamPaint::Enforced)
        .unwrap();
    assert!(area(&mesh) > strip);
    mesh.set_support_volumes(vec![(Enforcer, full.clone()), (Enforcer, full)])
        .unwrap();
    assert!((area(&mesh) - all).abs() < 1e-5);
    let disabled = Profile::from_json(r#"{"enable_support":0}"#).unwrap();
    assert_eq!(
        slice(&mesh, &disabled).simulation_gcode(),
        slice(&arch(), &disabled).simulation_gcode()
    );
}

#[test]
fn support_volumes_respect_holes_and_add_forced_contacts_after_exclusions() {
    use orca_rust_core::mesh::SupportVolumeKind::{Blocker, Enforcer};
    let mut mesh = arch();
    let mut profile = Profile::from_json(include_str!("../examples/supports.json")).unwrap();
    let whole = support_slab(4., 16., 1., 3.);
    let left = support_slab(4., 10., 1., 3.);
    mesh.set_support_volumes(vec![(Blocker, whole.clone()), (Enforcer, left.clone())])
        .unwrap();
    let combined = slice(&mesh, &profile).distance(Role::SupportInterface);
    profile.put("support_type", "normal(manual)");
    mesh.set_support_volumes(vec![(Enforcer, left)]).unwrap();
    assert!(combined > 0.);
    assert!((slice(&mesh, &profile).distance(Role::SupportInterface) - combined).abs() < 1e-6);
    mesh.set_support_volumes(vec![(Enforcer, whole)]).unwrap();
    let solid = slice(&mesh, &profile).distance(Role::SupportInterface);
    let frame = stock(2., true)
        .triangles()
        .iter()
        .map(|t| t.map(|[x, y, z]| [4. + x * 1.5, y, z + 1.]))
        .collect();
    mesh.set_support_volumes(vec![(Enforcer, frame)]).unwrap();
    let with_hole = slice(&mesh, &profile).distance(Role::SupportInterface);
    assert!(with_hole > 0. && with_hole < solid, "{with_hole} {solid}");
}

fn bridge_volume(y: [f64; 2], options: &[(&str, &str)]) -> orca_rust_core::mesh::InfillVolume {
    orca_rust_core::mesh::InfillVolume {
        faces: stock(2., false)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, b, z]| [3. * x - 1., y[0] + b * (y[1] - y[0]) / 8., z * 2.1]))
            .collect(),
        options: options.iter().map(|&(k, v)| (k.into(), v.into())).collect(),
    }
}

#[test]
fn local_bridge_speed_changes_only_one_half_without_creating_a_wall() {
    let mut mesh = arch();
    let mut profile = Profile::from_json(include_str!("../examples/bridges.json")).unwrap();
    profile.put("enable_overhang_speed", "0");
    let base = slice(&mesh, &profile);
    mesh.set_infill_volumes(vec![bridge_volume([-1., 4.], &[("bridge_speed", "17")])])
        .unwrap();
    let job = slice(&mesh, &profile);
    assert_eq!(
        job.distance(Role::OuterWall),
        base.distance(Role::OuterWall)
    );
    assert_eq!(job.distance(Role::Overhang), base.distance(Role::Overhang));
    let code = job.simulation_gcode();
    for index in [10, 11] {
        let layer = code.split(";LAYER:").nth(index + 1).unwrap();
        let mut both = [false; 2];
        for part in layer.split(";TYPE:Bridge\n").skip(1) {
            for line in part
                .split(";TYPE:")
                .next()
                .unwrap()
                .lines()
                .filter(|l| l.starts_with("G1 X") && l.contains(" E"))
            {
                let y: f64 = line
                    .split_whitespace()
                    .find_map(|s| s.strip_prefix('Y'))
                    .unwrap()
                    .parse()
                    .unwrap();
                let side = usize::from(y > 14.);
                both[side] = true;
                assert!(line.contains([" F1020.", " F1380."][side]), "{line}");
            }
        }
        assert_eq!(both, [true; 2]);
    }
}

#[test]
fn local_bridge_profile_matches_whole_process_for_full_coverage() {
    for (mesh, settings) in [
        (
            arch(),
            vec![
                ("bridge_speed", "16"),
                ("bridge_flow", "0.81"),
                ("bridge_line_width", "85%"),
                ("bridge_density", "78%"),
                ("bridge_angle", "35"),
                ("relative_bridge_angle", "1"),
                ("overhang_flow_ratio", "1.2"),
                ("enable_overhang_speed", "1"),
                ("overhang_1_4_speed", "8"),
                ("overhang_2_4_speed", "55%"),
                ("overhang_3_4_speed", "6"),
                ("overhang_4_4_speed", "5"),
            ],
        ),
        (arch(), vec![("detect_overhang_wall", "0")]),
        (
            stock(2., false),
            vec![
                ("internal_bridge_flow", "0.72"),
                ("internal_bridge_speed", "125%"),
                ("bridge_speed", "20"),
                ("internal_bridge_angle", "45"),
            ],
        ),
    ] {
        let mut profile = Profile::from_json(include_str!("../examples/surfaces.json")).unwrap();
        profile.put("set_other_flow_ratios", "1");
        let base = slice(&mesh, &profile);
        let mut local = mesh.clone();
        local
            .set_infill_volumes(vec![bridge_volume([-1., 9.], &settings)])
            .unwrap();
        let job = slice(&local, &profile);
        for &(key, value) in &settings {
            profile.put(key, value);
        }
        let full = slice(&mesh, &profile);
        assert!(base.simulation_gcode() != full.simulation_gcode());
        let actual = job.simulation_gcode();
        let expected = full.simulation_gcode();
        let delta = actual
            .lines()
            .zip(expected.lines())
            .enumerate()
            .find(|(_, (a, b))| a != b);
        assert!(actual == expected, "{settings:?} {delta:?}");
    }
}

#[test]
fn shared_wall_rate_uses_the_first_touching_modifier() {
    let mut mesh = arch();
    let mut profile = Profile::from_json(include_str!("../examples/bridges.json")).unwrap();
    profile.put("enable_overhang_speed", "0");
    mesh.set_infill_volumes(vec![
        bridge_volume([-1., 4.], &[("bridge_speed", "17")]),
        bridge_volume([4., 9.], &[("bridge_speed", "29")]),
    ])
    .unwrap();
    let job = slice(&mesh, &profile);
    let code = job.simulation_gcode();
    let mut count = 0;
    for part in code.split(";TYPE:Overhang wall\n").skip(1) {
        for line in part
            .split(";TYPE:")
            .next()
            .unwrap()
            .lines()
            .filter(|l| l.starts_with("G1 X") && l.contains(" E"))
        {
            assert!(line.contains(" F1020."), "{line}");
            count += 1;
        }
    }
    assert!(count >= 2);
}

#[test]
fn a_rebuilt_wall_must_not_follow_the_old_seam_across_the_modifier() {
    let mut mesh = arch();
    mesh.set_infill_volumes(vec![bridge_volume(
        [-1., 4.],
        &[("detect_overhang_wall", "0")],
    )])
    .unwrap();
    let mesh = mesh
        .oriented(orca_rust_core::mesh::Pose {
            instance_z: 90.,
            ..Default::default()
        })
        .unwrap()
        .unwrap();
    for generator in ["classic", "arachne"] {
        let mut profile=Profile::from_json(r#"{"wall_loops":2,"seam_gap":"0%","sparse_infill_density":"20%","top_shell_layers":3,"bottom_shell_layers":3}"#).unwrap();
        profile.put("wall_generator", generator);
        let job = slice(&mesh, &profile);
        for layer in &job.layers()[10..] {
            for m in layer
                .moves
                .iter()
                .filter(|m| matches!(m.role, Role::InnerWall | Role::OuterWall))
            {
                assert!(
                    (m.from[0] - 20.) * (m.to[0] - 20.) > 0.,
                    "{generator}: {m:?}"
                );
            }
        }
    }
}

#[test]
fn bridge_geometry_in_a_height_range_matches_the_process_on_the_span() {
    let mut profile = Profile::from_json(include_str!("../examples/bridges.json")).unwrap();
    profile.put("enable_extra_bridge_layer", "disabled");
    let mut mesh = arch();
    let base = slice(&mesh, &profile);
    let params = [
        ("bridge_angle", "40"),
        ("bridge_line_width", "85%"),
        ("bridge_density", "80%"),
        ("relative_bridge_angle", "1"),
        ("detect_overhang_wall", "0"),
    ];
    let mut range: orca_rust_core::mesh::LayerRange = "2,2.2,0.2".parse().unwrap();
    for (key, value) in params {
        range.options.insert(key.into(), value.into());
    }
    mesh.set_layer_ranges(vec![range]).unwrap();
    let limited = slice(&mesh, &profile);
    for (key, value) in params {
        profile.put(key, value);
    }
    let full = slice(&arch(), &profile);
    assert!(base.distance(Role::Overhang) > 0.);
    assert_eq!(limited.distance(Role::Overhang), 0.);
    assert!(limited.distance(Role::Bridge) > 0.);
    assert!((full.distance(Role::Bridge) - limited.distance(Role::Bridge)).abs() < 1e-5);
}

#[test]
fn second_external_bridge_extends_the_shell_over_air_only() {
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    let mesh = arch();
    let base = slice(&mesh, &profile);
    profile.put("enable_extra_bridge_layer", "external_bridge_only");
    let extra = slice(&mesh, &profile);
    let solid = |job: &Job, i: usize| {
        job.layers()[i]
            .moves
            .iter()
            .filter(|m| m.role == Role::Solid)
            .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
            .sum::<f64>()
    };
    assert_eq!(solid(&base, 13), 0.);
    assert!(solid(&extra, 13) > 180.);
    assert_eq!(solid(&extra, 14), 0.);
    assert_eq!(solid(&extra, 3), 0.);
}

#[test]
fn second_internal_bridge_on_a_rotated_plate_keeps_a_single_span() {
    let mut mesh = support::frame(2., 0., 16., None);
    mesh.set_infill_volumes(vec![
        bridge_volume([-1., 8.], &[("internal_bridge_speed", "14")]),
        bridge_volume([8., 17.], &[("internal_bridge_speed", "27")]),
    ])
    .unwrap();
    let mesh = mesh
        .oriented(orca_rust_core::mesh::Pose {
            instance_z: 30.,
            ..Default::default()
        })
        .unwrap()
        .unwrap();
    let mut profile = Profile::from_json(include_str!("../examples/material.json")).unwrap();
    profile.put("filament_shrink", "100%");
    profile.put("filament_shrinkage_compensation_z", "100%");
    profile.put("enable_extra_bridge_layer", "apply_to_all");
    let job = slice(&mesh, &profile);
    for i in [7, 8] {
        let layer = &job.layers()[i];
        assert!(layer.moves.iter().any(|m| m.role == Role::InternalBridge));
        assert!(layer.moves.len() < 1000);
    }
}

fn shell_modifier(y: f64, options: &[(&str, &str)]) -> orca_rust_core::mesh::InfillVolume {
    let edge = |z| vec![[-1., -1., z], [24., -1., z], [24., y, z], [-1., y, z]];
    orca_rust_core::mesh::InfillVolume {
        faces: support::loft(vec![edge(-0.2), edge(4.2)], [5., (y - 1.) * 0.5]),
        options: options
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

#[test]
fn clipping_the_terrace_before_expansion_turns_the_hole_into_an_outer_edge() {
    let mut profile = ledge_profile();
    for (key, value) in [
        ("only_one_wall_top", "0"),
        ("top_surface_expansion", "0"),
        ("top_shell_layers", "2"),
        ("sparse_infill_density", "20%"),
    ] {
        profile.put(key, value);
    }
    let mut mesh = terrace(4.);
    let base = top_distance(&slice(&mesh, &profile), 9);
    let mut length = |direction, margin| {
        mesh.set_infill_volumes(vec![shell_modifier(
            8.,
            &[
                ("top_surface_expansion", "1"),
                ("top_surface_expansion_direction", direction),
                ("top_surface_expansion_margin", margin),
            ],
        )])
        .unwrap();
        let job = slice(&mesh, &profile);
        assert!(job.layers()[9].moves.iter().all(|m| m.role != Role::Solid));
        top_distance(&job, 9)
    };
    let both = length("inward_and_outward", "0");
    assert!(both > base + 5.);
    assert!((both - length("outward", "0")).abs() < 0.001);
    assert!((base - length("inward", "0")).abs() < 0.001);
    assert!((base - length("outward", "8")).abs() < 0.001);
}

#[test]
fn a_vertical_shell_modifier_reinforces_only_the_selected_end_of_a_slope() {
    let mut profile = Profile::from_json(include_str!("../examples/vertical_shells.json")).unwrap();
    profile.put("ensure_vertical_shell_thickness", "none");
    let mut mesh = shell_ramp(0.2, false);
    mesh.set_infill_volumes(vec![shell_modifier(
        5.,
        &[("ensure_vertical_shell_thickness", "ensure_all")],
    )])
    .unwrap();
    let job = slice(&mesh, &profile);
    let paths = job.layers()[8]
        .moves
        .iter()
        .filter(|m| m.role == Role::Solid)
        .collect::<Vec<_>>();
    assert!(!paths.is_empty());
    assert!(
        paths
            .iter()
            .all(|m| m.from[1].min(m.to[1]) >= 10. && m.from[1].max(m.to[1]) <= 15.)
    );
}

#[test]
fn thin_projected_shells_follow_rotated_frames_and_open_arms() {
    let mut profile = Profile::from_json(include_str!("../examples/vertical_shells.json")).unwrap();
    for (key, v) in [
        ("top_shell_layers", "3"),
        ("bottom_shell_layers", "0"),
        ("solid_infill_direction", "45"),
        ("infill_direction", "45"),
        ("infill_anchor_max", "0"),
        ("ensure_vertical_shell_thickness", "ensure_all"),
        ("seam_gap", "0%"),
    ] {
        profile.put(key, v);
    }
    let ring = |l: f64, h: f64, z: f64| vec![[l, l, z], [h, l, z], [h, h, z], [l, h, z]];
    let mut base = support::from_faces(support::loft(
        vec![ring(0., 16., 0.), ring(3., 13., 4.)],
        [8., 8.],
    ));
    for sides in [4, 3] {
        if sides == 3 {
            base.set_infill_volumes(vec![shell_modifier(
                8.,
                &[("ensure_vertical_shell_thickness", "none")],
            )])
            .unwrap();
        }
        let mesh = base
            .oriented(orca_rust_core::mesh::Pose {
                instance_z: 30.,
                ..Default::default()
            })
            .unwrap()
            .unwrap();
        for generator in ["classic", "arachne"] {
            profile.put("wall_generator", generator);
            let job = slice(&mesh, &profile);
            for layer in &job.layers()[..13] {
                let paths: Vec<_> = layer
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::Solid)
                    .collect();
                assert!(
                    paths.len() <= sides + 24,
                    "{generator} {sides} {}",
                    paths.len()
                );
                let mut long = 0;
                for m in paths {
                    let (dx, dy) = (m.to[0] - m.from[0], m.to[1] - m.from[1]);
                    if dx.hypot(dy) > 4. {
                        long += 1;
                        assert!((m.width - 0.38292).abs() < 0.001);
                        let angle = dy.atan2(dx).to_degrees() - 30.;
                        assert!((angle - (angle / 90.).round() * 90.).abs() < 0.01);
                    }
                }
                assert_eq!(long, sides);
            }
        }
    }
}

fn bore_roof(job: &Job) -> (usize, bool, bool) {
    let moves = &job.layers()[6].moves;
    let mut rows = moves
        .iter()
        .filter(|m| m.role == Role::Bridge && (m.from[1] - m.to[1]).abs() > 2.);
    (
        rows.clone().count(),
        rows.any(|m| (m.from[0] - 18.).abs() < 1.5 && (m.from[1] - 18.) * (m.to[1] - 18.) < 0.),
        moves.iter().any(|m| m.role == Role::Overhang),
    )
}

#[test]
fn local_counterbore_uses_only_the_roof_and_restores_the_pilot_walls() {
    use orca_rust_core::mesh::{Model, Pose};
    let mut profile = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    let key = "counterbore_hole_bridging";
    for generator in ["classic", "arachne"] {
        profile.put("wall_generator", generator);
        for (mode, rows, blocked) in [
            ("partiallybridge", 15, false),
            ("sacrificiallayer", 24, true),
        ] {
            let mut mesh = stepped_bore(1.5, 0.);
            profile.put(key, "none");
            let mut v = bridge_volume([-1., 17.], &[(key, mode)]);
            for point in v.faces.iter_mut().flatten() {
                point[2] = 1.2 + point[2] / 21.;
            }
            mesh.set_infill_volumes(vec![v]).unwrap();
            let job = slice(&mesh, &profile);
            assert_eq!(bore_roof(&job), (rows, blocked, false));
            for layer in &job.layers()[7..] {
                assert!(layer.moves.iter().all(|m| m.role != Role::Bridge));
                assert!(layer.moves.iter().any(|m| m.role == Role::OuterWall
                    && (m.from[0] - 18.).abs().max((m.from[1] - 18.).abs()) < 2.));
            }
            let bytes = mesh.to_3mf(Pose::default(), [18., 18.]).unwrap();
            let restored = Model::from_3mf(&bytes).unwrap().mesh;
            assert_eq!(restored.infill_volumes()[0].options[key], mode);
            assert_eq!(
                bore_roof(&slice(&restored, &profile)),
                (rows, blocked, false)
            );
            mesh.set_infill_volumes(vec![]).unwrap();
            mesh.set_layer_ranges(vec![format!("1.2,1.4,0.2,{key}={mode}").parse().unwrap()])
                .unwrap();
            assert_eq!(bore_roof(&slice(&mesh, &profile)), (rows, blocked, false));
            mesh.set_layer_ranges(vec![format!("0,1.2,0.2,{key}={mode}").parse().unwrap()])
                .unwrap();
            assert!(bore_roof(&slice(&mesh, &profile)).2);
        }
    }
}

#[test]
fn rounded_sacrificial_seat_supports_a_partial_internal_bridge() {
    let mut profile = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    profile.put("counterbore_hole_bridging", "none");
    profile.put("sparse_infill_density", "15%");
    profile.put("minimum_sparse_infill_area", "0");
    profile.put("infill_anchor_max", "0");
    profile.put("infill_direction", "45");
    profile.put("solid_infill_direction", "45");
    profile.put("top_shell_thickness", "0");
    profile.put("bottom_shell_thickness", "0");
    let mut mesh = stepped_bore(1.5, 0.);
    for (generator, mode, reference) in [
        ("classic", "sacrificiallayer", 0.),
        ("arachne", "sacrificiallayer", 159.233),
        ("arachne", "partiallybridge", 161.654),
    ] {
        profile.put("wall_generator", generator);
        mesh.set_infill_volumes(vec![bridge_volume(
            [-1., 8.],
            &[
                ("counterbore_hole_bridging", mode),
                ("sparse_infill_density", "100%"),
            ],
        )])
        .unwrap();
        let job = slice(&mesh, &profile);
        let bridges: Vec<_> = job.layers()[7]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::InternalBridge)
            .collect();
        assert!(job.layers()[6].moves.iter().any(|m| m.role == Role::Bridge));
        assert!(job.layers()[7].moves.iter().any(|m| m.role == Role::Solid));
        if reference == 0. {
            assert!(bridges.is_empty());
            continue;
        }
        // The reference spans the sparse half and lands just across the
        // density cut. Reusing the seat as the upper opening loses 30 mm.
        let mut length = 0.;
        let mut min_y = f64::INFINITY;
        for m in bridges {
            length += (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
            for [x, y] in [m.from, m.to] {
                min_y = min_y.min(y - 18.);
                assert!((x - 18.).abs().max((y - 18.).abs()) > 4.);
            }
        }
        assert!((length - reference).abs() < 3., "{mode} {length}");
        assert!((-0.7..-0.4).contains(&min_y), "{mode} {min_y}");
        assert!(
            job.layers()[8]
                .moves
                .iter()
                .all(|m| m.role != Role::InternalBridge)
        );
    }
}

#[test]
fn local_counterbore_chooses_the_densest_compatible_region_and_honours_resets() {
    let key = "counterbore_hole_bridging";
    let mut p = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    p.put(key, "none");
    p.put("sparse_infill_density", "15%");
    let mut mesh = stepped_bore(1.5, 0.);
    let front = bridge_volume([-1., 8.], &[(key, "partiallybridge")]);
    let rear = bridge_volume([8., 17.], &[(key, "sacrificiallayer")]);
    mesh.set_infill_volumes(vec![front.clone()]).unwrap();
    assert!(bore_roof(&slice(&mesh, &p)).2);
    mesh.set_infill_volumes(vec![front.clone(), rear.clone()])
        .unwrap();
    assert_eq!(bore_roof(&slice(&mesh, &p)), (15, false, false));
    let density = bridge_volume([8., 17.], &[("sparse_infill_density", "100%")]);
    mesh.set_infill_volumes(vec![front, rear, density]).unwrap();
    assert_eq!(bore_roof(&slice(&mesh, &p)), (32, false, false));
    p.put(key, "sacrificiallayer");
    mesh.set_infill_volumes(vec![bridge_volume([-1., 17.], &[(key, "none")])])
        .unwrap();
    assert!(bore_roof(&slice(&mesh, &p)).2);
}

#[test]
fn local_extra_perimeters_follow_detection_and_the_first_unsupported_layer() {
    let key = "extra_perimeters_on_overhangs";
    let mut p = Profile::from_json(include_str!("../examples/overhangs.json")).unwrap();
    for generator in ["classic", "arachne"] {
        p.put("wall_generator", generator);
        p.put(key, "0");
        let mut mesh = cantilever();
        let base = slice(&mesh, &p);
        assert!(base.distance(Role::Bridge) > 0.);
        mesh.set_layer_ranges(vec![format!("2,2.2,0.2,{key}=1").parse().unwrap()])
            .unwrap();
        let job = slice(&mesh, &p);
        assert_eq!(job.distance(Role::Bridge), 0.);
        let first = job.layers()[10].moves.iter().find(|m| m.extrude).unwrap();
        assert_eq!(first.role, Role::Overhang);
        assert!(first.from[0] < 14.);
        mesh.set_infill_volumes(vec![bridge_volume([-1., 9.], &[(key, "0")])])
            .unwrap();
        assert!(
            (slice(&mesh, &p).distance(Role::Bridge) - base.distance(Role::Bridge)).abs() < 0.001
        );
        mesh.set_layer_ranges(vec![]).unwrap();
        mesh.set_infill_volumes(vec![
            bridge_volume([-1., 4.], &[(key, "1")]),
            bridge_volume([4., 9.], &[(key, "1")]),
        ])
        .unwrap();
        assert!(
            (slice(&mesh, &p).distance(Role::Overhang) - job.distance(Role::Overhang)).abs()
                < 0.001
        );
        mesh.set_infill_volumes(vec![bridge_volume(
            [-1., 9.],
            &[(key, "1"), ("detect_overhang_wall", "0")],
        )])
        .unwrap();
        let disabled = slice(&mesh, &p);
        assert_eq!(disabled.distance(Role::Overhang), 0.);
        assert!(disabled.distance(Role::Bridge) > 0.);
    }
}

#[test]
fn invalid_local_reinforcement_settings_leave_existing_choices_intact() {
    let mut mesh = cantilever();
    let valid = bridge_volume([-1., 9.], &[("extra_perimeters_on_overhangs", "1")]);
    mesh.set_infill_volumes(vec![valid.clone()]).unwrap();
    for (k, v) in [
        ("counterbore_hole_bridging", "partial"),
        ("extra_perimeters_on_overhangs", "2"),
        ("make_overhang_printable", "sometimes"),
    ] {
        assert!(
            mesh.set_infill_volumes(vec![bridge_volume([-1., 9.], &[(k, v)])])
                .is_err()
        );
        let range = format!("2,2.2,0.2,{k}={v}").parse().unwrap();
        assert!(mesh.set_layer_ranges(vec![range]).is_err());
        assert_eq!(mesh.infill_volumes(), std::slice::from_ref(&valid));
        assert!(mesh.layer_ranges().is_empty());
    }
}

fn outer_perimeter(job: &Job, i: usize) -> f64 {
    job.layers()[i]
        .moves
        .iter()
        .filter(|m| m.extrude && m.role == Role::OuterWall)
        .map(|m| (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]))
        .sum()
}

#[test]
fn local_taper_needs_two_enabled_sections_and_stops_at_the_range_boundary() {
    let key = "make_overhang_printable";
    let p = Profile::from_json(
        r#"{"wall_generator":"classic","detect_overhang_wall":0,"seam_gap":"0%"}"#,
    )
    .unwrap();
    let mut mesh = cantilever();
    let check = |job: &Job, i, expected: f64| {
        let mm = outer_perimeter(job, i);
        assert!(
            (mm - expected).abs() < 0.001,
            "layer {i}: {mm} vs {expected}"
        );
    };
    mesh.set_layer_ranges(vec![format!("2,2.2,0.2,{key}=1").parse().unwrap()])
        .unwrap();
    check(&slice(&mesh, &p), 9, 22.4);
    mesh.set_layer_ranges(vec![format!("1.8,2.2,0.2,{key}=true").parse().unwrap()])
        .unwrap();
    let short = slice(&mesh, &p);
    check(&short, 9, 45.829);
    check(&short, 8, 22.4);
    mesh.set_infill_volumes(vec![bridge_volume([-1., 9.], &[(key, "false")])])
        .unwrap();
    check(&slice(&mesh, &p), 9, 22.4);
}

#[test]
fn local_taper_clips_after_offset_and_resolves_overlapping_modifiers() {
    let key = "make_overhang_printable";
    let mut p = Profile::from_json(r#"{"detect_overhang_wall":0,"seam_gap":"0%"}"#).unwrap();
    for mode in ["classic", "arachne"] {
        p.put("wall_generator", mode);
        let mut mesh = cantilever();
        p.put(key, "1");
        let all = slice(&mesh, &p);
        p.put(key, "0");
        let first = bridge_volume([-1., 4.], &[(key, "1")]);
        let second = bridge_volume([4., 9.], &[(key, "1")]);
        mesh.set_infill_volumes(vec![first.clone(), second])
            .unwrap();
        let split = slice(&mesh, &p);
        for i in 0..10 {
            assert!((outer_perimeter(&all, i) - outer_perimeter(&split, i)).abs() < 0.001);
        }
        mesh.set_infill_volumes(vec![first]).unwrap();
        let half = slice(&mesh, &p);
        assert!((outer_perimeter(&half, 0) - 22.4).abs() < 0.001);
        assert!(outer_perimeter(&half, 9) > 45.5);
        mesh.set_infill_volumes(vec![
            bridge_volume([-1., 9.], &[(key, "1")]),
            bridge_volume([4., 9.], &[(key, "0")]),
        ])
        .unwrap();
        assert_eq!(slice(&mesh, &p).simulation_gcode(), half.simulation_gcode());
        p.put(key, "1");
        mesh.set_infill_volumes(vec![bridge_volume([4., 9.], &[(key, "0")])])
            .unwrap();
        assert_eq!(slice(&mesh, &p).simulation_gcode(), half.simulation_gcode());
    }
}

#[test]
fn thin_projected_branches_distribute_the_pair_without_an_extra_center_line() {
    let p = Profile::from_json(include_str!("../examples/local-conical.json")).unwrap();
    for mut mesh in [cantilever(), arch()] {
        mesh.set_infill_volumes(vec![bridge_volume(
            [-1., 4.],
            &[("make_overhang_printable", "1")],
        )])
        .unwrap();
        let job = slice(&mesh, &p);
        let moves = &job.layers()[4].moves;
        let long = |m: &&orca_rust_core::job::Move| m.extrude && (m.to[0] - m.from[0]).abs() > 9.;
        let runs: Vec<_> = moves.iter().filter(long).collect();
        assert_eq!(runs.len(), 2);
        for m in runs {
            assert_eq!(m.role, Role::OuterWall);
            assert!((m.width - 0.4296).abs() < 0.002, "{}", m.width);
        }
        let narrow = &job.layers()[3].moves;
        assert!(narrow.iter().any(|m| m.role == Role::OuterWall
            && m.extrude
            && (m.to[1] - m.from[1]).abs() > 0.08
            && (m.to[0] - m.from[0]).abs() > 0.13));
    }
}

#[test]
fn classic_branch_gaps_reach_the_pillar_and_obey_the_length_filter() {
    for (mut mesh, lengths) in [
        (cantilever(), [10.2868, 10.8579]),
        (arch(), [12.8, 13.5571]),
    ] {
        let mut p = Profile::from_json(include_str!("../examples/local-conical.json")).unwrap();
        p.put("wall_generator", "classic");
        mesh.set_infill_volumes(vec![bridge_volume(
            [-1., 4.],
            &[("make_overhang_printable", "1")],
        )])
        .unwrap();
        let job = slice(&mesh, &p);
        for (i, len, width) in [(4, lengths[0], 0.1021), (6, lengths[1], 0.48715)] {
            let paths: Vec<_> = job.layers()[i]
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::Gap)
                .collect();
            assert_eq!(paths.len(), 1, "{i}");
            assert!(((paths[0].to[0] - paths[0].from[0]).abs() - len).abs() < 0.001);
            assert!((paths[0].width - width).abs() < 0.001);
        }
        p.put("filter_out_gap_fill", "14");
        assert_eq!(slice(&mesh, &p).distance(Role::Gap), 0.);
    }
}

#[test]
fn short_diagonals_beside_a_square_bore_switch_to_nested_solid_paths() {
    let mesh = stepped_bore(1.5, 0.);
    let mut profile = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    profile.put("solid_infill_direction", "45");
    profile.put("seam_gap", "0%");
    for generator in ["classic", "arachne"] {
        profile.put("wall_generator", generator);
        for enabled in [false, true] {
            profile.put(
                "detect_narrow_internal_solid_infill",
                if enabled { "1" } else { "0" },
            );
            let job = slice(&mesh, &profile);
            for layer in &job.layers()[1..6] {
                let mut beside = false;
                let mut diagonal = false;
                let mut filament = 0.;
                for m in layer
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::Solid && m.extrude)
                {
                    let dx = (m.to[0] - m.from[0]).abs();
                    let dy = (m.to[1] - m.from[1]).abs();
                    beside |= dx.max(dy) > 4. && dx.min(dy) < 0.001;
                    diagonal |= (dx - dy).abs() < 0.001 && dx > 2.;
                    for t in [0., 0.5, 1.] {
                        let radius = |i: usize| (m.from[i] * (1. - t) + m.to[i] * t - 18.).abs();
                        assert!(radius(0).max(radius(1)) > 4.5);
                    }
                    filament +=
                        dx.hypot(dy) * 0.2 * (m.width - 0.2 * (1. - std::f64::consts::FRAC_PI_4))
                            / (std::f64::consts::PI * 0.875_f64.powi(2));
                }
                assert_eq!(beside, enabled, "{generator} {filament}");
                assert!(diagonal);
                if enabled {
                    assert!((filament - 10.06).abs() < 0.3, "{generator} {filament}");
                }
            }
        }
    }
}

#[test]
fn narrow_frame_survives_rounding_and_leaves_long_diagonals_on_a_wide_frame() {
    let mut profile = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    profile.put("solid_infill_direction", "45");
    profile.put("seam_gap", "0%");
    for thickness in [4.1, 5.25] {
        let mesh = support::frame(1., 0., 20., Some((thickness, 20. - thickness)));
        let job = slice(&mesh, &profile);
        for layer in &job.layers()[1..4] {
            let mut arm = false;
            let mut dot = false;
            for m in layer
                .moves
                .iter()
                .filter(|m| m.extrude && m.role == Role::Solid)
            {
                let [x, y] = std::array::from_fn(|i| (m.to[i] - m.from[i]).abs());
                assert!(x.hypot(y) > 0.0001, "{m:?}");
                arm |= x.min(y) < 0.001 && x.max(y) > 4.;
                dot |= x.hypot(y) < 0.1 && m.width > 0.42;
            }
            assert!(dot);
            assert_eq!(arm, thickness == 4.1);
        }
    }
}

#[test]
fn narrow_diagonal_bends_share_the_extra_width_on_both_axes() {
    let mut profile = Profile::from_json(include_str!("../examples/counterbore.json")).unwrap();
    profile.put("seam_gap", "0%");
    profile.put("top_shell_layers", "0");
    profile.put("bottom_shell_layers", "0");
    for angle in [0_f64, 30., 33.] {
        profile.put("solid_infill_direction", &(45. + angle).to_string());
        let (sin, cos) = angle.to_radians().sin_cos();
        for (thickness, expected) in [
            (3.97, 0.537),
            (4., 0.550),
            (4.01, 0.537),
            (4.1, 0.537),
            (4.2, 0.586),
        ] {
            let frame = support::frame(1., 0., 16., Some((thickness, 16. - thickness)));
            let mesh = support::from_faces(
                frame
                    .triangles()
                    .iter()
                    .map(|t| t.map(|[x, y, z]| [x * cos - y * sin, y * cos + x * sin, z]))
                    .collect(),
            );
            let job = slice(&mesh, &profile);
            assert_eq!(job.layers().len(), 5);
            for (i, layer) in job.layers().iter().enumerate() {
                let peak = layer
                    .moves
                    .iter()
                    .filter(|m| m.extrude && m.role == Role::Solid)
                    .map(|m| m.width)
                    .fold(0., f64::max);
                assert!(
                    (peak - expected).abs() < 0.002,
                    "{thickness} {angle} {i} {peak}"
                );
            }
        }
    }
}

#[test]
fn short_diagonals_turn_into_variable_width_loops_on_a_uniform_elbow() {
    use orca_rust_core::profile::PresetLibrary;
    let library = PresetLibrary::bambu_a1().unwrap();
    let mut selection = Profile::default();
    selection.put("printer_variant", "0.6");
    // OrcaSlicer 2.5.4 model deposition on layers two and three.
    // The bend widens four beads, adds a central dot, or joins two
    // five-bead runs as the available span grows relative to pitch.
    for (name, height, arm, beads, reference) in [
        ("0.18mm Fine", 0.18, 4.65, 4, [3.489, 3.389]),
        ("0.30mm Standard", 0.30, 5., 4, [6.711, 6.434]),
        ("0.42mm Extra Draft", 0.42, 5., 5, [9.399, 9.241]),
    ] {
        selection.put("print_settings_id", &format!("{name} @BBL A1 0.6 nozzle"));
        let mut profile = library.resolve(&selection).unwrap();
        for angle in [0_f64, 30., 90.] {
            let (sin, cos) = angle.to_radians().sin_cos();
            profile.put("solid_infill_direction", &(45. + angle).to_string());
            let mesh = arm_bracket(false, angle, arm);
            for enabled in [false, true] {
                profile.put(
                    "detect_narrow_internal_solid_infill",
                    if enabled { "1" } else { "0" },
                );
                let mut s = Settings {
                    volume: Volume {
                        x: 256.,
                        y: 256.,
                        z: 256.,
                    },
                    position: [80., 80.],
                    height: 0.2,
                    width: 0.4,
                };
                let (mut process, mut walls) = (Process::default(), WallSettings::default());
                let (motion, _) = profile.apply(&mut s, &mut process, &mut walls).unwrap();
                let job = Job::prepare_profile(&mesh, s, process, walls, motion).unwrap();
                for (idx, expected) in [(1, reference[0]), (2, reference[1])] {
                    let (mut along, mut across, mut diagonal, mut volume) = (0, 0, 0, 0.);
                    for m in job.layers()[idx]
                        .moves
                        .iter()
                        .filter(|m| m.extrude && m.role == Role::Solid)
                    {
                        let x = m.to[0] - m.from[0];
                        let y = m.to[1] - m.from[1];
                        let (u, v) = ((x * cos + y * sin).abs(), (y * cos - x * sin).abs());
                        assert!(u.hypot(v) > 0.0001);
                        along += usize::from(u > 4. && v < 0.001);
                        across += usize::from(v > 4. && u < 0.001);
                        diagonal += usize::from(u > 2. && (u - v).abs() < 0.001);
                        volume += u.hypot(v)
                            * height
                            * (m.width - height * (1. - std::f64::consts::FRAC_PI_4));
                    }
                    let filament = volume * 0.98 / (std::f64::consts::PI * 0.875_f64.powi(2));
                    assert_eq!(
                        along == beads && across == beads,
                        enabled,
                        "{name} {angle} {idx} {filament} {along} {across}"
                    );
                    if enabled {
                        assert_eq!(diagonal > 0, idx == 1);
                        assert!(
                            (filament - expected).abs() < 0.09,
                            "{name} {angle} {idx} {filament} {along} {across}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn sloped_a1_shell_keeps_a_solid_rim_and_a_single_sparse_core() {
    let mesh = Mesh::from_stl(include_bytes!("../fixtures/slope.stl")).unwrap();
    let library = orca_rust_core::profile::PresetLibrary::bambu_a1().unwrap();
    // Model-only filament in each mixed layer from OrcaSlicer 2.5.4.
    for (nozzle, height, reference) in [
        (
            "0.6",
            0.42,
            &[
                (2.6931, 2.7541),
                (2.5465, 2.6083),
                (2.3999, 2.4625),
                (2.2533, 2.3167),
            ][..],
        ),
        ("0.8", 0.56, &[(3.9185, 4.0338)][..]),
    ] {
        let mut selection = Profile::default();
        selection.put("printer_variant", nozzle);
        selection.put(
            "print_settings_id",
            &format!("{height}mm Extra Draft @BBL A1 {nozzle} nozzle"),
        );
        let profile = library.resolve(&selection).unwrap();
        let mut settings = Settings {
            volume: Volume {
                x: 256.,
                y: 256.,
                z: 256.,
            },
            position: [128., 128.],
            height: 0.2,
            width: 0.4,
        };
        let (mut process, mut walls) = (Process::default(), WallSettings::default());
        let (motion, _) = profile
            .apply(&mut settings, &mut process, &mut walls)
            .unwrap();
        let job = Job::prepare_profile(&mesh, settings, process, walls, motion).unwrap();
        for (i, &(solid, sparse)) in reference.iter().enumerate() {
            let layer = &job.layers()[i + 3];
            for (role, expected) in [(Role::Solid, solid), (Role::Sparse, sparse)] {
                let paths = layer.moves.iter().filter(|m| m.extrude && m.role == role);
                let mut filament = 0.;
                for m in paths {
                    let distance = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
                    let area = height * (m.width - height * (1. - std::f64::consts::FRAC_PI_4));
                    filament += distance * area * 0.98 / (std::f64::consts::PI * 0.875_f64.powi(2));
                }
                assert!(
                    (filament - expected).abs() < 0.04,
                    "{nozzle} {i} {role:?} {filament}"
                );
            }
        }
    }
}

#[test]
fn diagonal_solid_splits_both_square_tips_before_adjusting_line_width() {
    let mesh = Mesh::from_stl(include_bytes!("../fixtures/cube.stl")).unwrap();
    let library = orca_rust_core::profile::PresetLibrary::bambu_a1().unwrap();
    let mut selection = Profile::default();
    for (nozzle, name, height, expected) in [
        ("0.8", "0.48mm Draft", 0.48, 4.5718),
        ("0.8", "0.56mm Extra Draft", 0.56, 5.3522),
        ("0.2", "0.06mm Fine", 0.06, 0.9788),
    ] {
        selection.put("printer_variant", nozzle);
        selection.put(
            "print_settings_id",
            &format!("{name} @BBL A1 {nozzle} nozzle"),
        );
        let mut profile = library.resolve(&selection).unwrap();
        let fine = nozzle == "0.2";
        for (enabled, gap) in [(false, "10%"), (true, "10%"), (true, "100%")] {
            if fine && (!enabled || gap == "100%") {
                continue;
            }
            profile.put("seam_gap", gap);
            profile.put(
                "detect_narrow_internal_solid_infill",
                if enabled { "1" } else { "0" },
            );
            let mut s = Settings {
                volume: Volume {
                    x: 256.,
                    y: 256.,
                    z: 256.,
                },
                position: [128., 128.],
                height: 0.2,
                width: 0.4,
            };
            let (mut process, mut walls) = (Process::default(), WallSettings::default());
            let (motion, _) = profile.apply(&mut s, &mut process, &mut walls).unwrap();
            let job = Job::prepare_profile(&mesh, s, process, walls, motion).unwrap();
            for layer in &job.layers()[1..3] {
                let mut filament = 0.;
                let mut paths = 0;
                let mut last = None;
                let mut rows = 0;
                for m in layer
                    .moves
                    .iter()
                    .filter(|m| m.extrude && m.role == Role::Solid)
                {
                    paths += usize::from(last != Some(m.from));
                    last = Some(m.to);
                    let x = (m.to[0] - m.from[0]).abs();
                    let y = (m.to[1] - m.from[1]).abs();
                    if !fine && x > 0.8 && (x - y).abs() < 0.001 {
                        rows += 1;
                        if enabled {
                            if gap == "10%" {
                                assert_eq!(paths, 2);
                            }
                            assert!((m.width - 0.82).abs() < 0.0001, "{name} {}", m.width);
                        }
                    }
                    filament += x.hypot(y)
                        * height
                        * (m.width - height * (1. - std::f64::consts::FRAC_PI_4))
                        * 0.98
                        / (std::f64::consts::PI * 0.875_f64.powi(2));
                }
                assert_eq!(
                    paths,
                    if fine {
                        8
                    } else if enabled && gap == "10%" {
                        3
                    } else {
                        1
                    },
                    "{name} {filament}"
                );
                if enabled {
                    if !fine {
                        assert_eq!(rows, 7);
                    }
                    if gap == "10%" {
                        assert!((filament - expected).abs() < 0.003, "{name} {filament}");
                    }
                }
            }
        }
    }
}

#[test]
fn minimum_sparse_area_uses_the_overlap_of_each_layer() {
    // At 15% overlap the Arachne core measures just over 54 mm².
    // The exposed faces use 25% even with both shells disabled.
    for (mode, overlap, limit, expected) in [
        ("arachne", "15%", 54.02, "ssssssssss"),
        ("arachne", "15%", 54.42, "aBddddddds"),
        ("arachne", "35%", 55.14, "dsssssssaB"),
        ("classic", "15%", 53.79, "ssssssssss"),
        ("classic", "15%", 54.39, "aBddddddds"),
    ] {
        let options = serde_json::json!({
            "wall_generator":mode, "wall_loops":1, "initial_layer_line_width":0.4,
            "top_shell_layers":0,"bottom_shell_layers":0,
            "top_shell_thickness":0,"bottom_shell_thickness":0,
            "sparse_infill_pattern":"rectilinear","sparse_infill_density":"20%",
            "infill_direction":0, "solid_infill_direction":0, "infill_anchor_max":0,
            "minimum_sparse_infill_area":limit, "infill_wall_overlap":overlap,
            "top_bottom_infill_wall_overlap":"25%"
        });
        let job = slice(
            &stock(2., false),
            &Profile::from_json(&options.to_string()).unwrap(),
        );
        let roles: String = job
            .layers()
            .iter()
            .map(|layer| {
                let has = |role| layer.moves.iter().any(|m| m.extrude && m.role == role);
                match (
                    has(Role::Sparse),
                    has(Role::Solid),
                    has(Role::InternalBridge),
                ) {
                    (true, false, false) => 's',
                    (true, true, false) => 'a',
                    (false, true, false) => 'd',
                    (false, false, true) => 'B',
                    other => panic!("unexpected infill {other:?}"),
                }
            })
            .collect();
        assert_eq!(roles, expected, "{mode} {overlap} {limit}");
    }
}

#[test]
fn full_roof_selects_a_normal_from_the_untrimmed_crossed_rows() {
    // Longest internal bridge stroke for the 8 mm cube, OrcaSlicer 2.5.4.
    for generator in ["classic", "arachne"] {
        for (pattern, angle, density, expected) in [
            ("grid", "45", "30%", 135_f64),
            ("triangles", "0", "20%", 150.),
            ("cubic", "30", "15%", 120.),
            ("tri-hexagon", "30", "15%", 60.),
        ] {
            let mut profile = sparse_roof("limited");
            for (key, value) in [
                ("wall_generator", generator),
                ("wall_loops", "1"),
                ("top_shell_layers", "3"),
                ("bottom_shell_layers", "3"),
                ("minimum_sparse_infill_area", "0"),
                ("top_shell_thickness", "0"),
                ("bottom_shell_thickness", "0"),
                ("sparse_infill_pattern", pattern),
                ("infill_direction", angle),
                ("sparse_infill_density", density),
                ("infill_anchor_max", "0"),
            ] {
                profile.put(key, value);
            }
            let job = slice(&stock(2., false), &profile);
            let actual = longest_bridge_angle(&job);
            assert!(
                (actual - expected).abs() < 0.01,
                "{pattern} {generator} {actual}"
            );
        }
    }
}

fn longest_bridge_angle(job: &Job) -> f64 {
    let (dx, dy) = job
        .layers()
        .iter()
        .flat_map(|l| &l.moves)
        .filter(|m| m.extrude && m.role == Role::InternalBridge)
        .map(|m| (m.to[0] - m.from[0], m.to[1] - m.from[1]))
        .max_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)))
        .unwrap();
    dy.atan2(dx).to_degrees().rem_euclid(180.)
}

#[test]
fn grid_bridge_direction_on_a1_presets_matches_the_supporting_chords() {
    let mesh = Mesh::from_stl(include_bytes!("../fixtures/cube.stl")).unwrap();
    let library = orca_rust_core::profile::PresetLibrary::bambu_a1().unwrap();
    // OrcaSlicer 2.5.4. The small nozzle leaves two more diagonal
    // chords in each family, changing which ends support the bridge.
    for (nozzle, name, expected) in [
        ("0.2", "0.06mm Fine", 45.),
        ("0.2", "0.08mm Optimal", 45.),
        ("0.2", "0.10mm Standard", 45.),
        ("0.2", "0.12mm Draft", 45.),
        ("0.2", "0.14mm Extra Draft", 45.),
        ("0.4", "0.20mm Standard", 135.),
        ("0.6", "0.18mm Fine", 135.),
    ] {
        let mut selection = Profile::default();
        selection.put("printer_variant", nozzle);
        let suffix = if nozzle == "0.4" {
            String::new()
        } else {
            format!(" {nozzle} nozzle")
        };
        selection.put("print_settings_id", &format!("{name} @BBL A1{suffix}"));
        let profile = library.resolve(&selection).unwrap();
        let mut settings = Settings {
            volume: Volume {
                x: 256.,
                y: 256.,
                z: 256.,
            },
            position: [128., 128.],
            height: 0.2,
            width: 0.4,
        };
        let (mut process, mut walls) = (Process::default(), WallSettings::default());
        let (motion, _) = profile
            .apply(&mut settings, &mut process, &mut walls)
            .unwrap();
        let job = Job::prepare_profile(&mesh, settings, process, walls, motion).unwrap();
        let angle = longest_bridge_angle(&job);
        assert!((angle - expected).abs() < 0.01, "{nozzle} {name} {angle}");
    }
}

fn a1_solid_strip(nozzle: &str, arm: f64, bend: bool, angle: f64, enabled: bool, gap: &str) -> Job {
    a1_strip_with_raft(nozzle, arm, bend, angle, enabled, gap, 0)
}

fn a1_strip_with_raft(
    nozzle: &str,
    arm: f64,
    bend: bool,
    angle: f64,
    enabled: bool,
    gap: &str,
    raft: usize,
) -> Job {
    let mut outline = vec![(0., 0.), (22., 0.), (22., arm)];
    if bend {
        outline.extend([(arm, arm), (arm, 10.), (0., 10.)]);
    } else {
        outline.push((0., arm));
    }
    a1_prism(
        nozzle,
        &outline,
        angle,
        raft,
        &[
            (
                "detect_narrow_internal_solid_infill",
                if enabled { "1" } else { "0" },
            ),
            ("seam_gap", gap),
        ],
    )
}

fn a1_prism(
    nozzle: &str,
    outline: &[(f64, f64)],
    angle: f64,
    raft: usize,
    overrides: &[(&str, &str)],
) -> Job {
    let height = 0.5 * nozzle.parse::<f64>().unwrap();
    let (sin, cos) = angle.to_radians().sin_cos();
    let rotate = |x: f64, y: f64| [110. + x * cos - y * sin, 110. + x * sin + y * cos];
    let section = |z| {
        outline
            .iter()
            .map(|&(x, y)| {
                let [x, y] = rotate(x, y);
                [x, y, z]
            })
            .collect()
    };
    let mesh = support::from_faces(support::loft(
        vec![section(0.), section(20. * height)],
        rotate(1., 1.),
    ));
    let library = orca_rust_core::profile::PresetLibrary::bambu_a1().unwrap();
    let mut selection = Profile::default();
    selection.put("printer_variant", nozzle);
    let suffix = if nozzle == "0.4" {
        String::new()
    } else {
        format!(" {nozzle} nozzle")
    };
    selection.put(
        "print_settings_id",
        &format!("{height:.2}mm Standard @BBL A1{suffix}"),
    );
    let mut profile = library.resolve(&selection).unwrap();
    if raft != 0 {
        profile.put("support_type", "normal(auto)");
        profile.put("raft_layers", &raft.to_string());
    }
    for &(key, value) in overrides {
        profile.put(key, value);
    }
    let mut s = Settings {
        volume: Volume {
            x: 256.,
            y: 256.,
            z: 256.,
        },
        position: [0., 0.],
        height: 0.2,
        width: 0.4,
    };
    let (mut process, mut walls) = (Process::default(), WallSettings::default());
    let (motion, _) = profile.apply(&mut s, &mut process, &mut walls).unwrap();
    Job::prepare_profile(&mesh, s, process, walls, motion).unwrap()
}

#[test]
fn rotated_a1_roofs_use_the_supporting_grid_for_internal_bridges() {
    // Measured on 32 x 24 mm plates in OrcaSlicer 2.5.4. Rotating the
    // plate or changing the pitch can switch the dominant family of rows.
    let plate = [(-16., -12.), (16., -12.), (16., 12.), (-16., 12.)];
    for (nozzle, turn, expected) in [
        ("0.2", 33., 135.),
        ("0.2", 135., 45.),
        ("0.4", 45., 135.),
        ("0.6", 33., 45.),
        ("0.6", 45., 135.),
        ("0.8", 45., 45.),
        ("0.8", 135., 135.),
    ] {
        let job = a1_prism(nozzle, &plate, turn, 0, &[]);
        let angle = longest_bridge_angle(&job);
        assert!((angle - expected).abs() < 0.01, "{nozzle} {turn} {angle}");
    }
}

#[test]
fn narrow_a1_strip_keeps_the_same_pair_after_rotation_and_shell_clipping() {
    for (nozzle, arm, width) in [("0.2", 1.9803, 0.185265), ("0.6", 3.3324, 0.52277)] {
        for bend in [false, true] {
            for angle in [0., 33., 90.] {
                let job = a1_solid_strip(nozzle, arm, bend, angle, true, "10%");
                for index in if nozzle == "0.2" {
                    &[1, 2, 5, 6, 11, 18][..]
                } else {
                    &[1, 2, 17, 18][..]
                } {
                    let lines: Vec<_> = job.layers()[*index]
                        .moves
                        .iter()
                        .filter(|m| m.extrude && m.role == Role::Solid)
                        .collect();
                    assert!(
                        (4..=8).contains(&lines.len()),
                        "{nozzle} {bend} {angle} {index} {}",
                        lines.len()
                    );
                    assert!(lines.iter().all(|m| (m.width - width).abs() < 0.0001));
                    assert!(lines.windows(2).all(|p| p[0].to == p[1].from));
                }
            }
        }
    }
}

#[test]
fn narrow_a1_strip_single_line_respects_the_caps_and_seam_gap() {
    for angle in [0., 33., 90.] {
        for (gap, cut) in [("0%", 0.), ("10%", 0.08), ("50%", 0.4)] {
            let job = a1_solid_strip("0.8", 4.4055, false, angle, true, gap);
            for index in [1, 2, 17, 18] {
                let lines: Vec<_> = job.layers()[index]
                    .moves
                    .iter()
                    .filter(|m| m.extrude && m.role == Role::Solid)
                    .collect();
                assert_eq!(lines.len(), 1);
                let m = lines[0];
                assert!((m.width - 1.29719).abs() < 0.0001);
                let len = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
                assert!((len - (22. - 4.4055 - cut)).abs() < 0.0001);
            }
        }
    }
    let raster = a1_solid_strip("0.8", 4.4055, false, 33., false, "10%");
    assert!(
        raster.layers()[1]
            .moves
            .iter()
            .filter(|m| m.extrude && m.role == Role::Solid)
            .count()
            > 10
    );
}

#[test]
fn narrow_a1_elbow_keeps_a_continuous_bend_near_the_split_threshold() {
    for (nozzle, arm, width) in [
        ("0.2", 1.9743, 0.18226),
        ("0.6", 3.3157, 0.96446),
        ("0.8", 4.3835, 1.27518),
    ] {
        for angle in [13., 45., 73.] {
            let job = a1_solid_strip(nozzle, arm, true, angle, true, "10%");
            for index in [1, 2, 17, 18] {
                let lines: Vec<_> = job.layers()[index]
                    .moves
                    .iter()
                    .filter(|m| m.extrude && m.role == Role::Solid)
                    .collect();
                assert!(
                    (4..=16).contains(&lines.len()),
                    "{nozzle} {angle} {index} {}",
                    lines.len()
                );
                assert!(lines.windows(2).all(|p| p[0].to == p[1].from));
                let long: Vec<_> = lines
                    .iter()
                    .filter(|m| (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) > 4.)
                    .collect();
                assert_eq!(long.len(), if nozzle == "0.2" { 4 } else { 2 });
                // The last straight segment shares its flow with the
                // final step of the variable-width corner ramp.
                assert!((long[0].width - width).abs() < 0.0001);
                assert!(long.iter().all(|m| (m.width - width).abs() < 0.001));
                if nozzle != "0.2" {
                    assert!(lines.iter().any(|m| m.width > width * 1.1));
                }
            }
        }
    }
}

#[test]
fn narrow_a1_grid_stitches_preserve_the_direction_of_both_strokes() {
    // At 33 degrees the two nearest tips are both starts or both ends.
    // Joining either pair would require reversing one of the strokes.
    let job = a1_solid_strip("0.8", 4.4055, false, 33., true, "10%");
    for i in [3, 4, 9, 10] {
        let moves = plane_moves(&job, i, Role::Sparse);
        assert_eq!(moves.len(), 4);
        assert_eq!(moves.windows(2).filter(|m| m[0].1 != m[1].0).count(), 1);
        assert!((sparse_length(&job, i) - 5.455).abs() < 0.003);
        for (a, b) in moves {
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            if (dx.abs() - dy.abs()).abs() < 1e-5 {
                assert_eq!(dy > 0., i % 2 == 1);
            }
        }
    }
}

#[test]
fn narrow_a1_grid_bend_retains_the_full_anchor_around_the_end_cap() {
    let job = a1_solid_strip("0.6", 3.3713, true, 45., true, "10%");
    for i in [3, 4, 9, 10] {
        let distance = sparse_length(&job, i);
        assert!((distance - 25.443).abs() < 0.004, "{i} {distance}");
        let moves = plane_moves(&job, i, Role::Sparse);
        assert!(moves.iter().any(|(a, b)| {
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            dx > 5. && dy > 5. && i % 2 == 1 || dx < -5. && dy < -5. && i % 2 == 0
        }));
    }
}

#[test]
fn narrow_a1_grid_anchor_keeps_the_correct_side_at_a_tie() {
    for (width, angle, expected) in [
        (3.4713, 45., 24.1965),
        (3.5824, 39., 25.2439),
        (3.7769, 51., 24.6103),
    ] {
        let job = a1_solid_strip("0.6", width, true, angle, true, "10%");
        for i in [3, 4] {
            let distance = sparse_length(&job, i);
            assert!(
                (distance - expected).abs() < 0.004,
                "{width} {angle} {distance}"
            );
        }
    }
}

#[test]
fn centered_a1_grid_rounds_one_corner_and_reverses_as_a_chain() {
    // OrcaSlicer 2.5.4, A1 Standard. Three rows in each direction
    // share the upper corner instead of requiring a second travel.
    let plate = [(-20., -20.), (20., -20.), (20., 20.), (-20., 20.)];
    for turn in [45., 135.] {
        let limits = if turn == 45. {
            &[][..]
        } else {
            &[("infill_anchor_max", "2400%")]
        };
        let job = a1_prism("0.8", &plate, turn, 0, limits);
        for layer in 3..16 {
            let path = plane_moves(&job, layer, Role::Sparse);
            assert!(path.windows(2).all(|p| p[0].1 == p[1].0));
            assert!((sparse_length(&job, layer) - 279.491).abs() < 0.005);
            assert!(path.iter().any(|(a, _)| a[1] > 135.66));
            assert_eq!(path[0].0[0] > 110., layer % 2 == 1);
        }
        // The last sparse pass is inset by the bridge support loop.
        let trimmed = plane_moves(&job, 16, Role::Sparse);
        assert_eq!(trimmed.windows(2).filter(|p| p[0].1 != p[1].0).count(), 1);
    }
}

#[test]
fn centered_a1_grid_uses_clipped_return_lengths_for_each_side() {
    // Measured in OrcaSlicer 2.5.4. The two nearest returns on each
    // side look equal at G-code precision but need not leave a corner free.
    for (nozzle, side, corner) in [
        ("0.2", 10.258, None),
        ("0.2", 11.529, Some([1., 0.])),
        ("0.2", 11.608, Some([-1., 0.])),
        ("0.4", 19.344, None),
        ("0.4", 20.647, Some([0., -1.])),
        ("0.4", 21.949, Some([1., 0.])),
        ("0.4", 23.252, None),
        ("0.6", 26.485, None),
        ("0.6", 30.04, Some([-1., 0.])),
    ] {
        let r = side * 0.5;
        let plate = [(-r, -r), (r, -r), (r, r), (-r, r)];
        let job = a1_prism(nozzle, &plate, 45., 0, &[]);
        for layer in [9, 10] {
            let path = plane_moves(&job, layer, Role::Sparse);
            assert!(!path.is_empty());
            let breaks = path.windows(2).filter(|p| p[0].1 != p[1].0).count();
            assert_eq!(breaks, usize::from(corner.is_none()), "{side} at {layer}");
            if side == 19.344 {
                // Both hooks on the first chain must face the other
                // chain. The same tips become exits on the reverse pass.
                for [x, y] in [[118.823, 106.550], [101.177, 113.450]] {
                    assert!(path.iter().any(|(a, b)| {
                        [a, b].iter().any(|p| (p[0] - x).hypot(p[1] - y) < 0.005)
                    }));
                }
            }
            if let Some([x, y]) = corner {
                assert!(
                    path.iter().any(|(p, _)| {
                        let (a, b) = (p[0] - 110., p[1] - 110.);
                        (a * y - b * x).abs() < 0.001 && a * x + b * y > r
                    }),
                    "{side} at {layer}"
                );
            }
        }
    }
}

#[test]
fn centered_a1_grid_keeps_separate_chains_above_the_anchor_limit() {
    let plate = [(-20., -20.), (20., -20.), (20., 20.), (-20., 20.)];
    // The straight returns fit within 12 mm. The corner would need 16.71 mm.
    let job = a1_prism("0.8", &plate, 45., 0, &[("infill_anchor_max", "12")]);
    for layer in [3, 4] {
        let path = plane_moves(&job, layer, Role::Sparse);
        assert_eq!(path.windows(2).filter(|p| p[0].1 != p[1].0).count(), 1);
        assert!((sparse_length(&job, layer) - 268.653).abs() < 0.005);
    }
}

#[test]
fn narrow_a1_grid_phase_includes_raft_layers() {
    for raft in 1..=3 {
        let job = a1_strip_with_raft("0.8", 4.4055, false, 33., true, "10%", raft);
        assert_eq!(job.layers().len(), 20 + raft);
        for i in [3 + raft, 4 + raft] {
            let moves = plane_moves(&job, i, Role::Sparse);
            let (a, b) = moves
                .iter()
                .find(|(a, b)| (a[0] - b[0]).abs() > 2.)
                .unwrap();
            assert_eq!(b[0] > a[0], i % 2 == 1, "{raft} {i}");
        }
    }
}
