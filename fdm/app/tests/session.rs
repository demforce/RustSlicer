use orca_rust_core::{job::Settings, slice::Volume};
use orca_rust_desktop::Session;
#[path = "../../tests/support/mod.rs"]
mod support;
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
fn stl() -> Vec<u8> {
    encode_mesh(support::stock(2., true))
}
fn encode_mesh(mesh: orca_rust_core::mesh::Mesh) -> Vec<u8> {
    let mut out = vec![0; 80];
    out.extend((mesh.face_count() as u32).to_le_bytes());
    for face in mesh.triangles() {
        out.extend([0; 12]);
        for x in face.iter().flatten() {
            out.extend((*x as f32).to_le_bytes());
        }
        out.extend([0; 2]);
    }
    out
}
#[test]
fn replacing_or_moving_a_model_invalidates_the_prepared_export() {
    let mut session = Session::new(SETTINGS);
    assert!(session.prepare().is_err());
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    assert!(session.job().is_some());
    session.set_settings(Settings {
        position: [20., 20.],
        ..SETTINGS
    });
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.import(b"not an STL").is_err());
    assert!(session.mesh().is_none());
    assert!(session.job().is_none());
}

#[test]
fn changing_process_invalidates_preview_and_updates_paths() {
    use orca_rust_core::job::Role;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    let mut process = session.process();
    process.density = 25;
    process.walls = 2;
    session.set_process(process);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.job().unwrap().distance(Role::InnerWall) > 0.);
}

#[test]
fn profile_and_wall_updates_invalidate_preview_atomically() {
    use orca_rust_core::{profile::Profile, walls::Seam};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    let invalid = Profile::from_json(r#"{"wall_generator":"bad","layer_height":"0.1"}"#).unwrap();
    assert!(session.apply_profile(&invalid).is_err());
    for text in [
        r#"{"layer_height":0.6,"line_width":0.4}"#,
        r#"{"initial_layer_print_height":-1}"#,
        r#"{"wall_loops":0}"#,
    ] {
        assert!(
            session
                .apply_profile(&Profile::from_json(text).unwrap())
                .is_err()
        );
    }
    assert_eq!(session.settings().height, SETTINGS.height);
    assert!(session.job().is_some());
    let valid = Profile::from_json(
        r#"{"seam_position":"back","machine_start_gcode":"G28","retraction_length":["0.8"]}"#,
    )
    .unwrap();
    assert_eq!(
        session.apply_profile(&valid).unwrap(),
        ["machine_start_gcode"]
    );
    assert_eq!(session.walls().seam, Seam::Back);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let mut w = session.walls();
    w.seam = Seam::Random;
    session.set_walls(w);
    assert!(session.job().is_none());
}

#[test]
fn face_controls_invalidate_the_preview_and_preserve_profile_speed() {
    use orca_rust_core::{job::Role, profile::Profile};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(r#"{"top_surface_speed":"12"}"#).unwrap();
    session.apply_profile(&profile).unwrap();
    session.prepare().unwrap();
    let previous = session.job().unwrap().distance(Role::Top);
    let mut surface = session.surface();
    surface.top.density = 50.;
    session.set_surface(surface);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let job = session.job().unwrap();
    assert!(job.distance(Role::Top) > 0. && job.distance(Role::Top) < previous);
    assert!(
        job.simulation_gcode()
            .split(";TYPE:Top surface")
            .nth(1)
            .unwrap()
            .contains(" F720.")
    );
}

#[test]
fn changing_support_invalidates_preview_and_retains_imported_settings() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile =
        Profile::from_json(r#"{"enable_support":1,"support_speed":[34],"support_style":"snug"}"#)
            .unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    let mut options = session.support();
    assert!(options.enabled && options.snug);
    options.ironing = true;
    session.set_support(options);
    assert!(session.job().is_none());
    assert_eq!(session.support().speed, 34.);
    assert!(session.support().ironing);
    session.prepare().unwrap();
    options.iron_spacing = 0.25;
    session.set_support(options);
    assert!(session.job().is_none());
}

#[test]
fn tree_profile_round_trip_preserves_independent_organic_and_slim_settings() {
    use orca_rust_core::{profile::Profile, support::TreeStyle};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut profile = Profile::from_json(include_str!("../../examples/trees.json")).unwrap();
    profile.put("support_critical_regions_only", "1");
    profile.put("tree_support_branch_angle", "30");
    profile.put("tree_support_branch_angle_organic", "45");
    let restored = Profile::from_json(&profile.json()).unwrap();
    assert!(session.apply_profile(&restored).unwrap().is_empty());
    session.prepare().unwrap();
    let mut options = session.support();
    assert!(options.tree.enabled);
    assert_eq!(options.tree.style, TreeStyle::Organic);
    options.tree.style = TreeStyle::Slim;
    session.set_support(options);
    assert!(session.job().is_none());
    assert!(session.support().tree.critical_only);
    assert_eq!(session.support().tree.organic_angle, 45.);
    assert_eq!(session.support().tree.angle, 30.);
}

#[test]
fn raft_without_automatic_supports_invalidates_preview_on_edit() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/raft.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    let mut options = session.support();
    assert!(!options.enabled && options.raft_layers == 3);
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().layers().len(), 13);
    options.raft_layers = 0;
    session.set_support(options);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().layers().len(), 10);
}

#[test]
fn adhesion_and_final_height_edits_clear_preview() {
    use orca_rust_core::{job::Role, profile::Profile};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/adhesion.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    assert!(session.job().unwrap().distance(Role::Brim) > 0.);
    let mut a = session.adhesion();
    a.loops = 0;
    session.set_adhesion(a);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().distance(Role::Skirt), 0.);
    let mut heights = session.heights();
    heights.precise = Some(true);
    session.set_heights(heights);
    assert!(session.job().is_none());
    assert_eq!(session.adhesion(), a);
}

#[test]
fn dimensional_changes_clear_the_preview_and_preserve_profile_values() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/dimensions.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    let mut d = session.dimensions();
    assert_eq!(
        (d.contour, d.hole, d.foot, d.layers, d.density),
        (-0.05, 0.1, 0.15, 3, 75.)
    );
    assert!(d.follow_brim);
    d.hole = -0.1;
    session.set_dimensions(d);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_eq!(session.dimensions(), d);
}

#[test]
fn polyhole_profile_round_trips_and_invalidates_the_preview() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/polyholes.json")).unwrap();
    let copy = Profile::from_json(&profile.json()).unwrap();
    assert!(session.apply_profile(&copy).unwrap().is_empty());
    session.prepare().unwrap();
    let mut d = session.dimensions();
    assert!(d.polyholes.enabled && d.polyholes.twist && d.polyholes.threshold.percent);
    assert_eq!(
        (d.polyholes.threshold.value, d.polyholes.max_edges),
        (1., 10)
    );
    d.polyholes.twist = false;
    session.set_dimensions(d);
    assert!(session.job().is_none());
}

#[test]
fn slicing_and_output_controls_invalidate_the_preview() {
    use orca_rust_core::{profile::Profile, slicing::SlicingMode};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/slicing.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(session.dimensions().slicing.mode, SlicingMode::Regular);
    session.prepare().unwrap();
    let mut gcode = session.gcode();
    assert!(gcode.comments && gcode.relative && gcode.high_precision == Some(true));
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("G1 Z0.2124 ")
    );
    gcode.relative = false;
    session.set_gcode(gcode);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.job().unwrap().simulation_gcode().contains("M82 ;"));
    gcode.line_numbers = true;
    session.set_gcode(gcode);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .starts_with("N1 ; SIMULATION ONLY")
    );
    let mut dimensions = session.dimensions();
    dimensions.slicing.mode = SlicingMode::CloseHoles;
    session.set_dimensions(dimensions);
    assert!(session.job().is_none());
}

#[test]
fn travel_edits_clear_preview_and_keep_overrides() {
    use orca_rust_core::{profile::Profile, travel::Hop};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/retraction.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    let mut travel = session.travel();
    travel.order = orca_rust_core::travel::PrintOrder::Snake;
    travel.avoid_crossing = true;
    travel.max_detour.value = 25.;
    travel.max_detour.percent = true;
    assert!(travel.first.percent && travel.retraction.layer_change);
    assert_eq!(travel.retraction.kind, Hop::Slope);
    assert_eq!(travel.retraction.length, 0.8);
    assert!(!session.job().unwrap().layers()[0].retractions.is_empty());
    travel.retraction.length = 0.;
    session.set_travel(travel);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(
        session
            .job()
            .unwrap()
            .layers()
            .iter()
            .all(|l| l.retractions.is_empty())
    );
    assert_eq!(session.travel(), travel);
}

