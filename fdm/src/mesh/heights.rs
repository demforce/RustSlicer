//! Object-relative height profile. Z follows the dimension of the object,
//! whereas the second coordinate is the requested physical bead height.
use super::Mesh;
use crate::slice::LayerHeights;
use std::{fmt, str::FromStr};

const INVALID: &str = "Profilo di altezza non valido. Usa coppie Z e spessore in mm da Z zero, in ordine crescente o con quote ripetute.";
const MAX_POINTS: usize = 100_000;

#[derive(Clone, Debug, PartialEq)]
pub struct LayerHeightProfile(Vec<[f64; 2]>);

impl LayerHeightProfile {
    /// Consecutive samples at equal Z describe a step, not a ramp.
    pub fn new(points: Vec<[f64; 2]>) -> Result<Self, String> {
        if !(3..=MAX_POINTS).contains(&points.len())
            || points[0][0] != 0.
            || points.last().unwrap()[0] <= 0.
            || points.windows(2).any(|p| p[0][0] > p[1][0])
            || points
                .iter()
                .any(|[z, h]| !z.is_finite() || !LayerHeights::RANGE.contains(h))
        {
            return Err(INVALID.into());
        }
        Ok(Self(points))
    }

    pub fn points(&self) -> &[[f64; 2]] {
        &self.0
    }

    pub fn matches(&self, extent: f64, first_height: f64) -> bool {
        (self.0.last().unwrap()[0] - extent).abs() <= 0.001 && self.0[0][1] == first_height
    }

    pub(super) fn compensated(&self, scale: f64) -> Self {
        Self(self.0.iter().map(|[z, h]| [z * scale, *h]).collect())
    }
}

impl FromStr for LayerHeightProfile {
    type Err = String;

    fn from_str(line: &str) -> Result<Self, String> {
        let mut points = Vec::new();
        let mut fields = line
            .split(';')
            .map(|s| s.trim().parse::<f64>().map_err(|_| INVALID));
        while let Some(z) = fields.next() {
            if points.len() == MAX_POINTS {
                return Err("Troppi punti nel profilo di altezza.".into());
            }
            points.push([z?, fields.next().ok_or(INVALID)??]);
        }
        Self::new(points)
    }
}

impl fmt::Display for LayerHeightProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, [z, h]) in self.0.iter().enumerate() {
            if i != 0 {
                f.write_str(";")?;
            }
            write!(f, "{z};{h}")?;
        }
        Ok(())
    }
}

impl Mesh {
    pub fn layer_height_profile(&self) -> Option<&LayerHeightProfile> {
        self.heights.as_ref()
    }

    pub fn set_layer_height_profile(&mut self, profile: Option<LayerHeightProfile>) {
        self.heights = profile;
    }
}
