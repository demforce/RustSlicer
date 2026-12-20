//! Sample the height profile once, in ascending Z, following
//! Slicing.cpp::generate_object_layers. Do not accumulate rounded G-code Z.
use super::{LayerHeights, MAX_LAYERS};
use crate::mesh::LayerHeightProfile;

impl LayerHeightProfile {
    pub(super) fn boundaries(
        &self,
        extent: f64,
        first: f64,
        nominal: f64,
        limits: LayerHeights,
    ) -> Result<Vec<f64>, String> {
        let (min, max) = limits.limits(nominal);
        let max = if limits.max == 0. {
            LayerHeights::MAX_HEIGHT
        } else {
            max
        };
        let points = self.points();
        let mut tops = vec![first];
        let mut z = first;
        let mut index = 0;
        while z + min * 0.5 < extent {
            // Search at half the minimum height. The actual slicing plane
            // uses half the interpolated height, which can be much higher.
            let sample = z + min * 0.5;
            while index + 1 < points.len() && points[index + 1][0] <= sample {
                index += 1;
            }
            let [z1, h1] = points[index];
            let h = if let Some(&[z2, h2]) = points.get(index + 1) {
                let t = (sample - z1) / (z2 - z1);
                (1. - t) * h1 + t * h2
            } else {
                h1
            };
            if z + h * 0.5 >= extent {
                break;
            }
            if !(min - 1e-6..=max + 1e-6).contains(&h) {
                return Err(format!(
                    "Spessore di {h:.4} mm a Z {z:.4} fuori dai limiti del profilo ({min:.4}–{max:.4} mm)."
                ));
            }
            if tops.len() == MAX_LAYERS {
                return Err("Troppi strati.".into());
            }
            z += h.clamp(min, max);
            tops.push(z);
        }
        if limits.precise == Some(true) && tops.len() >= 6 {
            align_top(&mut tops, extent, min, max);
        }
        Ok(tops)
    }
}

// Redistribute the residual over the last five layers. Freeze saturated
// layers and discard the whole adjustment if the remaining ones cannot fit.
fn align_top(tops: &mut [f64], extent: f64, min: f64, max: f64) {
    let n = tops.len();
    let tail = &mut tops[n - 6..];
    let mut gap = extent - tail[5];
    if gap.abs() < 1e-9 {
        return;
    }
    let mut heights: [f64; 5] = std::array::from_fn(|i| tail[i + 1] - tail[i]);
    let mut free = [true; 5];
    for _ in 0..5 {
        let count = free.iter().filter(|&&b| b).count();
        if count == 0 {
            return;
        }
        let delta = gap / count as f64;
        gap = 0.;
        for (h, active) in heights.iter_mut().zip(&mut free) {
            if *active {
                let target = *h + delta;
                *h = target.clamp(min, max);
                *active = *h == target;
                gap += target - *h;
            }
        }
        if gap.abs() < 1e-9 {
            for (i, h) in heights.into_iter().enumerate() {
                tail[i + 1] = tail[i] + h;
            }
            return;
        }
    }
}
