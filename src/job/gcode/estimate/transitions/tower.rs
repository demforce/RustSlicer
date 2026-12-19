//! Offline tower analysis. The source of changes is the observed T sequence.
//! Never charge the estimated tower or interface moves to a replay a second time.
mod size;
use super::{Config, Selection, column, number};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Layers {
    // Layer numbers are input data. Do not allocate a dense range up to a
    // possibly large ;LAYER:n. Only the first HEIGHT tag describes the layer.
    markers: BTreeMap<usize, Option<f64>>,
}

impl Layers {
    pub(super) fn observe(&mut self, index: usize, line: &str) {
        if line == ";LAYER_CHANGE" || line.starts_with(";LAYER:") {
            self.markers.entry(index).or_default();
        } else if let Some(h) = line.strip_prefix(";HEIGHT:")
            && let Some(v) = self.markers.get_mut(&index)
            && v.is_none()
        {
            *v = h
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|x| (0.001..=100.).contains(x));
        }
    }
}

struct Head {
    diameter: f64,
    cap: f64,
}
struct Input {
    heads: Vec<Head>,
    height: f64,
    first: f64,
    first_speed: f64,
    inner: f64,
    sparse: f64,
}

impl Input {
    fn parse(v: &Value, count: usize, initial: usize) -> Result<Self, String> {
        let read = |key, idx, len, default, min, max| -> Result<f64, String> {
            let Some(x) = column(v, key, idx, len)? else {
                return Ok(default);
            };
            if x.is_null() || x == "nil" {
                return Ok(default);
            }
            x.as_str()
                .unwrap_or(&x.to_string())
                .parse()
                .ok()
                .filter(|x| (min..=max).contains(x))
                .ok_or_else(|| format!("{key}: valore non valido per la torre."))
        };
        let height = read("layer_height", 0, 1, 0.2, 0.001, 100.)?;
        let first = read("initial_layer_print_height", 0, 1, height, 0.001, 100.)?;
        let mut heads = Vec::new();
        for i in 0..count {
            let diameter = read("nozzle_diameter", i, count, 0.4, 0.01, 100.)?;
            let limit = read("max_layer_height", i, count, 0., 0., 100.)?;
            heads.push(Head {
                diameter,
                cap: if limit > 0. { limit } else { 0.75 * diameter },
            });
        }
        let speed = |key, default, fallback| -> Result<f64, String> {
            let n = read(key, initial, count, default, 0., f32::MAX as f64)?;
            Ok(if n == 0. { fallback } else { n })
        };
        Ok(Self {
            heads,
            height,
            first,
            first_speed: speed("initial_layer_speed", 30., 30.)?,
            inner: speed("inner_wall_speed", 60., 80.)?,
            sparse: speed("sparse_infill_speed", 100., 80.)?,
        })
    }
}

struct Layer {
    id: usize,
    height: f64,
    cap: f64,
    changes: usize,
    slot: usize,
}

// Both generators use combine_sparse_wipe_tower_layers in WipeTower.cpp.
// Forward a whole pending stack only if the next nozzle can print it.
fn schedule(rows: &[Layer], skip: bool, combine: bool) -> Vec<Value> {
    let mut pending = 0.;
    let mut model = 0.;
    let mut compacted = 0.;
    let mut result = Vec::with_capacity(rows.len());
    for (i, r) in rows.iter().enumerate() {
        model += r.height;
        let sparse = r.changes == 0;
        let merged = pending + r.height;
        let folded = combine
            && i > 0
            && sparse
            && rows
                .get(i + 1)
                .is_some_and(|next| next.changes == 0 && merged + next.height <= next.cap + 1e-4);
        pending = if folded { merged } else { 0. };
        let suppressed = skip && sparse;
        if !suppressed {
            compacted += r.height;
        }
        result.push(json!({"layer":r.id,"filament":r.slot,"changes":r.changes,"model_z_mm":model,
            "tower_z_mm":if skip {compacted}else{model},
            "print_height_mm":if suppressed || folded {0.}else{merged},
            "action":if suppressed {"skip"}else if folded {"combine"}else if sparse {"sparse"}else{"change"}}));
    }
    result
}