#[test]
fn wipe_profile_preview_and_firmware_conflict() {
    use orca_rust_core::{job::Role, profile::Profile};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/wipe.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    let mut travel = session.travel();
    assert!(travel.retraction.wipe.active());
    assert_eq!(travel.retraction.wipe.speed.resolve(travel.xy), 60.);
    assert!(session.job().unwrap().distance(Role::Wipe) > 0.);
    let invalid = Profile::from_json(r#"{"use_firmware_retraction":true,"wipe":true}"#).unwrap();
    assert!(session.apply_profile(&invalid).is_err());
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains(";WIPE_START")
    );
    travel.retraction.wipe.enabled = false;
    session.set_travel(travel);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().distance(Role::Wipe), 0.);
}

#[test]
fn wall_wipe_settings_invalidate_seam_preview() {
    use orca_rust_core::{job::Role, profile::Profile};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/loop_wipe.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    let mut opts = session.walls();
    assert!(opts.wipe_on_loops && opts.wipe_before_external_loop && opts.wipe_inward);
    assert_eq!(opts.wipe_inward_distance.resolve(0.4), 0.2);
    session.prepare().unwrap();
    assert!(session.job().unwrap().distance(Role::SeamExit) > 0.);
    opts.wipe_on_loops = false;
    session.set_walls(opts);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let job = session.job().unwrap();
    assert_eq!(job.distance(Role::SeamExit), 0.);
    assert!(job.distance(Role::SeamEntry) > 0.);
}

#[test]
fn conical_profile_validates_before_replacing_the_preview() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/conical.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    let mut d = session.dimensions();
    assert!(d.overhang.enabled);
    assert_eq!((d.overhang.angle, d.overhang.hole_area), (55., 16.));
    session.prepare().unwrap();
    for invalid in [
        r#"{"make_overhang_printable":2}"#,
        r#"{"make_overhang_printable_angle":90.1}"#,
        r#"{"make_overhang_printable_angle":-1}"#,
        r#"{"make_overhang_printable_hole_size":-1}"#,
    ] {
        assert!(
            session
                .apply_profile(&Profile::from_json(invalid).unwrap())
                .is_err()
        );
        assert_eq!(session.dimensions(), d);
        assert!(session.job().is_some());
    }
    d.overhang.angle = 40.;
    session.set_dimensions(d);
    assert!(session.job().is_none());
}

#[test]
fn internal_bridge_profile_and_editor_update_the_same_filter() {
    use orca_rust_core::{profile::Profile, surface::BridgeFilter};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/internal_bridges.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(session.surface().bridge.filter, BridgeFilter::Limited);
    session.prepare().unwrap();
    let invalid = Profile::from_json(r#"{"dont_filter_internal_bridges":"enabled"}"#).unwrap();
    assert!(session.apply_profile(&invalid).is_err());
    assert!(session.job().is_some());
    let mut surface = session.surface();
    assert_eq!(surface.bridge.filter, BridgeFilter::Limited);
    surface.bridge.filter = BridgeFilter::None;
    session.set_surface(surface);
    assert!(session.job().is_none());
    assert_eq!(session.surface().bridge.filter, BridgeFilter::None);
}

#[test]
fn rotation_edits_invalidate_preview_and_bad_profiles_preserve_applied_angles() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let p = Profile::from_json(include_str!("../../examples/rotations.json")).unwrap();
    assert!(session.apply_profile(&p).unwrap().is_empty());
    let mut active = *session.rotations();
    assert_eq!(active.solid.as_str(), "+15#2");
    assert_eq!(active.sparse.as_str(), "0,30,60,90");
    session.prepare().unwrap();
    let mut bad = p.clone();
    bad.put("solid_infill_rotate_template", "+30/0");
    assert!(session.apply_profile(&bad).is_err());
    assert_eq!(*session.rotations(), active);
    assert!(session.job().is_some());
    active.sparse = "+5".parse().unwrap();
    session.set_rotations(active);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_eq!(session.rotations().sparse.as_str(), "+5");
}

#[test]
fn combined_infill_uses_the_same_height_limit_in_the_profile_and_editor() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut p = Profile::from_json(include_str!("../../examples/combined_infill.json")).unwrap();
    assert!(session.apply_profile(&p).unwrap().is_empty());
    session.prepare().unwrap();
    let mut surface = session.surface();
    assert!(surface.combine);
    assert_eq!(surface.combine_height.resolve(0.4), 0.4);
    for key in ["-10%", "NaN", "invalid"] {
        p.put("infill_combination_max_layer_height", key);
        assert!(session.apply_profile(&p).is_err());
        assert!(session.job().is_some());
        assert_eq!(session.surface(), surface);
    }
    surface.combine_height.value = 75.;
    session.set_surface(surface);
    assert!(session.job().is_none());
}

#[test]
fn anchor_edits_invalidate_preview_and_invalid_lengths_preserve_it() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut p = Profile::from_json(include_str!("../../examples/anchors.json")).unwrap();
    assert!(session.apply_profile(&p).unwrap().is_empty());
    session.prepare().unwrap();
    let mut surface = session.surface();
    assert_eq!(surface.anchor.resolve(0.35), 1.4);
    assert_eq!(surface.anchor_max.resolve(0.35), 20.);
    for value in ["-10%", "NaN", "invalid"] {
        p.put("infill_anchor", value);
        assert!(session.apply_profile(&p).is_err());
        assert!(session.job().is_some());
        assert_eq!(session.surface(), surface);
    }
    surface.anchor.value = 0.;
    session.set_surface(surface);
    assert!(session.job().is_none());
}

#[test]
fn anchor_percentages_above_the_literal_limit_keep_their_units() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut profile = Profile::from_json(include_str!("../../examples/anchors.json")).unwrap();
    profile.put("infill_anchor", "1200%");
    profile.put("infill_anchor_max", "2400%");
    session.apply_profile(&profile).unwrap();
    session.prepare().unwrap();
    let surface = session.surface();
    assert_eq!(surface.anchor.resolve(0.5), 6.);
    assert_eq!(surface.anchor_max.resolve(0.5), 12.);
    profile.put("infill_anchor_max", "2400");
    assert!(session.apply_profile(&profile).is_err());
    assert_eq!(session.surface(), surface);
    assert!(session.job().is_some());
}

#[test]
fn multiline_profile_and_control_keep_the_preview_in_sync() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut profile = Profile::from_json(include_str!("../../examples/anchors.json")).unwrap();
    profile.put("fill_multiline", "2");
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(session.surface().multiline, 2);
    session.prepare().unwrap();
    let paired = session.job().unwrap().simulation_gcode();
    profile.put("fill_multiline", "11");
    assert!(session.apply_profile(&profile).is_err());
    assert_eq!(session.surface().multiline, 2);
    assert_eq!(session.job().unwrap().simulation_gcode(), paired);
    let mut settings = session.surface();
    settings.multiline = 1;
    session.set_surface(settings);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_ne!(session.job().unwrap().simulation_gcode(), paired);
}

#[test]
fn smoothing_profile_and_control_rebuild_the_preview() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut profile = Profile::from_json(include_str!("../../examples/anchors.json")).unwrap();
    profile.put("sparse_infill_pattern", "concentric");
    profile.put("sparse_infill_smooth_factor", "75%");
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(session.surface().smooth_factor, 75.);
    session.prepare().unwrap();
    let preview = session.job().unwrap().simulation_gcode();
    profile.put("sparse_infill_smooth_factor", "101%");
    assert!(session.apply_profile(&profile).is_err());
    assert!(session.job().is_some());
    let mut surface = session.surface();
    surface.smooth_factor = 0.;
    session.set_surface(surface);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_ne!(session.job().unwrap().simulation_gcode(), preview);
}

