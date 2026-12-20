//! One filament on an explicitly selected logical extruder. Work on a copy:
//! a different assignment must still see every machine and process row.
use super::{Profile, Values, columns, json, list, select};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tool {
    /// All indices here are zero based. Orca's filament_map starts at one.
    pub index: usize,
    pub count: usize,
    pub physical: usize,
    pub printer_row: usize,
    pub process_row: usize,
    diameters: [f64; 10],
    pub(crate) translation: [f64; 2],
}

impl Tool {
    pub fn diameters(&self) -> &[f64] {
        &self.diameters[..self.count]
    }
}

const HARDWARE: &[&str] = &[
    "nozzle_diameter",
    "extruder_offset",
    "extruder_colour",
    "extruder_type",
    "extruder_variant_list",
    "default_nozzle_volume_type",
    "nozzle_volume_type",
    "max_layer_height",
    "min_layer_height",
    "grab_length",
    "extruder_max_nozzle_count",
    "extruder_nozzle_count",
    "extruder_nozzle_volume_type",
];
fn rows(value: &Value) -> &[Value] {
    value
        .as_array()
        .map_or_else(|| std::slice::from_ref(value), Vec::as_slice)
}
fn number(value: &Value) -> Option<usize> {
    value
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .or_else(|| value.as_str()?.parse().ok())
}
fn csv(value: &Value) -> Option<&str> {
    let [item] = rows(value) else { return None };
    item.as_str().filter(|s| s.contains(','))
}
// PrintConfig::extend_extruder_variant and ensure_process_variant_columns.
// A one-column process default is expanded using the machine's ordered
// drive/volume groups. Missing groups repeat the first group.
fn generated_row(data: &Values, index: usize, requested: &str) -> Result<usize, String> {
    let groups = list(data, "extruder_variant_list")?;
    let group = |i: usize| {
        groups
            .get(i)
            .or_else(|| groups.first())
            .copied()
            .unwrap_or("Direct Drive Standard")
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };
    let start = (0..index).map(|i| group(i).count()).sum::<usize>();
    if group(index).next().is_none() {
        return Err(format!(
            "extruder_variant_list: nessuna variante per l’estrusore {}.",
            index + 1
        ));
    }
    Ok(start + group(index).position(|s| s == requested).unwrap_or(0))
}

fn variant_row(
    data: &Values,
    group: &str,
    index: usize,
    count: usize,
    requested: &str,
) -> Result<usize, String> {
    let id_key = format!("{group}_extruder_id");
    let names = list(data, &format!("{group}_extruder_variant"))?;
    let Some(entries) = data.get(&id_key) else {
        if names.is_empty() {
            return generated_row(data, index, requested);
        }
        return match names.len() {
            n if n == count => Ok(index),
            1 => Ok(0),
            _ => Err(format!("{id_key}: ordine delle varianti ambiguo.")),
        };
    };
    let ids = rows(entries);
    if group == "print" && ids.len() == 1 && names.len() == 1 && number(&ids[0]) == Some(1) {
        return generated_row(data, index, requested);
    }
    if ids.len() > 4096 || !names.is_empty() && names.len() != ids.len() {
        return Err(format!("{id_key}: numero di varianti incoerente."));
    }
    let mut first = None;
    let mut exact = None;
    for (i, id) in ids.iter().enumerate() {
        let id = number(id)
            .filter(|n| (1..=count).contains(n))
            .ok_or_else(|| format!("{id_key}: indice non valido."))?;
        if id == index + 1 {
            first.get_or_insert(i);
            if names.get(i) == Some(&requested) {
                exact.get_or_insert(i);
            }
        }
    }
    exact
        .or(first)
        .ok_or_else(|| format!("{id_key}: manca l’estrusore {}.", index + 1))
}

fn reach(data: &mut Values, index: usize) {
    // Unlike ordinary inherited settings, an absent reach/obstacle group
    // must not copy the geometry of the first nozzle.
    for key in [
        "extruder_printable_area",
        "extruder_printable_height",
        "extruder_bed_exclude_volumes",
    ] {
        let Some(v) = data.get(key) else { continue };
        let group = match v {
            Value::String(s) if key == "extruder_printable_area" => {
                s.split('#').nth(index).map(|p| json!(p))
            }
            Value::Array(a)
                if key == "extruder_printable_area"
                    && a.iter().all(|v| {
                        v.as_str()
                            .is_some_and(|s| s.contains('x') && !s.contains(','))
                    }) =>
            {
                (index == 0).then(|| v.clone())
            }
            _ => rows(v).get(index).cloned(),
        };
        if let Some(g) = group {
            data.insert(key.into(), g);
        } else {
            data.remove(key);
        }
    }
}

