mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};

fn prepare(data: Value) -> Result<Job, String> {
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
    let (motion, inactive) =
        Profile::from_json(&data.to_string())?.apply(&mut settings, &mut p, &mut w)?;
    if !inactive.is_empty() {
        return Err(format!("inactive: {inactive:?}"));
    }
    Job::prepare_profile(&support::stock(2., false), settings, p, w, motion)
}

#[test]
fn machine_and_filament_events_are_ordered_and_control_thermal_commands() {
    let job=prepare(json!({
        "file_start_gcode":"; TEST {total_layer_count} {layer_height} {print_time_total_sec} {used_filament_length}",
        "machine_start_gcode":"; M190 ignored\nM117 START {initial_extruder} {first_layer_height}\nM109 S{first_layer_temperature[initial_extruder]-5}",
        "filament_start_gcode":["M117 FIRST {layer_num} {layer_z} {current_extruder}"],
        "filament_end_gcode":["M117 LAST {layer_num} {layer_z} {max_layer_z}"],
        "machine_end_gcode":"M117 END\nM140 S0\nM104 S0",
        "nozzle_temperature_initial_layer":220,"nozzle_temperature":205,"cool_plate_temp_initial_layer":55,"cool_plate_temp":45
    })).unwrap();
    let code = job.simulation_gcode();
    assert!(code.contains(&format!(
        "; TEST 10 0.2 {:.2} {:.2}",
        job.estimate().seconds,
        job.usage().length / 1000.
    )));
    assert!(!code.contains("M104 S220"));
    let mut rest = code.as_str();
    for token in [
        "M190 S55",
        "M117 START 0 0.2",
        "M109 S215",
        "M117 FIRST -1 0 0",
        ";LAYER:0",
        "M104 S205",
        "M140 S45",
        ";LAYER:9",
        "M117 LAST 9 2 2",
        "M117 END",
        "M140 S0",
        "M104 S0",
    ] {
        rest = rest
            .split_once(token)
            .unwrap_or_else(|| panic!("missing {token}"))
            .1;
    }
    assert_eq!(code.matches("M104 S0").count(), 1);
}

#[test]
fn active_arms_only_suppress_first_layer_heaters() {
    let code=prepare(json!({"cool_plate_temp_initial_layer":55,"machine_start_gcode":"{if false}M140 S10{else}M117 Heat{endif}\n; M104 S0","machine_end_gcode":"M117 DONE"})).unwrap().simulation_gcode();
    assert!(code.contains("M190 S55") && code.contains("M104 S200") && code.contains("M117 Heat"));
    assert!(!code.contains("M104 S0\n; CONFIG") && !code.contains("M140 S10"));
    assert_eq!(code.lines().filter(|l| l.starts_with("M104 S0")).count(), 0);
}

#[test]
fn filament_preset_with_inline_ifs_and_vector_indices() {
    let code=prepare(json!({"filament_start_gcode":["{if  (bed_temperature[current_extruder] >55)||(bed_temperature_initial_layer[current_extruder] >55)}M106 P3 S200\n{elsif(bed_temperature[0] >30)}M106 P3 S123\n{else}M106 P3 S0{endif}\n{if (layer_z > first_layer_height) }\nM104 S[nozzle_temperature]\n{else} \nM104 S[first_layer_temperature]\n{endif}"]})).unwrap().simulation_gcode();
    assert!(code.contains("M106 P3 S123\nM104 S200\n"));
}

#[test]
fn invalid_command_in_a_branch_disables_the_whole_hook() {
    for source in [
        "M117 YES\nG28",
        "{if false}G1 X1{endif}",
        "M104 S{layer_height} G28",
        "M140 S20\nM999",
        "M104 S{printer_model}",
    ] {
        let res = prepare(json!({"printer_model":"205 G28","machine_start_gcode":source}));
        assert!(res.is_err(), "{source}");
    }
    assert!(prepare(json!({"machine_end_gcode":"M104 S{2000}"})).is_err());
    assert!(prepare(json!({"filament_end_gcode":["M117 A","M117 B"]})).is_err());
}

#[test]
fn camera_and_detection_follow_layer_context() {
    let code=prepare(json!({"head_wrap_detect_zone":["15x15","22x15","22x22","15x22"],
        "enable_wrapping_detection":true,"wrapping_detection_layers":3,
        "wrapping_detection_gcode":"{if in_head_wrap_detect_zone && layer_num < wrapping_detection_layers}\nM117 WRAP {layer_num}\n{endif}",
        "time_lapse_gcode":"M117 PHOTO {layer_num} {timelapse_inline_photo} {farthest_point_timelapse_enabled}",
        "layer_change_gcode":"M117 CHANGE {layer_num}","farthest_point_timelapse":true,
        "printer_model":"Bambu Lab P1S","timelapse_type":"0"
    })).unwrap().simulation_gcode();
    assert_eq!(code.matches("M117 PHOTO").count(), 10);
    assert_eq!(code.matches("M117 WRAP").count(), 3);
    let mut rest = code.as_str();
    for token in [
        "M117 CHANGE 0",
        "M117 WRAP 0",
        ";TYPE:Outer wall",
        "M117 PHOTO 0 true true",
        ";LAYER:1",
    ] {
        rest = rest
            .split_once(token)
            .unwrap_or_else(|| panic!("missing {token}"))
            .1;
    }
}

#[test]
fn filter_and_pressure_advance_follow_filament_settings() {
    let code = prepare(json!({
        "activate_air_filtration":true,
        "support_air_filtration":true,
        "during_print_exhaust_fan_speed":51,
        "filament_start_gcode":["{if activate_air_filtration[current_extruder] && support_air_filtration}\nM106 P3 S{during_print_exhaust_fan_speed_num[current_extruder]}\n{endif}\nM572 S{if nozzle_diameter[filament_extruder_id]==0.4}0.02{elsif nozzle_diameter[0]==0.5}0.018{else}0{endif} ; Filament gcode\nM142 S40"]
    })).unwrap().simulation_gcode();
    assert!(code.contains("M106 P3 S130\nM572 S0.02\n; Filament gcode\nM142 S40"));
    assert!(
        prepare(json!({"filament_start_gcode":"M900 K{if true}0.1{else}0.2 G28{endif}"})).is_err()
    );
    assert!(prepare(json!({"machine_start_gcode":"G10 S200"})).is_err());
    assert!(
        prepare(json!({"gcode_flavor":"reprapfirmware","machine_start_gcode":"G10 S200"})).is_ok()
    );
}

#[test]
fn photo_sequence_depends_on_structure_and_mode() {
    for (structure, mode, count, early) in [
        ("i3", "0", 10, false),
        ("corexy", "0", 20, true),
        ("corexy", "1", 10, true),
    ] {
        let code = prepare(json!({
            "head_wrap_detect_zone":["11x11","12x11","12x12","11x12"],
            "printer_structure":structure, "timelapse_type":mode,
            "enable_wrapping_detection":true,"wrapping_detection_gcode":"M117 ZONE {in_head_wrap_detect_zone}",
            "time_lapse_gcode":"M117 PHOTO {layer_num} {timelapse_inline_photo}",
            "layer_change_gcode":"M117 CHANGE {layer_num}","farthest_point_timelapse":true
        })).unwrap().simulation_gcode();
        assert_eq!(code.matches("M117 PHOTO").count(), count);
        assert_eq!(code.matches("M117 ZONE false").count(), 10);
        assert_eq!(
            code.find("M117 PHOTO 0 false").unwrap() < code.find("M117 CHANGE 0").unwrap(),
            early
        );
        assert_eq!(code.contains("M117 PHOTO 0 true"), count == 20);
    }
}

#[test]
fn layer_notifications_preserve_order_counts_and_resets() {
    let before = "G92 E0\n_BEFORE_LAYER_CHANGE\n_ON_LAYER_CHANGE LAYER={layer_num + 1}\nTIMELAPSE_TAKE_FRAME\nDEFECT_DETECTION_DETECT";
    let after = "_AFTER_LAYER_CHANGE Z={layer_z}\nSET_PRINT_STATS_INFO TOTAL_LAYER={total_layer_count} CURRENT_LAYER={layer_num+1}";
    let code = prepare(json!({"before_layer_change_gcode":before,"layer_change_gcode":after,"use_relative_e_distances":true})).unwrap().simulation_gcode();
    assert_eq!(code.matches("G92 E0").count(), 10);
    for n in 1..=10 {
        assert!(code.contains(&format!("G92 E0\n_BEFORE_LAYER_CHANGE\n_ON_LAYER_CHANGE LAYER={n}\nTIMELAPSE_TAKE_FRAME\nDEFECT_DETECTION_DETECT\n")));
        assert!(code.contains(&format!(
            "_AFTER_LAYER_CHANGE Z={}\nSET_PRINT_STATS_INFO TOTAL_LAYER=10 CURRENT_LAYER={n}\n",
            f64::from(n) / 5.
        )));
    }
    assert!(
        prepare(json!({"before_layer_change_gcode":before,"use_relative_e_distances":false}))
            .is_err()
    );
    let reverse =
        "SET_PRINT_STATS_INFO CURRENT_LAYER={layer_num + 1} TOTAL_LAYER={total_layer_count}";
    assert!(
        prepare(json!({"layer_change_gcode":reverse}))
            .unwrap()
            .simulation_gcode()
            .contains("CURRENT_LAYER=10 TOTAL_LAYER=10\n")
    );
}

#[test]
fn klipper_single_material_guards_and_temperature_vectors() {
    let code = prepare(json!({
        "machine_start_gcode":"T[initial_extruder]\nSTART_PRINT TOOL_NR=[initial_tool] T_BED=[bed_temperature_initial_layer] T_EXTRUDER=[first_layer_temperature[initial_tool]] T_CHAMBER=[chamber_temperature] {if is_extruder_used[0]}T0_TEMP={first_layer_temperature[0]}{endif} {if is_extruder_used[1]}T1_TEMP={first_layer_temperature[1]}{endif}\nPRINT_START EXTRUDER_TEMP={first_layer_temperature[0]},{first_layer_temperature[1]} EXTRUDER_OTHER_LAYER_TEMP={temperature[0]},{temperature[1]} TOTAL_LAYER_COUNT={total_layer_count}",
        "machine_end_gcode":"END_PRINT T_BED=[bed_temperature] T_CHAMBER=[chamber_temperature] COOLDOWN_TIME=120",
        "nozzle_temperature_initial_layer":225,"nozzle_temperature":210,"cool_plate_temp_initial_layer":55,"cool_plate_temp":45,"chamber_temperature":30
    })).unwrap().simulation_gcode();
    assert!(
        code.contains("T0\nSTART_PRINT TOOL_NR=0 T_BED=55 T_EXTRUDER=225 T_CHAMBER=30 T0_TEMP=225")
    );
    assert!(!code.contains("T1_TEMP="));
    assert!(code.contains(
        "PRINT_START EXTRUDER_TEMP=225,225 EXTRUDER_OTHER_LAYER_TEMP=210,210 TOTAL_LAYER_COUNT=10\n"
    ));
    assert!(code.contains("END_PRINT T_BED=45 T_CHAMBER=30 COOLDOWN_TIME=120\n"));
}

#[test]
fn mesh_arguments_use_the_planned_grid_and_default_footprint() {
    let start = "START_PRINT MESH_MIN_X={adaptive_bed_mesh_min[0]} MESH_MAX_Y={adaptive_bed_mesh_max[1]} PROBE_COUNT_X={bed_mesh_probe_count[0]} PROBE_COUNT_Y={bed_mesh_probe_count[1]}";
    for mut config in [
        json!({}),
        json!({"gcode_flavor":"klipper","bed_mesh_probe_distance":"2x3","adaptive_bed_mesh_margin":1}),
    ] {
        config["machine_start_gcode"] = json!(start);
        let job = prepare(config).unwrap();
        let m = job.bed_mesh().unwrap();
        assert!(job.simulation_gcode().contains(&format!(
            "START_PRINT MESH_MIN_X={} MESH_MAX_Y={} PROBE_COUNT_X={} PROBE_COUNT_Y={}\n",
            m.min[0], m.max[1], m.count[0], m.count[1]
        )));
    }
    assert!(prepare(json!({"machine_start_gcode":start,"bed_mesh_max":"1x1"})).is_err());
}

#[test]
fn macro_calls_are_closed_and_scoped_even_inside_skipped_arms() {
    for source in [
        "START_PRINT BED={printer_model}",
        "START_PRINT X0={first_layer_print_min[1]}",
        "START_PRINT G28",
        "START_PRINT COPY=1 MIRROR=1",
        "START_PRINT COPY=1 COPY=0",
        "START_PRINT {if is_extruder_used[1]}T1_TEMP={first_layer_temperature[0]}{endif}",
        "START_PRINT {if is_extruder_used[1]}T1_TEMP={first_layer_temperature[1]}{endif}G28",
        "START_PRINT {if is_extruder_used[64]}T64_TEMP={first_layer_temperature[64]}{endif}",
        "START_PRINT {if is_extruder_used[1]}G28{endif}",
        "T[printer_model]",
        "END_PRINT",
        "START_PRINT\nG1 X20",
        "START_PRINT PROBE_COUNT_Y={bed_mesh_probe_count[2]}",
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":source})).is_err(),
            "{source}"
        );
    }
    for source in [
        "END_PRINT COOLDOWN_TIME=-1",
        "END_PRINT COOLDOWN_TIME=65536",
        "END_PRINT TOOL_NR=[initial_tool]",
        "START_PRINT",
    ] {
        assert!(
            prepare(json!({"machine_end_gcode":source})).is_err(),
            "{source}"
        );
    }
    for source in [
        "TIMELAPSE_TAKE_FRAME G28",
        "_AFTER_LAYER_CHANGE Z={printer_model}",
        "SET_PRINT_STATS_INFO TOTAL_LAYER={total_layer_count} TOTAL_LAYER={total_layer_count}",
        "SET_PRINT_STATS_INFO CURRENT_LAYER={layer_num} G28",
        "_ON_LAYER_CHANGE LAYER={layer_num}G28",
        "PRINT_END",
    ] {
        assert!(
            prepare(json!({"layer_change_gcode":source})).is_err(),
            "{source}"
        );
    }
    assert!(prepare(json!({"filament_end_gcode":"END_PRINT"})).is_err());
}

#[test]
fn filament_pressure_switches_by_model_and_nozzle() {
    let source = r#"{if printer_notes!~/.*(MK4IS|XLIS|MK4S|MK3.9S|COREONE).*/}
M900 K{if nozzle_diameter[filament_extruder_id]==0.4}0.07{else}0{endif}
{else}
M572 S{if nozzle_diameter[filament_extruder_id]==0.4}0.05{else}0{endif}
{endif}
M142 S45"#;
    for (notes, expected, other) in [
        ("other", "M900 K0.07", "M572 S"),
        ("first\nCOREONE\nlast", "M572 S0.05", "M900 K"),
        ("PRINTER_MODEL_MK3.9S", "M572 S0.05", "M900 K"),
    ] {
        let code = prepare(json!({"printer_notes":notes,"filament_start_gcode":[source]}))
            .unwrap()
            .simulation_gcode();
        assert!(code.contains(&format!("{expected}\nM142 S45")));
        assert!(!code.contains(other));
    }
    let source = r#"{if printer_notes=~/MINI/ or (printer_model=~/A\/B/ and filament_type[0]=~/PLA/)}M572 S0.012{else}M900 K0.02{endif}"#;
    for (notes, model, expected) in [
        ("MINI", "", "M572 S0.012"),
        ("prefixMINI", "X", "M900 K0.02"),
        ("", "A/B", "M572 S0.012"),
    ] {
        assert!(
            prepare(
                json!({"filament_start_gcode":source,"printer_notes":notes,"printer_model":model})
            )
            .unwrap()
            .simulation_gcode()
            .contains(expected)
        );
    }
}

