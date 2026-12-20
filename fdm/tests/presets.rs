mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    profile::{PresetLibrary, Profile},
    slice::Volume,
    temperature::Plate,
    walls::WallSettings,
};
use serde_json::{Value, json};

fn example() -> PresetLibrary {
    PresetLibrary::from_json(include_str!("../examples/presets.json")).unwrap()
}
fn profile(data: Value) -> Profile {
    Profile::from_json(&data.to_string()).unwrap()
}
fn job(p: &Profile) -> Job {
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
    let (mut process, mut walls) = (Process::default(), WallSettings::default());
    let (motion, ignored) = p.apply(&mut settings, &mut process, &mut walls).unwrap();
    assert!(ignored.is_empty(), "{ignored:?}");
    Job::prepare_profile(&support::stock(2., false), settings, process, walls, motion).unwrap()
}

#[test]
fn variant_selects_machine_defaults_and_merges_inherited_fields() {
    let result=example().resolve(&profile(json!({
        "printer_model":"Workshop","printer_variant":"0.4",
        "layer_change_gcode":"; TEST {printer_variant} {filament_ids[0]} {nozzle_volume_type[0]} {filament_colour[0]}"
    }))).unwrap();
    assert_eq!(
        result.value("print_settings_id"),
        Some("\"Quality\"".into())
    );
    assert_eq!(
        result.value("inherits_group"),
        Some(json!(["", "PETG", "Frame"]).to_string())
    );
    let job = job(&Profile::from_json(&result.json()).unwrap());
    assert_eq!(job.warning(), None);
    let code = job.simulation_gcode();
    assert!(code.contains("; TEST 0.4 F200 1 #287FC6\n"));
    assert!(code.contains("M190 S80"));
}
#[test]
fn explicit_selection_and_overrides_win() {
    let result = example()
        .resolve(&profile(json!({
            "printer_settings_id":"Workshop 0.4", "filament_settings_id":["Blue"],
            "default_print_profile":"Missing","print_settings_id":"Quality",
            "curr_bed_type":"Cool Plate","cool_plate_temp_initial_layer":32,
            "filament_colour":["#AABBCC"],"nozzle_volume_type":["Standard"]
        })))
        .unwrap();
    let code = job(&result).simulation_gcode();
    assert!(code.contains("M190 S32"));
    assert!(code.contains("; filament_colour = #AABBCC\n"));
    assert!(code.contains("; nozzle_volume_type = Standard\n"));
}
#[test]
fn precedence_and_cycle_detection() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"machine","name":"Root","printer_model":"X","printer_variant":"0.4","nozzle_height":2},
        {"type":"machine","name":"Mid","inherits":"Root","nozzle_height":3},
        {"type":"machine","name":"Patch","nozzle_height":4},
        {"type":"machine","name":"Leaf","inherits":"Mid","include":["Patch"],"nozzle_hrc":55},
        {"type":"machine","name":"Bad","inherits":"Oops"},
        {"type":"machine","name":"A","inherits":"B"},
        {"type":"machine","name":"B","include":["A"]}
    ]).to_string()).unwrap();
    let pick = |name| lib.resolve(&profile(json!({"printer_settings_id":name})));
    let out = pick("Leaf").unwrap();
    assert_eq!(out.value("nozzle_height").as_deref(), Some("4"));
    assert!(pick("Bad").unwrap_err().contains("Oops"));
    assert!(pick("A").unwrap_err().contains("A"));
    assert!(
        lib.resolve(&profile(
            json!({"printer_model":"X","printer_variant":"0.4"})
        ))
        .is_err()
    );
}
#[test]
fn respect_lists_before_expressions_and_admit_only_immediate_user_parent() {
    let base = json!({
        "printer_settings_id":"Child","inherits_group":["","","Parent"],
        "print_settings_id":"Fine","print_compatible_printers":["Parent"],
        "compatible_printers":["Child"],"compatible_prints":["Fine"],
        "compatible_machine_expression_group":["false","false"],
        "compatible_process_expression_group":["false"]
    });
    assert!(job(&profile(base.clone())).warning().is_none());
    let mut cfg = base.clone();
    cfg["from"] = json!("system");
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
    let (m, _) = profile(cfg)
        .apply(
            &mut s,
            &mut Process::default(),
            &mut WallSettings::default(),
        )
        .unwrap();
    assert!(!m.details.preset_warnings().is_empty());
    let mut cfg = base;
    cfg["compatible_prints"] = json!(["Other"]);
    cfg["print_compatible_printers"] = json!(["Grandparent"]);
    let reason = job(&profile(cfg)).warning().unwrap();
    assert!(
        reason.contains("Fine") && reason.contains("Child"),
        "{reason}"
    );
}
#[test]
fn fallback_bed_does_not_enable_heating() {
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
    let (m, ignored) = profile(json!({"default_bed_type":"4"}))
        .apply(
            &mut s,
            &mut Process::default(),
            &mut WallSettings::default(),
        )
        .unwrap();
    assert!(ignored.is_empty());
    assert_eq!(m.temperature.plate, Plate::TexturedPei);
    assert!(!m.temperature.enabled);
}

#[test]
fn variant_selection_keeps_physical_tools_and_device_modes_separate() {
    let mut values = json!({
        "printer_extruder_variant":["Direct Drive Standard","Direct Drive High Flow"],
        "printer_extruder_id":["1","1"],
        "filament_extruder_variant":["Direct Drive Standard","Direct Drive High Flow"],
        "print_extruder_variant":["Direct Drive High Flow","Direct Drive Standard"],
        "print_extruder_id":[1,1],
        "extruder_type":["Direct Drive"],"default_nozzle_volume_type":["High Flow"],
        "filament_dev_ams_drying_time":[2,5],
        "nozzle_type":["brass","hardened_steel"],
        "nozzle_temperature":[200,230],
        "machine_max_acceleration_y":[800,400,1200,600],
        "bridge_speed":[50,25],
        "layer_change_gcode":"; TEST {nozzle_type[0]} {filament_dev_ams_drying_time[1]}"
    });
    let applied = |values: Value| {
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
        let (m, ignored) = profile(values)
            .apply(
                &mut settings,
                &mut Process::default(),
                &mut WallSettings::default(),
            )
            .unwrap();
        assert!(ignored.is_empty(), "{ignored:?}");
        m
    };
    let m = applied(values.clone());
    assert_eq!(m.temperature.nozzle.other, 230);
    assert_eq!(m.surface.bridge.base_speed, 50.);
    assert_eq!(m.details.hardness(), 55);
    assert!(
        job(&profile(values.clone()))
            .simulation_gcode()
            .contains("; TEST 1 5\n")
    );
    values["nozzle_volume_type"] = json!(["Standard"]);
    let m = applied(values);
    assert_eq!(m.temperature.nozzle.other, 200);
    assert_eq!(m.surface.bridge.base_speed, 25.);
    assert_eq!(m.details.hardness(), 2);
}

#[test]
fn fallback_values_and_legacy_settings_are_applied_before_overrides() {
    let library = PresetLibrary::from_json(
        &json!([
            {"type":"process","name":"Root","support_interface_speed":"63"},
            {"type":"process","name":"Child","inherits":"Root","support_interface_speed":"100%",
             "bridge_speed":"42%", "ironing_pattern":"zig-zag","ironing_angle":"-1",
             "wall_direction":"auto","initial_layer_infill_speed":"35%",
             "small_area_infill_flow_compensation_model":"0,0;\"\\n0.2,0.4444\";\"\\n10,1\""}
        ])
        .to_string(),
    )
    .unwrap();
    let result = library
        .resolve(&profile(json!({"print_settings_id":"Child"})))
        .unwrap();
    assert_eq!(result.value("support_interface_speed").unwrap(), "\"63\"");
    assert_eq!(result.value("bridge_speed").unwrap(), "\"42\"");
    assert_eq!(
        result.value("initial_layer_infill_speed").unwrap(),
        "\"35\""
    );
    assert!(job(&result).warning().is_none());
}
#[test]
fn capabilities_and_device_counts_have_distinct_scopes() {
    let mut cfg = json!({
        "cooling_filter_enabled":1,"support_cooling_filter":0,
        "support_multi_bed_types":1,"cool_plate_temp":0,
        "fan_direction":"left","single_extruder_multi_material":1,
        "filament_dev_ams_drying_time":[2,5],
        "filament_dev_value_count":["filament_dev_ams_drying_time:3"],
        "layer_change_gcode":"; TEST {fan_direction} {single_extruder_multi_material} {filament_dev_ams_drying_time[1]}"
    });
    let result = job(&profile(cfg.clone()));
    let reason = result.warning().unwrap();
    for word in ["Filtro", "Cool Plate", "attesi 3"] {
        assert!(reason.contains(word), "{reason}");
    }
    let code = result.simulation_gcode();
    assert!(code.contains("; TEST left true 5\n"));
    assert!(!code.contains("filament_dev_value_count"));
    cfg["cool_plate_temp"] = json!(35);
    cfg["support_cooling_filter"] = json!(1);
    cfg["filament_dev_value_count"] = json!(["filament_dev_ams_drying_time:2"]);
    assert!(job(&profile(cfg)).warning().is_none());
}

