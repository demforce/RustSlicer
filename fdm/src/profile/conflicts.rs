//! Explicit choices for contradictory FFF defaults.
use super::{Profile, Retraction, Value};
use crate::job::gcode::LayerChanges;
use serde_json::json;

const HOOKS: [&str; 2] = ["before_layer_change_gcode", "layer_change_gcode"];

// PrintConfig.cpp, exhaust fan speeds, maximum part cooling and long retraction.
// Never infer that a percentage was actually supplied as an 8-bit PWM value.
const FAN_DEFAULTS: [(&str, &str); 3] = [
    ("during_print_exhaust_fan_speed", "60"),
    ("complete_print_exhaust_fan_speed", "80"),
    ("fan_max_speed", "100"),
];
const SHRINK_Z: &str = "filament_shrinkage_compensation_z";
const CUT: &str = "retraction_distances_when_cut";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConflictChoice {
    Firmware,
    Wipe,
    Relative,
    Absolute,
    FanDefaults,
    FanCap,
    CutDefault,
    BedHeight,
    LayerFit,
    ShrinkZDefault,
    ShrinkZFromXY,
    BedFirst,
    SupportCurrent,
}

impl ConflictChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::SupportCurrent => {
                "Usa il filamento corrente per le parti dei supporti assegnate a filamenti assenti"
            }
            Self::FanDefaults => {
                "Ripristina le percentuali oltre 100 ai valori Orca (aspirazione 60/80%, raffreddamento massimo 100%)"
            }
            Self::FanCap => {
                "Limita al 100% le velocità eccessive di aspirazione e raffreddamento massimo"
            }
            Self::BedHeight => {
                "Usa il limite Z della macchina e azzera il limite duplicato dell’estrusore"
            }
            Self::LayerFit => {
                "Riduci gli strati oltre il diametro al massimo della macchina o al 75% dell’ugello"
            }
            Self::ShrinkZDefault => "Ripristina al 100% la dimensione Z dopo il raffreddamento",
            Self::ShrinkZFromXY => "Usa la compensazione XY anche per Z",
            Self::BedFirst => {
                "Sostituisci le temperature iniziali del piatto non valide con quelle degli altri strati"
            }
            Self::CutDefault => "Riporta la retrazione al taglio a 18 mm",
            Self::Firmware => "Mantieni G10/G11 e disattiva la pulizia",
            Self::Wipe => "Mantieni la pulizia e disattiva G10/G11",
            Self::Relative => "Usa E relativa con G92 E0",
            Self::Absolute => "Usa E assoluta e rimuovi G92 E0 al cambio strato",
        }
    }
}

fn scalar(v: &Value) -> Option<&Value> {
    match v {
        Value::Array(a) => match a.as_slice() {
            [one] => Some(one),
            _ => None,
        },
        _ => Some(v),
    }
}

fn rewrite(text: &str, relative: bool) -> String {
    let mut result = String::new();
    for line in text.split_inclusive('\n') {
        let Some(upper) = LayerChanges::reset_case(line.trim_end_matches(['\r', '\n'])) else {
            result.push_str(line);
            continue;
        };
        if relative && upper {
            result.push_str(line);
        } else if relative {
            let start = line.find(['G', 'g']).unwrap();
            let end = line.find(['E', 'e']).unwrap();
            result.push_str(&line[..start]);
            result.push_str(&line[start..=end].to_ascii_uppercase());
            result.push_str(&line[end + 1..]);
        } else if let Some(comment) = line.find(';') {
            result.push_str(&line[comment..]);
        }
    }
    result
}

impl Profile {
    fn has_wipe_conflict(&self) -> bool {
        let mut r = Retraction::default();
        for key in [
            "use_firmware_retraction",
            "wipe",
            "retract_before_wipe",
            "filament_wipe",
            "filament_retract_before_wipe",
        ] {
            if let Some(value) = self.0.get(key) {
                let Some(v) = scalar(value) else { return false };
                if r.set(key, v.as_str().unwrap_or(&v.to_string())).is_err() {
                    return false;
                }
            }
        }
        r.firmware && r.wipe.enabled
    }

