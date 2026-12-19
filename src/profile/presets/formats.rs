//! Normalize imported catalog entries before inheritance. Project overrides
//! and arbitrary text (notably G-code and preset names) are left intact.
use super::{FILAMENT, PROCESS, PresetLibrary, Profile, Values, history, list, string};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

static TYPES: LazyLock<BTreeMap<&str, &str>> = LazyLock::new(|| {
    crate::profile::CATALOG
        .lines()
        .filter_map(|line| {
            let mut cols = line.split('\t');
            Some((cols.next()?, cols.next()?))
        })
        .collect()
});

fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())
        .filter(|n| n.is_finite())
}

fn single_positive(row: &Values, key: &str) -> bool {
    let Some(value) = row.get(key) else {
        return false;
    };
    let value = match value {
        Value::Array(values) => match values.as_slice() {
            [one] => one,
            _ => return false,
        },
        single => single,
    };
    number(value).is_some_and(|n| n > 0.)
}

// Apply after inheritance. A single physical nozzle can still have
// multiple drive variants, each with normal and silent motion limits.
pub(super) fn single_machine(row: &mut Values) {
    if !single_positive(row, "nozzle_diameter")
        || [
            "printer_extruder_variant",
            "printer_extruder_id",
            "extruder_variant_list",
        ]
        .iter()
        .any(|key| row.contains_key(*key))
    {
        return;
    }
    // A flat numeric XY pair is one offset. Two encoded points are
    // separate tools unless both describe the exact same offset.
    if let Some(Value::Array(a)) = row.get_mut("extruder_offset")
        && let [x, y] = a.as_slice()
        && let (Some(x), Some(y)) = (number(x), number(y))
    {
        *a = vec![json!(format!("{x}x{y}"))];
    }
    for &key in super::columns::PRINTER
        .iter()
        .chain(&["extruder_offset", "extruder_colour"])
    {
        if let Some(Value::Array(values)) = row.get_mut(key)
            && values.len() > 1
            && values.iter().all(|v| v == &values[0])
        {
            values.truncate(1);
        }
    }
    for &key in super::columns::PAIRS {
        if let Some(Value::Array(values)) = row.get_mut(key)
            && values.len() > 2
            && values.chunks(2).all(|pair| pair == &values[..2])
        {
            values.truncate(2);
        }
    }
}

pub(super) fn single_material(row: &mut Values) {
    // Preset::normalize resizes non-variant cooling switches to the
    // filament count. Speeds, temperatures and flows can vary by drive.
    if single_positive(row, "filament_diameter") && !row.contains_key("filament_self_index") {
        for key in ["enable_overhang_bridge_fan", "slow_down_for_layer_cooling"] {
            if let Some(Value::Array(values)) = row.get_mut(key) {
                values.truncate(1);
            }
        }
    }
}

pub(super) fn normalize(row: &mut Values) {
    for (key, value) in row {
        if matches!(
            TYPES.get(key.as_str()).copied(),
            Some(
                "Int"
                    | "Ints"
                    | "Float"
                    | "Floats"
                    | "FloatOrPercent"
                    | "FloatsOrPercents"
                    | "Percent"
                    | "Percents"
            )
        ) {
            let trim = |item: &mut Value| {
                if let Value::String(s) = item
                    && s.trim().len() != s.len()
                {
                    *s = s.trim().to_owned();
                }
            };
            match value {
                Value::Array(a) => a.iter_mut().for_each(trim),
                item => trim(item),
            }
        } else if matches!(
            key.as_str(),
            "bed_mesh_min" | "bed_mesh_max" | "bed_mesh_probe_distance"
        ) && let Value::Array(a) = value
            && let [x, y] = a.as_slice()
            && let (Some(x), Some(y)) = (number(x), number(y))
        {
            *value = json!(format!("{x},{y}"));
        } else if key == "extruder_offset" {
            // A point list has one XY string per tool. Do not collapse a
            // multi-tool vector, even when every offset is the same.
            let point = |item: &mut Value| {
                if let Value::String(text) = item
                    && let Some((x, y)) = text.split_once(['x', 'X'])
                    && [x, y]
                        .iter()
                        .all(|n| n.trim().parse::<f64>().is_ok_and(f64::is_finite))
                {
                    *text = format!("{}x{}", x.trim(), y.trim());
                }
            };
            match value {
                Value::Array(a) => a.iter_mut().for_each(point),
                item => point(item),
            }
        }
    }
}

impl PresetLibrary {
    // Strings serialized in the older C-style list format may contain
    // quoted semicolons. Never split a literal registered name or alias.
    pub(super) fn expand_preferences(&self, machine: &mut Values) -> Result<(), String> {
        for (key, group) in [
            ("default_filament_profile", FILAMENT),
            ("default_print_profile", PROCESS),
        ] {
            let Some(Value::String(text)) = machine.get(key) else {
                continue;
            };
            if !text.contains(';') || self.find(group, self.current(group, text)?).is_ok() {
                continue;
            }
            if let Some(names) = history::split_names(text)
                && let Some(first) = names.first()
                && self.find(group, self.current(group, first)?).is_ok()
            {
                machine.insert(
                    key.into(),
                    if group == FILAMENT {
                        json!(names)
                    } else {
                        json!(first)
                    },
                );
            }
        }
        Ok(())
    }

