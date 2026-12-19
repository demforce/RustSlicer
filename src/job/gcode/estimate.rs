//! Estimate motion from final (not yet numbered) simulator instructions.
//! Apply feed, axis and junction limits before the two acceleration passes.
mod transitions;
use super::{Job, Motion};
use crate::dynamics::Flavor;
use std::fmt::Write;

#[derive(Debug)]
pub struct Estimate {
    pub layers: Vec<f64>,
    pub seconds: f64,
    pub total_cost: f64,
    updates: Vec<(usize, u32, u64)>,
}

impl Estimate {
    /// Replay the same absolute XYZ subset used by the simulator on a reference
    /// export. Assumes millimetres, origin at zero and unnumbered commands.
    pub fn motion_seconds(motion: &Motion, code: &str) -> f64 {
        let mut p = Planner::new(motion);
        for line in code.lines() {
            p.line(line)
        }
        let mut durations = [0.];
        p.finish(&mut durations, |_, _| ());
        durations[0]
    }

    pub fn short_time(&self) -> String {
        short_time(self.seconds)
    }
    pub(super) fn progress(&self, code: &str) -> String {
        let mut out = String::with_capacity(code.len());
        let mut updates = self.updates.iter().peekable();
        for (index, line) in code.split_inclusive('\n').enumerate() {
            while let Some(&&(_, percent, minutes)) =
                updates.peek().filter(|(at, _, _)| *at == index)
            {
                writeln!(out, "M73 P{percent} R{minutes}").unwrap();
                updates.next();
            }
            out.push_str(line);
        }
        out.push_str("M73 P100 R0\n");
        out
    }
}

fn short_time(seconds: f64) -> String {
    let t = seconds as u64;
    if t < 1 && seconds > 0. {
        return "<1s".into();
    }
    if t < 60 {
        return format!("{t}s");
    }
    if t < 3600 {
        return format!("{}m{}s", t / 60, t % 60);
    }
    let minutes = t.saturating_add(30) / 60;
    let hours = minutes / 60;
    if hours < 24 {
        format!("{hours}h{}m", minutes % 60)
    } else {
        format!("{}d{}h{}m", hours / 24, hours % 24, minutes % 60)
    }
}

struct Block {
    layer: usize,
    length: f64,
    feed: f64,
    acceleration: f64,
    entry: f64,
}

impl Block {
    fn reachable(&self, from: f64) -> f64 {
        (from * from + 2. * self.acceleration * self.length)
            .sqrt()
            .min(self.feed)
    }
    fn duration(&self, exit: f64) -> f64 {
        let a = self.acceleration;
        let peak = (self.length * a + (self.entry * self.entry + exit * exit) / 2.)
            .sqrt()
            .min(self.feed);
        let ramps = (2. * peak - self.entry - exit) / a;
        let distance = (2. * peak * peak - self.entry * self.entry - exit * exit) / (2. * a);
        ramps + (self.length - distance).max(0.) / peak
    }
}

// Read only commands produced by this exporter. Extruder resets, feed-only
// commands and helical arcs are common even in jobs with a single tool.
struct Planner {
    position: [f64; 4],
    relative: bool,
    feed: f64,
    acceleration: [f64; 3],
    limits: crate::dynamics::Limits,
    minimum: [f64; 2],
    last: [f64; 4],
    layer: usize,
    blocks: Vec<Block>,
    delays: Vec<(usize, f64)>,
    initial_load: Option<f64>,
    stop: bool,
    rrf: bool,
    deviation: f64,
    klipper: bool,
}

fn cap(value: f64, limit: f64) -> f64 {
    if limit > 0. { value.min(limit) } else { value }
}

impl Planner {
    fn new(motion: &Motion) -> Self {
        let limits = motion.dynamics.limits;
        let rrf = motion.dynamics.flavor == Flavor::RepRapFirmware;
        let travel = if matches!(motion.dynamics.flavor, Flavor::Marlin | Flavor::Klipper) {
            limits.extruding
        } else {
            limits.travel
        };
        Self {
            position: [0.; 4],
            relative: false,
            feed: 0.,
            acceleration: [limits.extruding, travel, limits.retracting],
            limits,
            minimum: if rrf { [0.; 2] } else { motion.export.minimum },
            last: [0.; 4],
            layer: 0,
            blocks: vec![],
            delays: vec![],
            initial_load: Some(
                motion
                    .details
                    .get("machine_load_filament_time")
                    .parse()
                    .unwrap(),
            ),
            stop: false,
            rrf,
            deviation: if motion.dynamics.flavor == Flavor::Marlin2 {
                limits.junction
            } else {
                0.
            },
            klipper: motion.dynamics.flavor == Flavor::Klipper,
        }
    }