#[test]
fn plane_profile_and_fill_order_rebuild_the_preview_around_the_hole() {
    use orca_rust_core::{
        job::Infill,
        profile::Profile,
        surface::{Center, Order, Pattern, Plane},
    };
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut profile = Profile::from_json(include_str!("../../examples/plane_paths.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(session.process().pattern, Infill::Plane(Plane::Hilbert));
    let mut surface = session.surface();
    assert_eq!(surface.center, Center::Model);
    assert_eq!(surface.top.pattern, Pattern::Plane(Plane::Archimedean));
    assert_eq!(surface.bottom.pattern, Pattern::Plane(Plane::Octagram));
    session.prepare().unwrap();
    let previous = session.job().unwrap().simulation_gcode();
    profile.put("center_of_surface_pattern", "invalid");
    assert!(session.apply_profile(&profile).is_err());
    assert!(session.job().is_some());
    surface.top.order = Order::Inward;
    session.set_surface(surface);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_ne!(session.job().unwrap().simulation_gcode(), previous);
}

#[test]
fn changing_per_body_infill_updates_the_preview() {
    use orca_rust_core::{job::Role, profile::Profile};
    let mut session = Session::new(SETTINGS);
    let cube = support::stock(2., false);
    let mut faces = cube.triangles().to_vec();
    faces.extend(
        cube.triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x + 11.25, y, z])),
    );
    session
        .import(&encode_mesh(support::from_faces(faces)))
        .unwrap();
    assert!(!session.surface().separated_infills);
    let profile =
        Profile::from_json(include_str!("../../examples/separated_infills.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert!(session.surface().separated_infills);
    session.prepare().unwrap();
    let distance = session.job().unwrap().distance(Role::Sparse);
    assert!(distance > 0.);
    let invalid = Profile::from_json(r#"{"separated_infills":"bad"}"#).unwrap();
    assert!(session.apply_profile(&invalid).is_err());
    assert!(session.job().is_some() && session.surface().separated_infills);
    let mut surface = session.surface();
    surface.separated_infills = false;
    session.set_surface(surface);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_ne!(session.job().unwrap().distance(Role::Sparse), distance);
}

#[test]
fn gyroid_z_bias_rebuilds_preview_and_only_affects_gyroid() {
    use orca_rust_core::{
        job::{Infill, Role},
        profile::Profile,
    };
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(2., false)))
        .unwrap();
    let profile = Profile::from_json(include_str!("../../examples/gyroid.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(session.process().pattern, Infill::Gyroid);
    assert!(!session.surface().gyroid_optimized);
    session.prepare().unwrap();
    let first = session.job().unwrap().distance(Role::Sparse);
    let mut surface = session.surface();
    surface.gyroid_optimized = true;
    session.set_surface(surface);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_ne!(session.job().unwrap().distance(Role::Sparse), first);
    for pattern in [Infill::SchwarzD, Infill::FischerKoch] {
        let mut p = session.process();
        p.pattern = pattern;
        session.set_process(p);
        assert!(session.job().is_none());
        session.prepare().unwrap();
        assert!(session.job().unwrap().distance(Role::Sparse) > 0.);
    }
}

#[test]
fn periodic_infill_controls_rebuild_the_preview() {
    use orca_rust_core::{
        job::{Infill, Role},
        profile::Profile,
    };
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(4., false)))
        .unwrap();
    let mut p = Profile::from_json(include_str!("../../examples/honeycomb.json")).unwrap();
    for (name, pattern) in [
        ("crosshatch", Infill::CrossHatch),
        ("3dhoneycomb", Infill::Honeycomb3D),
        ("honeycomb", Infill::Honeycomb),
        ("lateral-lattice", Infill::LateralLattice),
        ("lateral-honeycomb", Infill::LateralHoneycomb),
    ] {
        p.put("sparse_infill_pattern", name);
        assert!(session.apply_profile(&p).unwrap().is_empty());
        assert_eq!(session.process().pattern, pattern);
        session.prepare().unwrap();
        let initial = session.job().unwrap().distance(Role::Sparse);
        assert!(initial > 0.);
        let mut s = session.surface();
        match pattern {
            Infill::Honeycomb3D => s.infill_complete_top = true,
            Infill::Honeycomb | Infill::CrossHatch => s.smooth_factor = 65.,
            Infill::LateralLattice => s.lateral_lattice_angles = [-75., 30.],
            Infill::LateralHoneycomb => s.infill_overhang_angle = 15.,
            _ => unreachable!(),
        }
        session.set_surface(s);
        assert!(session.job().is_none());
        session.prepare().unwrap();
        assert_ne!(session.job().unwrap().distance(Role::Sparse), initial);
    }
}

#[test]
fn locked_zag_controls_validate_before_replacing_a_preview() {
    use orca_rust_core::{
        job::{Infill, Role},
        profile::Profile,
    };
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(2., false)))
        .unwrap();
    let mut profile = Profile::from_json(include_str!("../../examples/lockedzag.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(session.process().pattern, Infill::LockedZag);
    session.prepare().unwrap();
    let before = session.job().unwrap().distance(Role::Sparse);
    profile.put("skin_infill_line_width", "0.1");
    assert!(session.apply_profile(&profile).is_err());
    assert_eq!(session.job().unwrap().distance(Role::Sparse), before);
    let mut surface = session.surface();
    assert_eq!(surface.zag.shift, 0.4);
    surface.zag.skin_depth = 1.;
    surface.zag.lock_depth = 0.25;
    surface.zag.skin.density = 40.;
    surface.zag.skeleton.width.value = 120.;
    session.set_surface(surface);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_ne!(session.job().unwrap().distance(Role::Sparse), before);
    for pattern in [Infill::ZigZag, Infill::CrossZag, Infill::Line] {
        let mut p = session.process();
        p.pattern = pattern;
        session.set_process(p);
        assert!(session.job().is_none());
        session.prepare().unwrap();
        assert!(session.job().unwrap().distance(Role::Sparse) > 0.);
    }
}

#[test]
fn cubic_profile_and_switch_rebuild_the_octree() {
    use orca_rust_core::{
        job::{Infill, Role},
        profile::Profile,
    };
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(20., false)))
        .unwrap();
    let mut p = Profile::from_json(include_str!("../../examples/adaptivecubic.json")).unwrap();
    p.put("sparse_infill_density", "40%");
    assert!(session.apply_profile(&p).unwrap().is_empty());
    assert_eq!(session.process().pattern, Infill::AdaptiveCubic);
    session.prepare().unwrap();
    let first = session.job().unwrap().distance(Role::Sparse);
    let mut process = session.process();
    process.pattern = Infill::SupportCubic;
    session.set_process(process);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let second = session.job().unwrap().distance(Role::Sparse);
    assert!(second > 0. && second < first);
}

#[test]
fn lightning_profile_checks_all_angles_and_rebuilds_branches() {
    use orca_rust_core::{
        job::{Infill, Role},
        profile::Profile,
    };
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(2., false)))
        .unwrap();
    let mut p = Profile::from_json(include_str!("../../examples/lightning.json")).unwrap();
    p.put("lightning_overhang_angle", "45");
    p.put("lightning_prune_angle", "5");
    p.put("lightning_straightening_angle", "85");
    assert!(session.apply_profile(&p).unwrap().is_empty());
    assert_eq!(session.process().pattern, Infill::Lightning);
    let mut s = session.surface();
    assert_eq!(s.lightning.overhang, 45.);
    assert_eq!(s.lightning.prune, 5.);
    assert_eq!(s.lightning.straightening, 85.);
    session.prepare().unwrap();
    let length = session.job().unwrap().distance(Role::Sparse);
    for name in ["overhang", "prune", "straightening"] {
        for value in ["4.99", "85.01", "NaN"] {
            let mut bad = p.clone();
            bad.put(&format!("lightning_{name}_angle"), value);
            assert!(session.apply_profile(&bad).is_err());
            assert_eq!(session.job().unwrap().distance(Role::Sparse), length);
        }
    }
    s.lightning.prune = 85.;
    session.set_surface(s);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.job().unwrap().distance(Role::Sparse) < length);
}

