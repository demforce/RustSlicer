//! Filament-change script previews. Keep the cutter route and script
//! output entirely outside the printable path and the motion estimator.
use super::{Job, Plan, Value, json, number};
use crate::{bed::coordinates, job::gcode::layer_change::ChangeTemplate, profile::Details};

type Points = [[f64; 2]; 3];

fn route(options: &Details, profile: &Value, job: Option<&Job>) -> Result<Points, String> {
    let points = coordinates("start_end_points", &json!(options.get("start_end_points")))?;
    let y = if let Some(value) = profile.get("bed_exclude_area") {
        let zone = coordinates("bed_exclude_area", value)?;
        (zone.len() == 4).then(|| zone[2].y + 2.)
    } else {
        job.and_then(|j| j.motion.bed.cutter_y)
    };
    let ([start, end], Some(y)) = (points.as_slice(), y) else {
        return Ok([[54., 0.], [54., 0.], [54., 245.]]);
    };
    // get_path_of_change_filament uses [0,255] and 2 mm padding.
    // A single model leaves at most two available intervals.
    let mut left = true;
    let mut intervals = Vec::new();
    let mut lower = 0.;
    if let Some(job) = job {
        let bounds = job.model_bounds;
        left = !(bounds.min().x < start.x && bounds.min().y < y);
        if bounds.min().x > 2. {
            intervals.push((0., bounds.min().x - 2.));
        }
        lower = bounds.max().x + 2.;
    }
    intervals.push((lower, 255.));
    let mut x = 255.;
    for (lo, hi) in intervals {
        if lo > end.x {
            if (end.x - x).abs() >= lo - end.x {
                x = lo;
            }
            break;
        }
        if hi >= end.x {
            x = end.x;
            break;
        }
        if left || hi >= start.x {
            x = hi;
        }
    }
    Ok(if x < start.x {
        [[start.x, y], [x, y], [x, end.y]]
    } else {
        [[x, 0.], [x, 0.], [x, end.y]]
    })
}

fn selects(text: &str, to: usize) -> bool {
    text.lines()
        .filter_map(|line| {
            let rest = line.trim_start().strip_prefix('T')?.trim_start();
            let n = rest.bytes().take_while(u8::is_ascii_digit).count();
            rest[..n].parse::<usize>().ok()
        })
        .next_back()
        == Some(to)
}

fn scalar(v: &Value, key: &str, default: f64, maximum: f64) -> Result<f64, String> {
    let Some(value) = v.get(key) else {
        return Ok(default);
    };
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|f| (0.001..=maximum).contains(f))
        .ok_or_else(|| format!("{key}: altezza non valida."))
}

// Machine defaults are per head. Filament overrides are indexed by T and
// may explicitly inherit the machine value with Orca's nil sentinel.
fn lengths(plan: &Plan, profile: &Value, key: &str, default: f64) -> Result<Vec<f64>, String> {
    let c = &plan.config;
    let override_key = format!("filament_{key}");
    c.filaments
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let local = super::super::column(profile, &override_key, i, c.filaments.len())?
                .filter(|v| !v.is_null() && *v != "nil" && *v != "null");
            let base = super::super::column(profile, key, f.head, c.hardware.heads.len())?;
            let Some(value) = local.or(base) else {
                return Ok(default);
            };
            value
                .as_f64()
                .or_else(|| value.as_str()?.parse().ok())
                .filter(|v| (0.0..=1000.).contains(v))
                .ok_or_else(|| format!("{key}: lunghezza non valida per T{i}."))
        })
        .collect()
}

pub(super) struct Preview<'a> {
    pub points: Points,
    pub scripts: Vec<Value>,
    plan: &'a Plan,
    job: Option<&'a Job>,
    template: Option<ChangeTemplate>,
    vars: Value,
    layer_height: f64,
    first_height: f64,
    previous: Option<usize>,
    ordinal: usize,
    bytes: usize,
}

