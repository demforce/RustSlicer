//! Optional shared filament catalogue. A printer-specific system profile
//! supersedes generic entries with its alias, including on derived printers.
//! Keep inheritance and exact lookup in the original vendor namespaces.
use super::{FILAMENT, PresetLibrary, Values, list, string};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default, Clone)]
pub(super) struct Index {
    excluded: BTreeMap<String, BTreeSet<String>>,
    pub rows: BTreeMap<String, Material>,
}

// Cache inherited search fields, not complete resolved profiles. The final
// pair still goes through normal resolution, validation and overrides.
#[derive(Debug, Clone)]
pub(super) struct Material {
    pub family: String,
    pub shared: bool,
    pub kind: String,
    pub id: String,
    pub printers: BTreeSet<String>,
    pub processes: BTreeSet<String>,
    pub support_override: bool,
}

impl Index {
    pub(super) fn excluded(&self, family: &str, printer: &str, parent: &str) -> bool {
        self.excluded
            .get(family)
            .is_some_and(|rows| rows.contains(printer) || rows.contains(parent))
    }
}

pub(super) fn alias<'a>(name: &'a str, row: &'a Values) -> &'a str {
    match string(row, "alias") {
        Ok(explicit) if !explicit.is_empty() => explicit,
        _ => name
            .split_once('@')
            .map_or(name, |(prefix, _)| prefix.trim_end()),
    }
}

impl PresetLibrary {
    pub fn has_shared_filaments(&self) -> bool {
        self.filament_base.is_some()
    }

    pub fn shared_filaments(&self) -> bool {
        self.show_shared
    }

    pub fn set_shared_filaments(&mut self, enabled: bool) -> Result<(), String> {
        if enabled && self.filament_base.is_none() {
            return Err(
                "Carica un catalogo produttore affiancato da OrcaFilamentLibrary.json.".into(),
            );
        }
        if self.show_shared != enabled {
            self.filament_index.take();
        }
        self.show_shared = enabled;
        Ok(())
    }

    pub fn is_shared_filament(&self, name: &str) -> bool {
        self.show_shared
            && !std::ptr::eq(self, self.scope(FILAMENT, name))
            && self.find(FILAMENT, name).is_ok_and(super::selectable)
    }

