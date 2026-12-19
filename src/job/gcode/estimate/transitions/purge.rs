//! Static filament/nozzle assignments. Compute the material budgets before
//! any redirection to infill, support, or other objects. No extra motion is
//! added to a file that already contains the change sequence.
mod colors;
use super::{Config, Filament, Selection, number};
use crate::profile::{Details, details::field};
use serde_json::{Value, json};

pub(super) struct Volumes {
    n: usize,
    pub(super) matrix: Vec<f64>,
    normal: Vec<f64>,
    fast: Vec<f64>,
}

impl Volumes {
    pub(super) fn parse(
        profile: &Value,
        filaments: &[Filament],
        head_config: &[Details],
    ) -> Result<Self, String> {
        let n = filaments.len();
        let heads = head_config.len();
        let mut d = Details::default();
        for key in [
            "flush_volumes_matrix",
            "flush_volumes_vector",
            "flush_multiplier",
            "flush_multiplier_fast",
            "wiping_volumes_extruders",
        ] {
            if let Some(value) = profile.get(key) {
                field(key).unwrap().set_for_heads(&mut d, value, heads)?;
            }
        }
        let list = |key| {
            d.entries().find(|&(k, _)| k == key).map(|(_, v)| {
                v.iter()
                    .map(|s| s.parse::<f64>().unwrap())
                    .collect::<Vec<_>>()
            })
        };
        let scales = |key| -> Result<Vec<f64>, String> {
            let v = list(key).unwrap_or_else(|| vec![number(&d, key)]);
            match v.len() {
                1 => Ok(vec![v[0]; heads]),
                len if len == heads => Ok(v),
                _ => Err(format!(
                    "{key}: specifica un valore comune o uno per testa."
                )),
            }
        };
        let matrix = if let Some(v) = list("flush_volumes_matrix") {
            if v.len() != n * n && v.len() != heads * n * n {
                return Err(format!(
                    "flush_volumes_matrix: servono blocchi di {n} × {n} valori."
                ));
            }
            if v.len() == n * n && heads > 1 {
                v.repeat(heads)
            } else {
                v
            }
        } else if profile.get("filament_colour").is_some()
            && profile.get("flush_volumes_vector").is_none()
        {
            colors::matrix(filaments, head_config)?
        } else {
            // PresetBundle initializes missing slots from the first pair.
            // Even entries are outgoing, odd entries incoming.
            let pairs = list("flush_volumes_vector").unwrap_or_else(|| vec![140., 140.]);
            let entry = |slot: usize, side: usize| {
                pairs.get(2 * slot + side).copied().unwrap_or(pairs[side])
            };
            (0..n * n * heads)
                .map(|i| {
                    let i = i % (n * n);
                    if i / n == i % n {
                        0.
                    } else {
                        entry(i / n, 0) + entry(i % n, 1)
                    }
                })
                .collect()
        };
        Ok(Self {
            n,
            matrix,
            normal: scales("flush_multiplier")?,
            fast: scales("flush_multiplier_fast")?,
        })
    }
    pub(super) fn scale(&self, head: usize, fast: bool) -> f64 {
        if fast {
            self.fast[head]
        } else {
            self.normal[head]
        }
    }

    pub(super) fn raw(&self, head: usize, from: usize, to: usize) -> f64 {
        let size = self.n * self.n;
        let base = head * size;
        self.matrix[base + from * self.n + to]
    }
}

// GCode.cpp emits four slots, even when the small volume rounds to zero
// portions. Keep the unpartitioned flush_length in that case too.
pub(super) fn portions(volume: f64, mm: f64) -> [f64; 4] {
    let count = (volume / 135.).round().min(4.) as usize;
    let mut result = [0.; 4];
    if count > 0 {
        result[..count].fill(mm / count as f64);
    }
    result
}

impl Config {
    pub(super) fn preview_volume(&self, events: &[Selection]) -> Option<f64> {
        if self.machine.get("enable_prime_tower") != "1"
            || !self.shared
            || self.machine.get("purge_in_prime_tower") != "1"
        {
            return None;
        }
        let mut used = events
            .iter()
            .map(|e| e.slot)
            .collect::<std::collections::BTreeSet<_>>();
        if used.len() < 2 {
            return Some(0.);
        }
        if let Some(i) = (number(&self.machine, "wipe_tower_filament") as usize).checked_sub(1) {
            used.insert(i);
        }
        // WipeTower2::estimate_semm_flush_volume uses the average of row
        // maxima, folding nozzle blocks with their own normal multipliers.
        let mut sum = 0.;
        let lower = self
            .filaments
            .iter()
            .map(|f| number(&f.settings, "filament_minimal_purge_on_wipe_tower"))
            .fold(0., f64::max);
        for from in 0..self.purge.n {
            let mut max = lower;
            for to in 0..self.purge.n {
                for (head, &scale) in self.purge.normal.iter().enumerate() {
                    max = max.max(self.purge.raw(head, from, to) * scale);
                }
            }
            sum += max;
        }
        Some(sum * used.len() as f64 / self.purge.n as f64 * 0.6)
    }

