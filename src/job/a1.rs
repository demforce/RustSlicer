//! Model block only. Studio renders the machine sequences for the same plate.
use super::{Job, Move, Point2};
use std::{collections::BTreeMap, f64::consts::PI, fmt::Write};

fn length(m: &Move) -> f64 {
    (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1])
}

// Keep closed perimeter chains intact. Group horizontal infill by span,
// so the head finishes one side of a hole before crossing to the other.
fn strokes(moves: &[Move]) -> Vec<(Point2, Point2)> {
    let mut walls = Vec::new();
    let mut rows = Vec::new();
    for chain in moves.split(|m| !m.extrude) {
        if let [row] = chain {
            rows.push((row.from, row.to));
        } else {
            walls.extend(chain.iter().map(|m| (m.from, m.to)));
        }
    }
    rows.sort_by(|(a, b), (c, d)| {
        a[0].total_cmp(&c[0])
            .then(b[0].total_cmp(&d[0]))
            .then(a[1].total_cmp(&c[1]))
    });
    for (a, b) in rows {
        let last = walls.last().map_or(a, |s| s.1);
        let distance = |p: Point2| (last[0] - p[0]).hypot(last[1] - p[1]);
        walls.push(if distance(a) <= distance(b) {
            (a, b)
        } else {
            (b, a)
        });
    }
    walls
}

fn feed(speed: f64) -> u32 {
    (60. * speed).floor() as u32
}

