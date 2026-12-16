use crate::{infill::Pattern, job::Settings, slice::Volume};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Process {
    pub supports: crate::supports::Supports,
    pub walls: u8,
    pub closing_radius: f64,
    pub first_width: Option<f64>,
    pub foot_compensation: f64,
    pub top: u8,
    pub bottom: u8,
    pub density: f64,
    pub pattern: Pattern,
    pub adaptive: bool,
    pub bead_min: f64,
    pub bead_max: f64,
    pub feature: f64,
    pub hysteresis: f64,
    pub speed: f64,
    pub travel: f64,
    pub first: f64,
    pub bridge: f64,
    pub acceleration: f64,
}
impl Default for Process {
    fn default() -> Self {
        Self {
            supports: Default::default(),
            walls: 2,
            closing_radius: 0.049,
            first_width: None,
            foot_compensation: 0.,
            top: 3,
            bottom: 3,
            density: 0.2,
            pattern: Pattern::Rectilinear,
            adaptive: true,
            bead_min: 0.65,
            bead_max: 1.36,
            feature: 0.5,
            hysteresis: 0.05,
            speed: 45.,
            travel: 120.,
            first: 20.,
            bridge: 22.,
            acceleration: 500.,
        }
    }
}
impl Process {
    pub fn detail() -> Self {
        Self {
            walls: 3,
            top: 5,
            bottom: 4,
            speed: 30.,
            density: 0.25,
            ..Self::default()
        }
    }
    pub fn classic() -> Self {
        Self {
            walls: 1,
            top: 0,
            bottom: 0,
            density: 1.,
            adaptive: false,
            ..Self::default()
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Filament {
    pub nozzle_temp: u16,
    pub bed_temp: u16,
    pub fan: u8,
    pub max_flow: f64,
    pub density_g_cm3: f64,
    pub multiplier: f64,
}
impl Filament {
    pub const PLA: Self = Self {
        nozzle_temp: 205,
        bed_temp: 60,
        fan: 100,
        max_flow: 10.,
        density_g_cm3: 1.24,
        multiplier: 1.,
    };
    pub const PETG: Self = Self {
        nozzle_temp: 235,
        bed_temp: 75,
        fan: 40,
        max_flow: 8.,
        density_g_cm3: 1.27,
        multiplier: 1.,
    };
}
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Machine {
    Marlin,
    BambuA1,
}
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Printer {
    pub machine: Machine,
    pub volume: Volume,
    pub nozzle: f64,
    pub diameter: f64,
    pub retract: f64,
    pub retract_speed: f64,
}
impl Printer {
    pub const A1: Self = Self {
        machine: Machine::BambuA1,
        volume: Volume {
            x: 256.,
            y: 256.,
            z: 256.,
        },
        ..Self::MARLIN
    };
    pub const MARLIN: Self = Self {
        machine: Machine::Marlin,
        volume: Volume {
            x: 220.,
            y: 220.,
            z: 250.,
        },
        nozzle: 0.4,
        diameter: 1.75,
        retract: 0.8,
        retract_speed: 30.,
    };
}
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Profile {
    pub printer: Printer,
    pub filament: Filament,
    pub process: Process,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            printer: Printer::MARLIN,
            filament: Filament::PLA,
            process: Process::default(),
        }
    }
}
impl Profile {
    /// Geometric settings for offline comparison. No Bambu machine commands.
    pub fn a1_simulation() -> Self {
        Self {
            printer: Printer::A1,
            filament: a1_filament("PLA", 0.4).unwrap(),
            process: Process {
                first_width: Some(0.5),
                foot_compensation: 0.075,
                top: 5,
                density: 0.15,
                pattern: Pattern::Grid,
                adaptive: false,
                ..Process::default()
            },
        }
    }
    pub fn settings(&self) -> Settings {
        Settings {
            volume: self.printer.volume,
            position: [0., 0.],
            height: self.printer.nozzle * 0.5,
            width: if self.printer.machine == Machine::BambuA1 {
                (self.printer.nozzle * 100. + 2.) / 100.
            } else {
                0.4
            },
        }
    }
    pub fn validate(&self, s: Settings) -> Result<(), String> {
        let p = self.process;
        let f = self.filament;
        let m = self.printer;
        if m.machine == Machine::BambuA1
            && (!matches!(m.nozzle, 0.2 | 0.4 | 0.6 | 0.8)
                || !(0.2 * m.nozzle - 1e-8..=0.7 * m.nozzle + 1e-8).contains(&s.height)
                || !(0.75 * m.nozzle..=1.6 * m.nozzle).contains(&s.width))
        {
            return Err("A1: controllare ugello, altezza e larghezza linea".into());
        }
        if !p.supports.valid()
            || !(0.5..=1.).contains(&p.bead_min)
            || !(1.0..=1.6).contains(&p.bead_max)
            || !(0.25..=1.).contains(&p.feature)
            || !(0.0..=0.25).contains(&p.hysteresis)
            || !(1..=12).contains(&p.walls)
            || !(0.0..=0.25).contains(&p.closing_radius)
            || !(0.0..=0.5).contains(&p.foot_compensation)
            || p.first_width
                .is_some_and(|w| !(0.15..=1.2).contains(&w) || w < s.height)
            || p.top > 20
            || p.bottom > 20
            || !(0.0..=1.).contains(&p.density)
            || !(0.15..=1.2).contains(&s.width)
            || !(0.02..=s.width).contains(&s.height)
            || ![p.speed, p.first, p.bridge, p.travel]
                .iter()
                .all(|v| (1.0..=300.).contains(v))
            || !(50.0..=5000.).contains(&p.acceleration)
        {
            return Err(
                "Processo non valido: controlla strati, pareti, densità e velocità.".into(),
            );
        }
        if !(170..=260).contains(&f.nozzle_temp)
            || f.bed_temp > 110
            || f.fan > 100
            || !(0.5..=2.).contains(&f.multiplier)
            || !(0.5..=2.).contains(&f.density_g_cm3)
            || !(0.5..=40.).contains(&f.max_flow)
        {
            return Err("Parametri filamento fuori intervallo.".into());
        }
        if !(0.2..=1.).contains(&m.nozzle)
            || !(1.5..=3.).contains(&m.diameter)
            || !(0.0..=8.).contains(&m.retract)
            || !(1.0..=60.).contains(&m.retract_speed)
            || s.volume != m.volume
        {
            return Err("Profilo stampante e volume di slicing incompatibili.".into());
        }
        Ok(())
    }
}

/// Measured preset values from the resolved Orca v2.5.4 BBL definitions.
/// Speeds remain local estimates for the simulation.
pub fn a1_filament(name: &str, nozzle: f64) -> Result<Filament, String> {
    let fine = nozzle == 0.2;
    let (nozzle_temp, bed_temp, fan, max_flow, density_g_cm3, multiplier) = match name {
        "PLA" => (220, 65, 80, if fine { 1.6 } else { 12. }, 1.24, 0.98),
        "PETG" => (255, 80, 90, if fine { 1. } else { 8. }, 1.27, 0.95),
        "TPU" if !fine => (240, 45, 100, 3.2, 1.24, 1.),
        _ => return Err("Nessuna combinazione A1 documentata".into()),
    };
    Ok(Filament {
        nozzle_temp,
        bed_temp,
        fan,
        max_flow,
        density_g_cm3,
        multiplier,
    })
}
impl Profile {
    pub fn a1(nozzle: f64, material: &str) -> Result<Self, String> {
        let mut p = Self::a1_simulation();
        let (width, top, bottom) = match nozzle {
            0.2 => (0.25, 7, 5),
            0.4 => (0.5, 5, 3),
            0.6 => (0.62, 3, 3),
            0.8 => (0.82, 3, 3),
            _ => return Err("Ugello A1 non documentato".into()),
        };
        p.printer.nozzle = nozzle;
        p.filament = a1_filament(material, nozzle)?;
        p.process.first_width = Some(width);
        p.process.top = top;
        p.process.bottom = bottom;
        Ok(p)
    }
}
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Preset {
    pub version: u8,
    pub profile: Profile,
    pub settings: Settings,
    pub material: String,
    pub plate: String,
}
impl Preset {
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        self.check()?;
        serde_json::to_vec_pretty(self).map_err(|e| e.to_string())
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let p: Self = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        p.check()?;
        Ok(p)
    }
    fn check(&self) -> Result<(), String> {
        if self.version != 1
            || !matches!(self.plate.as_str(), "PEI testurizzato" | "PEI liscio")
            || !matches!(self.material.as_str(), "PLA" | "PETG" | "TPU")
        {
            return Err("Versione o preset sconosciuto".into());
        }
        if self.profile.printer.machine == Machine::BambuA1 {
            Profile::a1(self.profile.printer.nozzle, &self.material)?;
            if self.profile.printer.volume != Printer::A1.volume {
                return Err("Volume A1 alterato".into());
            }
        } else if self.material == "TPU"
            || self.profile.printer
                != (Printer {
                    retract: self.profile.printer.retract,
                    retract_speed: self.profile.printer.retract_speed,
                    ..Printer::MARLIN
                })
        {
            return Err("Personalizzazione Marlin incompatibile".into());
        }
        self.profile.validate(self.settings)
    }
}
