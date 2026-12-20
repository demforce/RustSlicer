//! Firmware motion state is modal and survives layer changes. Keep this
//! separate from feed-rate and volumetric controls, which operate on moves.
use super::{Gcode, Role};
use crate::dynamics::{Dynamics, Flavor::*};
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Layer,
    Print,
    Travel,
}

pub(super) struct Commands<'a> {
    cfg: &'a Dynamics,
    format: Gcode,
    print: f64,
    travel: f64,
    jerk: f64,
}

fn cap(value: f64, limit: f64) -> f64 {
    if limit > 0. { value.min(limit) } else { value }
}

impl<'a> Commands<'a> {
    pub fn new(cfg: &'a Dynamics, format: Gcode) -> Self {
        Self {
            cfg,
            format,
            print: 0.,
            travel: 0.,
            jerk: 0.,
        }
    }

    pub fn header(&self, out: &mut String) {
        let cfg = self.cfg;
        let m = cfg.limits;
        let f = cfg.flavor;
        if !cfg.enabled || !m.emit || matches!(f, Klipper | Repetier) {
            return;
        }
        let units = if f == RepRapFirmware { 60. } else { 1. };
        let [x, y, z, e] = m.acceleration.map(f64::round);
        write!(out, "M201 X{x} Y{y} Z{z} E{e}").unwrap();
        self.format.finish(out, "maximum axis acceleration");
        let [x, y, z, e] = m.speed.map(|v| (v * units).round());
        write!(out, "M203 X{x} Y{y} Z{z} E{e}").unwrap();
        self.format.finish(out, "maximum axis speed");
        let p = m.extruding.round();
        let t = if f == Marlin { p } else { m.travel.round() };
        write!(out, "M204 P{p}").unwrap();
        if f != RepRapFirmware {
            write!(out, " R{}", m.retracting.round()).unwrap();
        }
        write!(out, " T{t}").unwrap();
        self.format.finish(out, "machine acceleration limits");
        let [x, y, z, e] = m.jerk.map(|v| v * units);
        let cmd = if f == RepRapFirmware { "M566" } else { "M205" };
        write!(out, "{cmd} X{x:.2} Y{y:.2} Z{z:.2} E{e:.2}").unwrap();
        self.format.finish(out, "machine jerk limits");
        self.junction(out, m.junction);

        let s = cfg.shaping;
        if !s.emit || f == Marlin {
            return;
        }
        let disable = s.kind == "Disable";
        let shared = f == RepRapFirmware;
        for (i, axis) in ['X', 'Y'].into_iter().enumerate() {
            let freq = if disable { 0. } else { s.frequency[i] };
            let damp = if disable { 0. } else { s.damping[i] };
            let kind = shared && !matches!(s.kind, "Default" | "Disable" | "DAA");
            if shared && !kind && !disable && freq == 0. && damp == 0. {
                break;
            }
            out.push_str("M593");
            if kind {
                write!(out, " P\"{}\"", s.kind).unwrap();
            }
            if !shared && !disable {
                write!(out, " {axis}").unwrap();
            }
            if freq > 0. || disable {
                write!(out, " F{freq:.2}").unwrap();
            }
            if damp > 0. || disable {
                let key = if shared { 'S' } else { 'D' };
                write!(out, " {key}{damp:.3}").unwrap();
            }
            self.format.finish(out, "override input shaping");
            if shared || disable {
                break;
            }
        }
    }

    fn junction(&self, out: &mut String, value: f64) {
        let max = self.cfg.limits.junction;
        if self.cfg.flavor == Marlin2 && max > 0. && value > 0. {
            write!(out, "M205 J{:.3}", value.min(max)).unwrap();
            self.format.finish(out, "junction deviation");
        }
    }

    pub fn layer(&mut self, out: &mut String, index: usize) {
        if !self.cfg.enabled || index > 1 {
            return;
        }
        let (a, j) = (&self.cfg.acceleration, &self.cfg.jerk);
        // First-layer overrides are explicitly restored on layer two,
        // before any other motion commands for that layer.
        if a.first > 0. {
            self.adjust(
                out,
                Change::Layer,
                if index == 0 { a.first } else { a.default },
                0.,
            );
        }
        if j.first > 0. {
            self.adjust(
                out,
                Change::Layer,
                0.,
                if index == 0 { j.first } else { j.default },
            );
        }
        if index == 0 {
            self.junction(out, j.junction);
        }
    }

