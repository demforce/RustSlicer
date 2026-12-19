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
    assert!(prepare(json!({"machine_end_gcode":"M117 {position[2]}"})).is_err());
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
