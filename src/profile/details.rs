//! Read-only single-tool profile data shared by the inspector, desktop,
//! preflight and G-code templates. Never enumerate arbitrary JSON keys
//! for export: a profile may also carry network credentials or scripts.
use super::limits::recommended;
use crate::temperature::Temperature;
use std::{collections::BTreeMap, fmt::Write, sync::Arc};

#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind {
    Text,
    Notes,
    Colour,
    Flag,
    Integer(i32),
    Real,
    Percent,
    Choice(&'static [&'static str]),
}
use Kind::*;

#[derive(Debug)]
pub(crate) struct Field {
    pub name: &'static str,
    pub kind: Kind,
    pub vector: bool,
    default: &'static str,
}

const fn scalar(name: &'static str, kind: Kind, default: &'static str) -> Field {
    Field {
        name,
        kind,
        vector: false,
        default,
    }
}
const fn vector(name: &'static str, kind: Kind, default: &'static str) -> Field {
    Field {
        name,
        kind,
        vector: true,
        default,
    }
}

const NOZZLES: &[&str] = &[
    "undefine",
    "hardened_steel",
    "stainless_steel",
    "tungsten_carbide",
    "brass",
];
pub(crate) const VOLUMES: &[&str] = &[
    "Standard",
    "High Flow",
    "Hybrid",
    "TPU High Flow",
    "E3D High Flow",
    "Extra High Flow",
];
const TEMP: Kind = Integer(Temperature::MAX as i32);
const SKIP: &str = "gcode_skip_config_block";

