//! Formatting of the offline simulation. Coordinates and extrusion remain
//! unrounded throughout planning, including on scarf ramps.
mod arcs;
mod commands;
mod cooling;
mod equalize;
mod fan;
mod labels;
pub(super) use labels::Labels;
mod pressure;
mod temperature;
pub use arcs::ArcFitting;

use super::{Job, Move, Role, bead_pitch};
use crate::{medial::length, profile::Motion, travel::Lift};
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gcode {
    pub arcs: ArcFitting,
    pub z_offset: f64,
    pub extruder_offset: [f64; 2],
    pub relative: bool,
    pub comments: bool,
    pub label_objects: bool,
    pub exclude_object: bool,
    pub exclude_tolerance: f64,
    /// None preserves the simulator's full precision.
    pub high_precision: Option<bool>,
}

impl Default for Gcode {
    fn default() -> Self {
        Self {
            arcs: ArcFitting::Disabled,
            z_offset: 0.,
            extruder_offset: [0.; 2],
            relative: true,
            comments: false,
            label_objects: false,
            exclude_object: false,
            exclude_tolerance: 0.1,
            high_precision: None,
        }
    }
}

impl Gcode {
    // All geometry and preview coordinates locate the nozzle on the bed.
    // Only absolute XY commands target the carriage. I/J remain relative.
    fn machine_xy(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [x - self.extruder_offset[0], y - self.extruder_offset[1]]
    }

    fn digits(self, role: Role) -> (usize, usize) {
        match self.high_precision {
            None => (6, 7),
            Some(true) if !matches!(role, Role::Support | Role::SupportInterface) => (4, 6),
            _ => (3, 5),
        }
    }

    fn finish(self, code: &mut String, comment: &str) {
        if self.comments {
            code.push_str(" ; ");
            code.push_str(comment);
        }
        code.push('\n');
    }
}

#[derive(Default)]
struct Extruder {
    position: f64,
    carry: f64,
}

// Round cumulative relative extrusion to the export grid before subtraction.
fn relative_part(value: f64, digits: usize, from: f64, to: f64) -> f64 {
    let scale = 10_f64.powi(digits as i32);
    let units = (value * scale).round_ties_even();
    ((units * to).round_ties_even() - (units * from).round_ties_even()) / scale
}

impl Extruder {
    fn emit(&mut self, length: f64, relative: bool, digits: usize) -> f64 {
        if !relative {
            self.position += length;
            self.position
        } else if digits == 6 {
            // Carry relative rounding error only through high precision
            // moves. Support extrusions leave the outstanding error intact.
            let exact = length + self.carry;
            let written = (exact * 1e6).round() / 1e6;
            self.carry = exact - written;
            written
        } else {
            length
        }
    }

    fn feed(
        &mut self,
        code: &mut String,
        motion: &Motion,
        digits: usize,
        delta: f64,
        restart: bool,
    ) {
        let options = motion.gcode;
        let cfg = motion.retraction;
        if cfg.firmware {
            code.push_str(if restart { "G11" } else { "G10" });
        } else {
            if delta.abs() < 1e-12 {
                return;
            }
            let value = self.emit(delta, options.relative, digits);
            let speed = if restart && cfg.restart_speed > 0. {
                cfg.restart_speed
            } else {
                cfg.speed
            };
            write!(code, "G1 E{value:.digits$} F{:.3}", 60. * speed).unwrap();
        }
        options.finish(code, if restart { "unretract" } else { "retract" });
    }

    fn restart(&mut self, code: &mut String, motion: &Motion, digits: usize) {
        let cfg = motion.retraction;
        if cfg.pulls_filament() {
            self.feed(code, motion, digits, cfg.length + cfg.restart_extra, true);
        }
    }

