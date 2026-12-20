//! Compose named Orca presets offline. A name is a key, never a file path.
use super::{Motion, Profile, details};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
mod columns;
mod condition;
mod formats;
mod history;
mod project;
pub(super) use project::same as same_option;
mod search;
mod shared;
mod tools;
mod vendor;
pub use search::{PresetMatch, ProfileCheck};
pub use tools::Tool;

type Values = Map<String, Value>;
const MACHINE: &str = "machine";
const PROCESS: &str = "process";
const FILAMENT: &str = "filament";

pub fn supports(key: &str) -> bool {
    super::assignments::supports(key)
        || matches!(
            key,
            "preset_names"
                | "preset_name"
                | "upward_compatible_machine"
                | "different_settings_to_system"
                | "filament_printable"
                | "filament_extruder_compatibility"
                | "filament_map"
                | "filament_map_mode"
                | "physical_extruder_map"
                | "filament_self_index"
                | "filament_volume_map"
                | "filament_nozzle_map"
                | "filament_colour_type"
                | "filament_multi_colour"
                | "bed_temperature_formula"
                | "printer_variant"
                | "fan_direction"
                | "support_cooling_filter"
                | "cooling_filter_enabled"
                | "support_multi_bed_types"
                | "single_extruder_multi_material"
                | "filament_dev_value_count"
                | "extruder_type"
                | "extruder_variant_list"
                | "printer_extruder_id"
                | "print_extruder_id"
                | "filament_extruder_variant"
                | "print_extruder_variant"
                | "printer_extruder_variant"
                | "printer_technology"
                | "default_print_profile"
                | "default_filament_profile"
                | "default_bed_type"
                | "default_nozzle_volume_type"
                | "default_filament_colour"
                | "inherits"
                | "inherits_group"
                | "print_compatible_printers"
                | "compatible_printers"
                | "compatible_prints"
                | "compatible_printers_condition"
                | "compatible_prints_condition"
                | "compatible_machine_expression_group"
                | "compatible_process_expression_group"
        )
}

fn string<'a>(map: &'a Values, key: &str) -> Result<&'a str, String> {
    let Some(value) = map.get(key) else {
        return Ok("");
    };
    let text = match value {
        Value::Array(values) if values.is_empty() => Some(""),
        Value::Array(values) if values.len() == 1 => values[0].as_str(),
        _ => value.as_str(),
    };
    text.filter(|s| s.len() <= 4096 && !s.chars().any(char::is_control))
        .ok_or_else(|| format!("{key}: serve una sola stringa valida."))
}

fn list<'a>(map: &'a Values, key: &str) -> Result<Vec<&'a str>, String> {
    let Some(value) = map.get(key) else {
        return Ok(vec![]);
    };
    let values = value
        .as_array()
        .map_or_else(|| std::slice::from_ref(value), Vec::as_slice);
    if values.len() > 4096 {
        return Err(format!("Troppi valori per {key}."));
    }
    values
        .iter()
        .map(|v| {
            v.as_str()
                .filter(|s| s.len() <= 4096 && !s.chars().any(char::is_control))
                .ok_or_else(|| format!("Stringa non valida in {key}."))
        })
        .collect()
}

#[derive(Default, Debug, Clone)]
pub struct PresetLibrary {
    groups: BTreeMap<String, BTreeMap<String, Values>>,
    filament_base: Option<Box<Self>>,
    show_shared: bool,
    filament_index: std::sync::OnceLock<shared::Index>,
    history: history::History,
    model_plates: BTreeMap<String, crate::temperature::Plate>,
    bed_files: BTreeMap<String, [Option<std::path::PathBuf>; 2]>,
}

fn selectable(v: &Values) -> bool {
    !matches!(v.get("instantiation"), Some(Value::Bool(false)))
        && v.get("instantiation").and_then(Value::as_str) != Some("false")
}

impl PresetLibrary {
    /// Default selection for the bundled Bambu Lab A1 library.
    pub const A1_STANDARD: &'static str = "Bambu Lab A1 0.4 nozzle";