const FIELDS: &[Field] = &[
    scalar("bed_custom_texture", Text, ""),
    scalar("bed_custom_model", Text, ""),
    scalar("bbl_calib_mark_logo", Flag, "1"),
    scalar("brim_ears", Flag, "0"),
    scalar("ironing_expansion", Real, "0"),
    scalar("has_scarf_joint_seam", Flag, "0"),
    scalar("start_end_points", Text, "30x-3,54x245"),
    scalar("change_filament_gcode", Notes, ""),
    scalar("outer_wall_filament_id", Integer(i32::MAX), "0"),
    scalar("inner_wall_filament_id", Integer(i32::MAX), "0"),
    scalar("sparse_infill_filament_id", Integer(i32::MAX), "0"),
    scalar("internal_solid_filament_id", Integer(i32::MAX), "0"),
    scalar("top_surface_filament_id", Integer(i32::MAX), "0"),
    scalar("bottom_surface_filament_id", Integer(i32::MAX), "0"),
    scalar("support_filament", Integer(i32::MAX), "0"),
    scalar("support_interface_filament", Integer(i32::MAX), "0"),
    scalar("support_interface_not_for_body", Flag, "1"),
    scalar("timelapse_type", Choice(&["0", "1"]), "0"),
    scalar("farthest_point_timelapse", Flag, "0"),
    scalar("enable_wrapping_detection", Flag, "0"),
    scalar("wrapping_detection_layers", Integer(i32::MAX), "20"),
    scalar("best_object_pos", Text, "0.5,0.5"),
    scalar("thumbnails", Text, ""),
    scalar(
        "thumbnails_format",
        Choice(crate::job::gcode::preview::FORMATS),
        "PNG",
    ),
    scalar("use_3mf", Flag, "0"),
    scalar(
        "bed_temperature_formula",
        Choice(&["by_first_filament", "by_highest_temp"]),
        "by_highest_temp",
    ),
    vector("filament_printable", Integer(i32::MAX), "3"),
    vector("filament_extruder_compatibility", Integer(i32::MAX), "0"),
    vector("filament_colour_type", Text, "1"),
    vector("filament_multi_colour", Text, ""),
    vector("filament_self_index", Integer(1), "1"),
    scalar("master_extruder_id", Integer(64), "1"),
    vector("extruder_max_nozzle_count", Integer(i32::MAX), "1"),
    vector("extruder_nozzle_count", Integer(i32::MAX), "1"),
    vector("extruder_nozzle_volume_type", Choice(VOLUMES), "Standard"),
    vector("extruder_ams_count", Text, ""),
    vector("extruder_nozzle_stats", Text, ""),
    vector("filament_max_temperature_drop_when_ec", Real, "0"),
    scalar("handle_hotend_as_extruder", Flag, "0"),
    scalar("has_filament_switcher", Flag, "0"),
    scalar("enable_filament_dynamic_map", Flag, "0"),
    scalar("group_algo_with_time", Flag, "0"),
    scalar("single_extruder_multi_material_priming", Flag, "0"),
    vector("filament_map_2", Integer(i32::MAX), "0"),
    vector("filament_map", Integer(1), "1"),
    vector("physical_extruder_map", Integer(0), "0"),
    vector("filament_nozzle_map", Integer(i32::MAX), "0"),
    vector("filament_volume_map", Integer(6), "0"),
    scalar(
        "filament_map_mode",
        Choice(&[
            "Auto For Flush",
            "Auto For Match",
            "Manual",
            "Nozzle Manual",
        ]),
        "Auto For Flush",
    ),
    vector("upward_compatible_machine", Text, ""),
    vector("different_settings_to_system", Text, ""),
    scalar("preset_name", Text, ""),
    vector("preset_names", Text, ""),
    vector(
        "extruder_type",
        Choice(&["Direct Drive", "Bowden"]),
        "Direct Drive",
    ),
    scalar(
        "fan_direction",
        Choice(&["undefine", "left", "right", "both"]),
        "undefine",
    ),
    scalar("support_cooling_filter", Flag, "0"),
    scalar("cooling_filter_enabled", Flag, "0"),
    scalar("support_multi_bed_types", Flag, "0"),
    scalar("single_extruder_multi_material", Flag, "0"),
    scalar("printer_variant", Text, ""),
    scalar("printer_technology", Choice(&["FFF"]), "FFF"),
    scalar("default_print_profile", Text, ""),
    vector("default_filament_profile", Text, ""),
    vector("default_filament_colour", Colour, ""),
    scalar("default_bed_type", Text, ""),
    vector("default_nozzle_volume_type", Choice(VOLUMES), "Standard"),
    scalar("printer_model", Text, ""),
    scalar(
        "printer_structure",
        Choice(&["undefine", "corexy", "i3", "hbot", "delta"]),
        "undefine",
    ),
    scalar("printer_settings_id", Text, ""),
    scalar("printer_notes", Notes, ""),
    scalar("print_settings_id", Text, ""),
    scalar(
        "print_sequence",
        Choice(&["by layer", "by object"]),
        "by layer",
    ),
    scalar("combine_brims", Flag, "0"),
    scalar("notes", Notes, ""),
    scalar(SKIP, Flag, "0"),
    scalar("nozzle_height", Real, "2.5"),
    scalar("extruder_clearance_radius", Real, "40"),
    scalar("extruder_clearance_height_to_rod", Real, "40"),
    scalar("extruder_clearance_height_to_lid", Real, "120"),
    scalar("extruder_clearance_dist_to_rod", Real, "40"),
    scalar("enable_prime_tower", Flag, "0"),
    scalar("manual_filament_change", Flag, "0"),
    scalar(
        "toolchange_ordering",
        Choice(&["default", "cyclic"]),
        "default",
    ),
    scalar("toolchange_cyclic_order", Text, ""),
    scalar("toolchange_cyclic_first_layer", Flag, "0"),
    scalar(
        "first_layer_sequence_choice",
        Choice(&["Auto", "Customize"]),
        "Auto",
    ),
    scalar(
        "other_layers_sequence_choice",
        Choice(&["Auto", "Customize"]),
        "Auto",
    ),
    vector("first_layer_print_sequence", Integer(16), "0"),
    vector("other_layers_print_sequence", Integer(16), "0"),
    scalar("other_layers_print_sequence_nums", Integer(i32::MAX), "0"),
    scalar("flush_into_infill", Flag, "0"),
    scalar("flush_into_objects", Flag, "0"),
    scalar("flush_into_support", Flag, "1"),
    scalar("support_object_skip_flush", Flag, "0"),
    scalar("support_fast_purge_mode", Flag, "0"),
    scalar("prime_tower_infill_gap", Percent, "150"),
    scalar("wipe_tower_extra_flow", Percent, "100"),
    scalar("wipe_tower_extra_spacing", Percent, "100"),
    scalar("wipe_tower_bridging", Real, "10"),
    scalar("wipe_tower_max_purge_speed", Real, "90"),
    scalar("wipe_tower_filament", Integer(i32::MAX), "0"),
    scalar("wipe_tower_fillet_wall", Flag, "1"),
    scalar("wipe_tower_no_sparse_layers", Flag, "0"),
    scalar("wipe_tower_sparse_layers_combination", Flag, "0"),
    scalar("prime_tower_skip_points", Flag, "1"),
    scalar("prime_tower_enable_framework", Flag, "0"),
    scalar("prime_tower_flat_ironing", Flag, "0"),
    scalar("enable_tower_interface_features", Flag, "0"),
    scalar("enable_tower_interface_cooldown_during_tower", Flag, "0"),
    scalar("tool_change_on_wipe_tower", Flag, "0"),
    scalar("wait_for_temp_on_wipe_tower", Flag, "0"),
    scalar("high_current_on_filament_swap", Flag, "0"),
    vector(
        "filament_tower_interface_print_temp",
        Integer(i32::MAX),
        "-1",
    ),
    vector("filament_tower_interface_pre_extrusion_dist", Real, "10"),
    vector("filament_tower_interface_pre_extrusion_length", Real, "0"),
    vector("filament_tower_ironing_area", Real, "4"),
    vector("filament_tower_interface_purge_volume", Real, "20"),
    scalar("prime_tower_width", Real, "60"),
    scalar("prime_tower_brim_width", Real, "3"),
    scalar("wipe_tower_type", Choice(&["type1", "type2"]), "type2"),
    scalar(
        "wipe_tower_wall_type",
        Choice(&["rectangle", "cone", "rib"]),
        "rib",
    ),
    scalar("wipe_tower_rib_width", Real, "8"),
    scalar("wipe_tower_extra_rib_length", Real, "0"),
    scalar("wipe_tower_cone_angle", Real, "30"),
    scalar("wipe_tower_rotation_angle", Real, "0"),
    vector("wipe_tower_x", Real, "15"),
    vector("wipe_tower_y", Real, "220"),
    scalar("nozzle_hrc", Integer(500), "0"),
    vector("nozzle_type", Choice(NOZZLES), "undefine"),
    vector("nozzle_volume_type", Choice(VOLUMES), "Standard"),
    vector("nozzle_volume", Real, "0"),
    vector("nozzle_flush_dataset", Integer(2), "0"),
    vector("filament_is_mixed", Flag, "0"),
    vector("filament_mixed_components", Text, ""),
    vector("filament_mixed_sublayer_ratios", Text, ""),
    vector("filament_mixed_gradient", Flag, "0"),
    vector("filament_mixed_gradient_range", Text, ""),
    vector("filament_mixed_gradient_curve", Text, ""),
    vector("filament_mixed_gradient_per_part", Flag, "0"),
    scalar("enable_mixed_color_sublayer", Flag, "0"),
    scalar("enable_long_retraction_when_cut", Integer(2), "0"),
    vector("long_retractions_when_cut", Flag, "0"),
    vector("retraction_distances_when_cut", Real, "18"),
    vector("long_retractions_when_ec", Flag, "0"),
    vector("retraction_distances_when_ec", Real, "10"),
    vector("retract_length_toolchange", Real, "10"),
    vector("retract_restart_extra_toolchange", Real, "0"),
    vector("filament_long_retractions_when_cut", Flag, "nil"),
    vector("filament_retraction_distances_when_cut", Real, "nil"),
    vector("filament_retract_length_toolchange", Real, "nil"),
    vector("filament_retract_restart_extra_toolchange", Real, "nil"),
    vector("deretract_speed_extruder_change", Real, "0"),
    scalar("prime_volume", Real, "45"),
    scalar(
        "prime_volume_mode",
        Choice(&["Default", "Saving", "Fast"]),
        "Default",
    ),
    scalar("purge_in_prime_tower", Flag, "1"),
    vector("filament_minimal_purge_on_wipe_tower", Real, "15"),
    vector("filament_prime_volume", Real, "45"),
    vector("filament_prime_volume_nc", Real, "60"),
    vector("filament_flush_volumetric_speed", Real, "0"),
    vector("filament_flush_temp", TEMP, "0"),
    vector("filament_flush_temp_fast", TEMP, "0"),
    vector("grab_length", Real, "0"),
    vector("wiping_volumes_extruders", Real, "70"),
    vector("flush_volumes_matrix", Real, "0"),
    vector("flush_volumes_vector", Real, "140"),
    vector("flush_multiplier", Real, "0.3"),
    vector("flush_multiplier_fast", Real, "1.2"),
    vector("filament_ramming_travel_time", Real, "0"),
    vector("filament_ramming_travel_time_nc", Real, "0"),
    vector("filament_ramming_volumetric_speed", Real, "-1"),
    vector("filament_ramming_volumetric_speed_nc", Real, "-1"),
    vector("filament_cooling_before_tower", Real, "10"),
    vector("filament_change_length", Real, "10"),
    vector("filament_change_length_nc", Real, "10"),
    vector("filament_pre_cooling_temperature", TEMP, "0"),
    vector("filament_pre_cooling_temperature_nc", TEMP, "0"),
    vector("filament_retract_length_nc", Real, "10"),
    scalar("cooling_tube_length", Real, "5"),
    scalar("cooling_tube_retraction", Real, "91.5"),
    scalar("parking_pos_retraction", Real, "92"),
    scalar("extra_loading_move", Real, "-2"),
    scalar("enable_filament_ramming", Flag, "1"),
    vector("filament_loading_speed", Real, "28"),
    vector("filament_loading_speed_start", Real, "3"),
    vector("filament_unloading_speed", Real, "90"),
    vector("filament_unloading_speed_start", Real, "100"),
    vector("filament_toolchange_delay", Real, "0"),
    vector("filament_cooling_moves", Integer(20), "4"),
    vector("filament_cooling_initial_speed", Real, "2.2"),
    vector("filament_cooling_final_speed", Real, "3.4"),
    vector("filament_stamping_distance", Real, "0"),
    vector("filament_stamping_loading_speed", Real, "0"),
    vector("filament_multitool_ramming", Flag, "0"),
    vector("filament_multitool_ramming_flow", Real, "10"),
    vector("filament_multitool_ramming_volume", Real, "10"),
    vector(
        "filament_ramming_parameters",
        Text,
        concat!(
            "120 100 6.6 6.8 7.2 7.6 7.9 8.2 8.7 9.4 9.9 10.0|",
            " 0.05 6.6 0.45 6.8 0.95 7.8 1.45 8.3 1.95 9.7 2.45 10 2.95 7.6 3.45 7.6 3.95 7.6 4.45 7.6 4.95 7.6"
        ),
    ),
    scalar("machine_load_filament_time", Real, "0"),
    scalar("machine_unload_filament_time", Real, "0"),
    scalar("machine_tool_change_time", Real, "0"),
    scalar("machine_hotend_change_time", Real, "0"),
    scalar("machine_prepare_compensation_time", Real, "260"),
    scalar("enable_pre_heating", Flag, "0"),
    scalar("ooze_prevention", Flag, "0"),
    scalar("preheat_time", Real, "30"),
    scalar("preheat_steps", Integer(10), "1"),
    scalar("standby_temperature_delta", TEMP, "-5"),
    vector("filament_preheat_temperature_delta", Real, "0"),
    vector("hotend_heating_rate", Real, "2"),
    vector("hotend_cooling_rate", Real, "2"),
    vector("idle_temperature", TEMP, "0"),
    vector("required_nozzle_HRC", Integer(500), "0"),
    vector("nozzle_temperature_range_low", TEMP, "190"),
    vector("nozzle_temperature_range_high", TEMP, "240"),
    vector("filament_type", Text, "PLA"),
    vector("filament_settings_id", Text, ""),
    vector("filament_ids", Text, ""),
    vector("filament_notes", Notes, ""),
    vector("filament_colour", Colour, "#F2754E"),
    vector("extruder_colour", Colour, ""),
    vector("filament_is_support", Flag, "0"),
    vector("filament_soluble", Flag, "0"),
    vector("filament_adhesiveness_category", Integer(i32::MAX), "0"),
    vector("filament_dev_ams_drying_ams_limitations", Text, ""),
    vector("filament_dev_ams_drying_temperature", Real, "0"),
    vector("filament_dev_ams_drying_time", Real, "0"),
    vector(
        "filament_dev_ams_drying_heat_distortion_temperature",
        Real,
        "0",
    ),
    vector("filament_dev_chamber_drying_bed_temperature", Real, "0"),
    vector("filament_dev_chamber_drying_time", Real, "0"),
    vector("filament_dev_drying_softening_temperature", Real, "0"),
    vector("filament_dev_drying_cooling_temperature", Real, "0"),
];

