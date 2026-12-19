//! Static machine inventory used by both the selection planner and replay.
//! Device counts describe the available hardware, not the number of T slots.
use super::{Details, Filament, field, number};
use crate::profile::details::VOLUMES;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) struct Hardware {
    pub heads: Vec<Head>,
    pub variant: Vec<usize>,
    pub columns: usize,
    pub switcher_offset: f64,
    pub report: Value,
}

pub(super) struct Head {
    pub diameter: f64,
    pub maximum: i32,
    pub physical: usize,
    drive: String,
    volume: String,
    stats: BTreeMap<usize, i32>,
    ams: BTreeMap<u32, u32>,
    pub group_limit: u64,
    capacity: u64,
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).map_or(&[], |x| {
        x.as_array()
            .map_or_else(|| std::slice::from_ref(x), Vec::as_slice)
    })
}

fn integer(v: &Value) -> Option<usize> {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .or_else(|| v.as_str()?.parse().ok())
}

// Duplicate feeder sizes retain the first count, as in std::map::insert.
// A malformed record cannot be used to calculate a physical capacity.
fn feeders(text: &str) -> Result<BTreeMap<u32, u32>, String> {
    let mut ams = BTreeMap::new();
    if !text.is_empty() {
        for pair in text.split('|') {
            let parsed = pair
                .split_once('#')
                .and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)));
            let (size, count) =
                parsed.ok_or("extruder_ams_count: attese coppie capacità#numero separate da |.")?;
            ams.entry(size).or_insert(count);
        }
    }
    Ok(ams)
}

// PrintConfig.cpp skips unknown types and malformed tokens. A repeated
// volume type replaces the earlier count. Mirror atoi's decimal prefix.
fn stats(text: &str) -> BTreeMap<usize, i32> {
    let mut map = BTreeMap::new();
    for token in text.split('|') {
        let Some((name, n)) = token.split_once('#') else {
            continue;
        };
        if let Some(id) = VOLUMES.iter().position(|&s| s == name) {
            let n = n.trim_start();
            let sign = usize::from(n.starts_with(['+', '-']));
            let digits = n[sign..].bytes().take_while(u8::is_ascii_digit).count();
            map.insert(id, n[..sign + digits].parse().unwrap_or(0));
        }
    }
    map
}

impl Head {
    fn parse(v: &Value, d: &Details, i: usize, slots: usize) -> Result<Self, String> {
        let defaults = Details::default();
        let get = |key| {
            field(key)
                .unwrap()
                .read(d, i)
                .unwrap_or_else(|| defaults.get(key))
        };
        let mut h = Details::default();
        for key in ["nozzle_volume_type", "extruder_type"] {
            let col = list(v, key);
            if let Some(item) = col
                .get(i)
                .or_else(|| (col.len() == 1 && key == "extruder_type").then(|| &col[0]))
            {
                field(key).unwrap().set(&mut h, item)?;
            }
        }
        let dia = list(v, "nozzle_diameter");
        let diameter = match dia.get(i).or_else(|| dia.first()) {
            Some(x) if !x.is_null() && x != "nil" => x
                .as_f64()
                .or_else(|| x.as_str()?.parse().ok())
                .filter(|x| (0.01..=100.).contains(x))
                .ok_or("nozzle_diameter: diametro non valido.")?,
            _ => 0.4,
        };
        let physical = match list(v, "physical_extruder_map").get(i) {
            Some(x) => integer(x)
                .filter(|&x| x <= i32::MAX as usize)
                .ok_or("physical_extruder_map: indice non valido.")?,
            None => i,
        };
        let ams = feeders(get("extruder_ams_count"))?;
        let capacity = ams
            .iter()
            .try_fold(0_u64, |sum, (&size, &count)| {
                sum.checked_add(u64::from(size) * u64::from(count))
            })
            .ok_or("extruder_ams_count: capacità fuori scala.")?
            .max(1);
        let group_limit = if d.get("has_filament_switcher") == "1" {
            capacity.max(slots as u64)
        } else {
            capacity
        };
        Ok(Self {
            diameter,
            physical,
            drive: h.get("extruder_type").into(),
            volume: h.get("nozzle_volume_type").into(),
            maximum: get("extruder_max_nozzle_count").parse().unwrap(),
            stats: stats(get("extruder_nozzle_stats")),
            ams,
            capacity,
            group_limit,
        })
    }