    pub fn names<'a>(&'a self, kind: &str) -> impl Iterator<Item = &'a str> {
        let base = self
            .filament_base
            .as_deref()
            .filter(|_| self.show_shared && kind == FILAMENT);
        self.local_names(kind).chain(
            base.into_iter()
                .flat_map(|b| b.local_names(FILAMENT))
                .filter(|&name| {
                    self.is_shared_filament(name) && self.current(FILAMENT, name) == Ok(name)
                }),
        )
    }

    pub(super) fn filament_index(&self) -> &Index {
        self.filament_index.get_or_init(|| {
            let mut index = Index::default();
            for name in self.names(FILAMENT) {
                let Ok(raw) = self.find(FILAMENT, name) else {
                    continue;
                };
                let Ok(row) = self.resolved(FILAMENT, name) else {
                    continue;
                };
                let Ok(printers) = list(&row, "compatible_printers") else {
                    continue;
                };
                let family = alias(name, raw);
                if !printers.is_empty()
                    && !string(raw, "from").is_ok_and(|s| s.eq_ignore_ascii_case("user"))
                {
                    index
                        .excluded
                        .entry(family.into())
                        .or_default()
                        .extend(printers.iter().copied().map(str::to_owned));
                }
                let Ok(processes) = list(&row, "compatible_prints") else {
                    continue;
                };
                index.rows.insert(
                    name.into(),
                    Material {
                        family: family.into(),
                        shared: self.is_shared_filament(name),
                        kind: string(&row, "filament_type").unwrap_or("").into(),
                        id: string(&row, "filament_id").unwrap_or("").into(),
                        printers: printers.into_iter().map(str::to_owned).collect(),
                        processes: processes.into_iter().map(str::to_owned).collect(),
                        support_override: super::super::assignments::SUPPORT
                            .iter()
                            .any(|&k| row.contains_key(k)),
                    },
                );
            }
            index
        })
    }

    pub(super) fn check_shared(
        &self,
        printer: &str,
        machine: &Values,
        name: &str,
        filament: &Values,
    ) -> Result<(), String> {
        if printer.is_empty()
            || !self.is_shared_filament(name)
            || !list(filament, "compatible_printers")?.is_empty()
        {
            return Ok(());
        }
        let family = alias(name, self.find(FILAMENT, name)?);
        if self
            .filament_index()
            .excluded(family, printer, string(machine, "inherits")?)
        {
            return Err(format!(
                "Per {printer} esiste un profilo specifico per «{family}». Sceglilo al posto di «{name}»."
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;
    use serde_json::json;

    fn library() -> PresetLibrary {
        let mut lib = PresetLibrary::from_json(r#"[
            {"type":"machine","name":"M","from":"system"},
            {"type":"machine","name":"Copy","inherits":"M","from":"User"},
            {"type":"machine","name":"Second"},
            {"type":"filament","name":"PLA   @M","compatible_printers":["M"]},
            {"type":"filament","name":"A","filament_vendor":"Local"},
            {"type":"filament","name":"Local spool","from":"User","alias":"PETG","compatible_printers":["M"]}
        ]"#).unwrap();
        lib.filament_base = Some(Box::new(
            PresetLibrary::from_json(
                r#"[
            {"type":"filament","name":"A","filament_vendor":"Common"},
            {"type":"filament","name":"PLA @System","inherits":"A"},
            {"type":"filament","name":"Spool","alias":"PETG","inherits":"A"},
            {"type":"filament","name":"PETG @Second","compatible_printers":["Second"]},
            {"type":"filament","name":"Base","instantiation":false}
        ]"#,
            )
            .unwrap(),
        ));
        lib
    }

    fn request(printer: &str, name: &str) -> Profile {
        Profile::from_json(
            &json!({"printer_settings_id":printer,"filament_settings_id":[name]}).to_string(),
        )
        .unwrap()
    }

    #[test]
    fn shared_profiles_are_optional_and_keep_their_own_ancestry() {
        let mut lib = library();
        assert_eq!(lib.names(FILAMENT).count(), 3);
        lib.set_shared_filaments(true).unwrap();
        assert_eq!(lib.names(FILAMENT).count(), 6);
        assert!(lib.is_shared_filament("Spool"));
        assert!(!lib.is_shared_filament("Base"));
        assert!(!lib.is_shared_filament("A"));
        assert_eq!(
            lib.resolve(&request("M", "Spool"))
                .unwrap()
                .value("filament_vendor"),
            Some(json!("Common").to_string())
        );
        assert_eq!(
            lib.resolve(&request("M", "A"))
                .unwrap()
                .value("filament_vendor"),
            Some(json!("Local").to_string())
        );
        lib.set_shared_filaments(false).unwrap();
        assert_eq!(lib.names(FILAMENT).count(), 3);
        assert!(PresetLibrary::default().set_shared_filaments(true).is_err());
    }

    #[test]
    fn printer_specific_aliases_supersede_generics_in_both_catalogues() {
        let mut lib = library();
        lib.set_shared_filaments(true).unwrap();
        for printer in ["M", "Copy"] {
            assert!(
                lib.resolve(&request(printer, "PLA @System"))
                    .unwrap_err()
                    .contains("specifico")
            );
            assert!(lib.resolve(&request(printer, "PLA   @M")).is_ok());
        }
        assert!(lib.resolve(&request("Second", "PLA @System")).is_ok());
        assert!(lib.resolve(&request("Second", "Spool")).is_err());
        assert!(lib.resolve(&request("Second", "PETG @Second")).is_ok());
        assert!(lib.resolve(&request("M", "Spool")).is_ok());
        lib.add_json(
            r#"{"type":"filament","name":"Special","alias":"PETG","compatible_printers":["M"]}"#,
        )
        .unwrap();
        assert!(lib.resolve(&request("M", "Spool")).is_err());
    }
}