    pub(super) fn change_plan(&self, e: &Selection) -> Value {
        let next = &self.filaments[e.slot];
        let to = &next.settings;
        let head = next.head;
        let mode = self.machine.get("prime_volume_mode");
        let type1 = self.machine.get("wipe_tower_type") == "type1";
        let tower = self.machine.get("enable_prime_tower") == "1";
        let same_head = e.previous.is_some_and(|p| self.filaments[p].head == head);
        let nozzle_change = same_head
            && e.previous
                .is_some_and(|p| self.filaments[p].nozzle != next.nozzle);
        let raw = e
            .resident
            .filter(|&resident| resident != e.slot)
            .map_or(0., |resident| self.purge.raw(head, resident, e.slot));
        let normal = raw * self.purge.normal[head];
        let scaled = if mode == "Fast" {
            raw * self.purge.fast[head]
        } else {
            normal
        };
        let grab = number(to, "grab_length") * 2.4;
        let available = (scaled - grab).max(0.);
        // Type2 and the generic change_filament_gcode branch use the
        // ordinary multiplier even in Fast mode. The type1 planner uses
        // the selected multiplier and a minimum for nonzero flushes.
        let volume = if tower && type1 {
            if available < 1e-6 {
                0.
            } else {
                available.max(100.)
            }
        } else {
            (normal - grab).max(0.)
        };
        let mm = volume / next.area;
        let prime = if !tower || e.previous.is_none() {
            0.
        } else if type1 {
            if mode == "Saving" {
                15.
            } else {
                number(
                    to,
                    if nozzle_change {
                        "filament_prime_volume_nc"
                    } else {
                        "filament_prime_volume"
                    },
                )
            }
        } else if self.shared && self.machine.get("purge_in_prime_tower") == "1" {
            normal.max(number(to, "filament_minimal_purge_on_wipe_tower"))
        } else {
            number(&self.machine, "prime_volume")
        };
        let retraction = |i: usize, key| {
            self.filaments[i]
                .settings
                .tool_value(key)
                .parse::<f64>()
                .unwrap()
        };
        let old = e
            .previous
            .map_or(0., |i| retraction(i, "retract_length_toolchange"));
        let extra = e
            .previous
            .map_or(0., |i| retraction(i, "retract_restart_extra_toolchange"));
        let nc = e.previous.map_or(0., |i| {
            number(&self.filaments[i].settings, "filament_retract_length_nc")
        });
        let speed = to.flush_speed(next.max_flow);
        let preparation = if tower && type1 && (!same_head || nozzle_change) {
            e.previous
                .map(|i| self.prepare_change(i, same_head, e.first))
        } else {
            None
        };
        json!({
            "resident":e.resident,"nozzle":next.nozzle,"nozzle_change":nozzle_change,
            "old_retract_length_toolchange":old,"new_retract_length_toolchange":retraction(e.slot,"retract_length_toolchange"),
            "restart_extra_mm":extra,"restart_mm":old+extra,"filament_retract_length_nc":nc,
            "long_retraction_when_cut":to.tool_value("long_retractions_when_cut")=="1",
            "retraction_distance_when_cut":retraction(e.slot,"retraction_distances_when_cut"),
            "long_retraction_when_ec":to.get("long_retractions_when_ec")=="1",
            "retraction_distance_when_ec":number(to,"retraction_distances_when_ec"),
            "matrix_mm3":raw,"scaled_mm3":scaled,"flush_mm3":volume,"flush_length":mm,
            "first_flush_volume":mm/2.,"second_flush_volume":mm/2.,"flush_lengths":portions(volume,mm),
            "flush_temperature_c":to.flush_temperature(),"flush_speed_mm3_s":speed,
            "tower_change":self.tower_change(e,prime),"tower_mm3":prime,"type1_preparation":preparation,
            "cooling_before_tower_c":if tower && type1 && !e.first{number(to,"filament_cooling_before_tower")}else{0.}
        })
    }

    // WipeTower.cpp keeps separate parameters for an extruder change
    // and a nozzle change within a head. The exiting material is rammed.
    fn prepare_change(&self, slot: usize, nc: bool, first: bool) -> Value {
        let old = &self.filaments[slot];
        let get = |ec_key, nc_key| number(&old.settings, if nc { nc_key } else { ec_key });
        let length = get("filament_change_length", "filament_change_length_nc");
        let travel = get(
            "filament_ramming_travel_time",
            "filament_ramming_travel_time_nc",
        );
        let flow = get(
            "filament_ramming_volumetric_speed",
            "filament_ramming_volumetric_speed_nc",
        );
        let flow = if flow == -1. { old.max_flow } else { flow };
        let target = get(
            "filament_pre_cooling_temperature",
            "filament_pre_cooling_temperature_nc",
        );
        let rate = self.rates[old.head][1];
        let temp = if first { old.first } else { old.other };
        let cooling = if self.thermal && target > 0. && rate > 0. {
            Some((f64::from(temp) - target).max(0.) / rate)
        } else {
            None
        };
        json!({"change_length_mm":length,"change_volume_mm3":length*old.area,
            "ramming_speed_mm_s":flow/old.area,"ramming_travel_s":if length>0.{travel}else{0.},
            "precool_target_c":if self.thermal{target}else{0.},"precool_s":cooling})
    }
}