pub(crate) fn field(name: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.name == name)
}

#[derive(Default, Debug, Clone)]
pub struct Details {
    pub tool: Option<super::Tool>,
    // A material plan may be supplied before slicing, independently
    // of the single-tool settings used for G-code and motion.
    pub(crate) region_materials: [u8; 6],
    pub(super) fields: Arc<BTreeMap<&'static str, Vec<String>>>,
    warnings: Arc<[String]>,
    pub(super) incompatible: bool,
    pub(super) has_max_flow: bool,
    // Preserve the unscaled width inputs for Orca's script calculation.
    pub(super) script_outer_width: Option<crate::scarf::Amount>,
    pub(super) script_line_width: Option<crate::scarf::Amount>,
    pub(super) has_outer_speed: bool,
    pub(crate) ironing_process: crate::surface::IroningValues,
}

impl Field {
    pub(crate) fn sequence(&self) -> bool {
        matches!(
            self.name,
            "first_layer_print_sequence" | "other_layers_print_sequence"
        )
    }
    fn nozzle_list(&self) -> bool {
        matches!(
            self.name,
            "extruder_max_nozzle_count"
                | "extruder_nozzle_count"
                | "extruder_nozzle_volume_type"
                | "extruder_ams_count"
                | "extruder_nozzle_stats"
                | "filament_max_temperature_drop_when_ec"
        )
    }
    fn volumes(&self) -> bool {
        matches!(
            self.name,
            "flush_volumes_matrix"
                | "flush_volumes_vector"
                | "wiping_volumes_extruders"
                | "flush_multiplier"
                | "flush_multiplier_fast"
        )
    }
    pub(crate) fn effective<'a>(&self, data: &'a Details, index: usize) -> Option<&'a str> {
        if index == 0
            && matches!(
                self.name,
                "retract_length_toolchange"
                    | "retract_restart_extra_toolchange"
                    | "long_retractions_when_cut"
                    | "retraction_distances_when_cut"
            )
        {
            Some(data.tool_value(self.name))
        } else {
            self.read(data, index)
        }
    }
    pub fn multiple(&self) -> bool {
        self.device()
            || self.nozzle_list()
            || self.sequence()
            || self.volumes()
            || self.name == "deretract_speed_extruder_change"
            || matches!(
                self.name,
                "different_settings_to_system"
                    | "upward_compatible_machine"
                    | "preset_names"
                    | "default_filament_profile"
            )
    }
    pub fn device(&self) -> bool {
        self.name.starts_with("filament_dev_")
    }

    pub fn read<'a>(&self, data: &'a Details, index: usize) -> Option<&'a str> {
        match data.fields.get(self.name) {
            Some(values) => values.get(index).map(String::as_str),
            None => (index == 0).then_some(self.default),
        }
    }

    // Drying settings may hold several device modes for one filament.
    // Other vector settings still refer to a single tool or variant.
    pub fn set(&'static self, data: &mut Details, value: &serde_json::Value) -> Result<(), String> {
        self.set_for_heads(data, value, 1)
    }
    pub(crate) fn set_for_heads(
        &'static self,
        data: &mut Details,
        value: &serde_json::Value,
        heads: usize,
    ) -> Result<(), String> {
        // Derived during apply, never trust an old project column. A
        // single-nozzle job defaults to zero. check_tool resolves manual selections.
        if self.name == "filament_map_2" {
            Arc::make_mut(&mut data.fields).insert(self.name, vec!["0".into()]);
            return Ok(());
        }
        let list;
        let value = if (self.volumes()
            || self.sequence()
            || (self.nozzle_list() && !matches!(self.kind, Text)))
            && let Some(csv) = value.as_str()
            && csv.contains(',')
        {
            list = serde_json::Value::Array(
                csv.split(',')
                    .map(|s| serde_json::Value::from(s.trim()))
                    .collect(),
            );
            &list
        } else {
            value
        };
        let values = value
            .as_array()
            .map_or_else(|| std::slice::from_ref(value), Vec::as_slice);
        if self.name == "start_end_points" {
            let points = crate::bed::coordinates(self.name, value)?;
            let joined = points
                .iter()
                .map(|p| format!("{}x{}", p.x, p.y))
                .collect::<Vec<_>>()
                .join(",");
            Arc::make_mut(&mut data.fields).insert(self.name, vec![joined]);
            return Ok(());
        }
        if self.name == "thumbnails" {
            let text = values
                .iter()
                .map(|v| {
                    v.as_str()
                        .ok_or("thumbnails: atteso testo o elenco di dimensioni.")
                })
                .collect::<Result<Vec<_>, _>>()?
                .join(",");
            let canonical =
                crate::job::gcode::preview::normalize(&text, data.get("thumbnails_format"))?;
            Arc::make_mut(&mut data.fields).insert(self.name, vec![canonical]);
            return Ok(());
        }
        if self.name == "best_object_pos" {
            let bad = || "best_object_pos: specifica due frazioni fra 0 e 1.".to_owned();
            let text = match values {
                [x, y] => format!(
                    "{},{}",
                    x.as_str().map_or_else(|| x.to_string(), str::to_owned),
                    y.as_str().map_or_else(|| y.to_string(), str::to_owned)
                ),
                [s] => s.as_str().ok_or_else(bad)?.to_owned(),
                _ => return Err(bad()),
            };
            let (x, y) = text.split_once([',', 'x']).ok_or_else(bad)?;
            let n = |s: &str| {
                s.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|x| (0.0..=1.0).contains(x))
                    .ok_or_else(bad)
            };
            Arc::make_mut(&mut data.fields).insert(self.name, vec![format!("{},{}", n(x)?, n(y)?)]);
            return Ok(());
        }
        if matches!(self.name, "wipe_tower_x" | "wipe_tower_y") && values.len() != 1 {
            return Err(format!(
                "{}: specifica una coordinata per un solo piatto.",
                self.name
            ));
        }
        if self.volumes() {
            let count = values.len();
            let valid = match self.name {
                "flush_volumes_matrix" => {
                    (1usize..=64).any(|n| count == n * n || count == n * n * heads)
                }
                "flush_volumes_vector" | "wiping_volumes_extruders" => {
                    count.is_multiple_of(2) && count <= 128
                }
                _ => count <= 64,
            };
            if count == 0 || !valid {
                return Err(format!("{}: dimensioni incoerenti.", self.name));
            }
        } else if self.multiple() {
            if values.is_empty() {
                return Ok(());
            }
            if values.len() > if self.sequence() { 4096 } else { 256 } {
                return Err(format!("{}: troppi valori.", self.name));
            }
        } else if values.len() != 1 {
            return Err(format!("{}: serve un solo estrusore.", self.name));
        }
        // Some printers store zero in the unused column. Keep that
        // exact value for placeholders only with both switches off.
        let disabled_cut = self.name == "retraction_distances_when_cut"
            && [
                "enable_long_retraction_when_cut",
                "long_retractions_when_cut",
            ]
            .iter()
            .all(|k| data.fields.contains_key(*k) && data.get(k) == "0");
        let items = values
            .iter()
            .map(|v| self.parse(v, disabled_cut))
            .collect::<Result<Vec<_>, _>>()?;
        Arc::make_mut(&mut data.fields).insert(self.name, items);
        Ok(())
    }

    fn parse(&self, value: &serde_json::Value, disabled_cut: bool) -> Result<String, String> {
        let raw = value.to_string();
        let s = value.as_str().unwrap_or(&raw);
        let invalid = || format!("Valore non valido per {}.", self.name);
        // These upstream vectors are nullable. With one nozzle, an
        // unassigned entry keeps the effective default.
        if matches!(
            self.name,
            "nozzle_type"
                | "nozzle_volume"
                | "extruder_max_nozzle_count"
                | "nozzle_flush_dataset"
                | "hotend_heating_rate"
                | "hotend_cooling_rate"
                | "filament_preheat_temperature_delta"
                | "filament_long_retractions_when_cut"
                | "filament_retraction_distances_when_cut"
                | "filament_retract_length_toolchange"
                | "filament_retract_restart_extra_toolchange"
                | "long_retractions_when_ec"
                | "retraction_distances_when_ec"
                | "filament_ramming_volumetric_speed"
                | "filament_ramming_volumetric_speed_nc"
                | "filament_pre_cooling_temperature"
                | "filament_pre_cooling_temperature_nc"
                | "filament_ramming_travel_time"
                | "filament_ramming_travel_time_nc"
                | "filament_flush_temp"
                | "filament_flush_temp_fast"
                | "filament_flush_volumetric_speed"
                | "filament_retract_length_nc"
                | "deretract_speed_extruder_change"
                | "filament_cooling_before_tower"
        ) && (value.is_null() || s == "nil")
        {
            return Ok(self.default.into());
        }
        match self.name {
            "timelapse_type" => {
                return match s {
                    "0" | "2" => Ok("0".into()),
                    "1" => Ok("1".into()),
                    _ => Err(invalid()),
                };
            }
            "filament_ramming_parameters" => {
                let text = value.as_str().ok_or_else(invalid)?;
                let text = text
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(text);
                if text.len() > 4096
                    || text.chars().any(char::is_control)
                    || ramming_parameters(text).is_none()
                {
                    return Err(invalid());
                }
                return Ok(text.to_owned());
            }
            "filament_multi_colour" => {
                let text = value.as_str().ok_or_else(invalid)?;
                if text == "\"\"" {
                    return Ok(String::new());
                }
                let colors = text
                    .split_ascii_whitespace()
                    .map(|entry| {
                        let hex = entry.strip_prefix('#').unwrap_or(entry);
                        if !matches!(hex.len(), 6 | 8)
                            || !hex.bytes().all(|b| b.is_ascii_hexdigit())
                        {
                            return Err(invalid());
                        }
                        Ok(format!("#{hex}"))
                    })
                    .take(65)
                    .collect::<Result<Vec<_>, String>>()?;
                if colors.len() > 64 {
                    return Err(invalid());
                }
                return Ok(colors.join(" "));
            }
            "filament_colour_type" => {
                return if matches!(s, "0" | "1") {
                    Ok(s.into())
                } else {
                    Err(invalid())
                };
            }
            "filament_map_mode" if s == "Auto" => return Ok("Auto For Flush".into()),
            _ => (),
        }
        let canonical = match self.kind {
            Flag => match s {
                "true" | "1" => "1".into(),
                "false" | "0" => "0".into(),
                _ => return Err(invalid()),
            },
            Integer(max) => s
                .parse::<i32>()
                .ok()
                .filter(|x| {
                    let min = match self.name {
                        "standby_temperature_delta" => -max,
                        "filament_tower_interface_print_temp" => -1,
                        "preheat_steps" | "master_extruder_id" => 1,
                        _ => 0,
                    };
                    (min..=max).contains(x)
                })
                .ok_or_else(invalid)?
                .to_string(),
            Percent => s
                .strip_suffix('%')
                .unwrap_or(s)
                .parse::<f64>()
                .ok()
                .filter(|&v| {
                    (100.0..=if self.name == "prime_tower_infill_gap" {
                        f32::MAX as f64
                    } else {
                        300.0
                    })
                        .contains(&v)
                })
                .ok_or_else(invalid)?
                .to_string(),
            Real => s
                .parse::<f64>()
                .ok()
                .filter(|&x| {
                    x.is_finite()
                        && x.abs() <= f32::MAX as f64
                        && match self.name {
                            "retraction_distances_when_cut" => {
                                disabled_cut && x == 0. || (10.0..=18.).contains(&x)
                            }
                            "retraction_distances_when_ec" => (0.0..=10.).contains(&x),
                            "filament_retract_length_nc" => (0.0..=18.).contains(&x),
                            "filament_flush_volumetric_speed" => (0.0..=200.).contains(&x),
                            // The CLI preserves this historical value outside the UI range.
                            "ironing_expansion" => true,
                            "prime_volume" => x >= 1.,
                            "retract_restart_extra_toolchange"
                            | "filament_retract_restart_extra_toolchange" => true,
                            "filament_ramming_volumetric_speed"
                            | "filament_ramming_volumetric_speed_nc" => x == -1. || x >= 0.,
                            "preheat_time" => (0.0..=120.).contains(&x),
                            "filament_preheat_temperature_delta"
                            | "filament_max_temperature_drop_when_ec"
                            | "extra_loading_move"
                            | "machine_prepare_compensation_time" => true,
                            "wipe_tower_max_purge_speed" => x >= 10.,
                            "prime_tower_width" => (2.0..=1000.).contains(&x),
                            "prime_tower_brim_width" => (-1.0..=1000.).contains(&x),
                            "wipe_tower_rib_width" => (0.0..=300.).contains(&x),
                            "wipe_tower_extra_rib_length" => x <= 300.,
                            "wipe_tower_cone_angle" => (0.0..=90.).contains(&x),
                            "wipe_tower_rotation_angle" => true,
                            "wipe_tower_x" | "wipe_tower_y" => x.abs() <= 1000.,
                            _ => x >= 0.,
                        }
                })
                .ok_or_else(invalid)?
                .to_string(),
            Choice(options) => {
                if !options.contains(&s) {
                    return Err(invalid());
                }
                s.into()
            }
            Text | Notes | Colour => {
                let text = value.as_str().ok_or_else(invalid)?;
                let notes = matches!(self.kind, Notes);
                let limit = if notes {
                    16384
                } else if self.multiple()
                    || matches!(
                        self.name,
                        "preset_name"
                            | "bed_custom_model"
                            | "bed_custom_texture"
                            | "filament_mixed_gradient_curve"
                            | "filament_mixed_sublayer_ratios"
                    )
                {
                    4096
                } else {
                    512
                };
                if text.len() > limit
                    || text
                        .chars()
                        .any(|c| c.is_control() && !(notes && matches!(c, '\t' | '\r' | '\n')))
                {
                    return Err(invalid());
                }
                if matches!(self.kind, Colour) {
                    // Older machine presets also contain bare RGB and
                    // the escaped representation of an empty vector item.
                    if text.is_empty() || text == "\"\"" {
                        return Ok(String::new());
                    }
                    // Creality Sermoon D3 Pro repeats the same tool colour
                    // in a comma-separated scalar. Never discard a distinct RGB.
                    let text = if self.name == "extruder_colour"
                        && let Some((a, b)) = text.split_once(',')
                        && a.eq_ignore_ascii_case(b)
                    {
                        a
                    } else {
                        text
                    };
                    let hex = text.strip_prefix('#').unwrap_or(text);
                    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(invalid());
                    }
                    return Ok(format!("#{hex}"));
                }
                text.into()
            }
        };
        Ok(canonical)
    }
}