#[test]
fn adaptive_density_profile_validates_modes_and_rebuilds_preview() {
    use orca_rust_core::{
        job::Role,
        profile::Profile,
        surface::{DensityMode, Gradient},
    };
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(2., false)))
        .unwrap();
    let mut p = Profile::from_json(include_str!("../../examples/adaptive_density.json")).unwrap();
    p.put("adaptive_infill_gradient", "exponential");
    p.put("adaptive_infill_interior_density", "1%");
    assert!(session.apply_profile(&p).unwrap().is_empty());
    let mut s = session.surface();
    assert_eq!(s.adaptive.mode, DensityMode::DistanceWarp);
    assert_eq!(s.adaptive.gradient, Gradient::Exponential);
    assert_eq!(s.adaptive.interior, 1.);
    session.prepare().unwrap();
    let length = session.job().unwrap().distance(Role::Sparse);
    for (key, value) in [
        ("mode", "normal"),
        ("gradient", "logarithmic"),
        ("interior_density", "0.99%"),
        ("interior_density", "100.1%"),
        ("interior_density", "NaN"),
    ] {
        let mut bad = p.clone();
        bad.put(&format!("adaptive_infill_{key}"), value);
        assert!(session.apply_profile(&bad).is_err());
        assert_eq!(session.job().unwrap().distance(Role::Sparse), length);
    }
    s.adaptive.interior = 100.;
    session.set_surface(s);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.job().unwrap().distance(Role::Sparse) > length);

    let legacy = Profile::from_json(
        r#"{
        "tpms_adaptive":"normal_x","tpms_interior_density":"10.5%",
        "tpms_adaptive_gradient":"quadratic","adaptive_infill_mode":"normal_y"
    }"#,
    )
    .unwrap();
    assert!(session.apply_profile(&legacy).unwrap().is_empty());
    let s = session.surface();
    assert_eq!(s.adaptive.mode, DensityMode::NormalY);
    assert_eq!(s.adaptive.gradient, Gradient::Quadratic);
    assert_eq!(s.adaptive.interior, 10.5);
}

#[test]
fn vase_settings_invalidate_preview_without_losing_normal_shells() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile=orca_rust_core::profile::Profile::from_json(r#"{"spiral_mode":"1","wall_loops":3,"sparse_infill_density":"25%","spiral_mode_max_xy_smoothing":"150%"}"#).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    let mut vase = session.vase();
    assert!(vase.enabled && vase.distance.percent);
    assert_eq!(vase.distance.value, 150.);
    session.prepare().unwrap();
    assert!(
        session.job().unwrap().layers()[4]
            .moves
            .iter()
            .any(|m| m.spiral.is_some())
    );
    vase.enabled = false;
    session.set_vase(vase);
    assert!(session.job().is_none());
    assert_eq!(session.process().walls, 3);
    assert_eq!(session.process().density, 25);
    session.prepare().unwrap();
    assert!(
        session.job().unwrap().layers()[4]
            .moves
            .iter()
            .all(|m| m.spiral.is_none())
    );
}