#[test]
fn explicitly_marked_legacy_linear_advance_is_separate_from_modern_values() {
    let source = "M900 K{if printer_notes=~/.*MINI.*/ and nozzle_diameter[0]==0.4}0.2{else}0.04{endif}\n{if printer_notes=~/.*MINI.*/};{elsif printer_notes=~/.*BOWDEN.*/}M900 K200{else}M900 K20{endif} ; Filament gcode LA 1.0";
    for (notes, expected) in [
        ("MINI", vec!["M900 K0.2"]),
        ("BOWDEN", vec!["M900 K0.04", "M900 K200"]),
        ("", vec!["M900 K0.04", "M900 K20"]),
    ] {
        let code = prepare(json!({"filament_start_gcode":source,"printer_notes":notes}))
            .unwrap()
            .simulation_gcode();
        assert_eq!(
            code.lines()
                .filter(|s| s.starts_with("M900 "))
                .map(|s| s.split(';').next().unwrap().trim())
                .collect::<Vec<_>>(),
            expected
        );
    }
    for script in [
        source.replace("K200", "K201"),
        source.replace("K200", "K200 G28"),
        source.replace("K20{", "K20;G1 X4{"),
        "M900 K200".into(),
        "M572 S200 ; Filament gcode LA 1.0".into(),
    ] {
        assert!(
            prepare(json!({"printer_notes":"MINI","filament_start_gcode":script})).is_err(),
            "{script}"
        );
    }
}

#[test]
fn invalid_patterns_and_unknown_commands_never_activate_a_hook() {
    for condition in [
        "printer_notes=~/(/",
        "printer_notes=~/abc",
        "layer_num=~/1/",
        "printer_notes=~/a/ or unknown==1",
        "printer_notes=~/x/ G28",
        &format!("printer_notes=~/{}/", "x".repeat(513)),
    ] {
        let source = format!("{{if {condition}}}M900 K0.02{{endif}}");
        assert!(
            prepare(json!({"filament_start_gcode":source})).is_err(),
            "{condition}"
        );
    }
    for source in [
        "SET_PRESSURE_ADVANCE EXTRUDER=extruder SMOOTH_TIME=1.1",
        "SET_PRESSURE_ADVANCE EXTRUDER=extruder SMOOTH_TIME=0.1 G28",
        "MAX_FAN LINK_AUX=0 G28",
        "M573 R1",
    ] {
        assert!(
            prepare(json!({"filament_start_gcode":source})).is_err(),
            "{source}"
        );
    }
    assert!(prepare(json!({"machine_end_gcode":"M117 {position[1]}"})).is_err());
    assert!(prepare(json!({"machine_start_gcode":"G9111 bedTemp=[printer_model] extruderTemp=[first_layer_temperature[initial_tool]]"})).is_err());
}

#[test]
fn guarded_heaters_use_layer_values_and_preflight_active_temperatures() {
    let code=prepare(json!({
        "machine_start_gcode":"G9111 bedTemp=[first_layer_bed_temperature] extruderTemp=[first_layer_temperature[initial_tool]]\nM117",
        "filament_start_gcode":"{if position[2] > first_layer_height}\nM104 S[nozzle_temperature]\n{else}\nM104 S[first_layer_temperature]\n{endif}",
        "before_layer_change_gcode":"{if layer_num == 1}M104 S[nozzle_temperature] ; step down{endif}\n{if layer_z <= initial_layer_print_height + layer_height * 2}\nM109 T0 S{nozzle_temperature_initial_layer[0]}\n{else}\nM140 S{max(bed_temperature[0], bed_temperature[1])}\n{endif}",
        "layer_change_gcode":"LOG_Z\nLOG_RESUME\nLOG_EXTR\nSET_PRINT_STATS_INFO TOTAL_LAYER=[total_layer_count] CURRENT_LAYER={layer_num+1}",
        "nozzle_temperature_initial_layer":220,"nozzle_temperature":205,"cool_plate_temp_initial_layer":55,"cool_plate_temp":45
    })).unwrap().simulation_gcode();
    assert!(code.contains("G9111 bedTemp=55 extruderTemp=220\nM117\nM104 S220"));
    assert_eq!(code.matches("M104 S205 ; step down").count(), 1);
    assert_eq!(code.matches("M109 T0 S220\n").count(), 3);
    assert_eq!(
        code.matches(
            "LOG_Z\nLOG_RESUME\nLOG_EXTR\nSET_PRINT_STATS_INFO TOTAL_LAYER=10 CURRENT_LAYER="
        )
        .count(),
        10
    );
    for command in [
        "M140 S301",
        "M109 T1 S220",
        "M104 S{printer_model}",
        "{if false}M104 S20 G28{endif}",
        "{if layer_num == 9}M140 S{1/0}{endif}",
        "{if true}G92 E0{endif}",
    ] {
        assert!(
            prepare(json!({"layer_change_gcode":command})).is_err(),
            "{command}"
        );
    }
    assert!(prepare(json!({"before_layer_change_gcode":"{if false}M140 S{1/0}{endif}"})).is_ok());
}

#[test]
fn singleton_vendor_script_arrays_preserve_reset_conflict_resolution() {
    use orca_rust_core::profile::ConflictChoice;
    let mut data = json!({
        "machine_start_gcode":["PRINT_START EXTRUDER=[nozzle_temperature_initial_layer] BED=[bed_temperature_initial_layer]\nSET_PRESSURE_ADVANCE ADVANCE=0.046"],
        "before_layer_change_gcode":["G92 E0\nLOG_Z"],
        "use_relative_e_distances":false
    });
    let mut profile = Profile::from_json(&data.to_string()).unwrap();
    assert!(profile.check().is_err());
    profile.resolve_conflict(ConflictChoice::Absolute).unwrap();
    let updated: Value = serde_json::from_str(&profile.json()).unwrap();
    assert_eq!(updated["before_layer_change_gcode"], json!(["LOG_Z"]));
    assert!(
        prepare(updated)
            .unwrap()
            .simulation_gcode()
            .contains("PRINT_START EXTRUDER=200 BED=35\nSET_PRESSURE_ADVANCE ADVANCE=0.046\n")
    );
    data["use_relative_e_distances"] = json!(true);
    data["machine_start_gcode"] = json!(["M117 A", "M117 B"]);
    assert!(prepare(data).is_err());
}

#[test]
fn conditional_comments_never_become_commands() {
    let source = "; FAN {if bed_temperature[0] > 45}M106 P3 S255{elsif(bed_temperature[0] > 35)}M106 P3 S180{else}OFF{endif}\n;{if false}\n;G28\n;{else}\n;M106 P3 S{int(255*0.5)}\n;{endif}\nM117 OK";
    for (bed, expected) in [(50, "M106 P3 S255"), (40, "M106 P3 S180"), (30, "OFF")] {
        let code = prepare(json!({"cool_plate_temp":bed,"filament_start_gcode":source}))
            .unwrap()
            .simulation_gcode();
        assert!(code.contains(&format!("; FAN {expected}\n;\n;M106 P3 S127\n;\nM117 OK")));
        assert!(
            !code
                .lines()
                .any(|l| l.starts_with("M106 P3 S") || l.contains("G28"))
        );
    }
    for source in [
        ";{if true}\nG28\n;{endif}",
        ";{if true}\nM117 ACTUAL\n;{endif}",
        "{if true}\n;{endif}",
        ";{if true}\n{endif}",
        ";{if true}{else}{else}{endif}",
        ";{if unknown}G28{endif}",
        &format!(";{}{}", "{if true}".repeat(17), "{endif}".repeat(17)),
    ] {
        assert!(
            prepare(json!({"filament_start_gcode":source})).is_err(),
            "{source}"
        );
    }
}

#[test]
fn layer_conditions_see_the_planned_footprint_and_bed_zones() {
    let source = "{if layer_num == 1 and parallel_printheads_count == 1}\n{if first_layer_print_min[0] < print_bed_max[0] and first_layer_print_max[1] > print_bed_min[1]}\nM140 T3 S[bed_temperature_initial_layer_single]\n{endif}\n{endif}";
    let job =
        prepare(json!({"layer_change_gcode":source,"cool_plate_temp_initial_layer":50})).unwrap();
    assert!(job.bed_mesh().is_some());
    assert_eq!(job.simulation_gcode().matches("M140 T3 S50\n").count(), 1);
    for cmd in [
        "M140 T4 S10",
        "M140 T0 S301",
        "M140 T1 S20 G28",
        "M140 T2 S{printer_model}",
        "M84",
    ] {
        assert!(prepare(json!({"layer_change_gcode":cmd})).is_err(), "{cmd}");
    }
}

#[test]
fn printer_keywords_are_single_atoms_and_shutdown_is_scoped() {
    let startup = "PRINT_START MATERIAL=[filament_type] PROFILE=[notes] SPEED_WALL=[initial_layer_speed] ANGLE=[belt_slice_rotation_angle] BED=[hot_plate_temp_initial_layer]";
    let code=prepare(json!({"machine_start_gcode":startup,"filament_type":"PLA-CF","notes":"Dense_1","initial_layer_speed":22,"hot_plate_temp_initial_layer":65,"machine_end_gcode":"M104 S0\nM140 S0\nG92 E0\nM84"})).unwrap().simulation_gcode();
    assert!(
        code.contains(
            "PRINT_START MATERIAL=PLA-CF PROFILE=Dense_1 SPEED_WALL=22 ANGLE=45 BED=65\n"
        )
    );
    assert!(code.contains("M104 S0\nM140 S0\nG92 E0\nM84\n"));
    for notes in ["abc G28", "a\nM104", "x=0", "x;bad"] {
        assert!(prepare(json!({"notes":notes,"machine_start_gcode":startup})).is_err());
    }
    assert!(prepare(json!({"machine_start_gcode":"M84"})).is_err());
    assert!(prepare(json!({"machine_end_gcode":"M84 X"})).is_err());
}

#[test]
fn reset_after_first_layer_and_integer_conversions_are_checked() {
    let code = prepare(
        json!({"use_relative_e_distances":true,"high_precision_gcode":true,
            "before_layer_change_gcode":"{if layer_num != 0}\nG92 E0\n{endif}",
            "layer_change_gcode":"M117 {int(-2.8)} {floor(-2.1)} {ceil(2.1)} {round(2.5)}"
        }),
    )
    .unwrap()
    .simulation_gcode();
    assert_eq!(code.matches("G92 E0").count(), 9);
    assert_eq!(code.matches("M117 -2 -3 3 3").count(), 10);
    assert!(prepare(json!({"machine_start_gcode":"M117 {int(1/0)}"})).is_err());
    assert!(prepare(json!({"layer_change_gcode":"M117 {floor(2147483647.0*2)}"})).is_err());
}

#[test]
fn startup_modes_match_the_job_and_preheat_targets_keep_their_tool_suffix() {
    for relative in [true, false] {
        let start = if relative {
            "G90\nM83\nG92 E0"
        } else {
            "G90\nM82\nG92 E0"
        };
        let code = prepare(
            json!({"use_relative_e_distances":relative, "machine_start_gcode":start,
            "filament_start_gcode":"M104 S220 T0\nM104 S210 T1\nM109 S200 T2"}),
        )
        .unwrap()
        .simulation_gcode();
        assert!(code.contains(&format!(
            "{start}\nM104 S220 T0\nM104 S210 T1\nM109 S200 T2"
        )));
        assert!(
            prepare(json!({"use_relative_e_distances":!relative, "machine_start_gcode":start}))
                .is_err()
        );
    }
    assert!(
        prepare(
            json!({"use_relative_e_distances":false,"machine_start_gcode":"{if false}M83{endif}"})
        )
        .is_ok()
    );
    for line in [
        "M104 S220 T3",
        "M104 S220 T1 G28",
        "M109 S2200 T1",
        "M104 S{printer_model} T0",
        "M104 T1 S220",
    ] {
        assert!(
            prepare(json!({"filament_start_gcode":line})).is_err(),
            "{line}"
        );
    }
    assert!(prepare(json!({"machine_end_gcode":"G90"})).is_err());
}

#[test]
fn lh_quiet_mode_reads_the_process_and_restricts_both_branches() {
    let source = "_SP_PRINT_START LANE=[initial_tool] TEMP=[nozzle_temperature_initial_layer]\nPRINT_START_LHS BED=[bed_temperature_initial_layer_single] HOTEND=[nozzle_temperature_initial_layer] AUTOMESH=1 AUTOPURGE=1 QUIETMODE={if print_preset =~ /.*Quiet.*/ }1{else}0{endif}";
    for (name, quiet) in [("Fine Quiet", 1), ("Standard", 0)] {
        let code = prepare(json!({"machine_start_gcode":source,"print_settings_id":name}))
            .unwrap()
            .simulation_gcode();
        assert!(code.contains(&format!("_SP_PRINT_START LANE=0 TEMP=200\nPRINT_START_LHS BED=35 HOTEND=200 AUTOMESH=1 AUTOPURGE=1 QUIETMODE={quiet}\n")));
    }
    for line in [
        source.replace("}0{endif}", "}0 G28{endif}"),
        source.replace("TEMP=", "BED="),
        source.replace("AUTOMESH=1", "AUTOMESH=2"),
        "START_PRINT PURGE_SPEED=2 G28".into(),
        "START_PRINT PRESSURE_ADVANCE_SMOOTH_TIME=1.1".into(),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":line})).is_err(),
            "{line}"
        );
    }
}

#[test]
fn parking_at_job_end_uses_the_bed_and_the_last_layer() {
    let source = "{if max_layer_z < printable_height}G1 Z{z_offset+min(max_layer_z+2, printable_height)} F600 ; lift{endif}\nG1 X5 Y{print_bed_max[1]*0.8} F{travel_speed*60} ; present print\n{if max_layer_z < max_print_height*0.6}G1 Z{printable_height*0.6} F600 ; up{endif}\nM84 X Y E";
    let job =
        prepare(json!({"machine_end_gcode":source, "travel_speed":70,"z_offset":0.1})).unwrap();
    let code = job.simulation_gcode();
    assert!(code.contains(
        "G1 Z4.1 F600 ; lift\nG1 X5 Y80 F4200 ; present print\nG1 Z60 F600 ; up\nM84 X Y E\n"
    ));
    let plain = prepare(json!({"travel_speed":70,"z_offset":0.1})).unwrap();
    assert_eq!(job.usage().length, plain.usage().length);
}

