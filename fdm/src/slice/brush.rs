//! Local edits of an object height profile, in uncompensated millimetres.
use super::LayerHeights;
use crate::mesh::{LayerHeightProfile, Mesh};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeightAction {
    Increase,
    Decrease,
    Restore,
    Smooth,
}

#[derive(Clone, Copy, Debug)]
pub struct HeightBrush {
    pub action: HeightAction,
    pub z: f64,
    pub width: f64,
    pub strength: f64,
}

impl std::str::FromStr for HeightBrush {
    type Err = String;
    fn from_str(line: &str) -> Result<Self, String> {
        let error = "Usa azione,quota,ampiezza,intensità per il pennello Z.";
        let mut fields = line.split(',').map(str::trim);
        let action = match fields.next() {
            Some("increase") => HeightAction::Increase,
            Some("decrease") => HeightAction::Decrease,
            Some("restore") => HeightAction::Restore,
            Some("smooth") => HeightAction::Smooth,
            _ => return Err(error.into()),
        };
        let mut next = || fields.next().ok_or(error)?.parse().map_err(|_| error);
        let result = Self {
            action,
            z: next()?,
            width: next()?,
            strength: next()?,
        };
        if fields.next().is_some() {
            return Err(error.into());
        }
        Ok(result)
    }
}

fn sample(points: &[[f64; 2]], z: f64, right: bool) -> f64 {
    let n = points.partition_point(|p| p[0] < z || right && p[0] == z);
    if n == 0 {
        return points[0][1];
    }
    let [a, h] = points[n - 1];
    if let Some(&[b, k]) = points.get(n) {
        let t = (z - a) / (b - a);
        (1. - t) * h + t * k
    } else {
        h
    }
}

impl LayerHeights {
    /// One dab of the local height brush. Return None if the protected
    /// first layer, a fixed range or the current limit blocks the edit.
    pub fn paint(
        self,
        profile: &LayerHeightProfile,
        mesh: &Mesh,
        nominal: f64,
        nozzle: f64,
        brush: HeightBrush,
    ) -> Result<Option<LayerHeightProfile>, String> {
        use HeightAction::*;
        const EPS: f64 = 1e-4;
        let (min, max) = self.bounds(nominal, nozzle)?;
        let HeightBrush {
            action,
            z,
            width,
            strength,
        } = brush;
        if !z.is_finite() || !(1.5..=10.).contains(&width) || !(0.0001..=1.).contains(&strength) {
            return Err(
                "Usa una quota finita, ampiezza da 1,5 a 10 mm e intensità da 0,0001 a 1 mm."
                    .into(),
            );
        }
        let points = profile.points();
        let first = points[0][1];
        let top = points.last().unwrap()[0];
        if !(first..=top).contains(&z) {
            return Ok(None);
        }
        let current = sample(points, z, true);
        if mesh
            .layer_ranges()
            .iter()
            .any(|r| z >= r.start - current && z <= r.end + current)
        {
            return Ok(None);
        }
        let delta = match action {
            Increase if current < max - EPS => strength.min(max - current),
            Decrease if current > min + EPS => -strength.min(current - min),
            Restore | Smooth if (nominal - current).abs() >= EPS => {
                strength.min((nominal - current).abs())
            }
            _ => return Ok(None),
        };
        let weight = |p: f64| {
            if (p - z).abs() < 0.5 * width {
                0.5 + 0.5 * (TAU * (p - z) / width).cos()
            } else {
                0.
            }
        };
        let lo = first.max(z - width * 0.5);
        let hi = z + width * 0.5;
        let start = points.partition_point(|p| p[0] < lo);
        let mut out = Vec::with_capacity(points.len() + 102);
        out.extend_from_slice(&points[..start]);
        let mut pos = lo;
        while pos < hi {
            let h = sample(points, pos, false);
            let d = delta * weight(pos);
            let edited = match action {
                Increase | Decrease => h + d,
                Restore => h + (nominal - h).clamp(-d, d),
                Smooth => h,
            }
            .clamp(min, max);
            if pos == top {
                if out.last().unwrap()[0] + EPS > pos {
                    out.pop();
                }
                out.push([pos, edited]);
                break;
            }
            if out.last().unwrap()[0] + EPS < pos {
                out.push([pos, edited]);
            }
            if pos + 0.1 <= pos {
                return Err("Quota troppo grande per il passo del pennello.".into());
            }
            pos = (pos + 0.1).min(top);
        }
        let end = out.len();
        if out.last().unwrap()[0] < top {
            out.extend_from_slice(&points[points.partition_point(|p| p[0] < pos)..]);
        }
        if action == Smooth {
            // Six local passes, with a cosine taper towards both edges.
            let stop = end.min(out.len() - 1);
            let mut work = Vec::with_capacity(102);
            for _ in 0..6 {
                work.clear();
                for i in start..stop {
                    let [p, h] = out[i];
                    let t = 0.5 * weight(p);
                    work.push((1. - t) * h + 0.5 * t * (out[i - 1][1] + out[i + 1][1]));
                }
                for (p, h) in out[start..].iter_mut().zip(&work) {
                    p[1] = *h;
                }
            }
        }
        Ok(Some(LayerHeightProfile::new(out)?))
    }
}
