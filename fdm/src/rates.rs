//! Outer wall resonance avoidance and volumetric rate smoothing.
//! Units are mm, seconds, and cubic millimetres throughout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rates {
    pub resonance: bool,
    pub min: f64,
    pub max: f64,
    pub slope: f64,
    pub segment: f64,
    pub external_only: bool,
}
impl Default for Rates {
    fn default() -> Self {
        Self {
            resonance: false,
            min: 70.,
            max: 120.,
            slope: 0.,
            segment: 3.,
            external_only: false,
        }
    }
}

impl Rates {
    pub(crate) fn validate(self) -> Result<(), String> {
        if !(0.01..=5000.).contains(&self.min) || !(self.min..=5000.).contains(&self.max) {
            return Err("Intervallo di risonanza non valido.".into());
        }
        if !self.slope.is_finite() || self.slope < 0. || !(0.5..=5.).contains(&self.segment) {
            return Err("Variazione di portata o lunghezza dei segmenti non valida.".into());
        }
        Ok(())
    }

    pub(crate) fn outer(self, speed: f64) -> f64 {
        // Orca applies this AFTER the volumetric cap. In particular a
        // midpoint tie moves to the upper boundary, even above that cap.
        if !self.resonance || speed <= self.min || speed >= self.max {
            speed
        } else if speed < self.min.midpoint(self.max) {
            self.min
        } else {
            self.max
        }
    }
}

/// Single-filament model for paths whose requested speed resolves to zero.
/// Explicit speeds still use the ordinary filament maximum in Orca 2.5.4.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Volumetric {
    pub adaptive: bool,
    pub coefficients: [f64; 6],
}

impl Volumetric {
    pub(crate) fn load(&mut self, text: &str) -> Result<(), String> {
        // Orca skips unreadable tokens and ignores incomplete or extra rows.
        // Store only the resolved numbers. Profile retains the original text.
        let mut row = [0.; 6];
        let mut count = 0;
        for value in text
            .split_ascii_whitespace()
            .filter_map(|s| s.parse::<f64>().ok())
        {
            if !value.is_finite() {
                return Err("Coefficiente di portata non finito.".into());
            }
            if count < row.len() {
                row[count] = value;
            }
            count += 1;
        }
        self.coefficients = if count == row.len() { row } else { [0.; 6] };
        Ok(())
    }

    pub fn limit(self, height: f64, width: f64, maximum: f64) -> f64 {
        if !self.adaptive || self.coefficients == [0.; 6] {
            return maximum;
        }
        let [a, b, c, d, e, f] = self.coefficients;
        let fit = a * height * height
            + b * width * width
            + c * height * width
            + d * height
            + e * width
            + f;
        if fit.is_finite() {
            fit.min(maximum)
        } else {
            0.
        }
    }
}