#[test]
fn changing_arc_mode_rebuilds_export_and_rejects_bad_profiles() {
    use orca_rust_core::{job::gcode::ArcFitting, profile::Profile};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let options = Profile::from_json(r#"{"enable_arc_fitting":"sparse_infill","sparse_infill_pattern":"gyroid","sparse_infill_density":"30%","minimum_sparse_infill_area":0,"top_shell_layers":0,"bottom_shell_layers":0}"#).unwrap();
    assert!(session.apply_profile(&options).unwrap().is_empty());
    assert_eq!(session.gcode().arcs, ArcFitting::Sparse);
    session.prepare().unwrap();
    let code = session.job().unwrap().simulation_gcode();
    assert!(code.contains("\nG3 ") || code.contains("\nG2 "));
    let bad = Profile::from_json(r#"{"enable_arc_fitting":"bad"}"#).unwrap();
    assert!(session.apply_profile(&bad).is_err());
    assert!(session.job().is_some());
    let mut gcode = session.gcode();
    gcode.arcs = ArcFitting::Disabled;
    session.set_gcode(gcode);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let code = session.job().unwrap().simulation_gcode();
    assert!(!code.contains("\nG3 ") && !code.contains("\nG2 "));
}

#[test]
fn changes_to_firmware_commands_invalidate_the_export() {
    use orca_rust_core::{dynamics::Flavor, profile::Profile};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    assert!(!session.dynamics().enabled);
    let profile = Profile::from_json(include_str!("../../examples/dynamics.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    let mut cfg = session.dynamics();
    assert_eq!(cfg.flavor, Flavor::Marlin2);
    session.prepare().unwrap();
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("M204 P310")
    );
    let bad = Profile::from_json(r#"{"machine_max_jerk_x":[-1,4]}"#).unwrap();
    assert!(session.apply_profile(&bad).is_err());
    assert!(session.job().is_some());
    assert_eq!(session.dynamics(), cfg);
    cfg.flavor = Flavor::Klipper;
    session.set_dynamics(cfg);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let code = session.job().unwrap().simulation_gcode();
    assert!(code.contains("SET_VELOCITY_LIMIT ACCEL=310") && !code.contains("M204 "));
}

#[test]
fn flow_calibration_is_transactional_and_invalidates_the_job() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(2., false)))
        .unwrap();
    let profile = Profile::from_json(include_str!("../../examples/flow.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    let code = session.job().unwrap().simulation_gcode();
    assert!(code.contains("Old Flow Value") && code.contains("M900"));
    let bad = Profile::from_json(r#"{"small_area_infill_flow_compensation_model":["0,0","0,1"]}"#)
        .unwrap();
    assert!(session.apply_profile(&bad).is_err());
    assert!(session.job().is_some());
    let mut small = session.small_area().clone();
    let mut pressure = session.pressure().clone();
    assert!(small.enabled && pressure.enabled && pressure.adaptive);
    small.enabled = false;
    pressure.enabled = false;
    session.set_flow_controls(small, pressure);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let code = session.job().unwrap().simulation_gcode();
    assert!(!code.contains("Old Flow Value") && !code.contains("M900"));
}

#[test]
fn cooling_profile_is_transactional_and_can_be_switched_off() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(2., false)))
        .unwrap();
    assert!(!session.cooling().enabled);
    let profile = Profile::from_json(include_str!("../../examples/cooling.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("M106 S252")
    );
    let bad = Profile::from_json(r#"{"overhang_fan_threshold":"101%"}"#).unwrap();
    assert!(session.apply_profile(&bad).is_err());
    let mut c = session.cooling();
    assert!(c.enabled && session.job().is_some());
    c.enabled = false;
    session.set_cooling(c);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(!session.job().unwrap().simulation_gcode().contains("M106"));
}

#[test]
fn fan_timing_profile_and_controls_reschedule_the_simulation() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(2., false)))
        .unwrap();
    let profile = Profile::from_json(include_str!("../../examples/fan_timing.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    let mut c = session.cooling();
    assert!(c.enabled && !c.overhangs_only);
    assert_eq!((c.advance, c.kickstart), (0.2, 0.2));
    session.prepare().unwrap();
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("M106 S255")
    );
    c.kickstart = 0.;
    session.set_cooling(c);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let code = session.job().unwrap().simulation_gcode();
    assert!(code.contains("M106 S102") && !code.contains("M106 S255"));
}

#[test]
fn wall_speed_and_smoothing_controls_rebuild_the_export() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(2., false)))
        .unwrap();
    let profile = Profile::from_json(include_str!("../../examples/rates.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    let mut cfg = session.rates();
    assert!(cfg.resonance && cfg.slope == 10.);
    session.prepare().unwrap();
    let original = session.job().unwrap().simulation_gcode();
    cfg.slope = 0.;
    session.set_rates(cfg);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let plain = session.job().unwrap().simulation_gcode();
    assert!(plain.len() < original.len() && plain.contains(" F7200.000 ; Outer wall"));
}

#[test]
fn material_profile_preserves_the_job_on_error_and_updates_cost_on_edit() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(2., false)))
        .unwrap();
    let profile = Profile::from_json(include_str!("../../examples/material.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    let usage = session.job().unwrap().usage();
    assert!(usage.cost > 0.);
    let bad = Profile::from_json(r#"{"filament_shrink":"0%"}"#).unwrap();
    assert!(session.apply_profile(&bad).is_err());
    assert_eq!(session.job().unwrap().usage(), usage);
    let mut cfg = session.material();
    assert_eq!((cfg.xy, cfg.z), (96., 95.));
    cfg.price *= 2.;
    session.set_material(cfg, session.filament_diameter());
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().usage().cost, usage.cost * 2.);
}

#[test]
fn solid_layer_edits_invalidate_only_after_a_valid_change() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut profile = Profile::from_json(include_str!("../../examples/solid_layers.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(session.extra_solid().as_str(), "5#2");
    session.prepare().unwrap();
    profile.put("extra_solid_infills", "2,bad");
    assert!(session.apply_profile(&profile).is_err());
    session.set_extra_solid("5#2".parse().unwrap());
    assert!(session.job().is_some());
    session.set_extra_solid("2,6#2".parse().unwrap());
    assert!(session.job().is_none());
    assert!(session.extra_solid().contains(7));
}

#[test]
fn vertical_shell_mode_applies_from_json_and_invalidates_the_preview() {
    use orca_rust_core::{profile::Profile, surface::VerticalShell};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    assert_eq!(session.surface().vertical_shell, VerticalShell::All);
    let profile = Profile::from_json(include_str!("../../examples/vertical_shells.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(session.surface().vertical_shell, VerticalShell::Moderate);
    session.prepare().unwrap();
    let mut surface = session.surface();
    surface.vertical_shell = VerticalShell::Critical;
    session.set_surface(surface);
    assert!(session.job().is_none());
    assert_eq!(session.surface(), surface);
}

#[test]
fn temperature_profile_and_plate_switch_invalidate_only_on_success() {
    use orca_rust_core::{profile::Profile, temperature::Plate};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/temperature.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    let bad = Profile::from_json(r#"{"hot_plate_temp_initial_layer":301}"#).unwrap();
    assert!(session.apply_profile(&bad).is_err());
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("M190 S71")
    );
    let mut config = session.temperature();
    config.plate = Plate::Engineering;
    session.set_temperature(config);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("M190 S45")
    );
    config.enabled = false;
    session.set_temperature(config);
    session.prepare().unwrap();
    assert!(!session.job().unwrap().simulation_gcode().contains("M190"));
}

#[test]
fn counterbore_profile_accepts_legacy_spelling_and_edits_invalidate_preview() {
    use orca_rust_core::{profile::Profile, surface::Counterbore};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let legacy = Profile::from_json(r#"{"counterbole_hole_bridging":"partiallybridge"}"#).unwrap();
    assert!(session.apply_profile(&legacy).unwrap().is_empty());
    assert_eq!(session.surface().external.counterbore, Counterbore::Partial);
    let both = Profile::from_json(
        r#"{"counterbole_hole_bridging":"none","counterbore_hole_bridging":"sacrificiallayer"}"#,
    )
    .unwrap();
    assert!(session.apply_profile(&both).unwrap().is_empty());
    session.prepare().unwrap();
    let mut invalid = both.clone();
    invalid.put("counterbore_hole_bridging", "partial");
    assert!(session.apply_profile(&invalid).is_err());
    assert!(session.job().is_some());
    let mut surface = session.surface();
    assert_eq!(surface.external.counterbore, Counterbore::Sacrificial);
    surface.external.counterbore = Counterbore::None;
    session.set_surface(surface);
    assert!(session.job().is_none());
}

#[test]
fn placement_edits_use_original_mesh_and_invalidate_export() {
    use orca_rust_core::mesh::Pose;
    let mut session = Session::new(SETTINGS);
    let pose = Pose {
        instance_z: 30.,
        ..Default::default()
    };
    assert!(session.set_pose(pose).is_err());
    session.import(&stl()).unwrap();
    let original = session.mesh().unwrap().triangles().to_vec();
    session.set_pose(pose).unwrap();
    let rotated = session.mesh().unwrap().triangles().to_vec();
    assert_ne!(rotated, original);
    session.prepare().unwrap();
    assert!(
        session
            .set_pose(Pose {
                instance_z: f64::NAN,
                ..pose
            })
            .is_err()
    );
    assert_eq!(session.pose(), pose);
    assert!(session.job().is_some());
    session
        .set_pose(Pose {
            object: [90., 0., 0.],
            instance_z: 0.,
        })
        .unwrap();
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().layers().len(), 40);
    session.set_pose(pose).unwrap();
    assert_eq!(session.mesh().unwrap().triangles(), rotated);
    session.import(&stl()).unwrap();
    assert_eq!(session.pose(), Pose::default());
    assert_eq!(session.mesh().unwrap().triangles(), original);
}

#[test]
fn precise_seams_follow_pose_changes_and_clear_on_import() {
    use orca_rust_core::mesh::{Pose, SeamBox, SeamTarget};
    let mut session = Session::new(SETTINGS);
    let b = SeamBox {
        min: [2., 7., 0.],
        max: [5., 9., 2.],
        target: SeamTarget::Center,
    };
    assert!(session.set_seam_boxes(&[b]).is_err());
    session.import(&stl()).unwrap();
    session
        .set_pose(Pose {
            instance_z: 90.,
            ..Default::default()
        })
        .unwrap();
    session.prepare().unwrap();
    session.set_seam_boxes(&[b]).unwrap();
    assert!(session.job().is_none());
    assert_eq!(
        session.mesh().unwrap().seam_boxes().next().unwrap().1[0],
        [1., 2., 0.]
    );
    session.prepare().unwrap();
    assert!(
        session
            .set_seam_boxes(&[SeamBox { max: b.min, ..b }])
            .is_err()
    );
    assert!(session.job().is_some());
    session.set_pose(Pose::default()).unwrap();
    assert_eq!(
        session.mesh().unwrap().seam_boxes().next().unwrap().1[0],
        b.min
    );
    session.import(&stl()).unwrap();
    assert_eq!(session.mesh().unwrap().seam_boxes().len(), 0);
}

#[test]
fn painting_updates_both_meshes_and_invalidates_only_successful_edits() {
    use orca_rust_core::mesh::{Pose, SeamPaint};
    let mut session = Session::new(SETTINGS);
    assert!(session.paint_face(0, SeamPaint::Enforced).is_err());
    session.import(&stl()).unwrap();
    session
        .set_pose(Pose {
            instance_z: 30.,
            ..Default::default()
        })
        .unwrap();
    session.prepare().unwrap();
    assert!(session.set_seam_paint(vec![SeamPaint::Blocked]).is_err());
    assert!(session.paint_face(999, SeamPaint::Enforced).is_err());
    session.paint_face(0, SeamPaint::Clear).unwrap();
    assert!(session.job().is_some());
    session.paint_face(0, SeamPaint::Enforced).unwrap();
    assert!(session.job().is_none());
    for mesh in [session.mesh(), session.source_mesh()] {
        assert_eq!(mesh.unwrap().seam_paint()[0], SeamPaint::Enforced);
    }
    session.set_pose(Pose::default()).unwrap();
    session.prepare().unwrap();
    session.set_seam_paint(Vec::new()).unwrap();
    assert!(session.job().is_none());
    assert!(session.mesh().unwrap().seam_paint().is_empty());
}

#[test]
fn split_paint_follows_placement_and_undo_restores_the_original() {
    use orca_rust_core::mesh::{Pose, SeamBrush, SeamPaint};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    let mesh = session.source_mesh().unwrap();
    let empty = mesh.seam_map().clone();
    let edit = mesh
        .paint_stroke(
            SeamBrush {
                from: [4., 1.],
                to: [4., 1.],
                radius: 0.65,
                color: SeamPaint::Blocked,
            },
            [0, 1],
            |[x, _, z]| [x, z],
            |_, _| true,
        )
        .unwrap()
        .unwrap();
    session.set_seam_paint(edit.clone()).unwrap();
    assert!(session.job().is_none());
    session
        .set_pose(Pose {
            instance_z: 30.,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(session.mesh().unwrap().seam_map(), &edit);
    session.prepare().unwrap();
    session.set_seam_paint(empty.clone()).unwrap();
    assert!(session.job().is_none());
    for mesh in [session.mesh(), session.source_mesh()] {
        assert_eq!(mesh.unwrap().seam_map(), &empty);
    }
}

#[test]
fn orca_archive_recovers_placement_paint_and_modifier_without_changing_the_profile() {
    use orca_rust_core::{
        mesh::{SeamPaint, SeamTarget},
        profile::Profile,
    };
    let mut settings = SETTINGS;
    settings.volume.x = 220.;
    settings.volume.y = 220.;
    let mut session = Session::new(settings);
    let profile = Profile::from_json(include_str!("../../examples/seams.json")).unwrap();
    session.apply_profile(&profile).unwrap();
    let data = include_bytes!("../../examples/seams.3mf");
    session.import(data).unwrap();
    assert_eq!(session.settings().position, [100., 100.]);
    assert!((session.pose().instance_z - 30.).abs() < 1e-5);
    assert_eq!(session.process().walls, 1);
    let mesh = session.mesh().unwrap();
    assert_eq!(mesh.face_count(), 12);
    assert_eq!(mesh.seam_map().split_faces().collect::<Vec<_>>(), [0, 1]);
    let (spec, _) = mesh.seam_boxes().next().unwrap();
    assert_eq!(spec.target, SeamTarget::Center);
    assert_eq!(spec.min, [-1., 3., 1.]);
    session.prepare().unwrap();
    let job = session.job().unwrap();
    assert_eq!(job.layers().len(), 10);
    for (i, l) in job.layers().iter().enumerate() {
        let [x, y] = l.moves.iter().find(|m| m.seam).unwrap().from;
        if i < 5 {
            assert!(y < 97.);
        } else {
            assert!((x - 98.1).hypot(y - 103.290897) < 1e-5);
        }
    }
    session.paint_face(0, SeamPaint::Clear).unwrap();
    assert!(session.job().is_none());
    session.set_pose(Default::default()).unwrap();
    assert_eq!(
        session.mesh().unwrap().seam_map().uniform(0),
        Some(SeamPaint::Clear)
    );
    assert_eq!(session.mesh().unwrap().seam_boxes().count(), 1);
    assert!(session.import(&data[..80]).is_err());
    assert!(session.mesh().is_none());
}

#[test]
fn export_3mf_uses_applied_edits_without_overwriting_or_clearing_preview() {
    use orca_rust_core::mesh::{Pose, SeamBox, SeamPaint, SeamTarget};
    let dir = std::env::temp_dir().join(format!("rustslicer-3mf-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("session.3mf");
    let mut s = Session::new(SETTINGS);
    assert!(s.save_3mf(&file).is_err());
    assert!(!file.exists());
    s.import(&stl()).unwrap();
    let pose = Pose {
        object: [0., 0., 37.5],
        instance_z: -19.25,
    };
    s.set_pose(pose).unwrap();
    s.paint_face(5, SeamPaint::Blocked).unwrap();
    let spec = SeamBox {
        min: [3., 7., 0.],
        max: [5., 10., 2.],
        target: SeamTarget::Right,
    };
    s.set_seam_boxes(&[spec]).unwrap();
    s.prepare().unwrap();
    let expected = s.job().unwrap().simulation_gcode();
    assert!(s.save_3mf(&dir.join("out.stl")).is_err());
    s.save_3mf(&file).unwrap();
    assert!(s.job().is_some());
    let saved = std::fs::read(&file).unwrap();
    s.paint_face(5, SeamPaint::Clear).unwrap();
    assert!(s.save_3mf(&file).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), saved);
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    s.import(&saved).unwrap();
    assert_eq!(s.pose(), pose);
    let source = s.source_mesh().unwrap();
    assert_eq!(source.seam_boxes().next().unwrap().0, spec);
    assert_eq!(source.seam_map().uniform(5), Some(SeamPaint::Blocked));
    s.prepare().unwrap();
    assert_eq!(s.job().unwrap().simulation_gcode(), expected);
}

#[test]
fn bed_profiles_update_the_origin_and_reset_when_removed() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    let invalid = Profile::from_json(r#"{"printable_area":["13x10"]}"#).unwrap();
    assert!(session.apply_profile(&invalid).is_err());
    assert!(session.job().is_some());
    let profile = Profile::from_json(include_str!("../../examples/bed.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert!(session.job().is_none());
    assert_eq!(session.centered_position(), Some([-4.; 2]));
    assert!(session.bed().exclusion().is_some());
    assert_eq!(session.settings().volume.z, 180.);
    session.apply_profile(&Profile::default()).unwrap();
    assert_eq!(session.centered_position(), Some([46.; 2]));
    assert!(session.bed().exclusion().is_none());
    assert_eq!(session.settings().volume.z, 100.);
}

#[test]
fn collision_profile_invalidates_the_job_and_exposes_active_z_ranges() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    let mut profile = Profile::default();
    profile.put("bed_exclude_volumes", "0.1..0.2;10x10,11x10,11x11,10x11");
    session.apply_profile(&profile).unwrap();
    assert!(session.job().is_none());
    assert!(session.bed().collisions()[0].active(0., 0.2));
    assert!(!session.bed().collisions()[0].active(0.4, 0.6));
    assert!(session.prepare().unwrap_err().contains("collisione"));
    session.apply_profile(&Profile::default()).unwrap();
    session.prepare().unwrap();
    assert!(session.bed().collisions().is_empty());
}

#[test]
fn object_label_uses_file_name_and_invalidates_export() {
    let mut session = Session::new(SETTINGS);
    session
        .import_file(&stl(), std::path::Path::new("/private/folder/hinge.stl"))
        .unwrap();
    session.prepare().unwrap();
    let mut gcode = session.gcode();
    gcode.label_objects = true;
    session.set_gcode(gcode);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let code = session.job().unwrap().simulation_gcode();
    assert!(code.contains("; printing object hinge.stl id:0 copy 0"));
    assert!(!code.contains("private"));
}

#[test]
fn preferred_orientation_applies_to_future_stl_only() {
    use orca_rust_core::{mesh::Pose, profile::Profile};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session
        .apply_profile(&Profile::from_json(include_str!("../../examples/reach.json")).unwrap())
        .unwrap();
    assert_eq!(session.pose(), Pose::default());
    session.import(&stl()).unwrap();
    assert_eq!(session.pose().object, [0., 0., 30.]);
    assert_eq!(session.pose().instance_z, 0.);
    let center = session.centered_position().unwrap();
    assert!((center[0] - 76.).abs() < 1e-6 && (center[1] - 86.).abs() < 1e-6);
    let model = support::stock(2., false);
    let pose = Pose {
        object: [0., 0., 15.],
        instance_z: 25.,
    };
    let data = model.to_3mf(pose, [21., 32.]).unwrap();
    session.import(&data).unwrap();
    assert_eq!(session.pose(), pose);
    session.prepare().unwrap();
    session.set_preferred_orientation(-20.);
    assert!(session.job().is_some());
    session.import(&stl()).unwrap();
    assert_eq!(session.pose().object[2], -20.);
    session.apply_profile(&Profile::default()).unwrap();
    assert_eq!(session.preferred_orientation(), 0.);
    assert!(session.bed().extruder_area().is_none());
    assert_eq!(session.gcode().extruder_offset, [0.; 2]);
}

#[test]
fn probe_changes_invalidate_preview_after_successful_apply() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/bed_mesh.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    let plan = session.job().unwrap().bed_mesh().unwrap();
    assert_eq!(plan.min, [5.; 2]);
    assert_eq!(plan.max, [24.; 2]);
    assert_eq!(plan.count, [6, 5]);
    let invalid = Profile::from_json(r#"{"bed_mesh_probe_distance":"-1,2"}"#).unwrap();
    assert!(session.apply_profile(&invalid).is_err());
    assert_eq!(session.job().unwrap().bed_mesh(), Some(plan));
    let mut cfg = session.probing();
    cfg.enabled = false;
    session.set_probing(cfg);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.job().unwrap().bed_mesh().is_none());
}

#[test]
fn automatic_bridge_speed_updates_after_editing_the_flow_model() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::stock(2., false)))
        .unwrap();
    let profile = Profile::from_json(include_str!("../../examples/volumetric.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    let (mut cfg, limit) = session.volumetric();
    assert!(cfg.adaptive && limit == 4.);
    session.prepare().unwrap();
    let original = session.job().unwrap().simulation_gcode();
    assert!(original.contains(";TYPE:Internal Bridge"));
    cfg.adaptive = false;
    session.set_volumetric(cfg, limit);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    let fixed = session.job().unwrap().simulation_gcode();
    assert_ne!(original, fixed);
    assert!(fixed.contains(" F1909.859"));
}

#[test]
fn bed_load_preview_and_export_follow_session_limits() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/bed_load.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    let job = session.job().unwrap();
    assert_eq!(job.layer_load(0).unwrap().acceleration_y, 1800.);
    let second = job.layer_load(1).unwrap();
    assert!(second.previous_g > 0. && second.acceleration_y < 1500.);
    assert!(job.simulation_gcode().contains("M201 Y1800\n"));
    let mut dynamics = session.dynamics();
    dynamics.load.max_printed_mass = second.previous_g;
    session.set_dynamics(dynamics);
    assert!(session.job().is_none());
    assert!(
        session
            .prepare()
            .unwrap_err()
            .contains("machine_max_printed_mass")
    );
    assert!(session.job().is_none());
    dynamics.load.max_printed_mass = 0.;
    session.set_dynamics(dynamics);
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().layer_load(1), Some(second));
}

#[test]
fn layer_fan_follows_profile_and_desktop_edits() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile = Profile::from_json(include_str!("../../examples/auxiliary.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("M106 P2 S31.875")
    );
    let mut fan = session.cooling();
    fan.auxiliary_first_speed = 40.;
    session.set_cooling(fan);
    assert!(session.job().is_none());
    session.set_filament_vendor("Bambu Lab");
    session.prepare().unwrap();
    assert_eq!(session.filament_vendor(), "Bambu Lab");
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("true 0.4\nM106 P2 S102\n")
    );
    let mut temperature = session.temperature();
    temperature.chamber_minimum = 36;
    session.set_temperature(temperature);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(
        !session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("M106 P2")
    );
}

#[test]
fn role_changes_follow_pressure_edits_and_report_preparation_errors() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut profile = Profile::from_json(include_str!("../../examples/roles.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("M900 K0.03\n")
    );
    let mut pressure = session.pressure().clone();
    pressure.value = 0.08;
    session.set_flow_controls(session.small_area().clone(), pressure);
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(
        session
            .job()
            .unwrap()
            .simulation_gcode()
            .contains("M900 K0.06\n")
    );
    profile.put("process_change_extrusion_role_gcode", "M900 K{1/0}");
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    let err = session.prepare().unwrap_err();
    assert!(err.contains("process_change_extrusion_role_gcode"));
    assert!(session.job().is_none());
}

#[test]
fn material_details_follow_the_applied_profile_and_reject_invalid_updates() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut p = Profile::from_json(include_str!("../../examples/identity.json")).unwrap();
    assert!(session.apply_profile(&p).unwrap().is_empty());
    assert_eq!(session.profile_details().hardness(), 55);
    assert_eq!(session.profile_details().colour(), Some("#287FC6"));
    session.prepare().unwrap();
    p.put("nozzle_hrc", "501");
    assert!(session.apply_profile(&p).is_err());
    assert!(session.job().is_some());
    assert_eq!(session.profile_details().hardness(), 55);
    p.put("nozzle_hrc", "20");
    assert!(session.apply_profile(&p).unwrap().is_empty());
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(session.job().unwrap().warning().unwrap().contains("HRC"));
}

#[test]
fn resolved_profiles_show_advisory_compatibility_and_invalidate_the_preview() {
    use orca_rust_core::profile::{PresetLibrary, Profile};
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let library = PresetLibrary::from_json(include_str!("../../examples/presets.json")).unwrap();
    let mut selection = Profile::default();
    selection.put("printer_settings_id", "Workshop 0.4");
    let mut result = library.resolve(&selection).unwrap();
    assert!(session.apply_profile(&result).unwrap().is_empty());
    assert_eq!(session.profile_details().colour(), Some("#287FC6"));
    assert!(session.profile_details().preset_warnings().is_empty());
    session.prepare().unwrap();
    result.put("compatible_prints", "Draft");
    assert!(session.apply_profile(&result).unwrap().is_empty());
    assert!(session.job().is_none());
    assert_eq!(session.profile_details().preset_warnings().len(), 1);
    session.prepare().unwrap();
    assert!(
        session
            .job()
            .unwrap()
            .warning()
            .unwrap()
            .contains("Quality")
    );
}

#[test]
fn export_profile_reaches_the_prepared_job() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let profile =
        orca_rust_core::profile::Profile::from_json(include_str!("../../examples/export.json"))
            .unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    session.prepare().unwrap();
    let job = session.job().unwrap();
    assert!(job.reports_time() && job.has_filename_format());
    let name = job
        .suggested_filename(std::path::Path::new("desk.stl"))
        .unwrap();
    assert!(name.starts_with("desk_PLA_0.2_") && name.ends_with(".simulation.gcode"));
    assert!(job.simulation_gcode().contains("M117 Pausa allo strato 3"));
}

