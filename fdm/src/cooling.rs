//! Single-filament cooling parameters. Legacy jobs without any cooling
//! options retain their original speeds and emit no fan commands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cooling {
    pub enabled: bool,
    pub slow: bool,
    pub seconds: f64,
    pub min_speed: f64,
    pub keep_outer: bool,
    pub ramp_layers: usize,
    pub min: f64,
    pub max: f64,
    pub fan_seconds: f64,
    pub always_on: bool,
    pub off_layers: usize,
    pub first: i16,
    pub full_layer: usize,
    pub min_pwm: u8,
    /// Signed for profile compatibility. Both signs advance the fan.
    pub advance: f64,
    pub overhangs_only: bool,
    pub kickstart: f64,
    pub bridges: bool,
    pub overhang: u8,
    pub threshold: u8,
    pub internal: i16,
    pub interface: i16,
    pub ironing: i16,
    pub auxiliary: bool,
    pub auxiliary_speed: u8,
    /// Used by layer-change templates. The default cooling schedule
    /// keeps using off_layers and the constant auxiliary_speed.
    pub auxiliary_first_layers: usize,
    pub auxiliary_first_speed: f64,
    pub auxiliary_full_layer: usize,
    pub filtration: bool,
    pub filter: bool,
    pub during: bool,
    pub after: bool,
    pub during_speed: u8,
    pub after_speed: u8,
}

impl Default for Cooling {
    fn default() -> Self {
        Self {
            enabled: false,
            slow: true,
            seconds: 5.,
            min_speed: 10.,
            keep_outer: false,
            ramp_layers: 0,
            min: 20.,
            max: 100.,
            fan_seconds: 60.,
            always_on: false,
            off_layers: 1,
            first: -1,
            full_layer: 0,
            min_pwm: 0,
            advance: 0.,
            overhangs_only: true,
            kickstart: 0.,
            bridges: true,
            overhang: 100,
            threshold: 95,
            internal: -1,
            interface: -1,
            ironing: -1,
            auxiliary: false,
            auxiliary_speed: 0,
            auxiliary_first_layers: 1,
            auxiliary_first_speed: 0.,
            auxiliary_full_layer: 0,
            filtration: true,
            filter: false,
            during: true,
            after: true,
            during_speed: 60,
            after_speed: 80,
        }
    }
}

impl Cooling {
    pub const THRESHOLDS: [u8; 6] = [0, 10, 25, 50, 75, 95];

    pub(crate) const KEYS: &[&str] = &[
        "slow_down_for_layer_cooling",
        "slow_down_layer_time",
        "slow_down_min_speed",
        "dont_slow_down_outer_wall",
        "slow_down_layers",
        "fan_min_speed",
        "fan_max_speed",
        "fan_cooling_layer_time",
        "reduce_fan_stop_start_freq",
        "close_fan_the_first_x_layers",
        "initial_layer_fan_speed",
        "full_fan_speed_layer",
        "part_cooling_fan_min_pwm",
        "fan_speedup_time",
        "fan_speedup_overhangs",
        "fan_kickstart",
        "enable_overhang_bridge_fan",
        "overhang_fan_speed",
        "overhang_fan_threshold",
        "internal_bridge_fan_speed",
        "support_material_interface_fan_speed",
        "ironing_fan_speed",
        "auxiliary_fan",
        "additional_cooling_fan_speed",
        "first_x_layer_fan_speed",
        "close_additional_fan_first_x_layers",
        "additional_fan_full_speed_layer",
        "support_air_filtration",
        "activate_air_filtration",
        "activate_air_filtration_during_print",
        "activate_air_filtration_on_completion",
        "during_print_exhaust_fan_speed",
        "complete_print_exhaust_fan_speed",
    ];

