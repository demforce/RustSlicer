//! Profile options and per-move data for a continuous rising wall.
use crate::scarf::Amount;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vase {
    pub enabled: bool,
    pub smooth: bool,
    pub distance: Amount,
    pub start: f64,
    pub finish: f64,
}

impl Default for Vase {
    fn default() -> Self {
        Self {
            enabled: false,
            smooth: false,
            distance: Amount {
                value: 200.,
                percent: true,
            },
            start: 0.,
            finish: 0.,
        }
    }
}

impl Vase {
    pub(crate) fn validate(self) -> Result<(), String> {
        let max = if self.distance.percent { 1000. } else { 10. };
        if !(0.0..=max).contains(&self.distance.value)
            || !(0.0..=1.).contains(&self.start)
            || !(0.0..=1.).contains(&self.finish)
        {
            return Err("Distanza o rapporto di flusso del vaso non valido.".into());
        }
        Ok(())
    }
}

/// Z endpoints as fractions of layer thickness above the preceding plane.
/// Both are 1 on the extra flat rim. Flow multiplies nominal volume per mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ramp {
    pub from: f32,
    pub to: f32,
    pub flow: f32,
}