impl Config {
    pub(super) fn tower_plan(
        &self,
        profile: &Value,
        mut layers: Layers,
        events: &[Selection],
        volume: Option<f64>,
    ) -> Result<Value, String> {
        let Some(initial) = events.first() else {
            return Ok(Value::Null);
        };
        let val = |k| number(&self.machine, k);
        let on = |k| self.machine.get(k) == "1";
        let fixed = (val("wipe_tower_filament") as usize).checked_sub(1);
        if fixed.is_some_and(|i| {
            self.filaments
                .get(i)
                .is_none_or(|f| f.settings.get("filament_is_mixed") == "1")
        }) {
            return Err("wipe_tower_filament: serve un filamento fisico esistente.".into());
        }
        let mut slots = events.iter().map(|e| e.slot).collect::<BTreeSet<_>>();
        let required = on("timelapse_type") || on("enable_wrapping_detection");
        if slots.len() < 2 && !required {
            return Ok(Value::Null);
        }
        if slots.len() > 1
            && let Some(i) = fixed
        {
            slots.insert(i);
        }
        let slots = slots.into_iter().collect::<Vec<_>>();
        let input = Input::parse(profile, self.rates.len(), self.filaments[initial.slot].head)?;
        let type1 = self.machine.get("wipe_tower_type") == "type1";
        let skip = !required && on("wipe_tower_no_sparse_layers");
        let combine = !required && !skip && on("wipe_tower_sparse_layers_combination");
        let mut grouped = BTreeMap::<usize, (usize, usize)>::new();
        for e in events {
            layers.markers.entry(e.layer).or_default();
            let entry = grouped.entry(e.layer).or_default();
            entry.0 += usize::from(e.previous.is_some());
            entry.1 = e.slot;
        }
        let mut rows = Vec::new();
        let mut slot = initial.slot;
        for (id, h) in layers.markers {
            let (changes, active) = grouped.get(&id).copied().unwrap_or((0, slot));
            slot = active;
            let wall = fixed.unwrap_or(active);
            let cap = input.heads[self.filaments[wall].head].cap;
            let height = h.unwrap_or(if rows.is_empty() {
                input.first
            } else {
                input.height
            });
            rows.push(Layer {
                id,
                height,
                cap,
                changes,
                slot: wall,
            });
        }
        let max_height = rows.iter().map(|r| r.height).sum();
        let size = self.size(&input, &slots, volume, max_height)?;
        if !required && let Some(last) = rows.iter().rposition(|r| r.changes > 0) {
            rows.truncate(last + 1);
        }
        let wall = self.machine.get("wipe_tower_wall_type");
        let gap = on("prime_tower_skip_points") && (type1 || wall != "cone");
        let filament_candidates: Vec<_> = slots
            .iter()
            .copied()
            .filter(|&i| {
                fixed.map_or_else(
                    || self.filaments[i].settings.get("filament_soluble") != "1",
                    |f| i == f,
                )
            })
            .collect();
        let pw = 1.25 * input.heads[0].diameter;
        let span = (size.body_width - 6. * pw).max(0.);
        let bridge = val("wipe_tower_bridging");
        let grid = if !type1 && bridge > 0. && span > 0. {
            let count = (span / bridge).floor() + 1.;
            Some(json!({"intervals":count,"pitch_mm":span/count}))
        } else {
            None
        };
        let flow = if type1 {
            1.
        } else {
            val("wipe_tower_extra_flow") / 100.
        };
        let spacing = val(if type1 {
            "prime_tower_infill_gap"
        } else {
            "wipe_tower_extra_spacing"
        }) / 100.;
        let limit = val("wipe_tower_max_purge_speed");
        let first = if type1 {
            limit.min(input.first_speed)
        } else {
            input.first_speed
        };
        let target = if type1 {
            limit
        } else {
            limit.min(input.sparse)
        };
        let wall_speed = if type1 { limit } else { limit.min(input.inner) };
        let current = !type1
            && self.shared
            && on("high_current_on_filament_swap")
            && profile.get("gcode_flavor").and_then(Value::as_str) != Some("klipper");
        let mut layers = schedule(&rows, skip, combine);
        if !type1 {
            // WipeTower2::toolchange_Wipe starts each ramp at 33%.
            // These are feed targets before any extrusion-flow limits.
            let mut changed = false;
            for (i, (row, layer)) in rows.iter().zip(&mut layers).enumerate() {
                let initial = i == 0 || (skip && !changed);
                if row.changes > 0 {
                    let speed = if initial { first } else { target };
                    layer["wipe_start_mm_min"] = json!(0.33 * 60. * speed);
                    changed = true;
                }
                if layer["print_height_mm"] != 0. {
                    let mut fill = if initial { first } else { target };
                    if i > 0 && on("enable_tower_interface_features") && rows[i - 1].changes > 0 {
                        fill = fill.min(20.);
                    }
                    layer["fill_target_mm_s"] = json!(fill);
                }
            }
        }
        Ok(json!({
            "width_mm":size.width,"depth_mm":size.depth,"brim_mm":size.brim,
            "body_width_mm":size.body_width,"wall_candidates":filament_candidates,
            "entry_gaps":gap,"round_ribs":wall=="rib" && on("wipe_tower_fillet_wall"),
            "constant_blocks":type1 && on("prime_tower_enable_framework"),
            "initial_pitch_mm":pw*flow*if type1{spacing}else{1.},"pitch_mm":pw*flow*spacing,
            "line_width_mm":pw*flow,"sparse_grid":grid,
            "first_target_mm_s":first,"wipe_target_mm_s":target,"wall_target_mm_s":wall_speed,
            "swap_current_ma":current.then_some([750,550]),
            "sparse_policy":if skip{"skip"}else if combine{"combine"}else{"print"},
            "layers":layers
        }))
    }
}