#[test]
fn project_material_and_mapping_errors_keep_the_preview() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut profile =
        Profile::from_json(include_str!("../../examples/filament-project.json")).unwrap();
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(
        session.profile_details().palette(),
        ["#2354B8", "#A84197", "#E87930"]
    );
    assert!(session.profile_details().gradient());
    session.prepare().unwrap();
    profile.put("filament_printable", "2");
    assert!(session.apply_profile(&profile).is_err());
    assert!(session.job().is_some() && session.profile_details().gradient());
}

#[test]
fn material_draft_analyzes_the_prepared_paths_without_replacing_the_job() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    let job = session.job().unwrap();
    let code = job.simulation_gcode();
    let profile = orca_rust_core::profile::Profile::from_json(include_str!(
        "../../examples/planning/grouping.json"
    ))
    .unwrap();
    let plan = profile.material_plan(job).unwrap();
    assert_eq!(plan["grouping"]["status"], "dynamic");
    assert!(plan["grouping"]["ranges"].as_array().unwrap().len() >= 2);
    assert_eq!(session.job().unwrap().simulation_gcode(), code);
}

#[test]
fn copies_use_the_draft_profile_and_leave_the_preview_alone() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session.prepare().unwrap();
    let preview = session.job().unwrap().simulation_gcode();
    let profile=orca_rust_core::profile::Profile::from_json(r#"{"print_sequence":"by object","printing_by_object_gcode":"M117 next {current_object_idx}"}"#).unwrap();
    let (plate, ignored) = session.copies(&profile, 3, [22., 0.]).unwrap();
    assert!(ignored.is_empty());
    assert_eq!(plate.passes().len(), 3);
    assert!(plate.simulation_gcode().contains("M117 next 2"));
    assert!(session.copies(&profile, 3, [0., 0.]).is_err());
    assert_eq!(session.job().unwrap().simulation_gcode(), preview);
}

