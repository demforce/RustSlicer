//! Material properties for a single tool. Shrinkage values are the
//! percentages of the original dimensions retained after cooling.
use std::f64::consts::PI;

// Feed may be the travel of a syringe piston (25.4 and 31.22 mm
// in the FELIX Food catalog). Keep the simulation numerically bounded.
pub const MAX_FEED_DIAMETER: f64 = 100.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub xy: f64,
    pub z: f64,
    pub pellets: bool,
    pub coefficient: f64,
    /// g/cm³, zero when unknown.
    pub density: f64,
    /// Price per kg in the user's currency.
    pub price: f64,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            xy: 100.,
            z: 100.,
            pellets: false,
            coefficient: 0.4157,
            density: 0.,
            price: 0.,
        }
    }
}

impl Material {
    pub(crate) fn validate(self) -> Result<(), String> {
        if !(50.0..=150.).contains(&self.xy) || !(50.0..=150.).contains(&self.z) {
            return Err("Ritiro XY e Z ammesso dal 50% al 150%.".into());
        }
        if !self.coefficient.is_finite()
            || self.coefficient < 0.
            || (self.pellets && !(0.5..=5.).contains(&self.pellet_diameter()))
        {
            return Err("Coefficiente pellet non valido. Il diametro equivalente deve essere tra 0,5 e 5 mm.".into());
        }
        // Leave headroom for large jobs before multiplying by volume.
        let max_volume_cm3 = 1e12;
        if [self.density, self.price]
            .iter()
            .any(|v| !v.is_finite() || *v < 0.)
            || !(self.density * max_volume_cm3).is_finite()
            || !(self.density * max_volume_cm3 * self.price).is_finite()
        {
            return Err("Densità o prezzo del materiale non validi.".into());
        }
        Ok(())
    }

    /// Preset.hpp converts the pellet coefficient (feed per volume) to
    /// filament diameter using the reciprocal of the cross-section.
    pub fn pellet_diameter(self) -> f64 {
        (4. / (PI * self.coefficient)).sqrt()
    }

    pub fn scale(self) -> [f64; 3] {
        [100. / self.xy, 100. / self.xy, 100. / self.z]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Usage {
    /// Equivalent millimetres of feed on deposition moves only.
    pub length: f64,
    pub volume_cm3: f64,
    pub mass_g: f64,
    pub cost: f64,
}

impl crate::profile::Motion {
    pub fn filament_area(&self) -> f64 {
        if self.material.pellets {
            1. / self.material.coefficient
        } else {
            PI * (self.filament_diameter * 0.5).powi(2)
        }
    }

    pub(crate) fn usage(&self, length: f64) -> Usage {
        let volume_cm3 = length * self.filament_area() / 1000.;
        let mass_g = volume_cm3 * self.material.density;
        Usage {
            length,
            volume_cm3,
            mass_g,
            cost: mass_g * self.material.price / 1000.,
        }
    }
}
