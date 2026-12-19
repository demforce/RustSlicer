//! Preserve per-preset edits when updating a local single-filament project.
mod owners;
use super::{FILAMENT, MACHINE, PROCESS, PresetLibrary, Profile, Values, list, selectable, string};
use owners::owners;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const CHANGES: &str = "different_settings_to_system";
const IDS: [&str; 3] = [
    "print_settings_id",
    "filament_settings_id",
    "printer_settings_id",
];
type Changes = [BTreeSet<String>; 3];

fn changes(map: &Values) -> Result<Changes, String> {
    let mut result = Changes::default();
    let mut columns = list(map, CHANGES)?;
    if columns.is_empty() {
        return Ok(result);
    }
    // CLI exports without a material preset have only process and machine.
    if columns.len() == 2 {
        columns.insert(1, "")
    }
    if columns.len() != 3 {
        return Err(format!(
            "{CHANGES}: attese tre colonne, processo, filamento e stampante."
        ));
    }
    for (out, text) in result.iter_mut().zip(columns) {
        for key in text.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            if !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                return Err(format!("{CHANGES}: nome di opzione non valido."));
            }
            out.insert(key.to_owned());
        }
    }
    Ok(result)
}
fn save(map: &mut Values, keys: Changes) {
    map.remove(CHANGES);
    if keys.iter().any(|s| !s.is_empty()) {
        map.insert(
            CHANGES.into(),
            json!(keys.map(|keys| keys.into_iter().collect::<Vec<_>>().join(";"))),
        );
    }
}

// Compare vector options with the same first-element fallback as get_at().
// String labels and script bodies must retain their exact spelling.
pub(in crate::profile) fn same(key: &str, a: &Value, b: &Value) -> bool {
    if a == b {
        return true;
    }
    let Some(kind) = crate::profile::CATALOG.lines().find_map(|r| {
        let (name, rest) = r.split_once('\t')?;
        (name == key).then(|| rest.split('\t').next().unwrap())
    }) else {
        return false;
    };
    let scalar = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
    let equal = |a: &Value, b: &Value| {
        let (x, y) = (scalar(a), scalar(b));
        if x == y {
            return true;
        }
        if kind.starts_with("Bool") {
            let flag = |s: &str| match s {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            };
            return flag(&x).is_some() && flag(&x) == flag(&y);
        }
        if kind.starts_with("Float") || kind.starts_with("Int") || kind.starts_with("Percent") {
            if x.ends_with('%') != y.ends_with('%') && !kind.starts_with("Percent") {
                return false;
            }
            if let (Ok(x), Ok(y)) = (
                x.trim_end_matches('%').parse::<f64>(),
                y.trim_end_matches('%').parse::<f64>(),
            ) {
                return x == y;
            }
        }
        false
    };
    let entries = |v: &Value| v.as_array().map_or(1, Vec::len);
    fn at(v: &Value, i: usize) -> &Value {
        match v.as_array() {
            Some(row) => row.get(i).or_else(|| row.first()).unwrap_or(v),
            None => v,
        }
    }
    if entries(a) == 0 || entries(b) == 0 {
        return false;
    }
    (0..entries(a).max(entries(b))).all(|i| equal(at(a, i), at(b, i)))
}

pub(super) fn associations(map: &Values) -> Result<BTreeSet<&str>, String> {
    let names = list(map, "preset_names")?;
    if !names.is_empty() {
        return Ok(names.into_iter().filter(|s| !s.is_empty()).collect());
    }
    Ok(string(map, "preset_name")?
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect())
}

pub(super) fn validate(map: &Values, warnings: &mut Vec<String>) -> Result<(), String> {
    let names = associations(map)?;
    let id = string(map, "printer_settings_id")?;
    if !id.is_empty() && !names.is_empty() && !names.contains(id) {
        warnings.push(format!(
            "Il preset {id} non è associato alla stampante fisica."
        ));
    }
    changes(map)?;
    Ok(())
}

impl Profile {
    /// An edit to a resolved draft must survive a later preset refresh.
    /// Keep plain, unbound JSON profiles unchanged.
    pub fn edit_project(&mut self, key: &str, json: &str) -> Result<(), String> {
        let current = crate::profile::legacy::current(key);
        let mask = owners(current);
        if mask == 0
            || key == "inherits"
            || IDS.contains(&key)
            || !IDS.iter().any(|id| self.0.contains_key(*id))
        {
            return self.edit(key, json);
        }
        let mut keys = changes(&self.0)?;
        self.edit(key, json)?;
        let key = current;
        for (i, column) in keys.iter_mut().enumerate() {
            if mask & (1 << i) != 0 {
                if self.0.contains_key(key) {
                    column.insert(key.into());
                } else {
                    column.remove(key);
                }
            }
        }
        save(&mut self.0, keys);
        Ok(())
    }
}

