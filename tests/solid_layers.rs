use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    profile::Profile,
    slice::Volume,
    solid_layers::SolidLayers,
    walls::WallSettings,
};
mod support;

fn prepare(options: &[(&str, &str)]) -> Job {
    let mut profile = Profile::from_json(include_str!("../examples/solid_layers.json")).unwrap();
    for (key, value) in options {
        profile.put(key, value);
    }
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
    let (mut p, mut walls) = (Process::default(), WallSettings::default());
    let (motion, ignored) = profile.apply(&mut settings, &mut p, &mut walls).unwrap();
    assert!(ignored.is_empty());
    Job::prepare_profile(&support::stock(2., false), settings, p, walls, motion).unwrap()
}

fn layers(job: &Job, role: Role) -> Vec<usize> {
    job.layers()
        .iter()
        .enumerate()
        .filter_map(|(i, layer)| layer.moves.iter().any(|m| m.role == role).then_some(i + 1))
        .collect()
}

#[test]
fn periodic_blocks_first_start_at_the_interval_and_lists_are_not_periodic() {
    for (text, want) in [
        ("", vec![]),
        ("0", vec![]),
        ("2#0", vec![]),
        ("4", vec![4, 8]),
        ("4#", vec![4, 8]),
        ("'4 # 2'", vec![4, 5, 8, 9]),
        ("6#8", vec![6, 7, 8, 9, 10]),
        ("\"7#3, 5#3, 8, 2#\"", vec![2, 5, 6, 7, 8, 9]),
        ("0,5,7#0,2147483647#2147483647", vec![5]),
    ] {
        let pattern = text.parse::<SolidLayers>().unwrap();
        assert_eq!(pattern.as_str(), text);
        assert_eq!(
            (0..=10)
                .filter(|&i| pattern.contains(i))
                .collect::<Vec<_>>(),
            want,
            "{text}"
        );
    }
}

#[test]
fn invalid_patterns_fail_before_slicing() {
    for text in [
        "2,",
        ",4",
        "1,,2",
        "3,foo",
        "-1",
        "3.2",
        "4##",
        "5#-1",
        "3#5x",
        "2147483648",
        "#2",
        "'1,2",
    ] {
        assert!(text.parse::<SolidLayers>().is_err(), "{text}");
    }
}

#[test]
fn only_the_first_inserted_solid_bridges_and_the_layer_below_anchors_it() {
    let job = prepare(&[]);
    assert_eq!(layers(&job, Role::Bottom), [1]);
    assert_eq!(layers(&job, Role::Sparse), [3, 4, 7, 8]);
    assert_eq!(layers(&job, Role::Solid), [2, 4, 6, 8]);
    assert_eq!(layers(&job, Role::InternalBridge), [5, 9]);
    assert_eq!(layers(&job, Role::Top), [10]);
    let raised = prepare(&[
        ("raft_layers", "2"),
        ("independent_support_layer_height", "0"),
    ]);
    assert_eq!(layers(&raised, Role::InternalBridge), [7, 11]);
    assert_eq!(layers(&raised, Role::Sparse), [5, 6, 9, 10]);
}

#[test]
fn explicit_layers_include_the_last_layer_without_a_top_shell() {
    let job = prepare(&[
        ("top_shell_layers", "0"),
        ("bottom_shell_layers", "0"),
        ("extra_solid_infills", "1,5,10"),
    ]);
    assert_eq!(layers(&job, Role::Solid), [1, 4, 9]);
    assert_eq!(layers(&job, Role::InternalBridge), [5, 10]);
    assert!(layers(&job, Role::Top).is_empty());
    assert!(layers(&job, Role::Bottom).is_empty());
}

#[test]
fn bridge_clearance_uses_vertical_distance_and_prior_bridges() {
    for (width, ids) in [
        ("0.32", vec![7, 11, 16, 19]),
        ("0.37", vec![7, 11, 16]),
        ("0.38", vec![11, 16]),
    ] {
        let job = prepare(&[
            ("layer_height", "0.1"),
            ("initial_layer_print_height", "0.1"),
            ("extra_solid_infills", "4,7,11,16"),
            ("bridge_line_width", width),
        ]);
        assert_eq!(layers(&job, Role::InternalBridge), ids, "{width}");
    }
}

#[test]
fn closely_spaced_solids_skip_the_anchor_and_bridge_even_with_combinations() {
    for combine in ["0", "1"] {
        let job = prepare(&[
            ("layer_height", "0.1"),
            ("initial_layer_print_height", "0.1"),
            ("extra_solid_infills", "4#2"),
            ("infill_combination", combine),
        ]);
        assert!(layers(&job, Role::InternalBridge).is_empty());
        assert_eq!(
            layers(&job, Role::Solid),
            [2, 4, 5, 8, 9, 12, 13, 16, 17, 19]
        );
    }
}

#[test]
fn full_density_and_continuous_spiral_keep_their_own_paths() {
    for key in [("sparse_infill_density", "100%"), ("spiral_mode", "1")] {
        assert_eq!(
            prepare(&[key]).simulation_gcode(),
            prepare(&[key, ("extra_solid_infills", "")]).simulation_gcode()
        );
    }
}