    pub(super) fn has_reset_conflict(&self) -> bool {
        let absolute = match self.0.get("use_relative_e_distances") {
            None => false,
            Some(value) => {
                let Some(v) = scalar(value) else { return false };
                match v.as_str().unwrap_or(&v.to_string()) {
                    "0" | "false" => true,
                    "1" | "true" => false,
                    _ => return false,
                }
            }
        };
        HOOKS.iter().any(|key| {
            self.0
                .get(*key)
                .and_then(scalar)
                .and_then(Value::as_str)
                .is_some_and(|s| {
                    s.lines()
                        .filter_map(LayerChanges::reset_case)
                        .any(|upper| absolute || !upper)
                })
        })
    }

    fn number(&self, key: &str) -> Option<f64> {
        let v = scalar(self.0.get(key)?)?;
        v.as_f64()
            .or_else(|| v.as_str()?.parse().ok())
            .filter(|n| n.is_finite())
    }

    fn retained(&self, key: &str) -> Option<f64> {
        let v = scalar(self.0.get(key)?)?;
        let n = if let Some(s) = v.as_str() {
            s.strip_suffix('%').unwrap_or(s).parse().ok()?
        } else {
            v.as_f64()?
        };
        n.is_finite().then_some(n)
    }

    // Only offer the machine ceiling when the out-of-range extruder
    // height duplicates it. Never discard an independent Z restriction.
    fn redundant_height(&self) -> bool {
        self.number("extruder_printable_height")
            .is_some_and(|height| {
                height > 1000.
                    && height <= 214_700.
                    && self.number("printable_height") == Some(height)
                    && self
                        .0
                        .get("nozzle_diameter")
                        .is_none_or(|v| scalar(v).is_some())
                    && self
                        .0
                        .get("extruder_printable_area")
                        .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
            })
    }

    fn layer_fit(&self) -> Option<f64> {
        let nozzle = self.number("nozzle_diameter")?;
        if !["layer_height", "initial_layer_print_height"]
            .iter()
            .any(|k| self.exceeds(k, nozzle))
        {
            return None;
        }
        let limit = |key| {
            if self.0.contains_key(key) {
                self.number(key)
            } else {
                Some(0.)
            }
        };
        let min = limit("min_layer_height")?;
        let max = limit("max_layer_height")?;
        if min < 0. || max < 0. || (max > 0. && max < min) || min > nozzle {
            return None;
        }
        // Slicing.cpp derives a missing maximum from the nozzle. Some
        // inherited maxima belong to larger variants of the same printer.
        let target = if max == 0. || max > nozzle {
            (nozzle * 0.75).max(min)
        } else {
            max
        };
        crate::slice::LayerHeights::RANGE
            .contains(&target)
            .then_some(target)
    }

