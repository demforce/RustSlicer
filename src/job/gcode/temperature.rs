//! Order the simulated heater commands around fan startup and shutdown.
//! Only commands in the expanded machine start hook suppress automatic targets.
use super::{Motion, cooling::Fans};
use crate::dynamics::Flavor;
use std::fmt::Write;

fn targets(motion: &Motion, custom: &str) -> (bool, bool, bool) {
    let has = |names: &[&str]| {
        custom
            .lines()
            .filter_map(|line| line.split(';').next()?.split_whitespace().next())
            .any(|name| names.contains(&name))
    };
    (
        has(&["M140", "M190"]),
        has(&["M141", "M191"]),
        has(&["M104", "M109"])
            || (motion.dynamics.flavor == Flavor::RepRapFirmware && has(&["G10"])),
    )
}

pub(super) struct Heaters<'a> {
    motion: &'a Motion,
    bed: u16,
    wait: bool,
}

impl<'a> Heaters<'a> {
    pub fn start(motion: &'a Motion, fans: &Fans, out: &mut String, custom: &str) -> Self {
        let config = motion.temperature;
        let (bed, chamber, nozzle) = targets(motion, custom);
        let mut heaters = Self {
            motion,
            bed: 0,
            wait: motion.details.bambu() && !nozzle && config.enabled && config.nozzle.first > 0,
        };
        if config.enabled && motion.dynamics.flavor != Flavor::Klipper {
            heaters.bed = motion.details.bed_targets(config.bed(), &[]).first;
            if heaters.bed > 0 && !bed {
                write!(out, "M190 S{}", heaters.bed).unwrap();
                motion
                    .gcode
                    .finish(out, "set bed temperature and wait for it to be reached");
            }
            if !nozzle {
                heaters.nozzle(out, config.nozzle.first);
            }
        }
        if config.chamber_active() && !chamber {
            fans.chamber(out, true);
            write!(out, "M191 S{}", config.chamber).unwrap();
            motion
                .gcode
                .finish(out, "set chamber_temperature and wait for it to be reached");
            fans.chamber(out, false);
        }
        heaters
    }

    pub fn wait_bambu(&self, out: &mut String) {
        if self.wait {
            write!(out, "M109 S{}", self.motion.temperature.nozzle.first).unwrap();
            self.motion
                .gcode
                .finish(out, "set nozzle temperature and wait for it to be reached")
        }
    }

    fn nozzle(&self, out: &mut String, target: u16) {
        if target > 0 {
            let cmd = if self.motion.dynamics.flavor == Flavor::RepRapFirmware {
                "G10"
            } else {
                "M104"
            };
            write!(out, "{cmd} S{target}").unwrap();
            self.motion.gcode.finish(out, "set nozzle temperature");
        }
    }

    // Only the first printed layer gets first-layer targets, including on rafts.
    pub fn next_object(&self, out: &mut String, custom: &str) {
        let config = self.motion.temperature;
        if !config.enabled || self.motion.dynamics.flavor == Flavor::Klipper {
            return;
        }
        let (bed, _, nozzle) = targets(self.motion, custom);
        if !bed && self.bed > 0 {
            write!(out, "M140 S{}", self.bed).unwrap();
            self.motion.gcode.finish(out, "first layer bed temperature");
        }
        if !nozzle {
            self.nozzle(out, config.nozzle.first);
        }
    }

    pub fn second_layer(&self, out: &mut String) {
        let config = self.motion.temperature;
        if !config.enabled {
            return;
        }
        if config.nozzle.other != config.nozzle.first {
            self.nozzle(out, config.nozzle.other);
        }
        let target = self.motion.details.bed_targets(config.bed(), &[]).other;
        if target != self.bed {
            write!(out, "M140 S{target}").unwrap();
            self.motion.gcode.finish(out, "set bed temperature");
        }
    }

    pub fn finish(self, out: &mut String, custom: bool) {
        let config = self.motion.temperature;
        if config.enabled && !custom {
            // Thermal part of Orca's default end sequence, including on Klipper.
            out.push_str("M104 S0");
            self.motion.gcode.finish(out, "turn off temperature");
        }
        if config.chamber_active() {
            out.push_str("M141 S0");
            self.motion.gcode.finish(out, "set chamber_temperature");
        }
    }
}
