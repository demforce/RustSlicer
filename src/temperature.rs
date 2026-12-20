//! Single-filament setpoints in °C. All six bed schedules survive changes
//! to the active build plate. A profile without thermal settings stays off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Targets {
    pub first: u16,
    pub other: u16,
}

impl Targets {
    const fn same(value: u16) -> Self {
        Self {
            first: value,
            other: value,
        }
    }

    fn within(self, max: Self) -> bool {
        self.first <= max.first && self.other <= max.other
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plate {
    Cool,
    Engineering,
    HighTemp,
    TexturedPei,
    TexturedCool,
    Supertack,
}

impl Plate {
    pub const ALL: [Self; 6] = [
        Self::Cool,
        Self::Engineering,
        Self::HighTemp,
        Self::TexturedPei,
        Self::TexturedCool,
        Self::Supertack,
    ];

    /// Legacy printer presets use one-based plate numbers.
    pub(crate) fn from_default(name: &str) -> Option<Self> {
        let number = name.parse::<usize>().ok();
        Self::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(name) || number == Some(*p as usize + 1))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Cool => "Cool Plate",
            Self::Engineering => "Engineering Plate",
            Self::HighTemp => "High Temp Plate",
            Self::TexturedPei => "Textured PEI Plate",
            Self::TexturedCool => "Textured Cool Plate",
            Self::Supertack => "Supertack Plate",
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Cool => "cool_plate_temp",
            Self::Engineering => "eng_plate_temp",
            Self::HighTemp => "hot_plate_temp",
            Self::TexturedPei => "textured_plate_temp",
            Self::TexturedCool => "textured_cool_plate_temp",
            Self::Supertack => "supertack_plate_temp",
        }
    }

    pub fn limits(self) -> Targets {
        match self {
            Self::Supertack => Targets::same(120),
            Self::Cool | Self::TexturedCool => Targets {
                first: 120,
                other: 300,
            },
            _ => Targets::same(300),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Temperature {
    pub enabled: bool,
    pub plate: Plate,
    pub beds: [Targets; Plate::ALL.len()],
    pub nozzle: Targets,
    pub supports_chamber: bool,
    pub heat_chamber: bool,
    pub chamber: u16,
    /// Profile inputs for G-code placeholders only.
    pub chamber_minimum: u16,
    pub softening: i32,
}

impl Default for Temperature {
    fn default() -> Self {
        Self {
            enabled: false,
            plate: Plate::Cool,
            beds: Plate::ALL.map(|plate| {
                Targets::same(match plate {
                    Plate::Cool | Plate::Supertack => 35,
                    Plate::TexturedCool => 40,
                    _ => 45,
                })
            }),
            nozzle: Targets::same(200),
            supports_chamber: true,
            heat_chamber: false,
            chamber: 0,
            chamber_minimum: 0,
            softening: 100,
        }
    }
}

impl Temperature {
    pub const MAX: u16 = 1500;

    pub fn bed(&self) -> Targets {
        self.beds[self.plate as usize]
    }

    pub(crate) fn chamber_active(&self) -> bool {
        self.enabled && self.supports_chamber && self.heat_chamber && self.chamber > 0
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.chamber > Self::MAX
            || self.chamber_minimum > Self::MAX
            || !self.nozzle.within(Targets::same(Self::MAX))
        {
            return Err("Temperatura di camera o ugello fuori intervallo.".into());
        }
        for plate in Plate::ALL {
            if !self.beds[plate as usize].within(plate.limits()) {
                return Err(format!(
                    "Temperatura fuori intervallo per {}.",
                    plate.name()
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn supports(key: &str) -> bool {
        matches!(
            key,
            "curr_bed_type"
                | "support_chamber_temp_control"
                | "activate_chamber_temp_control"
                | "chamber_temperature"
                | "chamber_minimal_temperature"
                | "temperature_vitrification"
                | "nozzle_temperature"
                | "nozzle_temperature_initial_layer"
        ) || Self::bed_key(key).is_some()
    }

    fn bed_key(key: &str) -> Option<Plate> {
        let base = key.strip_suffix("_initial_layer").unwrap_or(key);
        Plate::ALL.into_iter().find(|plate| plate.key() == base)
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let invalid = || format!("Valore non valido per {key}: {value}");
        let degrees = || value.parse::<u16>().map_err(|_| invalid());
        let flag = || match value {
            "1" | "true" => Ok(true),
            "0" | "false" => Ok(false),
            _ => Err(invalid()),
        };
        match key {
            "curr_bed_type" => {
                self.plate = Plate::ALL
                    .into_iter()
                    .find(|plate| plate.name().eq_ignore_ascii_case(value))
                    .ok_or_else(invalid)?
            }
            "nozzle_temperature" => self.nozzle.other = degrees()?,
            "nozzle_temperature_initial_layer" => self.nozzle.first = degrees()?,
            "support_chamber_temp_control" => self.supports_chamber = flag()?,
            "activate_chamber_temp_control" => self.heat_chamber = flag()?,
            "chamber_temperature" => self.chamber = degrees()?,
            "chamber_minimal_temperature" => {
                self.chamber_minimum = degrees()?;
                return Ok(());
            }
            "temperature_vitrification" => {
                self.softening = value.parse().map_err(|_| invalid())?;
                return Ok(());
            }
            _ => {
                let bed = &mut self.beds[Self::bed_key(key).ok_or_else(invalid)? as usize];
                if key.ends_with("_initial_layer") {
                    bed.first = degrees()?;
                } else {
                    bed.other = degrees()?;
                }
            }
        }
        self.enabled = true;
        Ok(())
    }
}