    pub fn deposition(&mut self, out: &mut String, role: Role, first: bool) {
        if !self.cfg.enabled {
            return;
        }
        let j = &self.cfg.jerk;
        let acceleration = self.cfg.acceleration.for_role(role, first);
        let jerk = if first && j.first > 0. {
            j.first
        } else {
            match role {
                Role::OuterWall => j.outer,
                Role::InnerWall => j.inner,
                Role::Top if j.top > 0. => j.top,
                Role::Top
                | Role::Bottom
                | Role::Bridge
                | Role::InternalBridge
                | Role::Sparse
                | Role::Solid
                | Role::Ironing
                | Role::SupportIroning => j.infill,
                _ => 0.,
            }
        };
        self.adjust(
            out,
            Change::Print,
            acceleration,
            if jerk > 0. { jerk } else { j.default },
        );
    }

    pub fn approach(&mut self, out: &mut String, role: Role, first: bool, short: bool) {
        if !self.cfg.enabled {
            return;
        }
        let (a, j) = (&self.cfg.acceleration, &self.cfg.jerk);
        let (acceleration, jerk) = if first {
            // The upstream first-travel acceleration is converted to an
            // integer before the normal command rounding step.
            (
                a.first_travel.resolve(a.travel).trunc(),
                j.first_travel.resolve(j.travel),
            )
        } else if short && role == Role::OuterWall {
            (a.outer, j.outer)
        } else if short && role == Role::Overhang {
            (a.bridge.resolve(a.outer), j.outer)
        } else {
            (a.travel, j.travel)
        };
        self.adjust(out, Change::Travel, acceleration, jerk);
    }

    fn adjust(&mut self, out: &mut String, change: Change, acceleration: f64, jerk: f64) {
        let cfg = self.cfg;
        let m = &cfg.limits;
        let f = cfg.flavor;
        let travel = change == Change::Travel;
        let separate = travel && matches!(f, Marlin2 | RepRapFirmware | Repetier);
        let limit = match f {
            Repetier => 0.,
            Klipper => m.acceleration[..2]
                .iter()
                .fold(m.extruding.round(), |acc, v| cap(acc, v.round())),
            _ if separate => m.travel.round(),
            _ if travel => 0.,
            _ => m.extruding.round(),
        };
        let a = cap(acceleration.round(), limit);
        let last = if separate {
            &mut self.travel
        } else {
            &mut self.print
        };
        let change_a = cfg.acceleration.default > 0. && a > 0. && *last != a;
        let mut xy = [jerk; 2];
        if f != Repetier {
            for (v, max) in xy.iter_mut().zip(m.jerk) {
                *v = cap(*v, max.round());
            }
        }
        if f == Klipper {
            xy = [xy[0].min(xy[1]); 2];
        }
        // Standalone jerk commands remember the requested value, even if
        // both axes clip it. Klipper's combined path command remembers the
        // actual square corner velocity instead.
        let combined = f == Klipper && change != Change::Layer;
        let requested = if combined { xy[0] } else { jerk };
        let valid = if combined {
            requested > 0.01
        } else {
            requested >= 0.01
        };
        let change_j = cfg.jerk.default > 0. && valid && (self.jerk - requested).abs() > 1e-6;
        if !change_a && !change_j {
            return;
        }
        if change_a {
            *last = a;
        }
        if change_j {
            self.jerk = requested;
        }
        let [x, y] = xy;
        if f == Klipper {
            out.push_str("SET_VELOCITY_LIMIT");
            if change_a {
                write!(out, " ACCEL={a}").unwrap();
                if cfg.acceleration.decel {
                    let factor = cfg.acceleration.decel_factor;
                    // Format the two percentages without floating point tails.
                    write!(
                        out,
                        " ACCEL_TO_DECEL={} MINIMUM_CRUISE_RATIO={}",
                        decimal(a * factor / 100.),
                        decimal((100. - factor) / 100.)
                    )
                    .unwrap();
                }
            }
            if change_j {
                write!(out, " SQUARE_CORNER_VELOCITY={x}").unwrap();
            }
            self.format.finish(out, "adjust velocity limit");
            return;
        }
        if change_a {
            match f {
                Repetier => write!(out, "{} X{a} Y{a}", if separate { "M202" } else { "M201" }),
                Marlin2 | RepRapFirmware => {
                    write!(out, "M204 {}{a}", if separate { 'T' } else { 'P' })
                }
                _ => write!(out, "M204 S{a}"),
            }
            .unwrap();
            self.format.finish(out, "adjust acceleration");
        }
        if change_j {
            if f == Repetier {
                write!(out, "M207 X{x}").unwrap();
            } else {
                write!(out, "M205 X{x} Y{y}").unwrap();
            }
            self.format.finish(out, "adjust jerk");
        }
    }
}

fn decimal(value: f64) -> String {
    format!("{value:.8}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}