#[test]
fn duplicate_names_reject_the_batch_without_changing_the_library() {
    let mut lib = example();
    let result =
        lib.add_json(r#"[{"type":"process","name":"New"},{"type":"process","name":"Quality"}]"#);
    assert!(result.is_err());
    assert_eq!(lib.names("process").collect::<Vec<_>>(), ["Quality"]);
    assert_eq!(lib.names("filament").collect::<Vec<_>>(), ["Blue"]);
    assert!(
        lib.resolve(&profile(json!({"printer_settings_id":"../Missing"})))
            .is_err()
    );
}

#[test]
fn invalid_expressions_and_malformed_mappings_never_select_another_tool() {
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
    let mut apply = |cfg: Value| {
        profile(cfg).apply(
            &mut settings,
            &mut Process::default(),
            &mut WallSettings::default(),
        )
    };
    for expr in [
        "printer_notes=~/[bad/",
        "nozzle_diameter[1]==0.5",
        "printhost_password==1",
        "1/0",
    ] {
        let (motion, ignored) =
            apply(json!({"printer_notes":"test","compatible_printers_condition":expr})).unwrap();
        assert_eq!(ignored, ["compatible_printers_condition"]);
        assert_eq!(motion.details.preset_warnings().len(), 1);
    }
    for cfg in [
        json!({"printer_technology":"SLA"}),
        json!({"filament_dev_value_count":["filament_dev_ams_drying_time:2,2"]}),
        json!({"inherits_group":["A","B","C","D"]}),
        json!({"nozzle_diameter":[0.4,0.6],"printer_extruder_variant":["Direct Drive Standard","Direct Drive High Flow"]}),
        json!({"print_extruder_variant":["Direct Drive Standard"],"print_extruder_id":[2]}),
    ] {
        assert!(apply(cfg.clone()).is_err(), "{cfg}")
    }
}

#[test]
fn material_and_process_conditions_are_checked_independently() {
    let mut params = json!({
        "printer_settings_id":"Lab", "print_settings_id":"Fine","nozzle_diameter":[0.4],
        "printer_notes":"COREONE_L HF","layer_height":0.2,
        "compatible_process_expression_group":["layer_height <= 0.2 and print_settings_id == \"Fine\""],
        "compatible_machine_expression_group":[
            "(printer_preset == \"Lab\" or false) and num_extruders == 1",
            "printer_notes=~/.*COREONE_L.*/ and printer_notes!~/.*MK4.*/ and nozzle_diameter[0]==0.4"
        ]
    });
    assert!(job(&profile(params.clone())).warning().is_none());
    params["layer_height"] = json!(0.25);
    let warning = job(&profile(params)).warning().unwrap();
    assert!(warning.contains("Fine") && !warning.contains("Lab"));
}

#[test]
fn physical_aliases_and_explicit_machine_upgrade() {
    let library=PresetLibrary::from_json(r#"[
        {"type":"machine","name":"Small","upward_compatible_machine":["Large"],"layer_change_gcode":"M117 Small"},
        {"type":"machine","name":"Large","from":"system","layer_change_gcode":"M117 Large"},
        {"type":"machine","name":"My Large","from":"User","inherits":"Large"},
        {"type":"machine","name":"Unknown"}
    ]"#).unwrap();
    let source = library
        .resolve(&profile(json!({"preset_name":"Small;Small"})))
        .unwrap();
    assert_eq!(source.value("printer_settings_id").unwrap(), "\"Small\"");
    assert!(job(&source).simulation_gcode().contains("M117 Small"));
    let changed = library.switch_printer(&source, "My Large").unwrap();
    let code = job(&changed).simulation_gcode();
    assert!(code.contains("M117 Large") && !code.contains("M117 Small"));
    assert!(library.switch_printer(&source, "Unknown").is_err());
    let by_name = profile(json!({"preset_names":["Small","Unknown"],"preset_name":"Small"}));
    assert!(library.resolve(&by_name).is_err());
}

#[test]
fn refresh_keeps_edited_keys_by_owner_and_accepts_repeated_vectors() {
    let library = PresetLibrary::from_json(
        r#"[
        {"type":"machine","name":"M","nozzle_diameter":["0.4"],"travel_slope":[2]},
        {"type":"process","name":"Q","wall_loops":"2","layer_height":"0.2"},
        {"type":"filament","name":"F","nozzle_temperature":["215","215"],"filament_cost":["30"]}
    ]"#,
    )
    .unwrap();
    let edits=library.resolve(&profile(json!({
        "printer_settings_id":"M","print_settings_id":"Q","filament_settings_id":["F"],
        "wall_loops":3,"layer_height":0.2,"filament_cost":15,"nozzle_temperature":215,"nozzle_diameter":0.6
    }))).unwrap();
    assert_eq!(
        edits.value("different_settings_to_system").unwrap(),
        json!(["wall_loops", "filament_cost", "nozzle_diameter"]).to_string()
    );
    let mut stale = edits.clone();
    stale.put("layer_height", "0.1");
    let new = library.refresh(&stale).unwrap();
    assert_eq!(new.value("layer_height").unwrap(), "\"0.2\"");
    for key in ["wall_loops", "filament_cost", "nozzle_diameter"] {
        assert_eq!(edits.value(key), new.value(key))
    }
    stale
        .edit("different_settings_to_system", r#"["","",""]"#)
        .unwrap();
    assert_eq!(
        library
            .refresh(&stale)
            .unwrap()
            .value("layer_height")
            .unwrap(),
        "\"0.1\""
    );
}

#[test]
fn mapped_filament_and_project_colours() {
    let p = profile(json!({
        "filament_multi_colour":["#123456 #ABCDEF"], "filament_colour_type":["0"],
        "filament_map_mode":"Manual","filament_map":[1],"physical_extruder_map":[0],"filament_nozzle_map":[1],
        "filament_printable":[1],"filament_extruder_compatibility":[26],
        "layer_change_gcode":"; DATA {filament_map_mode} {filament_printable[0]} {filament_extruder_compatibility[0]} {filament_multi_colour[0]} {filament_colour_type[0]} {filament_nozzle_map[0]}"
    }));
    let j = job(&p);
    assert!(j.warning().unwrap().contains("critico"));
    let code = j.simulation_gcode();
    assert!(code.contains("; DATA Manual 1 26 #123456 #ABCDEF 0 0\n"));
    assert!(code.contains("; filament_multi_colour = \"#123456 #ABCDEF\""));
    assert!(
        !code.contains("; filament_extruder_compatibility =")
            && !code.contains("; filament_colour_type =")
    );
}

#[test]
fn hybrid_selects_filament_column_by_volume_and_slot() {
    let mut p = profile(json!({
        "nozzle_volume_type":["Hybrid"],"filament_volume_map":[1],
        "filament_extruder_variant":["Direct Drive Standard","Direct Drive High Flow"],
        "filament_self_index":[1,1],"filament_flow_ratio":["1.0","0.8"]
    }));
    let high = job(&p).usage().length;
    p.put("filament_volume_map", "0");
    assert!((job(&p).usage().length * 0.8 - high).abs() < 0.0001);
}

#[test]
fn single_filament_bed_formula_and_bambu_header() {
    let mut p = profile(
        json!({"bed_temperature_formula":"by_first_filament","curr_bed_type":"Textured PEI Plate","textured_plate_temp_initial_layer":60,"textured_plate_temp":53}),
    );
    let code = job(&p).simulation_gcode();
    assert!(code.contains("M190 S60") && code.contains("M140 S53"));
    assert!(!code.contains("bed_temperature_formula"));
    p.put("printer_model", "Bambu Lab P1S");
    p.put("bed_temperature_formula", "by_highest_temp");
    let code = job(&p).simulation_gcode();
    assert!(code.contains("M190 S60") && code.contains("M140 S53"));
    assert!(code.contains("; bed_temperature_formula = by_highest_temp"));
}

#[test]
fn editor_tracks_changes_and_refreshes_only_unedited_settings() {
    let lib = example();
    let mut profile = lib
        .resolve(&profile(json!({"printer_settings_id":"Workshop 0.4"})))
        .unwrap();
    profile.edit_project("wall_loops", "4").unwrap();
    profile.edit_project("nozzle_temperature", "[257]").unwrap();
    profile.edit_project("nozzle_diameter", "[0.6]").unwrap();
    profile.put("layer_height", "0.1");
    let new = lib.refresh(&profile).unwrap();
    assert_eq!(new.value("wall_loops").unwrap(), "4");
    assert_eq!(new.value("nozzle_diameter").unwrap(), "[0.6]");
    assert_eq!(new.value("nozzle_temperature").unwrap(), "[257]");
    assert_eq!(new.value("layer_height").unwrap(), "\"0.2\"");
    profile.edit_project("wall_loops", "").unwrap();
    assert_eq!(
        lib.refresh(&profile).unwrap().value("wall_loops").unwrap(),
        "\"2\""
    );
}

#[test]
fn compatibility_levels_and_map_validation_are_atomic() {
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
    for values in [
        json!({"printer_model":"Bambu Lab P1S","filament_map_mode":"Manual","filament_printable":[2]}),
        json!({"filament_map_mode":"Nozzle Manual","filament_nozzle_map":[1]}),
        json!({"filament_map":[0]}),
        json!({"physical_extruder_map":[1]}),
        json!({"filament_self_index":[1,2],"filament_extruder_variant":["Direct Drive Standard","Direct Drive High Flow"]}),
        json!({"filament_volume_map":[4]}),
        json!({"filament_colour_type":"gradient"}),
        json!({"filament_multi_colour":"#ABCDEF #bad"}),
        json!({"different_settings_to_system":["wall_loops;","a b",""]}),
        json!({"different_settings_to_system":["","","",""]}),
        json!({"bed_temperature_formula":"all"}),
    ] {
        let mut p = profile(values.clone());
        p.put("layer_height", "0.1");
        assert!(
            p.apply(
                &mut settings,
                &mut Process::default(),
                &mut WallSettings::default()
            )
            .is_err(),
            "{values}"
        );
        assert_eq!(settings.height, 0.2);
    }
    for (level, warning) in [
        (0, ""),
        (1, "non compatibile"),
        (2, "critico"),
        (3, "Avviso"),
        (4, ""),
        (24, ""),
    ] {
        let j = job(&profile(json!({"filament_extruder_compatibility":level})));
        let message = j.warning().unwrap_or_default();
        assert!(message.contains(warning));
        assert_eq!(message.is_empty(), warning.is_empty());
    }
}

#[test]
fn select_bed_targets_and_palette_from_the_same_project() {
    use orca_rust_core::temperature::Targets;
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
    let first = Targets {
        first: 55,
        other: 61,
    };
    let next = Targets {
        first: 75,
        other: 43,
    };
    for (mode, expected) in [
        (
            "by_highest_temp",
            Targets {
                first: 75,
                other: 61,
            },
        ),
        ("by_first_filament", first),
    ] {
        let cfg = profile(
            json!({"filament_multi_colour":["#AABBCC 00FFAA"],"filament_colour_type":0,"bed_temperature_formula":mode}),
        );
        let (motion, ignored) = cfg
            .apply(
                &mut settings,
                &mut Process::default(),
                &mut WallSettings::default(),
            )
            .unwrap();
        assert!(ignored.is_empty());
        assert_eq!(motion.details.bed_targets(first, &[next]), expected);
        assert!(motion.details.gradient());
        assert_eq!(motion.details.palette(), ["#AABBCC", "#00FFAA"]);
    }
}

#[test]
fn indexed_machine_lists_are_bounded_and_device_flags_private() {
    let cfg = profile(
        json!({"upward_compatible_machine":["One","Two A"],"layer_change_gcode":"; TARGET {upward_compatible_machine[1]}","preset_names":["One"], "filament_extruder_compatibility":1,"filament_colour_type":1}),
    );
    let code = job(&cfg).simulation_gcode();
    assert_eq!(code.matches("; TARGET Two A\n").count(), 10);
    assert!(code.contains("; upward_compatible_machine = One;\"Two A\"\n"));
    assert!(
        !code.contains("preset_names")
            && !code.contains("filament_extruder_compatibility")
            && !code.contains("filament_colour_type")
    );
}

#[test]
fn historic_numeric_formats_are_limited_to_library_imports() {
    let lib=PresetLibrary::from_json(r#"[
        {"type":"machine","name":"M","machine_min_extruding_rate":"0,0","machine_min_travel_rate":["0","0","0"],"machine_max_speed_x":["500,200","500,200"]},
        {"type":"filament","name":"F","temperature_vitrification":["58.2"],"cool_plate_temp":["55.0"],"overhang_fan_speed":["75%"]},
        {"type":"process","name":"Q","bridge_acceleration":["0","0"]},
        {"type":"process","name":"Mismatch","bridge_acceleration":["0","5"]}
    ]"#).unwrap();
    let selected = lib
        .resolve(&profile(
            json!({"printer_settings_id":"M","print_settings_id":"Q","filament_settings_id":"F"}),
        ))
        .unwrap();
    for (key, expected) in [
        ("machine_min_extruding_rate", json!(["0", "0"])),
        ("machine_min_travel_rate", json!(["0", "0"])),
        ("machine_max_speed_x", json!(["500", "200"])),
        ("temperature_vitrification", json!(["58"])),
        ("cool_plate_temp", json!(["55"])),
        ("overhang_fan_speed", json!(["75"])),
        ("bridge_acceleration", json!(["0"])),
    ] {
        assert_eq!(selected.value(key).unwrap(), expected.to_string(), "{key}");
    }
    let _job = job(&selected);
    let miss = lib
        .resolve(&profile(json!({"print_settings_id":"Mismatch"})))
        .unwrap();
    assert_eq!(
        miss.value("bridge_acceleration").unwrap(),
        json!(["0", "5"]).to_string()
    );
    let raw = profile(json!({"cool_plate_temp":["55.0"]}));
    assert_eq!(
        raw.value("cool_plate_temp").unwrap(),
        json!(["55.0"]).to_string()
    );
}

#[test]
fn imported_single_nozzle_defaults_preserve_material_choices() {
    let lib = PresetLibrary::from_json(
        &json!([
            {"type":"machine","name":"Root","instantiation":false,
              "default_filament_profile":["PLA","PETG"],"extruder_printable_height":[150],
              "min_layer_height":["0.08","0.08"],"max_layer_height":["0.32","0.32"]},
            {"type":"machine","name":"A","inherits":"Root","nozzle_diameter":["0.4"],
             "extruder_printable_height":[],"bed_mesh_min":"0,0","bed_mesh_max":"0,0",
             "bed_mesh_probe_distance":"0,0"},
            {"type":"machine","name":"Dual","inherits":"A","nozzle_diameter":["0.4","0.4"]},
            {"type":"filament","name":"PLA","complete_print_exhaust_fan_speed":["80%"]},
            {"type":"filament","name":"PETG","during_print_exhaust_fan_speed":"65%"},
            {"type":"process","name":"Fine","infill_anchor":"2mm","infill_anchor_max":"4 mm"}
        ])
        .to_string(),
    )
    .unwrap();
    let mut selection = profile(json!({"printer_settings_id":"A","print_settings_id":"Fine"}));
    let p = lib.resolve(&selection).unwrap();
    assert_eq!(p.value("filament_settings_id").unwrap(), r#"["PLA"]"#);
    assert_eq!(
        p.value("default_filament_profile").unwrap(),
        r#"["PLA","PETG"]"#
    );
    assert_eq!(p.value("infill_anchor").unwrap(), r#""2""#);
    assert_eq!(p.value("max_layer_height").unwrap(), r#"["0.32"]"#);
    let summary = p.check().unwrap();
    assert_eq!(summary.nozzle, 0.4);
    selection.put("filament_settings_id", "PETG");
    let explicit = lib.resolve(&selection).unwrap();
    assert_eq!(
        explicit.value("during_print_exhaust_fan_speed").unwrap(),
        r#""65""#
    );
    explicit.check().unwrap();
    selection.put("printer_settings_id", "Dual");
    assert!(lib.resolve(&selection).unwrap().check().is_err());
    for bad in [
        json!({"infill_anchor":"2mm"}),
        json!({"extruder_printable_height":[]}),
        json!({"min_layer_height":["0.08","0.08"]}),
        json!({"complete_print_exhaust_fan_speed":"80%"}),
    ] {
        assert!(profile(bad.clone()).check().is_err(), "{bad}");
    }
}

#[test]
fn printer_search_intersects_lists_checks_defaults_and_respects_user_parent() {
    let lib = PresetLibrary::from_json(&json!([
        {"type":"machine","name":"Base","instantiation":false,"nozzle_diameter":["0.6"]},
        {"type":"machine","name":"Copy","inherits":"Base","from":"user"},
        {"type":"machine","name":"System","inherits":"Base","from":"system"},
        {"type":"machine","name":"Broken","default_filament_profile":["missing"]},
        {"type":"machine","name":"Other","inherits":"Base"},
        {"type":"machine","name":"Tiny","nozzle_diameter":["0.2"]},
        {"type":"process","name":"P","instantiation":false,"compatible_printers":["Base","Broken","Tiny"],
         "compatible_printers_condition":"false"},
        {"type":"process","name":"Draft","include":["P"],"layer_height":0.42,"line_width":"100%"},
        {"type":"filament","name":"F","compatible_printers":["Copy","Tiny","Broken"]}
    ]).to_string()).unwrap();
    let sel = profile(json!({"print_settings_id":"Draft","filament_settings_id":["F"]}));
    let before = sel.json();
    let rows = lib.suggest("machine", &sel).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Copy");
    assert_eq!(rows[0].nozzle, 0.6);
    assert_eq!(rows[0].height, 0.42);
    assert_eq!(sel.json(), before);
}

#[test]
fn search_orders_clean_matches_before_unknown_conditions_and_excludes_conflicts() {
    let lib = PresetLibrary::from_json(&json!([
        {"type":"machine","name":"M","default_print_profile":"P","nozzle_diameter":["0.6"]},
        {"type":"process","name":"P","layer_height":"0.25"},
        {"type":"process","name":"Wrong","compatible_printers_condition":"nozzle_diameter[0]<0.5"},
        {"type":"filament","name":"A","compatible_prints_condition":"unknown == 1"},
        {"type":"filament","name":"B","compatible_prints":["Wrong"]},
        {"type":"filament","name":"C","compatible_printers_condition":"false"},
        {"type":"filament","name":"D","compatible_prints_condition":"layer_height==0.25"},
        {"type":"filament","name":"E","filament_printable":"0"},
        {"type":"filament","name":"Z","instantiation":false}
    ]).to_string()).unwrap();
    let sel = profile(json!({"printer_settings_id":"M"}));
    let rows = lib.suggest("filament", &sel).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["D", "A"]
    );
    assert!(rows[0].warnings.is_empty());
    assert_eq!(rows[1].warnings.len(), 1);
    let rows = lib.suggest("process", &sel).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "P");
    for (kind, sel) in [
        ("machine", json!({})),
        ("process", json!({"print_settings_id":"P"})),
        ("unknown", json!({})),
        (
            "filament",
            json!({"printer_settings_id":"M","nozzle_diameter":0.4}),
        ),
        ("machine", json!({"print_settings_id":"Missing"})),
    ] {
        assert!(lib.suggest(kind, &profile(sel)).is_err());
    }
}

#[test]
fn vendor_catalog_loads_only_declared_files_and_keeps_shared_ancestors_separate() {
    use std::fs;
    let root = std::env::temp_dir().join(format!(
        "orca-vendor-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let vendor = root.join("Studio.json");
    for (name, base, colour) in [
        ("Studio", "Vendor", "Red"),
        ("OrcaFilamentLibrary", "Common", "Blue"),
    ] {
        let file = root.join(format!("{name}.json"));
        let folder = root.join(name).join("filament");
        fs::create_dir_all(folder.join("base")).unwrap();
        let mut entries = vec![];
        for (index, row) in [
            json!({"name":"Root","type":"filament","instantiation":false,"filament_vendor":base}),
            json!({"name":colour,"type":"filament","inherits":"Root"}),
        ]
        .iter()
        .enumerate()
        {
            let path = format!("filament/base/{index}.json");
            fs::write(root.join(name).join(&path), row.to_string()).unwrap();
            entries.push(json!({"name":row["name"],"sub_path":path}));
        }
        fs::write(folder.join("not_listed.json"), "invalid").unwrap();
        if name == "Studio" {
            entries.push(json!({"name":"Green","sub_path":"filament/green.json"}));
            fs::write(
                folder.join("green.json"),
                r#"{"type":"filament","name":"Green","inherits":"Blue"}"#,
            )
            .unwrap();
        }
        fs::write(
            file,
            json!({"filament_list":entries,"url":"https://example.invalid"}).to_string(),
        )
        .unwrap();
    }
    let lib = PresetLibrary::from_vendor(&vendor).unwrap();
    assert_eq!(lib.names("filament").collect::<Vec<_>>(), ["Green", "Red"]);
    for (name, expected) in [("Green", "Common"), ("Red", "Vendor")] {
        let result = lib
            .resolve(&profile(json!({"filament_settings_id":[name]})))
            .unwrap();
        assert_eq!(
            result.value("filament_vendor"),
            Some(json!(expected).to_string())
        );
    }
    let mut invalid = vec![
        "filament/../filament/green.json",
        "/etc/test.json",
        "process/green.json",
        "filament/base/1.json",
        "filament/missing.json",
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            root.join("Studio/filament"),
            root.join("Studio/filament/link"),
        )
        .unwrap();
        invalid.push("filament/link/green.json");
    }
    for path in invalid {
        let data = json!({"filament_list":[{"name":"Green","sub_path":path}]}).to_string();
        fs::write(&vendor, &data).unwrap();
        assert!(PresetLibrary::from_vendor(&vendor).is_err(), "{path}");
        assert!(PresetLibrary::from_json(&data).is_err());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn search_distinguishes_unverified_dependencies_and_rejects_bad_diameters() {
    let lib = PresetLibrary::from_json(
        &json!([
            {"type":"machine","name":"Ready","nozzle_diameter":["0.6"]},
            {"type":"machine","name":"Broken","nozzle_diameter":[0]},
            {"type":"filament","name":"Special","compatible_prints":["Draft"]}
        ])
        .to_string(),
    )
    .unwrap();
    let rows = lib
        .suggest(
            "machine",
            &profile(json!({"filament_settings_id":"Special"})),
        )
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Ready");
    assert_eq!(rows[0].warnings.len(), 1);
}

#[test]
fn utf8_signature_is_accepted_only_at_start_of_document() {
    let source = "\u{feff}{\"type\":\"process\",\"name\":\"P\"}";
    assert_eq!(
        PresetLibrary::from_json(source)
            .unwrap()
            .names("process")
            .next(),
        Some("P")
    );
    assert!(Profile::from_json(source).is_ok());
    assert!(Profile::from_json(&format!(" {source}")).is_err());
}

#[test]
fn printer_search_can_offer_a_variant_of_the_same_default_material_only() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"machine","name":"Small","default_filament_profile":["PLA"]},
        {"type":"machine","name":"Big","default_filament_profile":["PLA"]},
        {"type":"machine","name":"Other","default_filament_profile":["PLA"]},
        {"type":"process","name":"Fine"},
        {"type":"filament","name":"PLA","compatible_printers":["Small"],"filament_id":"A","filament_type":["PLA"]},
        {"type":"filament","name":"Large","inherits":"PLA","compatible_printers":["Big"]},
        {"type":"filament","name":"Bad","inherits":"PLA","compatible_printers":["Other"],"filament_type":["ABS"]},
        {"type":"filament","name":"Different","inherits":"PLA","compatible_printers":["Other"],"filament_id":"B"}
    ]).to_string()).unwrap();
    let mut pick = profile(json!({"print_settings_id":"Fine"}));
    let rows = lib.suggest("machine", &pick).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "Small");
    assert!(rows[0].filament.is_none());
    assert_eq!(rows[1].name, "Big");
    assert_eq!(rows[1].filament.as_deref(), Some("Large"));
    pick.put("filament_settings_id", "PLA");
    let rows = lib.suggest("machine", &pick).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Small");
    pick.put("printer_settings_id", "Big");
    assert!(lib.resolve(&pick).unwrap().check().unwrap().incompatible);
}