    /// OrcaSlicer v2.5.4 resources/profiles/BBL (AGPL-3.0).
    /// Includes the A1 machines, their process and filament profiles
    /// and the ancestors needed to resolve them without a local install.
    pub fn bambu_a1() -> Result<Self, String> {
        Self::from_json(include_str!("presets/a1.json"))
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let mut result = Self::default();
        result.add_json(text)?;
        Ok(result)
    }

    /// Register one Orca JSON document or a local list of documents atomically.
    pub fn add_json(&mut self, text: &str) -> Result<(), String> {
        let raw: Value = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text))
            .map_err(|e| e.to_string())?;
        let items = match raw {
            Value::Array(a) => a,
            v => vec![v],
        };
        self.add_items(items)
    }

    fn add_items(&mut self, items: Vec<Value>) -> Result<(), String> {
        let mut additions = Self::default();
        for row in items {
            let Value::Object(mut map) = row else {
                return Err("Preset JSON non valido.".into());
            };
            formats::normalize(&mut map);
            legacy(&mut map);
            let kind = string(&map, "type")?.to_owned();
            let name = string(&map, "name")?.to_owned();
            if !matches!(kind.as_str(), MACHINE | PROCESS | FILAMENT) || name.trim().is_empty() {
                return Err(
                    "Indica name e type (machine, process o filament) in ciascun preset.".into(),
                );
            }
            if self
                .groups
                .get(&kind)
                .is_some_and(|group| group.contains_key(&name))
                || additions
                    .groups
                    .entry(kind.clone())
                    .or_default()
                    .insert(name.clone(), Profile::canonical(map).0)
                    .is_some()
            {
                return Err(format!("Preset {kind} duplicato: {name}"));
            }
        }
        self.filament_index.take();
        for (kind, values) in additions.groups {
            self.index_names(&kind, &values);
            self.groups.entry(kind).or_default().extend(values);
        }
        Ok(())
    }

    fn local_names<'a>(&'a self, kind: &str) -> impl Iterator<Item = &'a str> {
        self.groups
            .get(kind)
            .into_iter()
            .flatten()
            .filter(|(_, v)| selectable(v))
            .map(|(name, _)| name.as_str())
    }

    fn scope(&self, kind: &str, name: &str) -> &Self {
        if kind == FILAMENT
            && !self
                .groups
                .get(kind)
                .is_some_and(|group| group.contains_key(name))
        {
            return self.filament_base.as_deref().unwrap_or(self);
        }
        self
    }

    fn find(&self, kind: &str, name: &str) -> Result<&Values, String> {
        self.scope(kind, name)
            .groups
            .get(kind)
            .and_then(|group| group.get(name))
            .ok_or_else(|| format!("Preset {kind} mancante: {name}"))
    }

    fn expand<'a>(
        &'a self,
        kind: &str,
        name: &'a str,
        stack: &mut Vec<&'a str>,
        budget: &mut usize,
        out: &mut Values,
    ) -> Result<(), String> {
        // Once inheritance enters OrcaFilamentLibrary it must stay there,
        // even if a vendor supplies a different preset with the same base name.
        let name = self.current(kind, name)?;
        let scope = self.scope(kind, name);
        if !std::ptr::eq(scope, self) {
            return scope.expand(kind, name, &mut Vec::new(), budget, out);
        }
        if stack.contains(&name) {
            return Err(format!(
                "Ciclo nei preset {kind}: {} → {name}",
                stack.join(" → ")
            ));
        }
        if stack.len() >= 64 || *budget == 0 {
            return Err(format!("Catena di preset troppo estesa: {name}"));
        }
        *budget -= 1;
        stack.push(name);
        let row = self.find(kind, name)?;
        let parent = string(row, "inherits")?;
        if !parent.is_empty() {
            self.expand(kind, parent, stack, budget, out)?
        }
        for included in list(row, "include")? {
            self.expand(kind, included, stack, budget, out)?;
        }
        for (k, v) in row {
            if !matches!(
                k.as_str(),
                "type"
                    | "name"
                    | "version"
                    | "from_version"
                    | "setting_id"
                    | "instantiation"
                    | "include"
                    | "inherits"
                    | "from"
                    | "description"
                    | "alias"
                    | "renamed_from"
            ) {
                out.insert(k.clone(), v.clone());
            }
        }
        stack.pop();
        Ok(())
    }

    fn resolved(&self, kind: &str, name: &str) -> Result<Values, String> {
        let mut out = Values::new();
        if !name.is_empty() {
            let name = self.current(kind, name)?;
            self.expand(kind, name, &mut Vec::new(), &mut 512, &mut out)?;
            if kind == MACHINE {
                self.expand_preferences(&mut out)?;
                // Consult the resolved model after inheritance. The project
                // can still override the machine default or select a plate.
                if matches!(string(&out, "default_bed_type")?, "" | "0")
                    && let Some(plate) = self.model_plates.get(string(&out, "printer_model")?)
                {
                    out.insert("default_bed_type".into(), json!(plate.name()));
                }
            }
            self.migrate_references(&mut out)?;
            let row = self.find(kind, name)?;
            out.insert(
                "inherits".into(),
                json!(self.current(kind, string(row, "inherits")?)?),
            );
            // Orca system processes start from PrintConfig defaults, even
            // when the vendor omits this field from all of the ancestors.
            // A standalone partial profile still keeps the exact STL top.
            if kind == PROCESS && string(row, "from")?.eq_ignore_ascii_case("system") {
                out.entry("precise_z_height").or_insert_with(|| json!("0"));
            }
            if kind == MACHINE && string(row, "from")?.eq_ignore_ascii_case("system") {
                out.insert("from".into(), json!("system"));
            }
        }
        Ok(out)
    }

    fn machine(&self, selection: &Values) -> Result<String, String> {
        let id = string(selection, "printer_settings_id")?;
        let model = string(selection, "printer_model")?;
        let variant = string(selection, "printer_variant")?;
        let aliases = project::associations(selection)?;
        if !id.is_empty() || (model.is_empty() && variant.is_empty() && aliases.is_empty()) {
            return Ok(id.to_owned());
        }
        let mut candidate = None;
        for name in self.names(MACHINE) {
            if !aliases.is_empty() && !aliases.contains(name) {
                continue;
            }
            let Ok(values) = self.resolved(MACHINE, name) else {
                continue;
            };
            if (model.is_empty() || string(&values, "printer_model")? == model)
                && (variant.is_empty() || string(&values, "printer_variant")? == variant)
            {
                if candidate.is_some() {
                    return Err(
                        "Più stampanti corrispondenti. Specifica printer_settings_id.".into(),
                    );
                }
                candidate = Some(name.to_owned())
            }
        }
        candidate.ok_or_else(|| format!("Stampante non trovata: {model} {variant}"))
    }

    /// Resolve machine defaults first. The project keeps final precedence.
    pub fn resolve(&self, selection: &Profile) -> Result<Profile, String> {
        let mut selected = selection.0.clone();
        self.migrate_references(&mut selected)?;
        let overrides = &selected;
        let printer = self.machine(overrides)?;
        let mut machine = self.resolved(MACHINE, &printer)?;
        normalize_machine(&mut machine);
        let select = |key, default| {
            let id = string(overrides, key)?;
            if !id.is_empty() {
                return Ok(id.to_owned());
            }
            let source = if overrides.contains_key(default) {
                overrides
            } else {
                &machine
            };
            if default == "default_filament_profile" {
                // PresetBundle uses the first preference for the first filament.
                return Ok(list(source, default)?
                    .first()
                    .copied()
                    .unwrap_or("")
                    .to_owned());
            }
            string(source, default).map(str::to_owned)
        };
        let print = select("print_settings_id", "default_print_profile")?;
        let material = select("filament_settings_id", "default_filament_profile")?;
        if printer.is_empty() && print.is_empty() && material.is_empty() {
            return Err("Seleziona un preset per nome o modello.".into());
        }
        let process = self.resolved(PROCESS, &print);
        // Only replace an implicit preference. Explicit requests, broken
        // parents and malformed presets must stay visible to the caller.
        if !printer.is_empty()
            && !print.is_empty()
            && string(overrides, "print_settings_id")?.is_empty()
            && !overrides.contains_key("default_print_profile")
            && let Some(reason) =
                self.preference_conflict(&machine, &printer, &print, process.as_ref().ok())?
            && let Some(candidate) = self.compatible_default(&selected, &printer, &print, reason)
        {
            return Ok(candidate);
        }
        let mut process = process?;
        let mut filament = self.resolved(FILAMENT, &material)?;
        self.check_shared(&printer, &machine, &material, &filament)?;
        formats::single_material(&mut filament);
        // Preset::normalize resizes non-variant filament vectors to the
        // physical filament count. Some BBL presets duplicate this setting
        // per variant even though Orca keeps only the first entry.
        for key in ["slow_down_min_speed", "filament_flush_temp_fast"] {
            if let Some(Value::Array(v)) = filament.get_mut(key) {
                v.truncate(1);
            }
        }
        // Some unlabelled process presets repeat identical values for
        // drive variants. A single physical drive needs only one copy.
        if !process.contains_key("print_extruder_variant")
            && !process.contains_key("print_extruder_id")
        {
            for &key in columns::PROCESS {
                if let Some(Value::Array(rows)) = process.get_mut(key)
                    && rows.len() > 1
                    && rows.iter().all(|v| v == &rows[0])
                {
                    rows.truncate(1);
                }
            }
        }
        let mut groups = Values::new();
        // PresetBundle::full_config stores one entry per process, filament and printer.
        for (src, dst, rows) in [
            (
                "inherits",
                "inherits_group",
                vec![&process, &filament, &machine],
            ),
            (
                "compatible_printers_condition",
                "compatible_machine_expression_group",
                vec![&process, &filament],
            ),
            (
                "compatible_prints_condition",
                "compatible_process_expression_group",
                vec![&filament],
            ),
        ] {
            let fields = rows
                .into_iter()
                .map(|r| string(r, src))
                .collect::<Result<Vec<_>, _>>()?;
            if fields.iter().any(|s| !s.is_empty()) {
                groups.insert(dst.into(), json!(fields));
            }
        }
        for row in [&mut process, &mut filament, &mut machine] {
            for key in [
                "inherits",
                "compatible_printers_condition",
                "compatible_prints_condition",
            ] {
                row.remove(key);
            }
        }
        if let Some(v) = process.remove("compatible_printers") {
            groups.insert("print_compatible_printers".into(), v);
        }
        if let Some(id) = filament.remove("filament_id") {
            filament.insert("filament_ids".into(), json!([id]));
        }
        process.extend(filament);
        process.extend(machine);
        process.extend(groups);
        self.record_changes([&print, &material, &printer], &mut process, overrides)?;
        for (k, v) in [
            ("printer_settings_id", printer),
            ("print_settings_id", print),
            ("filament_settings_id", material),
        ] {
            if !v.is_empty() {
                process.insert(
                    k.into(),
                    if k == "filament_settings_id" {
                        json!([v])
                    } else {
                        json!(v)
                    },
                );
            }
        }
        process.extend(selected);
        Ok(Profile(process, None))
    }
}

