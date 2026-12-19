//! Independent-head configuration and offline projection onto one primary tool.
//! Keep physical tools zero-based and filament slots one-based at the profile boundary.
mod layout;
use super::{Motion, Profile};
use crate::{bed::Bed, slice::Volume};
use geo::Rect;
pub use layout::{Kind, Layout, Zone};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn supports(k: &str) -> bool {
    matches!(
        k,
        "is_imex"
            | "imex_gantry_count"
            | "imex_tools_per_gantry"
            | "imex_tool_layout"
            | "imex_mode_names"
            | "imex_mode_active_tools"
            | "imex_mode_gcodes"
            | "imex_head_filament_map"
            | "imex_parallel_mode"
            | "imex_viz_theme"
            | "imex_carriage_margin"
            | "imex_firmware_managed_zones"
            | "imex_nozzle_clearance_x"
            | "imex_nozzle_clearance_y"
            | "support_parallel_printheads"
            | "parallel_printheads_count"
            | "parallel_printheads_bed_exclude_areas"
    )
}

#[derive(Debug, Clone)]
pub struct Mode {
    pub name: String,
    pub roster: String,
    script: String,
    pub incomplete: bool,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub enabled: bool,
    pub parallel: bool,
    pub count: usize,
    pub grid: [usize; 2],
    pub modes: Vec<Mode>,
    pub mode: String,
    pub index: usize,
    pub primary: usize,
    pub layout: Layout,
    pub warnings: Vec<String>,
    pub theme: String,
    pub offset: [f64; 2],
    pub slots: BTreeMap<usize, usize>,
    pub exclusion: Option<String>,
    pub setup: String,
}

fn number(text: &str) -> Option<usize> {
    // Like std::stoi in IMEXHelpers.cpp, accept a numeric prefix.
    let text = text.strip_prefix('+').unwrap_or(text);
    let len = text.bytes().take_while(u8::is_ascii_digit).count();
    text[..len].parse().ok()
}

fn pairs(text: &str) -> impl Iterator<Item = (usize, Option<String>)> + '_ {
    text.split(',').filter_map(|s| {
        let s: String = s.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        let (head, value) = s
            .split_once(':')
            .map_or((s.as_str(), None), |(h, v)| (h, Some(v.to_owned())));
        Some((number(head)?, value))
    })
}

// Only the literal single-line command used by the Xplorer family is
// supported in generated simulation files. Never interpolate arbitrary macros.
fn setup_command(script: &str) -> Option<String> {
    let s = script.trim();
    if s.is_empty() {
        return Some(String::new());
    }
    let name = s.strip_prefix("SET_PRINT_MODE MODE=")?;
    if name.is_empty()
        || name.len() > 64
        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return None;
    }
    Some(format!("{s}\n"))
}

impl Profile {
    /// Inspect printer metadata even if a different, unrelated machine
    /// setting cannot be used in a single-tool geometry job.
    pub fn head_plan(&self, mut volume: Volume) -> Result<Plan, String> {
        let mut bed = Bed::default();
        if let Some(area) = self.0.get("printable_area") {
            let belt = self.0.get("belt_printer").is_some_and(crate::belt::enabled);
            bed.set("printable_area", area, &mut volume, belt)?;
        }
        self.parse_heads(bed.bounds(volume))
    }