    pub(crate) fn validate(&self) -> Result<(), String> {
        for (key, value) in [
            ("fan_min_speed", self.min),
            ("fan_max_speed", self.max),
            (
                "during_print_exhaust_fan_speed",
                f64::from(self.during_speed),
            ),
            (
                "complete_print_exhaust_fan_speed",
                f64::from(self.after_speed),
            ),
            ("part_cooling_fan_min_pwm", f64::from(self.min_pwm)),
            ("overhang_fan_speed", f64::from(self.overhang)),
            (
                "additional_cooling_fan_speed",
                f64::from(self.auxiliary_speed),
            ),
            ("first_x_layer_fan_speed", self.auxiliary_first_speed),
        ] {
            if !(0.0..=100.).contains(&value) {
                return Err(format!(
                    "{key}: {value} fuori intervallo. Specifica una percentuale da 0 a 100."
                ));
            }
        }
        if [self.first, self.internal, self.interface, self.ironing]
            .iter()
            .any(|v| !(-1..=100).contains(v))
            || [self.seconds, self.fan_seconds]
                .iter()
                .any(|v| !(0.0..=1000.).contains(v))
            || !(0.0..=5000.).contains(&self.min_speed)
            || !self.advance.is_finite()
            || !self.kickstart.is_finite()
            || self.kickstart < 0.
            || self.auxiliary_first_layers > 1000
            || self.auxiliary_full_layer > 1000
            || self.off_layers > 1000
            || self.full_layer > 1000
            || !Self::THRESHOLDS.contains(&self.threshold)
        {
            return Err("Parametri di raffreddamento non validi.".into());
        }
        Ok(())
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let invalid = || format!("Valore non valido per {key}: {value}");
        let flag = || match value {
            "true" | "1" => Ok(true),
            "false" | "0" => Ok(false),
            _ => Err(invalid()),
        };
        match key {
            "slow_down_for_layer_cooling" => self.slow = flag()?,
            "slow_down_layer_time" => self.seconds = value.parse().map_err(|_| invalid())?,
            "slow_down_min_speed" => self.min_speed = value.parse().map_err(|_| invalid())?,
            "dont_slow_down_outer_wall" => self.keep_outer = flag()?,
            "slow_down_layers" => self.ramp_layers = value.parse().map_err(|_| invalid())?,
            "fan_min_speed" => self.min = value.parse().map_err(|_| invalid())?,
            "fan_max_speed" => self.max = value.parse().map_err(|_| invalid())?,
            "fan_cooling_layer_time" => self.fan_seconds = value.parse().map_err(|_| invalid())?,
            "reduce_fan_stop_start_freq" => self.always_on = flag()?,
            "close_fan_the_first_x_layers" => {
                self.off_layers = value.parse().map_err(|_| invalid())?
            }
            "initial_layer_fan_speed" => self.first = value.parse().map_err(|_| invalid())?,
            "full_fan_speed_layer" => self.full_layer = value.parse().map_err(|_| invalid())?,
            "fan_speedup_time" => self.advance = value.parse().map_err(|_| invalid())?,
            "fan_speedup_overhangs" => self.overhangs_only = flag()?,
            "fan_kickstart" => self.kickstart = value.parse().map_err(|_| invalid())?,
            "part_cooling_fan_min_pwm" => self.min_pwm = value.parse().map_err(|_| invalid())?,
            "enable_overhang_bridge_fan" => self.bridges = flag()?,
            "overhang_fan_speed" => self.overhang = value.parse().map_err(|_| invalid())?,
            "overhang_fan_threshold" => {
                self.threshold = value
                    .strip_suffix('%')
                    .ok_or_else(invalid)?
                    .parse()
                    .map_err(|_| invalid())?
            }
            "internal_bridge_fan_speed" => self.internal = value.parse().map_err(|_| invalid())?,
            "support_material_interface_fan_speed" => {
                self.interface = value.parse().map_err(|_| invalid())?
            }
            "ironing_fan_speed" => self.ironing = value.parse().map_err(|_| invalid())?,
            "first_x_layer_fan_speed" => {
                self.auxiliary_first_speed = value.parse().map_err(|_| invalid())?;
                return Ok(());
            }
            "close_additional_fan_first_x_layers" => {
                self.auxiliary_first_layers = value.parse().map_err(|_| invalid())?;
                return Ok(());
            }
            "additional_fan_full_speed_layer" => {
                self.auxiliary_full_layer = value.parse().map_err(|_| invalid())?;
                return Ok(());
            }
            "auxiliary_fan" => self.auxiliary = flag()?,
            "additional_cooling_fan_speed" => {
                self.auxiliary_speed = value.parse().map_err(|_| invalid())?
            }
            "support_air_filtration" => self.filtration = flag()?,
            "activate_air_filtration" => self.filter = flag()?,
            "activate_air_filtration_during_print" => self.during = flag()?,
            "activate_air_filtration_on_completion" => self.after = flag()?,
            "during_print_exhaust_fan_speed" => {
                self.during_speed = value.parse().map_err(|_| invalid())?
            }
            "complete_print_exhaust_fan_speed" => {
                self.after_speed = value.parse().map_err(|_| invalid())?
            }
            _ => return Err(invalid()),
        }
        self.enabled = true;
        Ok(())
    }
}