    fn line(&mut self, line: &str) {
        let Some(command) = line.split(';').next() else {
            return;
        };
        let mut words = command.split_ascii_whitespace();
        let Some(kind) = words.next() else { return };
        match kind {
            "T0" => {
                if let Some(seconds) = self.initial_load.take().filter(|&t| t > 0.) {
                    self.delays.push((self.layer, seconds));
                    self.stop = true;
                }
                return;
            }
            "G28" => {
                // Orca renders a homing command as a move to zero on the
                // named axes using the previous feed, even in the end script.
                let mut home = String::from("G1");
                for word in words {
                    match word.as_bytes()[0] {
                        b'X' => home.push_str(" X0"),
                        b'Y' => home.push_str(" Y0"),
                        b'Z' => home.push_str(" Z0"),
                        _ => (),
                    }
                }
                self.line(if home == "G1" { "G1 X0 Y0 Z0" } else { &home });
                return;
            }
            "M82" => {
                self.relative = false;
                return;
            }
            "M83" => {
                self.relative = true;
                return;
            }
            "M0" | "M25" | "M400" | "M600" | "M601" | "PAUSE" | "M226" | "M2000" | "M10710"
            | "G4" => {
                if matches!(kind, "G4" | "M400") {
                    let parameter = |letter| {
                        words.clone().find_map(|w| {
                            w.strip_prefix(letter)?
                                .parse::<f64>()
                                .ok()
                                .filter(|v| v.is_finite() && *v >= 0.)
                        })
                    };
                    let seconds = if kind == "G4" { parameter('S') } else { None };
                    if let Some(t) = seconds.or_else(|| parameter('P').map(|ms| ms / 1000.)) {
                        self.delays.push((self.layer, t));
                    }
                }
                self.stop = true;
                return;
            }
            "G0" | "G1" | "G2" | "G3" | "G92" | "M201" | "M203" | "M204" | "M205" | "M566"
            | "SET_VELOCITY_LIMIT" => {}
            _ => return,
        }
        let from = self.position;
        let mut center = [0.; 2];
        for word in words {
            if kind == "SET_VELOCITY_LIMIT" {
                if let Some((key, value)) = word.split_once('=')
                    && let Ok(v) = value.parse::<f64>()
                    && v.is_finite()
                    && v > 0.
                {
                    match key {
                        "ACCEL" => self.acceleration.fill(v),
                        "SQUARE_CORNER_VELOCITY" => self.limits.jerk[..2].fill(v),
                        _ => (),
                    }
                }
                continue;
            }
            let Some(name) = word.as_bytes().first() else {
                continue;
            };
            let Some(value) = word
                .get(1..)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite())
            else {
                continue;
            };
            if kind == "M204" {
                match name {
                    b'S' => self.acceleration[..2].fill(value),
                    b'P' => self.acceleration[0] = value,
                    b'T' => self.acceleration[1] = value,
                    b'R' => self.acceleration[2] = value,
                    _ => (),
                }
                continue;
            }
            if kind == "M205" && *name == b'J' {
                self.deviation = value;
                continue;
            }
            let axis = match name {
                b'X' => 0,
                b'Y' => 1,
                b'Z' => 2,
                b'E' => 3,
                b'I' => {
                    center[0] = value;
                    continue;
                }
                b'J' => {
                    center[1] = value;
                    continue;
                }
                b'F' if kind.starts_with('G') => {
                    self.feed = value / 60.;
                    continue;
                }
                _ => continue,
            };
            match kind {
                "M201" => self.limits.acceleration[axis] = value,
                "M203" => self.limits.speed[axis] = value / if self.rrf { 60. } else { 1. },
                "M205" => self.limits.jerk[axis] = value,
                "M566" => self.limits.jerk[axis] = value / 60.,
                _ if axis == 3 && self.relative && kind != "G92" => self.position[axis] += value,
                _ => self.position[axis] = value,
            }
        }
        if !matches!(kind, "G0" | "G1" | "G2" | "G3") {
            return;
        }
        let delta: [f64; 4] = std::array::from_fn(|i| self.position[i] - from[i]);
        let [x, y, z, e] = delta;
        let radius = center[0].hypot(center[1]);
        let arc = matches!(kind, "G2" | "G3") && radius > 1e-8;
        let xy = if arc {
            let start = (-center[1]).atan2(-center[0]);
            let end = (y - center[1]).atan2(x - center[0]);
            let angle = if kind == "G2" {
                start - end
            } else {
                end - start
            }
            .rem_euclid(std::f64::consts::TAU);
            radius
                * if angle < 1e-9 {
                    std::f64::consts::TAU
                } else {
                    angle
                }
        } else {
            x.hypot(y)
        };
        let length = xy.hypot(z);
        let pure_e = length == 0.;
        let length = if pure_e { e.abs() } else { length };
        if length <= 1e-9 || self.feed <= 0. {
            return;
        }
        let travel = e == 0.;
        let index = if pure_e { 2 } else { usize::from(travel) };
        let mut feed = self.feed.max(self.minimum[usize::from(travel)]);
        let mut acceleration = self.acceleration[index];
        if acceleration <= 0. {
            acceleration = 1500.
        }
        let mut entry = delta.map(|v| v / length);
        let mut exit = entry;
        if arc {
            let sign = if kind == "G2" { -1. } else { 1. };
            let k = sign * xy / (radius * length);
            entry[0] = center[1] * k;
            entry[1] = -center[0] * k;
            exit[0] = (center[1] - y) * k;
            exit[1] = (x - center[0]) * k;
        }
        // The chord length divided by the change of unit direction gives
        // the local radius for shallow turns on polygonal contours.
        let previous_xy = self.last[0].hypot(self.last[1]);
        if arc {
            feed = cap(feed, (self.acceleration[0] * radius).sqrt());
        } else if !self.klipper && xy > 0. && previous_xy > 0. {
            let change =
                (x / xy - self.last[0] / previous_xy).hypot(y / xy - self.last[1] / previous_xy);
            if change > 0.00001 && change < 0.5 {
                feed = cap(feed, (self.acceleration[0] * xy / change).sqrt());
            }
        }
        for (i, &fraction) in entry.iter().enumerate() {
            let factor = if arc && i < 2 {
                xy / length
            } else {
                fraction.abs()
            };
            if factor > 1e-10 {
                feed = cap(feed, self.limits.speed[i] / factor);
                acceleration = cap(acceleration, self.limits.acceleration[i] / factor);
            }
        }
        let mut junction = if self.stop {
            0.
        } else {
            self.blocks.last().map_or(0., |b| b.feed.min(feed))
        };
        if junction > 0. && self.deviation > 0. {
            junction = junction.min(self.corner_limit(entry, length, acceleration));
        } else {
            for (i, &component) in entry.iter().enumerate() {
                let change = (component - self.last[i]).abs();
                if change > 1e-9 {
                    junction = cap(junction, self.limits.jerk[i] / change);
                }
            }
        }
        self.stop = false;
        self.last = exit;
        self.blocks.push(Block {
            layer: self.layer,
            length,
            feed,
            acceleration,
            entry: junction,
        });
    }

    // Marlin 2 uses XYZE unit vectors and limits acceleration in the
    // direction of the turn, which can differ from either segment.
    fn corner_limit(&self, entry: [f64; 4], length: f64, accel: f64) -> f64 {
        let norm = |v: [f64; 4]| v.iter().map(|n| n * n).sum::<f64>().sqrt();
        let unit = |v: [f64; 4]| {
            let magnitude = norm(v);
            v.map(|n| n / magnitude)
        };
        let (a, b) = (unit(self.last), unit(entry));
        let dot = a
            .iter()
            .zip(b)
            .map(|(x, y)| x * y)
            .sum::<f64>()
            .clamp(-1., 1.);
        if dot < -0.999999 {
            return 0.;
        }
        if dot >= 1. - 1e-12 {
            return f64::INFINITY;
        }
        let turn = unit(std::array::from_fn(|i| b[i] - a[i]));
        let mut acceleration = accel;
        for (axis, direction) in turn.into_iter().enumerate() {
            if direction.abs() > 1e-10 {
                acceleration = cap(
                    acceleration,
                    self.limits.acceleration[axis] / direction.abs(),
                );
            }
        }
        let sine = ((1. + dot) * 0.5).sqrt();
        let mut radius = self.deviation * sine / (1. - sine);
        if length < 1. && dot > std::f64::consts::FRAC_1_SQRT_2 {
            radius = radius.min(length / dot.acos());
        }
        (acceleration * radius).sqrt()
    }
    fn finish(mut self, durations: &mut [f64], mut record: impl FnMut(usize, f64)) {
        for (layer, seconds) in self.delays {
            durations[layer] += seconds;
        }
        let mut next = 0.;
        for b in self.blocks.iter_mut().rev() {
            b.entry = b.entry.min(b.reachable(next));
            next = b.entry;
        }
        let mut reachable = 0.;
        for b in &mut self.blocks {
            b.entry = b.entry.min(reachable);
            reachable = b.reachable(b.entry);
        }
        for (i, b) in self.blocks.iter().enumerate() {
            let exit = self.blocks.get(i + 1).map_or(0., |n| n.entry);
            let duration = b.duration(exit);
            durations[b.layer] += duration;
            record(i, duration);
        }
    }
}