#[test]
fn historical_references_follow_categories_defaults_and_project_edits() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"machine","name":"New","renamed_from":"Old; \"A; B\"","default_print_profile":"Old","default_filament_profile":["Blue 0.4"]},
        {"type":"machine","name":"User","inherits":"Old","from":"user"},
        {"type":"process","name":"Quality","renamed_from":"Old","compatible_printers":["Old","Unknown"],"layer_height":0.16},
        {"type":"filament","name":"Blue @0.4","compatible_printers":["Old"],"compatible_prints":["Old"]},
        {"type":"process","name":"User process","inherits":"Old","include":["Old"],"from":"user"}
    ]).to_string()).unwrap();
    let result = lib
        .resolve(&profile(json!({"printer_settings_id":"A; B"})))
        .unwrap();
    assert_eq!(result.value("printer_settings_id").unwrap(), r#""New""#);
    assert_eq!(result.value("print_settings_id").unwrap(), r#""Quality""#);
    assert_eq!(
        result.value("filament_settings_id").unwrap(),
        r#"["Blue @0.4"]"#
    );
    assert_eq!(
        result.value("print_compatible_printers").unwrap(),
        r#"["New","Unknown"]"#
    );
    assert_eq!(result.value("compatible_prints").unwrap(), r#"["Quality"]"#);
    assert!(result.check().unwrap().warnings.is_empty());
    let by_name = lib
        .resolve(&profile(json!({"preset_names":["Old"]})))
        .unwrap();
    assert!(by_name.check().unwrap().warnings.is_empty());
    let names = lib
        .suggest("machine", &profile(json!({"print_settings_id":"Old"})))
        .unwrap();
    assert_eq!(names.len(), 2);
    let inherited = lib
        .resolve(&profile(json!({"print_settings_id":"User process"})))
        .unwrap();
    assert_eq!(inherited.check().unwrap().height, 0.16);
    assert_eq!(
        inherited.value("inherits_group").unwrap(),
        r#"["Quality","",""]"#
    );
    let p = profile(
        json!({"print_settings_id":"Old","printer_settings_id":"Old","filament_settings_id":["Blue 0.4"],
        "wall_loops":5,"different_settings_to_system":["wall_loops","",""],"upward_compatible_machine":["Old"]}),
    );
    let refreshed = lib.refresh(&p).unwrap();
    assert_eq!(
        refreshed.value("print_settings_id").unwrap(),
        r#""Quality""#
    );
    assert_eq!(refreshed.value("wall_loops").unwrap(), "5");
    assert_eq!(refreshed.check().unwrap().height, 0.16);
    let switched = lib.switch_printer(&p, "User").unwrap();
    assert_eq!(switched.value("printer_settings_id").unwrap(), r#""User""#);
    assert_eq!(switched.value("wall_loops").unwrap(), "5");
}

#[test]
fn exact_preset_names_win_over_conflicting_history_and_failed_imports_are_atomic() {
    let mut lib = PresetLibrary::from_json(
        r#"[{"type":"process","name":"A","renamed_from":"Legacy"},
        {"type":"process","name":"B","renamed_from":"Legacy"},
        {"type":"process","name":"C @0.4","renamed_from":"Alias"},
        {"type":"process","name":"D @0.4","alias":"D"}]"#,
    )
    .unwrap();
    let pick = |name| profile(json!({"print_settings_id":name}));
    for missing in ["Legacy", "C 0.4", "D 0.4", "D"] {
        assert!(lib.resolve(&pick(missing)).is_err(), "{missing}");
    }
    assert!(lib.add_json(r#"[{"type":"process","name":"Z","renamed_from":"Should fail"},{"type":"process","name":"B"}]"#).is_err());
    assert!(lib.resolve(&pick("Should fail")).is_err());
    lib.add_json(r#"{"type":"process","name":"Legacy","layer_height":0.11}"#)
        .unwrap();
    assert_eq!(
        lib.resolve(&pick("Legacy"))
            .unwrap()
            .check()
            .unwrap()
            .height,
        0.11
    );
    assert_eq!(
        lib.resolve(&pick("Alias"))
            .unwrap()
            .value("print_settings_id")
            .unwrap(),
        r#""C @0.4""#
    );
}

#[test]
fn single_tool_assignments_distinguish_configured_slots_and_effective_tool() {
    let p = profile(
        json!({"extruder":1,"outer_wall_filament_id":0,"inner_wall_filament_id":2,
        "support_material_extruder":1,"support_interface_filament":5,"support_interface_not_for_body":false,
        "layer_change_gcode":"; PICK {outer_wall_filament_id} {inner_wall_filament_id} {top_surface_filament_id} {support_filament} {support_interface_filament} {support_interface_not_for_body}"}),
    );
    let report = p.check().unwrap();
    assert!(report.inactive.is_empty(), "{:?}", report.inactive);
    assert!(!report.warnings.is_empty());
    let code = job(&p).simulation_gcode();
    assert!(code.contains("; PICK 1 2 1 1 5 false\n"));
    assert!(code.contains("; bottom_surface_filament_id = 1\n"));
    assert!(!code.contains("; extruder = "));
    assert!(!code.lines().any(|s| s.starts_with('T')));
    let old = profile(
        json!({"perimeter_extruder":1,"infill_extruder":"1","solid_infill_extruder":"1",
        "top_solid_infill_filament":"1","inner_wall_filament":1,"bottom_solid_infill_filament":1,
        "support_material_interface_extruder":"1","outer_wall_filament_id":1}),
    );
    let code = job(&old).simulation_gcode();
    assert!(code.contains("; outer_wall_filament_id = 1\n"));
    assert!(code.contains("; support_interface_filament = 1\n"));
    for k in [
        "inner_wall",
        "sparse_infill",
        "internal_solid",
        "top_surface",
        "bottom_surface",
    ] {
        assert!(code.contains(&format!("; {k}_filament_id = 0\n")));
    }
    for bad in [
        json!({"extruder":-1}),
        json!({"support_interface_filament":0.2}),
        json!({"top_surface_filament_id":[1,2]}),
    ] {
        assert!(profile(bad).check().is_err());
    }
}

#[test]
fn cooling_errors_identify_the_setting_and_reject_invalid_legacy_values() {
    for (key, value) in [
        ("complete_print_exhaust_fan_speed", 255),
        ("during_print_exhaust_fan_speed", 255),
        ("fan_max_speed", 1000),
    ] {
        let error = profile(json!({key:[value]})).check().unwrap_err();
        assert!(
            error.contains(key) && error.contains(&value.to_string()) && error.contains("100"),
            "{error}"
        );
    }
}

#[test]
fn legacy_edits_change_the_canonical_assignment_and_refresh_mask() {
    let mut current = profile(json!({"print_settings_id":"New","inner_wall_filament_id":1}));
    current.edit_project("inner_wall_filament", "1").unwrap();
    assert_eq!(current.value("inner_wall_filament_id").unwrap(), "0");
    assert_eq!(
        current.value("different_settings_to_system").unwrap(),
        r#"["inner_wall_filament_id","",""]"#
    );
    current.edit_project("inner_wall_filament", "").unwrap();
    assert!(current.value("inner_wall_filament_id").is_none());
    assert!(current.value("different_settings_to_system").is_none());
    current.put("wall_filament", "1");
    assert_eq!(current.value("outer_wall_filament_id").unwrap(), r#""0""#);
}

#[test]
fn rename_index_preserves_quotes_user_scope_and_non_recursive_names() {
    let lib = PresetLibrary::from_json(
        &json!([
            {"type":"process","name":"Original","renamed_from":"\"Older \\\"quoted\\\"\";Legacy"},
            {"type":"process","name":"Updated","renamed_from":"Original"},
            {"type":"process","name":"User","from":"user","renamed_from":"Should not shadow"},
            {"type":"process","name":"Loop","inherits":"Was","renamed_from":"Was"}
        ])
        .to_string(),
    )
    .unwrap();
    let changes = lib
        .renames("process")
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(changes.get("Older \"quoted\""), Some(&"Original"));
    assert_eq!(changes.get("Legacy"), Some(&"Original"));
    assert!(!changes.contains_key("Original"));
    assert!(!changes.contains_key("Should not shadow"));
    assert!(
        lib.resolve(&profile(json!({"print_settings_id":"Was"})))
            .unwrap_err()
            .contains("Ciclo")
    );
}

#[test]
fn legacy_project_masks_preserve_assignments_and_wall_order_on_refresh() {
    let lib = PresetLibrary::from_json(r#"{"type":"process","name":"New","outer_wall_filament_id":"1","wall_sequence":"inner wall/outer wall","wall_loops":5}"#).unwrap();
    let old = profile(json!({"print_settings_id":"New","wall_filament":"1",
        "wall_infill_order":"infill/outer wall/inner wall",
        "different_settings_to_system":["wall_filament;wall_infill_order;wall_filament_extra","",""]}));
    let project = lib.refresh(&old).unwrap();
    assert_eq!(project.value("outer_wall_filament_id").unwrap(), r#""0""#);
    assert_eq!(
        project.value("wall_sequence").unwrap(),
        r#""outer wall/inner wall""#
    );
    assert_eq!(project.value("wall_loops").unwrap(), "5");
    assert_eq!(
        project.value("different_settings_to_system").unwrap(),
        r#"["outer_wall_filament_id;wall_sequence;wall_filament_extra","",""]"#
    );
}

#[test]
fn legacy_process_and_material_options_are_equivalent_to_current_profiles() {
    let old = profile(
        json!({"support_material_angle":"43","support_material_enforce_layers":"2",
        "timelapse_no_toolhead":"1","rotate_solid_infill_direction":"1",
        "sparse_infill_anchor":"2,5","sparse_infill_anchor_max":"7","thumbnail_size":["110x110"],
        "top_one_wall_type":"all","initial_layer_flow_ratio":"1.02","cooling":["0"],
        "bridge_fan_speed":["68"],"chamber_temperatures":["45"]}),
    );
    let new = profile(json!({"support_angle":"43","enforce_support_layers":"2",
        "timelapse_type":"1","solid_infill_rotate_template":"0,90",
        "infill_anchor":"2","infill_anchor_max":"7","thumbnails":["110x110"],
        "only_one_wall_top":"1","bottom_solid_infill_flow_ratio":"1.02","slow_down_for_layer_cooling":["0"],
        "overhang_fan_speed":["68"],"chamber_temperature":["45"]}));
    assert_eq!(old.json(), new.json());
    assert_eq!(job(&old).simulation_gcode(), job(&new).simulation_gcode());
    let mut profile = profile(
        json!({"top_one_wall_type":"none","initial_layer_flow_ratio":"1","bottom_solid_infill_flow_ratio":"0.95"}),
    );
    assert!(profile.value("only_one_wall_top").is_none());
    assert_eq!(
        profile.value("bottom_solid_infill_flow_ratio").unwrap(),
        r#""0.95""#
    );
    profile.put("rotate_solid_infill_direction", "0");
    assert_eq!(
        profile.value("solid_infill_rotate_template").unwrap(),
        r#""0""#
    );
}

#[test]
fn vendor_bed_resources_use_model_names_and_per_file_overrides() {
    use std::{fs, path::Path};
    let root = std::env::temp_dir().join(format!("rust-plate-{}", std::process::id()));
    let dir = root.join("Local/machine");
    fs::create_dir_all(&dir).unwrap();
    let vendor = root.join("Local.json");
    fs::write(
        &vendor,
        json!({
            "machine_list":[{"name":"Printer","sub_path":"machine/preset.json"}],
            "machine_model_list":[{"name":"Desk","sub_path":"machine/model.json"},
            {"name":"Missing","sub_path":"machine/missing.json"},
            {"name":"Escape","sub_path":"machine/bad.json"}]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        dir.join("preset.json"),
        r#"{"type":"machine","name":"Printer","printer_model":"Desk"}"#,
    )
    .unwrap();
    fs::write(dir.join("model.json"),r#"{"type":"machine_model","name":"Desk","default_bed_type":"Textured PEI Plate","bed_texture":"Desk.svg","bed_model":"plate.stl"}"#).unwrap();
    fs::write(dir.join("bad.json"),r#"{"type":"machine_model","name":"Escape","bed_texture":"../other.svg","bed_model":"/other.stl"}"#).unwrap();
    let lib = PresetLibrary::from_vendor(&vendor).unwrap();
    let mut request = profile(json!({"printer_settings_id":"Printer"}));
    assert_eq!(
        lib.resolve(&request).unwrap().check().unwrap().plate,
        "Textured PEI Plate"
    );
    request.put("default_bed_type", "3");
    assert_eq!(
        lib.resolve(&request).unwrap().check().unwrap().plate,
        "High Temp Plate"
    );
    request.put("curr_bed_type", "Cool Plate");
    assert_eq!(
        lib.resolve(&request).unwrap().check().unwrap().plate,
        "Cool Plate"
    );
    assert_eq!(lib.bed_files().count(), 2);
    let resolve = |name: &str, custom: &str| {
        let p = profile(
            json!({"printer_model":name,"bed_custom_texture":custom,"bed_custom_model":""}),
        );
        let mut settings = Settings {
            volume: Volume {
                x: 100.,
                y: 100.,
                z: 100.,
            },
            position: [0., 0.],
            height: 0.2,
            width: 0.4,
        };
        let (m, ignored) = p
            .apply(
                &mut settings,
                &mut Process::default(),
                &mut WallSettings::default(),
            )
            .unwrap();
        assert!(ignored.is_empty());
        lib.bed_paths(&m.details, Path::new("projects"))
    };
    let stl = Some(root.join("Local/plate.stl"));
    assert_eq!(
        resolve("Desk", ""),
        [Some(root.join("Local/Desk.svg")), stl.clone()]
    );
    assert_eq!(
        resolve("Desk", "a b.png"),
        [Some("projects/a b.png".into()), stl]
    );
    assert_eq!(resolve("Escape", ""), [None, None]);
    assert_eq!(resolve("Missing", ""), [None, None]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn vendor_import_normalizes_numeric_whitespace_without_editing_text() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"process","name":"Base","top_shell_layers":"4\n","bottom_solid_infill_flow_ratio":" 0.9\n","sparse_infill_speed":[" 100% "],"support_speed":"90%","internal_bridge_speed":"70%"},
        {"type":"process","name":"P","inherits":"Base","initial_layer_speed":" 80% ","layer_change_gcode":"; untouched \n"}
    ]).to_string()).unwrap();
    let p = lib
        .resolve(&profile(json!({"print_settings_id":"P"})))
        .unwrap();
    assert_eq!(p.value("top_shell_layers"), Some(json!("4").to_string()));
    assert_eq!(
        p.value("bottom_solid_infill_flow_ratio"),
        Some(json!("0.9").to_string())
    );
    assert_eq!(
        p.value("sparse_infill_speed"),
        Some(json!(["100"]).to_string())
    );
    assert_eq!(p.value("support_speed"), Some(json!("90").to_string()));
    assert_eq!(
        p.value("internal_bridge_speed"),
        Some(json!("70%").to_string())
    );
    assert_eq!(p.value("initial_layer_speed"), None);
    assert_eq!(
        p.value("layer_change_gcode"),
        Some(json!("; untouched \n").to_string())
    );
    p.check().unwrap();
    for invalid in [
        json!({"sparse_infill_speed":"100%"}),
        json!({"support_speed":"100%"}),
        json!({"top_shell_layers":"4\n"}),
    ] {
        assert!(profile(invalid).check().is_err());
    }
}

#[test]
fn probe_arrays_and_uppercase_offsets_preserve_axes_and_dimensions() {
    let lib=PresetLibrary::from_json(&json!([{"type":"machine","name":"M","bed_mesh_min":["10","12"],
        "bed_mesh_max":[290,275],"bed_mesh_probe_distance":[40,"32"],"extruder_offset":[" -2 X 3.5 "]}]).to_string()).unwrap();
    let p = lib
        .resolve(&profile(json!({"printer_settings_id":"M"})))
        .unwrap();
    p.check().unwrap();
    assert_eq!(
        p.value("extruder_offset"),
        Some(json!(["-2x3.5"]).to_string())
    );
    for (key, expected) in [
        ("bed_mesh_min", "10,12"),
        ("bed_mesh_max", "290,275"),
        ("bed_mesh_probe_distance", "40,32"),
    ] {
        assert_eq!(p.value(key), Some(json!(expected).to_string()));
    }
}

#[test]
fn invalid_or_multiple_offsets_and_malformed_pairs_are_not_repaired() {
    for cfg in [
        json!({"extruder_offset":["0X0","0X0"]}),
        json!({"extruder_offset":["2X3x4"]}),
        json!({"bed_mesh_max":[45,34,2]}),
        json!({"bed_mesh_min":["NaN","0"]}),
        json!({"bed_mesh_probe_distance":[-2,3]}),
        json!({"sparse_infill_speed":"200%extra"}),
    ] {
        let mut row = json!({"name":"M","type":"machine"});
        row.as_object_mut()
            .unwrap()
            .extend(cfg.as_object().unwrap().clone());
        let lib = PresetLibrary::from_json(&row.to_string()).unwrap();
        let p = lib
            .resolve(&profile(json!({"printer_settings_id":"M"})))
            .unwrap();
        assert!(p.check().is_err(), "{cfg}");
    }
}

#[test]
fn disabled_zero_cut_is_preserved_in_macros_but_invalid_when_activated() {
    let mut p = profile(
        json!({"enable_long_retraction_when_cut":"0","long_retractions_when_cut":["0"],
        "retraction_distances_when_cut":["0"],"layer_change_gcode":"; CUT {long_retraction_when_cut} {retraction_distance_when_cut}"}),
    );
    assert!(job(&p).simulation_gcode().contains("; CUT false 0\n"));
    p.put("enable_long_retraction_when_cut", "2");
    assert!(p.check().is_err());
    p.put("enable_long_retraction_when_cut", "0");
    p.put("long_retractions_when_cut", "1");
    assert!(p.check().is_err());
    p.put("long_retractions_when_cut", "0");
    for n in ["-1", "1", "28", "30"] {
        p.put("retraction_distances_when_cut", n);
        assert!(p.check().is_err());
    }
}

#[test]
fn legacy_preference_lists_use_first_name_and_honor_exact_matches() {
    let mut lib=PresetLibrary::from_json(&json!([
        {"type":"machine","name":"M","default_print_profile":"P;Q","default_filament_profile":"\"A; B\"; C;"},
        {"type":"filament","name":"A; B","filament_colour":["#112233"]},{"type":"filament","name":"C"},
        {"type":"process","name":"P","layer_height":0.16},{"type":"process","name":"Q"}
    ]).to_string()).unwrap();
    let pick = profile(json!({"printer_settings_id":"M"}));
    let p = lib.resolve(&pick).unwrap();
    assert_eq!(p.check().unwrap().colour.as_deref(), Some("#112233"));
    assert_eq!(p.value("print_settings_id"), Some(json!("P").to_string()));
    assert_eq!(
        p.value("default_filament_profile"),
        Some(json!(["A; B", "C"]).to_string())
    );
    lib.add_json(r#"{"type":"process","name":"P;Q","layer_height":0.12}"#)
        .unwrap();
    let p = lib.resolve(&pick).unwrap();
    assert_eq!(p.check().unwrap().height, 0.12);
}

#[test]
fn missing_printer_preference_uses_first_verified_compatible_process() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"machine","name":"M","default_print_profile":"Missing","nozzle_diameter":["0.6"]},
        {"type":"process","name":"A"},
        {"type":"process","name":"B","compatible_printers":["Other"]},
        {"type":"process","name":"C","compatible_printers":["M"],"layer_height":-1},
        {"type":"process","name":"D","compatible_printers_condition":"unknown == 1"},
        {"type":"process","name":"Parent","instantiation":false,"compatible_printers":["M"]},
        {"type":"process","name":"E","inherits":"Parent","layer_height":0.24},
        {"type":"process","name":"F","compatible_printers":["M"]}
    ]).to_string()).unwrap();
    let pick = profile(json!({"printer_settings_id":"M","wall_loops":5}));
    let mut p = lib.resolve(&pick).unwrap();
    assert_eq!(p.value("print_settings_id"), Some(json!("E").to_string()));
    assert_eq!(
        p.value("default_print_profile"),
        Some(json!("Missing").to_string())
    );
    assert_eq!(p.value("wall_loops"), Some("5".into()));
    assert_eq!(pick.value("print_settings_id"), None);
    let r = p.check().unwrap();
    assert_eq!(r.height, 0.24);
    assert!(!r.incompatible);
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("Missing") && w.contains("«E»"))
    );
    p.edit("print_settings_id", r#""F""#).unwrap();
    assert!(p.check().unwrap().warnings.is_empty());
}

#[test]
fn fallback_does_not_override_project_choices_or_conceal_broken_inheritance() {
    let lib = PresetLibrary::from_json(
        &json!([
            {"type":"machine","name":"M","default_print_profile":"Missing"},
            {"type":"machine","name":"N","default_print_profile":"Broken"},
            {"type":"process","name":"Broken","inherits":"MissingParent"},
            {"type":"process","name":"P","compatible_printers":["M","N"]}
        ])
        .to_string(),
    )
    .unwrap();
    for selection in [
        json!({"printer_settings_id":"M","print_settings_id":"Missing"}),
        json!({"printer_settings_id":"M","default_print_profile":"Other"}),
        json!({"printer_settings_id":"N"}),
    ] {
        assert!(lib.resolve(&profile(selection)).is_err());
    }
}

#[test]
fn printer_condition_can_recover_a_missing_implicit_default() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"machine","name":"M","default_print_profile":"Missing","nozzle_diameter":["0.4"]},
        {"type":"process","name":"A","compatible_printers_condition":"nozzle_diameter[0] == 0.6"},
        {"type":"process","name":"B","compatible_printers_condition":"nozzle_diameter[0] == 0.4"}
    ]).to_string()).unwrap();
    let p = lib
        .resolve(&profile(json!({"printer_settings_id":"M"})))
        .unwrap();
    assert_eq!(p.value("print_settings_id"), Some(json!("B").to_string()));
}

