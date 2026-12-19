mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    profile::{Profile, heads::Kind},
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};
use support::stock;

const SETTINGS: Settings = Settings {
    volume: Volume {
        x: 220.,
        y: 220.,
        z: 250.,
    },
    height: 0.2,
    width: 0.4,
    position: [10., 10.],
};

fn config(mode: &str) -> Profile {
    let mut profile = Profile::from_json(include_str!("../examples/planning/heads.json")).unwrap();
    profile.put("imex_parallel_mode", mode);
    profile
}
fn from(value: Value) -> Profile {
    Profile::from_json(&value.to_string()).unwrap()
}
fn job(profile: &Profile, at: Option<[f64; 2]>) -> Result<Job, String> {
    let mut s = SETTINGS;
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (motion, inactive) = profile.apply(&mut s, &mut p, &mut w)?;
    assert!(inactive.is_empty(), "{inactive:?}");
    let mesh = stock(0.6, false);
    s.position = at.unwrap_or_else(|| motion.bed.centered(&mesh, s.volume, 1.));
    Job::prepare_profile(&mesh, s, p, w, motion)
}

#[test]
fn mirror_has_a_one_sided_blocking_strip_and_advisory_margin() {
    let profile = config("mirror");
    let plan = profile.head_plan(SETTINGS.volume).unwrap();
    let room = plan.layout.available.unwrap();
    assert_eq!((room.width(), room.height()), (120., 300.));
    let zones = &plan.layout.zones;
    assert_eq!(zones.len(), 3);
    assert_eq!(zones[0].kind, Kind::Mirror);
    assert_eq!(zones[0].project([47., 10.]), [273., 10.]);
    assert_eq!(zones[1].kind, Kind::Collision);
    assert_eq!(zones[2].kind, Kind::Margin);
    assert!(job(&profile, Some([111., 20.])).is_ok());
    assert!(job(&profile, Some([115., 20.])).is_err());
    assert!(job(&profile, Some([180., 20.])).is_err());
    assert!(job(&config("copy"), Some([130., 20.])).is_ok());
    assert!(job(&config("primary"), Some([180., 20.])).is_ok());
}
#[test]
fn spanning_pair_drives_one_full_width_reflection() {
    let profile = config("mc-mirror");
    let plan = profile.head_plan(SETTINGS.volume).unwrap();
    let layout = plan.layout;
    assert_eq!(layout.roles[&1], 'S');
    assert_eq!(layout.centers.len(), 3);
    assert_eq!(layout.area.unwrap().width(), 320.);
    assert_eq!(layout.available.unwrap().min().y, 180.);
    let zone = &layout.zones[0];
    assert_eq!(zone.head, Some(2));
    assert_eq!(zone.project([75., 250.]), [75., 50.]);
    assert_eq!(layout.zones.len(), 3);
    let code = job(&profile, None).unwrap().simulation_gcode();
    assert!(code.contains("SET_PRINT_MODE MODE=MULTICOLOR_MIRROR01\nM117 mc-mirror 5"));
}

#[test]
fn inactive_columns_donate_their_share_and_script_uses_selected_nozzle() {
    let profile = from(json!({"is_imex":"1","imex_tools_per_gantry":4,
        "imex_mode_names":["mirror"],"imex_mode_active_tools":["0:M, 3:P"],
        "imex_mode_gcodes":["SET_PRINT_MODE MODE=REVERSE"],"imex_parallel_mode":"mirror",
        "imex_tool_layout":"front-right","nozzle_diameter":[0.25,0.3,0.35,0.4],
        "machine_start_gcode":"M117 {imex_mode} {nozzle_diameter[0]}"}));
    let plan = profile.head_plan(SETTINGS.volume).unwrap();
    assert_eq!(plan.primary, 3);
    assert_eq!(plan.layout.area.unwrap().max().x, 110.);
    assert_eq!(plan.layout.centers[&0], [165., 110.]);
    let code = job(&profile, None).unwrap().simulation_gcode();
    assert!(code.contains("M117 mirror 0.4"));
}
#[test]
fn logical_filament_lookup_respects_explicit_slots_and_fallback() {
    let mut config = config("iq-copy");
    config.edit("physical_extruder_map", "[0,0,1,1,3]").unwrap();
    config.put("imex_head_filament_map", "0:2,1:7,2:0,3:1,3:4,9:1,-1:2");
    let plan = config.head_plan(SETTINGS.volume).unwrap();
    assert_eq!(
        plan.slots.into_iter().collect::<Vec<_>>(),
        vec![(0, 2), (1, 3), (3, 4)]
    );
    assert!(job(&config, None).is_ok());
}
#[test]
fn firmware_offsets_are_applied_once_without_moving_the_preview() {
    let mut config = config("copy");
    let normal = job(&config, None).unwrap();
    config.put("imex_firmware_managed_zones", "1");
    assert_eq!(
        config.head_plan(SETTINGS.volume).unwrap().offset,
        [80., 150.]
    );
    let firmware = job(&config, None).unwrap();
    let first = |j: &Job| j.layers()[0].moves.iter().find(|m| m.extrude).unwrap().from;
    assert_eq!(first(&normal), first(&firmware));
    let xy = |j: &Job| {
        let code = j.simulation_gcode();
        let line = code.lines().find(|s| s.starts_with("G1 X")).unwrap();
        let mut words = line.split_whitespace().skip(1);
        [(); 2].map(|_| words.next().unwrap()[1..].parse::<f64>().unwrap())
    };
    let a = xy(&normal);
    let b = xy(&firmware);
    assert!((a[0] - b[0] - 80.).abs() < 1e-5);
    assert!((a[1] - b[1] - 150.).abs() < 1e-5);
}