impl Profile {
    pub(super) fn check_presets(
        &self,
        motion: &mut Motion,
        nozzle: f64,
        height: f64,
        inactive: &mut Vec<String>,
    ) -> Result<(), String> {
        use crate::temperature::Plate;
        let values = &self.0;
        let mut warnings: Vec<String> = self.1.iter().cloned().collect();
        if let Err(message) = crate::job::validate_nozzle(height, motion.first_height, nozzle) {
            if values.contains_key("nozzle_diameter")
                || !string(values, "printer_settings_id")?.is_empty()
                || string(values, "print_settings_id")?.is_empty()
            {
                return Err(message);
            }
            warnings.push(message);
        }
        if let Some(plan) = motion.bed.head_plan() {
            warnings.extend(plan.warnings.iter().cloned());
        }
        if values.keys().any(|k| super::integrations::supports(k)) {
            self.integrations()?.warnings(&mut warnings);
        }
        if !values.keys().any(|k| supports(k)) {
            motion.details.set_preset_warnings(warnings);
            return Ok(());
        }
        project::validate(values, &mut warnings)?;
        motion.details.assign_materials(values, &mut warnings)?;
        motion.details.check_tool(&mut warnings)?;
        // Orca stores the boundaries of joined drying vectors only in a
        // project. A damaged count must never move a value to another slot.
        let mut seen = std::collections::BTreeSet::new();
        for entry in list(values, "filament_dev_value_count")? {
            let Some((name, count)) = entry.split_once(':') else {
                return Err("filament_dev_value_count non valido.".into());
            };
            if !details::field(name).is_some_and(|field| field.device()) || !seen.insert(name) {
                return Err(format!("Indice di essiccazione non valido: {name}"));
            }
            let expected = count
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=256).contains(n))
                .ok_or_else(|| format!("{name}: serve il conteggio per un solo filamento."))?;
            let actual = values
                .get(name)
                .and_then(Value::as_array)
                .map_or(1, |a| a.len().max(1));
            if actual != expected {
                warnings.push(format!(
                    "{name}: attesi {expected} valori, trovati {actual}."
                ));
            }
        }
        if !values.contains_key("curr_bed_type") {
            let name = string(values, "default_bed_type")?;
            if !name.is_empty() && name != "0" {
                motion.temperature.plate =
                    Plate::from_default(name).ok_or("default_bed_type non valido.")?;
            }
        }
        for (src, dst) in [
            ("default_filament_colour", "filament_colour"),
            ("default_nozzle_volume_type", "nozzle_volume_type"),
        ] {
            if !values.contains_key(dst)
                && let Some(v) = values.get(src)
                && !matches!(string(values, src)?, "" | "\"\"")
            {
                details::field(dst).unwrap().set(&mut motion.details, v)?;
            }
        }
        if !string(values, "inherits")?.is_empty() {
            inactive.push("inherits".into());
            warnings.push("Preset base non risolto. Carica anche la libreria dei preset.".into());
        }
        let parents = list(values, "inherits_group")?;
        let expressions = list(values, "compatible_machine_expression_group")?;
        let processes = list(values, "compatible_process_expression_group")?;
        if (!parents.is_empty() && parents.len() != 3)
            || expressions.len() > 3
            || processes.len() > 1
        {
            return Err("Gruppi di preset non validi per un solo filamento.".into());
        }
        let parent = parents.get(2).copied().unwrap_or("");
        let parent = if values
            .get("from")
            .and_then(Value::as_str)
            .is_some_and(|s| s.eq_ignore_ascii_case("system"))
        {
            ""
        } else {
            parent
        };
        let machine = string(values, "printer_settings_id")?;
        let print = string(values, "print_settings_id")?;
        let by_printer = string(values, "compatible_printers_condition")?;
        let by_print = string(values, "compatible_prints_condition")?;
        let process_only = values.get("type").and_then(Value::as_str) == Some(PROCESS);
        for (key, target, alias, condition, owner, field) in [
            (
                "print_compatible_printers",
                machine,
                parent,
                expressions.first().copied().unwrap_or(""),
                "Processo",
                "compatible_machine_expression_group",
            ),
            (
                "compatible_printers",
                machine,
                parent,
                if values.contains_key("compatible_printers_condition") {
                    by_printer
                } else {
                    expressions.get(1).copied().unwrap_or("")
                },
                if process_only {
                    "Processo"
                } else {
                    "Filamento"
                },
                if values.contains_key("compatible_printers_condition") {
                    "compatible_printers_condition"
                } else {
                    "compatible_machine_expression_group"
                },
            ),
            (
                "compatible_prints",
                print,
                "",
                if values.contains_key("compatible_prints_condition") {
                    by_print
                } else {
                    processes.first().copied().unwrap_or("")
                },
                "Filamento",
                if values.contains_key("compatible_prints_condition") {
                    "compatible_prints_condition"
                } else {
                    "compatible_process_expression_group"
                },
            ),
        ] {
            let allowed = list(values, key)?;
            let ok = if !allowed.is_empty() {
                target.is_empty()
                    || allowed.contains(&target)
                    || (!alias.is_empty() && allowed.contains(&alias))
            } else if !condition.is_empty() {
                match condition::evaluate(
                    condition,
                    values,
                    nozzle,
                    height,
                    motion
                        .details
                        .tool
                        .as_ref()
                        .map_or_else(|| std::slice::from_ref(&nozzle), Tool::diameters),
                ) {
                    Some(v) => v,
                    None => {
                        if !inactive.iter().any(|k| k == field) {
                            inactive.push(field.into());
                        }
                        warnings.push(format!("{owner}: condizione non verificabile in {field}."));
                        continue;
                    }
                }
            } else {
                true
            };
            if !ok {
                motion.details.incompatible = true;
                warnings.push(format!(
                    "{owner} non compatibile con {} ({key}).",
                    if target.is_empty() {
                        "il profilo attivo"
                    } else {
                        target
                    }
                ));
            }
        }
        motion.details.set_preset_warnings(warnings);
        Ok(())
    }
}