#[test]
fn automatic_printer_requires_declared_compatibility_and_keeps_material() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"machine","name":"A","nozzle_diameter":0.4},
        {"type":"machine","name":"B","nozzle_diameter":1.2},
        {"type":"machine","name":"C","nozzle_diameter":1.2},
        {"type":"process","name":"P","line_width":1.4,"layer_height":0.6,"compatible_printers":["A","C","B"]},
        {"type":"process","name":"Q","compatible_printers_condition":"unknown == 1"},
        {"type":"process","name":"R"},
        {"type":"filament","name":"F","compatible_printers":["C"]}
    ]).to_string()).unwrap();
    let mut pick = profile(json!({"print_settings_id":"P"}));
    assert_eq!(lib.auto_printer(&pick).unwrap().name, "B");
    assert!(pick.value("printer_settings_id").is_none());
    pick.put("filament_settings_id", "F");
    assert_eq!(lib.auto_printer(&pick).unwrap().name, "C");
    for invalid in [
        json!({"print_settings_id":"Q"}),
        json!({"print_settings_id":"R"}),
        json!({"print_settings_id":"P","printer_settings_id":"B"}),
        json!({"print_settings_id":"P","printer_model":"X"}),
        json!({"print_settings_id":"P","layer_height":0.4}),
        json!({"filament_settings_id":"F"}),
    ] {
        assert!(lib.auto_printer(&profile(invalid)).is_err());
    }
}

