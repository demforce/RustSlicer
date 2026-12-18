//! Single-tool layer time and fan commands. Work in mm/s until feedrate
//! rounding so that the time estimate and adaptive PA use the same plan.
use super::{Job, Lift, Motion, Move, Role, length};
use crate::cooling::Cooling;
use std::fmt::Write;

#[derive(Default)]
struct Timing {
    fixed: f64,
    adjustable: f64,
    // Coalesce consecutive equal rates, common on long curved walls.
    runs: Vec<(f64, f64)>,
}

impl Timing {
    fn add(&mut self, cfg: Cooling, role: Role, speed: f64, distance: f64) {
        if !cfg.slow || speed <= cfg.min_speed || (cfg.keep_outer && role == Role::OuterWall) {
            self.fixed += distance / speed;
            return;
        }
        self.adjustable += distance / speed;
        if let Some((v, d)) = self.runs.last_mut()
            && *v == speed
        {
            *d += distance;
        } else {
            self.runs.push((speed, distance));
        }
    }

    fn measure(job: &Job, index: usize, rates: &super::equalize::Planner) -> Self {
        let motion = &job.motion;
        let l = &job.layers[index];
        let (travel, vertical) = motion.travel_speeds(index == 0);
        let mut time = Self::default();
        let mut pulls = l.retractions.iter().peekable();
        let mut previous = 0_f64;
        let mut last_e = 0.;
        let mut active = None;
        let mut covered = 0;
        let mut offset = 0_f64;
        let r = motion.retraction;
        for (j, step) in l.steps() {
            if j < covered {
                continue;
            }
            let pull = pulls.next_if(|p| p.before == j);
            let m = &step[0];
            // Orca starts timing at the first extrusion, after positioning.
            if !m.extrude && previous == 0. {
                continue;
            }
            if motion.surface.contour.enabled && (m.role.travel() || pull.is_some()) && offset < 0.
            {
                time.fixed -= offset / vertical;
                offset = 0.;
            }
            if m.role.travel() {
                active = None;
                if pull.is_some() {
                    last_e = if r.firmware {
                        0.
                    } else {
                        (r.length + r.restart_extra).abs()
                    };
                }
                let (wipe, legs) =
                    step.split_at(step.iter().take_while(|m| m.role == Role::Wipe).count());
                if legs.is_empty() {
                    continue;
                }
                let mut distance: f64 = legs.iter().map(|m| length(m.from, m.to)).sum();
                if let Some(p) = pull {
                    let wipe_speed = if r.wipe.role_speed {
                        previous
                    } else {
                        r.wipe.speed.resolve(motion.travel)
                    }
                    .max(10.);
                    let wipe_time =
                        wipe.iter().map(|m| length(m.from, m.to)).sum::<f64>() / wipe_speed;
                    let [before, _, after] = r.wipe.split(r.length, wipe_time * r.speed);
                    time.fixed += wipe_time;
                    if !r.firmware {
                        let restart = if r.restart_speed > 0. {
                            r.restart_speed
                        } else {
                            r.speed
                        };
                        time.fixed += (before + after) / r.speed
                            + (r.length + r.restart_extra).abs() / restart;
                    }
                    match p.lift {
                        Lift::None => (),
                        Lift::Normal => time.fixed += 2. * r.hop / vertical,
                        Lift::Slope { apex } => {
                            let run = length(legs[0].from, apex);
                            distance += run.hypot(r.hop) - run;
                            time.fixed += r.hop / vertical;
                        }
                        Lift::Spiral { center, .. } => {
                            let circle = std::f64::consts::TAU * length(legs[0].from, center);
                            time.fixed += (circle.hypot(r.hop) + r.hop) / vertical;
                        }
                    }
                }
                time.fixed += distance / travel;
                continue;
            }
            if !m.extrude {
                let speed = if m.role == Role::SeamEntry {
                    job.bead(index, &l.moves[j + 1]).2
                } else {
                    previous
                };
                time.fixed += length(m.from, m.to) / speed;
                continue;
            }
            let (_, flow, speed) = job.bead(index, m);
            if motion.surface.contour.enabled {
                if previous != 0. {
                    time.fixed += (f64::from(m.contour[0]) - offset).abs() / vertical;
                }
                offset = f64::from(m.contour[1]);
            }
            previous = speed;
            let mut distance = m.path_length();
            if let Some(arc) = job.deposition_arc(index, j, pulls.peek().map(|p| p.before)) {
                covered = j + arc.count;
                distance = arc.length;
            }
            if motion.gcode.relative {
                // In Orca 2.5.4 CoolingBuffer, a separate feed-only G1
                // inherits the last relative E field before the accumulator
                // resets. Match its timing estimate at path boundaries only.
                // This is never an extra extrusion in the exported G-code.
                if active != Some(m.role) || m.starts_path {
                    time.add(motion.cooling, m.role, speed, last_e);
                }
                last_e = job.corrected(m, index, distance, flow * distance);
                active = Some(m.role);
            }
            if let Some(dz) = m
                .spiral
                .map(|r| r.to - r.from)
                .or_else(|| m.scarf.map(|r| r.to - r.from))
            {
                distance = distance.hypot(l.thickness * f64::from(dz));
            }
            if let Some(curve) = rates.curve(j, motion.rates, speed) {
                let mut from = 0.;
                curve.visit(|t, v| {
                    time.add(motion.cooling, m.role, v, distance * (t - from));
                    from = t;
                    previous = v;
                });
            } else {
                time.add(motion.cooling, m.role, speed, distance);
            }
        }
        time
    }

