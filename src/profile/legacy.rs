//! Profile aliases from PrintConfigDef::handle_legacy, applied before inheritance.
use serde_json::{Map, Value};

// PrintConfig::handle_legacy maps the former default model selector 1
// to inheritance. Support selectors have always used zero for that.
const ALIASES: &[(&str, &str)] = &[
    ("is_ixex", "is_imex"),
    ("ixex_gantry_count", "imex_gantry_count"),
    ("ixex_tools_per_gantry", "imex_tools_per_gantry"),
    ("ixex_mode_names", "imex_mode_names"),
    ("ixex_mode_active_tools", "imex_mode_active_tools"),
    ("ixex_mode_gcodes", "imex_mode_gcodes"),
    ("ixex_head_filament_map", "imex_head_filament_map"),
    ("ixex_tool_layout", "imex_tool_layout"),
    ("ixex_parallel_mode", "imex_parallel_mode"),
    ("ixex_firmware_managed_zones", "imex_firmware_managed_zones"),
    ("ixex_viz_theme", "imex_viz_theme"),
    ("ixex_carriage_margin", "imex_carriage_margin"),
    ("ixex_carriage_width_x", "imex_nozzle_clearance_x"),
    ("ixex_carriage_width_y", "imex_nozzle_clearance_y"),
    ("ixex_nozzle_clearance_x", "imex_nozzle_clearance_x"),
    ("ixex_nozzle_clearance_y", "imex_nozzle_clearance_y"),
    ("outer_wall_filament", "outer_wall_filament_id"),
    ("wall_filament_id", "outer_wall_filament_id"),
    ("wall_filament", "outer_wall_filament_id"),
    ("perimeter_extruder", "outer_wall_filament_id"),
    ("inner_wall_filament", "inner_wall_filament_id"),
    ("sparse_infill_filament", "sparse_infill_filament_id"),
    ("infill_extruder", "sparse_infill_filament_id"),
    ("solid_infill_filament", "internal_solid_filament_id"),
    ("solid_infill_extruder", "internal_solid_filament_id"),
    ("top_solid_infill_filament", "top_surface_filament_id"),
    ("bottom_solid_infill_filament", "bottom_surface_filament_id"),
    ("support_material_extruder", "support_filament"),
    (
        "support_material_interface_extruder",
        "support_interface_filament",
    ),
    ("inherits_cummulative", "inherits_group"),
    (
        "compatible_printers_condition_cummulative",
        "compatible_machine_expression_group",
    ),
    (
        "compatible_prints_condition_cummulative",
        "compatible_process_expression_group",
    ),
    ("ironing_direction", "ironing_angle"),
    ("counterbole_hole_bridging", "counterbore_hole_bridging"),
    ("tpms_adaptive", "adaptive_infill_mode"),
    ("tpms_interior_density", "adaptive_infill_interior_density"),
    ("tpms_adaptive_gradient", "adaptive_infill_gradient"),
    ("wipe_tower_extruder", "wipe_tower_filament"),
    ("prime_tower_fillet_wall", "wipe_tower_fillet_wall"),
    ("wipe_tower_width", "prime_tower_width"),
    ("wipe_tower_brim_width", "prime_tower_brim_width"),
    ("enable_wipe_tower", "enable_prime_tower"),
    ("prime_tower_rib_width", "wipe_tower_rib_width"),
    (
        "prime_tower_extra_rib_length",
        "wipe_tower_extra_rib_length",
    ),
    ("prime_tower_rib_wall", "wipe_tower_wall_type"),
    ("bridge_fan_speed", "overhang_fan_speed"),
    ("cooling", "slow_down_for_layer_cooling"),
    ("support_material_angle", "support_angle"),
    ("support_material_enforce_layers", "enforce_support_layers"),
    ("timelapse_no_toolhead", "timelapse_type"),
    ("wall_infill_order", "wall_sequence"),
    (
        "rotate_solid_infill_direction",
        "solid_infill_rotate_template",
    ),
    ("sparse_infill_anchor", "infill_anchor"),
    ("sparse_infill_anchor_max", "infill_anchor_max"),
    ("chamber_temperatures", "chamber_temperature"),
    ("thumbnail_size", "thumbnails"),
    ("top_one_wall_type", "only_one_wall_top"),
    ("initial_layer_flow_ratio", "bottom_solid_infill_flow_ratio"),
];