#[test]
fn final_retraction_is_bounded_and_respects_the_extrusion_mode() {
    let relative_lift = "G91\nG1 Z3 E-2 F600\nG90";
    assert!(
        prepare(json!({"use_relative_e_distances":false,"machine_end_gcode":relative_lift}))
            .unwrap()
            .simulation_gcode()
            .contains(relative_lift)
    );
    let source = "G92 E0\nG1 E-4.0 F3600; retract\nG91\nG1 Z3;\nG90\nG0 X110 Y200 F3600\nprint_end";
    for relative in [true, false] {
        let job = prepare(json!({"use_relative_e_distances":relative,"machine_end_gcode":source}))
            .unwrap();
        assert!(job.simulation_gcode().contains(source));
    }
    for source in [
        "G1 E-3 F3600",
        "G92 E0\nG1 E-1\nG1 E-2",
        "{if false}G92 E0{endif}\nG1 E-1",
    ] {
        assert!(
            prepare(json!({"use_relative_e_distances":false,"machine_end_gcode":source})).is_err()
        );
    }
    let source = "G1 E-2.5 F2100\nG92 E0.0\nG1{if max_layer_z < printable_height} Z{z_offset+min(max_layer_z+30, printable_height+0.2)}{endif} E-1.5 F720 ; retract\nG4";
    for (height, expected) in [
        (100, "G1 Z32 E-1.5 F720 ; retract"),
        (2, "G1 E-1.5 F720 ; retract"),
    ] {
        assert!(
            prepare(json!({"printable_height":height,"machine_end_gcode":source}))
                .unwrap()
                .simulation_gcode()
                .contains(expected)
        );
    }
}

#[test]
fn parking_rejects_bad_axes_unsafe_arguments_and_other_hooks() {
    for source in [
        "G1 X2 X3",
        "G1 X2 G28",
        "G1 X2E4",
        "G1 F900",
        "G1 Z-0.1",
        "G1 XNaN",
        "G1 F0 X1",
        "G1 X{printer_model}",
        "G1 X{1/0}",
        "G1 E1",
        "G1 E{1}",
        "G1 E-201",
        "G1 Z{0-1}",
        "G0 Y10001",
        "G1 X{1e9}",
        "G91\nG1 Z3",
        "G91\n{if false}G90{endif}",
        "{if false}G1 X1 M104 S0{endif}",
        "{if true}G1 X2 ; stop{endif}G28",
        "G1{if true} Z1{endif} F600",
        "G1{if true} Z2 G28{endif} E-1",
        "M84 X Y E G28",
        "M106 S0 P2 G28",
        "G28",
        "G2 X1 Y2",
    ] {
        assert!(
            prepare(json!({"machine_end_gcode":source,"printer_model":"0 G28"})).is_err(),
            "{source}"
        );
    }
    for key in [
        "file_start_gcode",
        "machine_start_gcode",
        "filament_start_gcode",
        "filament_end_gcode",
        "before_layer_change_gcode",
        "layer_change_gcode",
        "time_lapse_gcode",
        "printing_by_object_gcode",
    ] {
        assert!(prepare(json!({(key):"G1 X10 Y10 F3000"})).is_err(), "{key}");
    }
}

#[test]
fn parking_outside_comment_and_terminal_homing_follow_the_active_branch() {
    let home = "G28\nM104 S0\nM84 ; disable motors";
    assert!(
        prepare(json!({"machine_end_gcode":home}))
            .unwrap()
            .simulation_gcode()
            .contains(home)
    );
    for height in [2, 100] {
        let script = "G90\nM83\nG1 X5 Y10 E-2 F2400\n{if max_layer_z < printable_height}G1 Z4 F600{endif} ; lift\nG28 X Y\nM84";
        let code=prepare(json!({"printable_height":height, "use_relative_e_distances":false,"machine_end_gcode":script})).unwrap().simulation_gcode();
        let lift = if height == 2 {
            "; lift"
        } else {
            "G1 Z4 F600 ; lift"
        };
        assert!(code.contains(&format!("G1 X5 Y10 E-2 F2400\n{lift}\nG28 X Y\nM84")));
    }
    for source in [
        "G91\nG1 Z2\nG28",
        "G1 Z2\nG28\nG0 X2",
        "G1 Z2\nG28\nG28",
        "G1 Z2\nG28 X Y Z",
        "M84\nG1 X3",
        "M18\nG28",
        "G1 Z3\nM84\nG28",
        "G1 Z2\nG28 X Y G0 X1",
        "G1 Z2\nG28 X Y\n{if true}G1 Y2{endif}",
    ] {
        assert!(
            prepare(json!({"machine_end_gcode":source})).is_err(),
            "{source}"
        );
    }
}

#[test]
fn priming_hands_the_selected_modes_back_to_the_first_layer() {
    for relative in [false, true] {
        let start = if relative { "M82" } else { "M83" };
        let script = format!(
            "G90\n{start}\nM140 S[bed_temperature_initial_layer_single]\nM104 S150\nG4 S10\nG28\nG1 Z50 F240\nG1 X2 Y10 F3000\nM190 S[bed_temperature_initial_layer_single]\nM109 S[nozzle_temperature_initial_layer]\nG92 E0\nG1 Y140 E10 F1500 ; prime\nG92 E0"
        );
        let job=prepare(json!({"machine_start_gcode":script,"filament_start_gcode":"M117 Loaded","use_relative_e_distances":relative})).unwrap();
        let plain = prepare(json!({"use_relative_e_distances":relative})).unwrap();
        let code = job.simulation_gcode();
        let plain_code = plain.simulation_gcode();
        let modes = if relative {
            "G90\nG21\nM83\n"
        } else {
            "G90\nG21\nM82\nG92 E0\n"
        };
        assert!(code.contains(&format!(
            "G1 Y140 E10 F1500 ; prime\nG92 E0\nM117 Loaded\n{modes}"
        )));
        assert_eq!(code.matches("M190 S").count(), 1);
        assert_eq!(code.matches("M104 S150").count(), 1);
        assert_eq!(
            code.split_once(";LAYER:0").unwrap().1,
            plain_code.split_once(";LAYER:0").unwrap().1
        );
        assert_eq!(job.usage().length, plain.usage().length);
        assert!(job.estimate().seconds > plain.estimate().seconds + 10.);
    }
}

#[test]
fn startup_motion_requires_a_complete_sequence_and_numeric_words() {
    let source = "M220 S100\nM221 S100\nG28\nG1 X-2.1 Z2 F{travel_speed*60}\nM190 S[bed_temperature_initial_layer[initial_no_support_extruder]]\nM109 S[first_layer_temperature]\nT[initial_no_support_extruder]\nG1 Y100 E{10+5} F1500\nG92 E0.0";
    let job = prepare(
        json!({"machine_start_gcode":source,"travel_speed":70,"cool_plate_temp_initial_layer":55}),
    )
    .unwrap();
    assert!(
        job.simulation_gcode()
            .contains("G1 X-2.1 Z2 F4200\nM190 S55\nM109 S200\nT0\nG1 Y100 E15 F1500\nG92 E0.0")
    );
    for bad in [
        "G28",
        "G1 X10",
        "G1 X1\nG28",
        "G28\nG1 X1 E201",
        "G28\nG1 E{300}",
        "G28\nG1 Z{layer_z}",
        "G28\nG1 E{printer_model}",
        "G28\nG1 X1 G0 Y2",
        "G28\nG1 X1\n{if false}G1 E1 G28{endif}",
        "{if false}G28{endif}\nG1 X1",
        "G28\nG1 Y1\nG4 S10 G28",
        "G28\nG1 Y1\nM204 S2000 G28",
        "G28\nG1 X3\nT1",
        "G28\nG1 X1\nG28",
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad,"printer_model":"0 G28"})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn firmware_homed_purge_requires_the_wait_and_explicit_modes() {
    let script = "M104 S[nozzle_temperature_initial_layer] T0\nG90\nM83\nG1 Z5 F2400\nT[initial_extruder]\nM109 S[nozzle_temperature_initial_layer] T[initial_extruder]\nG1 E5 F{filament_max_volumetric_speed[initial_no_support_extruder]/2*60}";
    let code = prepare(json!({"machine_start_gcode":script,"filament_max_volumetric_speed":12}))
        .unwrap()
        .simulation_gcode();
    assert!(code.contains("M109 S200 T0\nG1 E5 F360\nG90\nG21\nM83\n"));
    for bad in [
        script.replace("M109", "M104"),
        script.replace("M83", "M82"),
        script.replace("G90", ""),
        script.replace("T0", "T1"),
        script.replace("T0", "T0 G28"),
    ] {
        assert!(prepare(json!({"machine_start_gcode":bad})).is_err());
    }
}