fn translation(data: &Values, index: usize, count: usize) -> Result<[f64; 2], String> {
    if data.get("bed_exclude_volume_mode").and_then(Value::as_str) != Some("toolhead_offset")
        || data
            .get("bed_exclude_volumes")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
    {
        return Ok([0.; 2]);
    }
    let master = match data.get("master_extruder_id") {
        Some(v) => {
            number(v)
                .filter(|i| (1..=count).contains(i))
                .ok_or("master_extruder_id non valido.")?
                - 1
        }
        None => 0,
    };
    let offsets = list(data, "extruder_offset")?;
    if offsets.len() < 2 || index == master {
        return Ok([0.; 2]);
    }
    let offset = |i: usize| -> Option<[f64; 2]> {
        let (x, y) = offsets.get(i)?.split_once('x')?;
        let point = [x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?];
        point.iter().all(|v| v.abs() <= 1000.).then_some(point)
    };
    let a = offset(index).ok_or("extruder_offset non valido.")?;
    let b = offset(master).ok_or("extruder_offset di riferimento non valido.")?;
    Ok([a[0] - b[0], a[1] - b[1]])
}

impl super::PresetLibrary {
    /// Count inherited nozzles without requiring a valid default process.
    pub fn tool_count(&self, printer: &str) -> Result<usize, String> {
        let row = self.resolved(super::MACHINE, printer)?;
        Ok(Profile(row, None).tool_count())
    }
}

impl Profile {
    pub fn tool_count(&self) -> usize {
        self.0.get("nozzle_diameter").map_or(1, |v| {
            csv(v).map_or_else(|| rows(v).len(), |s| s.split(',').count())
        })
    }
    pub fn assigned_tool(&self) -> Option<usize> {
        let [v] = rows(self.0.get("filament_map")?) else {
            return None;
        };
        number(v)
    }
    pub(in crate::profile) fn project_tool(&self) -> Result<Option<(Self, Tool)>, String> {
        let count = self.tool_count();
        if count <= 1 || !self.0.contains_key("filament_map") {
            return Ok(None);
        }
        // Compatibility masks reserve three bits per logical tool.
        if count > 10 {
            return Err("filament_map: massimo 10 estrusori per la simulazione.".into());
        }
        let index = self
            .assigned_tool()
            .filter(|n| (1..=count).contains(n))
            .ok_or_else(|| format!("filament_map: scegli un solo estrusore tra 1 e {count}."))?
            - 1;
        let mut profile = self.clone();
        let data = &mut profile.0;
        if csv(&data["nozzle_diameter"]).is_some() {
            // Older vendor files use CSV for numeric tool vectors. Never
            // split scripts, point groups or lists of named variants.
            for &key in HARDWARE
                .iter()
                .chain(columns::PRINTER)
                .chain(columns::PAIRS)
            {
                if !matches!(
                    key,
                    "extruder_variant_list" | "nozzle_flush_dataset" | "printer_extruder_variant"
                ) && let Some(s) = data.get(key).and_then(csv)
                {
                    data.insert(
                        key.into(),
                        json!(s.split(',').map(str::trim).collect::<Vec<_>>()),
                    );
                }
            }
        }
        let mut diameters = [0.; 10];
        for (i, v) in rows(&data["nozzle_diameter"]).iter().enumerate() {
            diameters[i] = v
                .as_f64()
                .or_else(|| v.as_str()?.parse().ok())
                .filter(|n| n.is_finite() && *n > 0.)
                .ok_or("nozzle_diameter non valido.")?;
        }
        // An explicit choice fixes this simulation, even when the profile
        // does not also carry Orca's mapping mode.
        data.entry("filament_map_mode").or_insert(json!("Manual"));
        let physical = match data.get("physical_extruder_map").map(rows) {
            Some(map) if map.len() == count => number(&map[index])
                .filter(|n| *n < 64)
                .ok_or("physical_extruder_map non valida.")?,
            _ => index,
        };
        let translation = translation(data, index, count)?;
        reach(data, index);
        select(data, HARDWARE, index, 1)?;
        let (_, _, requested) = super::requested_variant(data)?;
        let printer_row = variant_row(&self.0, "printer", index, count, &requested)?;
        let process_row = variant_row(&self.0, "print", index, count, &requested)?;
        select(data, columns::PRINTER, printer_row, 1)?;
        select(data, &["deretract_speed_extruder_change"], printer_row, 1)?;
        // This is a scalar in PrintConfig. Some vendors repeat it once per
        // tool. Never silently pick one of several different global modes.
        if let Some(Value::Array(a)) = data.get_mut("enable_long_retraction_when_cut")
            && a.len() == count
            && a.iter().all(|v| v == &a[0])
        {
            a.truncate(1);
        }
        select(data, columns::PAIRS, printer_row, 2)?;
        select(data, columns::PROCESS, process_row, 1)?;
        for key in ["printer_extruder_id", "print_extruder_id"] {
            if data.contains_key(key) {
                data.insert(key.into(), json!([1]));
            }
        }
        Ok(Some((
            profile,
            Tool {
                index,
                count,
                physical,
                printer_row,
                process_row,
                diameters,
                translation,
            },
        )))
    }
}