    fn parse_heads(&self, bed: Rect) -> Result<Plan, String> {
        let scalar = |k: &str, default: &str| -> Result<String, String> {
            let Some(v) = self.0.get(k) else {
                return Ok(default.into());
            };
            let v = match v {
                Value::Array(a) if a.len() == 1 => &a[0],
                v => v,
            };
            match v {
                Value::String(s) if s.len() <= 4096 && !s.chars().any(char::is_control) => {
                    Ok(s.clone())
                }
                Value::Number(_) | Value::Bool(_) => Ok(v.to_string()),
                _ => Err(format!("Valore non valido per {k}.")),
            }
        };
        let flag = |k: &str| match scalar(k, "0")?.as_str() {
            "1" | "true" => Ok(true),
            "0" | "false" => Ok(false),
            _ => Err(format!("Valore non valido per {k}.")),
        };
        let integer = |k: &str, default: &str, max: usize| {
            scalar(k, default)?
                .parse::<usize>()
                .ok()
                .filter(|v| (1..=max).contains(v))
                .ok_or_else(|| format!("{k} richiede un valore da 1 a {max}."))
        };
        let mm = |k: &str, default: &str, max: f64| {
            scalar(k, default)?
                .parse::<f64>()
                .ok()
                .filter(|v| (0.0..=max).contains(v))
                .ok_or_else(|| format!("Distanza non valida per {k}."))
        };
        let list = |k: &str| -> Result<Vec<String>, String> {
            let Some(v) = self.0.get(k) else {
                return Ok(vec![]);
            };
            let rows = v
                .as_array()
                .map_or_else(|| std::slice::from_ref(v), Vec::as_slice);
            if rows.len() > 64 {
                return Err(format!("Troppi valori per {k}."));
            }
            rows.iter()
                .map(|v| {
                    v.as_str()
                        .filter(|s| {
                            s.len() <= 16384
                                && (k == "imex_mode_gcodes" || !s.chars().any(char::is_control))
                        })
                        .map(str::to_owned)
                        .ok_or_else(|| format!("Testo non valido per {k}."))
                })
                .collect()
        };
        let enabled = flag("is_imex")?;
        let parallel = flag("support_parallel_printheads")?;
        let count = integer("parallel_printheads_count", "1", 4)?;
        let areas = list("parallel_printheads_bed_exclude_areas")?;
        let exclusion = (parallel && self.0.contains_key("parallel_printheads_bed_exclude_areas"))
            .then(|| areas.get(count - 1).cloned().unwrap_or_default());
        let grid = [
            integer("imex_tools_per_gantry", "2", 4)?,
            integer("imex_gantry_count", "1", 2)?,
        ];
        let corner = scalar("imex_tool_layout", "front-left")?;
        if !matches!(
            corner.as_str(),
            "front-left" | "front-right" | "rear-left" | "rear-right"
        ) {
            return Err("imex_tool_layout non valido.".into());
        }
        let theme = scalar("imex_viz_theme", "standard")?;
        if !matches!(
            theme.as_str(),
            "standard" | "deuteranopia" | "tritanopia" | "high_contrast"
        ) {
            return Err("imex_viz_theme non valido.".into());
        }
        let clearance = [
            mm("imex_nozzle_clearance_x", "30", 1000.)?,
            mm("imex_nozzle_clearance_y", "30", 1000.)?,
        ];
        let margin = mm("imex_carriage_margin", "0", 200.)?;
        let managed = flag("imex_firmware_managed_zones")?;
        let tools = list("imex_mode_active_tools")?;
        let scripts = list("imex_mode_gcodes")?;
        let modes: Vec<_> = list("imex_mode_names")?
            .into_iter()
            .enumerate()
            .map(|(i, name)| Mode {
                name,
                roster: tools.get(i).cloned().unwrap_or_default(),
                script: scripts.get(i).cloned().unwrap_or_default(),
                incomplete: i >= tools.len() || i >= scripts.len(),
            })
            .collect();
        let mut warnings = vec![];
        let mut mode = scalar("imex_parallel_mode", "primary")?;
        if !enabled {
            mode.clear()
        } else if mode.is_empty() {
            mode = "primary".into()
        }
        let find = |s: &str| modes.iter().position(|row| row.name == s);
        if enabled && mode != "primary" && find(&mode).is_none_or(|i| modes[i].roster.is_empty()) {
            warnings.push(format!(
                "Modalità IMEX {mode} assente o senza utensili. Attiva primary."
            ));
            mode = "primary".into();
        }
        let active = enabled.then(|| find(&mode)).flatten();
        let index = active.unwrap_or(0);
        let mut setup = String::new();
        let mut layout = Layout::default();
        if let Some(i) = active {
            let row = &modes[i];
            if row.incomplete {
                warnings.push("Tabella delle modalità IMEX incompleta.".into());
            }
            if let Some(s) = setup_command(&row.script) {
                setup = s
            } else {
                warnings.push("Script della modalità IMEX escluso dalla simulazione.".into())
            }
            if mode != "primary" {
                layout = Layout::compute(&row.roster, grid, &corner, bed, clearance, margin);
                if layout.primary.is_none() {
                    warnings.push("Modalità IMEX senza testa principale valida.".into());
                }
            }
        }
        let primary = layout.primary.unwrap_or(0);
        let offset = layout
            .area
            .filter(|_| managed)
            .map_or([0.; 2], |r| r.center().into());
        let mut slots = BTreeMap::new();
        let overrides: BTreeMap<_, _> = pairs(&scalar("imex_head_filament_map", "")?)
            .filter_map(|(h, s)| {
                let slot = number(&s?)?;
                (h < 64 && (1..=64).contains(&slot)).then_some((h, slot))
            })
            .collect();
        if enabled {
            let size = grid[0] * grid[1];
            let pem = if let Some(v) = self.0.get("physical_extruder_map") {
                let rows = v
                    .as_array()
                    .map_or_else(|| std::slice::from_ref(v), Vec::as_slice);
                if rows.len() > 64 {
                    return Err("physical_extruder_map oltre 64 filamenti.".into());
                }
                rows.iter()
                    .map(|v| {
                        v.as_u64()
                            .or_else(|| v.as_str()?.parse().ok())
                            .filter(|n| *n < 64)
                            .map(|n| n as usize)
                            .ok_or("physical_extruder_map non valida.")
                    })
                    .collect::<Result<Vec<_>, _>>()?
            } else {
                vec![0]
            };
            for h in 0..size {
                let slot = overrides
                    .get(&h)
                    .copied()
                    .filter(|&s| s <= pem.len())
                    .or_else(|| pem.iter().position(|&n| n == h).map(|i| i + 1))
                    .or_else(|| (pem.is_empty() && h == 0).then_some(1));
                if let Some(s) = slot {
                    slots.insert(h, s);
                }
            }
        }
        Ok(Plan {
            enabled,
            parallel,
            count,
            grid,
            modes,
            mode,
            index,
            primary,
            layout,
            warnings,
            theme,
            offset,
            slots,
            exclusion,
            setup,
        })
    }
}