#[test]
fn head_profile_updates_the_plate_and_preserves_a_valid_job_on_error() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let mut profile =
        Profile::from_json(include_str!("../../examples/planning/heads.json")).unwrap();
    profile.put("imex_parallel_mode", "mirror");
    assert!(session.apply_profile(&profile).unwrap().is_empty());
    assert_eq!(
        session
            .bed()
            .head_plan()
            .unwrap()
            .layout
            .available
            .unwrap()
            .width(),
        120.
    );
    session.prepare().unwrap();
    let job = session.job().unwrap().simulation_gcode();
    assert!(job.contains("SET_PRINT_MODE MODE=MIRROR"));
    profile.put("imex_nozzle_clearance_x", "200");
    assert!(session.apply_profile(&profile).is_err());
    assert_eq!(session.job().unwrap().simulation_gcode(), job);
    session.apply_profile(&Profile::default()).unwrap();
    assert!(session.bed().head_plan().is_none());
    assert!(session.job().is_none());
}

#[test]
fn wide_nozzle_and_syringe_survive_import_and_rejected_edits() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session
        .import(&encode_mesh(support::frame(10., 0., 48., None)))
        .unwrap();
    let mut p=Profile::from_json(r#"{"nozzle_diameter":[4],"filament_diameter":[31.22],"line_width":"120%","layer_height":2.5,"max_layer_height":3,"support_line_width":"120%"}"#).unwrap();
    session.apply_profile(&p).unwrap();
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().layers().len(), 4);
    p.put("line_width", "501%");
    assert!(session.apply_profile(&p).is_err());
    assert_eq!(session.walls().nozzle, 4.);
    assert_eq!(session.settings().width, 4.8);
    assert_eq!(session.support().width, Some(4.8));
    assert_eq!(session.heights().max, 3.);
    assert_eq!(session.filament_diameter(), 31.22);
    assert!(session.job().is_some());
}

