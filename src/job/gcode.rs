//! Formatting of the offline simulation. Coordinates and extrusion remain
//! unrounded throughout planning, including on scarf ramps.
pub(crate) mod preview;
pub(super) use preview::Preview;
mod estimate;
mod export;
pub use estimate::Estimate;
pub use export::Export;
mod arcs;
mod commands;
mod cooling;
mod equalize;
mod fan;
mod fixed;
use fixed::fixed;
mod labels;
mod layer_change;
pub(super) use labels::Labels;
pub use layer_change::LayerChanges;
pub(super) use layer_change::lifecycle::Program;
mod pressure;
mod temperature;
pub use arcs::ArcFitting;
pub(crate) use arcs::RadiusArc;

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
    pub line_numbers: bool,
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
            line_numbers: false,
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

    fn preamble(self, code: &mut String, after_priming: bool) {
        let absolute = ("G90", "absolute positioning");
        let units = ("G21", "millimetres");
        let commands = if after_priming {
            [absolute, units]
        } else {
            [units, absolute]
        };
        for (command, label) in commands {
            code.push_str(command);
            self.finish(code, label);
        }
        if self.relative {
            code.push_str("M83");
            self.finish(code, "relative extrusion");
        } else {
            code.push_str("M82");
            self.finish(code, "absolute extrusion");
            code.push_str("G92 E0");
            self.finish(code, "reset extrusion");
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

// Retain the last unrounded slicer position. A Z-only hop can change
// several machine coordinates. User scripts bypass this writer.
#[derive(Default)]
struct Cursor {
    frame: Option<crate::belt::Frame>,
    point: [f64; 3],
}
impl Cursor {
    fn machine(&self, code: &mut String, d: usize) {
        let [x, y, z] = self.frame.as_ref().unwrap().to_machine(self.point);
        fixed(code, "G1 X", x, d);
        fixed(code, " Y", y, d);
        fixed(code, " Z", z, d);
    }
    fn z(&mut self, code: &mut String, z: f64, d: usize) {
        if self.frame.is_some() {
            self.point[2] = z;
            self.machine(code, d);
        } else {
            fixed(code, "G1 Z", z, d);
        }
    }
    fn xy(&mut self, code: &mut String, [x, y]: [f64; 2], d: usize, height: Option<(f64, usize)>) {
        if self.frame.is_some() {
            self.point = [x, y, height.map_or(self.point[2], |h| h.0)];
            self.machine(code, d);
        } else {
            fixed(code, "G1 X", x, d);
            fixed(code, " Y", y, d);
            if let Some((z, zd)) = height {
                fixed(code, " Z", z, zd);
            }
        }
    }
}

#[derive(Default)]
struct Extruder {
    cursor: Cursor,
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
            fixed(code, "G1 E", value, digits);
            fixed(code, " F", 60. * speed, 3);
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
        speed: f64,
    ) {
        let cfg = motion.retraction;
        let options = motion.gcode;
        if wipe.is_empty() {
            self.feed(code, motion, digits, -cfg.length, false);
        } else {
            let total: f64 = wipe.iter().map(|m| length(m.from, m.to)).sum();
            let [before, during, after] = cfg.wipe.split(cfg.length, cfg.speed * total / speed);
            self.feed(code, motion, digits, -before, false);
            writeln!(code, ";WIPE_START\nG1 F{:.3}", 60. * speed).unwrap();
            let xy = options.digits(Role::Wipe).0;
            for m in wipe {
                let [x, y] = options.machine_xy(m.to);
                self.cursor.xy(code, [x, y], xy, None);
                if during > 1e-12 {
                    let delta = -during * (length(m.from, m.to) / total);
                    let value = self.emit(delta, options.relative, digits);
                    fixed(code, " E", value, digits);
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
    fn write(&self, code: &mut String, cursor: &mut Cursor, step: &[Move], lift: Lift, xy: usize) {
        let options = self.options;
        let (zd, _) = options.digits(Role::Travel);
        let z = self.top + self.hop;
        let travel = self.travel * 60.;
        let vertical = self.vertical * 60.;
        match lift {
            Lift::None => (),
            Lift::Normal => {
                cursor.z(code, z, zd);
                fixed(code, " F", vertical, 3);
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
            cursor.xy(
                code,
                [x, y],
                xy,
                (i == 0 && matches!(lift, Lift::Slope { .. })).then_some((z, zd)),
            );
            fixed(code, " F", travel, 3);
            options.finish(code, "Travel");
        }
        if lift != Lift::None {
            cursor.z(code, self.top, zd);
            fixed(code, " F", vertical, 3);
            options.finish(code, "restore layer Z");
        }
    }
}

impl Job {
    pub(super) fn check_auto_speed(&self) -> Result<(), String> {
        if self.deposition.auto_bridge() {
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

    // Orca revisits perimeter regions after ordinary infill, even if
    // there are no deferred walls. Ironing runs after that final pass.
    fn final_wipe_region<'a>(&self, moves: &'a [Move]) -> Option<&'a Move> {
        let last = moves.last()?;
        if self.deposition.has_volumes() && (last.role == Role::Sparse || last.role.is_solid()) {
            return moves
                .iter()
                .rev()
                .find(|m| {
                    matches!(
                        m.role,
                        Role::InnerWall | Role::OuterWall | Role::Overhang | Role::Gap
                    )
                })
                .or(Some(last));
        }
        Some(last)
    }

    // Same-layer travel uses the destination region. Layer-change
    // and terminal pulls still belong to the outgoing layer.
    fn wipe_speed(&self, layer: usize, start: usize, end: usize, last_speed: f64) -> f64 {
        let moves = &self.layers[layer].moves;
        let owner = if start == 0 && layer > 0 && self.motion.retraction.layer_change {
            self.final_wipe_region(&self.layers[layer - 1].moves)
                .map(|m| (layer - 1, m))
        } else {
            moves
                .get(end)
                .or_else(|| self.final_wipe_region(&moves[..start]))
                .map(|m| (layer, m))
        };
        let wipe = owner.map_or(self.motion.retraction.wipe, |(i, m)| {
            self.deposition.get(i, m).wipe
        });
        if wipe.role_speed {
            last_speed
        } else {
            wipe.speed.resolve(self.motion.travel)
        }
        .max(10.)
    }

    fn corrected(&self, m: &Move, layer: usize, len: f64, nominal: f64) -> f64 {
        let local = self.deposition.get(layer, m);
        let small = &local.small_area;
        // The small-area compensator is constructed at job startup only
        // when enabled globally. A region can then suspend compensation.
        if self.motion.small_area.enabled && small.applies(&local.surface, m.role, layer == 0) {
            nominal * small.model.factor(len)
        } else {
            nominal
        }
    }

    fn bead(&self, i: usize, m: &Move) -> (f64, f64, f64) {
        let l = &self.layers[i];
        let local = self.deposition.get(i, m);
        let height = if m.role == Role::Ironing {
            // Model ironing deposits a fraction of the configured layer
            // height even on adaptive or locally thinner layers.
            local.surface.ironing_height(self.model_height, self.nozzle)
        } else if m.role == Role::SupportIroning {
            let layer_height = if i < self.motion.support.raft_layers as usize {
                self.model_height
            } else {
                l.thickness
            };
            layer_height * self.motion.support.iron_flow * 0.01
        } else {
            local
                .surface
                .bead_height(m.role, m.width, l.thickness + f64::from(m.extra_height))
        };
        let factor = m.spiral.map_or_else(
            || {
                m.scarf
                    .map_or(1., |slope| local.scarf.flow * f64::from(slope.flow))
            },
            |r| f64::from(r.flow),
        );
        let (flow, speed) = self.motion.rate(
            local,
            m,
            i,
            height,
            factor
                * if m.role == Role::Ironing {
                    local.surface.spacing * self.model_height
                } else {
                    bead_pitch(m.width, height) * height
                },
            m.scarf.map(|_| local.scarf.speed),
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
            || !self.painted(layer).is_empty()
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
        *self.usage.get_or_init(|| self.measure(|_| {}))
    }

    /// Indexed by the same zero-based layer as the preview. Available
    /// when a load setting or a layer-change mass placeholder is active.
    pub fn layer_load(&self, index: usize) -> Option<crate::dynamics::LayerLoad> {
        self.loads.get(index).copied()
    }

    pub(super) fn prepare_loads(&mut self) -> Result<(), String> {
        let cfg = self.motion.dynamics;
        if !cfg.load.active() && !self.motion.layer_changes.needs_load() {
            return Ok(());
        }
        let mut loads = Vec::with_capacity(self.layers.len());
        let mut last = 0.;
        let usage = self.measure(|length| {
            let usage = self.motion.usage(length);
            loads.push(cfg.load.layer(cfg.limits, usage, usage.mass_g - last));
            last = usage.mass_g;
        });
        if cfg.load.exceeds(usage.mass_g) {
            return Err(format!(
                "Massa stampata {:.6} g oltre il limite sul piatto di {:.6} g (machine_max_printed_mass).",
                usage.mass_g, cfg.load.max_printed_mass
            ));
        }
        self.loads = loads;
        self.usage.get_or_init(|| usage);
        Ok(())
    }

    fn change_context(&self, index: usize) -> layer_change::Context<'_> {
        layer_change::Context {
            role: "",
            previous_role: "",
            index: index.min(self.physical_layers - 1) as i32,
            job: self,
            frame: None,
            inline: false,
            layers: self.physical_layers,
            z: self
                .script_z
                .get(index)
                .copied()
                .unwrap_or(self.layers[index].z),
            load: self.layer_load(index),
            motion: &self.motion,
            nozzle: self.nozzle,
        }
    }

    pub(super) fn check_layer_changes(&self) -> Result<(), String> {
        let hooks = &self.motion.layer_changes;
        hooks.validate_events(self.physical_layers)?;
        let check_layers = hooks.needs_check();
        if !check_layers && !hooks.has_roles() {
            return Ok(());
        }
        let mut scratch = String::new();
        let mut previous = None;
        // A job can have up to a million moves. Limit repeated script output
        // without retaining the expansion or allocating it all at once.
        let mut remaining = 16 * 1024 * 1024usize;
        for (i, layer) in self.layers.iter().enumerate() {
            let ctx = self.change_context(i);
            if check_layers && i < self.physical_layers {
                hooks.check(&mut scratch, &ctx)?;
            }
            if hooks.has_roles() {
                for m in layer.moves.iter().filter(|m| m.extrude) {
                    scratch.clear();
                    hooks.change_role(&mut scratch, ctx, &mut previous, m.role)?;
                    remaining = remaining
                        .checked_sub(scratch.len())
                        .ok_or("Gli script di cambio ruolo superano 16 MiB per lavoro.")?;
                }
            }
        }
        Ok(())
    }

    fn measure(&self, before_layer: impl FnMut(f64)) -> crate::material::Usage {
        self.measure_paths(before_layer, |_, _, _, _| {})
    }

    // Both the single-material usage and the multi-material planner
    // must use the same fitted arcs and small-area flow corrections.
    fn measure_paths(
        &self,
        mut before_layer: impl FnMut(f64),
        mut deposition: impl FnMut(usize, usize, &Move, f64),
    ) -> crate::material::Usage {
        let mut total = 0.;
        for (i, l) in self.layers.iter().enumerate() {
            before_layer(total);
            let mut covered = 0;
            let mut pulls = l.retractions.iter().peekable();
            for (j, m) in l.moves.iter().enumerate() {
                if j < covered || !m.extrude {
                    continue;
                }
                while pulls.next_if(|p| p.before <= j).is_some() {}
                let d = if let Some(arc) = self.deposition_arc(i, j, pulls.peek().map(|p| p.before))
                {
                    covered = j + arc.count;
                    arc.length
                } else {
                    m.path_length()
                };
                let length = self.corrected(m, i, d, d * self.bead(i, m).1);
                deposition(i, j, m, length);
                total += length;
            }
        }
        self.motion.usage(total)
    }

    pub fn estimate(&self) -> &Estimate {
        self.estimate.get_or_init(|| {
            let jobs = std::slice::from_ref(self);
            let (code, starts) = self.indexed_body(jobs);
            estimate::sequence(jobs, &code, &starts)
        })
    }
    pub fn simulation_gcode(&self) -> String {
        self.export_sequence(std::slice::from_ref(self))
    }

    pub(super) fn export_sequence(&self, jobs: &[Job]) -> String {
        let (mut code, starts) = self.indexed_body(jobs);
        let export = &self.motion.export;
        if export.progress == Some(true) || export.stats {
            let plate;
            let estimate = if jobs.len() == 1 {
                self.estimate
                    .get_or_init(|| estimate::sequence(jobs, &code, &starts))
            } else {
                plate = estimate::sequence(jobs, &code, &starts);
                &plate
            };
            if export.progress == Some(true) {
                code = estimate.progress(&code);
            }
            if export.stats {
                writeln!(
                    code,
                    "; estimated printing time = {}",
                    estimate.short_time()
                )
                .unwrap();
                writeln!(code, "; total cost = {:.6}", estimate.total_cost).unwrap();
            }
        }
        // Preview comments are independent of motion, timing and fan planning.
        if !self.preview.comments.is_empty() {
            let index = code.find('\n').map_or(0, |i| i + 1);
            code.insert_str(index, &self.preview.comments);
        }
        if !self.program.file.is_empty() {
            let index = code.find('\n').map_or(0, |i| i + 1);
            code.insert_str(index, &self.program.file);
        }
        if self.motion.gcode.line_numbers {
            numbered(&code)
        } else {
            code
        }
    }

    // Collision checks and fan scheduling consume the original commands.
    // Progress and line numbers are added only after that pass.
    pub(super) fn simulation_body(&self) -> String {
        self.sequence_body(std::slice::from_ref(self))
    }

    pub(super) fn sequence_body(&self, jobs: &[Job]) -> String {
        self.indexed_body(jobs).0
    }

    // Vendor scripts may emit their own ;LAYER: comments. Record the
    // actual headers while writing, before thumbnails and line numbering.
    fn indexed_body(&self, jobs: &[Job]) -> (String, Vec<usize>) {
        let mut starts = Vec::new();
        let mut deposited = 0.;
        let mut options = self.motion.gcode;
        let mut rates = equalize::Planner::default();
        if self.motion.rates.slope > 0. {
            options.arcs = ArcFitting::Disabled;
        }
        let mut code = String::from("; SIMULATION ONLY - NOT FOR PRINTERS\n");
        code.push_str(
            if self.program.machine.is_empty() && self.program.filament.is_empty() {
                "; No hardware profile, startup or homing sequence\n"
            } else {
                "; Simulated startup only, no homing or hardware validation\n"
            },
        );
        if let Some(t) = self.motion.details.tool {
            writeln!(
                code,
                "; filament_map = {} / {} physical_extruder_id = {}",
                t.index + 1,
                t.count,
                t.physical
            )
            .unwrap();
        }
        let belt = self.motion.belt;
        if belt.enabled {
            writeln!(code, "; belt_slice_rotation = {}", belt.axis.name()).unwrap();
            writeln!(code, "; belt_slice_rotation_angle = {:.1}", belt.angle).unwrap();
            writeln!(
                code,
                "; belt_frame_tilt_decouple = {}",
                u8::from(belt.decouple)
            )
            .unwrap();
            writeln!(code, "; belt_frame_tilt_angle = {:.1}", belt.tilt).unwrap();
        }
        for labels in jobs.iter().flat_map(|j| &j.labels) {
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
        if !self.program.priming {
            options.preamble(&mut code, false);
        }
        let mut commands = commands::Commands::new(&self.motion.dynamics, options);
        commands.header(&mut code);
        let mut advance = pressure::Advance::start(&self.motion, &mut code);
        let mut fans = cooling::Fans::start(&self.motion, &mut code);
        let heaters =
            temperature::Heaters::start(&self.motion, &fans, &mut code, &self.program.machine);
        if let Some(plan) = self.motion.bed.head_plan() {
            code.push_str(&plan.setup);
        }
        code.push_str(&self.program.machine);
        code.push_str(&self.program.filament);
        heaters.wait_bambu(&mut code);
        fans.start_filter(&mut code);
        // As in GCodeWriter::preamble, prime with the script's own E mode,
        // then establish fresh coordinates for the generated layers.
        if self.program.priming {
            options.preamble(&mut code, true);
        }
        let pressure = &self.motion.pressure;
        let mut extruder = Extruder::default();
        extruder.cursor.frame = self.frame;
        let (zd, _) = options.digits(Role::Travel);
        let mut last_speed = 0.;
        let mut terminal = &[][..];
        let mut terminal_speed = 0.;
        let mut end_object = "";
        let mut previous_role = None;
        let bbl = self.motion.details.bambu();
        let export = &self.motion.export;
        let recovery = if bbl {
            Some("M1003")
        } else if self.motion.dynamics.flavor == crate::dynamics::Flavor::Marlin2 {
            Some("M413")
        } else {
            None
        };
        let set_recovery = |code: &mut String, on: bool| {
            if let Some(cmd) = recovery {
                write!(code, "{cmd} S{}", u8::from(on)).unwrap();
                options.finish(code, "set Power-loss Recovery");
            }
        };
        let mut highest = 0_f64;
        let layers = jobs
            .iter()
            .flat_map(|job| job.layers.iter().enumerate().map(move |(i, l)| (job, i, l)));
        for (global, (job, i, l)) in layers.enumerate() {
            if i == 0 && global > 0 {
                let digits = options.digits(Role::Travel).1;
                if job.motion.retraction.enabled() {
                    extruder.retract(&mut code, &job.motion, digits, terminal, terminal_speed);
                }
                terminal = &[];
                code.push_str(end_object);
                end_object = "";
                previous_role = None;
                rates = equalize::Planner::default();
                // Stay above every completed object for the XY transfer.
                // The normal first-layer approach descends at the new start.
                let safe = job.transfer_z(highest);
                let (travel, vertical) = job.motion.travel_speeds(true);
                let first = l.moves.iter().find(|m| !m.role.travel()).unwrap();
                let [x, y] = options.machine_xy(first.from);
                writeln!(code, ";OBJECT:{}", job.object_index).unwrap();
                write!(code, "G1 Z{safe:.zd$} F{:.3}", vertical * 60.).unwrap();
                options.finish(&mut code, "lift between objects");
                write!(code, "G1 X{x:.zd$} Y{y:.zd$} F{:.3}", travel * 60.).unwrap();
                options.finish(&mut code, "transfer between objects");
                heaters.next_object(&mut code, &job.program.between);
                code.push_str(&job.program.between);
                if job
                    .program
                    .between
                    .lines()
                    .any(|line| line.split(';').next().unwrap().trim() == "G92 E0")
                {
                    extruder.position = 0.;
                }
                extruder.restart(&mut code, &job.motion, digits);
            }
            highest = highest.max(l.z);
            let mut last_width = 0.;
            let mut last_height = 0.;
            let top = l.z + options.z_offset;
            starts.push(code.len());
            writeln!(code, ";LAYER:{global}").unwrap();
            // The firmware block stays open until the next layer header.
            // Close the final one after the terminal retract.
            code.push_str(end_object);
            end_object = "";
            let hooks = &job.motion.layer_changes;
            let info = job.change_context(i);
            let events = job.program.layers.get(i);
            if i < job.physical_layers {
                hooks.before(&mut code, &info);
                if options.relative && options.high_precision.is_some() && !hooks.resets_e() {
                    code.push_str("G92 E0");
                    options.finish(&mut code, "reset extrusion");
                }
                if let Some(events) = events {
                    code.push_str(&events.early);
                }
                hooks.after(&mut code, &info);
            }
            if i == 1 {
                if let Some(on) = export.recovery {
                    set_recovery(&mut code, on);
                }
                if bbl && export.scan {
                    let digits = options.digits(Role::Travel).1;
                    if job.motion.retraction.pulls_filament() {
                        extruder.retract(&mut code, &job.motion, digits, &[], last_speed);
                    }
                    code.push_str("M976 S1 P1 ; scan model before printing 2nd layer\nM400 P100\n");
                    extruder.restart(&mut code, &job.motion, digits);
                }
            }
            commands.layer(&mut code, i);
            rates.prepare(job, i);
            let plan = cooling::Plan::new(job, i, &rates);
            let fan_start = code.len();
            fans.layer(&mut code, &plan);
            if i == 1 {
                heaters.second_layer(&mut code);
            }
            if let Some(events) = events {
                code.push_str(&events.before_paths);
            }
            let mut photo = events.and_then(|e| e.photo.as_ref());
            let mut active_path = None;
            let (travel, vertical) = job.motion.travel_speeds(i == 0);
            let mut approach = Approach {
                options,
                top,
                hop: job.motion.retraction.hop,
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
            let mut labeled = None::<usize>;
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
                    terminal_speed = job.wipe_speed(i, j, end, last_speed);
                    continue;
                }
                let mut start = None;
                if !job.labels.is_empty()
                    && !matches!(role, Role::Skirt | Role::Brim | Role::Travel)
                    && (labeled.is_none() || (job.labels.len() > 1 && m.role.travel()))
                {
                    let at = if m.role.travel() {
                        step.last().unwrap().to
                    } else {
                        m.from
                    };
                    let owner = job.label_index(at);
                    if labeled != Some(owner) {
                        if let Some(old) = labeled {
                            code.push_str(&job.labels[old].stop_comment);
                            code.push_str(&job.labels[old].end);
                        }
                        start = Some(&job.labels[owner]);
                        labeled = Some(owner);
                    }
                }
                if let Some(labels) = start {
                    code.push_str(&labels.comment);
                }
                if m.role.travel() && !step.is_empty() && job.motion.dynamics.enabled {
                    let target = if role == Role::SeamEntry {
                        l.moves.get(end + 1).map_or(role, |next| next.role)
                    } else {
                        role
                    };
                    let short = length(step[0].from, step.last().unwrap().to)
                        < job.motion.retraction.minimum;
                    commands.approach(&mut code, target, i == 0, short);
                }
                if job.motion.surface.contour.enabled && (m.role.travel() || pull.is_some()) {
                    // Leave a lowered edge vertically before moving in XY.
                    if current_z < top - 1e-7 {
                        extruder.cursor.z(&mut code, top, zd);
                        fixed(&mut code, " F", vertical * 60., 3);
                        options.finish(&mut code, "leave Z contour");
                        current_z = top;
                    }
                    approach.top = current_z;
                }
                if pull.is_some() {
                    extruder.retract(
                        &mut code,
                        &job.motion,
                        e,
                        wipe,
                        job.wipe_speed(i, j, end, last_speed),
                    );
                }
                if let Some(labels) = start {
                    code.push_str(&labels.start);
                }
                // A retraction without a hop still permits one direct XYZ
                // approach. Respect the Z feed component on short travels
                // and leave detours, wipes and ramped starts separate.
                if j == 0
                    && i > 0
                    && step.len() == 1
                    && m.role == Role::Travel
                    && wipe.is_empty()
                    && pull.is_none_or(|p| p.lift == Lift::None)
                    && job.motion.bed.collisions().is_empty()
                    && !job.motion.surface.contour.enabled
                    && (vertical == travel
                        || (job.frame.is_none() && {
                            let rise = l.z - job.layers[i - 1].z;
                            rise > 0.
                                && rise * travel <= vertical * length(m.from, m.to).hypot(rise)
                        }))
                    && !job.motion.vase.enabled
                    && l.moves.get(end).is_some_and(|next| next.scarf.is_none())
                {
                    let [x, y] = options.machine_xy(m.to);
                    extruder
                        .cursor
                        .xy(&mut code, [x, y], xy, Some((current_z, zd)));
                    fixed(&mut code, " F", travel * 60., 3);
                    options.finish(&mut code, "change layer");
                    if pull.is_some() {
                        extruder.restart(&mut code, &job.motion, e);
                    }
                    continue;
                }
                if j == 0 && global == 0 && self.frame.is_some() && m.role.travel() {
                    // Never map an unknown XY position into a reversed corner.
                    extruder.cursor.point[2] = current_z;
                } else if j == 0 {
                    extruder.cursor.z(&mut code, current_z, zd);
                    fixed(&mut code, " F", vertical * 60., 3);
                    options.finish(&mut code, "change layer");
                }
                if m.role.travel() || pull.is_some() {
                    let lift = pull.map_or(Lift::None, |p| p.lift);
                    // The initial positioning move without a lift uses the
                    // machine travel speed even on a slower first layer.
                    approach.travel = if j == 0 && lift == Lift::None {
                        job.motion.travel
                    } else {
                        travel
                    };
                    approach.write(&mut code, &mut extruder.cursor, step, lift, xy);
                    if pull.is_some() {
                        extruder.restart(&mut code, &job.motion, e);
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
                            &job.motion,
                            end,
                            next.role,
                            job.motion
                                .rate(
                                    job.deposition.get(i, next),
                                    next,
                                    i,
                                    l.thickness,
                                    area,
                                    None,
                                )
                                .1,
                        )
                    } else {
                        last_speed
                    };
                    let [x, y] = options.machine_xy(m.to);
                    extruder.cursor.xy(&mut code, [x, y], xy, None);
                    fixed(&mut code, " F", speed * 60., 3);
                    options.finish(&mut code, m.role.label());
                    continue;
                }
                let start_path = active_path != Some(m.role);
                if start_path {
                    commands.deposition(&mut code, m.role, i == 0);
                    active_path = Some(m.role);
                }
                if last_role != Some(m.role) {
                    hooks
                        .change_role(&mut code, info, &mut previous_role, m.role)
                        .expect("preflighted role change");
                    // Orca files use the same type tag for both ironing passes.
                    if m.role == Role::SupportIroning {
                        writeln!(code, ";TYPE:Ironing\n;SUPPORT_IRONING").unwrap();
                    } else {
                        writeln!(code, ";TYPE:{}", m.role.label()).unwrap();
                    }
                    last_role = Some(m.role);
                }
                let (height, flow, nominal_speed) = job.bead(i, m);
                fans.deposition(&mut code, &plan, m, l.moves.get(end));
                if (height - last_height).abs() > 1e-7 {
                    fixed(&mut code, ";HEIGHT:", height, 6);
                    code.push('\n');
                    last_height = height;
                }
                if (m.width - last_width).abs() > 1e-7 {
                    fixed(&mut code, ";WIDTH:", m.width, 6);
                    code.push('\n');
                    last_width = m.width;
                }
                if job.motion.surface.contour.enabled && m.scarf.is_none() {
                    let start_z = top + f64::from(m.contour[0]);
                    if (start_z - current_z).abs() > 1e-7 {
                        extruder.cursor.z(&mut code, start_z, zd);
                        fixed(&mut code, " F", vertical * 60., 3);
                        options.finish(&mut code, "set Z contour");
                        current_z = start_z;
                    }
                }
                if let Some(slope) = m.scarf {
                    let start_z = top - l.thickness * (1. - f64::from(slope.from));
                    if (start_z - current_z).abs() > 1e-6 {
                        extruder.cursor.z(&mut code, start_z, zd);
                        fixed(&mut code, " F", vertical * 60., 3);
                        options.finish(&mut code, "start scarf");
                        current_z = start_z;
                    }
                }
                let arc = job.deposition_arc(i, j, pulls.peek().map(|p| p.before));
                if pressure.enabled
                    && pressure.adaptive
                    && (start_path || m.starts_path || pressure.within)
                {
                    advance.update(
                        &mut code,
                        &l.moves[j..],
                        j,
                        &plan,
                        job.deposition.get(i, m),
                        (
                            height,
                            flow,
                            plan.peak(&job.motion, j, m.role, nominal_speed),
                        ),
                    );
                }
                let len = arc.as_ref().map_or_else(|| m.path_length(), |a| a.length);
                // Compensate and round once per original move. Fragmenting
                // a line must not turn it into several small-area features.
                let nominal = len * flow;
                let adjusted = job.corrected(m, i, len, nominal);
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
                        code.push_str(command);
                        fixed(&mut code, " X", x, xy);
                        fixed(&mut code, " Y", y, xy);
                        fixed(&mut code, " I", a, xy);
                        fixed(&mut code, " J", b, xy);
                    } else {
                        let point = if t == 1. {
                            m.to
                        } else {
                            std::array::from_fn(|k| m.from[k] + (m.to[k] - m.from[k]) * t)
                        };
                        let [x, y] = options.machine_xy(point);
                        let height = end_z.and_then(|end| {
                            let z = if t == 1. {
                                end
                            } else {
                                start_z + (end - start_z) * t
                            };
                            if (current_z - z).abs() > 1e-8 {
                                current_z = z;
                                Some((z, zd))
                            } else {
                                None
                            }
                        });
                        extruder.cursor.xy(&mut code, [x, y], xy, height);
                    }
                    let extrusion = if options.relative && (previous != 0. || t != 1.) {
                        relative_part(value, e, previous, t)
                    } else if t == 1. {
                        value
                    } else {
                        before + adjusted * t
                    };
                    last_speed = plan.speed(m.role, feed);
                    fixed(&mut code, " E", extrusion, e);
                    fixed(&mut code, " F", 60. * last_speed, 3);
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
                if let Some(curve) = rates.curve(j, job.motion.rates, nominal_speed) {
                    curve.visit(emit);
                } else {
                    emit(1., nominal_speed);
                }
                // A fitted arc consumes several original moves. Emit a photo
                // for a covered endpoint once, at the end of that arc.
                if let Some((at, text)) = photo
                    && (*at == j || *at < covered)
                {
                    code.push_str(text);
                    photo = None;
                }
            }
            if let Some((_, text)) = photo {
                code.push_str(text)
            }
            if let Some(i) = labeled {
                let labels = &job.labels[i];
                code.push_str(&labels.stop_comment);
                end_object = &labels.end;
            }
            fans.flush(&mut code, fan_start);
        }
        let last = jobs.last().unwrap();
        if jobs.iter().any(|j| j.layers.len() > 1) && export.recovery == Some(true) {
            set_recovery(&mut code, false);
        }
        if self.motion.retraction.enabled() {
            extruder.retract(
                &mut code,
                &self.motion,
                options.digits(Role::Travel).1,
                terminal,
                terminal_speed,
            );
        }
        code.push_str(end_object);
        fans.stop(&mut code);
        code.push_str(&last.program.end_filament);
        if let Some(script) = &last.program.end_machine {
            code.push_str(script)
        }
        heaters.finish(&mut code, last.program.end_machine.is_some());
        fans.finish_filter(&mut code);
        self.motion.details.write_block(&mut code);
        let usage = if jobs.len() == 1 {
            *self.usage.get_or_init(|| self.motion.usage(deposited))
        } else {
            self.motion.usage(deposited)
        };
        let material = self.motion.material;
        if material.pellets || material.price > 0. || material.density > 0. {
            writeln!(code, "; filament used [mm] = {:.6}", usage.length).unwrap();
            writeln!(code, "; filament used [cm3] = {:.6}", usage.volume_cm3).unwrap();
            writeln!(code, "; total filament used [g] = {:.6}", usage.mass_g).unwrap();
            writeln!(code, "; total filament cost = {:.6}", usage.cost).unwrap();
        }
        (code, starts)
    }
}

// OrcaSlicer's desktop postprocessor numbers all physical records,
// including blank lines, comments and commands inserted by scripts.
fn numbered(code: &str) -> String {
    let count = code.lines().count();
    let mut result =
        String::with_capacity(code.len() + count * (3 + count.max(1).ilog10() as usize));
    for (i, line) in code.split_terminator('\n').enumerate() {
        writeln!(result, "N{} {line}", i + 1).unwrap();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_numbers_include_empty_records_and_terminate_the_last_command() {
        assert_eq!(numbered(""), "");
        assert_eq!(
            numbered("; prova\n\nM117 Caffè"),
            "N1 ; prova\nN2 \nN3 M117 Caffè\n"
        );
        assert_eq!(numbered("G21\n"), "N1 G21\n");
    }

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