// Orca stores two percentage multipliers, flow samples at 0.25 s
// intervals, then optional editor control points after the pipe.
pub(crate) fn ramming_parameters(text: &str) -> Option<Vec<f64>> {
    let (main, curve) = text.split_once('|').unwrap_or((text, ""));
    let numbers = |s: &str| {
        s.split_ascii_whitespace()
            .map(|n| {
                n.parse::<f64>()
                    .ok()
                    .filter(|&v| (0.0..=f32::MAX as f64).contains(&v))
            })
            .collect::<Option<Vec<_>>>()
    };
    let parts = numbers(main)?;
    (parts.len() >= 2 && parts[0] > 0. && parts[1] > 0. && numbers(curve)?.len() % 2 == 0)
        .then_some(parts)
}

impl Details {
    // PrintApply promotes the flag if any region uses scarf seams.
    pub(crate) fn mark_scarf(&mut self) {
        Arc::make_mut(&mut self.fields).insert("has_scarf_joint_seam", vec!["1".into()]);
    }

    // normalize_fdm_2, for one ordinary (non-mixed) filament. Keep the
    // requested flag on the editable profile and only normalize the job.
    pub(crate) fn normalize_tower(&mut self) {
        if self.get("enable_prime_tower") == "1"
            && self.get("timelapse_type") == "0"
            && self.get("enable_wrapping_detection") == "0"
        {
            Arc::make_mut(&mut self.fields).insert("enable_prime_tower", vec!["0".into()]);
        }
    }