impl PresetLibrary {
    pub(super) fn record_changes(
        &self,
        names: [&str; 3],
        combined: &mut Values,
        overrides: &Values,
    ) -> Result<(), String> {
        if overrides.contains_key(CHANGES) {
            return Ok(());
        }
        let mut keys = Changes::default();
        for (index, (kind, name)) in [PROCESS, FILAMENT, MACHINE]
            .into_iter()
            .zip(names)
            .enumerate()
        {
            if name.is_empty() {
                continue;
            }
            let row = self.find(kind, name)?;
            let parent = string(row, "inherits")?;
            if !parent.is_empty() && string(row, "from")?.eq_ignore_ascii_case("user") {
                let base = self.resolved(kind, parent)?;
                let leaf = self.resolved(kind, name)?;
                for (key, value) in leaf {
                    if owners(&key) & (1 << index) != 0
                        && !IDS.contains(&key.as_str())
                        && key != "inherits"
                        && !base
                            .get(&key)
                            .is_some_and(|b| same(&key, b, overrides.get(&key).unwrap_or(&value)))
                    {
                        keys[index].insert(key);
                    }
                }
            }
        }
        for (key, value) in overrides {
            if IDS.contains(&key.as_str())
                || key == "inherits"
                || combined.get(key).is_some_and(|v| same(key, v, value))
            {
                continue;
            }
            for (i, column) in keys.iter_mut().enumerate() {
                if owners(key) & (1 << i) != 0 {
                    column.insert(key.clone());
                }
            }
        }
        save(combined, keys);
        Ok(())
    }

    /// Update the known preset fields of a saved project. An absent/empty
    /// edit mask is ambiguous and must never discard a project's values.
    pub fn refresh(&self, project: &Profile) -> Result<Profile, String> {
        let mut project = project.clone();
        self.migrate_references(&mut project.0)?;
        let edits = changes(&project.0)?;
        if edits.iter().all(BTreeSet::is_empty) {
            return Ok(project);
        }
        let parents = list(&project.0, "inherits_group")?;
        let mut pick = Values::new();
        for (i, kind) in [PROCESS, FILAMENT, MACHINE].into_iter().enumerate() {
            let name = string(&project.0, IDS[i])?;
            if !name.is_empty() {
                let source = if self.find(kind, name).is_ok() {
                    name
                } else {
                    parents
                        .get(i)
                        .filter(|p| !p.is_empty())
                        .copied()
                        .unwrap_or(name)
                };
                pick.insert(IDS[i].into(), json!(source));
            }
        }
        let current = self.resolve(&Profile(pick, None))?;
        let mut merged = project;
        for (key, value) in current.0 {
            let mask = owners(&key);
            if mask != 0
                && !IDS.contains(&key.as_str())
                && key != "inherits"
                && !edits
                    .iter()
                    .enumerate()
                    .any(|(i, set)| mask & (1 << i) != 0 && set.contains(&key))
            {
                merged.0.insert(key, value);
            }
        }
        Ok(merged)
    }

    /// Switch only to a declared successor, including its user variants.
    /// Keep process/material overrides, drop the old machine's overrides.
    pub fn switch_printer(&self, project: &Profile, target: &str) -> Result<Profile, String> {
        let target = self.current(MACHINE, target)?;
        let mut project = project.clone();
        self.migrate_references(&mut project.0)?;
        let row = self.find(MACHINE, target)?;
        let base = self.current(MACHINE, string(row, "inherits")?)?;
        let system = if !base.is_empty() && !string(row, "from")?.eq_ignore_ascii_case("system") {
            base
        } else {
            target
        };
        if !selectable(row) || !list(&project.0, "upward_compatible_machine")?.contains(&system) {
            return Err(format!(
                "Il profilo non dichiara {target} come stampante compatibile."
            ));
        }
        let mut keys = changes(&project.0)?;
        keys[2].clear();
        let mut pick = project.0;
        pick.retain(|key, _| {
            owners(key) & 4 == 0
                && !matches!(
                    key.as_str(),
                    "printer_model"
                        | "printer_variant"
                        | "from"
                        | "inherits"
                        | "inherits_group"
                        | "preset_names"
                        | "preset_name"
                        | "upward_compatible_machine"
                        | "compatible_machine_expression_group"
                        | "compatible_process_expression_group"
                        | "print_compatible_printers"
                )
        });
        pick.insert("printer_settings_id".into(), json!(target));
        save(&mut pick, keys);
        self.resolve(&Profile(pick, None))
    }
}
