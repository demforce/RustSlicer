//! Optional motion commands for the simulation. Machine limits may have
//! [normal, silent] values. Retain the complete profile, export normal mode.
use crate::{job::Role, scarf::Amount};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flavor {
    Marlin,
    Marlin2,
    Klipper,
    RepRapFirmware,
    Repetier,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Acceleration {
    pub default: f64,
    pub first: f64,
    pub outer: f64,
    pub inner: f64,
    pub top: f64,
    pub bridge: Amount,
    pub sparse: Amount,
    pub solid: Amount,
    pub travel: f64,
    pub first_travel: Amount,
    pub decel: bool,
    pub decel_factor: f64,
}

impl Acceleration {
    pub(crate) fn for_role(&self, role: Role, first: bool) -> f64 {
        if self.default == 0. {
            return 0.;
        }
        let acceleration = if first && self.first > 0. {
            self.first
        } else {
            match role {
                Role::Bridge | Role::InternalBridge | Role::Overhang => {
                    self.bridge.resolve(self.outer)
                }
                Role::OuterWall => self.outer,
                Role::InnerWall => self.inner,
                Role::Top => self.top,
                Role::Sparse => self.sparse.resolve(self.default),
                Role::Solid => self.solid.resolve(self.default),
                _ => 0.,
            }
        };
        if acceleration > 0. {
            acceleration.round()
        } else {
            self.default.round()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Jerk {
    pub default: f64,
    pub first: f64,
    pub outer: f64,
    pub inner: f64,
    pub top: f64,
    pub infill: f64,
    pub travel: f64,
    pub first_travel: Amount,
    pub junction: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Limits {
    pub emit: bool,
    /// Axis order is X, Y, Z, E. Units are mm/s and mm/s².
    pub speed: [f64; 4],
    pub acceleration: [f64; 4],
    /// The normal-mode header uses acceleration[1]. Layer-change
    /// placeholders use the lower Y limit across both modes.
    pub silent_y: Option<f64>,
    pub jerk: [f64; 4],
    pub extruding: f64,
    pub retracting: f64,
    pub travel: f64,
    pub junction: f64,
}

pub const SHAPERS: [&str; 13] = [
    "Default", "MZV", "ZV", "ZVD", "ZVDD", "ZVDDD", "EI", "EI2", "2HUMP_EI", "EI3", "3HUMP_EI",
    "DAA", "Disable",
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shaping {
    pub emit: bool,
    pub kind: &'static str,
    pub frequency: [f64; 2],
    pub damping: [f64; 2],
}

/// Force in newtons, masses in grams. Each zero disables its limit.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct BedLoad {
    pub force_y: f64,
    pub bed_mass: f64,
    pub max_printed_mass: f64,
}

/// Values immediately before depositing this layer, including the raft.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LayerLoad {
    pub accumulated_g: f64,
    pub volume_mm3: f64,
    pub previous_g: f64,
    pub acceleration_y: f64,
}

// Match Orca's threshold for an enabled force/mass parameter.
const EPSILON: f64 = 1e-4;

impl BedLoad {
    pub fn active(self) -> bool {
        self.max_printed_mass > EPSILON || (self.force_y > EPSILON && self.bed_mass > EPSILON)
    }

    pub(crate) fn exceeds(self, mass: f64) -> bool {
        self.max_printed_mass > EPSILON && mass > self.max_printed_mass
    }

    pub(crate) fn layer(
        self,
        limits: Limits,
        usage: crate::material::Usage,
        previous: f64,
    ) -> LayerLoad {
        let mass = usage.mass_g;
        let normal = limits.acceleration[1];
        let configured = normal.min(limits.silent_y.unwrap_or(normal));
        let acceleration_y = if self.force_y > EPSILON && self.bed_mass > EPSILON && mass > EPSILON
        {
            configured.min(self.force_y * 1e6 / (self.bed_mass + mass))
        } else {
            configured
        };
        LayerLoad {
            accumulated_g: mass,
            volume_mm3: usage.volume_cm3 * 1000.,
            previous_g: if previous > EPSILON { previous } else { 0. },
            acceleration_y,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Dynamics {
    pub enabled: bool,
    pub flavor: Flavor,
    pub acceleration: Acceleration,
    pub jerk: Jerk,
    pub limits: Limits,
    pub load: BedLoad,
    pub shaping: Shaping,
}

impl Default for Dynamics {
    fn default() -> Self {
        let percent = |value| Amount {
            value,
            percent: true,
        };
        Self {
            enabled: false,
            flavor: Flavor::Marlin,
            acceleration: Acceleration {
                default: 500.,
                first: 300.,
                outer: 500.,
                inner: 10000.,
                top: 500.,
                bridge: percent(50.),
                sparse: percent(100.),
                solid: percent(100.),
                travel: 10000.,
                first_travel: percent(100.),
                decel: true,
                decel_factor: 50.,
            },
            jerk: Jerk {
                default: 0.,
                first: 9.,
                outer: 9.,
                inner: 9.,
                top: 9.,
                infill: 9.,
                travel: 12.,
                first_travel: percent(100.),
                junction: 0.,
            },
            load: BedLoad::default(),
            limits: Limits {
                emit: true,
                speed: [500., 500., 12., 120.],
                acceleration: [1000., 1000., 500., 5000.],
                silent_y: None,
                jerk: [10., 10., 0.2, 2.5],
                extruding: 1500.,
                retracting: 1500.,
                travel: 0.,
                junction: 0.01,
            },
            shaping: Shaping {
                emit: false,
                kind: "Default",
                frequency: [0.; 2],
                damping: [0.1; 2],
            },
        }
    }
}

enum Field<'a> {
    Number(&'a mut f64),
    Machine(&'a mut f64),
    Load(&'a mut f64),
    Amount(&'a mut Amount),
    Factor(&'a mut f64),
    Flag(&'a mut bool),
    Firmware(&'a mut Flavor),
    Shaper(&'a mut &'static str),
}

impl Dynamics {
    fn field(&mut self, key: &str) -> Option<Field<'_>> {
        let (a, j, m, s) = (
            &mut self.acceleration,
            &mut self.jerk,
            &mut self.limits,
            &mut self.shaping,
        );
        use Field::*;
        Some(match key {
            "machine_max_force_Y" => Load(&mut self.load.force_y),
            "machine_bed_mass_Y" => Load(&mut self.load.bed_mass),
            "machine_max_printed_mass" => Load(&mut self.load.max_printed_mass),
            "gcode_flavor" => Firmware(&mut self.flavor),
            "default_acceleration" => Number(&mut a.default),
            "initial_layer_acceleration" => Number(&mut a.first),
            "outer_wall_acceleration" => Number(&mut a.outer),
            "inner_wall_acceleration" => Number(&mut a.inner),
            "top_surface_acceleration" => Number(&mut a.top),
            "bridge_acceleration" => Amount(&mut a.bridge),
            "sparse_infill_acceleration" => Amount(&mut a.sparse),
            "internal_solid_infill_acceleration" => Amount(&mut a.solid),
            "travel_acceleration" => Number(&mut a.travel),
            "initial_layer_travel_acceleration" => Amount(&mut a.first_travel),
            "accel_to_decel_enable" => Flag(&mut a.decel),
            "accel_to_decel_factor" => Factor(&mut a.decel_factor),
            "default_jerk" => Number(&mut j.default),
            "initial_layer_jerk" => Number(&mut j.first),
            "outer_wall_jerk" => Number(&mut j.outer),
            "inner_wall_jerk" => Number(&mut j.inner),
            "top_surface_jerk" => Number(&mut j.top),
            "infill_jerk" => Number(&mut j.infill),
            "travel_jerk" => Number(&mut j.travel),
            "initial_layer_travel_jerk" => Amount(&mut j.first_travel),
            "default_junction_deviation" => Number(&mut j.junction),
            "emit_machine_limits_to_gcode" => Flag(&mut m.emit),
            "machine_max_acceleration_extruding" => Machine(&mut m.extruding),
            "machine_max_acceleration_retracting" => Machine(&mut m.retracting),
            "machine_max_acceleration_travel" => Machine(&mut m.travel),
            "machine_max_junction_deviation" => Machine(&mut m.junction),
            "input_shaping_emit" => Flag(&mut s.emit),
            "input_shaping_type" => Shaper(&mut s.kind),
            "input_shaping_freq_x" => Number(&mut s.frequency[0]),
            "input_shaping_freq_y" => Number(&mut s.frequency[1]),
            "input_shaping_damp_x" => Number(&mut s.damping[0]),
            "input_shaping_damp_y" => Number(&mut s.damping[1]),
            _ => {
                let (name, axis) = key.strip_prefix("machine_max_")?.rsplit_once('_')?;
                let index = ["x", "y", "z", "e"].iter().position(|&v| v == axis)?;
                let values = match name {
                    "speed" => &mut m.speed,
                    "acceleration" => &mut m.acceleration,
                    "jerk" => &mut m.jerk,
                    _ => return None,
                };
                Machine(&mut values[index])
            }
        })
    }

    pub(crate) fn supports(key: &str) -> bool {
        Self::default().field(key).is_some()
    }

    pub(crate) fn apply(&mut self, key: &str, value: &Value) -> Result<bool, String> {
        let Some(field) = self.field(key) else {
            return Ok(false);
        };
        let invalid = || format!("Valore non valido per {key}: {value}");
        let mut silent_y = None;
        let value = match value.as_array().map(Vec::as_slice) {
            Some([v]) => v,
            Some([v, silent]) if matches!(field, Field::Machine(_)) => {
                let other = silent
                    .as_f64()
                    .or_else(|| silent.as_str()?.parse().ok())
                    .ok_or_else(invalid)?;
                if !(0.0..=f64::MAX).contains(&other) {
                    return Err(invalid());
                }
                if key == "machine_max_acceleration_y" {
                    silent_y = Some(other);
                }
                v
            }
            Some(_) => return Err(format!("{key}: serve un solo estrusore.")),
            None => value,
        };
        let scalar = value.to_string();
        let text = value.as_str().unwrap_or(&scalar);
        if matches!(text, "nil" | "null")
            && matches!(field, Field::Number(_) | Field::Amount(_))
            && !key.starts_with("machine_")
            && !key.starts_with("input_shaping_")
        {
            return Ok(true);
        }
        let number = |raw: &str| raw.parse::<f64>().map_err(|_| invalid());
        let amount = || number(text.strip_suffix('%').unwrap_or(text));
        match field {
            Field::Load(v) => {
                *v = number(text)?;
                // A mass check alone should not enable firmware commands.
                return Ok(true);
            }
            Field::Machine(v) | Field::Number(v) => *v = number(text)?,
            Field::Factor(v) => *v = amount()?,
            Field::Amount(v) => {
                *v = Amount {
                    value: amount()?,
                    percent: text.ends_with('%'),
                }
            }
            Field::Flag(v) => {
                *v = match text {
                    "0" | "false" => false,
                    "1" | "true" => true,
                    _ => return Err(invalid()),
                }
            }
            Field::Firmware(v) => {
                *v = match text {
                    "marlin" => Flavor::Marlin,
                    "marlin2" => Flavor::Marlin2,
                    "klipper" => Flavor::Klipper,
                    "reprapfirmware" => Flavor::RepRapFirmware,
                    "repetier" => Flavor::Repetier,
                    _ => return Err(invalid()),
                }
            }
            Field::Shaper(v) => {
                *v = SHAPERS
                    .into_iter()
                    .find(|&x| x == text)
                    .ok_or_else(invalid)?
            }
        }
        if key == "machine_max_acceleration_y" {
            self.limits.silent_y = silent_y;
        }
        self.enabled = true;
        Ok(true)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let (a, j, m, s) = (self.acceleration, self.jerk, self.limits, self.shaping);
        let values = [
            a.default,
            a.first,
            a.outer,
            a.inner,
            a.top,
            a.travel,
            a.bridge.value,
            a.bridge.resolve(a.outer),
            a.solid.value,
            a.solid.resolve(a.default),
            a.sparse.value,
            a.sparse.resolve(a.default),
            a.first_travel.value,
            a.first_travel.resolve(a.travel),
            j.default,
            j.first,
            j.outer,
            j.inner,
            j.top,
            j.infill,
            j.travel,
            j.first_travel.value,
            j.first_travel.resolve(j.travel),
            m.extruding,
            m.travel,
            m.retracting,
        ];
        if values
            .into_iter()
            .chain(m.acceleration)
            .chain(m.silent_y)
            .chain(m.jerk)
            .chain(m.speed)
            .any(|v| !(0.0..=f64::from(i32::MAX)).contains(&v))
            || [
                self.load.force_y,
                self.load.bed_mass,
                self.load.max_printed_mass,
            ]
            .iter()
            .any(|v| !v.is_finite() || *v < 0.)
            || !(1.0..=100.).contains(&a.decel_factor)
            || [j.junction, m.junction]
                .iter()
                .any(|v| !(0.0..=0.3).contains(v))
            || s.frequency.iter().any(|v| !(0.0..=1000.).contains(v))
            || s.damping.iter().any(|v| !(0.0..=1.).contains(v))
            || !SHAPERS.contains(&s.kind)
        {
            return Err("Accelerazione, jerk o limiti di movimento non validi.".into());
        }
        Ok(())
    }
}