    /// The first target belongs to the initial filament. Highest-temperature
    /// selection is independent for the first and subsequent layers.
    pub fn bed_targets(
        &self,
        first: crate::temperature::Targets,
        others: &[crate::temperature::Targets],
    ) -> crate::temperature::Targets {
        if self.get("bed_temperature_formula") == "by_first_filament" {
            return first;
        }
        others
            .iter()
            .fold(first, |a, b| crate::temperature::Targets {
                first: a.first.max(b.first),
                other: a.other.max(b.other),
            })
    }
    /// Local display resources only. Parsing a preset never opens these files.
    pub fn bed_assets(&self) -> [&str; 2] {
        [self.get("bed_custom_texture"), self.get("bed_custom_model")]
    }

    pub fn palette(&self) -> Vec<&str> {
        let mut colors: Vec<_> = self
            .get("filament_multi_colour")
            .split_ascii_whitespace()
            .collect();
        if colors.is_empty()
            && let Some(primary) = self.colour()
        {
            colors.push(primary);
        }
        colors
    }
    pub fn gradient(&self) -> bool {
        self.get("filament_colour_type") == "0"
            && self
                .get("filament_multi_colour")
                .split_ascii_whitespace()
                .nth(1)
                .is_some()
    }
    pub fn bambu(&self) -> bool {
        let model = self.get("printer_model");
        (if model.is_empty() {
            self.get("printer_settings_id")
        } else {
            model
        })
        .starts_with("Bambu Lab")
    }
    fn printable_on_tool(&self) -> bool {
        let index = self.tool.map_or(0, |t| t.index);
        !self.fields.contains_key("filament_printable")
            || self.get("filament_printable").parse::<u32>().unwrap() & (1 << index) != 0
    }
    pub fn manual_filament_conflict(&self) -> bool {
        self.get("filament_map_mode") == "Manual" && !self.printable_on_tool()
    }
    pub(super) fn check_tool(&mut self, warnings: &mut Vec<String>) -> Result<(), String> {
        let index = self.tool.map_or(0, |t| t.index);
        let id = index + 1;
        if let Some(tool) = self.tool {
            let fields = Arc::make_mut(&mut self.fields);
            fields.insert("filament_map", vec![id.to_string()]);
            fields.insert("physical_extruder_map", vec![tool.physical.to_string()]);
            fields.insert("filament_map_2", vec![tool.process_row.to_string()]);
        }
        if self.get("filament_map") != id.to_string() || self.get("filament_self_index") != "1" {
            return Err("La simulazione richiede il filamento 1 sull’estrusore 1.".into());
        }
        if matches!(self.get("filament_volume_map"), "2" | "4") {
            return Err("filament_volume_map richiede un tipo di ugello fisico.".into());
        }
        let mode = self.get("filament_map_mode");
        if mode == "Nozzle Manual" && self.get("filament_nozzle_map") != "0" {
            return Err("filament_nozzle_map: è disponibile solo l’ugello 0.".into());
        }
        let name = self.get("filament_type");
        let allowed = self.printable_on_tool();
        let level = self
            .get("filament_extruder_compatibility")
            .parse::<u32>()
            .unwrap()
            >> (3 * index)
            & 7;
        if !allowed && self.bambu() {
            return Err(format!(
                "filament_printable: {name} non è assegnabile all’estrusore {id}."
            ));
        }
        if !allowed || level == 1 {
            warnings.push(format!(
                "Il profilo dichiara {name} non compatibile con l’estrusore {id}."
            ));
            self.incompatible = true;
        } else if matches!(level, 2 | 3) {
            let label = if level == 2 {
                "Avviso critico"
            } else {
                "Avviso"
            };
            warnings.push(format!(
                "{label} di compatibilità per {name} sull’estrusore {id}."
            ));
        }
        // Outside nozzle-manual mode this field is the grouping result.
        if self.fields.contains_key("filament_nozzle_map") {
            Arc::make_mut(&mut self.fields).insert("filament_nozzle_map", vec!["0".into()]);
        }
        Ok(())
    }
    pub fn preset_warnings(&self) -> &[String] {
        &self.warnings
    }
    pub(super) fn set_preset_warnings(&mut self, warnings: Vec<String>) {
        self.warnings = warnings.into();
    }
    pub fn supports(key: &str) -> bool {
        field(key).is_some()
    }
    pub fn entries(&self) -> impl ExactSizeIterator<Item = (&'static str, &[String])> {
        self.fields
            .iter()
            .map(|(&key, value)| (key, value.as_slice()))
    }
    pub(crate) fn get(&self, name: &str) -> &str {
        field(name).unwrap().read(self, 0).unwrap()
    }
    /// Resolve material overrides without rewriting the machine settings in
    /// the exported profile. Level 2 permits the filament's cut settings.
    pub(crate) fn tool_value(&self, key: &str) -> &str {
        let optional = match key {
            "retract_length_toolchange" => "filament_retract_length_toolchange",
            "retract_restart_extra_toolchange" => "filament_retract_restart_extra_toolchange",
            "long_retractions_when_cut" if self.get("enable_long_retraction_when_cut") == "2" => {
                "filament_long_retractions_when_cut"
            }
            "retraction_distances_when_cut"
                if self.get("enable_long_retraction_when_cut") == "2" =>
            {
                "filament_retraction_distances_when_cut"
            }
            _ => return self.get(key),
        };
        match self.get(optional) {
            "nil" => self.get(key),
            v => v,
        }
    }
    pub(crate) fn flush_temperature(&self) -> i32 {
        let k = if self.get("prime_volume_mode") == "Fast" {
            "filament_flush_temp_fast"
        } else {
            "filament_flush_temp"
        };
        match self.get(k) {
            "0" => self.get("nozzle_temperature_range_high"),
            v => v,
        }
        .parse()
        .unwrap()
    }
    pub(crate) fn flush_speed(&self, max: f64) -> f64 {
        match self.get("filament_flush_volumetric_speed") {
            "0" => max,
            v => v.parse().unwrap(),
        }
    }
    pub(crate) fn template_max_flow(&self, max: f64) -> f64 {
        if self.has_max_flow || max > 0. {
            max
        } else {
            2.
        }
    }
    pub fn colour(&self) -> Option<&str> {
        ["filament_colour", "extruder_colour"]
            .into_iter()
            .find_map(|k| {
                self.fields
                    .get(k)
                    .and_then(|v| v.first())
                    .filter(|s| !s.is_empty())
                    .map(String::as_str)
            })
    }
    pub fn hardness(&self) -> i32 {
        match self.get("nozzle_hrc").parse().unwrap() {
            0 => match self.get("nozzle_type") {
                "hardened_steel" => 55,
                "stainless_steel" => 20,
                "tungsten_carbide" => 85,
                "brass" => 2,
                _ => 0,
            },
            h => h,
        }
    }