    fn describe(&self, i: usize) -> Value {
        let group = |name: &str, count| json!({"volume_type":name,"count":count});
        let groups = if self.stats.is_empty() {
            vec![group(&self.volume, self.maximum)]
        } else if self.volume == "Hybrid" {
            self.stats
                .iter()
                .map(|(&id, &n)| group(VOLUMES[id], n))
                .collect()
        } else {
            let id = VOLUMES.iter().position(|&s| s == self.volume).unwrap();
            vec![group(
                &self.volume,
                self.stats.get(&id).copied().unwrap_or(0),
            )]
        };
        json!({"extruder":i+1,"physical_id":self.physical,"diameter_mm":self.diameter,
            "drive":self.drive,"max_nozzles":self.maximum,"groups":groups,
            "ams":self.ams,"capacity":self.capacity,"group_limit":self.group_limit})
    }
}

fn process_columns(v: &Value) -> Result<Vec<(usize, &str)>, String> {
    let mut generated = Vec::new();
    for (i, s) in list(v, "extruder_variant_list").iter().enumerate() {
        let text = s
            .as_str()
            .ok_or("extruder_variant_list: atteso testo per testa.")?;
        for name in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            generated.push((i + 1, name));
        }
    }
    let names = list(v, "print_extruder_variant");
    let ids = list(v, "print_extruder_id");
    if names.is_empty() || (names.len() == 1 && ids.len() == 1 && generated.len() > 1) {
        return Ok(generated);
    }
    names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let id = if ids.len() >= names.len() {
                integer(&ids[i]).ok_or("print_extruder_id: indice non valido.")?
            } else {
                generated.get(i).map_or(0, |x| x.0)
            };
            Ok((
                id,
                name.as_str()
                    .ok_or("print_extruder_variant: atteso testo.")?,
            ))
        })
        .collect()
}

impl Hardware {
    pub(super) fn parse(
        v: &Value,
        d: &Details,
        n: usize,
        filaments: &[Filament],
    ) -> Result<Self, String> {
        let heads = (0..n)
            .map(|i| Head::parse(v, d, i, filaments.len()))
            .collect::<Result<Vec<_>, _>>()?;
        let switcher = d.get("has_filament_switcher") == "1";
        let mixed = heads.windows(2).any(|p| p[0].drive != p[1].drive);
        let switcher_offset = if !switcher || !mixed {
            0.
        } else if heads[0].diameter >= 0.6 - 1e-4 {
            40.
        } else {
            20.
        };
        let columns = process_columns(v)?;
        let volumes = list(v, "filament_volume_map");
        let per_slot = list(v, "extruder_nozzle_stats").len() == n
            && heads.iter().map(|h| h.stats.len()).sum::<usize>() > n
            && volumes.len() == filaments.len();
        let mut variant = Vec::new();
        for (i, f) in filaments.iter().enumerate() {
            let h = &heads[f.head];
            let volume = if per_slot {
                match integer(&volumes[i]) {
                    Some(id @ (0..=3)) => VOLUMES[id],
                    Some(id @ (5..=6)) => VOLUMES[id - 1],
                    _ => return Err(format!("filament_volume_map: tipo non valido per T{i}.")),
                }
            } else {
                &h.volume
            };
            let name = format!(
                "{} {}",
                h.drive,
                if volume == "Hybrid" {
                    "Standard"
                } else {
                    volume
                }
            );
            let index = columns
                .iter()
                .position(|&(id, s)| id == f.head + 1 && s == name)
                .unwrap_or(f.head);
            variant.push(index);
        }
        let inventory = heads
            .iter()
            .enumerate()
            .map(|(i, h)| h.describe(i))
            .collect::<Vec<_>>();
        let report = json!({"heads":inventory,"filament_map_2":variant,"master_extruder_id":number(d,"master_extruder_id") as usize,
            "multiple_nozzles":heads.iter().any(|h|h.maximum>1),"has_filament_switcher":switcher,"switcher_offset_c":switcher_offset});
        Ok(Self {
            heads,
            variant,
            columns: columns.len(),
            report,
            switcher_offset,
        })
    }
}