#[test]
fn creality_firmware_start_checks_the_first_tool_heaters_and_mode_reset() {
    let source = "START_PRINT EXTRUDER_TEMP=[nozzle_temperature_initial_layer] BED_TEMP=[bed_temperature_initial_layer_single]\nT[initial_no_support_extruder]\nM204 S2000\nM109 S[nozzle_temperature_initial_layer]\nG1 Z3 F600\nM83\nG92 E0\nG1 Z1 F600";
    for heater in ["M109", "M104"] {
        let start = source
            .replace("M109", heater)
            .replace("G92 E0", "G1 X12 E4 F1200\nG92 E0");
        let job=prepare(json!({"machine_start_gcode":start,"use_relative_e_distances":false,"cool_plate_temp_initial_layer":55})).unwrap();
        let code = job.simulation_gcode();
        assert!(code.contains(&format!("START_PRINT EXTRUDER_TEMP=200 BED_TEMP=55\nT0\nM204 S2000\n{heater} S200\nG1 Z3 F600\nM83\nG1 X12 E4 F1200\nG92 E0\nG1 Z1 F600\nG90\nG21\nM82\nG92 E0")));
        let plain =
            prepare(json!({"use_relative_e_distances":false,"cool_plate_temp_initial_layer":55}))
                .unwrap()
                .simulation_gcode();
        assert_eq!(
            code.split_once(";LAYER:0").unwrap().1,
            plain.split_once(";LAYER:0").unwrap().1
        );
    }
    for bad in [
        source.replace("G1 Z3", "G1 E3"),
        source.replace("M83", "M82"),
        source.replace("G92 E0", ""),
        source.replace("M109 S[nozzle_temperature_initial_layer]", "M109 S0"),
        source.replace("M109", "M140"),
        source.replace("T[initial_no_support_extruder]", "T1"),
        source.replace(" BED_TEMP=[bed_temperature_initial_layer_single]", ""),
        source.replace("G92 E0", "G1 X1 E201\nG92 E0"),
        source.replace("G92 E0", "G1 X1 G28\nG92 E0"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn guider_requires_heater_waits_and_a_purge() {
    let script = "START_GCODE\nM190 S55\nM109 S210\nG90\nM83\nG1 Z0.3 F6000\nG1 Y2 E30 F1800";
    assert!(
        prepare(json!({"machine_start_gcode":script}))
            .unwrap()
            .simulation_gcode()
            .contains(script)
    );
    for bad in [
        script.replace("M190", "M140"),
        script.replace("M109", "M104"),
        script.replace(" E30", ""),
        script.replace("M83", "M82"),
        script.replace("START_GCODE", "START_GCODE G28"),
        "START_GCODE".into(),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn idex_modes_require_homing_and_both_paired_temperatures() {
    let script = "G28\nIDEX_COPY\nSTART_PRINT EXTRUDER_TEMP={first_layer_temperature[0]},{first_layer_temperature[1]} EXTRUDER_OTHER_LAYER_TEMP={temperature[0]},{temperature[1]} BED_TEMP=[first_layer_bed_temperature] INITIAL_TOOL={initial_tool} TOTAL_LAYER_COUNT={total_layer_count} X0={first_layer_print_min[0]} Y0={first_layer_print_min[1]} X1={first_layer_print_max[0]} Y1={first_layer_print_max[1]}";
    for mode in ["IDEX_COPY", "IDEX_MIRROR"] {
        let code=prepare(json!({"machine_start_gcode":script.replace("IDEX_COPY",mode),"nozzle_temperature_initial_layer":230,"nozzle_temperature":205,"cool_plate_temp_initial_layer":60})).unwrap().simulation_gcode();
        assert!(code.contains(&format!("G28\n{mode}\nSTART_PRINT EXTRUDER_TEMP=230,230 EXTRUDER_OTHER_LAYER_TEMP=205,205 BED_TEMP=60 INITIAL_TOOL=0 TOTAL_LAYER_COUNT=10 X0=")));
    }
    for bad in [
        script.replace("G28", ""),
        script.replace("IDEX_COPY", "IDEX_COPY\nIDEX_MIRROR"),
        script.replace(",{temperature[1]}", ""),
        script.replace("IDEX_COPY", "IDEX_COPY G28"),
        format!("{script}\nG1 X50"),
        "IDEX_COPY".into(),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn one_clock_for_all_script_events_with_unpadded_integer_fields() {
    let script = "M117 [timestamp] [year] [month] [day] {hour} {minute} {second}";
    let job = prepare(json!({"machine_start_gcode":script,"machine_end_gcode":script})).unwrap();
    let code = job.simulation_gcode();
    let lines = code
        .lines()
        .filter(|line| line.starts_with("M117 "))
        .collect::<Vec<_>>();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], lines[1]);
    let fields = lines[0].split_ascii_whitespace().collect::<Vec<_>>();
    let nums = fields[2..]
        .iter()
        .map(|word| {
            let n = word.parse::<u32>().unwrap();
            assert_eq!(*word, n.to_string());
            n
        })
        .collect::<Vec<_>>();
    assert_eq!(
        fields[1],
        format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}",
            nums[0], nums[1], nums[2], nums[3], nums[4], nums[5]
        )
    );
    assert!(prepare(json!({"machine_start_gcode":"M117 {hour[0]}"})).is_err());
}

#[test]
fn signed_parking_preserves_the_literal_and_closes_the_relative_block() {
    for source in [
        "G91\nG1 Z+10 F3600\nG90\nG1 X-10 Y+20 F3000\nM84\nM355 S0",
        "G91\nG1 E-1 F300\nG1 Z+0.5 F6000\nG28\nG90",
        "M1002\nM221 T0 S100\nG91\nG1 Z+0.5 E-5 X-20 Y-20 F9000.00\nG28 X0 Y0\nM84\nG90",
        "G91\nG1 Z+15 X-10 Y-10 E-7 F6000\nG28 X0 Y0\nM104 S0\nM140 S0\nM84",
        "G92 E1\nG1 E-1 F300\nG28 X0 Y0\nM18",
    ] {
        for relative in [true, false] {
            let code =
                prepare(json!({"use_relative_e_distances":relative,"machine_end_gcode":source}))
                    .unwrap()
                    .simulation_gcode();
            assert!(code.contains(source), "{source}");
        }
    }
    for source in [
        "G91\nG1 Z+2\nG28\nG1 X1\nG90",
        "G91\nG1 Z+2\nM84\nG28\nG90",
        "G91\nG1 Z+2\nG28\n{if false}M84{endif}",
        "G91\nG1 Z+2\nM84",
        "G91\nG1 Z+2\nG28 X0 Y0\nG28\nG90",
        "G1 Z++1",
        "G1 Z+-1",
        "G1 X-+2",
        "G1 X+1e2",
        "G1 E+1",
        "G1 X+1 F+0",
        "G1 X+10001",
        "G1 Z+2+3",
        "G1 Z+{1}",
        "G1 Z+1 G28",
        "G92 E1\nG1 E-1\nG1 E-2",
        "M1002 G28",
        "M355 S0 G28",
        "G28 X0 Y0 Z0\nM84",
    ] {
        assert!(
            prepare(json!({"use_relative_e_distances":false,"machine_end_gcode":source})).is_err(),
            "{source}"
        );
    }
}

#[test]
fn speed_expressions_use_the_active_tool_and_machine_axis_limits() {
    let source = "G92 E0\nG1 E-8 F{retraction_speed[0]*60}\nG1 X1 F{machine_max_speed_x[0]*60}\nG1 Z3 F{machine_max_speed_z[0]*60}\nM117 {machine_max_speed_y} {machine_max_speed_e[0]} {deretraction_speed[0]}";
    let job=prepare(json!({"machine_end_gcode":source,"machine_max_speed_x":180,"machine_max_speed_z":7.5,"machine_max_speed_y":230,"machine_max_speed_e":65,"retraction_speed":25.5,"deretraction_speed":32})).unwrap();
    assert!(
        job.simulation_gcode()
            .contains("G1 E-8 F1530\nG1 X1 F10800\nG1 Z3 F450\nM117 230 65 32")
    );
    for field in [
        "retraction_speed[1]",
        "machine_max_speed_x[2]",
        "machine_max_speed_z[0]*50000",
    ] {
        let start = format!("G1 X0 F{{{field}}}");
        assert!(
            prepare(json!({"machine_end_gcode":start})).is_err(),
            "{field}"
        );
    }
}

#[test]
fn first_layer_clearance_is_a_single_guarded_z_only_move() {
    let block = "{if layer_num <= 0}\nG91\nG1 Z+10 F1200\nG90\n{endif}";
    let source = format!(
        ";BEFORE_LAYER_CHANGE\n;[layer_z]\n{{if layer_num != 0}}\nG92 E0\n{{endif}}\n{block}"
    );
    let job = prepare(json!({"before_layer_change_gcode":source})).unwrap();
    let code = job.simulation_gcode();
    assert_eq!(code.matches("G91\nG1 Z+10 F1200\nG90").count(), 1);
    let (first, later) = code.split_once(";LAYER:1\n").unwrap();
    assert!(first.contains("G1 Z+10 F1200"));
    assert!(!later.contains("G91"));
    assert_eq!(later.matches("G92 E0").count(), 9);
    assert!(prepare(json!({"layer_change_gcode":block})).is_err());
    for bad in [
        block.replace("<= 0", ">= 0"),
        block.replace("G90\n", ""),
        block.replace("Z+10", "Z-10"),
        block.replace("Z+10", "Z+0"),
        block.replace("Z+10", "X+10"),
        block.replace("Z+10", "Z+10 E-1"),
        block.replace("F1200", "F1200 G28"),
        block.replace("F1200", "F0"),
        block.replace("F1200", "F120001"),
        block.replace("G90", "{if true}G90{endif}"),
        format!("{block}\n{block}"),
        format!("{{if false}}\n{block}\n{{endif}}"),
    ] {
        assert!(
            prepare(json!({"before_layer_change_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn wall_flow_uses_profile_width_fallbacks_and_the_material_cap() {
    for (width, general, diameter, limit, expected) in [
        ("0.4", "0.5", 1.75, 50., "4.28496"),
        ("112%", "0.4", 1.75, 50., "23.005"),
        ("0", "0.52", 1.75, 50., "5.72496"),
        ("0", "110%", 1.75, 50., "22.585"),
        ("0", "0", 2.85, 50., "33.685"),
        ("0.4", "0.4", 1.75, 1.5, "1.5"),
        ("0.4", "0.4", 1.75, 0., "0"),
    ] {
        let job=prepare(json!({"outer_wall_line_width":width,"line_width":general,"filament_diameter":diameter,
            "filament_max_volumetric_speed":limit,"machine_start_gcode":"M117 flow {outer_wall_volumetric_speed}"})).unwrap();
        assert!(
            job.simulation_gcode()
                .contains(&format!("M117 flow {expected}\n")),
            "{width} {general}"
        );
    }
    let script = "G28\nG1 X1 F{outer_wall_volumetric_speed * 150}\nSET_PRINT_STATS_INFO TOTAL_LAYER=[total_layer_count]";
    let job=prepare(json!({"machine_start_gcode":script,"outer_wall_line_width":0.4,"outer_wall_speed":35,"filament_max_volumetric_speed":12})).unwrap();
    assert!(
        job.simulation_gcode()
            .contains("G1 X1 F374.934\nSET_PRINT_STATS_INFO TOTAL_LAYER=10")
    );
    assert!(
        prepare(json!({"machine_start_gcode":script,"filament_max_volumetric_speed":0})).is_err()
    );
    assert!(
        prepare(json!({"machine_start_gcode":"M117 {outer_wall_volumetric_speed[0]}"})).is_err()
    );
}

#[test]
fn only_the_selected_axis_value_is_evaluated_but_both_arms_must_parse() {
    let source = "G28\nSTART_PRINT\nG28\nG90\nM83\nG1 X{if first_layer_print_size[0] > 50}{min(print_bed_max[0],60)}{else}{10+5}{endif} Y5 F1200";
    for (limit, x) in [("50", 15), ("1", 60)] {
        let script = source.replace("> 50", &format!("> {limit}"));
        let code = prepare(json!({"machine_start_gcode":script}))
            .unwrap()
            .simulation_gcode();
        assert!(code.contains(&format!("G1 X{x} Y5 F1200")));
    }
    assert!(
        prepare(json!({"machine_start_gcode":source.replace("min(print_bed_max[0],60)","1/0")}))
            .is_ok()
    );
    for bad in [
        source.replace("START_PRINT", "G90"),
        source.replace("START_PRINT", "START_PRINT\nG28\nSTART_PRINT"),
        source.replace("START_PRINT", "G1 X0\nSTART_PRINT"),
        source.replace("10+5", "10001"),
        source.replace("10+5", "1/0"),
        source.replace("min(print_bed_max[0],60)", "0} G28 {0"),
        source.replace("{endif}", "{endif} M104 S0"),
        source.replace("{else}", ""),
        source.replace("10+5", "printer_model"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn tool_guards_validate_inactive_heaters_and_preserve_the_logical_slot() {
    let script = "M107\nM190 S[bed_temperature_initial_layer_single]\n{if is_extruder_used[0]}M104 T0 S{nozzle_temperature_initial_layer[0]}\n{endif}{if is_extruder_used[1]}M104 T1 S{nozzle_temperature_initial_layer[1]}\n{endif}{if is_extruder_used[0]}M109 T0 S{nozzle_temperature_initial_layer[0]}\n{endif}{if is_extruder_used[1]}M109 T1 S{nozzle_temperature_initial_layer[1]}\n{endif}G28\nG90\nT[initial_tool]";
    let end = "{if is_extruder_used[0]}M104 T0 S0{endif}\n{if is_extruder_used[1]}M104 T1 S0{endif}\nM117 {is_extruder_used[initial_tool]} {is_extruder_used[63]}";
    let code=prepare(json!({"machine_start_gcode":script,"machine_end_gcode":end,"nozzle_temperature_initial_layer":235,"cool_plate_temp_initial_layer":55})).unwrap().simulation_gcode();
    assert!(
        code.contains("M107\nM190 S55\nM104 T0 S235\nM109 T0 S235\nG28\nG90\nT0\nG90\nG21\nM83")
    );
    assert!(code.contains("M104 T0 S0\nM117 true false"));
    assert!(!code.contains("M104 T1") && !code.contains("M109 T1"));
    for bad in [
        script.replace("M104 T1", "M104 T0"),
        script.replace("M109 T1", "M109 T1 G28"),
        script.replace("layer[1]", "layer[0]"),
        script.replace("used[1]", "used[64]"),
        script.replace("used[0]", "used[01]"),
        script.replace("G90", "G91"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
    for bad in [
        end.replace("T1 S0", "T1 S240"),
        end.replace("used[1]", "used[0]"),
        end.replace("T1 S0", "T1 S0 G28"),
    ] {
        assert!(prepare(json!({"machine_end_gcode":bad})).is_err(), "{bad}");
    }
}

#[test]
fn leveling_is_timed_once_after_homing_and_before_priming() {
    for model in ["Creality Ender-3", "Bambu Lab X1"] {
        let job = |probe: &str| {
            prepare(json!({"printer_model":model,"machine_start_gcode":
                format!("G28\n{probe}\nM420 S1\nG1 Z5 F300\nG1 E5 F1200")}))
            .unwrap()
        };
        let base = job(";G29");
        let probing = job("G29\nG29");
        let code = probing.simulation_gcode();
        assert!(code.contains("G28\nG29\nG29\nM420 S1\nG1 Z5 F300"));
        let extra = if model.starts_with("Bambu") { 0. } else { 260. };
        let (a, b) = (base.estimate(), probing.estimate());
        assert!((b.seconds - a.seconds - extra).abs() < 1e-6);
        assert!((b.layers[0] - a.layers[0] - extra).abs() < 1e-6);
        assert_eq!(a.layers[1..], b.layers[1..]);
        assert_eq!(base.usage().length, probing.usage().length);
    }
}

#[test]
fn leveling_requires_a_complete_start_even_after_branch_selection() {
    for prefix in [
        "G28\nG34\nG29",
        "G28\nQUAD_GANTRY_LEVEL\nG28\nBED_MESH_CALIBRATE",
        "G28\nG0 Z50 F600\nG28 Z\nG29",
        "G91\nG1 Z10 F300\nG90\nG28\nM420 S1",
    ] {
        let job = prepare(json!({"machine_start_gcode":format!("{prefix}\nG1 X5 F600")})).unwrap();
        assert!(job.simulation_gcode().contains(prefix));
    }
    for bad in [
        "G29",
        "M420 S1",
        "G28 Z\nG29",
        "G28\nG29 X5",
        "G28\nM420 S1 G29",
        "G28\nG1 E1\nG29",
        "G28\nG1 E1\nM420 S1",
        "G28\nQUAD_GANTRY_LEVEL\nG28",
        "G28\nG34",
        "G28\nG28 Z",
        "G28\nM970 Q1 A10 B10 C130 K0",
        "G91\nG1 X1 Z10 F300\nG90\nG28",
        "G91\nG1 Z10 F300\nG28",
        "G90\nM83\nM109 S220\n{if false}G28{endif}\nG29\nG1 E5",
        "G28\n{if false}G29 G0{endif}",
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":format!("{bad}\nG1 X5 F600")})).is_err(),
            "{bad}"
        );
    }
    for key in [
        "machine_end_gcode",
        "layer_change_gcode",
        "filament_start_gcode",
    ] {
        assert!(prepare(json!({key:"G29"})).is_err());
    }
}

#[test]
fn plate_name_and_indexed_hot_target_are_independent() {
    for plate in ["Cool Plate", "High Temp Plate", "Textured PEI Plate"] {
        let job=prepare(json!({"machine_start_gcode":"; Plate {curr_bed_type}\nM140 S{hot_plate_temp_initial_layer[0]}",
            "curr_bed_type":plate,"cool_plate_temp_initial_layer":45,"hot_plate_temp_initial_layer":67})).unwrap();
        assert!(
            job.simulation_gcode()
                .contains(&format!("; Plate {plate}\nM140 S67"))
        );
    }
    assert!(
        prepare(json!({"machine_start_gcode":"M140 S{hot_plate_temp_initial_layer[1]}"})).is_err()
    );
}

#[test]
fn vibration_test_requires_the_complete_factory_order() {
    let source = "G0 Z20 F9000\nG92 E0; G1 E-10 F1200\nG28\nM970 Q1 A10 B10 C130 K0\nM970 Q1 A10 B131 C250 K1\nM974 Q1 S1 P0\nM970 Q0 A10 B10 C130 H20 K0\nM970 Q0 A10 B131 C250 K1\nM974 Q0 S1 P0\nM220 S100\nM221 S100\nG29\nG90\nG1 Z2 F3000";
    let job = prepare(json!({"machine_start_gcode":source})).unwrap();
    assert!(job.simulation_gcode().contains(source));
    for invalid in [
        source.replace("G29", ""),
        source.replace("M974 Q0 S1 P0", "M974 Q1 S1 P0"),
        source.replace("G0 Z20", "G0 Z21"),
        source.replace("M220 S100", "G1 X4\nM220 S100"),
    ] {
        assert!(prepare(json!({"machine_start_gcode":invalid})).is_err());
    }
}

#[test]
fn vendor_layer_comments_do_not_redistribute_the_estimated_time() {
    let base = prepare(json!({"disable_m73":false})).unwrap();
    let marked = prepare(json!({"disable_m73":false,
        "machine_start_gcode":";LAYER_COUNT:10\n;LAYER:0",
        "before_layer_change_gcode":";BEFORE_LAYER_CHANGE\n;LAYER:{layer_num+1}"}))
    .unwrap();
    assert_eq!(marked.estimate().layers, base.estimate().layers);
    let code = marked.simulation_gcode();
    assert_eq!(code.matches(";LAYER:").count(), 21);
    assert_eq!(
        code.lines()
            .filter(|l| l.starts_with("M73 "))
            .collect::<Vec<_>>(),
        base.simulation_gcode()
            .lines()
            .filter(|l| l.starts_with("M73 "))
            .collect::<Vec<_>>()
    );
    assert!(code.find("M73 ").unwrap() > code.find(";LAYER:0").unwrap());
}

#[test]
fn radius_priming_preserves_both_sweeps_and_requires_a_known_approach() {
    let source = "G90\nG28\nM109 S220\nG1 X-50 Y-124.8 Z0.4 F5000\nG1 Z0.3 F1000\nG3 X50 Y-124.8 R134.4 E40 F600 ; arc\nG92 E0";
    let short = prepare(json!({"machine_start_gcode":source})).unwrap();
    let long = prepare(
        json!({"machine_start_gcode":source.replace("G3","G2").replace("R134.4","R-134.4")}),
    )
    .unwrap();
    let spaced = source.replace("G1 X-50 Y-124.8", "G1\u{a0}X-50\u{a0}Y-124.8");
    let other = prepare(json!({"machine_start_gcode":spaced})).unwrap();
    assert!(other.simulation_gcode().contains(&spaced));
    assert!(short.simulation_gcode().contains(source));
    assert!(
        long.simulation_gcode()
            .contains("G2 X50 Y-124.8 R-134.4 E40 F600 ; arc")
    );
    assert!(long.estimate().seconds > short.estimate().seconds + 50.);
    assert_eq!(long.usage().length, short.usage().length);
    for bad in [
        source.replace("G90", ""),
        source.replace("G28", ""),
        source.replace("M109 S220", ""),
        source.replace("X-50", ""),
        source.replace("X-50", "X50"),
        source.replace("G1 Z0.3", "G1\u{a0}X-350\nG1 Z0.3"),
        source.replace("R134.4", "R49.999"),
        source.replace("R134.4", "R0"),
        source.replace("R134.4", "R{134.4}"),
        source.replace("R134.4", "R-1e4"),
        source.replace("R134.4", "R100 R100"),
        source.replace("R134.4", "R100 I10"),
        source.replace("E40", "E-40"),
        source.replace("E40", "E201"),
        source.replace("F600", "F600 G28"),
        source.replace("F600", "F0"),
        source.replace("M109 S220", "{if false}M109 S220{endif}"),
        source.replace("G3", "{if false}G3 X50 Y1 R3 E1 F600{endif}\nG3"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
    for key in [
        "layer_change_gcode",
        "machine_end_gcode",
        "filament_start_gcode",
    ] {
        assert!(prepare(json!({key:"G3 X10 Y10 R15 E1 F600"})).is_err());
    }
}

#[test]
fn recovery_and_adaptive_mesh_are_checked_as_a_whole() {
    let source = "G31\nsave_last_file\nSAVE_VARIABLE VARIABLE=was_interrupted VALUE=True\nG21\nG91\nG28\nG90\nG1 X0 Y0 F3000\nM109 S220\nM190 S55\nBED_MESH_CALIBRATE ADAPTIVE=1 ADAPTIVE_MARGIN=5\nM83\nG1 X20 Y0 E24 F750\nM82\nG92 E0";
    let job = prepare(json!({"machine_start_gcode":source})).unwrap();
    assert!(job.simulation_gcode().contains(source));
    for bad in [
        source.replace("G31", ""),
        source.replace("was_interrupted", "other"),
        source.replace("VALUE=True", "VALUE=True G28"),
        source.replace("G28\nG90", "G28"),
        source.replace("M109 S220", ""),
        source.replace("MARGIN=5", "MARGIN=6"),
        source.replace("BED_MESH_CALIBRATE", "G1 E1\nBED_MESH_CALIBRATE"),
        source.replace("G1 X20 Y0 E24 F750", ""),
        "save_last_file".to_string(),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn forwarded_camera_commands_are_guarded_and_never_advance_the_planner() {
    let script = "{if !spiral_mode && print_sequence != \"by object\" && layer_num != 0}\nM5001 G92 E0\nM5001 G17\nM5001 G2 Z{layer_z + 0.4} I0.86 J0.86 P1 F20000\nM5001 G1 X0 Y180 F24000\nM5001 P15\nM5001 M400 P300\nM5001 G92 E0\n{endif}";
    let base = prepare(json!({"printer_structure":"i3"})).unwrap();
    for target in ["X0 Y180", "X267 Y110"] {
        let job = prepare(
            json!({"time_lapse_gcode":script.replace("X0 Y180",target),"printer_structure":"i3"}),
        )
        .unwrap();
        let code = job.simulation_gcode();
        assert_eq!(code.matches("M5001 P15").count(), 9);
        assert!(code.contains("M5001 G2 Z0.8 "));
        assert!(!code.split_once(";LAYER:1\n").unwrap().0.contains("M5001"));
        assert_eq!(base.estimate().seconds, job.estimate().seconds);
    }
    let sequential =
        prepare(json!({"time_lapse_gcode":script,"print_sequence":"by object"})).unwrap();
    assert!(!sequential.simulation_gcode().contains("M5001"));
    for bad in [
        script.replace("layer_num != 0", "true"),
        script.replace("M5001 G17", ""),
        script.replace("P15", "P15 G28"),
        script.replace("X0", "X10"),
        script.replace("layer_z + 0.4", "layer_z + 1"),
        "M5001 G92 E0".to_string(),
    ] {
        assert!(prepare(json!({"time_lapse_gcode":bad})).is_err(), "{bad}");
    }
    assert!(prepare(json!({"machine_start_gcode":script})).is_err());
}

#[test]
fn filament_and_parking_position_include_machine_z_offset() {
    for offset in [0., 0.12, -0.05] {
        let job=prepare(json!({
            "z_offset":offset,
            "filament_start_gcode":["M117 FIRST {position[2]} {layer_z}"],
            "machine_end_gcode":"M117 END {position[2]} {layer_z}\nG2 Z{position[2]+3} I0.86 J0.86 P1 F10000 ; up\nG3 I0 J1 Z{max_layer_z+0.5} F3000"
        })).unwrap();
        let code = job.simulation_gcode();
        assert!(code.contains(&format!("M117 FIRST {offset} 0\n")));
        assert!(code.contains(&format!(
            "M117 END {} 2\nG2 Z{} I0.86 J0.86 P1 F10000 ; up\nG3 I0 J1 Z2.5 F3000\n",
            2. + offset,
            5. + offset
        )));
    }
}

#[test]
fn parking_arcs_require_a_single_absolute_turn_without_extrusion() {
    let source = "G2 I1 J0 Z{max_layer_z+0.5} F3000";
    for key in [
        "filament_start_gcode",
        "filament_end_gcode",
        "machine_start_gcode",
        "layer_change_gcode",
    ] {
        assert!(prepare(json!({(key):source})).is_err(), "{key}");
    }
    for bad in [
        format!("G28\n{source}"),
        format!("M84\n{source}"),
        format!("G91\n{source}\nG90"),
        source.replace("I1", "I0"),
        source.replace("I1", "I1 I2"),
        source.replace("I1", "I1e2"),
        source.replace("J0", "P1"),
        source.replace("F3000", "F0"),
        source.replace("F3000", ""),
        source.replace("max_layer_z+0.5", "-1"),
        source.replace("max_layer_z+0.5", "10001"),
        format!("{source} P2"),
        format!("{source} P1 P1"),
        format!("{source} X0"),
        format!("{source} R1"),
        format!("{source} E1"),
        format!("{source} G28"),
    ] {
        assert!(prepare(json!({"machine_end_gcode":bad})).is_err(), "{bad}");
    }
}

#[test]
fn parking_choice_keeps_comment_and_checks_both_arms() {
    let source = "{if max_layer_z > 75}G1 Z{min(max_layer_z+5, printable_height+0.5)} F20000{else}G1 Z80 F20000 {endif}; Move print head up";
    for (limit, line) in [
        ("75", "G1 Z80 F20000 ; Move print head up"),
        ("1", "G1 Z7 F20000; Move print head up"),
    ] {
        let job = prepare(json!({"machine_end_gcode":source.replace("75",limit)})).unwrap();
        assert!(job.simulation_gcode().contains(line));
    }
    assert!(prepare(json!({"machine_end_gcode":source.replace("min","invalid")})).is_err());
    assert!(prepare(json!({"machine_end_gcode":source.replace("Z80","Z80 E1")})).is_err());
}

#[test]
fn initial_filament_skips_only_the_validated_change_park() {
    let source = "M104 S[first_layer_temperature]\n{if(initial_extruder != current_extruder || layer_z > first_layer_height)}\n{if (layer_z +0.4  < printable_height) }\nG2 Z{layer_z  + 0.4} I0.86 J0.86 P1 F10000 ; spiral lift a little from second lift\nG1 X205 Y345 F20000\nG1 Z{layer_z } F1200\n{else}\nG1 X205 Y345 F20000\n{endif}\n{endif}";
    let code =
        prepare(json!({"filament_start_gcode":[source],"nozzle_temperature_initial_layer":226}))
            .unwrap()
            .simulation_gcode();
    assert!(code.contains("M104 S226\n"));
    assert!(!code.contains("I0.86") && !code.contains("X205 Y345"));
    for bad in [
        source.replace("!=", "=="),
        source.replace("P1", "P2"),
        source.replace("{else}\nG1", "{else}\nG28\nG1"),
        source.replace("X205", "X204"),
    ] {
        assert!(
            prepare(json!({"filament_start_gcode":[bad]})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn legacy_height_is_integer_while_printable_height_is_real() {
    let code = prepare(json!({"printable_height": 5.75, "machine_end_gcode": "M117 LIMITS {max_print_height} {max_print_height / 2} {max_print_height / 2.0} {printable_height / 2}"})).unwrap().simulation_gcode();
    assert!(code.contains("M117 LIMITS 6 3 3 2.875\n"));
}

const WIPE_RETURN: &str = "{if layer_z==0}G1 Z{first_layer_height + 2.0}{endif}\n{if layer_z==0}G1 X[first_layer_print_min_0] Y[first_layer_print_min_1]{endif}\n{if layer_z==0}G1 Z{layer_z}{endif}";
const WIPE_SECOND: &str = "G1 X-23 Y3 F9000\nG1 Y45 F9000\nG1 Y3 F9000\nG1 Y45 F9000";

#[test]
fn filament_wipes_use_first_layer_bounds_and_only_one_logical_tool() {
    let start = format!(
        "{{if current_extruder==0}}\nG1 X-17 Y1 F9000\nG1 Y45 F9000\nG1 Y1 F9000\nG1 Y45 F9000\n{WIPE_RETURN}\n{{endif}}\n{{if current_extruder==1}}\n{WIPE_SECOND}\n{{endif}}"
    );
    let end = format!(
        "{{if current_extruder==0}}\nG1 Z{{layer_z+2}} F900 ; lift\nG1 X-17 Y1 F9000\nG1 X-17 Y45 F9000\nG1 Y1 F9000\nG1 Y45 F9000\n{{endif}}\n{{if current_extruder==1}}\n{{if current_extruder==0}}T1{{endif}}\n{WIPE_SECOND}\n{{endif}}"
    );
    let code = prepare(json!({"filament_start_gcode":[start],"filament_end_gcode":[end],"machine_end_gcode":"M117 END"})).unwrap().simulation_gcode();
    // The first-layer footprint includes the default 2 mm skirt distance.
    assert!(code.contains("; first_layer_print_min = 8.000000,8.000000"));
    assert!(
        code.split(";LAYER:0")
            .next()
            .unwrap()
            .contains("G1 Z2.2\nG1 X8 Y8\nG1 Z0\n")
    );
    assert!(code.contains("G1 Z4 F900 ; lift\nG1 X-17 Y1 F9000\nG1 X-17 Y45 F9000\nG1 Y1 F9000\nG1 Y45 F9000\nM117 END"));
    assert!(!code.contains("X-23") && !code.contains("\nT1\n"));
    for bad in [
        start.replace("X-23", "X-24"),
        start.replace("layer_z==0", "layer_z==1"),
        start.replace("Y1 F9000", "Y1 F9000 E2"),
        end.clone(),
    ] {
        assert!(
            prepare(json!({"filament_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
    for bad in [
        end.replace("==1", "==0"),
        end.replace("T1", "T2"),
        "T1".to_owned(),
        start,
    ] {
        assert!(prepare(json!({"filament_end_gcode":bad})).is_err(), "{bad}");
    }
}

#[test]
fn tiq8_keeps_lowercase_x_and_consumes_only_the_first_slot() {
    let stroke = "G1 X-55\nG1 X-13 Y-4\nG1 X-51 Y-26\nG1 X-12 Y-13";
    let start = format!(
        "M109 S{{nozzle_temperature_initial_layer[current_extruder]}}\nG1 x-12 Y-13 Z44 F4000\nG4 P400\n{stroke}\n{stroke}\nG1 x-12 Y-13 F4000; Filament gcode\n{WIPE_RETURN}"
    );
    let code=prepare(json!({"filament_start_gcode":[start,"; Filament gcode\n"],"nozzle_temperature_initial_layer":223})).unwrap().simulation_gcode();
    assert!(code.contains("M109 S223\nG1 x-12 Y-13 Z44 F4000\nG4 P400"));
    assert_eq!(code.matches(stroke).count(), 2);
    assert_eq!(code.matches("; Filament gcode").count(), 1);
    for extra in [
        "; Filament gcode\nG28",
        "T1",
        "; Filament gcode\n{if false}M104 S0{endif}",
    ] {
        assert!(prepare(json!({"filament_start_gcode":[start,extra]})).is_err());
    }
    for bad in [
        start.replace("P400", "P4000"),
        start.replacen(stroke, "", 1),
        start.replace("x-12", "x-12 E1"),
    ] {
        assert!(prepare(json!({"filament_start_gcode":bad})).is_err());
    }
}

#[test]
fn only_the_literal_quoted_space_survives_in_filament_hooks() {
    let code = prepare(json!({"filament_start_gcode":["\" \""],"filament_end_gcode":["\" \""]}))
        .unwrap()
        .simulation_gcode();
    assert_eq!(code.lines().filter(|l| *l == "\" \"").count(), 2);
    for bad in ["\"M104 S0\"", "\"  \"", "\" \" G28"] {
        assert!(prepare(json!({"filament_start_gcode":bad})).is_err());
    }
    assert!(prepare(json!({"machine_end_gcode":"\" \""})).is_err());
}

#[test]
fn felix_parking_handles_explicit_zero_and_filament_overrides() {
    let script = "G92 E0\nG1 E-{retraction_length[0]} F{retraction_speed[0]*60} S0\nG92 E0\nG91\nG1 Z10 F1200\nG90\nG28 X\nG28 Y\nM107\nM84";
    for (settings, expected) in [
        (json!({}), "G1 E-0.8 F1800 S0"),
        (json!({"retraction_length":0}), "G1 E-0 F1800 S0"),
        (
            json!({"retraction_length":1.3,"filament_retraction_length":2,"retraction_speed":41,"filament_retraction_speed":56}),
            "G1 E-2 F3360 S0",
        ),
    ] {
        let mut data = settings;
        data["machine_end_gcode"] = json!(script);
        let code = prepare(data).unwrap().simulation_gcode();
        assert!(code.contains(expected));
        assert!(code.contains("G90\nG28 X\nG28 Y\nM107\nM84"));
    }
    for bad in [
        script.replace("G28 X", "G28 Y"),
        script.replace("G28 Y", "G28 X"),
        script.replace("G28 Y", "M84\nG28 Y"),
        script.replace(" S0", " S1"),
        script.replace("G90\n", ""),
        script.replace("G28 Y", "G28 Y\nG1 X1"),
        script.replace("[0]", "[1]"),
    ] {
        assert!(prepare(json!({"machine_end_gcode":bad})).is_err(), "{bad}");
    }
    assert!(prepare(json!({"machine_end_gcode":script,"retraction_length":201})).is_err());
}

#[test]
fn homing_without_a_purge_preserves_the_mode_handoff() {
    let source = "M83\nG28\nM140 S{first_layer_bed_temperature[initial_tool]}\nM190 S{first_layer_bed_temperature[initial_tool]}\nT{initial_tool}\n{if is_extruder_used[initial_tool]}\nM104 T{initial_tool} S{first_layer_temperature[initial_tool]}\nM109 T{initial_tool} S{first_layer_temperature[initial_tool]}\n{endif}\nG1 F18000\nG4 S0\nG92 E0";
    for (start, expected) in [
        (source, "T0\nM104 T0 S210\nM109 T0 S210\nG1 F18000\nG4 S0"),
        (
            "M190 S[bed_temperature_initial_layer_single]\nM109 S[nozzle_temperature_initial_layer]\nG28\nG92 E0",
            "M190 S60\nM109 S210\nG28",
        ),
    ] {
        let code=prepare(json!({"machine_start_gcode":start,"machine_end_gcode":"G92 E0\nTURN_OFF_HEATERS\nG28 X Y\nM18\nM107","use_relative_e_distances":false,"nozzle_temperature_initial_layer":210,"cool_plate_temp_initial_layer":60})).unwrap().simulation_gcode();
        assert!(code.contains(expected));
        assert!(code.contains("G92 E0\nG90\nG21\nM82\nG92 E0"));
        assert!(code.contains("TURN_OFF_HEATERS\nG28 X Y\nM18\nM107"));
    }
    for bad in [
        source.replace("G28\n", ""),
        source.replace("G4 S0", "G4 S1"),
        source.replace("G1 F18000", "G1 F18000 E2"),
        "G1 F18000".to_owned(),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn terminal_firmware_parking_preserves_homing_and_motor_sequences() {
    for source in [
        "G1 Z5\nG27 P2\nM140 S0\nM104 S0\nM107\nM84 X Y E",
        "M140 S0 T0\nG162 Z F1800\nG28 X Y\nM132 X Y A B\nM652\nG91\nM18",
        "G162 Z F600\nG162 X Y F2000\nM84",
        "G1 Z140 F3300\nG28 X0 Y0\nM132 X Y Z A\nG91\nM18",
        "G1 X4\nM18 X Y E\nM18 S36000",
        "G1 X4\nG28 X0 Y0\nM18 S180",
        "G28 X Y\nM204 S3000\nM104 T1 S0\nM84\nM82",
        "G91\nG1 Z+0.3 F3000\nG28 X0 F3000\nM84",
        "G91\nG1 Z+0.5 F3000\nG28 X Y\nG90\nG1 Y220 F3000\nM84\nM300 S1318 P266",
        "G91\nT0\nG1 E-1\nM104 T0 S0\nG92 E0\nM140 S0\nM84\nM300",
        "G1 F12000\nG1 X44\nG1 Y270\nM84",
        "G1 X4\nM702\nG4\nM572 S0\nM84 X Y E",
        "M400\nTIMELAPSE_TAKE_FRAME\nG4 P10000\nSET_VELOCITY_LIMIT ACCEL=6000\nG21\nM84 X Y Z E",
    ] {
        let code = prepare(json!({"machine_end_gcode":source}))
            .unwrap()
            .simulation_gcode();
        assert!(code.contains(source), "{source}");
    }
}

#[test]
fn qidi_unloads_only_the_current_tool_before_presenting_the_bed() {
    let source = "SET_PRINT_MAIN_STATUS MAIN_STATUS=print_end\nDISABLE_BOX_HEATER\nM140 S0\nBUFFER_MONITORING ENABLE=0\nDISABLE_ALL_SENSOR\nG1 E-3 F1800\nG0 Z{max_layer_z + 3} F600\nUNLOAD_FILAMENT T=[current_extruder]\nG0 Y270 F12000\nM104 S0\nPRINT_END";
    let run = |script: &str, relative| {
        prepare(json!({"machine_end_gcode":script,"use_relative_e_distances":relative}))
    };
    let code = run(source, true).unwrap().simulation_gcode();
    assert!(code.contains("G0 Z5 F600\nUNLOAD_FILAMENT T=0\nG0 Y270 F12000"));
    assert!(run(source, false).is_err());
    for script in [
        source.replace("[current_extruder]", "1"),
        source.replace("[current_extruder]", "0"),
        source.replace("DISABLE_ALL_SENSOR", ""),
        source.replace("DISABLE_BOX_HEATER", ""),
        source.replace("G0 Y270", "G0 E-1 Y270"),
        source.replace("UNLOAD_FILAMENT", "M84\nUNLOAD_FILAMENT"),
        source.replace("UNLOAD_FILAMENT", "M702\nUNLOAD_FILAMENT"),
        source.replace(
            "UNLOAD_FILAMENT T=[current_extruder]",
            "{if false}UNLOAD_FILAMENT T=[current_extruder]{endif}",
        ),
    ] {
        assert!(run(&script, true).is_err(), "{script}");
    }
}

#[test]
fn conditional_motor_reset_and_optional_z_keep_both_branches() {
    let script = "G92 E0\nG1 X0{if max_layer_z < printable_height} Z{min(max_layer_z+30, printable_height)}{endif} E-34.0 F6000\n{if print_settings_id=~/.*(DETAIL @MK3S|QUALITY @MK3S).*/}M907 E538 ; reset{endif}\nM84";
    for (name, height, expected) in [
        (
            "DETAIL @MK3S",
            100,
            "G1 X0 Z32 E-34.0 F6000\nM907 E538 ; reset\nM84",
        ),
        ("Standard", 2, "G1 X0 E-34.0 F6000\nM84"),
    ] {
        let code = prepare(
            json!({"machine_end_gcode":script,"printable_height":height,"print_settings_id":name}),
        )
        .unwrap()
        .simulation_gcode();
        assert!(code.contains(expected), "{expected}");
    }
}

#[test]
fn firmware_parking_rejects_split_sequences_and_late_motion() {
    for source in [
        "M84\nG27 P2",
        "G1 X1\nG27 P2\nG1 Y2",
        "G91\nG27 P2\nM84",
        "M652",
        "M132 X Y A B",
        "G162 Z F1800\nG28 X Y\nM18",
        "G162 Z F600\n{if true}G162 X Y F2000{endif}\nM84",
        "M84\nG162 Z F600\nG162 X Y F2000\nM84",
        "G91\nG1 X1\nG28 X Y\nG90\nG1 Y221 F3000\nM84\nM300 S1318 P266",
        "G1 Z2\nM18 S180\nG1 X2",
        "G91\nG1 Z2\nG28\nM18 S180",
        "G1 F12000",
        "M84\nT0",
        "T1",
        "M702 C",
        "M702\nG92 E0\nG1 E-1",
        "G1 X1\nM82",
        "M84\nM82\nG1 X1",
        "M104 T1 S1",
        "M907 E538\nG1 Y4",
        "M907 E538 G28",
        "M200 D0\nG1 X1",
        "SET_VELOCITY_LIMIT ACCEL=6000\nG1 X1",
        "TIMELAPSE_TAKE_FRAME",
        "G4 P10000 G28",
        "G1 X0{if false} Z2 G28{endif} E-1",
    ] {
        assert!(
            prepare(json!({"machine_end_gcode":source})).is_err(),
            "{source}"
        );
    }
    for key in [
        "machine_start_gcode",
        "file_start_gcode",
        "filament_start_gcode",
        "time_lapse_gcode",
    ] {
        assert!(prepare(json!({key:"G27 P2"})).is_err(), "{key}");
    }
}

#[test]
fn absolute_parking_consumes_the_terminal_extrusion_reset_once() {
    let source = "G1 E-3 F3600\nG0 X50 Y50 F9000\nM104 S0 T0\nM140 S0 T0\nG162 Z F1800\nG28 X Y\nM132 X Y A B\nM652\nG91\nM18";
    let run = |length, script: &str| {
        prepare(
            json!({"use_relative_e_distances":false,"machine_end_gcode":script,"retraction_length":length,"filament_end_gcode":"M117 End"}),
        )
    };
    assert!(run(0, source).is_err());
    for length in [1, 5] {
        let code = run(length, source).unwrap().simulation_gcode();
        let (before, _) = code.split_once(source).unwrap();
        let (_, after) = before.rsplit_once("G92 E0").unwrap();
        assert!(after.contains("M117 End"));
        assert!(
            !after
                .lines()
                .any(|line| line.starts_with("G1 ") && line.contains(" E"))
        );
        assert!(run(length, &format!("G1 E-1\n{source}")).is_err());
    }
}

#[test]
fn firmware_brush_and_purge_strokes_require_complete_axis_sequences() {
    let brush = "T[initial_extruder]\nM109 S{nozzle_temperature_initial_layer[current_extruder]}\nG1 Z12 F850\nG1 X-13 Y2 F7000\nG1 X-13 Y45 F7000\nG1 Y2 F7000\nG1 Y45 F7000\nG1 Y2 F7000\nG1 Y45 F7000\nG1 X0";
    let x1 = "M190 S55\nM104 S225\nG1 Z5 F6000\nG90 E0\nM83\nG1 E-1 F600\nG1 E8 F300\nG1 X85 Y110 Z0.2 F1200\nG1 X-110 E15 F2400\nG1 Y0 E4 F2400\nG1 X-109.6 F2400\nG1 Y110 E5 F2400\nG92 E0";
    let adventurer = x1.replace("M104 S225", "M109 S225\nG90\nM83");
    let two_lines = "M109 S210\nG1 Z10 F6000\nG1 X55 Y10 F10000\nG1 Z0.25 F6000\nG92 E0\nG1 X150 E15 F1000\nG1 X300 E30 F1000\nG92 E0";
    for start in [brush, x1, &adventurer, two_lines] {
        let code =
            prepare(json!({"machine_start_gcode":start,"nozzle_temperature_initial_layer":215}))
                .unwrap()
                .simulation_gcode();
        let literal = start.replace("[initial_extruder]", "0").replace(
            "{nozzle_temperature_initial_layer[current_extruder]}",
            "215",
        );
        assert!(code.contains(&format!("{literal}\nG90\nG21\nM83\n")));
        assert!(!code.lines().any(|line| line.starts_with("G28")));
    }
    for bad in [
        brush.replace("G1 X0", "G1 X0 E1"),
        brush.replace("G1 X0", ""),
        brush.replace("M109", "M104"),
        brush.replace(
            "M109 S{nozzle_temperature_initial_layer[current_extruder]}",
            "M109 S0",
        ),
        brush.replace("F7000", "F0"),
        x1.replace("G90 E0", "G90 E1"),
        x1.replace("E-1", "E1"),
        x1.replace("E8", "E-8"),
        x1.replace("E15", "E201"),
        x1.replace("G92 E0", ""),
        adventurer.replace("M109", "M104"),
        two_lines.replace("G92 E0", ""),
        two_lines.replace("M109", "M104"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn negative_origins_are_limited_to_homed_and_heated_purge_paths() {
    let reset = "G28\nG92 E0\nG0 X270 Y5 Z50 F3600\nM190 S60\nM109 S210\nG92 E-16";
    let purge = "G28\nM140 S60\nM190 S60\nM109 S210\nG92 E-12.5\nG0 Y5 Z0.3 F3600\nG1 X5 E0 F2400";
    for source in [reset, purge] {
        for relative in [false, true] {
            let code =
                prepare(json!({"machine_start_gcode":source,"use_relative_e_distances":relative}))
                    .unwrap()
                    .simulation_gcode();
            let mode = if relative { "M83" } else { "M82\nG92 E0" };
            assert!(code.contains(&format!("{source}\nG90\nG21\n{mode}")));
        }
    }
    for bad in [
        "G28\nG92 E-19\nG1 X1".into(),
        reset.replace("E-16", "E-201"),
        reset.replace("E-16", "E-16 G28"),
        reset.replace("Z50", "Z50 E10"),
        purge.replace("E-12.5", "E-1e2"),
        purge.replace("E-12.5", "E-0.0"),
        purge.replace("M109", "M104"),
        purge.replace("M109 S210", "M109 S0"),
        purge.replace("G1 X5 E0", "G1 X5 E1"),
        purge.replace("Y5", "Y5 E1"),
        purge.replace("G28", ""),
        format!("{purge}\nG1 X10 E5"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn mesh_loading_fan_checks_and_feed_only_words_are_ordered() {
    let fan = "M109 S205\nG28\nM107 P0\nM107 P1\nM2012 P8 S1 F100\nG1 X10 E5 F1200\nG92 E0";
    let mesh = "BED_MESH_PROFILE LOAD=default\nM190 S50\nG28\nG1 Z2 F600\nM109 S210\nG1 X60 E9 F1000\nG92 E0";
    let feed = "G28\nM109 S210\nG1 F200 E40\nG92 E0\nG1 F4321";
    for source in [fan, mesh, feed] {
        let code = prepare(json!({"machine_start_gcode":source}))
            .unwrap()
            .simulation_gcode();
        assert!(code.contains(source));
    }
    for bad in [
        fan.replace("M107 P0", "M107 P1"),
        fan.replace("M107 P1", ""),
        fan.replace("M2012 P8 S1 F100", ""),
        fan.replace("M109", "M104"),
        fan.replace("G28", "G28\nG1 X5"),
        mesh.replace("default", "other"),
        mesh.replace("M109 S210", ""),
        mesh.replace("G28", ""),
        mesh.replace("G1 Z2", "G1 E2"),
        "G28\nG1 F3600".into(),
        feed.replace("G92 E0", ""),
        feed.replace("F4321", "F0"),
        feed.replace("F4321", "F120001"),
        format!("{feed}\nG1 X2"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn mk3s_checks_nozzle_and_selects_purge_by_filament_and_flow_by_layer_height() {
    let script = "M862.3 P \"MK3S\"\nM862.1 P[nozzle_diameter]\nM115 U3.13.0\nG90\nM83\nM109 S210\nG28 W\nG80\n{if filament_settings_id[initial_tool]=~/.*Prusament PA11.*/}\nG1 X100 E9 F1000\n{else}\nG1 X100 E12.5 F1000\n{endif}\nG92 E0\nM221 S{if layer_height<0.075}100{else}95{endif}";
    for (name, height, amount, rate) in [
        ("Prusament PA11 Black", 0.05, 9., 100),
        ("PLA", 0.075, 12.5, 95),
        ("PA11", 0.2, 12.5, 95),
    ] {
        let code=prepare(json!({"machine_start_gcode":script,"filament_settings_id":[name],"nozzle_diameter":0.6,"layer_height":height})).unwrap().simulation_gcode();
        assert!(code.contains("M862.1 P0.6\nM115 U3.13.0"));
        assert!(code.contains(&format!(
            "G28 W\nG80\nG1 X100 E{amount} F1000\nG92 E0\nM221 S{rate}"
        )));
    }
    for bad in [
        script.replace("G28 W", "G28"),
        script.replace("G80", ""),
        script.replace("M115 U3.13.0", ""),
        script.replace("M109 S210", ""),
        script.replace("[nozzle_diameter]", "[printer_model]"),
        script.replace("100{else}", "100 G28{else}"),
        script.replace("95{endif}", "95 G28{endif}"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn relative_purge_checks_the_entire_round_trip_and_restores_modes() {
    let source = "M140 S55
M190 S55
START_PRINT
G90
G1 X0 F6000
G1 Y20
G1 Z0.400 F600
G1 Y-4 F6000
M400
M104 S215
M109 S215
G91
M83
G1 E-0.200 Z5 F600
G1 X{print_bed_max[1] / 3} F6000
G1 Z-4.800 F600
G1 X{print_bed_max[1] / 6} E{print_bed_max[1] / 6 * 0.24} F3000
G1 X{print_bed_max[1] / 6} E{print_bed_max[1] / 6 * 0.16} F3000
G1 Y1 E0.16 F3000
G1 X-{print_bed_max[1] / 6} E{print_bed_max[1] / 6 * 0.16} F3000
G1 X-{print_bed_max[1] / 6} E{print_bed_max[1] / 6 * 0.24} F3000
G1 Y1 E0.24 F3000
G1 X{print_bed_max[1] / 6} E{print_bed_max[1] / 6 * 0.24} F3000
G1 X{print_bed_max[1] / 6} E{print_bed_max[1] / 6 * 0.16} F3000
G1 E-0.200 Z1 F600
M400";
    let expanded = source
        .replace("{print_bed_max[1] / 6 * 0.24}", "7.2")
        .replace("{print_bed_max[1] / 6 * 0.16}", "4.8")
        .replace("{print_bed_max[1] / 6}", "30")
        .replace("{print_bed_max[1] / 3}", "60");
    for relative in [true, false] {
        let code = prepare(
            json!({"machine_start_gcode":source, "printable_area":"0x0,200x0,200x180,0x180",
            "use_relative_e_distances":relative}),
        )
        .unwrap()
        .simulation_gcode();
        let mode = if relative { "M83" } else { "M82\nG92 E0" };
        assert!(
            code.contains(&format!("{expanded}\nG90\nG21\n{mode}")),
            "{code:.1000}"
        );
    }
    for bad in [
        source.replace("G91", "G90"),
        source.replace("M83", "M82"),
        source.replace("M109 S215", "M109 S0"),
        source.replace("Z5 F600", "Z4 F600"),
        source.replace("Z-4.800", "Z-5.01"),
        source.replace("Z-4.800", "Z-4.800 E1"),
        source.replace("X-{", "X{"),
        source.replace("* 0.16", "* 1.16"),
        source.replace("Y1 E", "Y-1 E"),
        source.trim_end_matches("M400").into(),
        expanded.replacen("X-30", "X-31", 1),
        expanded.replacen("E7.2", "E201", 1),
        format!("{source}\nG1 X5"),
        "G28\nG1 Z-5 F600".into(),
        "G28\nG1 X-{print_bed_max[1] / 6} F3000".into(),
        "G28\nG1 X5\nG4 P1000".into(),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn startup_leveling_and_legacy_linear_advance_arguments() {
    let source = "G90\nM83\nM900 W[line_width] H[layer_height] D[filament_diameter]\nM200 D0\nG28\nM109 S210\n@BEDLEVELVISUALIZER\nG29\nG1 X50 E5 F1200";
    for width in ["0", "0.44", "120%"] {
        let code = prepare(json!({"machine_start_gcode":source, "line_width":width,
        "filament_diameter":2.85}))
        .unwrap()
        .simulation_gcode();
        assert!(code.contains(&format!("M900 W{width} H0.2 D2.85\nM200 D0")));
        assert!(code.contains("@BEDLEVELVISUALIZER\nG29\n"));
    }
    let tilt = "M140 S55\nM104 S135\nG28\nG4 P200\nM190 S55\nZ_TILT_ADJUST\nG90\nG1 X150 Y150 F3000\nG28 Z\nG1 X50 Y-4 F2500\nM109 S210\nM190 S55\nPRINT_START";
    let travel = "G28\nG1\u{a0}X2\u{a0}Y10\u{a0}F3000";
    for script in [tilt, travel] {
        let code = prepare(json!({"machine_start_gcode":script}))
            .unwrap()
            .simulation_gcode();
        assert!(code.contains(script));
    }
    for bad in [
        source.replace("M200 D0", ""),
        source.replace("G29", ""),
        source.replace("M109 S210", ""),
        source.replace("M83", "M82"),
        tilt.replace("G28 Z", ""),
        tilt.replace("G4 P200", ""),
        tilt.replace("Y150", "Y150 E5"),
        tilt.replacen("M190 S55", "M190 S50", 1),
        travel.replace("X2", "X2 X3"),
        travel.replace("F3000", "F0"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn early_lift_requires_heating_homing_and_two_absolute_purge_lines() {
    let source = "G0 Z3 F300\nM190 S55\nM109 S215\nPRINT_START EXTRUDER=215 BED=55\nG21\nG90\nM82\nM107\nG28\nG0 Z5 F300\nG1 X0 Y100 F6000\nG92 E0\nG0 Z0.5 F300\nG1 F1000 Y0 E15\nG1 F1000 X100 E25\nG92 E0\nG1 F9000";
    let template = source
        .replace("215", "[nozzle_temperature_initial_layer]")
        .replace("55", "[bed_temperature_initial_layer_single]");
    let code = prepare(json!({"machine_start_gcode":template,"nozzle_temperature_initial_layer":215,"cool_plate_temp_initial_layer":55}))
        .unwrap()
        .simulation_gcode();
    assert!(code.contains(&format!("{source}\nG90\nG21\nM83")));
    for bad in [
        template.replace("BED=[bed_temperature_initial_layer_single]", "BED=50"),
        template.replace("M82", "M83"),
        template.replace("G28", ""),
        template.replace("X100 E25", "X100 E-25"),
        template.replace("G92 E0", ""),
        template.replace("G1 F9000", "G1 F120001"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn offset_recall_requires_the_matching_motor_and_wait_sequence() {
    let dremel = "G90\nG28\nM132 X Y Z A\nG1 Z100 F3300\nG1 X-110.5 Y-74 F6000\nM6 T0\nM907 X100 Y100 Z60 A100\nG1 Z0.6 F3300\nG4 P2000\nM108 T0";
    let short = "G28\nG1 Z50.00 F400\nG1 F200 E3\nM132 X Y Z A\nM907 X100 Y100 Z50 A100";
    let flash = "M140 S[bed_temperature_initial_layer] T0\nM104 S[nozzle_temperature_initial_layer] T0\nM104 S0 T1\nM107\nM900 K[pressure_advance] T0\nG90\nG28\nM132 X Y Z A B\nG1 Z50.000 F420\nG161 X Y F3300\nM7 T0\nM6 T0\nM651 S255\nM108 T0\nG1 X-37.50 Y-75.00 F6000\nM106\nG1 Z0.200 F420\nG1 X-37.50 Y-74.00 F6000\nG1 X37.50 Y-74.00 E9.5 F1200";
    for source in [dremel, short, flash] {
        let job = prepare(
            json!({"machine_start_gcode":source, "pressure_advance":0.042,
            "nozzle_temperature_initial_layer":235,"cool_plate_temp_initial_layer":60}),
        )
        .unwrap();
        let expanded = source
            .replace("[pressure_advance]", "0.042")
            .replace("[bed_temperature_initial_layer]", "60")
            .replace("[nozzle_temperature_initial_layer]", "235");
        assert!(
            job.simulation_gcode()
                .contains(&format!("{expanded}\nG90\nG21\nM83"))
        );
    }
    for bad in [
        dremel.replace("G28\n", ""),
        dremel.replace("M6 T0", "M6 T1"),
        dremel.replace("G4 P2000", ""),
        dremel.replace("Z60", "Z50"),
        short.replace("F200 E3", "F200 E-3"),
        short.replace("M132 X Y Z A", "M132 X Y A B"),
        flash.replace("M104 S0 T1", "M104 S200 T1"),
        flash.replace("M7 T0", "M7"),
        flash.replace("M900 K[pressure_advance] T0", ""),
        flash.replace("G161 X Y F3300", ""),
        flash.replace("E9.5", "E-9.5"),
        "G28\nG1 Z5\nM132 X Y A B".into(),
        "M104 S0 T1".into(),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn startup_calibration_uses_the_planned_mesh_and_preserves_servo_order() {
    let mesh = "G90\nM83\nM109 S160\nM557 P5 X{adaptive_bed_mesh_min[0]}:{adaptive_bed_mesh_max[0]} Y{adaptive_bed_mesh_min[1]}:{adaptive_bed_mesh_max[1]}\nG28\nG1 Z15 F6000\nG1 X60 E10 F1000";
    let job=prepare(json!({"machine_start_gcode":mesh,"bed_mesh_probe_distance":"2x3","adaptive_bed_mesh_margin":1})).unwrap();
    let m = job.bed_mesh().unwrap();
    assert!(job.simulation_gcode().contains(&format!(
        "M557 P5 X{}:{} Y{}:{}\nG28",
        m.min[0], m.max[0], m.min[1], m.max[1]
    )));
    let servo =
        "G90\nM83\nM104 S150\nG91\nG1 Z10 F300\nG90\nM280 P0 S160\nG28\nM420 S1\nG1 Z10 F300";
    let lamp = "G28\nM190 S55\nM355 S1\nM109 S215\nG1 F100 E60\nG92 E0";
    let finish = "G28\nG29   bed leveling\nM109 S215\nG1 X5 E3 F600\nG92 E0\nG5";
    for source in [servo, lamp, finish] {
        assert!(
            prepare(json!({"machine_start_gcode":source}))
                .unwrap()
                .simulation_gcode()
                .contains(source)
        );
    }
    for bad in [
        mesh.replace("M109 S160", ""),
        mesh.replace("M557 P5", "M557 P6"),
        mesh.replace("X{adaptive_bed_mesh_min[0]}", "X{adaptive_bed_mesh_min[1]}"),
        servo.replace("M420 S1", ""),
        servo.replace("G91\nG1 Z10 F300\nG90\n", ""),
        servo.replace("P0 S160", "P1 S160"),
        lamp.replace("M190 S55", ""),
        lamp.replace("M109 S215", ""),
        finish.replace("G92 E0", ""),
        finish.replace("bed leveling", "bed leveling G28"),
        format!("{finish}\nG1 X10"),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn reprap_macros_use_fixed_filenames_and_safe_material_arguments() {
    let source = r#"M104 S0
M190 S0
M98 P"start_print.g" A[first_layer_bed_temperature] B"[filament_type]" C[first_layer_temperature] D[nozzle_diameter] E{first_layer_print_min[0]} F{first_layer_print_max[0]} H{first_layer_print_min[1]} J{first_layer_print_max[1]}"#;
    let end = "G90\nG1 Z{min(max_layer_z + 5, printable_height)} F600\nM98 P\"0:/sys/meltingplot/print_end\"";
    let job=prepare(json!({"machine_start_gcode":source, "machine_end_gcode":end,
        "filament_type":"PLA+","cool_plate_temp_initial_layer":61,"nozzle_temperature_initial_layer":230})).unwrap();
    let code = job.simulation_gcode();
    let m = job.bed_mesh().unwrap();
    assert!(code.contains(&format!(
        "M98 P\"start_print.g\" A61 B\"PLA+\" C230 D0.4 E{} F{} H{} J{}\nG90",
        m.first_min[0], m.first_max[0], m.first_min[1], m.first_max[1]
    )));
    assert!(code.contains("G1 Z7 F600\nM98 P\"0:/sys/meltingplot/print_end\""));
    for material in ["PLA\" G28", "PLA;", "A B"] {
        assert!(prepare(json!({"machine_start_gcode":source,"filament_type":material})).is_err());
    }
    assert!(
        prepare(json!({"machine_start_gcode":source.replace("start_print.g","other.g")})).is_err()
    );
    assert!(prepare(json!({"machine_start_gcode":source.replace("M104 S0","")})).is_err());
    assert!(prepare(json!({"machine_end_gcode":end.replace("print_end","stop")})).is_err());
    assert!(prepare(json!({"machine_end_gcode":format!("{end}\nG1 X10")})).is_err());
}

#[test]
fn relative_reprime_and_tool_deselection_are_terminal_sequences() {
    let reprime = "M400\nM140 S0\nM104 S0\nM107\nG91\nG1 E-1 F300\nG1 Z20 E-5 X-20 Y-20 F3000\nG1 E6\nG90\nG1 Y280 F3000\nM77\nM84\nG90";
    let off = "G92 E1\nG1 E-5 F900\nG1 X5 Y369 F15000\nG1 Z400 F6000\nT-1\nM104 S0\nM104 S0\nM140 S0\nM107\nM84";
    for source in [reprime, off] {
        for relative in [true, false] {
            let code =
                prepare(json!({"machine_end_gcode":source,"use_relative_e_distances":relative}))
                    .unwrap()
                    .simulation_gcode();
            assert!(code.contains(source));
        }
    }
    for bad in [
        reprime.replace("E-5", "E-4"),
        reprime.replace("G91", "G90"),
        reprime.replace("E6", "E7"),
        "G91\nG1 E6\nG90".into(),
        "T-1".into(),
        off.replace("G92 E1", ""),
        off.replace("T-1", "T-1\nG1 X0"),
        off.replace("T-1", "T-2"),
        off.replace("M84", ""),
    ] {
        assert!(prepare(json!({"machine_end_gcode":bad})).is_err(), "{bad}");
    }
}

#[test]
fn food_primer_uses_restart_extra_and_checks_the_rendered_extrusion() {
    let source =
        "G28\nG92 E0\nG1 E{2*retraction_length[0]+retract_restart_extra[0]+0.5} F15\nG92 E0";
    let job = prepare(
        json!({"machine_start_gcode":source,"retraction_length":1.5,"retract_restart_extra":0.25}),
    )
    .unwrap();
    assert!(job.simulation_gcode().contains("G1 E3.75 F15\nG92 E0"));
    assert!(
        prepare(json!({"machine_start_gcode":source.replace("2*","200*"),"retraction_length":1.5}))
            .is_err()
    );
}

#[test]
fn purge_around_the_first_layer_must_repay_the_retraction() {
    let source = "PRINT_START
G28
M141 S0
G0 Z50 F600
M190 S[bed_temperature_initial_layer_single]
G28 Z
G29
G0 X0 Y0 Z50 F6000
M109 S[nozzle_temperature_initial_layer]
M106 P3 S255
M83
G4 P3000
G0 X{first_layer_print_min[0]} Y5 Z5 F6000
G0 Z[initial_layer_print_height] F600
G1 E3 F1800
G1 X90 E3.4 F3000
G1 Y7 E0.08 F3000
G1 X5 E3.4 F3000
G1 Y90 E3.32 F3000
G1 X7 E0.08 F3000
G1 Y8 E3.28 F3000
G1 X17 E{-5 * initial_layer_print_height * nozzle_diameter[0]} F3000
G1 E{5 * initial_layer_print_height * nozzle_diameter[0]} F3000";
    let run = |s: &str| {
        prepare(
            json!({"machine_start_gcode":s,"initial_layer_print_height":0.25,
        "nozzle_temperature_initial_layer":220,"cool_plate_temp_initial_layer":55}),
        )
    };
    let code = run(source).unwrap().simulation_gcode();
    assert!(code.contains("G0 Z0.25 F600\nG1 E3 F1800"));
    assert!(code.contains("G1 X17 E-0.5 F3000\nG1 E0.5 F3000\nG90"));
    for bad in [
        source.replace("E{5 *", "E{6 *"),
        source.replace("Y7 E0.08", "X7 E0.08"),
        source.replace("G28 Z\n", ""),
        source.replace("G4 P3000", "G4 P30"),
        source.replace("E3.32", "E-3.32"),
    ] {
        assert!(run(&bad).is_err(), "{bad}");
    }
}

#[test]
fn calibration_wipes_are_scoped_to_two_complete_strips() {
    let prefix="PRINT_START BED=[bed_temperature_initial_layer_single] HOTEND=[nozzle_temperature_initial_layer] CHAMBER=[chamber_temperature] CHAMBER_MIN_TEMP=[chamber_minimal_temperature] EXTRUDER=[initial_no_support_extruder]
SET_PRINT_STATS_INFO TOTAL_LAYER=[total_layer_count]
M83
T[initial_tool]
M140 S[bed_temperature_initial_layer_single]
M104 S[nozzle_temperature_initial_layer]
M141 S[chamber_temperature]
G4 P3000";
    let strip = "G1 X108 Y1 F30000
G0 Z[initial_layer_print_height] F600
G0 X128 E8 F{outer_wall_volumetric_speed/(24/20)*60}
G0 X133 E.3742 F200
G0 X138 E.3742 F800
G0 X143 E.3742 F200
G0 X148 E.3742 F800
G0 X153 E.3742 F200
G1 X154 Z-0.1
G1 X158
G1 Z1 F600";
    let second = strip.replace("Y1 ", "Y2.5 ").replace("E8 ", "E10 ");
    let source = format!("{prefix}\n{strip}\n{second}");
    let run = |s: &str| {
        prepare(json!({"machine_start_gcode":s,"chamber_temperature":38,
        "chamber_minimal_temperature":15,"nozzle_temperature_initial_layer":235,
        "cool_plate_temp_initial_layer":65,"outer_wall_speed":60,"outer_wall_line_width":0.4,
        "filament_max_volumetric_speed":2}))
    };
    let code = run(&source).unwrap().simulation_gcode();
    assert!(
        code.contains("PRINT_START BED=65 HOTEND=235 CHAMBER=38 CHAMBER_MIN_TEMP=15 EXTRUDER=0")
    );
    assert!(code.contains("G0 X128 E8 F120\n"));
    assert_eq!(
        code.matches("G1 X154 Z-0.1\nG1 X158\nG1 Z1 F600").count(),
        2
    );
    for bad in [
        format!("{prefix}\n{strip}"),
        format!("{prefix}\n{strip}\n{strip}"),
        source.replace("Z-0.1", "Z-0.2"),
        source.replace("X143", "X148"),
        source.replace("E10 ", "E8 "),
        source.replace("24/20", "24/0"),
        source.replace(" CHAMBER_MIN_TEMP=", " KAMP_LEVELING=0 CHAMBER_MIN_TEMP="),
        source.replace("[chamber_temperature]", "[chamber_temperatures]"),
        "G28\nG1 X154 Z-0.1".into(),
        "G28\nG91\nG1 X1 Z-0.300\nG1 X4\nG90".into(),
    ] {
        assert!(run(&bad).is_err(), "{bad}");
    }
}

#[test]
fn auxiliary_heaters_and_mini_shutdown_keep_their_order() {
    let home = "M4899 T3\nM104 S150\nM190 S{first_layer_bed_temperature[0]}\nM109 S{first_layer_temperature[0]}\nG28";
    let end = "M400\nM104 S0\nM140 S0\nM107\nG92 E5\nG1 X5 Y5 Z158 E0 F10000\nG1 E5\nM77\nG1 X145 F1000\nG1 Y175 F1000\nM84\nG90";
    for relative in [true, false] {
        let code = prepare(json!({"machine_start_gcode":home,"machine_end_gcode":end,
            "nozzle_temperature_initial_layer":235,"cool_plate_temp_initial_layer":65,
            "use_relative_e_distances":relative}))
        .unwrap()
        .simulation_gcode();
        assert!(code.contains("M4899 T3\nM104 S150\nM190 S65\nM109 S235\nG28\nG90"));
        assert!(code.contains(end));
    }
    for bad in [
        end.replace("G92 E5\n", ""),
        end.replace("E0 F10000", "E1 F10000"),
        end.replace("G1 E5", "G1 E6"),
    ] {
        assert!(prepare(json!({"machine_end_gcode":bad})).is_err(), "{bad}");
    }
    for bad in [
        home.replace("M104 S150\n", ""),
        "M280 S1\nG28".into(),
        "M104 S210 T1".into(),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn meltingplot_sets_standby_and_active_targets_without_extra_heat_commands() {
    let bed = "M140 P0 S{first_layer_bed_temperature[0]}";
    let tail = "M83\nG90\nM98 P\"0:/sys/meltingplot/print_start\"";
    let targets =
        "R{first_layer_temperature[0] + standby_temperature_delta} S{first_layer_temperature[0]}";
    let mbl = format!("{bed}\nG10 P0 {targets}\n{tail}");
    let chx =
        format!("{bed}\nG10 P0 S{{first_layer_temperature[0]}}\nM568 P0 {targets} A2\n{tail}");
    let run = |script: &str, delta: i32, relative: bool| {
        prepare(json!({
            "machine_start_gcode":script,"standby_temperature_delta":delta,
            "nozzle_temperature_initial_layer":220,"cool_plate_temp_initial_layer":65,
            "use_relative_e_distances":relative, "gcode_flavor":"reprapfirmware"
        }))
    };
    for relative in [true, false] {
        let mode = if relative { "M83" } else { "M82\nG92 E0" };
        for delta in [-221, -12, 0, 20] {
            let targets = format!("R{} S220", 220 + delta);
            for (source, setup) in [
                (&mbl, format!("G10 P0 {targets}")),
                (&chx, format!("G10 P0 S220\nM568 P0 {targets} A2")),
            ] {
                let code = run(source, delta, relative).unwrap().simulation_gcode();
                let (prefix, _) = code
                    .split_once(&format!("M140 P0 S65\n{setup}\n{tail}\nG90\nG21\n{mode}"))
                    .unwrap();
                assert!(!prefix.contains("M190 S") && !prefix.contains("G10 S"));
            }
        }
    }
    for bad in [
        chx.replace("G10 P0", "G10 P1"),
        chx.replace(" A2", " A1"),
        chx.replace("M83\n", ""),
        mbl.replace("print_start", "alternate"),
        mbl.replace("standby_temperature_delta", "printer_model"),
        mbl.replace("M140 P0", "M140 P1"),
        format!("{mbl}\nG28"),
        format!("G10 P0 {targets}"),
    ] {
        assert!(run(&bad, -5, true).is_err(), "{bad}");
    }
    assert!(run(&mbl, 1500, true).is_err());
}

#[test]
fn wipe_temperature_and_travel_speed_follow_the_material_and_profile() {
    let artillery = "M140 S60\nM104 S140\nM190 S[first_layer_bed_temperature]\nM109 S{temperature_vitrification[0]}\nG28\nNOZZLE_WIPE\nM140 S[first_layer_bed_temperature]\nM109 S[first_layer_temperature]\nDRAW_LINE_ONLY";
    let longer="START_PRINT_PREPARE BED_TEMP=[bed_temperature_initial_layer_single]
START_PURGE_WIPE TRAVEL_SPEED=[travel_speed]
START_PRINT_COOL_PURGE
START_PRINT_FINAL_HEAT BED_TEMP=[bed_temperature_initial_layer_single] NOZZLE_TEMP=[nozzle_temperature_initial_layer] TRAVEL_SPEED=[travel_speed]
START_PRIME_LINES TRAVEL_SPEED=[travel_speed]";
    let run = |script: &str| {
        prepare(
            json!({"machine_start_gcode":script,"nozzle_temperature_initial_layer":230,
        "temperature_vitrification":76,"cool_plate_temp_initial_layer":65,"travel_speed":123.5}),
        )
    };
    let code = run(artillery).unwrap().simulation_gcode();
    assert!(code.contains(
        "M190 S65\nM109 S76\nG28\nNOZZLE_WIPE\nM140 S65\nM109 S230\nDRAW_LINE_ONLY\nG90"
    ));
    let code = run(longer).unwrap().simulation_gcode();
    assert_eq!(code.matches("TRAVEL_SPEED=123.5").count(), 3);
    assert!(code.contains("START_PRINT_FINAL_HEAT BED_TEMP=65 NOZZLE_TEMP=230 TRAVEL_SPEED=123.5\nSTART_PRIME_LINES TRAVEL_SPEED=123.5\nG90"));
    for bad in [
        artillery.replace("NOZZLE_WIPE\n", ""),
        artillery.replace("G28\n", ""),
        artillery.replace("temperature_vitrification[0]", "first_layer_temperature[0]"),
        longer.replace("START_PRINT_COOL_PURGE\n", ""),
        longer.replace("[travel_speed]", "[printer_model]"),
        longer.replace("NOZZLE_TEMP=", "NOZZLE_TEMP=0 OTHER="),
        "DRAW_LINE_ONLY".into(),
        "START_PRINT_COOL_PURGE".into(),
    ] {
        assert!(run(&bad).is_err(), "{bad}");
    }
}

#[test]
fn delta_descent_needs_both_homes_and_a_return_to_absolute_mode() {
    let delta = "M104 S[nozzle_temperature_initial_layer]\nG28\nM109 S[nozzle_temperature_initial_layer]\nG28\nG91\nG1 Z-40 F4000\nG90";
    let job = prepare(json!({"machine_start_gcode":delta,"nozzle_temperature_initial_layer":210}))
        .unwrap();
    assert!(
        job.simulation_gcode()
            .contains("M104 S210\nG28\nM109 S210\nG28\nG91\nG1 Z-40 F4000\nG90\nG90")
    );
    for bad in [
        delta.replacen("G28\n", "", 1),
        delta.replace("G91\n", ""),
        delta.replace("G90", ""),
        delta.replace("Z-40", "Z-41"),
        "G28\nG91\nG1 Z-40 F4000\nG90".into(),
    ] {
        assert!(
            prepare(json!({"machine_start_gcode":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn vyper_omits_the_lift_at_the_height_limit_and_keeps_the_comment() {
    let source = "G4\nG92 E0\nG1{if max_layer_z < printable_height} Z{z_offset+min(max_layer_z+30, printable_height)}{endif} ; lift\nM104 S0\nM140 S0\nM107\nG1 X0 Y200 F3000\nM84";
    for (height, expected) in [(2, "G1"), (20, "G1 Z20"), (100, "G1 Z32")] {
        let job = prepare(json!({"machine_end_gcode":source,"printable_height":height})).unwrap();
        assert!(
            job.simulation_gcode()
                .contains(&format!("G92 E0\n{expected} ; lift\nM104 S0"))
        );
    }
    for bad in [
        "G1".into(),
        source.replace("G4\n", ""),
        source.replace("max_layer_z+30", "max_layer_z+100"),
        source.replace("M107\n", ""),
    ] {
        assert!(prepare(json!({"machine_end_gcode":bad})).is_err(), "{bad}");
    }
}

const KOBRA_PURGE: &str = "{if layer_num==0} ; PURGE LINE
M204 P500
SET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY=9
G1 Z0.75 F900 ; for object exclusion
G1 X135 Y352 F18000
G1 Z.25 F900
G1 E0.8 F2400
G1 E0.6 F2400
G1 F3000
G1 X205 Y352 E3.72454
G1 X205 Y352.45 E.0252
G1 X135 Y352.45 E3.72454
G1 X135 Y352.02 E.02305
G1 Z0.5 F600
{endif}";

#[test]
fn purge_runs_once_and_removes_only_repeated_feeds() {
    for relative in [true, false] {
        let code = prepare(
            json!({"before_layer_change_gcode":KOBRA_PURGE,"use_relative_e_distances":relative}),
        )
        .unwrap()
        .simulation_gcode();
        assert_eq!(code.matches("; PURGE LINE").count(), 1);
        assert!(code.contains(
            ";LAYER:0\n; PURGE LINE\nM204 P500\nSET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY=9"
        ));
        assert!(code.contains("G1 E0.8 F2400\nG1 E0.6\nG1 F3000\nG1 X205 Y352 E3.72454"));
        assert_eq!(code.matches("G1 Z0.5 F600\n").count(), 1);
    }
    let different = KOBRA_PURGE
        .replace("E0.6 F2400", "E0.6 F2700")
        .replace("G1 F3000", "G1 F2700")
        .replace("X205", "X215")
        .replace("Y352.45", "Y352.6");
    let code = prepare(json!({"before_layer_change_gcode":different}))
        .unwrap()
        .simulation_gcode();
    assert!(code.contains("G1 E0.8 F2400\nG1 E0.6 F2700\nG1 X215 Y352 E3.72454"));
}

#[test]
fn first_layer_purge_requires_a_closed_pair_and_a_safe_lift() {
    for bad in [
        KOBRA_PURGE.replace("layer_num==0", "layer_num==1"),
        KOBRA_PURGE.replace("G1 Z.25", "G1 Z.95"),
        KOBRA_PURGE.replace("G1 Z0.5", "G1 Z0.1"),
        KOBRA_PURGE.replace("Y352.02", "Y354"),
        KOBRA_PURGE.replacen("X205", "X206", 1),
        KOBRA_PURGE.replace("F2400", "F0"),
        KOBRA_PURGE.replace("E0.6", "E-0.6"),
        KOBRA_PURGE.replace("E.0252", "E.0252 G28"),
        KOBRA_PURGE.replace("G1 F3000", "G1 F3000 X5"),
        KOBRA_PURGE.replace("E3.72454", "E{printer_model}"),
        KOBRA_PURGE.replace("E.02305", "E201"),
        KOBRA_PURGE.replace("G1 Z0.5 F600\n", ""),
        format!("{KOBRA_PURGE}\n{KOBRA_PURGE}"),
        format!("{{if true}}\n{KOBRA_PURGE}\n{{endif}}"),
        format!("{KOBRA_PURGE}\n{{if layer_num == 0}}\nG91\nG1 Z+10 F1200\nG90\n{{endif}}"),
        "G1 E0.8 F2400".into(),
    ] {
        assert!(
            prepare(json!({"before_layer_change_gcode":bad})).is_err(),
            "{bad}"
        );
    }
    assert!(prepare(json!({"layer_change_gcode":KOBRA_PURGE})).is_err());
}

#[test]
fn right_heater_uses_single_material_targets_before_the_layer() {
    let source = "{if layer_z <= initial_layer_print_height + layer_height * 2}
M109 T1 S{nozzle_temperature_initial_layer[1]}
M140 S[bed_temperature_initial_layer_single]
{else}
M109 T1 S{nozzle_temperature[1]}
M140 S{bed_temperature[1]}
{endif}";
    let code = prepare(
        json!({"before_layer_change_gcode":source,"nozzle_temperature_initial_layer":235,
        "nozzle_temperature":215,"cool_plate_temp_initial_layer":65,"cool_plate_temp":55}),
    )
    .unwrap()
    .simulation_gcode();
    assert_eq!(code.matches("M109 T1 S235\nM140 S65\n").count(), 3);
    assert_eq!(code.matches("M109 T1 S215\nM140 S55\n").count(), 7);
    assert!(!code.lines().any(|line| line == "T1"));
    // On a 2 mm object the third Z is one ULP above 0.22 + 2 * 0.2.
    for (first, count) in [(0.22, 2), (0.28, 3)] {
        let code = prepare(json!({"before_layer_change_gcode":source,
            "initial_layer_print_height":first,"nozzle_temperature_initial_layer":235,
            "nozzle_temperature":215}))
        .unwrap()
        .simulation_gcode();
        assert_eq!(code.matches("M109 T1 S235").count(), count);
    }
    for bad in [
        "M109 T1 S210",
        "M109 T1 S{nozzle_temperature[0]}",
        "M109 T1 S{nozzle_temperature[2]}",
        "M109 T1 S{nozzle_temperature[1]} G28",
        "M109 T2 S{nozzle_temperature[1]}",
        "M140 S{bed_temperature[2]}",
        "T1",
    ] {
        assert!(
            prepare(json!({"before_layer_change_gcode":bad})).is_err(),
            "{bad}"
        );
    }
    assert!(prepare(json!({"layer_change_gcode":source})).is_err());
}