    fn bed_temperatures(&self) -> impl Iterator<Item = (String, u16)> + '_ {
        crate::temperature::Plate::ALL
            .into_iter()
            .filter_map(|plate| {
                let key = plate.key();
                let first = format!("{key}_initial_layer");
                let degrees = |v: &Value| v.as_str().unwrap_or(&v.to_string()).parse::<u16>().ok();
                let raw = scalar(self.0.get(&first)?)?;
                let limit = plate.limits().first;
                if !matches!(raw, Value::String(_) | Value::Number(_))
                    || degrees(raw).is_some_and(|n| n <= limit)
                {
                    return None;
                }
                let target = degrees(scalar(self.0.get(key)?)?)?;
                (target > 0 && target <= limit).then_some((first, target))
            })
    }

    fn exceeds(&self, key: &str, max: f64) -> bool {
        self.number(key).is_some_and(|n| n > max)
    }

    pub fn conflict_choices(&self) -> Vec<&'static [ConflictChoice]> {
        use ConflictChoice::*;
        let mut choices: Vec<&[ConflictChoice]> = Vec::new();
        if self.has_wipe_conflict() {
            choices.push(&[Firmware, Wipe]);
        }
        if self.has_reset_conflict() {
            choices.push(&[Relative, Absolute]);
        }
        if FAN_DEFAULTS.iter().any(|(key, _)| self.exceeds(key, 100.)) {
            choices.push(&[FanDefaults, FanCap]);
        }
        if self.exceeds(CUT, 18.) {
            choices.push(&[CutDefault]);
        }
        if self.redundant_height() {
            choices.push(&[BedHeight]);
        }
        if self.layer_fit().is_some() {
            choices.push(&[LayerFit]);
        }
        if self
            .retained(SHRINK_Z)
            .is_some_and(|z| !(50.0..=150.).contains(&z))
        {
            if self
                .retained("filament_shrink")
                .is_some_and(|x| (50.0..=150.).contains(&x))
            {
                choices.push(&[ShrinkZDefault, ShrinkZFromXY]);
            } else {
                choices.push(&[ShrinkZDefault]);
            }
        }
        if self.bed_temperatures().next().is_some() {
            choices.push(&[BedFirst]);
        }
        if [
            "filament_map",
            "filament_settings_id",
            "filament_self_index",
            "filament_diameter",
        ]
        .into_iter()
        .all(|k| self.0.get(k).is_none_or(|v| scalar(v).is_some()))
            && super::assignments::SUPPORT.into_iter().any(|k| {
                self.0
                    .get(k)
                    .is_some_and(super::assignments::missing_support_slot)
            })
        {
            choices.push(&[SupportCurrent]);
        }
        choices
    }

    fn replace_single(&mut self, key: &str, text: &str) -> Result<(), String> {
        let value = if self.0.get(key).is_some_and(Value::is_array) {
            json!([text])
        } else {
            json!(text)
        };
        // Writing an unchanged value would pin the setting on future
        // project refreshes, even if the vendor later changes its default.
        if self
            .0
            .get(key)
            .is_some_and(|old| super::presets::same_option(key, old, &value))
        {
            return Ok(());
        }
        self.edit_project(key, &value.to_string())
    }

    /// Edit only an applicable conflict, retaining project change tracking.
    /// Full validation still runs on apply, including any unrelated errors.
    pub fn resolve_conflict(&mut self, choice: ConflictChoice) -> Result<(), String> {
        use ConflictChoice::*;
        if !self
            .conflict_choices()
            .iter()
            .any(|pair| pair.contains(&choice))
        {
            return Err(format!("Correzione non applicabile: {}", choice.label()));
        }
        let mut next = self.clone();
        match choice {
            SupportCurrent => {
                for key in super::assignments::SUPPORT {
                    if self
                        .0
                        .get(key)
                        .is_some_and(super::assignments::missing_support_slot)
                    {
                        next.replace_single(key, "0")?;
                    }
                }
            }
            Firmware => {
                for (key, text) in [("wipe", "0"), ("retract_before_wipe", "100%")] {
                    next.replace_single(key, text)?;
                    let key = format!("filament_{key}");
                    if let Some(v) = self.0.get(&key).and_then(scalar)
                        && !v.is_null()
                        && !matches!(v.as_str(), Some("nil" | "null"))
                    {
                        next.replace_single(&key, text)?;
                    }
                }
            }
            BedHeight => next.replace_single("extruder_printable_height", "0")?,
            LayerFit => {
                let nozzle = self.number("nozzle_diameter").unwrap();
                let target = self.layer_fit().unwrap().to_string();
                for key in ["layer_height", "initial_layer_print_height"] {
                    if self.exceeds(key, nozzle) {
                        next.replace_single(key, &target)?;
                    }
                }
            }
            ShrinkZDefault => next.replace_single(SHRINK_Z, "100%")?,
            ShrinkZFromXY => {
                let xy = self.retained("filament_shrink").unwrap();
                next.replace_single(SHRINK_Z, &format!("{xy}%"))?;
            }
            BedFirst => {
                for (key, n) in self.bed_temperatures() {
                    next.replace_single(&key, &n.to_string())?;
                }
            }
            CutDefault => next.replace_single(CUT, "18")?,
            FanDefaults | FanCap => {
                for (key, default) in FAN_DEFAULTS {
                    if self.exceeds(key, 100.) {
                        next.replace_single(key, if choice == FanCap { "100" } else { default })?;
                    }
                }
            }
            Wipe => next.replace_single("use_firmware_retraction", "0")?,
            Relative | Absolute => {
                let relative = choice == Relative;
                next.replace_single("use_relative_e_distances", if relative { "1" } else { "0" })?;
                for key in HOOKS {
                    if let Some(text) = self.0.get(key).and_then(scalar).and_then(Value::as_str) {
                        let updated = rewrite(text, relative);
                        if updated != text {
                            next.replace_single(key, &updated)?;
                        }
                    }
                }
            }
        }
        *self = next;
        Ok(())
    }
}
