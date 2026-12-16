//! Settings extracted from the effective Studio config. Never evaluate external
//! startup scripts, printer macros or user-provided machine commands.
use super::super::toolpath::Limits;
use std::collections::BTreeMap;

pub(super) const CONFIG: &str = include_str!("../../../profiles/a1/config.txt");
pub(super) const START: &str = include_str!("../../../profiles/a1/start.txt");
pub(super) const END: &str = include_str!("../../../profiles/a1/end.txt");

pub(super) struct Profile {
    pub limits: Limits,
    pub ratio: f64,
    pub retract: f64,
    pub minimum_travel: f64,
    pub pull: f64,
    pub push: f64,
    pub hop: f64,
    pub density: f64,
    fan_min: f64,
    fan_max: f64,
    fan_time: f64,
    pub fan_delay: usize,
    pub first_accel: f64,
    pub accel: f64,
    pub cooling: f64,
    pub min_speed: f64,
    pub first_speed: f64,
    pub speed: f64,
    pub travel: f64,
    pub bed: u32,
    pub hot: u32,
}
impl Profile {
    pub fn fan_speed(&self, layer: usize, seconds: f64) -> String {
        if layer < self.fan_delay {
            return "0".into();
        }
        let t = ((seconds - self.cooling) / (self.fan_time - self.cooling)).clamp(0., 1.);
        let percent = (self.fan_max - (self.fan_max - self.fan_min) * t).floor();
        super::decimal(percent * 2.55)
    }
    pub fn load() -> Result<Self, String> {
        let params: BTreeMap<_, _> = CONFIG
            .lines()
            .filter_map(|s| s.strip_prefix("; ")?.split_once(" = "))
            .collect();
        for (k, v) in [
            ("printer_settings_id", "Bambu Lab A1 0.4 nozzle"),
            ("print_settings_id", "0.20mm Standard @BBL A1"),
            ("filament_settings_id", "\"Bambu PLA Basic @BBL A1\""),
            ("curr_bed_type", "Textured PEI Plate"),
            ("filament_diameter", "1.75"),
            ("nozzle_diameter", "0.4"),
            ("line_width", "0.4"),
            ("layer_height", "0.2"),
            ("initial_layer_print_height", "0.2"),
            ("use_firmware_retraction", "0"),
            ("retract_restart_extra", "0"),
            ("retract_when_changing_layer", "1"),
            ("nozzle_temperature_initial_layer", "220"),
            ("textured_plate_temp_initial_layer", "65"),
            ("print_flow_ratio", "1"),
            ("initial_layer_flow_ratio", "1"),
            ("head_wrap_detect_zone", "226x224,256x224,256x256,226x256"),
            ("z_hop", "0.4"),
            ("slow_down_layer_time", "6"),
            ("fan_cooling_layer_time", "80"),
        ] {
            if params.get(k) != Some(&v) {
                return Err(format!("Profilo A1 incompatibile · {k}"));
            }
        }
        let value = |k: &str, cap: f64| -> Result<f64, String> {
            params
                .get(k)
                .and_then(|v| v.split(',').next()?.parse().ok())
                .filter(|v| (0.01..=cap).contains(v))
                .ok_or_else(|| format!("Parametro A1 non valido · {k}"))
        };
        let axes = |prefix: &str, max: f64| -> Result<[f64; 4], String> {
            let mut out = [0.; 4];
            for (slot, axis) in out.iter_mut().zip(["x", "y", "z", "e"]) {
                *slot = value(&format!("machine_max_{prefix}_{axis}"), max)?;
            }
            Ok(out)
        };
        Ok(Self {
            limits: Limits {
                speed: axes("speed", 500.)?,
                accel: axes("acceleration", 12000.)?,
                volumetric: value("filament_max_volumetric_speed", 21.)?,
                filament_area: std::f64::consts::PI * 0.875_f64.powi(2),
            },
            ratio: value("filament_flow_ratio", 1.2)?,
            density: value("filament_density", 2.)?,
            minimum_travel: value("retraction_minimum_travel", 10.)?,
            retract: value("retraction_length", 2.)?,
            pull: value("retraction_speed", 100.)?,
            push: value("deretraction_speed", 100.)?,
            hop: value("z_hop", 2.)?,
            fan_min: value("fan_min_speed", 100.)?,
            fan_max: value("fan_max_speed", 100.)?,
            fan_time: value("fan_cooling_layer_time", 120.)?,
            fan_delay: value("close_fan_the_first_x_layers", 10.)? as usize,
            first_accel: value("initial_layer_acceleration", 6000.)?,
            accel: value("top_surface_acceleration", 6000.)?,
            cooling: value("slow_down_layer_time", 120.)?,
            min_speed: value("slow_down_min_speed", 100.)?,
            first_speed: value("initial_layer_speed", 500.)?,
            speed: value("outer_wall_speed", 500.)?,
            travel: value("travel_speed", 1000.)?,
            bed: value("textured_plate_temp", 80.)? as u32,
            hot: value("nozzle_temperature", 240.)? as u32,
        })
    }
}

// Only controlled values are allowed in Studio's configuration block.
// The complete Rust process is kept separately for the CAD replay.
pub(super) fn overrides(plate: &crate::process::Plate) -> [(&'static str, String); 6] {
    use crate::process::Fill;
    let pattern = match plate.fill {
        Fill::Grid => "grid",
        Fill::Triangles => "triangles",
        Fill::Concentric => "concentric",
        _ => "zig-zag",
    };
    [
        ("wall_loops", plate.walls.to_string()),
        ("sparse_infill_density", format!("{}%", plate.density)),
        ("sparse_infill_pattern", pattern.into()),
        ("top_shell_layers", plate.skins.to_string()),
        ("bottom_shell_layers", plate.skins.to_string()),
        ("top_shell_thickness", "0".into()),
    ]
}
pub(super) fn config(plate: Option<&crate::process::Plate>) -> String {
    let Some(plate) = plate else {
        return CONFIG.into();
    };
    let values = overrides(plate);
    let mut result = String::new();
    for line in CONFIG.lines() {
        if let Some((key, _)) = line.strip_prefix("; ").and_then(|s| s.split_once(" = "))
            && let Some((_, value)) = values.iter().find(|(k, _)| *k == key)
        {
            result.push_str(&format!("; {key} = {value}"));
        } else {
            result.push_str(line);
        }
        result.push('\n');
    }
    result
}
