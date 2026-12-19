mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    profile::{Motion, Profile},
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};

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

fn apply(options: Value) -> Result<(Process, WallSettings, Motion), String> {
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let profile = Profile::from_json(&options.to_string())?;
    let (m, inactive) = profile.apply(&mut s, &mut p, &mut w)?;
    assert!(inactive.is_empty());
    Ok((p, w, m))
}

fn prepare(cfg: Value) -> Result<Job, String> {
    let (p, w, m) = apply(cfg)?;
    Job::prepare_profile(&support::stock(2., false), SETTINGS, p, w, m)
}

#[test]
fn profile_drives_messages_and_checks_without_changing_moves() {
    let mut profile: Value =
        serde_json::from_str(include_str!("../examples/identity.json")).unwrap();
    let job = prepare(profile.clone()).unwrap();
    assert!(job.warning().is_none());
    let code = job.simulation_gcode();
    assert_eq!(code.matches("M117 Core One PETG #287FC6").count(), 1);
    assert!(code.contains("; filament_settings_id = \"PETG Blue\"\n"));
    assert!(code.contains("; extruder_colour = #287FC6\n"));
    assert!(code.contains("; CONFIG_BLOCK_END\n"));
    profile["nozzle_type"] = json!("brass");
    profile["nozzle_temperature"] = json!(210);
    profile["nozzle_temperature_initial_layer"] = json!(270);
    let warning = prepare(profile.clone()).unwrap().warning().unwrap();
    for word in ["HRC", "45", "210", "270"] {
        assert!(warning.contains(word), "{warning}");
    }
    profile["nozzle_hrc"] = json!(45);
    profile["gcode_skip_config_block"] = json!(true);
    let fixed = prepare(profile).unwrap();
    assert!(!fixed.warning().unwrap().contains("HRC"));
    assert!(!fixed.simulation_gcode().contains("CONFIG_BLOCK"));
    assert_eq!(job.usage().length, fixed.usage().length);
}

