//! Adaptive sampling and smoothing for object height profiles. As in
//! SlicingAdaptive.cpp, shallow slopes limit the area of the stair step.
use super::{LayerHeights, MAX_LAYERS};
use crate::mesh::{LayerHeightProfile, Mesh};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

struct Face {
    low: f32,
    high: f32,
    limit: f32,
}

impl LayerHeights {
    pub(super) fn limits(self, nominal: f64) -> (f64, f64) {
        let min = if self.min == 0. {
            0.07
        } else {
            self.min.max(0.01)
        };
        (min.min(nominal), self.max.max(nominal))
    }

    pub(super) fn bounds(self, nominal: f64, nozzle: f64) -> Result<(f64, f64), String> {
        self.validate()?;
        if !Self::RANGE.contains(&nominal) || !nozzle.is_finite() || nominal > nozzle {
            return Err("Ugello o altezza nominale non validi.".into());
        }
        let max = if self.max == 0. {
            0.75 * nozzle
        } else {
            self.max
        };
        let (lo, hi) = Self { max, ..self }.limits(nominal);
        Ok((lo.max(*Self::RANGE.start()), hi.min(nozzle)))
    }

    /// The mesh must already be oriented. The quality/speed slider runs
    /// from fine (0) to fast (1), with the nominal height at its midpoint.
    pub fn adaptive(
        self,
        mesh: &Mesh,
        first: f64,
        nominal: f64,
        nozzle: f64,
        quality: f64,
    ) -> Result<LayerHeightProfile, String> {
        let (min, max) = self.bounds(nominal, nozzle)?;
        let extent = mesh.height();
        if !Self::RANGE.contains(&first)
            || first > nozzle
            || first >= extent
            || !(0.0..=1.).contains(&quality)
        {
            return Err(
                "Controlla il primo strato, l’altezza del modello e il fattore di qualità.".into(),
            );
        }
        let deviation = if quality < 0.5 {
            min + (nominal - min) * 2. * quality
        } else {
            nominal + (max - nominal) * (2. * quality - 1.)
        };
        let mut faces = Vec::with_capacity(mesh.face_count());
        for &[a, b, c] in mesh.triangles() {
            let [u, v] = [b, c].map(|p| [p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
            let x = u[1] * v[2] - u[2] * v[1];
            let y = u[2] * v[0] - u[0] * v[2];
            let z = (u[0] * v[1] - u[1] * v[0]).abs();
            let xy = x.hypot(y);
            let slope = if z > 1e-5 * xy.hypot(z) {
                1.44 * (xy / z).sqrt()
            } else {
                f64::INFINITY
            };
            let limit = f64::from(deviation as f32) * slope.min(1. / 0.184);
            if limit < max {
                faces.push(Face {
                    low: (a[2].min(b[2]).min(c[2]) - mesh.base()) as f32,
                    high: (a[2].max(b[2]).max(c[2]) - mesh.base()) as f32,
                    limit: limit as f32,
                });
            }
        }
        faces.sort_unstable_by(|a, b| a.low.total_cmp(&b.low));
        let mut profile = vec![[0., first], [first, first]];
        let mut z = first;
        let mut prev = first;
        let mut index = 0;
        // A min-heap of positive heights avoids rescanning every tall
        // triangle on every layer. Positive floats have ordered bit keys.
        let mut active = BinaryHeap::new();
        while z + 1e-4 < extent {
            if profile.len() > MAX_LAYERS + 1 {
                return Err("Troppi strati nel profilo adattivo.".into());
            }
            let bottom = z as f32;
            while let Some(face) = faces.get(index).filter(|f| f.low < bottom) {
                if face.high >= bottom + 1e-4 {
                    active.push(Reverse((face.limit.to_bits(), index)));
                }
                index += 1;
            }
            while active
                .peek()
                .is_some_and(|Reverse((_, i))| faces[*i].high < bottom + 1e-4)
            {
                active.pop();
            }
            let mut height = active
                .peek()
                .map_or(max as f32, |Reverse((bits, _))| f32::from_bits(*bits));
            // A new face can shorten this layer, but never below its
            // own starting plane. Include horizontal ledges here.
            for face in &faces[index..] {
                if height <= min as f32 || face.low >= bottom + height {
                    break;
                }
                if face.high >= bottom + 1e-4 {
                    height = height.min(face.limit.max(face.low - bottom));
                }
            }
            // The upstream generator stores each step as a float, then
            // accumulates Z in double precision. Even a rounded maximum
            // changes the weight of the point in the smoothing kernel.
            let step = f64::from(height.max(min as f32))
                .clamp(prev - 0.04, prev + 0.04)
                .clamp(f64::from(min as f32), f64::from(max as f32));
            let h = f64::from(step as f32);
            let h = mesh
                .layer_ranges()
                .iter()
                .find(|range| range.start <= z && z <= range.end)
                .map_or(h, |range| f64::from(range.height as f32))
                .clamp(*Self::RANGE.start(), *Self::RANGE.end());
            profile.push([z, h]);
            prev = h;
            z += h;
        }
        let gap = extent - profile.last().unwrap()[0];
        profile.push([extent, gap.clamp(min, max)]);
        LayerHeightProfile::new(profile)
    }

    /// Six Gaussian passes, biased towards finer layers. Preserve both
    /// samples of the first layer and optionally every existing minimum.
    pub fn smooth(
        self,
        profile: &LayerHeightProfile,
        nominal: f64,
        nozzle: f64,
        radius: usize,
        keep_min: bool,
    ) -> Result<LayerHeightProfile, String> {
        let (min, max) = self.bounds(nominal, nozzle)?;
        if !(1..=10).contains(&radius) {
            return Err("Usa un raggio di levigatura da 1 a 10.".into());
        }
        if profile.points().len() < 5 {
            return Ok(profile.clone());
        }
        let sigma = 0.3 * (radius - 1) as f64 + 0.8;
        let kernel: Vec<_> = (0..=radius)
            .map(|d| (-0.5 * (d as f64 / sigma).powi(2)).exp())
            .collect();
        let mut points = profile.points().to_vec();
        let mut next = points.clone();
        for _ in 0..6 {
            for (i, &[z, h]) in points.iter().enumerate().skip(2) {
                let mut sum = 0.;
                let mut weights = 0.;
                let start = i.saturating_sub(radius).max(2);
                for (j, &[t, v]) in points.iter().enumerate().take(i + radius + 1).skip(start) {
                    if (z - t).abs() <= radius as f64 {
                        let w = kernel[i.abs_diff(j)] * (max - v).abs().sqrt();
                        sum += w * v;
                        weights += w;
                    }
                }
                let value = if weights > 0. { sum / weights } else { h }.clamp(min, max);
                next[i][1] = if keep_min { value.min(h) } else { value };
            }
            std::mem::swap(&mut points, &mut next);
        }
        LayerHeightProfile::new(points)
    }
}
