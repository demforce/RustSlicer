//! Nominal filament-axis moves from WipeTower2. They explain the material
//! change, but must never be added on top of moves in a reference export.
use super::{Config, number};
use crate::profile::details::ramming_parameters;
use serde_json::{Value, json};

#[derive(Default)]
struct Sequence {
    stages: Vec<Value>,
    time: f64,
}

impl Sequence {
    fn push(&mut self, phase: &str, mm: f64, speed: f64) -> Result<(), String> {
        if mm == 0. {
            return Ok(());
        }
        let seconds = mm.abs() / speed;
        if speed <= 0. || !seconds.is_finite() || !(self.time + seconds).is_finite() {
            return Err(format!("Velocità non valida per la fase {phase}."));
        }
        self.time += seconds;
        self.stages
            .push(json!({"phase":phase,"e_mm":mm,"speed_mm_s":speed,"seconds":seconds}));
        Ok(())
    }
}

impl Config {
    pub(super) fn exchange(&self, old: usize, new: usize) -> Result<Value, String> {
        let machine = &self.machine;
        let from = &self.filaments[old].settings;
        let to = &self.filaments[new].settings;
        if !self.shared {
            let flow = number(from, "filament_multitool_ramming_flow");
            let volume = number(from, "filament_multitool_ramming_volume");
            if from.get("filament_multitool_ramming") != "1" || flow == 0. || volume == 0. {
                return Ok(Value::Null);
            }
            if !(volume / flow).is_finite() {
                return Err("Durata di compressione non valida.".into());
            }
            return Ok(json!({"ramming_mm3":volume,"ramming_s":volume/flow,
                "width_factor":2.,"step_factor":1.,"stages":[]}));
        }
        if machine.get("enable_filament_ramming") != "1" {
            return Ok(Value::Null);
        }
        let params = ramming_parameters(from.get("filament_ramming_parameters")).unwrap();
        let flows = &params[2..];
        let length = number(machine, "cooling_tube_length");
        let center = number(machine, "cooling_tube_retraction") + length / 2.;
        let park = number(machine, "parking_pos_retraction");
        let load = park + number(machine, "extra_loading_move");
        let speed = number(from, "filament_unloading_speed");
        let mut seq = Sequence::default();
        if center > 0. {
            seq.push(
                "unload",
                -15.,
                number(from, "filament_unloading_speed_start"),
            )?;
            let rest = 15. - center;
            for (part, ratio) in [(0.7, 1.), (0.2, 0.5), (0.1, 0.3)] {
                seq.push("unload", part * rest, ratio * speed)?;
            }
        }
        let count = number(from, "filament_cooling_moves") as usize;
        if count > 0 && length > 0. {
            let start = number(from, "filament_cooling_initial_speed");
            let end = number(from, "filament_cooling_final_speed");
            let stamp = number(from, "filament_stamping_distance");
            let step = (end - start) / (2 * count - 1) as f64;
            for i in 0..count {
                if i > 0 && stamp > 0. {
                    let dist = stamp + length / 2.;
                    let forward = number(from, "filament_stamping_loading_speed");
                    // Only the last 5 mm use the fast X pass. Short stamps
                    // are aggregated because their split depends on tower XY.
                    seq.push("stamp", (dist - 5.).max(0.), forward)?;
                    seq.push("stamp", dist.min(5.), forward)?;
                    seq.push("stamp", -dist, speed)?;
                }
                let forward = start + step * (2 * i) as f64;
                seq.push("cool", length, forward)?;
                seq.push("cool", -length, forward + step)?;
            }
        }
        let delay = number(from, "filament_toolchange_delay");
        if delay > 0. {
            seq.stages
                .push(json!({"phase":"wait","seconds":delay,"e_mm":0.}));
            seq.time += delay;
        }
        seq.push("park", center - park, 2000. / 60.)?;
        let speed = number(to, "filament_loading_speed");
        seq.push(
            "load",
            0.2 * load,
            number(to, "filament_loading_speed_start"),
        )?;
        seq.push("load", 0.7 * load, speed)?;
        seq.push("load", 0.1 * load, 0.1 * speed)?;
        Ok(
            json!({"ramming_mm3":flows.iter().sum::<f64>()*0.25,"ramming_s":flows.len() as f64*0.25,
            "width_factor":params[0]/100.,"step_factor":params[1]/100.,
            "transport_s":seq.time,"stages":seq.stages}),
        )
    }
}