    pub(crate) fn warn(&self, t: Temperature, out: &mut Vec<String>) {
        out.extend(self.warnings.iter().cloned());
        if self.fields.is_empty() {
            return;
        }
        if self.get("support_multi_bed_types") == "1" && t.bed().other == 0 {
            out.push(format!(
                "Piatto {} non compatibile con il filamento alla temperatura impostata di 0 °C.",
                t.plate.name()
            ));
        }
        if self.get("cooling_filter_enabled") == "1" && self.get("support_cooling_filter") != "1" {
            out.push(
                "Filtro di raffreddamento attivo senza supporto dichiarato dalla stampante.".into(),
            );
        }
        let h = self.hardness();
        let needed = self.get("required_nozzle_HRC").parse::<i32>().unwrap();
        if h > 0 && h < needed {
            out.push(format!(
                "Durezza ugello {h} HRC inferiore ai {needed} HRC richiesti dal filamento."
            ));
        }
        let low = "nozzle_temperature_range_low";
        let high = "nozzle_temperature_range_high";
        if !self.fields.contains_key(low) && !self.fields.contains_key(high) {
            return;
        }
        let a = self.get(low).parse::<u16>().unwrap();
        let b = self.get(high).parse::<u16>().unwrap();
        if a > b {
            out.push(format!(
                "Il minimo ugello di {a} °C supera il massimo di {b} °C."
            ));
            return;
        }
        let name = self.get("filament_type");
        let (min, max) = recommended(name);
        if a < min || b > max {
            out.push(format!("Intervallo ugello {a}–{b} °C oltre i valori consigliati per {name} ({min}–{max} °C)."));
        }
        if t.enabled {
            for (layer, target) in [
                ("primo strato", t.nozzle.first),
                ("strati successivi", t.nozzle.other),
            ] {
                if target > 0 && !(a..=b).contains(&target) {
                    out.push(format!(
                        "Ugello, {layer} a {target} °C fuori dall’intervallo {a}–{b} °C."
                    ));
                }
            }
        }
    }