#[test]
fn incompatible_defaults_offer_verified_process_and_same_material_variant() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"machine","name":"Printer","default_print_profile":"Wrong","default_filament_profile":"Original","nozzle_diameter":0.2},
        {"type":"process","name":"Wrong","compatible_printers":["Other"],"initial_layer_print_height":0.25},
        {"type":"process","name":"Fine","compatible_printers":["Printer"],"layer_height":0.1},
        {"type":"filament","name":"Original","filament_id":"A","filament_type":["PLA"],"compatible_printers":["Other"]},
        {"type":"filament","name":"Variant","inherits":"Original","compatible_printers":["Printer"]},
        {"type":"filament","name":"Another","filament_id":"B","filament_type":["PLA"],"compatible_printers":["Printer"]}
    ]).to_string()).unwrap();
    let mut pick = profile(json!({"printer_settings_id":"Printer"}));
    let p = lib.resolve(&pick).unwrap();
    let report = p.check().unwrap();
    assert!(!report.incompatible);
    assert_eq!(report.height, 0.1);
    assert_eq!(
        p.value("filament_settings_id"),
        Some(json!("Variant").to_string())
    );
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("Wrong") && w.contains("Fine") && w.contains("Variant"))
    );
    pick.put("print_settings_id", "Wrong");
    assert!(lib.resolve(&pick).unwrap().check().is_err());
}