#[test]
fn deep_shells_survive_preview_and_invalid_import() {
    use orca_rust_core::profile::Profile;
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let p = Profile::from_json(
        r#"{"bottom_shell_layers":"999","top_shell_layers":"30","sparse_infill_density":"0%"}"#,
    )
    .unwrap();
    session.apply_profile(&p).unwrap();
    session.prepare().unwrap();
    let current = session.process();
    assert_eq!((current.bottom, current.top), (999, 30));
    for n in ["-1", "2147483648", "21.5"] {
        let mut bad = p.clone();
        bad.put("bottom_shell_layers", n);
        assert!(session.apply_profile(&bad).is_err());
        assert_eq!(session.process(), current);
        assert!(session.job().is_some());
    }
}

#[test]
fn height_profile_changes_invalidate_slicing_and_follow_placement() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session
        .set_pose(orca_rust_core::mesh::Pose {
            instance_z: 90.,
            ..Default::default()
        })
        .unwrap();
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().layers().len(), 10);
    let curve = "0;0.2;0.2;0.2;0.2;0.1;1;0.1;1;0.25;2;0.25".parse().unwrap();
    session.set_layer_height_profile(Some(curve)).unwrap();
    assert!(session.job().is_none());
    assert_eq!(
        session.mesh().unwrap().layer_height_profile(),
        session.source_mesh().unwrap().layer_height_profile()
    );
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().layers().len(), 13);
    session.set_layer_height_profile(None).unwrap();
    assert!(session.job().is_none());
    assert!(
        session
            .source_mesh()
            .unwrap()
            .layer_height_profile()
            .is_none()
    );
}

#[test]
fn height_ranges_update_both_meshes_and_reject_invalid_edits_atomically() {
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    session
        .set_pose(orca_rust_core::mesh::Pose {
            instance_z: 90.,
            ..Default::default()
        })
        .unwrap();
    session.prepare().unwrap();
    let ranges = vec![
        "0.4,1.2,0.1,wall_loops=2,sparse_infill_density=25%,sparse_infill_pattern=grid"
            .parse()
            .unwrap(),
    ];
    session.set_layer_ranges(ranges.clone()).unwrap();
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().layers().len(), 14);
    assert!(
        session
            .set_layer_ranges(vec!["0.4,0.2,0.1".parse().unwrap()])
            .is_err()
    );
    assert!(session.job().is_some());
    assert!(
        session
            .job()
            .unwrap()
            .distance(orca_rust_core::job::Role::Sparse)
            > 0.
    );
    assert!(
        session
            .set_layer_ranges(vec!["0.4,1.2,0.1,fill_multiline=0".parse().unwrap()])
            .is_err()
    );
    assert!(session.job().is_some());
    assert_eq!(session.source_mesh().unwrap().layer_ranges(), ranges);
    assert_eq!(session.mesh().unwrap().layer_ranges(), ranges);
    session.set_layer_ranges(Vec::new()).unwrap();
    assert!(session.job().is_none());
}

#[test]
fn support_volume_changes_preserve_pose_paint_and_the_last_valid_preview() {
    use orca_rust_core::{
        job::Role,
        mesh::{PaintTarget, Pose, SeamPaint, SupportVolumeKind},
        profile::Profile,
    };
    let mut session = Session::new(Settings {
        volume: Volume {
            x: 220.,
            y: 220.,
            z: 220.,
        },
        ..SETTINGS
    });
    let example = include_bytes!("../../examples/support-volumes.3mf");
    session.import(example).unwrap();
    session
        .apply_profile(&Profile::from_json(include_str!("../../examples/supports.json")).unwrap())
        .unwrap();
    let pose = Pose {
        instance_z: 90.,
        ..Default::default()
    };
    session.set_pose(pose).unwrap();
    session
        .paint_facet(PaintTarget::Seam, 0, SeamPaint::Enforced)
        .unwrap();
    session.prepare().unwrap();
    assert!(session.job().unwrap().distance(Role::Support) > 0.);
    let source = session.source_mesh().unwrap();
    let block = source.support_volumes().next().unwrap().1.to_vec();
    let original = source.triangles().to_vec();
    let rotated = session
        .mesh()
        .unwrap()
        .support_volumes()
        .next()
        .unwrap()
        .1
        .to_vec();
    assert!(
        session
            .set_support_volumes(vec![(SupportVolumeKind::Blocker, block[1..].to_vec())])
            .is_err()
    );
    assert!(session.job().is_some());
    assert_eq!(session.source_mesh().unwrap().support_volumes().len(), 2);
    session
        .set_support_volumes(vec![(SupportVolumeKind::Blocker, block)])
        .unwrap();
    assert!(session.job().is_none());
    assert_eq!(session.pose(), pose);
    assert_eq!(session.source_mesh().unwrap().triangles(), original);
    assert_eq!(
        session.mesh().unwrap().support_volumes().next().unwrap().1,
        rotated
    );
    assert_eq!(
        session.mesh().unwrap().seam_map().uniform(0),
        Some(SeamPaint::Enforced)
    );
    session.prepare().unwrap();
    assert_eq!(session.job().unwrap().distance(Role::Support), 0.);
    session.set_support_volumes(Vec::new()).unwrap();
    session.prepare().unwrap();
    assert!(session.job().unwrap().distance(Role::Support) > 0.);
}

#[test]
fn editing_manual_ears_in_a_rotated_view_preserves_source_and_invalidates_export() {
    use orca_rust_core::{
        adhesion::Brim,
        job::Role,
        mesh::{BrimPoint, Model, Pose},
    };
    let mut session = Session::new(SETTINGS);
    session.import(&stl()).unwrap();
    let pose = Pose {
        object: [90., 0., 0.],
        instance_z: 90.,
    };
    session.set_pose(pose).unwrap();
    let mut adhesion = session.adhesion();
    adhesion.brim = Brim::Painted;
    session.set_adhesion(adhesion);
    session.prepare().unwrap();
    let p = BrimPoint {
        position: [3., 0., session.mesh().unwrap().base()],
        radius: 2.,
    };
    session.set_brim_points(vec![p]).unwrap();
    assert!(session.job().is_none());
    session.prepare().unwrap();
    assert!(
        session.job().unwrap().layers()[0]
            .moves
            .iter()
            .any(|m| m.role == Role::Brim)
    );
    let source = session.source_mesh().unwrap();
    let bytes = source.to_3mf(pose, SETTINGS.position).unwrap();
    let model = Model::from_3mf(&bytes).unwrap();
    assert_eq!(model.mesh.brim_points(), source.brim_points());
    assert_eq!(
        model
            .mesh
            .oriented(model.pose)
            .unwrap()
            .unwrap()
            .brim_points(),
        &[p]
    );
    assert!(
        session
            .set_brim_points(vec![BrimPoint { radius: 0., ..p }])
            .is_err()
    );
    assert!(session.job().is_some());
    assert_eq!(session.mesh().unwrap().brim_points(), &[p]);
    session.set_brim_points(vec![]).unwrap();
    assert!(session.source_mesh().unwrap().brim_points().is_empty());
    assert!(session.job().is_none());
}

#[test]
fn auto_orientation_uses_original_geometry_and_invalidates_only_when_applied() {
    use orca_rust_core::mesh::{OrientMode, Pose};
    let mut session = Session::new(SETTINGS);
    assert!(session.auto_orientation(OrientMode::Area).is_err());
    session.import(&stl()).unwrap();
    let rotated = Pose {
        object: [90., 0., 0.],
        instance_z: 10.,
    };
    session.set_pose(rotated).unwrap();
    session.prepare().unwrap();
    let result = session.auto_orientation(OrientMode::Volume).unwrap();
    assert_eq!(result.pose, Pose::default());
    assert_eq!(session.pose(), rotated);
    assert!(session.job().is_some());
    session.set_pose(result.pose).unwrap();
    assert!(session.job().is_none());
    assert_eq!(session.mesh().unwrap().height(), 2.);
}