impl Config {
    // Type1 classifies contact from the XY blocks. Report the conditional
    // settings separately: a T command alone cannot prove contact.
    pub(super) fn tower_change(&self, event: &Selection, prime: f64) -> Option<Value> {
        let old = &self.filaments[event.previous?].settings;
        let f = &self.filaments[event.slot];
        let value = |k| number(&f.settings, k);
        let on = |k| self.machine.get(k) == "1";
        if !on("enable_prime_tower") {
            return None;
        }
        let type1 = self.machine.get("wipe_tower_type") == "type1";
        let contact = on("enable_tower_interface_features");
        let gap = on("prime_tower_skip_points")
            && (type1 || self.machine.get("wipe_tower_wall_type") != "cone");
        let ironing = gap
            && if type1 {
                on("prime_tower_flat_ironing")
            } else {
                !contact
            };
        let base = if event.first || f.other == 0 {
            f.first
        } else {
            f.other
        };
        let temp = match value("filament_tower_interface_print_temp") as i32 {
            -1 => value("nozzle_temperature_range_high") as i32,
            v => v,
        };
        let wait = !type1 && !self.shared && on("wait_for_temp_on_wipe_tower");
        let target = if contact && temp > 0 { temp } else { base };
        let dist = value("filament_tower_interface_pre_extrusion_dist");
        let length = value("filament_tower_interface_pre_extrusion_length");
        // Despite its name, this field is a length in mm of input filament.
        let extra = if !type1 && contact {
            value("filament_tower_interface_purge_volume") * f.area
        } else {
            0.
        };
        let cool = if !type1 && contact && temp > 0 && temp != base {
            Some(if on("enable_tower_interface_cooldown_during_tower") {
                "during"
            } else {
                "after"
            })
        } else {
            None
        };
        let pre = if contact && dist > 0. && length > 0. {
            Some(json!({"travel_mm":dist,"filament_mm":length,"volume_mm3":length*f.area}))
        } else {
            None
        };
        Some(json!({
            "travel_before_selection":!type1 && (self.shared || old.get("filament_multitool_ramming")=="1" || on("tool_change_on_wipe_tower")),
            "wait_beside_tower_c":(wait && target>0).then_some(target),
            "entry_ironing_area_mm2":if ironing{value("filament_tower_ironing_area")}else{0.},
            "contact_required":contact && !type1,
            "interface_target_c":contact.then_some(target),"restore_base_c":cool.map(|_|base),
            "restore_phase":cool,"pre_extrusion":pre,
            "interface_extra_mm3":extra,"with_interface_mm3":prime+extra
        }))
    }
}