impl Plan {
    pub(super) fn configure(self, motion: &mut Motion, mut volume: Volume) -> Result<(), String> {
        let plan = self;
        if plan.enabled && plan.mode != "primary" && plan.layout.primary.is_none() {
            return Err("Modalità IMEX senza testa principale sulla griglia. Verifica imex_mode_active_tools.".into());
        }
        if let Some(area) = &plan.exclusion {
            motion.bed.set(
                "bed_exclude_area",
                &Value::String(area.clone()),
                &mut volume,
                motion.belt.enabled,
            )?;
        }
        for (x, delta) in motion.gcode.extruder_offset.iter_mut().zip(plan.offset) {
            *x += delta;
        }
        motion.bed.install_heads(plan, volume)
    }
    pub fn report(&self) -> Value {
        let rows: Vec<_> = self
            .modes
            .iter()
            .enumerate()
            .map(|(index, row)| {
                json!({
                    "name":row.name,"index":index,"roster":row.roster,"incomplete":row.incomplete,
                    "script_supported":setup_command(&row.script).is_some()
                })
            })
            .collect();
        json!({"enabled":self.enabled,"parallel":self.parallel,"count":self.count,"exclusion":self.exclusion,
            "mode":self.mode,"index":self.index,"modes":rows,"grid":self.grid,"slots":self.slots,
            "primary":self.primary,"offset":self.offset,"theme":self.theme,"warnings":self.warnings,
            "layout":self.layout.report(),"setup":self.setup.trim()})
    }
}