#[test]
fn block_escapes_notes_and_excludes_private_or_inactive_fields() {
    let p = Profile::from_json(
        &json!({
            "notes":"a\r\nG1 X900\nM112", "filament_notes":["test; \"A\""],
            "printer_notes":"X\\Y", "printhost_password":"secret",
            "machine_start_gcode":"G28", "gcode_add_line_number":1
        })
        .to_string(),
    )
    .unwrap();
    let (mut s, mut proc, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, ignored) = p.apply(&mut s, &mut proc, &mut w).unwrap();
    assert_eq!(ignored.len(), 1);
    let job = Job::prepare_profile(&support::stock(2., false), s, proc, w, motion).unwrap();
    let code = job.simulation_gcode();
    assert!(code.contains(r#"; notes = a\r\nG1 X900\nM112"#));
    assert!(code.contains(r#"; filament_notes = "test; \"A\"""#));
    assert!(code.contains(r#"; printer_notes = X\\Y"#));
    assert!(!code.contains("secret") && !code.contains("G28"));
    assert!(code.lines().all(|l| !l.contains(" M112")));
    assert!(
        !prepare(json!({}))
            .unwrap()
            .simulation_gcode()
            .contains("CONFIG_BLOCK")
    );
}

#[test]
fn vector_and_scalar_settings_are_typed_in_all_hook_scopes() {
    let job=prepare(json!({
        "filament_soluble":[true],"nozzle_hrc":"55","filament_type":"PVA",
        "nozzle_type":"stainless_steel","nozzle_volume_type":"High Flow",
        "filament_ids":["F9"],"hotend_heating_rate":[2.5],"printer_model":"One",
        "before_layer_change_gcode":"; TEST {filament_soluble[0]} {nozzle_type[0]} {nozzle_volume_type[0]} {nozzle_hrc+1}",
        "layer_change_gcode":"; MODEL [printer_model] {filament_ids[current_filament_id]} {hotend_heating_rate[0]*2}",
        "change_extrusion_role_gcode":"{if filament_type[0] == \"PVA\" && extrusion_role == \"ExternalPerimeter\"}\nM118 {filament_type[0]}\n{endif}"
    })).unwrap();
    let code = job.simulation_gcode();
    for line in ["; TEST true 2 1 56", "; MODEL One F9 5", "M118 PVA"] {
        assert!(code.lines().any(|l| l == line), "{line}");
    }
}

#[test]
fn invalid_values_fail_and_unsupported_references_stay_inactive() {
    for cfg in [
        json!({"filament_type":["PLA","ABS"]}),
        json!({"nozzle_type":"wood"}),
        json!({"nozzle_temperature_range_high":1501}),
        json!({"nozzle_hrc":-1}),
        json!({"required_nozzle_HRC":501}),
        json!({"nozzle_volume":"NaN"}),
        json!({"filament_dev_ams_drying_time":-1}),
        json!({"filament_soluble":"yes"}),
        json!({"filament_colour":"red"}),
        json!({"extruder_colour":"#FCE94F,#112233"}),
        json!({"printer_model":"Bad\nM112"}),
    ] {
        assert!(apply(cfg.clone()).is_err(), "{cfg}");
    }
    for text in [
        "; {filament_type[1]}",
        "; {printer_model[0]}",
        "M117 {printhost_password}",
    ] {
        let p = Profile::from_json(&json!({"layer_change_gcode":text}).to_string()).unwrap();
        let (_, inactive) = p
            .apply(
                &mut SETTINGS.clone(),
                &mut Process::default(),
                &mut WallSettings::default(),
            )
            .unwrap();
        assert_eq!(inactive, ["layer_change_gcode"]);
    }
}

#[test]
fn notes_are_one_line_even_in_messages_and_expansion_is_bounded() {
    let mut profile = json!({"layer_change_gcode":"M117 {notes}", "notes":"Prima\nG1 X700\rM112", "gcode_skip_config_block":true});
    let code = prepare(profile.clone()).unwrap().simulation_gcode();
    assert!(code.contains(r"M117 Prima\nG1 X700\rM112"));
    assert!(
        !code
            .lines()
            .any(|s| s.starts_with("G1 X700") || s.starts_with("M112"))
    );
    profile["notes"] = json!("a".repeat(9000));
    profile["layer_change_gcode"] = json!("M117 {notes} {notes}");
    assert!(prepare(profile).err().unwrap().contains("16 KiB"));
}

#[test]
fn advisory_temperature_ranges_and_hardness_preserve_slicing() {
    let profile = json!({"filament_type":["PLA"], "nozzle_temperature_range_low":170, "nozzle_temperature_range_high":255,
        "nozzle_type":"stainless_steel","required_nozzle_HRC":55});
    let warning = prepare(profile).unwrap().warning().unwrap();
    assert!(warning.contains("180–240") && warning.contains("20 HRC"));
    let invalid = json!({"nozzle_temperature_range_low":250,"nozzle_temperature_range_high":230});
    assert!(
        prepare(invalid)
            .unwrap()
            .warning()
            .unwrap()
            .contains("supera")
    );
    for (name, hardness) in [
        ("brass", 2),
        ("tungsten_carbide", 85),
        ("hardened_steel", 55),
        ("undefine", 0),
    ] {
        let (_, _, m) = apply(json!({"nozzle_type":[name]})).unwrap();
        assert_eq!(m.details.hardness(), hardness);
    }
}

#[test]
fn drying_presets_index_modes_separately_from_tools() {
    let mut profile = json!({
        "filament_dev_ams_drying_ams_limitations":["1","0"],
        "filament_dev_ams_drying_temperature":["65",80,61,72],
        "extruder_colour":["FF4D4F"],
        "layer_change_gcode":"; PROBE {filament_dev_ams_drying_temperature[2]} {filament_dev_ams_drying_ams_limitations[1]}"
    });
    let job = prepare(profile.clone()).unwrap();
    let code = job.simulation_gcode();
    assert!(code.contains("; PROBE 61 0\n"));
    assert!(code.contains("; filament_dev_ams_drying_temperature = 65,80,61,72\n"));
    assert!(code.contains("; filament_dev_ams_drying_ams_limitations = 1;0\n"));
    let (_, _, motion) = apply(profile.clone()).unwrap();
    assert_eq!(motion.details.colour(), Some("#FF4D4F"));
    profile["filament_dev_ams_drying_temperature"] = json!([65]);
    assert!(
        prepare(profile)
            .err()
            .unwrap()
            .contains("layer_change_gcode")
    );
}

#[test]
fn repeated_legacy_machine_colour_is_unambiguous() {
    let (_, _, motion) = apply(json!({"extruder_colour":"#FCE94F,#FCE94F"})).unwrap();
    assert_eq!(motion.details.colour(), Some("#FCE94F"));
}

#[test]
fn integration_values_stay_out_of_motion_warnings_and_gcode() {
    let cfg = json!({"printhost_apikey":"secret","print_host":"secret","printhost_user":"secret",
        "print_plugin_config_overrides":"secret","post_process":["secret"],"slicing_pipeline_plugin":["secret"]});
    let (_, _, motion) = apply(cfg.clone()).unwrap();
    assert!(!format!("{motion:?}").contains("secret"));
    let job = prepare(cfg).unwrap();
    let message = job.warning().unwrap();
    assert!(
        message.contains("offline")
            && message.contains("print_plugin_config_overrides")
            && !message.contains("secret")
    );
    assert_eq!(
        job.simulation_gcode(),
        prepare(json!({})).unwrap().simulation_gcode()
    );
}
