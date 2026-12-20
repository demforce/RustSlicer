//! Analysis of unnumbered reference files only. T indices are filament slots,
//! and filament_map maps those to one-based physical extruders. Keep this
//! separate from slicing, which can still generate paths for just one slot.
mod exchange;
mod hardware;
mod materials;
mod purge;
mod tower;
use super::{Estimate, Motion, Planner};
use crate::{
    profile::{Details, details::field},
    temperature::Temperature,
};
use serde_json::{Value, json};

struct Filament {
    head: usize,
    nozzle: i32,
    area: f64,
    max_flow: f64,
    first: i32,
    other: i32,
    idle: i32,
    delta: f64,
    settings: Details,
}

struct Config {
    machine: Details,
    hardware: hardware::Hardware,
    purge: purge::Volumes,
    shared: bool,
    filaments: Vec<Filament>,
    rates: Vec<[f64; 2]>,
    load: f64,
    unload: f64,
    change: f64,
    ooze: bool,
    standby: i32,
    seconds: f64,
    steps: usize,
    thermal: bool,
}

fn column<'a>(v: &'a Value, key: &str, i: usize, len: usize) -> Result<Option<&'a Value>, String> {
    match v.get(key) {
        Some(Value::Array(a)) if a.len() == len => Ok(Some(&a[i])),
        Some(Value::Array(a)) if a.len() == 1 => Ok(Some(&a[0])),
        Some(Value::Array(_)) => Err(format!("{key}: attesi 1 o {len} valori.")),
        other => Ok(other),
    }
}
fn number(data: &Details, key: &str) -> f64 {
    data.get(key).parse().unwrap()
}