// Apply the single-nozzle subset of Preset::normalize after inheritance.
// Never collapse an actual array of two or more nozzle diameters.
fn normalize_machine(machine: &mut Values) {
    formats::single_machine(machine);
    if matches!(machine.get("nozzle_diameter"),Some(Value::Array(v)) if v.len()!=1) {
        return;
    }
    if matches!(machine.get("extruder_printable_height"),Some(Value::Array(v)) if v.is_empty()) {
        machine.insert("extruder_printable_height".into(), json!([0]));
    }
    for key in ["min_layer_height", "max_layer_height"] {
        if let Some(Value::Array(v)) = machine.get_mut(key)
            && v.len() > 1
            && v.iter().all(|n| n == &v[0])
        {
            v.truncate(1);
        }
    }
    // Some vendor presets encode a disabled probe grid with three zero pairs.
    // Avoid inventing a usable probe area or dropping a real margin.
    let grid = ["bed_mesh_min", "bed_mesh_max", "bed_mesh_probe_distance"];
    if grid.iter().all(|&key| {
        matches!(
            machine.get(key).and_then(Value::as_str),
            Some("0,0" | "0x0")
        )
    }) && machine
        .get("adaptive_bed_mesh_margin")
        .is_none_or(|v| v == "0" || v == 0)
    {
        for key in grid.into_iter().chain(["adaptive_bed_mesh_margin"]) {
            machine.remove(key);
        }
    }
}