impl<'a> Preview<'a> {
    pub(super) fn new(
        plan: &'a Plan,
        profile: &Value,
        job: Option<&'a Job>,
        orders: &[Vec<usize>],
    ) -> Result<Self, String> {
        let c = &plan.config;
        let mut data = job.map(|j| j.motion.details.clone()).unwrap_or_default();
        for key in [
            "start_end_points",
            "change_filament_gcode",
            "print_sequence",
        ] {
            if let Some(value) = profile.get(key) {
                super::field(key).unwrap().set(&mut data, value)?;
            }
        }
        let points = route(&data, profile, job)?;
        let text = data.get("change_filament_gcode");
        let template = if text.trim().is_empty() || c.filaments.len() == 1 {
            None
        } else {
            Some(ChangeTemplate::parse(text)?)
        };
        let layer_height = job.map_or_else(
            || scalar(profile, "layer_height", 0.2, 100.),
            |j| Ok(j.model_height),
        )?;
        let first_height = job.map_or_else(
            || scalar(profile, "initial_layer_print_height", layer_height, 100.),
            |j| Ok(j.layers[0].thickness),
        )?;
        let relative = match profile.get("use_relative_e_distances") {
            Some(v) if v == true || v == 1 || v == "1" || v == "true" => true,
            Some(v) if v == false || v == 0 || v == "0" || v == "false" => false,
            None => job.is_none_or(|j| j.motion.gcode.relative),
            _ => return Err("use_relative_e_distances: atteso un valore booleano.".into()),
        };
        let mut vars = Value::Null;
        if template.is_some() {
            let (bed, volume) = super::material_bed(profile, job)?;
            let bounds = bed.bounds(volume);
            let height = scalar(profile, "printable_height", volume.z, 10000.)?;
            let mut dynamics = job.map(|j| j.motion.dynamics).unwrap_or_default();
            for key in ["initial_layer_acceleration", "default_acceleration"] {
                if let Some(value) = profile.get(key) {
                    dynamics.apply(key, value)?;
                }
            }
            let mut last = None;
            let changes = orders
                .iter()
                .flatten()
                .filter(|&&slot| last.replace(slot) != Some(slot))
                .count()
                .saturating_sub(1);
            vars = json!({"fan_speed":0,"total_layer_count":job.map_or(orders.len(), |j| j.physical_layers),"relative_e_axis":relative,
            "initial_layer_print_height":first_height,"first_layer_height":first_height,"layer_height":layer_height,
            "nozzle_temperature":c.filaments.iter().map(|f|f.other).collect::<Vec<_>>(),
            "nozzle_temperature_initial_layer":c.filaments.iter().map(|f|f.first).collect::<Vec<_>>(),
            "filament_map":c.filaments.iter().map(|f|f.head+1).collect::<Vec<_>>(),
            "filament_type":c.filaments.iter().map(|f|f.settings.get("filament_type")).collect::<Vec<_>>(),
            "filament_max_volumetric_speed":c.filaments.iter().map(|f|f.max_flow).collect::<Vec<_>>(),
            "nozzle_temperature_range_high":c.filaments.iter().map(|f|number(&f.settings,"nozzle_temperature_range_high") as i32).collect::<Vec<_>>(),
            "nozzle_diameter":c.hardware.heads.iter().map(|h|h.diameter).collect::<Vec<_>>(),
            "flush_volumetric_speeds":c.filaments.iter().map(|f|f.settings.flush_speed(f.max_flow)).collect::<Vec<_>>(),
            "flush_temperatures":c.filaments.iter().map(|f|f.settings.flush_temperature()).collect::<Vec<_>>()});
            vars["total_toolchanges"] = json!(changes);
            vars["print_sequence"] = json!(data.get("print_sequence"));
            vars["printable_height"] = json!(height);
            vars["max_print_height"] = json!(height as i32);
            vars["print_bed_max"] = json!([bounds.max().x, bounds.max().y]);
            vars["print_bed_min"] = json!([bounds.min().x, bounds.min().y]);
            vars["default_acceleration"] = json!([dynamics.acceleration.default]);
            vars["initial_layer_acceleration"] = json!([dynamics.acceleration.first]);
            vars["enable_prime_tower"] = json!(c.machine.get("enable_prime_tower") == "1");
            vars["long_retractions_when_cut"] = json!(
                c.filaments
                    .iter()
                    .map(|f| f.settings.tool_value("long_retractions_when_cut") == "1")
                    .collect::<Vec<_>>()
            );
            for key in [
                "retraction_distances_when_cut",
                "retract_length_toolchange",
                "retract_restart_extra_toolchange",
                "filament_cooling_before_tower",
            ] {
                vars[key] = json!(
                    c.filaments
                        .iter()
                        .map(|f| f.settings.tool_value(key).parse::<f64>().unwrap())
                        .collect::<Vec<_>>()
                );
            }
            vars["retraction_length"] = json!(lengths(plan, profile, "retraction_length", 0.8)?);
            vars["z_hop"] = json!(lengths(plan, profile, "z_hop", 0.4)?);
            vars["temperature"] = vars["nozzle_temperature"].clone();
            vars["first_layer_temperature"] = vars["nozzle_temperature_initial_layer"].clone();
            for (i, [x, y]) in points.iter().enumerate() {
                vars[format!("travel_point_{}_x", i + 1)] = json!(*x as f32);
                vars[format!("travel_point_{}_y", i + 1)] = json!(*y as f32);
            }
        }
        Ok(Self {
            plan,
            job,
            points,
            template,
            vars,
            layer_height,
            first_height,
            previous: None,
            ordinal: 0,
            bytes: 0,
            scripts: vec![],
        })
    }