impl Config {
    fn parse(v: &Value) -> Result<Self, String> {
        if !v.is_object() {
            return Err("Atteso profilo JSON.".into());
        }
        let n = v
            .get("filament_map")
            .and_then(Value::as_array)
            .map_or(1, Vec::len);
        if !(1..=64).contains(&n) {
            return Err("filament_map: servono da 1 a 64 filamenti.".into());
        }
        let parse = |keys: &[&str], i, len| -> Result<Details, String> {
            let mut d = Details::default();
            for &key in keys {
                if let Some(value) = column(v, key, i, len)? {
                    field(key).unwrap().set(&mut d, value)?;
                }
            }
            Ok(d)
        };
        let mut d = parse(
            &[
                "printer_model",
                "printer_settings_id",
                "enable_mixed_color_sublayer",
                "machine_load_filament_time",
                "machine_unload_filament_time",
                "machine_tool_change_time",
                "machine_hotend_change_time",
                "machine_prepare_compensation_time",
                "enable_pre_heating",
                "master_extruder_id",
                "single_extruder_multi_material_priming",
                "handle_hotend_as_extruder",
                "has_filament_switcher",
                "enable_prime_tower",
                "prime_tower_infill_gap",
                "wipe_tower_extra_flow",
                "wipe_tower_extra_spacing",
                "wipe_tower_bridging",
                "wipe_tower_max_purge_speed",
                "wipe_tower_filament",
                "wipe_tower_fillet_wall",
                "wipe_tower_no_sparse_layers",
                "wipe_tower_sparse_layers_combination",
                "prime_tower_skip_points",
                "prime_tower_enable_framework",
                "prime_tower_flat_ironing",
                "enable_tower_interface_features",
                "enable_tower_interface_cooldown_during_tower",
                "tool_change_on_wipe_tower",
                "wait_for_temp_on_wipe_tower",
                "high_current_on_filament_swap",
                "prime_tower_width",
                "prime_tower_brim_width",
                "wipe_tower_wall_type",
                "wipe_tower_rib_width",
                "wipe_tower_extra_rib_length",
                "timelapse_type",
                "enable_wrapping_detection",
                "prime_volume",
                "prime_volume_mode",
                "purge_in_prime_tower",
                "wipe_tower_type",
                "enable_filament_ramming",
                "cooling_tube_length",
                "cooling_tube_retraction",
                "parking_pos_retraction",
                "extra_loading_move",
                "single_extruder_multi_material",
                "ooze_prevention",
                "preheat_time",
                "preheat_steps",
                "standby_temperature_delta",
            ],
            0,
            1,
        )?;
        let master = number(&d, "master_extruder_id") as i32;
        let mut heads = master as usize;
        for key in [
            "extruder_max_nozzle_count",
            "extruder_nozzle_count",
            "extruder_nozzle_volume_type",
            "extruder_ams_count",
            "extruder_nozzle_stats",
            "filament_max_temperature_drop_when_ec",
        ] {
            if let Some(value) = v.get(key) {
                field(key).unwrap().set(&mut d, value)?;
            }
        }
        // Count even unused physical heads so their thermal and inventory
        // vectors stay aligned. Nozzle type and filament columns are not heads.
        for key in [
            "nozzle_diameter",
            "extruder_max_nozzle_count",
            "extruder_ams_count",
            "extruder_nozzle_stats",
            "extruder_type",
            "nozzle_volume_type",
        ] {
            let width = v.get(key).and_then(Value::as_array).map_or(0, Vec::len);
            heads = heads.max(width);
            if heads > 64 {
                return Err(format!("{key}: sono disponibili al massimo 64 teste."));
            }
        }
        let mut filaments = Vec::new();
        for i in 0..n {
            let int = |key, default: i32, max: i32| -> Result<i32, String> {
                let Some(x) = column(v, key, i, n)? else {
                    return Ok(default);
                };
                x.as_str()
                    .unwrap_or(&x.to_string())
                    .parse()
                    .ok()
                    .filter(|x| (0..=max).contains(x))
                    .ok_or_else(|| format!("{key}: valore non valido per T{i}."))
            };
            let head = int("filament_map", master, 64)? as usize;
            if head == 0 {
                return Err("filament_map: gli estrusori partono da 1.".into());
            }
            heads = heads.max(head);
            let f = parse(
                &[
                    "idle_temperature",
                    "filament_nozzle_map",
                    "filament_colour",
                    "filament_type",
                    "filament_is_support",
                    "filament_is_mixed",
                    "filament_mixed_components",
                    "filament_mixed_sublayer_ratios",
                    "filament_mixed_gradient",
                    "filament_mixed_gradient_range",
                    "filament_mixed_gradient_curve",
                    "filament_mixed_gradient_per_part",
                    "filament_tower_interface_print_temp",
                    "filament_tower_interface_pre_extrusion_dist",
                    "filament_tower_interface_pre_extrusion_length",
                    "filament_tower_ironing_area",
                    "filament_tower_interface_purge_volume",
                    "filament_adhesiveness_category",
                    "filament_soluble",
                    "prime_volume_mode",
                    "enable_long_retraction_when_cut",
                    "retraction_distances_when_ec",
                    "long_retractions_when_ec",
                    "filament_retract_restart_extra_toolchange",
                    "filament_retract_length_toolchange",
                    "filament_long_retractions_when_cut",
                    "filament_retraction_distances_when_cut",
                    "filament_minimal_purge_on_wipe_tower",
                    "filament_prime_volume",
                    "filament_prime_volume_nc",
                    "filament_flush_volumetric_speed",
                    "filament_flush_temp",
                    "filament_flush_temp_fast",
                    "nozzle_temperature_range_high",
                    "filament_ramming_travel_time",
                    "filament_ramming_travel_time_nc",
                    "filament_ramming_volumetric_speed",
                    "filament_ramming_volumetric_speed_nc",
                    "filament_pre_cooling_temperature",
                    "filament_pre_cooling_temperature_nc",
                    "filament_retract_length_nc",
                    "filament_change_length",
                    "filament_change_length_nc",
                    "filament_cooling_before_tower",
                    "filament_preheat_temperature_delta",
                    "filament_loading_speed",
                    "filament_loading_speed_start",
                    "filament_unloading_speed",
                    "filament_unloading_speed_start",
                    "filament_toolchange_delay",
                    "filament_cooling_moves",
                    "filament_cooling_initial_speed",
                    "filament_cooling_final_speed",
                    "filament_stamping_distance",
                    "filament_stamping_loading_speed",
                    "filament_multitool_ramming",
                    "filament_multitool_ramming_flow",
                    "filament_multitool_ramming_volume",
                    "filament_ramming_parameters",
                ],
                i,
                n,
            )?;
            let real = |key, default, min, max| -> Result<f64, String> {
                let Some(x) = column(v, key, i, n)? else {
                    return Ok(default);
                };
                x.as_str()
                    .unwrap_or(&x.to_string())
                    .parse()
                    .ok()
                    .filter(|x| (min..=max).contains(x))
                    .ok_or_else(|| format!("{key}: valore non valido per T{i}."))
            };
            let diameter = real(
                "filament_diameter",
                1.75,
                0.5,
                crate::material::MAX_FEED_DIAMETER,
            )?;
            filaments.push(Filament {
                area: std::f64::consts::FRAC_PI_4 * diameter * diameter,
                max_flow: real("filament_max_volumetric_speed", 2., 0., f32::MAX as f64)?,
                nozzle: f.get("filament_nozzle_map").parse().unwrap(),
                head: head - 1,
                first: int(
                    "nozzle_temperature_initial_layer",
                    200,
                    Temperature::MAX.into(),
                )?,
                other: int("nozzle_temperature", 200, Temperature::MAX.into())?,
                idle: number(&f, "idle_temperature") as i32,
                delta: number(&f, "filament_preheat_temperature_delta"),
                settings: f,
            });
        }
        // Machine vectors are indexed by physical head. Resolve the map
        // before merging nullable material overrides for each filament.
        let hardware = hardware::Hardware::parse(v, &d, heads, &filaments)?;
        for (i, f) in filaments.iter_mut().enumerate() {
            for key in [
                "retract_length_toolchange",
                "retract_restart_extra_toolchange",
                "long_retractions_when_cut",
                "retraction_distances_when_cut",
                "grab_length",
                "deretract_speed_extruder_change",
            ] {
                let variant = matches!(
                    key,
                    "retract_length_toolchange" | "retract_restart_extra_toolchange"
                ) && hardware.columns > heads
                    && v.get(key)
                        .and_then(Value::as_array)
                        .is_some_and(|a| a.len() == hardware.columns);
                let (index, len) = if variant {
                    (hardware.variant[i], hardware.columns)
                } else {
                    (f.head, heads)
                };
                if let Some(value) = column(v, key, index, len)? {
                    field(key).unwrap().set(&mut f.settings, value)?;
                }
            }
        }
        let mut rates = Vec::new();
        let mut head_config = Vec::new();
        for i in 0..heads {
            let keys = ["hotend_heating_rate", "hotend_cooling_rate"];
            let r = parse(&keys, i, heads)?;
            rates.push(keys.map(|key| number(&r, key)));
            head_config.push(parse(
                &[
                    "nozzle_volume",
                    "nozzle_flush_dataset",
                    "long_retractions_when_cut",
                    "retraction_distances_when_cut",
                ],
                i,
                heads,
            )?);
        }
        let shared = v
            .get("single_extruder_multi_material")
            .map_or(heads == 1, |_| {
                d.get("single_extruder_multi_material") == "1"
            });
        Ok(Self {
            purge: purge::Volumes::parse(v, &filaments, &head_config)?,
            filaments,
            rates,
            load: number(&d, "machine_load_filament_time"),
            unload: number(&d, "machine_unload_filament_time"),
            change: number(&d, "machine_tool_change_time"),
            ooze: !shared && n > 1 && d.get("ooze_prevention") == "1",
            standby: number(&d, "standby_temperature_delta") as i32,
            seconds: number(&d, "preheat_time"),
            steps: number(&d, "preheat_steps") as usize,
            thermal: d.get("enable_pre_heating") == "1",
            machine: d,
            hardware,
            shared,
        })
    }
}