#[test]
fn unbound_process_reports_nozzle_conflict_before_slicing() {
    let p = profile(
        json!({"print_settings_id":"Large","layer_height":0.35,"initial_layer_print_height":0.5,"line_width":0.8}),
    );
    assert!(
        p.check()
            .unwrap()
            .warnings
            .iter()
            .any(|w| w.contains("ugello"))
    );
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
    let (mut process, mut walls) = (Process::default(), WallSettings::default());
    let (motion, _) = p.apply(&mut s, &mut process, &mut walls).unwrap();
    assert!(
        Job::prepare_profile(&support::stock(2., false), s, process, walls, motion)
            .unwrap_err()
            .contains("ugello")
    );
}

fn sibling_catalog(extra: Value, defaults: Value) -> PresetLibrary {
    let mut rows = json!([
        {"type":"machine","name":"M","default_print_profile":"Missing","default_filament_profile":defaults},
        {"type":"process","name":"Fine","compatible_printers":["M"]},
        {"type":"filament","name":"Base","instantiation":"false","filament_vendor":["Factory"],"filament_type":["PLA"]},
        {"type":"filament","name":"Source","inherits":"Base","filament_id":"old","compatible_printers":["Other"]},
        {"type":"filament","name":"Sibling","inherits":"Base","filament_id":"new","compatible_printers":["M"]}
    ]);
    if !extra.is_null() {
        rows.as_array_mut().unwrap().push(extra);
    }
    PresetLibrary::from_json(&rows.to_string()).unwrap()
}

#[test]
fn implicit_machine_can_use_a_unique_sibling_with_a_warning() {
    let lib = sibling_catalog(Value::Null, json!(["Source"]));
    let mut selection = profile(json!({"printer_settings_id":"M"}));
    let p = lib.resolve(&selection).unwrap();
    let result: Value = serde_json::from_str(&p.json()).unwrap();
    assert_eq!(result["filament_settings_id"], "Sibling");
    assert_eq!(result["filament_ids"], json!(["new"]));
    assert_eq!(result["default_filament_profile"], json!(["Source"]));
    let report = p.check().unwrap();
    assert!(!report.incompatible);
    assert!(report.warnings.iter().any(|w| {
        ["Source", "Sibling", "old", "new", "Fine"]
            .iter()
            .all(|v| w.contains(v))
    }));
    for key in [
        "filament_settings_id",
        "default_filament_profile",
        "filament_vendor",
        "default_print_profile",
    ] {
        let mut explicit = selection.clone();
        explicit.put(
            key,
            if key == "default_print_profile" {
                "Missing"
            } else {
                "Source"
            },
        );
        assert!(lib.resolve(&explicit).is_err());
    }
    selection.put("print_settings_id", "Fine");
    assert!(
        lib.resolve(&selection)
            .unwrap()
            .check()
            .unwrap()
            .incompatible
    );
}

#[test]
fn tied_materials_need_a_declared_preference_and_same_id_wins() {
    let alt = json!({"type":"filament","name":"Other","inherits":"Base","filament_id":"third","compatible_printers":["M"]});
    let choice = profile(json!({"printer_settings_id":"M"}));
    let tied = sibling_catalog(alt.clone(), json!("Source"));
    assert!(tied.resolve(&choice).is_err());
    let preferred = sibling_catalog(alt.clone(), json!(["Source", "Other"]));
    assert_eq!(
        preferred
            .resolve(&choice)
            .unwrap()
            .value("filament_settings_id"),
        Some(json!("Other").to_string())
    );
    for (field, value, expected) in [
        ("filament_id", json!("old"), "Other"),
        ("filament_type", json!(["ABS"]), "Sibling"),
        ("filament_vendor", json!("Different"), "Sibling"),
        ("compatible_printers", json!([]), "Sibling"),
    ] {
        let mut row = alt.clone();
        row[field] = value;
        let lib = sibling_catalog(row, json!("Source"));
        assert_eq!(
            lib.resolve(&choice).unwrap().value("filament_settings_id"),
            Some(json!(expected).to_string())
        );
    }
}

#[test]
fn firmware_choice_respects_material_overrides_and_draft_metadata() {
    use orca_rust_core::profile::ConflictChoice::*;
    let p = profile(
        json!({"printer_settings_id":"M","use_firmware_retraction":true,"wipe":[0],"filament_wipe":[1],
        "retract_before_wipe":["75%"],"filament_retract_before_wipe":["60%"]}),
    );
    assert!(p.check().is_err());
    assert_eq!(p.conflict_choices(), vec![[Firmware, Wipe]]);
    let mut a = p.clone();
    a.resolve_conflict(Firmware).unwrap();
    assert_eq!(a.value("wipe"), p.value("wipe"));
    assert_eq!(a.value("filament_wipe"), Some(json!(["0"]).to_string()));
    for key in ["retract_before_wipe", "filament_retract_before_wipe"] {
        assert_eq!(a.value(key), Some(json!(["100%"]).to_string()));
    }
    assert!(
        a.value("different_settings_to_system")
            .unwrap()
            .contains("wipe")
    );
    a.check().unwrap();
    let saved = a.json();
    assert!(a.resolve_conflict(Wipe).is_err());
    assert_eq!(a.json(), saved);
    let mut b = p.clone();
    b.resolve_conflict(Wipe).unwrap();
    assert_eq!(b.value("filament_wipe"), p.value("filament_wipe"));
    b.check().unwrap();
    assert!(p.check().is_err());
}

#[test]
fn wipe_choices_skip_multiple_drives_and_inactive_overrides() {
    use orca_rust_core::profile::ConflictChoice::*;
    for value in [json!([0]), json!([true, true]), json!([]), json!("invalid")] {
        let mut p =
            profile(json!({"wipe":true,"use_firmware_retraction":true,"filament_wipe":value}));
        assert!(p.conflict_choices().is_empty());
        assert!(p.resolve_conflict(Firmware).is_err());
    }
    for value in [json!(["nil"]), json!([null]), json!(["null"])] {
        let mut p =
            profile(json!({"wipe":true,"use_firmware_retraction":true,"filament_wipe":value}));
        p.resolve_conflict(Firmware).unwrap();
        assert_eq!(p.value("filament_wipe"), Some(value.to_string()));
        p.check().unwrap();
    }
}