    fn retract(
        &mut self,
        code: &mut String,
        motion: &Motion,
        digits: usize,
        wipe: &[Move],
        last_speed: f64,
    ) {
        let cfg = motion.retraction;
        let options = motion.gcode;
        if wipe.is_empty() {
            self.feed(code, motion, digits, -cfg.length, false);
        } else {
            let speed = if cfg.wipe.role_speed {
                last_speed
            } else {
                cfg.wipe.speed.resolve(motion.travel)
            }
            .max(10.);
            let total: f64 = wipe.iter().map(|m| length(m.from, m.to)).sum();
            let [before, during, after] = cfg.wipe.split(cfg.length, cfg.speed * total / speed);
            self.feed(code, motion, digits, -before, false);
            writeln!(code, ";WIPE_START\nG1 F{:.3}", 60. * speed).unwrap();
            let xy = options.digits(Role::Wipe).0;
            for m in wipe {
                let [x, y] = options.machine_xy(m.to);
                write!(code, "G1 X{x:.xy$} Y{y:.xy$}").unwrap();
                if during > 1e-12 {
                    let delta = -during * (length(m.from, m.to) / total);
                    let value = self.emit(delta, options.relative, digits);
                    write!(code, " E{value:.digits$}").unwrap();
                }
                options.finish(code, "wipe and retract");
            }
            code.push_str(";WIPE_END\n");
            self.feed(code, motion, digits, -after, false);
        }
        if !options.relative {
            self.position = 0.;
            code.push_str("G92 E0");
            options.finish(code, "reset extrusion");
        }
    }
}

struct Approach {
    options: Gcode,
    top: f64,
    hop: f64,
    travel: f64,
    vertical: f64,
}
impl Approach {
    fn write(&self, code: &mut String, step: &[Move], lift: Lift, xy: usize) {
        let options = self.options;
        let (zd, _) = options.digits(Role::Travel);
        let z = self.top + self.hop;
        let travel = self.travel * 60.;
        let vertical = self.vertical * 60.;
        match lift {
            Lift::None => (),
            Lift::Normal => {
                write!(code, "G1 Z{z:.zd$} F{vertical:.3}").unwrap();
                options.finish(code, "normal lift Z");
            }
            Lift::Slope { apex: [a, b] } => {
                if [a, b] != step[0].to {
                    let [a, b] = options.machine_xy([a, b]);
                    write!(code, "G1 X{a:.zd$} Y{b:.zd$} Z{z:.zd$} F{travel:.3}").unwrap();
                    options.finish(code, "slope lift Z");
                }
            }
            Lift::Spiral {
                center: [cx, cy], ..
            } if options.arcs != ArcFitting::Disabled => {
                let [x, y] = step[0].from;
                code.push_str("G17");
                options.finish(code, "XY plane for arc");
                write!(
                    code,
                    "G3 Z{z:.zd$} I{:.zd$} J{:.zd$} P1 F{vertical:.3}",
                    cx - x,
                    cy - y
                )
                .unwrap();
                options.finish(code, "spiral lift Z");
            }
            Lift::Spiral {
                center: [cx, cy],
                steps,
            } => {
                let [a, b] = step[0].from;
                let start = (b - cy).atan2(a - cx);
                let r = (b - cy).hypot(a - cx);
                for step in 1..=steps {
                    let t = step as f64 / steps as f64;
                    let (s, c) = (start + std::f64::consts::TAU * t).sin_cos();
                    let (u, v) = if step == steps {
                        (a, b)
                    } else {
                        (cx + r * c, cy + r * s)
                    };
                    let [u, v] = options.machine_xy([u, v]);
                    let height = self.top + t * self.hop;
                    write!(code, "G1 X{u:.zd$} Y{v:.zd$} Z{height:.zd$} F{vertical:.3}").unwrap();
                    options.finish(code, "spiral lift Z");
                }
            }
        }
        for (i, leg) in step
            .iter()
            .enumerate()
            .filter(|(_, leg)| leg.role == Role::Travel)
        {
            let [x, y] = options.machine_xy(leg.to);
            write!(code, "G1 X{x:.xy$} Y{y:.xy$}").unwrap();
            if i == 0 && matches!(lift, Lift::Slope { .. }) {
                write!(code, " Z{z:.zd$}").unwrap();
            }
            write!(code, " F{travel:.3}").unwrap();
            options.finish(code, "Travel");
        }
        if lift != Lift::None {
            write!(code, "G1 Z{:.zd$} F{vertical:.3}", self.top).unwrap();
            options.finish(code, "restore layer Z");
        }
    }
}

