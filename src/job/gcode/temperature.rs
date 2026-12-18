//! Order the simulated heater commands around fan startup and shutdown.
//! No custom start/end G-code is interpreted.
use super::{Motion, cooling::Fans};
use crate::dynamics::Flavor;
use std::fmt::Write;

pub(super) struct Heaters<'a> {
    motion: &'a Motion,
    bed: u16,
}

impl<'a> Heaters<'a> {
    pub fn start(motion: &'a Motion, fans: &Fans, out: &mut String) -> Self {
        let config = motion.temperature;
        let mut heaters = Self { motion, bed: 0 };
        if config.enabled && motion.dynamics.flavor != Flavor::Klipper {
            heaters.bed = config.bed().first;
            if heaters.bed > 0 {
                write!(out, "M190 S{}", heaters.bed).unwrap();
                motion
                    .gcode
                    .finish(out, "set bed temperature and wait for it to be reached");
            }
            heaters.nozzle(out, config.nozzle.first);
        }
        if config.chamber_active() {
            fans.chamber(out, true);
            write!(out, "M191 S{}", config.chamber).unwrap();
            motion
                .gcode
                .finish(out, "set chamber_temperature and wait for it to be reached");
            fans.chamber(out, false);
        }
        heaters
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
    pub fn second_layer(&self, out: &mut String) {
        let config = self.motion.temperature;
        if !config.enabled {
            return;
        }
        if config.nozzle.other != config.nozzle.first {
            self.nozzle(out, config.nozzle.other);
        }
        let target = config.bed().other;
        if target != self.bed {
            write!(out, "M140 S{target}").unwrap();
            self.motion.gcode.finish(out, "set bed temperature");
        }
    }

    pub fn finish(self, out: &mut String) {
        let config = self.motion.temperature;
        if config.enabled {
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