#[test]
fn reset_choices_are_scoped_to_complete_layer_commands() {
    use orca_rust_core::profile::ConflictChoice::*;
    let script = ";g92 E0\r\n  g92\te.00 ; Keep e0\r\nM117 G92 E0\r\nG92E0.";
    let p = profile(
        json!({"use_relative_e_distances":false,"layer_change_gcode":script,
        "before_layer_change_gcode":"G92 E0.000\n;after","machine_start_gcode":"G92 E0"}),
    );
    assert!(p.check().is_err());
    assert_eq!(p.conflict_choices(), vec![[Relative, Absolute]]);
    for (choice, expected) in [
        (Absolute, ";g92 E0\r\n; Keep e0\r\nM117 G92 E0\r\n"),
        (
            Relative,
            ";g92 E0\r\n  G92\tE.00 ; Keep e0\r\nM117 G92 E0\r\nG92E0.",
        ),
    ] {
        let mut a = p.clone();
        a.resolve_conflict(choice).unwrap();
        assert_eq!(
            a.value("layer_change_gcode"),
            Some(json!(expected).to_string())
        );
        assert_eq!(
            a.value("machine_start_gcode"),
            p.value("machine_start_gcode")
        );
        assert!(a.conflict_choices().is_empty());
        a.check().unwrap();
    }
    for text in [
        "G92 E0.01",
        "G92 E.",
        "G92 E00",
        "G92 E0 X0",
        "G92 E-0",
        ";G92 E0",
        "G92 E0.0.0",
    ] {
        let mut a = profile(json!({"use_relative_e_distances":false,"layer_change_gcode":text}));
        assert!(a.resolve_conflict(Absolute).is_err());
        assert_eq!(a.value("layer_change_gcode"), Some(json!(text).to_string()));
    }
}

#[test]
fn out_of_range_settings_require_explicit_scoped_corrections() {
    use orca_rust_core::profile::ConflictChoice::*;
    let p = profile(
        json!({"during_print_exhaust_fan_speed":[255],"complete_print_exhaust_fan_speed":"200","fan_max_speed":["1000"],
        "fan_min_speed":"25","retraction_distances_when_cut":["28"],"filament_retraction_distances_when_cut":["nil"]}),
    );
    assert!(p.check().is_err());
    for (choice, during, after) in [(FanDefaults, "60", "80"), (FanCap, "100", "100")] {
        let mut a = p.clone();
        a.resolve_conflict(choice).unwrap();
        assert_eq!(
            a.value("during_print_exhaust_fan_speed"),
            Some(json!([during]).to_string())
        );
        assert_eq!(
            a.value("complete_print_exhaust_fan_speed"),
            Some(json!(after).to_string())
        );
        assert_eq!(a.value("fan_min_speed"), p.value("fan_min_speed"));
        assert_eq!(a.value("fan_max_speed"), Some(json!(["100"]).to_string()));
        assert!(a.check().is_err());
        a.resolve_conflict(CutDefault).unwrap();
        assert_eq!(
            a.value("retraction_distances_when_cut"),
            Some(json!(["18"]).to_string())
        );
        assert_eq!(
            a.value("filament_retraction_distances_when_cut"),
            p.value("filament_retraction_distances_when_cut")
        );
        assert!(a.conflict_choices().is_empty());
        a.check().unwrap();
    }
}

#[test]
fn range_fixes_preserve_valid_or_ambiguous_values() {
    use orca_rust_core::profile::ConflictChoice::*;
    for value in [
        json!([101, 102]),
        json!("NaN"),
        json!(null),
        json!(-1),
        json!(18),
    ] {
        let mut p = profile(
            json!({"during_print_exhaust_fan_speed":value,"complete_print_exhaust_fan_speed":["100"],
            "fan_max_speed":"1000","retraction_distances_when_cut":value}),
        );
        p.resolve_conflict(FanDefaults).unwrap();
        assert_eq!(
            p.value("during_print_exhaust_fan_speed"),
            Some(value.to_string())
        );
        assert_eq!(
            p.value("complete_print_exhaust_fan_speed"),
            Some(json!(["100"]).to_string())
        );
        assert!(p.resolve_conflict(CutDefault).is_err());
    }
}

#[test]
fn unchanged_mode_is_not_pinned_when_removing_a_layer_reset() {
    use orca_rust_core::profile::ConflictChoice::*;
    let mut p = profile(
        json!({"printer_settings_id":"M", "use_relative_e_distances":false,
        "before_layer_change_gcode":"G28\nG92 E0\nM117 End"}),
    );
    assert!(p.check().unwrap_err().contains("G92 E0"));
    p.resolve_conflict(Absolute).unwrap();
    assert_eq!(p.value("use_relative_e_distances"), Some("false".into()));
    assert_eq!(
        p.value("different_settings_to_system"),
        Some(json!(["", "", "before_layer_change_gcode"]).to_string())
    );
    assert!(
        p.check()
            .unwrap()
            .inactive
            .iter()
            .any(|k| k == "before_layer_change_gcode")
    );
}

#[test]
fn machine_ceiling_is_an_explicit_replacement_only_for_redundant_heights() {
    use orca_rust_core::profile::ConflictChoice::BedHeight;
    let mut p = profile(json!({"printer_settings_id":"M","printable_height":"2100",
        "extruder_printable_height":["2100"],"extruder_printable_area":[]}));
    assert!(p.check().is_err());
    p.resolve_conflict(BedHeight).unwrap();
    assert_eq!(p.value("printable_height"), Some(json!("2100").to_string()));
    assert_eq!(
        p.value("extruder_printable_height"),
        Some(json!(["0"]).to_string())
    );
    p.check().unwrap();
    for data in [
        json!({"printable_height":"2100","extruder_printable_height":["2000"]}),
        json!({"printable_height":2100,"extruder_printable_height":[2100,2100]}),
        json!({"printable_height":2100,"extruder_printable_height":2100,"nozzle_diameter":[0.4,0.4]}),
        json!({"printable_height":2100,"extruder_printable_height":2100,"extruder_printable_area":["0x0,20x0,20x20"]}),
        json!({"printable_height":1000,"extruder_printable_height":"1000"}),
    ] {
        let mut p = profile(data);
        let before = p.json();
        assert!(p.resolve_conflict(BedHeight).is_err());
        assert_eq!(before, p.json());
    }
}

#[test]
fn layer_fit_changes_only_layers_exceeding_the_nozzle() {
    use orca_rust_core::profile::ConflictChoice::LayerFit;
    for (max, target) in [(0.16, 0.16), (0.32, 0.15), (0., 0.15)] {
        let mut p = profile(
            json!({"nozzle_diameter":[0.2],"layer_height":"0.24","initial_layer_print_height":0.2,
            "max_layer_height":[max],"min_layer_height":0.04}),
        );
        assert!(p.check().is_err());
        p.resolve_conflict(LayerFit).unwrap();
        assert_eq!(
            p.value("initial_layer_print_height"),
            Some(json!(0.2).to_string())
        );
        assert!((p.check().unwrap().height - target).abs() < 1e-8);
        assert!(p.resolve_conflict(LayerFit).is_err());
    }
    let mut p = profile(
        json!({"nozzle_diameter":0.4,"layer_height":0.18,"initial_layer_print_height":"0.6","max_layer_height":"0.3"}),
    );
    p.resolve_conflict(LayerFit).unwrap();
    assert_eq!(
        p.value("initial_layer_print_height"),
        Some(json!("0.3").to_string())
    );
    assert_eq!(p.check().unwrap().height, 0.18);
    for extra in [
        json!({"nozzle_diameter":[0.2,0.2],"layer_height":0.3}),
        json!({"nozzle_diameter":0.2,"layer_height":0.3,"min_layer_height":0.25}),
        json!({"layer_height":"0.45"}),
    ] {
        assert!(profile(extra).resolve_conflict(LayerFit).is_err());
    }
}

#[test]
fn shrinkage_requires_a_deliberate_choice_between_z_default_and_xy() {
    use orca_rust_core::profile::ConflictChoice::{ShrinkZDefault, ShrinkZFromXY};
    let p = profile(
        json!({"filament_shrink":["99.78%"],"filament_shrinkage_compensation_z":["0.22%"]}),
    );
    assert!(p.check().is_err());
    for (choice, expected) in [(ShrinkZDefault, "100%"), (ShrinkZFromXY, "99.78%")] {
        let mut q = p.clone();
        q.resolve_conflict(choice).unwrap();
        assert_eq!(
            q.value("filament_shrinkage_compensation_z"),
            Some(json!([expected]).to_string())
        );
        assert_eq!(q.value("filament_shrink"), p.value("filament_shrink"));
        q.check().unwrap();
    }
    let mut q = profile(json!({"filament_shrink":1,"filament_shrinkage_compensation_z":"0%"}));
    assert!(q.resolve_conflict(ShrinkZFromXY).is_err());
    assert!(q.resolve_conflict(ShrinkZDefault).is_ok());
    assert!(q.check().is_err());
}

#[test]
fn first_layer_temperature_recovery_requires_a_valid_same_plate_target() {
    use orca_rust_core::{profile::ConflictChoice::BedFirst, temperature::Plate};
    for plate in [
        "cool_plate_temp",
        "eng_plate_temp",
        "hot_plate_temp",
        "textured_plate_temp",
        "textured_cool_plate_temp",
        "supertack_plate_temp",
    ] {
        let first = format!("{plate}_initial_layer");
        let p = profile(
            json!({(plate):["100"],(first.clone()):["V"],"nozzle_temperature_initial_layer":215}),
        );
        assert!(p.check().is_err());
        let mut q = p.clone();
        q.resolve_conflict(BedFirst).unwrap();
        assert_eq!(q.value(&first), p.value(plate));
        assert_eq!(
            q.value("nozzle_temperature_initial_layer"),
            p.value("nozzle_temperature_initial_layer")
        );
        q.check().unwrap();
    }
    for value in [
        json!([100, 100]),
        json!(0),
        json!(Plate::Cool.limits().first + 1),
        json!("invalid"),
    ] {
        let mut p = profile(
            json!({"cool_plate_temp":value,"cool_plate_temp_initial_layer":"V","hot_plate_temp":100}),
        );
        assert!(p.resolve_conflict(BedFirst).is_err());
    }
}

