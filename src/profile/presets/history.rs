//! Versioned names in system preset libraries. Keep the original documents
//! intact so an exact name added later always takes priority.
use super::{FILAMENT, MACHINE, PROCESS, PresetLibrary, Values, string};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) type History = BTreeMap<String, BTreeMap<String, BTreeSet<String>>>;

// Orca stores renamed_from as a C-style list. Quoted entries can contain
// semicolons and escaped quotes. Ignore a malformed list as a unit.
pub(super) fn split_names(mut text: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();
    while !text.is_empty() {
        text = text.trim_start_matches([' ', '\t']);
        let item = if let Some(mut tail) = text.strip_prefix('"') {
            let mut item = String::new();
            loop {
                let mut chars = tail.chars();
                match chars.next()? {
                    '"' => {
                        text = chars.as_str().trim_start_matches([' ', '\t']);
                        break;
                    }
                    '\\' => item.push(match chars.next()? {
                        'n' => '\n',
                        'r' => '\r',
                        other => other,
                    }),
                    c => item.push(c),
                }
                tail = chars.as_str();
            }
            item
        } else {
            let end = text.find(';').unwrap_or(text.len());
            let item = text[..end].to_owned();
            text = &text[end..];
            item
        };
        if !item.is_empty() {
            if item.chars().any(char::is_control) || item.len() > 4096 || names.len() >= 4096 {
                return None;
            }
            names.push(item);
        }
        if !text.is_empty() {
            text = text.strip_prefix(';')?;
        }
    }
    Some(names)
}

fn old_names(name: &str, row: &Values) -> Vec<String> {
    if string(row, "from").is_ok_and(|s| s.eq_ignore_ascii_case("user")) {
        return Vec::new();
    }
    if let Some(value) = row.get("renamed_from") {
        let names = match value {
            Value::String(s) => split_names(s).unwrap_or_default(),
            _ => super::list(row, "renamed_from")
                .unwrap_or_default()
                .into_iter()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
        };
        if !names.is_empty() {
            return names;
        }
    }
    // PresetBundle derives the historical spelling without the first '@'
    // before trimming the short alias. The short alias itself is not a key.
    if name.contains('@') && string(row, "alias") == Ok("") {
        return vec![name.replacen('@', "", 1)];
    }
    Vec::new()
}

impl PresetLibrary {
    pub(super) fn index_names(&mut self, kind: &str, entries: &BTreeMap<String, Values>) {
        let map = self.history.entry(kind.to_owned()).or_default();
        for (name, row) in entries {
            for old in old_names(name, row) {
                map.entry(old).or_default().insert(name.clone());
            }
        }
    }

    /// Return the current spelling, preserving unresolved names. Unknown
    /// entries in compatibility lists are constraints and must not disappear.
    pub(super) fn current<'a>(&'a self, kind: &str, name: &'a str) -> Result<&'a str, String> {
        if name.is_empty()
            || self
                .groups
                .get(kind)
                .is_some_and(|group| group.contains_key(name))
        {
            return Ok(name);
        }
        if let Some(targets) = self.history.get(kind).and_then(|map| map.get(name)) {
            if targets.len() != 1 {
                return Err(format!("Nome storico ambiguo per {kind}: {name}"));
            }
            return Ok(targets.first().unwrap());
        }
        if kind == FILAMENT
            && let Some(base) = &self.filament_base
        {
            return base.current(kind, name);
        }
        Ok(name)
    }

    /// Unambiguous historical names in the local catalog, excluding any
    /// spelling that now identifies a different, currently installed preset.
    pub fn renames<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.history
            .get(kind)
            .into_iter()
            .flat_map(|map| map.keys())
            .filter_map(move |old| {
                let new = self.current(kind, old).ok()?;
                (new != old).then_some((old.as_str(), new))
            })
    }

    pub(super) fn migrate_references(&self, values: &mut Values) -> Result<(), String> {
        let replace = |kind: &str, item: &mut Value| -> Result<(), String> {
            if let Value::String(name) = item {
                let target = self.current(kind, name)?;
                if target != name {
                    *name = target.to_owned();
                }
            }
            Ok(())
        };
        for (kind, key) in [
            (MACHINE, "printer_settings_id"),
            (MACHINE, "preset_names"),
            (MACHINE, "compatible_printers"),
            (MACHINE, "print_compatible_printers"),
            (MACHINE, "upward_compatible_machine"),
            (PROCESS, "print_settings_id"),
            (PROCESS, "compatible_prints"),
            (PROCESS, "default_print_profile"),
            (FILAMENT, "filament_settings_id"),
            (FILAMENT, "default_filament_profile"),
        ] {
            match values.get_mut(key) {
                Some(Value::Array(items)) => {
                    for item in items {
                        replace(kind, item)?
                    }
                }
                Some(v) => replace(kind, v)?,
                None => (),
            }
        }
        if let Some(Value::Array(names)) = values.get_mut("inherits_group") {
            for (name, kind) in names.iter_mut().zip([PROCESS, FILAMENT, MACHINE]) {
                replace(kind, name)?;
            }
        }
        if let Some(Value::String(text)) = values.get_mut("preset_name") {
            let mut changed = false;
            let mut names = Vec::new();
            for entry in text.split(';') {
                let new = self.current(MACHINE, entry.trim())?;
                changed |= entry.trim() != new;
                names.push(new);
            }
            if changed {
                *text = names.join(";");
            }
        }
        Ok(())
    }
}
