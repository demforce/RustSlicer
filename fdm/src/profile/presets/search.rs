//! Mesh-independent checks for a fresh preset selection, shared by the desktop
//! and the line-oriented preset checker. Never change the current project.
use super::{FILAMENT, MACHINE, PROCESS, PresetLibrary, Profile, list, selectable, string};
use crate::{
    job::{Process, Settings},
    slice::Volume,
    walls::WallSettings,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub struct ProfileCheck {
    pub tool: Option<super::Tool>,
    pub nozzle: f64,
    pub height: f64,
    pub plate: &'static str,
    pub colour: Option<String>,
    pub inactive: Vec<String>,
    pub warnings: Vec<String>,
    pub incompatible: bool,
    pub assignments: Vec<(&'static str, u32, u32)>,
}

impl Profile {
    /// Apply to a fresh simulator with the standard preset inspector defaults.
    /// This does not check the model, physical printer or unimplemented keys.
    pub fn check(&self) -> Result<ProfileCheck, String> {
        let mut settings = Settings {
            volume: Volume {
                x: 220.,
                y: 220.,
                z: 250.,
            },
            position: [0., 0.],
            height: 0.2,
            width: 0.4,
        };
        let mut walls = WallSettings::default();
        let (motion, inactive) = self.apply(&mut settings, &mut Process::default(), &mut walls)?;
        Ok(ProfileCheck {
            tool: motion.details.tool,
            nozzle: walls.nozzle,
            height: settings.height,
            plate: motion.temperature.plate.name(),
            colour: motion.details.colour().map(str::to_owned),
            inactive,
            warnings: motion.details.preset_warnings().to_vec(),
            incompatible: motion.details.incompatible,
            assignments: motion.details.filament_assignments().collect(),
        })
    }
}

#[derive(Debug)]
pub struct PresetMatch {
    pub name: String,
    /// When present, this explicit material variant is part of the suggestion.
    pub filament: Option<String>,
    pub nozzle: f64,
    pub height: f64,
    pub inactive: usize,
    pub warnings: Vec<String>,
}

const IDS: [(&str, &str); 3] = [
    (MACHINE, "printer_settings_id"),
    (PROCESS, "print_settings_id"),
    (FILAMENT, "filament_settings_id"),
];

type Variants<'a> = BTreeMap<String, Vec<&'a str>>;

impl PresetLibrary {
    // Look up by identity, not by substrings of marketing names. Build this
    // index at most once per search, only if a default is incompatible.
    pub(super) fn materials_by_id(&self) -> Variants<'_> {
        let mut variants = Variants::new();
        for name in self.local_names(FILAMENT) {
            if let Ok(row) = self.resolved(FILAMENT, name)
                && let Ok(id) = string(&row, "filament_id")
                && !id.is_empty()
            {
                variants.entry(id.to_owned()).or_default().push(name);
            }
        }
        variants
    }

    pub(super) fn same_material(
        &self,
        pick: &Profile,
        default: &Profile,
        variants: &Variants<'_>,
    ) -> Option<(String, ProfileCheck, Profile)> {
        let id = string(&default.0, "filament_ids").ok()?;
        let material = string(&default.0, "filament_type").ok()?;
        if material.is_empty() {
            return None;
        }
        let mut alternative = pick.clone();
        for &name in variants.get(id)? {
            alternative.put("filament_settings_id", name);
            if let Ok(row) = self.resolve(&alternative)
                && string(&row.0, "filament_type").is_ok_and(|t| t == material)
                && string(&row.0, "filament_ids").is_ok_and(|i| i == id)
                && let Ok(report) = row.check()
                && !report.incompatible
                && report.warnings.is_empty()
            {
                return Some((name.into(), report, row));
            }
        }
        None
    }

    /// Opt-in machine selection for a named process. Require an explicit
    /// compatibility rule and retain the ordering from the manual search.
    pub fn auto_printer(&self, selection: &Profile) -> Result<PresetMatch, String> {
        if !string(&selection.0, "printer_settings_id")?.is_empty() {
            return Err("Stampante già selezionata.".into());
        }
        let id = string(&selection.0, "print_settings_id")?;
        if id.is_empty() {
            return Err("Scegli un processo per la selezione automatica.".into());
        }
        let process = self.resolved(PROCESS, id)?;
        if list(&process, "compatible_printers")?.is_empty()
            && string(&process, "compatible_printers_condition")?
                .trim()
                .is_empty()
        {
            return Err("Il processo non indica stampanti compatibili.".into());
        }
        self.suggest(MACHINE, selection)?
            .into_iter()
            .find(|row| row.warnings.is_empty())
            .ok_or_else(|| "Nessuna stampante compatibile verificata per il processo.".into())
    }

    /// Replace one selector at a time. Explicit dependencies on the other two
    /// selectors must be respected, including any inherited printer lists.
    pub fn suggest(&self, kind: &str, selection: &Profile) -> Result<Vec<PresetMatch>, String> {
        let key = if kind == "combination" {
            ""
        } else {
            IDS.into_iter()
                .find(|&(group, _)| group == kind)
                .ok_or("Cerca machine, process, filament o combination.")?
                .1
        };
        if selection
            .0
            .keys()
            .any(|k| k != "filament_map" && !IDS.iter().any(|(_, id)| k == id))
        {
            return Err(
                "Per la ricerca indica solo i nomi dei preset e l’eventuale estrusore.".into(),
            );
        }
        let mut pick = Profile::default();
        let mut constraints = Vec::new();
        for (group, id) in IDS {
            let name = string(&selection.0, id)?;
            if group == kind || name.is_empty() {
                continue;
            }
            let name = self.current(group, name)?;
            if !selectable(self.find(group, name)?) {
                return Err(format!("Preset {group} non selezionabile: {name}"));
            }
            let fixed = self.resolved(group, name)?;
            if kind == MACHINE {
                let allowed = list(&fixed, "compatible_printers")?;
                if !allowed.is_empty() {
                    constraints.push(
                        allowed
                            .into_iter()
                            .map(str::to_owned)
                            .collect::<BTreeSet<_>>(),
                    );
                }
            }
            pick.put(id, name);
        }
        if kind == MACHINE && pick.0.is_empty() {
            return Err("Scegli un processo o un filamento per cercare le stampanti.".into());
        }
        if kind != MACHINE && !pick.0.contains_key("printer_settings_id") {
            return Err("Scegli prima una stampante.".into());
        }
        if let Some(map) = selection.0.get("filament_map") {
            if !matches!(selection.assigned_tool(), Some(1..=10)) {
                return Err("filament_map: scegli un solo estrusore da 1 a 10.".into());
            }
            pick.0.insert("filament_map".into(), map.clone());
        }
        if kind == "combination" {
            return self.combinations(&pick);
        }
        let mut variants = None;
        let mut matches = Vec::new();
        for name in self.names(kind) {
            // Check inexpensive name constraints before expanding defaults and
            // running validation. Orca also accepts a user printer's direct parent.
            if !constraints.is_empty() {
                let row = self.find(MACHINE, name)?;
                let parent = self
                    .current(MACHINE, string(row, "inherits").unwrap_or(""))
                    .unwrap_or("");
                let system = string(row, "from")
                    .unwrap_or("")
                    .eq_ignore_ascii_case("system");
                if constraints.iter().any(|set| {
                    !set.contains(name) && (system || parent.is_empty() || !set.contains(parent))
                }) {
                    continue;
                }
            }
            pick.put(key, name);
            let Ok(candidate) = self.resolve(&pick) else {
                continue;
            };
            let Ok(mut report) = candidate.check() else {
                continue;
            };
            let mut filament = None;
            if report.incompatible {
                if kind != MACHINE
                    || pick.0.contains_key("filament_settings_id")
                    || !candidate.0.contains_key("filament_ids")
                {
                    continue;
                }
                let index = variants.get_or_insert_with(|| self.materials_by_id());
                let Some((name, checked, _)) = self.same_material(&pick, &candidate, index) else {
                    continue;
                };
                filament = Some(name);
                report = checked;
            }
            if string(&candidate.0, "print_settings_id")?.is_empty()
                && (!list(&candidate.0, "compatible_prints")?.is_empty()
                    || list(&candidate.0, "compatible_process_expression_group")?
                        .iter()
                        .any(|v| !v.is_empty()))
            {
                report
                    .warnings
                    .push("Scegli un processo per verificare il filamento.".into());
            }
            matches.push(PresetMatch {
                name: name.into(),
                filament,
                nozzle: report.nozzle,
                height: report.height,
                warnings: report.warnings,
                inactive: report.inactive.len(),
            });
        }
        // A stable sort keeps vendor entries first and each catalogue alphabetical.
        matches.sort_by_key(|row| (row.warnings.len(), row.filament.is_some()));
        Ok(matches)
    }
}

// Process and material are constraints when supplied. Offer at most one
// warning-free pair per process, without changing any saved preferences.
impl PresetLibrary {
    fn combinations(&self, pick: &Profile) -> Result<Vec<PresetMatch>, String> {
        let printer = string(&pick.0, "printer_settings_id")?;
        let machine = self.resolved(MACHINE, printer)?;
        if let Some(id) = pick.assigned_tool() {
            if id > self.tool_count(printer)? {
                return Err("filament_map: estrusore assente sulla stampante.".into());
            }
        } else if self.tool_count(printer)? > 1 {
            return Err("Scegli un estrusore per cercare le combinazioni.".into());
        }
        let process = string(&pick.0, "print_settings_id")?;
        let material = string(&pick.0, "filament_settings_id")?;
        let preferred = string(&machine, "default_print_profile")?;
        let default = list(&machine, "default_filament_profile")?
            .first()
            .copied()
            .unwrap_or("");
        let original = self.resolved(FILAMENT, default).unwrap_or_default();
        let kind = string(&original, "filament_type").unwrap_or("");
        let id = string(&original, "filament_id").unwrap_or("");
        let mut choices = Vec::new();
        let mut support_overrides = false;
        let index = self.filament_index();
        let parent = string(&machine, "inherits")?;
        let system = string(&machine, "from")?.eq_ignore_ascii_case("system");
        for (name, row) in &index.rows {
            if !material.is_empty() && name != material {
                continue;
            }
            if row.printers.is_empty() {
                if row.shared && index.excluded(&row.family, printer, parent) {
                    continue;
                }
            } else if !row.printers.contains(printer)
                && (system || parent.is_empty() || !row.printers.contains(parent))
            {
                continue;
            }
            let same_type = !kind.is_empty() && row.kind == kind;
            let same_id = same_type && !id.is_empty() && row.id == id;
            let rank = (
                name != default,
                !same_id,
                !same_type,
                row.shared,
                row.family != "Generic PLA",
                !row.family.starts_with("Generic "),
                name.as_str(),
            );
            support_overrides |= row.support_override;
            choices.push((rank, name.as_str(), &row.processes));
        }
        choices.sort_by_key(|(rank, _, _)| *rank);
        let mut result = Vec::new();
        let mut request = pick.clone();
        let mut remaining = 32768;
        for name in self
            .names(PROCESS)
            .filter(|n| process.is_empty() || *n == process)
        {
            let Ok(row) = self.resolved(PROCESS, name) else {
                continue;
            };
            if !matches!(
                self.preference_conflict(&machine, printer, name, Some(&row)),
                Ok(None)
            ) {
                continue;
            }
            // A missing second support material is independent of every
            // candidate spool unless a later preset actually overrides it.
            if !support_overrides
                && super::super::assignments::SUPPORT.iter().any(|&k| {
                    machine
                        .get(k)
                        .or_else(|| row.get(k))
                        .is_some_and(super::super::assignments::missing_support_slot)
                })
            {
                continue;
            }
            request.put("print_settings_id", name);
            for (_, filament, allowed) in &choices {
                if !allowed.is_empty() && !allowed.contains(name) {
                    continue;
                }
                if remaining == 0 {
                    return Err("Troppe combinazioni. Scegli un processo o un filamento per restringere la ricerca.".into());
                }
                remaining -= 1;
                request.put("filament_settings_id", filament);
                if let Ok(candidate) = self.resolve(&request)
                    && let Ok(report) = candidate.check()
                    && !report.incompatible
                    && report.warnings.is_empty()
                {
                    result.push(PresetMatch {
                        name: name.into(),
                        filament: Some((*filament).into()),
                        nozzle: report.nozzle,
                        height: report.height,
                        warnings: report.warnings,
                        inactive: report.inactive.len(),
                    });
                    break;
                }
            }
        }
        result.sort_by_key(|r| r.name != preferred);
        Ok(result)
    }
}