#[test]
fn one_nozzle_accepts_repeated_limits_after_inheritance_and_flat_xy() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"machine","name":"Root","extruder_offset":["-20","10"],
            "retraction_speed":["40","40"],"machine_max_speed_x":[200,100,200,100]},
        {"type":"machine","name":"Single","inherits":"Root","nozzle_diameter":[0.4]},
        {"type":"machine","name":"Dual","inherits":"Root","nozzle_diameter":[0.4,0.4]},
        {"type":"machine","name":"Variant","inherits":"Single","printer_extruder_variant":["Direct Drive Standard","Direct Drive High Flow"]},
        {"type":"machine","name":"Different","inherits":"Single","extruder_offset":["-20x10","0x0"],"retraction_speed":[40,60]},
        {"type":"machine","name":"Identical","inherits":"Single","extruder_offset":["0x0","0x0"]}
    ]).to_string()).unwrap();
    let choose = |name: &str| {
        lib.resolve(&profile(json!({"printer_settings_id":name})))
            .unwrap()
    };
    let single = choose("Single");
    assert_eq!(
        single.value("extruder_offset"),
        Some(json!(["-20x10"]).to_string())
    );
    assert_eq!(
        single.value("retraction_speed"),
        Some(json!(["40"]).to_string())
    );
    assert_eq!(
        single.value("machine_max_speed_x"),
        Some(json!([200, 100]).to_string())
    );
    single.check().unwrap();
    assert_eq!(
        choose("Identical").value("extruder_offset"),
        Some(json!(["0x0"]).to_string())
    );
    for name in ["Dual", "Variant", "Root"] {
        let p = choose(name);
        assert_eq!(
            p.value("retraction_speed"),
            Some(json!(["40", "40"]).to_string())
        );
        assert_eq!(
            p.value("machine_max_speed_x"),
            Some(json!([200, 100, 200, 100]).to_string())
        );
    }
    assert!(choose("Different").check().is_err());
    let p = lib
        .resolve(&profile(
            json!({"printer_settings_id":"Single","retraction_speed":[30,30]}),
        ))
        .unwrap();
    assert!(p.check().is_err());
}

#[test]
fn cooling_flags_follow_filament_count_and_speeds_preserve_drive_variants() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"filament","name":"A","filament_diameter":["1.75"],"enable_overhang_bridge_fan":["1","0","0","0"],
         "slow_down_for_layer_cooling":["1","0"],"fan_max_speed":["80","60"],
         "filament_extruder_variant":["Direct Drive Standard","Direct Drive High Flow"]},
        {"type":"filament","name":"B","inherits":"A","filament_diameter":[1.75,1.75]},
        {"type":"filament","name":"C","inherits":"A","filament_self_index":[1,2]}
    ]).to_string()).unwrap();
    let choose = |name: &str| {
        lib.resolve(&profile(json!({"filament_settings_id":name})))
            .unwrap()
    };
    let single = choose("A");
    for key in ["enable_overhang_bridge_fan", "slow_down_for_layer_cooling"] {
        assert_eq!(single.value(key), Some(json!(["1"]).to_string()));
    }
    assert_eq!(
        single.value("fan_max_speed"),
        Some(json!(["80", "60"]).to_string())
    );
    single.check().unwrap();
    for name in ["B", "C"] {
        assert_eq!(
            choose(name).value("slow_down_for_layer_cooling"),
            Some(json!(["1", "0"]).to_string())
        );
    }
}

#[test]
fn preset_search_carries_an_explicit_tool_through_inheritance() {
    let lib=PresetLibrary::from_json(&json!([
        {"type":"machine","name":"Root","nozzle_diameter":[0.4,0.6],"instantiation":"false"},
        {"type":"machine","name":"Dual","inherits":"Root","instantiation":"true"},
        {"type":"machine","name":"Single","nozzle_diameter":0.4},
        {"type":"process","name":"Wide","compatible_printers":["Dual","Single"],"layer_height":0.35},
        {"type":"process","name":"Thin","compatible_printers":["Dual"],"layer_height":0.1},
        {"type":"filament","name":"Left","filament_printable":[1]},
        {"type":"filament","name":"Right","filament_printable":[2]}
    ]).to_string()).unwrap();
    assert_eq!(lib.tool_count("Dual").unwrap(), 2);
    let pick = profile(json!({"printer_settings_id":"Dual","filament_map":[2]}));
    let rows = lib.suggest("process", &pick).unwrap();
    assert!(rows.iter().any(|r| r.name == "Wide" && r.nozzle == 0.6));
    let rows = lib.suggest("filament", &pick).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Right");
    let pick = profile(json!({"print_settings_id":"Wide","filament_map":[2]}));
    assert_eq!(lib.auto_printer(&pick).unwrap().name, "Dual");
    let invalid = profile(json!({"print_settings_id":"Wide","filament_map":[1,2]}));
    assert!(lib.suggest("machine", &invalid).is_err());
}

#[test]
fn paired_search_respects_both_explicit_selections_and_uses_the_preferred_process() {
    let lib=PresetLibrary::from_json(r#"[
        {"type":"machine","name":"M","nozzle_diameter":[0.4,0.6],"default_print_profile":"Quality","default_filament_profile":["House"]},
        {"type":"process","name":"Draft","compatible_printers":["M"]},
        {"type":"process","name":"Quality","compatible_printers_condition":"nozzle_diameter == 0.6"},
        {"type":"process","name":"Unverified","compatible_printers_condition":"unsupported()"},
        {"type":"process","name":"Other","compatible_printers":["Different"]},
        {"type":"filament","name":"A","compatible_prints":["Draft"]},
        {"type":"filament","name":"House","filament_id":"ID","filament_type":["PLA"],"compatible_printers":["Different"]},
        {"type":"filament","name":"House @M","filament_id":"ID","filament_type":["PLA"],"compatible_prints":["Quality"]}
    ]"#).unwrap();
    let mut pick = profile(json!({"printer_settings_id":"M"}));
    assert!(lib.suggest("combination", &pick).is_err());
    pick.put("filament_map", "2");
    let before = pick.json();
    let rows = lib.suggest("combination", &pick).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "Quality");
    assert_eq!(rows[0].filament.as_deref(), Some("House @M"));
    assert_eq!(rows[1].name, "Draft");
    assert_eq!(rows[1].filament.as_deref(), Some("A"));
    assert_eq!(pick.json(), before);
    pick.put("filament_settings_id", "A");
    assert_eq!(lib.suggest("combination", &pick).unwrap().len(), 1);
    pick.put("print_settings_id", "Quality");
    assert!(lib.suggest("combination", &pick).unwrap().is_empty());
    pick.put("filament_settings_id", "House @M");
    assert_eq!(lib.suggest("combination", &pick).unwrap().len(), 1);
    pick.put("filament_map", "1");
    assert!(lib.suggest("combination", &pick).unwrap().is_empty());
    pick.put("filament_map", "3");
    assert!(lib.suggest("combination", &pick).is_err());
}

#[test]
fn support_slot_repair_is_explicit_scoped_and_persists_on_refresh() {
    use orca_rust_core::profile::ConflictChoice::SupportCurrent;
    let lib = PresetLibrary::from_json(
        r#"[
        {"type":"machine","name":"Dual","nozzle_diameter":[0.4,0.4]},
        {"type":"process","name":"P","support_interface_filament":2,"support_filament":1}
    ]"#,
    )
    .unwrap();
    let mut p = lib
        .resolve(&profile(
            json!({"printer_settings_id":"Dual","filament_map":[2],"print_settings_id":"P"}),
        ))
        .unwrap();
    assert_eq!(p.check().unwrap().warnings.len(), 1);
    p.resolve_conflict(SupportCurrent).unwrap();
    assert!(p.check().unwrap().warnings.is_empty());
    assert_eq!(p.value("support_filament"), Some("1".into()));
    assert_eq!(
        p.value("support_interface_filament"),
        Some(json!("0").to_string())
    );
    assert_eq!(
        lib.refresh(&p).unwrap().value("support_interface_filament"),
        p.value("support_interface_filament")
    );
    assert!(p.resolve_conflict(SupportCurrent).is_err());
    for v in [
        json!({"filament_map":[1,2],"support_filament":2}),
        json!({"filament_settings_id":["A","B"],"support_filament":2}),
        json!({"support_interface_filament":2.5}),
    ] {
        let mut p = profile(v);
        let before = p.json();
        assert!(p.resolve_conflict(SupportCurrent).is_err());
        assert_eq!(before, p.json());
    }
}

#[test]
fn a1_defaults_follow_the_nozzle_and_respect_the_selected_plate() {
    let lib = PresetLibrary::bambu_a1().unwrap();
    assert_eq!(lib.names("machine").count(), 4);
    assert_eq!(lib.names("process").count(), 29);
    assert_eq!(lib.names("filament").count(), 144);
    for (nozzle, height) in [(0.2, 0.1), (0.4, 0.2), (0.6, 0.3), (0.8, 0.4)] {
        let result = lib
            .resolve(&profile(json!({"printer_variant":nozzle.to_string()})))
            .unwrap();
        let report = result.check().unwrap();
        assert_eq!((report.nozzle, report.height), (nozzle, height));
        assert_eq!(report.plate, "Textured PEI Plate");
        assert!(!report.incompatible && report.warnings.is_empty());
        let mut settings = Settings {
            volume: Volume {
                x: 220.,
                y: 220.,
                z: 250.,
            },
            position: [124., 124.],
            width: 0.4,
            height: 0.2,
        };
        let (mut process, mut walls) = (Process::default(), WallSettings::default());
        let (motion, _) = result
            .apply(&mut settings, &mut process, &mut walls)
            .unwrap();
        let v = settings.volume;
        assert_eq!([v.x, v.y, v.z], [256.; 3]);
        assert_eq!(motion.temperature.bed().first, 65);
        assert_eq!(motion.temperature.nozzle.first, 220);
        let job =
            Job::prepare_profile(&support::stock(2., false), settings, process, walls, motion)
                .unwrap();
        let top = if nozzle == 0.6 { 2.1 } else { 2. };
        assert!((job.layers().last().unwrap().z - top).abs() < 1e-6);
    }
    let cool = lib
        .resolve(&profile(json!({
            "printer_settings_id": PresetLibrary::A1_STANDARD,
            "curr_bed_type": "Cool Plate"
        })))
        .unwrap();
    assert_eq!(cool.check().unwrap().plate, "Cool Plate");
    assert!(
        lib.resolve(&profile(json!({"printer_variant":"0.5"})))
            .is_err()
    );
}

#[test]
fn the_system_layer_default_yields_to_inherited_and_project_values() {
    let lib = PresetLibrary::from_json(
        r#"[
        {"type":"process","name":"Standard","from":"system"},
        {"type":"process","name":"Parent","precise_z_height":"1"},
        {"type":"process","name":"Precise","from":"system","inherits":"Parent"},
        {"type":"process","name":"Partial"}
    ]"#,
    )
    .unwrap();
    let setting = |name, value: Option<&str>| {
        let mut p = profile(json!({"print_settings_id":name}));
        if let Some(v) = value {
            p.put("precise_z_height", v);
        }
        lib.resolve(&p).unwrap().value("precise_z_height")
    };
    assert_eq!(setting("Standard", None), Some("\"0\"".into()));
    assert_eq!(setting("Precise", None), Some("\"1\"".into()));
    assert_eq!(setting("Standard", Some("1")), Some("\"1\"".into()));
    assert_eq!(setting("Partial", None), None);
}