pub(super) fn estimate(job: &Job, code: &str) -> Estimate {
    sequence(std::slice::from_ref(job), code)
}

pub(super) fn sequence(jobs: &[Job], code: &str) -> Estimate {
    let job = &jobs[0];
    let mut p = Planner::new(&job.motion);
    let mut layers = vec![0.; jobs.iter().map(|j| j.layers.len()).sum()];
    // Keep motion samples only while building M73. The cached estimate
    // needs just the lines where the percent or minute changes.
    let enabled = job.motion.export.progress == Some(true);
    let mut samples = Vec::new();
    let mut first = 0;
    let mut wait = 0.;
    for (index, line) in code.lines().enumerate() {
        if let Some(layer) = line
            .strip_prefix(";LAYER:")
            .and_then(|s| s.parse::<usize>().ok())
            && layer < layers.len()
        {
            p.layer = layer;
            if layer == 0 {
                first = index;
            }
        }
        let count = p.blocks.len();
        let delays = p.delays.len();
        p.line(line);
        if enabled {
            if p.delays.len() > delays {
                wait += p.delays[delays].1;
            }
            if p.blocks.len() > count {
                samples.push((index + 1, wait));
            }
        }
    }
    let mut elapsed = 0.;
    p.finish(&mut layers, |i, duration| {
        if enabled {
            elapsed += duration;
            samples[i].1 += elapsed;
        }
    });
    let seconds = layers.iter().sum::<f64>();
    let mut updates = vec![];
    if enabled {
        let minutes = |s: f64| ((s + 0.5) / 60.) as u64;
        let mut last = (0, minutes(seconds));
        updates.push((first, last.0, last.1));
        for (line, time) in samples {
            let next = ((100. * time / seconds) as u32, minutes(seconds - time));
            if next != last && next.0 < 100 && time < seconds - 1e-8 {
                updates.push((line, next.0, next.1));
                last = next;
            }
        }
    }
    Estimate {
        seconds,
        layers,
        updates,
        total_cost: jobs.iter().map(|j| j.usage().cost).sum::<f64>()
            + job.motion.export.hourly * seconds / 3600.,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seconds(code: &str) -> f64 {
        let mut p = Planner::new(&Motion::default());
        for line in code.lines() {
            p.line(line)
        }
        let mut t = [0.];
        p.finish(&mut t, |_, _| ());
        t[0]
    }
    #[test]
    fn continuous_motion_and_stops() {
        let one = seconds("G1 X100 F6000");
        assert!((one - 1.1).abs() < 1e-8);
        assert!((one - seconds("G1 X50 F6000\nG1 X100")).abs() < 1e-8);
        assert!((seconds("G1 X50 F6000\nM400\nG1 X100") - 1.2).abs() < 1e-8);
        assert!((seconds("G1 X0.1 F6000") - 0.02).abs() < 1e-8);
    }
    #[test]
    fn arcs_and_extruder_coordinates() {
        assert!((seconds("G3 X0 Y0 I10 J0 F600") - (std::f64::consts::TAU + 0.01)).abs() < 1e-7);
        assert_eq!(
            seconds("M82\nG1 E5 F600\nG92 E0\nG1 E5"),
            seconds("M83\nG1 E5 F600\nG1 E5")
        );
    }
    #[test]
    fn homing_axis_deviation_and_wait() {
        assert_eq!(
            seconds("G1 Y10 X100 F1800\nG28 X"),
            seconds("G1 Y10 X100 F1800\nG1 X0")
        );
        let corner = "G1 X10 F1800\nG1 Y10";
        assert!(seconds(&format!("M205 J0.01\n{corner}")) > seconds(corner));
        assert!((seconds("M400 P100\nG4 P10") - 0.11).abs() < 1e-7);
    }

    #[test]
    fn short_display_rounds_hours() {
        assert_eq!(short_time(59.99), "59s");
        assert_eq!(short_time(3599.99), "59m59s");
        assert_eq!(short_time(3630.), "1h1m");
        assert_eq!(short_time(86399.), "1d0h0m");
    }
}