struct Selection {
    line: usize,
    layer: usize,
    slot: usize,
    first: bool,
    start: usize,
    earliest: usize,
    cursor: usize,
    duration: f64,
    previous: Option<usize>,
    resident: Option<usize>,
    outgoing: Option<usize>,
    returning: Option<usize>,
}
#[derive(Default)]
struct Counts {
    loads: usize,
    unloads: usize,
    swaps: usize,
    switches: usize,
}

impl Estimate {
    /// Calculate the unscaled raw flush matrix in nozzle-major order.
    /// The result is a profile fragment suitable for reuse in transitions.
    pub fn flush_matrix(profile: &Value) -> Result<Value, String> {
        let c = Config::parse(profile)?;
        Ok(json!({"flush_volumes_matrix":c.purge.matrix}))
    }

    /// Return per-selection costs and candidate heater settings. No G-code
    /// is emitted. Motion, explicit waits and selection costs advance the
    /// timeline. Thermal suggestions and transport plans never add delays.
    pub fn transitions(profile: &Value, code: &str) -> Result<Value, String> {
        let c = Config::parse(profile)?;
        let mut planner = Planner::new(&Motion::default());
        planner.leveling = super::Leveling::new(c.machine.bambu());
        let mut loaded = std::collections::BTreeMap::new();
        let mut parked = vec![None; c.rates.len()];
        let mut last = vec![0; c.filaments.len()];
        let mut active: Option<usize> = None;
        let mut unloaded = false;
        let mut counts = Counts::default();
        let mut exchanges = serde_json::Map::new();
        let tower = c.machine.get("enable_prime_tower") == "1";
        let mut events = Vec::<Selection>::new();
        // Reuse the planner's duration bins as a timeline of individual moves.
        let mut times = vec![0.];
        // Like ExportLines, backtrace from the last timed instruction.
        // Consecutive selections without intervening moves share a cursor.
        let mut cursor = 0;
        let mut layer = 0usize;
        let mut layers = tower::Layers::default();
        let mut barrier = 0;
        for (index, line) in code.lines().enumerate() {
            let line = line.trim();
            if line == ";LAYER_CHANGE" {
                layer = layer.saturating_add(1);
            }
            if let Some(id) = line
                .strip_prefix(";LAYER:")
                .and_then(|v| v.parse::<usize>().ok())
            {
                layer = id.saturating_add(1)
            }
            if tower && line.starts_with(';') {
                layers.observe(layer.saturating_sub(1), line);
            }
            let mut words = line.split(';').next().unwrap().split_ascii_whitespace();
            let Some(cmd) = words.next() else { continue };
            if cmd
                .strip_prefix('N')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            {
                return Err(format!(
                    "Riga {}: serve G-code senza numerazione.",
                    index + 1
                ));
            }
            if matches!(cmd, "G28" | "G29" | "PRINT_START" | "START_PRINT") {
                barrier = times.len()
            }
            if cmd == "M702" && words.any(|w| w == "C") {
                unloaded = true;
                planner.stop = true;
            }
            if let Some(slot) = cmd.strip_prefix('T').and_then(|t| t.parse::<usize>().ok()) {
                let head = c
                    .filaments
                    .get(slot)
                    .ok_or_else(|| format!("Riga {}: T{slot} assente in filament_map.", index + 1))?
                    .head;
                if c.filaments[slot].settings.get("filament_is_mixed") == "1" {
                    return Err(format!("Riga {}: T{slot} è uno slot virtuale.", index + 1));
                }
                if active == Some(slot) {
                    last[slot] = times.len();
                    continue;
                }
                if tower
                    && c.machine.get("wipe_tower_type") == "type2"
                    && let Some(old) = active
                {
                    // A long print may repeat the same exchange thousands
                    // of times. Compute just one record per ordered pair.
                    if let serde_json::map::Entry::Vacant(entry) =
                        exchanges.entry(format!("{old}->{slot}"))
                    {
                        entry.insert(c.exchange(old, slot)?);
                    }
                }
                let outgoing = active.filter(|&old| c.filaments[old].head != head);
                if let Some(old) = outgoing {
                    parked[c.filaments[old].head] = Some(events.len());
                    counts.switches += 1;
                }
                let resident = loaded.insert((head, c.filaments[slot].nozzle), slot);
                let swap = resident.is_some_and(|prev| prev != slot);
                let unload = swap && !unloaded;
                let load = resident != Some(slot);
                counts.swaps += usize::from(swap);
                counts.unloads += usize::from(unload);
                counts.loads += usize::from(load);
                if load {
                    unloaded = false
                }

                let duration = if unload { c.unload } else { 0. }
                    + if load { c.load } else { 0. }
                    + if outgoing.is_some() { c.change } else { 0. };
                events.push(Selection {
                    line: index + 1,
                    layer: layer.saturating_sub(1),
                    slot,
                    first: layer <= 1,
                    start: times.len() - 1,
                    earliest: last[slot].max(barrier),
                    cursor,
                    duration,
                    previous: active,
                    resident,
                    outgoing,
                    returning: parked[head].take(),
                });
                times.push(duration);
                last[slot] = times.len();
                active = Some(slot);
                planner.stop = true;
                continue;
            }
            planner.layer = times.len();
            let before = planner.blocks.len() + planner.delays.len();
            planner.line(line);
            if planner.blocks.len() + planner.delays.len() > before {
                cursor = times.len();
                times.push(0.);
            }
        }
        planner.finish(&mut times, |_, _| {});
        for i in 1..times.len() {
            times[i] += times[i - 1]
        }
        let total = *times.last().unwrap();
        if !total.is_finite() {
            return Err("Durata non valida.".into());
        }
        let mut report: Vec<Value> = events
            .iter()
            .map(|e| {
                json!({
                    "change":c.change_plan(e),"line":e.line,"filament":e.slot,"extruder":c.filaments[e.slot].head+1,
                    "at_s":times[e.start],"duration_s":e.duration,"preheat":c.preheat(e,&times)
                })
            })
            .collect();
        for (i, e) in events.iter().enumerate() {
            if let Some(j) = e.returning {
                let away = &events[j];
                if c.ooze {
                    report[j]["standby_c"] = c.standby(away);
                }
                if c.thermal {
                    report[i]["idle_cycle"] = c.cycle(away, e, &times);
                    if !report[i]["idle_cycle"].is_null() {
                        let head = &c.hardware.heads[c.filaments[e.slot].head];
                        let address = if c.machine.get("handle_hotend_as_extruder") == "1" {
                            format!("I{}", e.slot)
                        } else {
                            format!("T{}", head.physical)
                        };
                        report[i]["heater"] =
                            json!({"address":address,"check_nozzle":head.maximum>1});
                    }
                }
            }
        }
        if c.ooze {
            for j in parked.into_iter().flatten() {
                report[j]["standby_c"] = json!(0)
            }
        }
        let volume = c.preview_volume(&events);
        let tower_plan = if tower {
            c.tower_plan(profile, layers, &events, volume)?
        } else {
            Value::Null
        };
        let extra = events.iter().map(|e| e.duration).sum::<f64>();
        Ok(
            json!({"hardware":c.hardware.report,"tower_plan":tower_plan,"tower_preview_mm3":volume,"seconds":total,"transition_s":extra,"exchanges":exchanges,"loads":counts.loads,"unloads":counts.unloads,
            "filament_changes":counts.swaps,"extruder_changes":counts.switches,"selections":report}),
        )
    }
}