impl Job {
    /// Experimental offline comparison for the single-filament A1 bench profile.
    /// Input is the effective CONFIG_BLOCK of the matching Bambu Studio export.
    /// The output requires the corresponding startup and shutdown blocks.
    pub fn a1_planar_body(&self, config: &str) -> Result<String, String> {
        if self.non_planar
            || self.width != 0.4
            || self.layers.iter().any(|l| {
                (l.thickness - 0.2).abs() > 1e-6
                    || l.moves.is_empty()
                    || l.moves
                        .iter()
                        .any(|m| m.to.iter().any(|v| !(0.2..=255.8).contains(v)))
            })
        {
            return Err("Il confronto A1 richiede strati planari pieni da 0,20 mm e linee da 0,40 mm entro il piatto.".into());
        }
        let params: BTreeMap<_, _> = config
            .lines()
            .filter_map(|s| s.strip_prefix("; ")?.split_once(" = "))
            .collect();
        for (k, v) in [
            ("printer_settings_id", "Bambu Lab A1 0.4 nozzle"),
            ("filament_settings_id", "\"Bambu PLA Basic @BBL A1\""),
            ("print_settings_id", "0.20mm Standard @BBL A1"),
            ("curr_bed_type", "Textured PEI Plate"),
            ("nozzle_diameter", "0.4"),
            ("line_width", "0.4"),
            ("layer_height", "0.2"),
            ("filament_diameter", "1.75"),
            ("retract_restart_extra", "0"),
            ("use_firmware_retraction", "0"),
            ("retract_when_changing_layer", "1"),
            ("slow_down_for_layer_cooling", "1"),
            ("print_flow_ratio", "1"),
            ("initial_layer_flow_ratio", "1"),
        ] {
            if params.get(k) != Some(&v) {
                return Err(format!("Profilo A1 incompatibile: {k}"));
            }
        }
        // Studio lists normal and silent axis limits in that order.
        let read = |key: &str, max: f64| {
            params
                .get(key)
                .and_then(|v| {
                    let s = if key.starts_with("machine_max_") {
                        v.split(',').next()?
                    } else {
                        v
                    };
                    s.parse::<f64>().ok()
                })
                .filter(|v| (0.1..=max).contains(v))
                .ok_or_else(|| format!("Parametro A1 mancante o fuori intervallo: {key}"))
        };
        let temp = |key, min, max| {
            let t = read(key, max)?;
            if t < min || t.fract() != 0. {
                return Err(format!("Temperatura A1 non valida: {key}"));
            }
            Ok(t as u32)
        };
        let nozzle = temp("nozzle_temperature_initial_layer", 190., 240.)?;
        let bed = temp("textured_plate_temp_initial_layer", 40., 80.)?;
        let next_nozzle = temp("nozzle_temperature", 190., 240.)?;
        let next_bed = temp("textured_plate_temp", 40., 80.)?;
        let xy = read("machine_max_speed_x", 500.)?.min(read("machine_max_speed_y", 500.)?);
        let e = read("machine_max_speed_e", 30.)?;
        let z_feed = feed(read("machine_max_speed_z", 30.)?.min(10.));
        let travel = feed(read("travel_speed", 1000.)?.min(xy));
        let retract = read("retraction_length", 2.)?;
        let pull = feed(read("retraction_speed", 100.)?.min(e));
        let push = feed(read("deretraction_speed", 100.)?.min(e));
        let threshold = read("retraction_minimum_travel", 10.)?;
        let lift = read("z_hop", 2.)?;
        let area = PI * 0.875_f64.powi(2);
        let section = self.width * 0.2 * read("filament_flow_ratio", 1.2)?;
        let flow = read("filament_max_volumetric_speed", 21.)?.min(e * area);
        let speed_limit = xy.min(flow / section);
        let cooling = read("slow_down_layer_time", 120.)?;
        let minimum = read("slow_down_min_speed", 100.)?;
        let fan = (read("fan_max_speed", 100.)? * 255. / 100.).round() as u32;
        let fan_delay = read("close_fan_the_first_x_layers", 100.)? as usize;
        let acceleration = read("machine_max_acceleration_x", 12000.)?
            .min(read("machine_max_acceleration_y", 12000.)?)
            .min(read("machine_max_acceleration_extruding", 12000.)?);
        let mut out = format!(
            "; EXPERIMENTAL A1 MODEL ONLY - OFFLINE\nG21\nG90\nM83\nM190 S{bed}\nM109 S{nozzle}\n"
        );
        let mut last = [0_f64; 2];
        for (i, l) in self.layers.iter().enumerate() {
            if l.z + lift > 256. {
                return Err("Rialzo Z oltre il volume A1.".into());
            }
            // One conservative feed for all features of this layer. Ignore
            // travel time when reducing feed for small layers.
            let (speed, accel) = if i == 0 {
                (
                    read("initial_layer_speed", 500.)?
                        .min(read("initial_layer_infill_speed", 500.)?),
                    read("initial_layer_acceleration", 12000.)?,
                )
            } else {
                (
                    read("outer_wall_speed", 500.)?
                        .min(read("internal_solid_infill_speed", 500.)?)
                        .min(read("top_surface_speed", 500.)?),
                    read("outer_wall_acceleration", 12000.)?
                        .min(read("default_acceleration", 12000.)?)
                        .min(read("top_surface_acceleration", 12000.)?),
                )
            };
            let distance: f64 = l.moves.iter().filter(|m| m.extrude).map(length).sum();
            let print_feed = feed(speed_limit.min(speed).min(minimum.max(distance / cooling)));
            let z = l.z;
            writeln!(
                out,
                "; CHANGE_LAYER\n; Z_HEIGHT: {z:.6}\n; LAYER_HEIGHT: 0.2"
            )
            .unwrap();
            if i == 1 {
                writeln!(out, "M140 S{next_bed}\nM104 S{next_nozzle}").unwrap();
            }
            let pwm = if i < fan_delay { 0 } else { fan };
            writeln!(out, "M106 S{pwm}\nM204 S{}", acceleration.min(accel) as u32).unwrap();
            for (j, ([a, b], [x, y])) in strokes(&l.moves).into_iter().enumerate() {
                let d = (last[0] - a).hypot(last[1] - b);
                if j == 0 || d >= threshold {
                    writeln!(out, "G1 E-{retract} F{pull}\nG1 Z{:.6} F{z_feed}", z + lift).unwrap();
                    writeln!(
                        out,
                        "G1 X{a:.6} Y{b:.6} F{travel}\nG1 Z{z:.6} F{z_feed}\nG1 E{retract} F{push}"
                    )
                    .unwrap();
                } else if d > 0. {
                    writeln!(out, "G1 X{a:.6} Y{b:.6} F{travel}").unwrap();
                }
                let filament = (x - a).hypot(y - b) * section / area;
                writeln!(out, "G1 X{x:.6} Y{y:.6} E{filament:.8} F{print_feed}").unwrap();
                last = [x, y];
            }
        }
        // The Studio ending expects a retracted extruder and performs its own Z lift.
        writeln!(out, "G1 E-{retract} F{pull}\nM106 S0").unwrap();
        Ok(out)
    }
}
