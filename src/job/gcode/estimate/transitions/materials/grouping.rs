//! Offline assignment suggestions. Keep the supplied physical map intact so
//! scripts, nozzle variants and tower budgets still describe the input job.
use super::super::column;
use super::{
    Plan, Value, json,
    order::{Group, Ordering, State},
};

const FLUSH_TO_SECONDS: f64 = 1.26 * 180. * 2. / 1000.;

#[derive(Default)]
struct Cost {
    flush: f64,
    transport: f64,
    print: f64,
}
impl Cost {
    fn score(&self) -> f64 {
        self.flush * FLUSH_TO_SECONDS + self.transport + self.print
    }
    fn report(&self) -> Value {
        json!({"flush_mm3":self.flush,"transport_s":self.transport,"print_s":self.print,"score":self.score()})
    }
}

struct Candidate {
    map: Vec<Group>,
    orders: Vec<Vec<usize>>,
    state: State,
    cost: Cost,
    deviation: usize,
}

fn slots(ids: &[usize]) -> u64 {
    ids.iter().fold(0, |mask, &id| mask | (1u64 << id))
}

// Print time is per job, not per layer. Upstream's Orca 2.5.4 context
// supplies an empty matrix. Permit explicit measurements for offline trials.
fn measurements(profile: &Value, n: usize, heads: usize) -> Result<Vec<Vec<f64>>, String> {
    let Some(value) = profile.get("group_print_seconds") else {
        return Ok(Vec::new());
    };
    let invalid = || {
        format!("group_print_seconds: servono {n} righe di {heads} tempi non negativi in secondi.")
    };
    let rows = value
        .as_array()
        .filter(|v| v.len() == n)
        .ok_or_else(invalid)?;
    rows.iter()
        .map(|row| {
            row.as_array()
                .filter(|r| r.len() == heads)
                .ok_or_else(invalid)?
                .iter()
                .map(|x| {
                    x.as_f64()
                        .filter(|s| (0.0..=1e12).contains(s))
                        .ok_or_else(invalid)
                })
                .collect()
        })
        .collect()
}

struct Solver<'a> {
    order: Ordering<'a>,
    load: f64,
    unload: f64,
    times: Vec<Vec<f64>>,
}

impl Solver<'_> {
    fn evaluate(
        &mut self,
        map: Vec<Group>,
        orders: Vec<Vec<usize>>,
        initial: &State,
        ids: &[usize],
    ) -> Candidate {
        let mut state = initial.clone();
        let mut cost = Cost::default();
        for &id in ids {
            if let Some(row) = self.times.get(id) {
                cost.print += row[map[id].0];
            }
        }
        // One nozzle and one AMS channel per head, without preloading.
        // On reassignment a filament cannot stay loaded on both heads.
        // A retracted spool leaves pigment in its previous nozzle.
        // Keep that colour for purge accounting until the nozzle is reused.
        for (&group, &id) in &state.loaded {
            if map[id] != group && state.retracted.insert(group) {
                cost.transport += self.unload;
            }
        }
        for layer in &orders {
            let mut flush = [0f32; 2];
            for &id in layer {
                let group = map[id];
                let head = group.0;
                let old = state.loaded.insert(group, id);
                state.last = Some(group);
                let retracted = state.retracted.remove(&group);
                if old == Some(id) && !retracted {
                    continue;
                }
                if let Some(prev) = old {
                    if !retracted {
                        cost.transport += self.unload;
                    }
                    if prev != id {
                        flush[head] += self.order.weights(head)[prev][id];
                    }
                }
                cost.transport += self.load;
            }
            // ToolOrderUtils uses an integer cost accumulator per nozzle.
            cost.flush += flush.iter().map(|x| x.trunc() as f64).sum::<f64>();
        }
        Candidate {
            map,
            orders,
            state,
            cost,
            deviation: 0,
        }
    }
}