impl Job {
    pub(super) fn check_auto_speed(&self) -> Result<(), String> {
        if self.motion.surface.bridge.speed.value == 0. {
            for (i, layer) in self.layers.iter().enumerate() {
                for m in layer
                    .moves
                    .iter()
                    .filter(|m| m.role == Role::InternalBridge)
                {
                    let speed = self.bead(i, m).2;
                    if !speed.is_finite() || (60. * speed * 1000.).round() <= 0. {
                        return Err(format!(
                            "Portata non valida per il ponte interno allo strato {}.",
                            i + 1
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn corrected(&self, m: &Move, layer: usize, len: f64, nominal: f64) -> f64 {
        let small = &self.motion.small_area;
        if small.applies(&self.motion.surface, m.role, layer == 0) {
            nominal * small.model.factor(len)
        } else {
            nominal
        }
    }

    fn bead(&self, i: usize, m: &Move) -> (f64, f64, f64) {
        let l = &self.layers[i];
        let height = if m.role == Role::Ironing {
            self.motion.surface.ironing_height(l.thickness, self.nozzle)
        } else if m.role == Role::SupportIroning {
            let layer_height = if i < self.motion.support.raft_layers as usize {
                self.model_height
            } else {
                l.thickness
            };
            layer_height * self.motion.support.iron_flow * 0.01
        } else {
            self.motion.surface.bead_height(
                m.role,
                m.width,
                l.thickness + f64::from(m.extra_height),
            )
        };
        let factor = m.spiral.map_or_else(
            || {
                m.scarf
                    .map_or(1., |slope| self.scarf.flow * f64::from(slope.flow))
            },
            |r| f64::from(r.flow),
        );
        let (flow, speed) = self.motion.rate(
            m,
            i,
            height,
            factor
                * if m.role == Role::Ironing {
                    self.motion.surface.spacing * l.thickness
                } else {
                    bead_pitch(m.width, height) * height
                },
            m.scarf.map(|_| self.scarf.speed),
        );
        // Orca determines the speed from the nominal bead, then scales
        // extrusion by the relative bead height at the segment endpoint.
        let flow = if m.contour[1] != 0. && m.role != Role::Ironing {
            flow * (1. + f64::from(m.contour[1]) / height).max(0.)
        } else {
            flow
        };
        (height, flow, speed)
    }

    // Export, cooling and material accounting must use the same path
    // length, including arcs and boundaries created by pullbacks.
    fn deposition_arc(
        &self,
        layer: usize,
        j: usize,
        next_pull: Option<usize>,
    ) -> Option<arcs::Arc> {
        let options = self.motion.gcode;
        if options.arcs == ArcFitting::Disabled
            || self.motion.vase.enabled
            || self.motion.rates.slope > 0.
        {
            return None;
        }
        let moves = &self.layers[layer].moves;
        let role = moves[j].role;
        let tolerance = options
            .arcs
            .tolerance(role, self.motion.dimensions.slicing.resolution);
        arcs::fit(
            &moves[j..next_pull.unwrap_or(moves.len())],
            tolerance,
            options.digits(role).0,
            options.extruder_offset,
        )
        .filter(|a| {
            self.motion
                .bed
                .allows_arc(&moves[j..j + a.count], tolerance)
        })
    }

    /// Deposited material before E rounding. Ignore travel, wipe and
    /// retraction cycles. Reuse the result across desktop preview frames.
    pub fn usage(&self) -> crate::material::Usage {
        *self.usage.get_or_init(|| {
            let mut total = 0.;
            for (i, l) in self.layers.iter().enumerate() {
                let mut covered = 0;
                let mut pulls = l.retractions.iter().peekable();
                for (j, m) in l.moves.iter().enumerate() {
                    if j < covered || !m.extrude {
                        continue;
                    }
                    while pulls.next_if(|p| p.before <= j).is_some() {}
                    let d = if let Some(arc) =
                        self.deposition_arc(i, j, pulls.peek().map(|p| p.before))
                    {
                        covered = j + arc.count;
                        arc.length
                    } else {
                        m.path_length()
                    };
                    total += self.corrected(m, i, d, d * self.bead(i, m).1);
                }
            }
            self.motion.usage(total)
        })
    }

    pub fn simulation_gcode(&self) -> String {
        let mut deposited = 0.;
        let mut options = self.motion.gcode;
        let mut rates = equalize::Planner::default();
        if self.motion.rates.slope > 0. {
            options.arcs = ArcFitting::Disabled;
        }
        let mut code = String::from(
            "; SIMULATION ONLY - NOT FOR PRINTERS\n; No hardware profile, startup or homing sequence\n",
        );
        if let Some(labels) = &self.labels {
            code.push_str(&labels.header);
        }
        if let Some(mesh) = self.bed_mesh {
            for (name, [x, y]) in [
                ("first_layer_print_min", mesh.first_min),
                ("first_layer_print_max", mesh.first_max),
                ("adaptive_bed_mesh_min", mesh.min),
                ("adaptive_bed_mesh_max", mesh.max),
            ] {
                writeln!(code, "; {name} = {x:.6},{y:.6}").unwrap();
            }
            if mesh.usable() {
                writeln!(
                    code,
                    "; bed_mesh_probe_count = {},{}",
                    mesh.count[0], mesh.count[1]
                )
                .unwrap();
                writeln!(code, "; bed_mesh_algo = {}", mesh.algorithm()).unwrap();
            } else {
                code.push_str("; bed_mesh_unavailable = empty intersection\n");
            }
        }
        code.push_str("G21");
        options.finish(&mut code, "millimetres");
        code.push_str("G90");
        options.finish(&mut code, "absolute positioning");
        if options.relative {
            code.push_str("M83");
            options.finish(&mut code, "relative extrusion");
        } else {
            code.push_str("M82");
            options.finish(&mut code, "absolute extrusion");
            code.push_str("G92 E0");
            options.finish(&mut code, "reset extrusion");
        }
        let mut commands = commands::Commands::new(&self.motion.dynamics, options);
        commands.header(&mut code);
        let mut advance = pressure::Advance::start(&self.motion, &mut code);
        let mut fans = cooling::Fans::start(&self.motion, &mut code);
        let heaters = temperature::Heaters::start(&self.motion, &fans, &mut code);
        fans.start_filter(&mut code);
        let pressure = &self.motion.pressure;
        let mut extruder = Extruder::default();
        let (zd, _) = options.digits(Role::Travel);
        let mut last_speed = 0.;
        let mut terminal = &[][..];
        let mut end_object = "";
        for (i, l) in self.layers.iter().enumerate() {
            let mut last_width = 0.;
            let mut last_height = 0.;
            let top = l.z + options.z_offset;
            writeln!(code, ";LAYER:{i}").unwrap();
            // The firmware block stays open until the next layer header.
            // Close the final one after the terminal retract.
            code.push_str(end_object);
            end_object = "";
            if options.relative && options.high_precision.is_some() {
                code.push_str("G92 E0");
                options.finish(&mut code, "reset extrusion");
            }
            commands.layer(&mut code, i);
            rates.prepare(self, i);
            let plan = cooling::Plan::new(self, i, &rates);
            let fan_start = code.len();
            fans.layer(&mut code, &plan);
            if i == 1 {
                heaters.second_layer(&mut code);
            }
            let mut active_path = None;
            let (travel, vertical) = self.motion.travel_speeds(i == 0);
            let mut approach = Approach {
                options,
                top,
                hop: self.motion.retraction.hop,
                travel,
                vertical,
            };
            let mut pulls = l.retractions.iter().peekable();
            let mut last_role = None;
            let mut current_z = l
                .moves
                .iter()
                .find(|m| m.extrude)
                .and_then(|m| m.spiral)
                .map_or(top, |r| top - l.thickness * (1. - f64::from(r.from)));
            approach.top = current_z;
            let mut pending = self.labels.as_ref();
            let mut covered = 0;
            for (j, step) in l.steps() {
                if j < covered {
                    continue;
                }
                let m = &step[0];
                let end = j + step.len();
                let role = if m.extrude {
                    m.role
                } else {
                    l.moves.get(end).map_or(Role::Travel, |next| next.role)
                };
                let (xy, e) = options.digits(role);
                let pull = pulls.next_if(|p| p.before == j);
                let (wipe, step) =
                    step.split_at(step.iter().take_while(|m| m.role == Role::Wipe).count());
                if step.is_empty() && end == l.moves.len() {
                    terminal = wipe;
                    continue;
                }
                let start = if matches!(role, Role::Skirt | Role::Brim | Role::Travel) {
                    None
                } else {
                    pending.take()
                };
                if let Some(labels) = start {
                    code.push_str(&labels.comment);
                }
                if m.role.travel() && !step.is_empty() && self.motion.dynamics.enabled {
                    let target = if role == Role::SeamEntry {
                        l.moves.get(end + 1).map_or(role, |next| next.role)
                    } else {
                        role
                    };
                    let short = length(step[0].from, step.last().unwrap().to)
                        < self.motion.retraction.minimum;
                    commands.approach(&mut code, target, i == 0, short);
                }
                if self.motion.surface.contour.enabled && (m.role.travel() || pull.is_some()) {
                    // Leave a lowered edge vertically before moving in XY.
                    if current_z < top - 1e-7 {
                        write!(code, "G1 Z{top:.zd$} F{:.3}", vertical * 60.).unwrap();
                        options.finish(&mut code, "leave Z contour");
                        current_z = top;
                    }
                    approach.top = current_z;
                }
                if pull.is_some() {
                    extruder.retract(&mut code, &self.motion, e, wipe, last_speed);
                }
                if let Some(labels) = start {
                    code.push_str(&labels.start);
                }
                // With one direct leg and a common XYZ feed, approach the
                // next layer diagonally. Keep separate Z moves for lifts,
                // speed-limited Z, detours and ramped extrusion.
                if j == 0
                    && i > 0
                    && step.len() == 1
                    && m.role == Role::Travel
                    && pull.is_none()
                    && vertical == travel
                    && self.motion.bed.collisions().is_empty()
                    && !self.motion.vase.enabled
                    && l.moves.get(end).is_some_and(|next| next.scarf.is_none())
                {
                    let [x, y] = options.machine_xy(m.to);
                    write!(
                        code,
                        "G1 X{x:.xy$} Y{y:.xy$} Z{current_z:.zd$} F{:.3}",
                        travel * 60.
                    )
                    .unwrap();
                    options.finish(&mut code, "change layer");
                    continue;
                }
                if j == 0 {
                    write!(code, "G1 Z{current_z:.zd$} F{:.3}", vertical * 60.).unwrap();
                    options.finish(&mut code, "change layer");
                }
                if m.role.travel() || pull.is_some() {
                    let lift = pull.map_or(Lift::None, |p| p.lift);
                    // The initial positioning move without a lift uses the
                    // machine travel speed even on a slower first layer.
                    approach.travel = if j == 0 && lift == Lift::None {
                        self.motion.travel
                    } else {
                        travel
                    };
                    approach.write(&mut code, step, lift, xy);
                    if pull.is_some() {
                        extruder.restart(&mut code, &self.motion, e);
                    }
                    if m.role.travel() {
                        // A new feature may share the same role but have a
                        // different width, even without acceleration commands.
                        active_path = None;
                        continue;
                    }
                }
                if matches!(m.role, Role::SeamEntry | Role::SeamExit) {
                    let speed = if m.role == Role::SeamEntry {
                        let next = &l.moves[end];
                        let area = bead_pitch(next.width, l.thickness) * l.thickness;
                        plan.peak(
                            &self.motion,
                            end,
                            next.role,
                            self.motion.rate(next, i, l.thickness, area, None).1,
                        )
                    } else {
                        last_speed
                    };
                    let [x, y] = options.machine_xy(m.to);
                    write!(code, "G1 X{x:.xy$} Y{y:.xy$} F{:.3}", speed * 60.).unwrap();
                    options.finish(&mut code, m.role.label());
                    continue;
                }
                let start_path = active_path != Some(m.role);
                if start_path {
                    commands.deposition(&mut code, m.role, i == 0);
                    active_path = Some(m.role);
                }
                if last_role != Some(m.role) {
                    // Orca files use the same type tag for both ironing passes.
                    if m.role == Role::SupportIroning {
                        writeln!(code, ";TYPE:Ironing\n;SUPPORT_IRONING").unwrap();
                    } else {
                        writeln!(code, ";TYPE:{}", m.role.label()).unwrap();
                    }
                    last_role = Some(m.role);
                }
                let (height, flow, nominal_speed) = self.bead(i, m);
                fans.deposition(&mut code, &plan, m, l.moves.get(end));
                if (height - last_height).abs() > 1e-7 {
                    writeln!(code, ";HEIGHT:{height:.6}").unwrap();
                    last_height = height;
                }
                if (m.width - last_width).abs() > 1e-7 {
                    writeln!(code, ";WIDTH:{:.6}", m.width).unwrap();
                    last_width = m.width;
                }
                if self.motion.surface.contour.enabled && m.scarf.is_none() {
                    let start_z = top + f64::from(m.contour[0]);
                    if (start_z - current_z).abs() > 1e-7 {
                        write!(code, "G1 Z{start_z:.zd$} F{:.3}", vertical * 60.).unwrap();
                        options.finish(&mut code, "set Z contour");
                        current_z = start_z;
                    }
                }
                if let Some(slope) = m.scarf {
                    let start_z = top - l.thickness * (1. - f64::from(slope.from));
                    if (start_z - current_z).abs() > 1e-6 {
                        write!(code, "G1 Z{start_z:.zd$} F{:.3}", vertical * 60.).unwrap();
                        options.finish(&mut code, "start scarf");
                        current_z = start_z;
                    }
                }
                let arc = self.deposition_arc(i, j, pulls.peek().map(|p| p.before));
                if pressure.enabled
                    && pressure.adaptive
                    && (start_path || m.starts_path || pressure.within)
                {
                    advance.update(
                        &mut code,
                        &l.moves[j..],
                        j,
                        &plan,
                        height,
                        (flow, plan.peak(&self.motion, j, m.role, nominal_speed)),
                    );
                }
                let len = arc.as_ref().map_or_else(|| m.path_length(), |a| a.length);
                // Compensate and round once per original move. Fragmenting
                // a line must not turn it into several small-area features.
                let nominal = len * flow;
                let adjusted = self.corrected(m, i, len, nominal);
                deposited += adjusted;
                let before = extruder.position;
                let value = extruder.emit(adjusted, options.relative, e);
                let start_z = current_z;
                let end_z = m
                    .spiral
                    .map(|r| r.to)
                    .or_else(|| m.scarf.map(|r| r.to))
                    .map(|r| top - l.thickness * (1. - f64::from(r)))
                    .or_else(|| m.contoured().then(|| top + f64::from(m.contour[1])));
                let mut previous = 0.;
                let mut emit = |t: f64, feed: f64| {
                    if let Some(arc) = &arc {
                        covered = j + arc.count;
                        let [x, y] = options.machine_xy(l.moves[covered - 1].to);
                        let [a, b] = arc.offset;
                        let command = if arc.ccw { "G3" } else { "G2" };
                        write!(code, "{command} X{x:.xy$} Y{y:.xy$} I{a:.xy$} J{b:.xy$}").unwrap();
                    } else {
                        let point = if t == 1. {
                            m.to
                        } else {
                            std::array::from_fn(|k| m.from[k] + (m.to[k] - m.from[k]) * t)
                        };
                        let [x, y] = options.machine_xy(point);
                        write!(code, "G1 X{x:.xy$} Y{y:.xy$}").unwrap();
                    }
                    if let Some(end) = end_z {
                        let z = if t == 1. {
                            end
                        } else {
                            start_z + (end - start_z) * t
                        };
                        if (current_z - z).abs() > 1e-8 {
                            write!(code, " Z{z:.zd$}").unwrap();
                            current_z = z;
                        }
                    }
                    let extrusion = if options.relative && (previous != 0. || t != 1.) {
                        relative_part(value, e, previous, t)
                    } else if t == 1. {
                        value
                    } else {
                        before + adjusted * t
                    };
                    last_speed = plan.speed(m.role, feed);
                    write!(code, " E{extrusion:.e$} F{:.3}", 60. * last_speed).unwrap();
                    if options.comments && adjusted != nominal && previous == 0. {
                        writeln!(
                            code,
                            " ; {} | Old Flow Value: {nominal:.5} Length: {len:.5}",
                            m.role.label()
                        )
                        .unwrap();
                    } else {
                        options.finish(&mut code, m.role.label());
                    }
                    previous = t;
                };
                if let Some(curve) = rates.curve(j, self.motion.rates, nominal_speed) {
                    curve.visit(emit);
                } else {
                    emit(1., nominal_speed);
                }
            }
            if pending.is_none()
                && let Some(labels) = &self.labels
            {
                code.push_str(&labels.stop_comment);
                end_object = &labels.end;
            }
            fans.flush(&mut code, fan_start);
        }
        if self.motion.retraction.enabled() {
            extruder.retract(
                &mut code,
                &self.motion,
                options.digits(Role::Travel).1,
                terminal,
                last_speed,
            );
        }
        code.push_str(end_object);
        fans.stop(&mut code);
        heaters.finish(&mut code);
        fans.finish_filter(&mut code);
        let usage = self.usage.get_or_init(|| self.motion.usage(deposited));
        let material = self.motion.material;
        if material.pellets || material.price > 0. || material.density > 0. {
            writeln!(code, "; filament used [mm] = {:.6}", usage.length).unwrap();
            writeln!(code, "; filament used [cm3] = {:.6}", usage.volume_cm3).unwrap();
            writeln!(code, "; total filament used [g] = {:.6}", usage.mass_g).unwrap();
            writeln!(code, "; total filament cost = {:.6}", usage.cost).unwrap();
        }
        code
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_rounding_carry_is_preserved_across_support() {
        let output = Gcode {
            high_precision: Some(true),
            ..Default::default()
        };
        for role in [Role::Support, Role::SupportInterface] {
            assert_eq!(output.digits(role), (3, 5));
        }
        for role in [Role::OuterWall, Role::SupportIroning, Role::Travel] {
            assert_eq!(output.digits(role), (4, 6));
        }
        let mut extruder = Extruder::default();
        let mut sum = 0.;
        let step = 0.00012349;
        for i in 1..=10_000 {
            sum += extruder.emit(step, true, 6);
            assert!((sum - f64::from(i) * step).abs() <= 0.000000501);
            assert_eq!(extruder.emit(step, true, 5), step);
        }
    }
}