fn requested_variant(values: &Values) -> Result<(&str, bool, String), String> {
    let drive = match string(values, "extruder_type")? {
        "" => "Direct Drive",
        v => v,
    };
    let volume = match string(values, "nozzle_volume_type")? {
        "" => string(values, "default_nozzle_volume_type")?,
        v => v,
    };
    let hybrid = volume == "Hybrid";
    let volume = match volume {
        "" | "Hybrid" => "Standard",
        v => v,
    };
    let requested = format!("{drive} {volume}");
    Ok((drive, hybrid, requested))
}
// A multi-column profile can still describe a single physical tool. The
// three presets can list the same nozzle variants in different orders.
fn variant_index(values: &Values, group: &str, requested: &str) -> Result<Option<usize>, String> {
    let key = format!("{group}_extruder_variant");
    let mut variants = list(values, &key)?;
    if group == "printer" && variants.is_empty() {
        variants = string(values, "extruder_variant_list")?
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
    }
    let id_key = if group == "filament" {
        "filament_self_index".to_owned()
    } else {
        format!("{group}_extruder_id")
    };
    let ids = values.get(&id_key);
    let mut matches = Vec::new();
    if let Some(data) = ids {
        for id in data
            .as_array()
            .map_or_else(|| std::slice::from_ref(data), Vec::as_slice)
        {
            let id = id
                .as_u64()
                .or_else(|| id.as_str()?.parse().ok())
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("{id_key} non valido."))?;
            matches.push(id == 1);
        }
    }
    if variants.is_empty() {
        return Ok(None);
    }
    if group == "filament"
        && (matches.iter().any(|ok| !*ok) || matches.len() > 1 && matches.len() != variants.len())
    {
        return Err("filament_self_index: servono varianti dello stesso filamento.".into());
    }
    let can_use = |i: usize| matches.len() < variants.len() || matches[i];
    variants
        .iter()
        .enumerate()
        .find(|(i, name)| can_use(*i) && **name == requested)
        .map(|(i, _)| i)
        .or_else(|| (0..variants.len()).find(|&i| can_use(i)))
        .map(Some)
        .ok_or_else(|| format!("{id_key}: manca l’estrusore 1."))
}

