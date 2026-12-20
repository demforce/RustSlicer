//! Optional export settings and single-component output names.
use super::{Job, layer_change::number};
use serde_json::Value;
use std::{path::Path, sync::Arc};

// A reproducible build can pin the script and filename clocks to one UTC instant.
pub(super) fn clock() -> time::OffsetDateTime {
    if let Some(t) = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.parse().ok())
        .and_then(|seconds| time::OffsetDateTime::from_unix_timestamp(seconds).ok())
    {
        return t;
    }
    time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc())
}

pub(super) fn timestamp(t: time::OffsetDateTime) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

#[derive(Debug, Default, Clone)]
pub struct Export {
    pub(super) filename: Option<Arc<str>>,
    pub(super) hourly: f64,
    pub(super) minimum: [f64; 2],
    pub(super) progress: Option<bool>,
    pub(super) recovery: Option<bool>,
    pub(super) scan: bool,
    pub(super) stats: bool,
}
impl Export {
    pub fn supports(key: &str) -> bool {
        matches!(
            key,
            "filename_format"
                | "time_cost"
                | "disable_m73"
                | "enable_power_loss_recovery"
                | "scan_first_layer"
                | "machine_min_extruding_rate"
                | "machine_min_travel_rate"
        )
    }
    pub(crate) fn set(&mut self, key: &str, v: &Value) -> Result<(), String> {
        let invalid = || format!("Valore non valido per {key}.");
        let nonnegative = |value: &Value| {
            value
                .as_f64()
                .or_else(|| value.as_str()?.parse().ok())
                .filter(|n| (0.0..=f64::from(f32::MAX)).contains(n))
                .ok_or_else(invalid)
        };
        let text = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
        let boolean = || match text.as_str() {
            "true" | "1" => Ok(true),
            "false" | "0" => Ok(false),
            _ => Err(invalid()),
        };
        match key {
            "filename_format" => {
                let name = v.as_str().ok_or_else(invalid)?;
                if name.len() > 4096 || name.chars().any(char::is_control) {
                    return Err(invalid());
                }
                self.filename = Some(name.into());
            }
            "time_cost" => {
                self.hourly = nonnegative(v)?;
                self.stats = true;
            }
            "disable_m73" => self.progress = Some(!boolean()?),
            "enable_power_loss_recovery" => {
                self.recovery = match text.as_str() {
                    "printer_configuration" => None,
                    "enable" => Some(true),
                    "disable" => Some(false),
                    _ => Some(boolean()?),
                }
            }
            "scan_first_layer" => self.scan = boolean()?,
            "machine_min_extruding_rate" | "machine_min_travel_rate" => {
                let values = v
                    .as_array()
                    .map_or_else(|| std::slice::from_ref(v), Vec::as_slice);
                if !(1..=2).contains(&values.len()) {
                    return Err(invalid());
                }
                for entry in values {
                    nonnegative(entry)?;
                }
                self.minimum[usize::from(key == "machine_min_travel_rate")] =
                    nonnegative(&values[0])?;
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }
}

fn portable(mut name: String) -> Result<String, String> {
    let reserved = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if name.trim().is_empty()
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        || matches!(reserved.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            reserved
                .strip_prefix(prefix)
                .is_some_and(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_digit())
        })
    {
        return Err("Nome G-code non valido. Usa un nome singolo senza percorso.".into());
    }
    if !name.to_ascii_lowercase().ends_with(".gcode") {
        if Path::new(&name).extension().is_some() {
            return Err("Il nome deve terminare in .gcode.".into());
        }
        name.push_str(".gcode");
    }
    if name.len() > 255 {
        return Err("Nome G-code troppo lungo.".into());
    }
    Ok(name)
}

struct Format<'a> {
    job: &'a Job,
    base: &'a str,
    stamp: time::OffsetDateTime,
}