impl Plan {
    pub(super) fn grouping(
        &self,
        profile: &Value,
        layers: &[Vec<usize>],
        baseline: &[Vec<usize>],
        single_region: bool,
        mixed_used: bool,
    ) -> Result<Option<Value>, String> {
        if ![
            "group_algo_with_time",
            "enable_filament_dynamic_map",
            "group_print_seconds",
            "filament_map_mode",
        ]
        .iter()
        .any(|k| profile.get(k).is_some())
        {
            return Ok(None);
        }
        let cfg = &self.config;
        let n = cfg.filaments.len();
        let heads = &cfg.hardware.heads;
        let measured = measurements(profile, n, heads.len())?;
        let auto = self.options.get("filament_map_mode") == "Auto For Flush";
        let diameters = profile
            .get("nozzle_diameter")
            .and_then(Value::as_array)
            .map_or(1, Vec::len);
        // Print::is_dynamic_group_reorder checks the slots before resolution.
        let dynamic =
            !mixed_used && self.enabled("enable_filament_dynamic_map") && auto && diameters > 1;
        let with_time = self.enabled("group_algo_with_time") && auto && !dynamic;
        let mut result = json!({"dynamic_eligible":dynamic,"group_with_time":with_time,
            "measured_times":with_time&&!measured.is_empty(),"mode":self.options.get("filament_map_mode")});
        let unsupported = if !auto {
            Some("fixed_or_match_mode")
        } else if heads.len() != 2 {
            Some("requires_two_heads")
        } else if heads.iter().enumerate().any(|(i, h)| {
            let mut ids = cfg
                .filaments
                .iter()
                .filter(|f| f.head == i)
                .map(|f| f.nozzle);
            let first = ids.next();
            h.maximum != 1 || ids.any(|id| Some(id) != first)
        }) {
            Some("multiple_nozzles")
        } else if (heads[0].diameter - heads[1].diameter).abs() > 1e-6
            || heads[0].physical == heads[1].physical
        {
            Some("incompatible_heads")
        } else {
            None
        };
        if let Some(reason) = unsupported {
            result["status"] = json!(reason);
            return Ok(Some(result));
        }
        let mut solver = Solver {
            order: Ordering::new(cfg, &self.options, single_region),
            load: cfg.load as f32 as f64,
            unload: cfg.unload as f32 as f64,
            times: if with_time { measured } else { Vec::new() },
        };
        solver.order.per_nozzle = true;
        let allowed = (0..n)
            .map(|id| {
                let Some(v) = column(profile, "filament_printable", id, n)? else {
                    return Ok(3u32);
                };
                v.as_str()
                    .map_or_else(|| v.to_string(), str::to_owned)
                    .parse::<u32>()
                    .ok()
                    .filter(|&x| x <= i32::MAX as u32)
                    .ok_or_else(|| format!("filament_printable: maschera non valida per T{id}."))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let limits = [0, 1].map(|h| heads[h].group_limit.min(n as u64) as usize);
        // Nozzle ids may be global (0,1) or local (0,0). Use a canonical
        // group within each of the two single-nozzle heads.
        let mut current: Vec<Group> = cfg.filaments.iter().map(|f| (f.head, 0)).collect();
        let mut state = State::default();
        let all = layers.iter().fold(0, |mask, ids| mask | slots(ids));
        let members = |mask: u64| {
            (0..n)
                .filter(|id| mask & (1u64 << id) != 0)
                .collect::<Vec<_>>()
        };
        let original = solver.evaluate(current.clone(), baseline.to_vec(), &state, &members(all));
        result["input_cost"] = original.cost.report();
        let mut total = Cost::default();
        let mut ranges: Vec<Value> = Vec::new();
        let mut first_head = vec![None; n];
        let mut start = 0;
        let mut budget = 1_000_000usize;
        while start < layers.len() {
            let mask = if dynamic { slots(&layers[start]) } else { all };
            let mut end = if dynamic { start + 1 } else { layers.len() };
            while end < layers.len() && slots(&layers[end]) == mask {
                end += 1
            }
            let ids = members(mask);
            // Bound both the exponential search and repeated long-layer work.
            if ids.len() > 10 || budget < (end - start).saturating_mul(1 << ids.len()) {
                result["status"] = json!("search_limit");
                return Ok(Some(result));
            }
            budget -= (end - start) * (1 << ids.len());
            let mut best: Option<Candidate> = None;
            let mut count = 0;
            for bits in 0usize..(1 << ids.len()) {
                let second = bits.count_ones() as usize;
                if second > limits[1] || ids.len() - second > limits[0] {
                    continue;
                }
                let head = |i: usize| (bits >> i) & 1;
                if ids
                    .iter()
                    .enumerate()
                    .any(|(i, &id)| allowed[id] & (1 << head(i)) == 0)
                {
                    continue;
                }
                let mut map = current.clone();
                let mut deviation = 0;
                for (i, &id) in ids.iter().enumerate() {
                    map[id].0 = head(i);
                    deviation += usize::from(map[id] != current[id]);
                }
                let orders = solver.order.range(&layers[start..end], start, &map, &state);
                let mut candidate = solver.evaluate(map, orders, &state, &ids);
                candidate.deviation = deviation;
                count += 1;
                if best.as_ref().is_none_or(|b| {
                    (candidate.cost.score(), deviation) < (b.cost.score(), b.deviation)
                }) {
                    best = Some(candidate);
                }
            }
            let Some(best) = best else {
                result["status"] = json!("no_feasible_assignment");
                result["failed_layer"] = json!(start);
                return Ok(Some(result));
            };
            current = best.map;
            if dynamic {
                for &id in &ids {
                    first_head[id].get_or_insert((ranges.len(), current[id].0 + 1));
                }
            }
            state = best.state;
            total.flush += best.cost.flush;
            total.transport += best.cost.transport;
            total.print += best.cost.print;
            ranges.push(
                json!({"first_layer":start,"last_layer":end-1,"slots":ids,"candidates":count,
                "filament_map":current.iter().map(|g|g.0+1).collect::<Vec<_>>(),
                "orders":best.orders,"cost":best.cost.report()}),
            );
            start = end;
        }
        // ToolOrdering backfills a slot before first use with its first
        // assigned nozzle, or nozzle zero for a permanently idle slot.
        if dynamic {
            for (id, first) in first_head.into_iter().enumerate() {
                let (until, head) = first.unwrap_or((ranges.len(), 1));
                for range in &mut ranges[..until] {
                    range["filament_map"][id] = json!(head);
                }
            }
        }
        result["status"] = json!(if dynamic { "dynamic" } else { "static" });
        result["suggested_cost"] = total.report();
        result["ranges"] = Value::Array(ranges);
        Ok(Some(result))
    }
}