#[test]
fn missing_modes_recover_and_unknown_commands_stay_inert() {
    let mut p = config("removed");
    let plan = p.head_plan(SETTINGS.volume).unwrap();
    assert_eq!(plan.mode, "primary");
    assert!(plan.layout.area.is_none() && !plan.warnings.is_empty());
    p.put("imex_parallel_mode", "mirror");
    p.edit("imex_mode_active_tools", r#"["0:P"]"#).unwrap();
    assert_eq!(p.head_plan(SETTINGS.volume).unwrap().mode, "primary");
    p.edit(
        "imex_mode_gcodes",
        r#"["SET_PRINT_MODE MODE=PRIMARY\nG1 X999"]"#,
    )
    .unwrap();
    let code = job(&p, None).unwrap().simulation_gcode();
    assert!(!code.contains("X999") && !code.contains("SET_PRINT_MODE"));
    assert!(code.contains("M117 primary 0"));
}
#[test]
fn invalid_modes_and_parameters_fail_before_slicing() {
    for (key, value) in [
        ("imex_tool_layout", "right"),
        ("imex_gantry_count", "3"),
        ("imex_tools_per_gantry", "0"),
        ("imex_nozzle_clearance_x", "NaN"),
        ("imex_viz_theme", "dark"),
        ("imex_carriage_margin", "201"),
        ("parallel_printheads_count", "5"),
        ("imex_nozzle_clearance_x", "200"),
    ] {
        let mut p = config("mirror");
        p.put(key, value);
        assert!(job(&p, None).is_err(), "{key}");
    }
    let mut p = config("copy");
    p.edit("imex_mode_active_tools", r#"["0:P","0:C,2:M"]"#)
        .unwrap();
    assert!(job(&p, None).is_err());
}
#[test]
fn parallel_head_count_selects_an_exclusion_and_repositions_the_center() {
    let mut p = from(json!({"support_parallel_printheads":true,
        "parallel_printheads_count":2,"parallel_printheads_bed_exclude_areas":["","100x0,220x0,220x220,100x220"]}));
    assert!(job(&p, Some([135., 40.])).is_err());
    let centered = job(&p, None).unwrap();
    assert!(
        centered.layers()[0]
            .moves
            .iter()
            .filter(|m| m.extrude)
            .all(|m| m.to[0] < 60.)
    );
    p.put("parallel_printheads_count", "1");
    assert!(job(&p, Some([135., 40.])).is_ok());
}
#[test]
fn legacy_names_migrate_before_mode_lookup() {
    let p = from(json!({"is_ixex":true,"ixex_mode_names":["mirror"],
        "ixex_mode_active_tools":["0,1:M"],"ixex_parallel_mode":"mirror",
        "ixex_carriage_width_x":35,"imex_nozzle_clearance_x":20}));
    let plan = p.head_plan(SETTINGS.volume).unwrap();
    assert_eq!(plan.layout.available.unwrap().width(), 90.);
    assert!(!p.json().contains("ixex"));
}

#[test]
fn firmware_coordinates_have_a_separate_export_warning() {
    let mut profile = config("copy");
    let warning = |p: &Profile, xy| {
        job(p, Some(xy))
            .unwrap()
            .warning()
            .unwrap_or_default()
            .contains("-102")
    };
    assert!(!warning(&profile, [10., 10.]));
    profile.put("imex_firmware_managed_zones", "1");
    assert!(warning(&profile, [10., 10.]));
    assert!(!warning(&profile, [90., 160.]));
}

fn applied(profile: &Profile) -> orca_rust_core::profile::Motion {
    let mut settings = SETTINGS;
    profile
        .apply(
            &mut settings,
            &mut Process::default(),
            &mut WallSettings::default(),
        )
        .unwrap()
        .0
}

#[test]
fn explicit_assignment_uses_independent_rows_and_preserves_every_tool() {
    let mut p = from(json!({
        "nozzle_diameter":[0.4,0.6],"filament_map":[2],"physical_extruder_map":[1,0],
        "printer_extruder_variant":["Direct Drive Standard","Direct Drive Standard","Direct Drive High Flow"],
        "printer_extruder_id":[1,2,2],"print_extruder_id":[2,1,2],
        "print_extruder_variant":["Direct Drive High Flow","Direct Drive Standard","Direct Drive Standard"],
        "default_nozzle_volume_type":["Standard","High Flow"],
        "filament_extruder_variant":["Direct Drive Standard","Direct Drive High Flow"],
        "nozzle_temperature":[200,230],"retraction_length":[0.5,0.7,0.9],
        "machine_max_acceleration_y":[800,400,1200,600,2000,1100],
        "bridge_speed":[50,25,30],"extruder_offset":["0x0","2x-3"],
        "machine_start_gcode":"M117 IDS {initial_tool} {current_extruder_id} {curr_physical_extruder_id} {filament_map[0]}",
        "compatible_machine_expression_group":["num_extruders == 2 and nozzle_diameter[0]==0.4 and nozzle_diameter[1]==0.6",""]
    }));
    let original = p.json();
    let report = p.check().unwrap();
    let tool = report.tool.unwrap();
    assert_eq!((tool.index, tool.physical, tool.count), (1, 0, 2));
    assert_eq!((tool.printer_row, tool.process_row), (2, 0));
    assert_eq!(report.nozzle, 0.6);
    assert!(report.warnings.is_empty(), "{report:?}");
    let m = applied(&p);
    assert_eq!(m.temperature.nozzle.other, 230);
    assert_eq!(m.surface.bridge.base_speed, 50.);
    assert_eq!(m.retraction.length, 0.9);
    assert_eq!(m.gcode.extruder_offset, [2., -3.]);
    assert_eq!(m.dynamics.limits.acceleration[1], 2000.);
    assert_eq!(m.dynamics.limits.silent_y, Some(1100.));
    let code = job(&p, None).unwrap().simulation_gcode();
    assert!(code.contains("; filament_map = 2 / 2 physical_extruder_id = 0"));
    assert!(code.contains("M117 IDS 0 1 0 2"));
    assert_eq!(p.json(), original);
    p.edit_project("filament_map", "[1]").unwrap();
    assert_eq!(p.check().unwrap().nozzle, 0.4);
    let first = applied(&p);
    assert_eq!(first.temperature.nozzle.other, 200);
    assert_eq!(first.surface.bridge.base_speed, 25.);
    assert_eq!(first.retraction.length, 0.5);
    assert_eq!(first.details.tool.unwrap().physical, 1);
}

#[test]
fn assignment_checks_the_selected_compatibility_bits() {
    let mut p = from(json!({"nozzle_diameter":[0.4,0.4],"filament_map":[2],
        "filament_map_mode":"Manual","filament_printable":[2],"filament_extruder_compatibility":[17]}));
    let m = applied(&p);
    assert!(!m.details.manual_filament_conflict());
    assert!(!p.check().unwrap().incompatible);
    assert!(
        m.details
            .preset_warnings()
            .iter()
            .any(|w| w.contains("critico") && w.contains("estrusore 2"))
    );
    p.put("filament_map", "1");
    assert!(applied(&p).details.manual_filament_conflict());
    assert!(p.check().unwrap().incompatible);
    p.put("printer_model", "Bambu Lab P1S");
    assert!(p.check().unwrap_err().contains("filament_printable"));
}

#[test]
fn malformed_assignments_never_fall_back_to_another_tool() {
    for map in [
        json!([0]),
        json!([3]),
        json!([]),
        json!([1, 2]),
        json!(-1),
        json!(false),
    ] {
        let p = from(json!({"nozzle_diameter":[0.4,0.6],"filament_map":map}));
        assert!(p.check().unwrap_err().contains("filament_map"));
    }
    for extra in [
        json!({"printer_extruder_id":[1,1]}),
        json!({"print_extruder_id":[2,3]}),
        json!({"printer_extruder_id":[1,2],"printer_extruder_variant":["Direct Drive Standard"]}),
        json!({"physical_extruder_map":[0,-1]}),
        json!({"machine_max_speed_x":[1,2,3]}),
    ] {
        let mut v = json!({"nozzle_diameter":[0.4,0.6],"filament_map":[2]});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(from(v.clone()).check().is_err(), "{v}");
    }
    let p = from(json!({"nozzle_diameter":[0.4,0.4]}));
    assert!(p.check().is_err());
}

#[test]
fn reach_and_collision_volumes_follow_the_selected_nozzle() {
    use geo::BoundingRect;
    let mut p = from(
        json!({"nozzle_diameter":[0.4,0.4],"filament_map":[2],"extruder_offset":["2x3","7x-3"],
        "extruder_printable_area":["0x0,100x0,100x100,0x100","110x0,220x0,220x100,110x100"],
        "extruder_printable_height":[80,95],"bed_exclude_volume_mode":"toolhead_offset",
        "bed_exclude_volumes":"10x20,20x20,20x40,10x40",
        "extruder_bed_exclude_volumes":["","30x30,35x30,35x40,30x40"]}),
    );
    let m = applied(&p);
    assert_eq!(m.bed.extruder_height(), Some(95.));
    assert_eq!(
        m.bed
            .extruder_area()
            .unwrap()
            .bounding_rect()
            .unwrap()
            .min()
            .x,
        110.
    );
    assert_eq!(
        m.bed.collisions()[0]
            .footprint
            .bounding_rect()
            .unwrap()
            .min(),
        geo::Coord { x: 15., y: 14. }
    );
    p.put("master_extruder_id", "2");
    assert_eq!(
        applied(&p).bed.collisions()[0]
            .footprint
            .bounding_rect()
            .unwrap()
            .min()
            .x,
        10.
    );
    p.put("bed_exclude_volume_mode", "per_extruder");
    assert_eq!(
        applied(&p).bed.collisions()[0]
            .footprint
            .bounding_rect()
            .unwrap()
            .min()
            .x,
        30.
    );
    p.put("filament_map", "1");
    assert!(applied(&p).bed.collisions().is_empty());
}

#[test]
fn legacy_csv_tool_vectors_keep_scripts_intact_and_use_identity_routing() {
    let p = from(
        json!({"nozzle_diameter":["0.4,0.6"],"filament_map":"2","physical_extruder_map":[0],
        "extruder_offset":"0x0,2x1","retraction_length":"0.4,0.9","machine_start_gcode":"M117 left,right",
        "enable_long_retraction_when_cut":[0,0],"grab_length":[1,2]}),
    );
    let m = applied(&p);
    assert_eq!(m.gcode.extruder_offset, [2., 1.]);
    assert_eq!(m.retraction.length, 0.9);
    assert_eq!(m.details.tool.unwrap().physical, 1);
    assert!(
        job(&p, None)
            .unwrap()
            .simulation_gcode()
            .contains("M117 left,right")
    );
    let p = from(
        json!({"nozzle_diameter":[0.4,0.6],"filament_map":2,"enable_long_retraction_when_cut":[1,0]}),
    );
    assert!(
        p.check()
            .unwrap_err()
            .contains("enable_long_retraction_when_cut")
    );
}

#[test]
fn assignment_keeps_unlisted_reach_groups_empty() {
    let p = from(json!({"nozzle_diameter":[0.4,0.6],"filament_map":[2],
        "extruder_printable_area":["0x0,110x0,110x90,0x90"],"extruder_printable_height":[95],
        "extruder_bed_exclude_volumes":["0x0,20x0,20x20,0x20"],"bed_exclude_volume_mode":"per_extruder"}));
    let m = applied(&p);
    assert_eq!(m.bed.extruder_height(), None);
    assert!(m.bed.extruder_area().is_none());
    assert!(m.bed.collisions().is_empty());
}

#[test]
fn process_defaults_expand_to_every_drive_and_volume_slot() {
    let p = from(json!({
        "nozzle_diameter":[0.4,0.6],"filament_map":[2],
        "extruder_variant_list":["Direct Drive Standard,, Direct Drive High Flow "," Direct Drive Standard, Direct Drive High Flow "],
        "default_nozzle_volume_type":["Standard","High Flow"],
        "print_extruder_id":["1"],"print_extruder_variant":["Direct Drive Standard"],
        "bridge_speed":[25,35,45,55],"travel_speed":[125]
    }));
    let m = applied(&p);
    assert_eq!(m.details.tool.unwrap().process_row, 3);
    assert_eq!(m.surface.bridge.base_speed, 55.);
    assert_eq!(m.travel, 125.);
    assert_eq!(p.value("print_extruder_id"), Some(json!(["1"]).to_string()));
    let mut simple = from(
        json!({"nozzle_diameter":[0.25,0.25,0.25,0.25],"filament_map":[4],
        "print_extruder_id":[1],"print_extruder_variant":["Direct Drive Standard"],
        "layer_height":0.12,"initial_layer_print_height":0.2,"bridge_speed":[22]}),
    );
    assert_eq!(simple.check().unwrap().tool.unwrap().process_row, 3);
    assert_eq!(applied(&simple).surface.bridge.base_speed, 22.);
    simple.edit("print_extruder_id", "[1,2]").unwrap();
    simple
        .edit(
            "print_extruder_variant",
            r#"["Direct Drive Standard","Direct Drive Standard"]"#,
        )
        .unwrap();
    assert!(simple.check().unwrap_err().contains("print_extruder_id"));
}