fn select(values: &mut Values, keys: &[&str], index: usize, stride: usize) -> Result<(), String> {
    for &key in keys {
        let Some(Value::Array(rows)) = values.get_mut(key) else {
            continue;
        };
        if rows.len() <= stride {
            continue;
        }
        if rows.len() % stride != 0 {
            return Err(format!("{key}: coppia normale/silenziosa incompleta."));
        }
        // A shorter inherited vector repeats its first entry, as in ConfigOptionVector::get_at.
        let start = if index < rows.len() / stride {
            index * stride
        } else {
            0
        };
        *rows = rows[start..start + stride].to_vec();
    }
    Ok(())
}

impl Profile {
    // Geometry is planned once. Only the primary's columns drive it.
    // Preserve the mode rows, bed geometry and physical routing map.
    pub(super) fn project_primary(&self, index: usize) -> Result<Self, String> {
        let mut projected = self.clone();
        let data = &mut projected.0;

        select(
            data,
            &[
                "nozzle_diameter",
                "extruder_offset",
                "extruder_colour",
                "extruder_type",
                "extruder_variant_list",
                "default_nozzle_volume_type",
                "nozzle_volume_type",
                "max_layer_height",
                "min_layer_height",
            ],
            index,
            1,
        )?;
        select(data, columns::PRINTER, index, 1)?;
        select(data, columns::PAIRS, index, 2)?;
        if data.contains_key("printer_extruder_id") {
            data.insert("printer_extruder_id".into(), json!([1]));
        }
        Ok(projected)
    }