impl Config {
    // Look backwards from the selection, stopping at the previous use of
    // this filament or a startup barrier. Multiple steps can hit one move.
    fn preheat(&self, e: &Selection, times: &[f64]) -> Vec<Value> {
        if !self.ooze || self.seconds == 0. || e.earliest > e.cursor {
            return Vec::new();
        }
        let f = &self.filaments[e.slot];
        let temp = if e.first { f.first } else { f.other };
        let samples = &times[e.earliest..=e.cursor];
        let mut result = Vec::new();
        let mut previous = 0.;
        for step in 1..=self.steps {
            let target = times[e.cursor] - self.seconds * (step as f64 / self.steps as f64);
            let end = samples.partition_point(|&t| t <= target);
            if end == 0 {
                break;
            }
            let at = samples[end - 1];
            if at > 0. && at != previous {
                // Orca's M104 comment uses the export cursor, even when
                // preceding T commands have already accumulated overhead.
                result.push(json!({"at_s":at,"lead_s":times[e.cursor]-at,"temperature_c":temp}));
                previous = at;
            }
        }
        result.reverse();
        result
    }

    fn standby(&self, away: &Selection) -> Value {
        let f = &self.filaments[away.outgoing.unwrap()];
        if f.idle != 0 {
            return json!(f.idle);
        }
        if self.standby == 0 {
            return Value::Null;
        }
        let nozzle = if away.first || f.other == 0 {
            f.first
        } else {
            f.other
        };
        json!(nozzle + self.standby)
    }