pub(crate) fn current(key: &str) -> &str {
    ALIASES
        .iter()
        .find(|(old, _)| *old == key)
        .map_or(key, |(_, target)| *target)
}

fn migrate_mask(mask: &mut Value) {
    let columns = match mask {
        Value::Array(values) => values.as_mut_slice(),
        v => std::slice::from_mut(v),
    };
    for column in columns {
        if let Value::String(text) = column
            && text.split(';').map(str::trim).any(|s| current(s) != s)
        {
            *text = text
                .split(';')
                .map(str::trim)
                .map(current)
                .collect::<Vec<_>>()
                .join(";");
        }
    }
}

pub(super) fn entry(key: &str, mut value: Value) -> Option<(&str, Value)> {
    let target = current(key);
    if key == "different_settings_to_system" {
        migrate_mask(&mut value);
    }
    if key == target {
        return Some((target, value));
    }
    let slot = match &mut value {
        Value::Array(items) if items.len() == 1 => &mut items[0],
        v => v,
    };
    match key {
        "prime_tower_rib_wall" => {
            if *slot == "1" || *slot == 1 || *slot == true {
                *slot = "rib".into();
            } else {
                return None;
            }
        }
        "wall_infill_order" => {
            *slot = match slot.as_str() {
                Some("inner wall/outer wall/infill" | "infill/inner wall/outer wall") => {
                    "inner wall/outer wall"
                }
                Some("outer wall/inner wall/infill" | "infill/outer wall/inner wall") => {
                    "outer wall/inner wall"
                }
                Some("inner-outer-inner wall/infill") => "inner-outer-inner wall",
                _ => return Some((target, value)),
            }
            .into();
        }
        "rotate_solid_infill_direction" => {
            if *slot == "1" || *slot == 1 || *slot == true {
                *slot = "0,90".into();
            } else if *slot == "0" || *slot == 0 || *slot == false {
                *slot = "0".into();
            }
        }
        "top_one_wall_type" if *slot == "none" => return None,
        "top_one_wall_type" if slot.is_string() => *slot = "1".into(),
        // Legacy Prusa profiles use e.g. "2,5". Orca reads the numeric
        // prefix under the C locale. Leave malformed values to validation.
        "sparse_infill_anchor" | "sparse_infill_anchor_max" => {
            if let Some((whole, fraction)) = slot.as_str().and_then(|v| v.split_once(','))
                && whole.parse::<u32>().is_ok()
                && fraction.parse::<u32>().is_ok()
            {
                *slot = whole.into();
            }
        }
        _ if target.ends_with("_filament_id") => {
            if *slot == "1" {
                *slot = "0".into();
            } else if *slot == 1 {
                *slot = 0.into();
            }
        }
        _ => {}
    }
    Some((target, value))
}

// A modifier stores scalar text only. Keep both spellings until all
// metadata have been read so a current key wins in either XML order.
pub(crate) fn migrate_modifier(options: &mut std::collections::BTreeMap<String, String>) {
    for &(old, _) in ALIASES {
        if let Some(value) = options.remove(old)
            && let Some((new, Value::String(value))) = entry(old, Value::String(value))
        {
            options.entry(new.to_owned()).or_insert(value);
        }
    }
}

pub(super) fn migrate(map: &mut Map<String, Value>) {
    if let Some(mask) = map.get_mut("different_settings_to_system") {
        migrate_mask(mask);
    }
    for &(old, _) in ALIASES {
        if let Some(v) = map.remove(old)
            && let Some((new, v)) = entry(old, v)
        {
            // An explicit modern value wins over an older spelling.
            map.entry(new).or_insert(v);
        }
    }
}