    pub(super) fn select_variants(&self) -> Result<Option<Profile>, String> {
        let values = &self.0;
        if ![
            "filament_extruder_variant",
            "print_extruder_variant",
            "printer_extruder_variant",
            "extruder_variant_list",
            "printer_extruder_id",
            "print_extruder_id",
        ]
        .iter()
        .any(|&k| values.contains_key(k))
        {
            return Ok(None);
        }
        let (drive, hybrid, requested) = requested_variant(values)?;
        let mut result = self.clone();
        if let Some(i) = variant_index(values, "printer", &requested)? {
            select(&mut result.0, columns::PRINTER, i, 1)?;
            select(&mut result.0, columns::PAIRS, i, 2)?;
        }
        for (group, keys) in [("print", columns::PROCESS), ("filament", columns::FILAMENT)] {
            let mut choice = requested.clone();
            if group == FILAMENT
                && hybrid
                && let Some(map) = values.get("filament_volume_map")
            {
                let first = map.as_array().and_then(|a| a.first()).unwrap_or(map);
                let kind = match first.as_u64().or_else(|| first.as_str()?.parse().ok()) {
                    Some(0) => "Standard",
                    Some(1) => "High Flow",
                    _ => {
                        return Err(
                            "filament_volume_map: per Hybrid usa Standard (0) o High Flow (1)."
                                .into(),
                        );
                    }
                };
                choice = format!("{drive} {kind}");
            }
            if let Some(i) = variant_index(values, group, &choice)? {
                if group == FILAMENT {
                    select(&mut result.0, &["filament_self_index"], i, 1)?;
                }
                select(&mut result.0, keys, i, 1)?;
            }
        }
        Ok(Some(result))
    }
}

