//! Orca uses 1-based material slots. Zero inherits the object's filament
//! for model features and the current filament for supports.
use super::{Details, details::field};
use serde_json::{Map, Value};

const MODEL: [&str; 6] = [
    "outer_wall_filament_id",
    "inner_wall_filament_id",
    "sparse_infill_filament_id",
    "internal_solid_filament_id",
    "top_surface_filament_id",
    "bottom_surface_filament_id",
];
pub(super) const SUPPORT: [&str; 2] = ["support_filament", "support_interface_filament"];

pub(super) fn supports(key: &str) -> bool {
    MODEL.contains(&key)
        || SUPPORT.contains(&key)
        || matches!(key, "extruder" | "support_interface_not_for_body")
}

impl Details {
    pub(super) fn assign_materials(
        &mut self,
        values: &Map<String, Value>,
        warnings: &mut Vec<String>,
    ) -> Result<(), String> {
        if let Some(default) = values.get("extruder") {
            let value = match default {
                Value::Array(items) if items.len() == 1 => &items[0],
                v => v,
            };
            let id = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned)
                .parse::<i32>()
                .ok()
                .filter(|n| *n >= 0)
                .ok_or("extruder: specifica un indice intero non negativo.")?;
            if id > 0 {
                for key in MODEL {
                    if self.get(key) == "0" {
                        field(key).unwrap().set(self, value)?;
                    }
                }
            }
        }
        // Keep configured identifiers available to the placeholder parser.
        // PrintObject clamps unavailable slots only on the resolved region.
        for (key, requested, effective) in self.filament_assignments() {
            if requested > effective {
                warnings.push(format!("{key}: filamento {requested} non disponibile. La simulazione usa il filamento {effective}."));
            }
        }
        Ok(())
    }

    /// Configured selectors and the actual material available in the
    /// single-tool simulator. A zero support selector follows the active tool.
    pub fn filament_assignments(&self) -> impl Iterator<Item = (&'static str, u32, u32)> + '_ {
        MODEL.into_iter().chain(SUPPORT).filter_map(|key| {
            let configured = self.fields.get(key)?.first()?.parse::<u32>().ok()?;
            Some((key, configured, 1))
        })
    }
}

// Used by both the draft correction and the process/material search.
pub(super) fn missing_support_slot(value: &Value) -> bool {
    let value = match value {
        Value::Array(values) if values.len() == 1 => &values[0],
        v => v,
    };
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse().ok())
        .is_some_and(|id| (2..=i32::MAX as u64).contains(&id))
}
