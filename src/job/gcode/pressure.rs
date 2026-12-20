//! Pressure advance commands never alter extrusion coordinates. Adaptive PA
//! uses the requested print acceleration before firmware machine caps.
use super::{Motion, Move, Role, bead_pitch, length};
use crate::dynamics::Flavor;
use std::fmt::Write;

fn significant(value: f64, digits: u32) -> f64 {
    if value == 0. {
        return 0.;
    }
    let scale = 10_f64.powi(digits as i32 - 1 - value.log10().floor() as i32);
    if scale.is_finite() {
        (value * scale).round_ties_even() / scale
    } else {
        value
    }
}

pub(super) struct Advance<'a> {
    motion: &'a Motion,
    last: Option<f64>,
    filament_area: f64,
}

impl<'a> Advance<'a> {
    pub fn start(motion: &'a Motion, out: &mut String) -> Self {
        let state = Self {
            motion,
            last: None,
            filament_area: motion.filament_area(),
        };
        if motion.pressure.enabled {
            state.write(out, motion.pressure.value);
        }
        state
    }

    fn write(&self, out: &mut String, value: f64) {
        // Four significant digits, as in the firmware writer.
        let v = significant(value, 4);
        match self.motion.dynamics.flavor {
            Flavor::Klipper => write!(out, "SET_PRESSURE_ADVANCE ADVANCE={v}"),
            Flavor::RepRapFirmware => write!(out, "M572 D0 S{v}"),
            Flavor::Repetier => write!(out, "M233 X{v} Y{v}"),
            _ => write!(out, "M900 K{v}"),
        }
        .unwrap();
        self.motion
            .gcode
            .finish(out, "Override pressure advance value");
    }

    pub fn update(
        &mut self,
        out: &mut String,
        path: &[Move],
        index: usize,
        plan: &super::cooling::Plan,
        local: &crate::profile::Deposition,
        rate: (f64, f64, f64),
    ) {
        let first = plan.index == 0;
        let cfg = &self.motion.pressure;
        let role = path[0].role;
        let (height, flow, mut speed) = rate;
        let mut area = flow * self.filament_area;
        // Variable-width paths normally use one length-weighted flow value
        // per continuous feature. With in-feature adjustments enabled we
        // evaluate each change at its own rate instead.
        if !cfg.within
            && matches!(
                role,
                Role::InnerWall | Role::OuterWall | Role::Gap | Role::Solid
            )
            && path[0].scarf.is_none()
            && path[0].spiral.is_none()
        {
            let mut distance = 0.;
            let mut volume = 0.;
            for (i, m) in path.iter().enumerate() {
                if (i > 0 && m.starts_path)
                    || m.role != role
                    || m.extra_height != path[0].extra_height
                    || m.scarf.is_some()
                    || m.spiral.is_some()
                {
                    break;
                }
                let (f, v) = self.motion.rate(
                    local,
                    m,
                    plan.index,
                    height,
                    bead_pitch(m.width, height) * height,
                    None,
                );
                let d = length(m.from, m.to);
                distance += d;
                volume += d * f;
                speed = speed.max(plan.peak(self.motion, index + i, role, v));
            }
            if distance > 0. {
                area = self.filament_area * volume / distance;
            }
        }
        // Match the six significant digits of Orca's MM3MM tag passed
        // from the path writer to the adaptive PA processor.
        area = significant(area, 6);
        let acceleration = self.motion.dynamics.acceleration.for_role(role, first);
        let value = if matches!(role, Role::Bridge | Role::Overhang) && cfg.bridges > 0. {
            cfg.bridges
        } else {
            cfg.model
                .predict(area * speed, acceleration)
                .unwrap_or(cfg.value)
        };
        if self.last.is_none_or(|v| (v - value).abs() > 1e-6) {
            if self.motion.gcode.comments {
                writeln!(
                    out,
                    "; APA flow {:.6} mm3/s acceleration {acceleration} mm/s2",
                    area * speed
                )
                .unwrap();
            }
            self.write(out, value);
            self.last = Some(value);
        }
    }
}