// PrintConfig::handle_legacy removes obsolete percentage overrides before
// applying an individual preset on top of its parent. Keep project edits
// strict and limit the conversion to imported Orca documents.
fn legacy(map: &mut Values) {
    for key in [
        "initial_layer_print_height",
        "initial_layer_speed",
        "internal_solid_infill_speed",
        "top_surface_speed",
        "support_interface_speed",
        "outer_wall_speed",
        "support_object_xy_distance",
    ] {
        if map.get(key).is_some_and(|v| match v {
            Value::String(s) => s.ends_with('%'),
            Value::Array(a) => a.len() == 1 && a[0].as_str().is_some_and(|s| s.ends_with('%')),
            _ => false,
        }) {
            map.remove(key);
        }
    }
    // These are absolute speeds, even in old presets with a trailing %.
    for key in [
        "initial_layer_infill_speed",
        "sparse_infill_speed",
        "support_speed",
        "bridge_speed",
        "ironing_speed",
    ] {
        if let Some(value) = map.get_mut(key) {
            let clean = |item: &mut Value| {
                if let Value::String(s) = item
                    && let Some(n) = s.strip_suffix('%')
                    && n.parse::<f64>().is_ok()
                {
                    s.pop();
                }
            };
            match value {
                Value::Array(a) => a.iter_mut().for_each(clean),
                v => clean(v),
            }
        }
    }
    for key in ["infill_anchor", "infill_anchor_max"] {
        if let Some(Value::String(s)) = map.get_mut(key)
            && let Some(n) = s.strip_suffix("mm").map(str::trim)
            && n.parse::<f64>().is_ok_and(|v| v.is_finite() && v >= 0.)
        {
            *s = n.to_owned();
        }
    }
    normalize_numbers(map);
    if let Some(Value::String(s)) = map.get_mut("small_area_infill_flow_compensation_model")
        && s.contains('"')
    {
        let lines = s
            .split(';')
            .map(|line| {
                if line.trim().starts_with('"') {
                    serde_json::from_str::<String>(line).map(Value::String)
                } else {
                    Ok(Value::String(line.into()))
                }
            })
            .collect::<Result<Vec<_>, _>>();
        if let Ok(rows) = lines {
            map.insert(
                "small_area_infill_flow_compensation_model".into(),
                Value::Array(rows),
            );
        }
    }
}

// ConfigOptionInts reads the integral prefix of old temperature and fan
// entries. Only accept decimal fractions and an optional fan percent sign,
// not arbitrary trailing characters. Never relax hand-edited profiles.
fn normalize_numbers(map: &mut Values) {
    for (key, value) in map.iter_mut() {
        let fan = matches!(
            key.as_str(),
            "complete_print_exhaust_fan_speed"
                | "during_print_exhaust_fan_speed"
                | "overhang_fan_speed"
                | "additional_cooling_fan_speed"
                | "fan_min_speed"
                | "fan_max_speed"
                | "internal_bridge_fan_speed"
                | "support_material_interface_fan_speed"
        );
        let temperature = crate::temperature::Temperature::supports(key)
            && key != "curr_bed_type"
            && !key.contains("control");
        if !fan && !temperature {
            continue;
        }
        let clean = |item: &mut Value| {
            let Value::String(s) = item else { return };
            let text = if fan {
                s.strip_suffix('%').unwrap_or(s)
            } else {
                s
            };
            let digits = match text.split_once('.') {
                Some((n, fraction))
                    if !fraction.is_empty() && fraction.bytes().all(|b| b.is_ascii_digit()) =>
                {
                    n
                }
                _ => text,
            };
            if let Ok(n) = digits.parse::<u16>() {
                *item = Value::String(n.to_string())
            }
        };
        match value {
            Value::Array(a) => a.iter_mut().for_each(clean),
            v => clean(v),
        }
    }
    for &key in columns::PAIRS
        .iter()
        .chain(["machine_min_extruding_rate", "machine_min_travel_rate"].iter())
    {
        let Some(value) = map.get_mut(key) else {
            continue;
        };
        let pair = |s: &str| {
            s.split_once(',').and_then(|(a, b)| {
                let (a, b) = (a.trim(), b.trim());
                [a, b]
                    .iter()
                    .all(|n| n.parse::<f64>().is_ok_and(|v| v.is_finite() && v >= 0.))
                    .then(|| json!([a, b]))
            })
        };
        let normalized = match value {
            Value::String(s) => pair(s),
            Value::Array(a) if a.len() == 2 && a[0] == a[1] => a[0].as_str().and_then(pair),
            Value::Array(a) if a.len() == 3 && a[0] == a[1] && a[0] == a[2] => {
                Some(json!([a[0], a[1]]))
            }
            _ => None,
        };
        if let Some(v) = normalized {
            *value = v
        }
    }
}