impl Format<'_> {
    fn condition(&self, text: &str) -> Option<bool> {
        let (key, test) = text
            .split_once("==")
            .map(|(k, r)| (k, (true, r)))
            .or_else(|| text.split_once("!=").map(|(k, r)| (k, (false, r))))?;
        let rhs = test.1.trim().strip_prefix('"')?.strip_suffix('"')?;
        Some((self.field(key.trim())? == rhs) == test.0)
    }
    fn field(&self, name: &str) -> Option<String> {
        let job = self.job;
        let details = &job.motion.details;
        let mut out = String::new();
        let value = match name {
            "input_filename_base" | "first_object_name" => return Some(self.base.into()),
            "input_filename" => return Some(format!("{}.gcode", self.base)),
            "plate_number" => return Some("01".into()),
            "plate_name" | "model_name" => return Some(String::new()),
            "initial_tool"
            | "initial_extruder"
            | "initial_no_support_extruder"
            | "total_toolchanges"
            | "total_wipe_tower_cost"
            | "total_wipe_tower_filament" => 0.,
            "num_extruders" | "num_filaments" => 1.,
            "layer_height" => job.model_height,
            "total_layer_count" => job.physical_layers as f64,
            "print_time" | "normal_print_time" => {
                return Some(job.estimate().short_time().replace("<1s", "0s"));
            }
            "total_weight" | "extruded_weight_total" => job.usage().mass_g,
            "used_filament" => job.usage().length / 1000.,
            "extruded_volume" | "extruded_volume_total" => job.usage().volume_cm3 * 1000.,
            "total_cost" => job.estimate().total_cost,
            "time_cost" => job.motion.export.hourly,
            "filament_name" => {
                return Some(
                    details
                        .get("filament_settings_id")
                        .split('@')
                        .next()?
                        .into(),
                );
            }
            "timestamp" => return Some(timestamp(self.stamp)),
            "year" => self.stamp.year() as f64,
            "month" => u8::from(self.stamp.month()) as f64,
            "day" => self.stamp.day() as f64,
            "hour" => self.stamp.hour() as f64,
            "minute" => self.stamp.minute() as f64,
            "second" => self.stamp.second() as f64,
            expr if expr.split_whitespace().collect::<String>() == "int(total_weight*10)/10.0" => {
                (job.usage().mass_g * 10.).trunc() / 10.
            }
            _ => {
                let key = if let Some((key, index)) = name.split_once('[') {
                    if !matches!(
                        index,
                        "0]" | "initial_tool]"
                            | "initial_extruder]"
                            | "initial_no_support_extruder]"
                    ) {
                        return None;
                    }
                    key
                } else {
                    name
                };
                match key {
                    "nozzle_diameter" => job.nozzle,
                    "filament_diameter" => job.motion.filament_diameter,
                    "filament_type"
                    | "filament_settings_id"
                    | "printer_settings_id"
                    | "print_settings_id"
                    | "printer_model"
                    | "printer_variant"
                    | "filament_colour"
                    | "filament_ids" => return Some(details.get(key).into()),
                    _ => return None,
                }
            }
        };
        if !value.is_finite() {
            return None;
        }
        number(&mut out, value);
        Some(out)
    }
    fn expression(&self, expr: &str) -> Option<String> {
        let mut expr = expr.trim();
        if let Some(test) = expr.strip_prefix("if ") {
            let (condition, choices) = test.split_once(" then ")?;
            let (yes, no) = choices.strip_suffix(" endif")?.split_once(" else ")?;
            expr = if self.condition(condition)? { yes } else { no };
        }
        let mut out = String::new();
        for part in expr.split('+').map(str::trim) {
            if let Some(literal) = part.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                out.push_str(literal);
            } else {
                out.push_str(&self.field(part)?);
            }
            if out.len() > 255 {
                return None;
            }
        }
        Some(out)
    }
    fn render(&self, mut text: &str) -> Option<String> {
        let mut out = String::new();
        let mut branch = None;
        let mut seen_else = false;
        while !text.is_empty() {
            let i = text.find(['[', '{', ']', '}']).unwrap_or(text.len());
            if branch != Some(false) {
                out.push_str(&text[..i]);
            }
            if i == text.len() {
                break;
            }
            let close = match text.as_bytes()[i] {
                b'[' => ']',
                b'{' => '}',
                _ => return None,
            };
            let (expr, rest) = text[i + 1..].split_once(close)?;
            text = rest;
            match expr.trim() {
                "else" if !seen_else => {
                    branch = Some(!branch?);
                    seen_else = true;
                }
                "else" => return None,
                "endif" => {
                    branch.take()?;
                    seen_else = false;
                }
                s if s.starts_with("if ") && !s.contains(" then ") && branch.is_none() => {
                    branch = Some(self.condition(&s[3..])?)
                }
                s if branch != Some(false) => out.push_str(&self.expression(s)?),
                _ => (),
            }
            if out.len() > 255 {
                return None;
            }
        }
        branch.is_none().then_some(out)
    }
}

impl Job {
    pub fn has_filename_format(&self) -> bool {
        self.motion.export.filename.is_some()
    }
    pub fn reports_time(&self) -> bool {
        self.motion.export.stats
            || self.motion.export.progress == Some(true)
            || self.has_filename_format()
    }
    pub fn suggested_filename(&self, input: &Path) -> Result<String, String> {
        let portable = |mut name: String| {
            if self.uses_3mf() && name.to_ascii_lowercase().ends_with(".gcode.3mf") {
                name.truncate(name.len() - 4);
            }
            let mut name = portable(name)?;
            if self.uses_3mf() {
                name.push_str(".3mf");
                if name.len() > 255 {
                    return Err("Nome G-code troppo lungo.".into());
                }
            }
            Ok(name)
        };
        let base = input
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("Nome di origine non valido.")?;
        let Some(template) = self.motion.export.filename.as_deref() else {
            return portable(format!("{base}.simulation.gcode"));
        };
        if template.is_empty() {
            return portable(format!("{base}.gcode"));
        }
        let format = Format {
            job: self,
            base,
            stamp: clock(),
        };
        portable(
            format
                .render(template)
                .ok_or("filename_format non valido o segnaposto non supportato.")?,
        )
    }
}