    // For one extruder, slowing the fastest group first is equivalent to
    // finding a common cap. Include slower groups only as the cap reaches
    // them. No search over the original toolpath is necessary.
    fn solve(mut self, cfg: Cooling) -> (f64, Limit) {
        let target = 1.001 * cfg.seconds;
        let total = self.fixed + self.adjustable;
        if total >= target || self.adjustable <= 0. {
            return (total, Limit::None);
        }
        if cfg.min_speed == 0. {
            return (
                target,
                Limit::Ratio(self.adjustable / (target - self.fixed)),
            );
        }
        self.runs.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let mut distance = 0.;
        let mut remaining = self.adjustable;
        let mut cap = 0.;
        for (v, d) in self.runs {
            if v <= cap {
                break;
            }
            distance += d;
            remaining -= d / v;
            cap = distance / (target - self.fixed - remaining);
        }
        cap = cap.max(cfg.min_speed);
        (self.fixed + remaining + distance / cap, Limit::Cap(cap))
    }
}

enum Limit {
    None,
    Ratio(f64),
    Cap(f64),
}

pub(super) struct Plan<'a> {
    pub rates: &'a super::equalize::Planner,
    pub index: usize,
    limit: Limit,
    keep_outer: bool,
    base: f64,
    overhang: f64,
    overrides: bool,
}

impl<'a> Plan<'a> {
    pub fn new(job: &Job, index: usize, rates: &'a super::equalize::Planner) -> Self {
        let cfg = job.motion.cooling;
        let (seconds, limit) = if cfg.enabled {
            Timing::measure(job, index, rates).solve(cfg)
        } else {
            (0., Limit::None)
        };
        let (base, overhang, overrides) = Self::part(cfg, index, seconds);
        Self {
            index,
            rates,
            limit,
            keep_outer: cfg.keep_outer,
            base,
            overhang,
            overrides,
        }
    }

    fn part(c: Cooling, i: usize, seconds: f64) -> (f64, f64, bool) {
        if !c.enabled || i < c.off_layers {
            return (0., 0., false);
        }
        let anchored = c.off_layers == 0 && c.first >= 0;
        if i == 0 && anchored {
            return (f64::from(c.first), 0., false);
        }
        let base = if seconds < c.seconds {
            c.max
        } else if seconds < c.fan_seconds {
            let t = (seconds - c.seconds) / (c.fan_seconds - c.seconds);
            (c.max + t * (c.min - c.max)).floor()
        } else if c.always_on {
            c.min
        } else {
            0.
        };
        let ramp = |value: f64| {
            if i + 1 >= c.full_layer {
                value
            } else if anchored {
                let first = f64::from(c.first);
                (first + (value - first) * i as f64 / (c.full_layer - 1) as f64).round()
            } else {
                (value * (i + 1 - c.off_layers) as f64 / (c.full_layer - c.off_layers) as f64)
                    .round()
            }
        };
        let base = ramp(base);
        (base, base.max(ramp(f64::from(c.overhang))), true)
    }

    pub fn peak(&self, job: &Motion, j: usize, role: Role, speed: f64) -> f64 {
        if let Some(curve) = self.rates.curve(j, job.rates, speed) {
            let mut max = 0_f64;
            curve.visit(|_, v| max = max.max(v));
            self.speed(role, max)
        } else {
            self.speed(role, speed)
        }
    }

    pub fn speed(&self, role: Role, requested: f64) -> f64 {
        if self.keep_outer && role == Role::OuterWall {
            return requested;
        }
        let adjusted = match self.limit {
            Limit::None => return requested,
            Limit::Cap(cap) if requested <= cap => return requested,
            Limit::Cap(cap) => cap,
            Limit::Ratio(ratio) => requested * ratio,
        };
        requested.min((60. * adjusted).round().max(1.) / 60.)
    }