    // Only include the reviewed subset. Keep legacy simulations without
    // profile details byte-identical. Use Orca's material colour alias.
    pub(crate) fn write_block(&self, out: &mut String) {
        if self.fields.is_empty() || self.get(SKIP) == "1" {
            return;
        }

        let mut keys: std::collections::BTreeSet<_> = self.fields.keys().copied().collect();
        keys.retain(|&key| {
            !matches!(
                key,
                "filament_extruder_compatibility"
                    | "prime_volume_mode"
                    | "support_fast_purge_mode"
                    | "flush_multiplier_fast"
                    | "filament_flush_temp_fast"
                    | "deretract_speed_extruder_change"
                    | "filament_colour_type"
                    | "preset_name"
                    | "preset_names"
            ) && (key != "bed_temperature_formula" || self.bambu())
        });
        if keys.is_empty() {
            return;
        }
        out.push_str("; CONFIG_BLOCK_START\n");
        if keys.contains("filament_colour") {
            keys.insert("extruder_colour");
        }
        for key in keys {
            let item = field(key).unwrap();
            write!(out, "; {key} = ").unwrap();
            let count = if item.multiple() {
                self.fields[key].len()
            } else {
                1
            };
            for index in 0..count {
                if index > 0 {
                    out.push(if matches!(item.kind, Text) { ';' } else { ',' })
                }
                let text = if key == "extruder_colour" {
                    self.get("filament_colour")
                } else {
                    item.read(self, index).unwrap()
                };
                let quote = item.vector
                    && matches!(item.kind, Text | Notes | Colour)
                    && (text.is_empty() || text.contains([' ', '\t', ';', '\\', '"', '\n', '\r']));
                if quote {
                    out.push('"');
                }
                for c in text.chars() {
                    match c {
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\\' | '"' => {
                            out.push('\\');
                            out.push(c);
                        }
                        _ => out.push(c),
                    }
                }
                if matches!(item.kind, Percent) {
                    out.push('%');
                }
                if quote {
                    out.push('"');
                }
            }
            out.push('\n');
        }
        out.push_str("; CONFIG_BLOCK_END\n\n");
    }
}