    pub(super) fn prime(&mut self, sections: &[Value]) -> Result<(), String> {
        self.vars["has_single_extruder_multi_material_priming"] = json!(!sections.is_empty());
        for section in sections {
            let to = section["to"].as_u64().unwrap() as usize;
            let c = &self.plan.config;
            let volume = self.previous.map_or(0., |old| {
                let h = c.filaments[to].head;
                (c.purge.raw(h, old, to) * c.purge.scale(h, false)
                    - 2.4 * number(&c.filaments[to].settings, "grab_length"))
                .max(0.)
            });
            self.push(to, None, volume)?;
        }
        Ok(())
    }

    pub(super) fn push(
        &mut self,
        to: usize,
        layer: Option<usize>,
        volume: f64,
    ) -> Result<(), String> {
        let Some(template) = &self.template else {
            return Ok(());
        };
        let c = &self.plan.config;
        let from = self.previous.replace(to);
        let old = from.map(|i| &c.filaments[i]);
        let next = &c.filaments[to];
        let manual = self.plan.enabled("manual_filament_change");
        self.ordinal += 1;
        if self.ordinal == 1 {
            self.vars["initial_tool"] = json!(to);
            if manual {
                return Ok(());
            }
        }
        let z = layer.map_or(self.first_height, |i| {
            self.job
                .map_or(self.first_height + i as f64 * self.layer_height, |job| {
                    job.layers[i].z
                })
        });
        let index = layer.map_or(-1, |i| i as i32);
        let vars = &mut self.vars;
        let previous = from.map_or(-1, |i| i as i32);
        let old_head = old.map_or(-1, |f| f.head as i32);
        let nozzle = |f: &super::super::Filament| {
            if c.hardware.heads[f.head].maximum > 1 {
                f.nozzle
            } else {
                f.head as i32
            }
        };
        let feed = |speed: f64| match (speed * 60. / next.area) as i32 {
            0 => 100,
            n => n,
        };
        let volume = volume.max(0.);
        let length = volume / next.area;
        let tower1 = c.machine.get("enable_prime_tower") == "1"
            && c.machine.get("wipe_tower_type") == "type1";
        // GCode.cpp's first tower implementation advances its counter only
        // for automatic tool selections after the initial selection.
        let count = if manual && tower1 { 2 } else { self.ordinal };
        let startup = from.is_none() && vars["has_single_extruder_multi_material_priming"] != true;
        let print_z = if startup { 0. } else { z };
        let lift = if tower1 && layer.is_some() {
            from.map_or(0., |i| vars["z_hop"][i].as_f64().unwrap())
        } else {
            0.
        };
        let retract = |i: usize| {
            c.filaments[i]
                .settings
                .tool_value("retract_length_toolchange")
                .parse::<f64>()
                .unwrap()
        };
        let params = json!({
            "layer_num":index,"layer_z":print_z,
            "max_layer_z":if layer.is_some() && from.is_some(){z}else{0.},
            "toolchange_z":print_z,"z_after_toolchange":print_z+lift,
            "current_extruder":from.unwrap_or(to),"previous_extruder":previous,"next_extruder":to,"current_filament_id":previous,"next_filament_id":to,
            "current_hotend":old_head,"next_hotend":next.head,"current_nozzle_id":old.map_or(-1,nozzle),"next_nozzle_id":nozzle(next),
            "toolchange_count":count,"old_filament_temp":old.map_or(0,|f|if index==0 {f.first}else{f.other}),
            "new_filament_temp":if index==0 || startup{next.first}else{next.other},
            "old_filament_e_feedrate":old.map_or(200,|f|feed(f.max_flow)),"new_filament_e_feedrate":feed(next.max_flow),
            "old_retract_length":from.map_or(0.,|i|vars["retraction_length"][i].as_f64().unwrap()),
            "new_retract_length":vars["retraction_length"][to],
            "old_retract_length_toolchange":from.map_or(0.,retract),"new_retract_length_toolchange":retract(to),
            "filament_retract_length_nc":old.map_or(0.,|f|number(&f.settings,"filament_retract_length_nc")),
            "flush_length":length,"first_flush_volume":length/2.,"second_flush_volume":length/2.
        });
        if let Value::Object(params) = params {
            vars.as_object_mut().unwrap().extend(params);
        }
        for (i, part) in super::super::purge::portions(volume, length)
            .iter()
            .enumerate()
        {
            vars[format!("flush_length_{}", i + 1)] = json!(part);
        }
        let rendered = template
            .render(vars)
            .map_err(|e| format!("{e} Cambio {} (T{to}).", self.ordinal))?;
        self.bytes += rendered.len();
        if self.bytes > 16 * 1024 * 1024 {
            return Err("change_filament_gcode: anteprima oltre 16 MiB.".into());
        }
        self.scripts.push(json!({"layer":index,"to":to,"from":from,"selects_tool":selects(&rendered,to),"text":rendered}));
        Ok(())
    }
}