    pub(super) fn preference_conflict(
        &self,
        machine: &Values,
        printer: &str,
        id: &str,
        process: Option<&Values>,
    ) -> Result<Option<&'static str>, String> {
        let Some(profile) = process else {
            // Don't mask errors in an existing preset's inheritance.
            return Ok(self.find(PROCESS, id).is_err().then_some("assente"));
        };
        let allowed = list(profile, "compatible_printers")?;
        let user_parent = !string(machine, "from")?.eq_ignore_ascii_case("system")
            && allowed.contains(&string(machine, "inherits")?);
        Ok(
            (!allowed.is_empty() && !allowed.contains(&printer) && !user_parent)
                .then_some("incompatibile"),
        )
    }

    // A vendor can give two variants different IDs. Only consider an
    // unambiguous sibling with a positive printer list, never a generic
    // type match. Orca gives extra weight to listed preferences.
    fn sibling_material(&self, default: &Values, printer: &str) -> Option<String> {
        let names = list(default, "default_filament_profile").ok()?;
        let original = self.resolved(FILAMENT, names.first()?).ok()?;
        let fields = ["filament_vendor", "filament_type", "inherits"];
        let vendor = string(&original, fields[0]).ok()?;
        let allowed = list(&original, "compatible_printers").ok()?;
        if vendor.eq_ignore_ascii_case("generic")
            || fields
                .iter()
                .any(|key| !string(&original, key).is_ok_and(|v| !v.trim().is_empty()))
            || allowed.is_empty()
            || allowed.contains(&printer)
        {
            return None;
        }
        let old_id = string(&original, "filament_id").ok()?;
        if old_id.is_empty() {
            return None;
        }
        let mut best = None;
        let mut score = 0;
        for name in self.local_names(FILAMENT) {
            let Ok(row) = self.resolved(FILAMENT, name) else {
                continue;
            };
            if !list(&row, "compatible_printers").is_ok_and(|allowed| allowed.contains(&printer))
                || !string(&row, "filament_id").is_ok_and(|id| !id.is_empty() && id != old_id)
                || fields
                    .iter()
                    .any(|key| string(&row, key) != string(&original, key))
            {
                continue;
            }
            let rank = if names.contains(&name) { 2 } else { 1 };
            if rank > score {
                score = rank;
                best = Some(name.to_owned());
            } else if rank == score {
                best = None;
            }
        }
        best
    }

    /// With no current process, Orca's PreferedPrintProfileMatch uses
    /// the first compatible visible entry. Require an actual printer
    /// constraint in a mixed local catalog, which may span many vendors.
    pub(super) fn compatible_default(
        &self,
        pick: &Values,
        printer: &str,
        preferred: &str,
        reason: &str,
    ) -> Option<Profile> {
        let mut pick = Profile(pick.clone(), None);
        let mut variants = None;
        let machine_only = pick.0.keys().all(|k| {
            matches!(
                k.as_str(),
                "printer_settings_id" | "printer_model" | "printer_variant"
            )
        });
        let mut sibling = None;
        let mut fallback = None;
        for id in self.names(PROCESS) {
            let Ok(process) = self.resolved(PROCESS, id) else {
                continue;
            };
            let Ok(allowed) = list(&process, "compatible_printers") else {
                continue;
            };
            if !allowed.is_empty() && !allowed.contains(&printer)
                || allowed.is_empty()
                    && !string(&process, "compatible_printers_condition")
                        .is_ok_and(|s| !s.is_empty())
            {
                continue;
            }
            // An explicit ID disables this fallback on the nested call.
            pick.put("print_settings_id", id);
            let Ok(mut candidate) = self.resolve(&pick) else {
                continue;
            };
            let Ok(report) = candidate.check() else {
                continue;
            };
            let mut selected = format!("«{id}»");
            if report.incompatible
                && !pick.0.contains_key("filament_settings_id")
                && !pick.0.contains_key("default_filament_profile")
                && candidate.0.contains_key("filament_ids")
            {
                let index = variants.get_or_insert_with(|| self.materials_by_id());
                let Some((material, _, resolved)) = self.same_material(&pick, &candidate, index)
                else {
                    // Keep looking for the original ID across every eligible
                    // process before returning a different material.
                    if machine_only
                        && fallback.is_none()
                        && let Some(name) = sibling
                            .get_or_insert_with(|| self.sibling_material(&candidate.0, printer))
                    {
                        let mut alt = pick.clone();
                        alt.put("filament_settings_id", name);
                        if let Ok(mut row) = self.resolve(&alt)
                            && row
                                .check()
                                .is_ok_and(|c| !c.incompatible && c.warnings.is_empty())
                            && let (Ok(old), Ok(old_id), Ok(new_id)) = (
                                string(&candidate.0, "filament_settings_id"),
                                string(&candidate.0, "filament_ids"),
                                string(&row.0, "filament_ids"),
                            )
                        {
                            row.1 = Some(format!(
                                "Processo predefinito «{preferred}» {reason} per «{printer}». Selezionato {selected}. Filamento predefinito «{old}» ({old_id}) incompatibile. Verifica il filamento alternativo «{name}» ({new_id})."
                            ));
                            fallback = Some(row);
                        }
                    }
                    continue;
                };
                candidate = resolved;
                selected.push_str(&format!(" con filamento «{material}»"));
            } else if report.incompatible || !report.warnings.is_empty() {
                continue;
            }
            candidate.1 = Some(format!(
                "Processo predefinito «{preferred}» {reason} per «{printer}». Selezionato {selected}."
            ));
            return Some(candidate);
        }
        fallback
    }
}