    // Approximate GCodeProcessor's fully idle window for static head maps.
    // The cooling/heating intersection is rounded back to a real move.
    fn cycle(&self, away: &Selection, back: &Selection, times: &[f64]) -> Value {
        let f = &self.filaments[back.slot];
        let [heat, cool] = self.rates[f.head];
        let samples = &times[away.start + 1..=back.start];
        if samples.len() < 2 || heat <= 0. || cool <= 0. {
            return Value::Null;
        }
        let start = samples[0];
        let end = times[back.start];
        let from = f64::from(self.filaments[away.outgoing.unwrap()].other);
        let mut target = (f64::from(f.other) - f.delta).trunc();
        if self.hardware.switcher_offset > 0. {
            target = target.min(f64::from(f.other) - self.hardware.switcher_offset);
        }
        if !(25.0..=f64::from(Temperature::MAX)).contains(&target) {
            return Value::Null;
        }
        let mid =
            ((from * heat + target * cool - (end - start) * cool * heat) / (heat + cool)).max(25.);
        let when = end - (target - mid) / heat;
        let n = samples.partition_point(|&t| t <= when);
        if n == 0 {
            return Value::Null;
        }
        let at = samples[n - 1];
        let drop = ((at - start) * cool).trunc();
        if drop < 1. {
            return Value::Null;
        }
        json!({"cool_at_s":start,"cool_to_c":(from-drop).max(25.) as i32,"heat_at_s":at,"heat_to_c":target as i32})
    }
}
