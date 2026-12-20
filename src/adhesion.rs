//! Single-object skirt, draft shield and plate adhesion settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Brim {
    Off,
    Auto,
    Outer,
    Inner,
    Both,
    Ears,
    Painted,
    Leading,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Adhesion {
    pub brim: Brim,
    pub width: f64,
    pub gap: f64,
    pub flow: f64,
    pub ears_angle: f64,
    pub ears_length: f64,
    pub outer_only: bool,
    pub loops: u8,
    pub height: u16,
    pub distance: f64,
    pub angle: f64,
    pub min_length: f64,
    pub speed: f64,
    pub shield: bool,
    pub single: bool,
    pub per_object: bool,
}
impl Default for Adhesion {
    fn default() -> Self {
        Self {
            brim: Brim::Off,
            width: 0.,
            gap: 0.,
            flow: 1.,
            ears_angle: 125.,
            ears_length: 1.,
            outer_only: false,
            loops: 0,
            height: 1,
            distance: 2.,
            angle: -135.,
            min_length: 0.,
            speed: 50.,
            shield: false,
            single: false,
            per_object: false,
        }
    }
}

impl Adhesion {
    pub(crate) fn skirt_layers(self) -> usize {
        if self.loops == 0 {
            0
        } else if self.shield {
            usize::MAX
        } else {
            usize::from(self.height)
        }
    }

    pub(crate) fn validate(self) -> Result<(), String> {
        if self.loops > 10
            || self.height > 10000
            || !(0.0..=60.).contains(&self.distance)
            || !(-180.0..=180.).contains(&self.angle)
            || !(0.0..=5000.).contains(&self.speed)
            || !self.min_length.is_finite()
            || self.min_length < 0.
            || !(0.0..=100.).contains(&self.width)
            || !(0.0..=2.).contains(&self.gap)
            || !(0.0..=2.).contains(&self.flow)
            || !(0.0..=180.).contains(&self.ears_angle)
            || !self.ears_length.is_finite()
            || self.ears_length < 0.
        {
            return Err("Parametri di adesione al piatto non validi.".into());
        }
        Ok(())
    }

    pub(crate) fn set(&mut self, key: &str, v: &str) -> Result<(), String> {
        let invalid = || format!("Valore non valido per {key}: {v}");
        let number = || v.parse::<f64>().map_err(|_| invalid());
        let flag = || match v {
            "1" | "true" => Ok(true),
            "0" | "false" => Ok(false),
            _ => Err(invalid()),
        };
        match key {
            "brim_type" => {
                self.brim = match v {
                    "no_brim" => Brim::Off,
                    "outer_only" => Brim::Outer,
                    "inner_only" => Brim::Inner,
                    "outer_and_inner" => Brim::Both,
                    "brim_ears" => Brim::Ears,
                    "painted" => Brim::Painted,
                    "auto_brim" => Brim::Auto,
                    _ => return Err(invalid()),
                }
            }
            "brim_width" => self.width = number()?,
            "brim_object_gap" => self.gap = number()?,
            "brim_flow_ratio" => self.flow = number()?,
            "brim_ears_max_angle" => self.ears_angle = number()?,
            "brim_ears_detection_length" => self.ears_length = number()?,
            "brim_ears_outer_only" => self.outer_only = flag()?,
            "skirt_loops" => self.loops = v.parse().map_err(|_| invalid())?,
            "skirt_height" => self.height = v.parse().map_err(|_| invalid())?,
            "skirt_distance" => self.distance = number()?,
            "skirt_start_angle" => self.angle = number()?,
            "min_skirt_length" => self.min_length = number()?,
            "skirt_speed" => self.speed = number()?,
            "single_loop_draft_shield" => self.single = flag()?,
            "draft_shield" => {
                self.shield = match v {
                    "disabled" => false,
                    "enabled" => true,
                    _ => return Err(invalid()),
                }
            }
            "skirt_type" => {
                self.per_object = match v {
                    "combined" => false,
                    "perobject" => true,
                    _ => return Err(invalid()),
                }
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }
}