    fn requested(&self, c: Cooling, m: &Move, entering: bool) -> f64 {
        if !self.overrides {
            return self.base;
        }
        match m.role {
            Role::SupportInterface if c.interface >= 0 => f64::from(c.interface),
            Role::Ironing | Role::SupportIroning if c.ironing >= 0 => f64::from(c.ironing),
            Role::InternalBridge if c.bridges && c.internal >= 0 => f64::from(c.internal),
            Role::InternalBridge | Role::Overhang | Role::Bridge if c.bridges => self.overhang,
            Role::OuterWall if c.bridges && c.threshold == 0 => self.overhang,
            Role::OuterWall | Role::InnerWall
                if c.bridges
                    && c.threshold > 0
                    && (((entering || m.curled_speed != 0) && m.bridge_edge)
                        || Cooling::THRESHOLDS[usize::from(m.overhang)] >= c.threshold) =>
            {
                self.overhang
            }
            _ => self.base,
        }
    }
}

pub(super) struct Fans {
    config: Cooling,
    format: super::Gcode,
    part: Option<f64>,
    auxiliary: Option<u8>,
    schedule: Option<super::fan::Schedule>,
}

impl Fans {
    pub fn start(motion: &Motion, code: &mut String) -> Self {
        let c = motion.cooling;
        let fans = Self {
            config: c,
            format: motion.gcode,
            part: None,
            auxiliary: None,
            schedule: super::fan::Schedule::new(motion),
        };
        if c.auxiliary && c.off_layers > 0 {
            fans.stop(code);
        }
        fans
    }

    pub fn chamber(&self, code: &mut String, heating: bool) {
        if self.config.enabled && self.config.auxiliary {
            self.aux(code, if heating { 100 } else { 0 });
        }
    }

    pub fn start_filter(&self, code: &mut String) {
        let c = self.config;
        if c.enabled && c.filtration && c.filter && c.during {
            self.exhaust(code, c.during_speed);
        }
    }

    pub fn stop(&self, code: &mut String) {
        if !self.config.enabled {
            return;
        }
        code.push_str("M106 S0");
        self.format.finish(code, "disable fan");
        if self.config.auxiliary {
            self.aux(code, 0);
        }
    }

    fn aux(&self, code: &mut String, speed: u8) {
        write!(code, "M106 P2 S{}", u16::from(speed) * 255 / 100).unwrap();
        self.format.finish(
            code,
            if speed == 0 {
                "disable additional fan"
            } else {
                "enable additional fan"
            },
        );
    }

    fn exhaust(&self, code: &mut String, percent: u8) {
        write!(
            code,
            "M106 P3 S{}",
            (f64::from(percent) / 100. * 255.) as u8
        )
        .unwrap();
        self.format.finish(
            code,
            if percent == 0 {
                "disable exhaust fan"
            } else {
                "enable exhaust fan"
            },
        );
    }

    pub fn flush(&mut self, code: &mut String, start: usize) {
        if let Some(schedule) = &mut self.schedule {
            schedule.flush(code, start);
        }
    }

    fn set(&mut self, code: &mut String, percent: f64, overhang: bool) {
        if self.part != Some(percent) {
            self.part = Some(percent);
            let percent = percent.trunc();
            let pwm = if percent > 0. {
                percent.max(f64::from(self.config.min_pwm))
            } else {
                0.
            };
            let pwm = (255.5 * pwm / 100.) as u8;
            if let Some(schedule) = &mut self.schedule {
                schedule.request(code.len(), pwm, overhang);
            } else {
                super::fan::write(code, self.format, pwm);
            }
        }
    }

    pub fn layer(&mut self, code: &mut String, plan: &Plan) {
        let c = self.config;
        if !c.enabled {
            return;
        }
        self.set(code, plan.base, false);
        let aux = if plan.index < c.off_layers {
            0
        } else {
            c.auxiliary_speed
        };
        if c.auxiliary && self.auxiliary != Some(aux) {
            self.auxiliary = Some(aux);
            self.aux(code, aux);
        }
    }

    pub fn deposition(&mut self, code: &mut String, plan: &Plan, m: &Move, next: Option<&Move>) {
        if self.config.enabled {
            // Start cooling as the last supported wall segment enters a
            // bridge. On the way out the following point is supported.
            let entering = next.is_some_and(|n| n.role == Role::Overhang);
            let target = plan.requested(self.config, m, entering);
            // End an overhang override before opening the next role.
            if m.role == Role::InternalBridge
                && plan.overhang != plan.base
                && self.part == Some(plan.overhang)
                && self.config.internal >= 0
                && target != plan.overhang
            {
                self.set(code, plan.base, false);
            }
            self.set(code, target, m.role == Role::Overhang);
        }
    }

    pub fn finish_filter(self, code: &mut String) {
        let c = self.config;
        if c.enabled && c.filtration && c.filter && c.after {
            self.exhaust(code, c.after_speed);
        }
    }
}
