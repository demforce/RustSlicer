//! Convert local depth to the phase or blend of the selected TPMS.
use super::{Field, Point};
use crate::{
    job::Infill,
    surface::{Adaptive, DensityMode, Gradient},
};
use std::f64::consts::TAU;

pub(in crate::toolpath) struct Levels {
    ratio: f64,
    gradient: Gradient,
    pub count: usize,
}

impl Levels {
    pub fn new(ratio: f64, gradient: Gradient, step: f64) -> Self {
        Self {
            ratio,
            gradient,
            count: (ratio.ln().abs() / step.ln() - 1e-4).ceil() as usize,
        }
    }
    fn target(&self, d: f64) -> f64 {
        match self.gradient {
            Gradient::Linear => 1. + (self.ratio - 1.) * d,
            Gradient::Quadratic => 1. + (self.ratio - 1.) * d * d,
            Gradient::Exponential => self.ratio.powf(d),
        }
    }
    pub fn scale(&self, i: usize) -> f64 {
        if self.count == 0 {
            1.
        } else {
            self.ratio.powf(i as f64 / self.count as f64)
        }
    }
    pub fn level(&self, field: &Field, p: Point) -> f64 {
        if self.count == 0 {
            return 0.;
        }
        let d = field.grid.depth_at(p);
        (self.count as f64 * self.target(d).ln() / self.ratio.ln()).clamp(0., self.count as f64)
    }
}

pub(in crate::toolpath) struct Lattice<'a> {
    field: &'a Field,
    pattern: Infill,
    frequencies: [f64; 2],
    z: f64,
    rotation: (f64, f64),
    blend: Option<Levels>,
    radial: [f64; 257],
}

impl<'a> Lattice<'a> {
    pub fn new(
        field: &'a Field,
        settings: Adaptive,
        pattern: Infill,
        width: f64,
        density: f64,
        z: f64,
        rotation: (f64, f64),
    ) -> Self {
        let frequencies = [density, settings.interior * 0.01].map(|d| {
            let d = f64::from(d as f32);
            match pattern {
                Infill::Gyroid => 2.44 * d / width,
                Infill::SchwarzD => 2.1 * d / width,
                _ => TAU * d.min(f64::from(0.9f32)) / (f64::from(4.18f32) * width),
            }
        });
        let levels = Levels::new(frequencies[1] / frequencies[0], settings.gradient, 2.5);
        let mut radial = [0.; 257];
        let blend = if settings.mode == DensityMode::SmoothBlend {
            Some(levels)
        } else {
            // Average over a ball (or a disc in the sectional modes).
            let dim = if field.grid.axis.is_some() { 2 } else { 3 };
            radial[0] = levels.ratio;
            let mut sum = 0.;
            for (i, val) in radial.iter_mut().enumerate().skip(1) {
                let t = i as f64 / 256.;
                let v = t.powi(dim);
                sum += (v - (t - 1. / 256.).powi(dim)) * levels.target(1. - t + 0.5 / 256.);
                *val = sum / v;
            }
            None
        };
        Self {
            field,
            pattern,
            frequencies,
            z,
            rotation,
            blend,
            radial,
        }
    }
    fn equation(&self, x: f64, y: f64, z: f64) -> f32 {
        let (x, y, z) = (x as f32, y as f32, z as f32);
        let (sx, cx) = x.sin_cos();
        let (sy, cy) = y.sin_cos();
        let (sz, cz) = z.sin_cos();
        match self.pattern {
            Infill::Gyroid => sx * cy + sy * cz + sz * cx,
            Infill::SchwarzD => sx * sy * sz - cx * cy * cz,
            _ => (2. * x).cos() * sy * cz + (2. * y).cos() * sz * cx + (2. * z).cos() * sx * cy,
        }
    }

    pub fn value(&self, x: f64, y: f64) -> f32 {
        let (s, c) = self.rotation;
        let p = [c * x - s * y, s * x + c * y, self.z];
        let [outer, inner] = self.frequencies;
        if let Some(levels) = &self.blend {
            let at = |i| {
                let f = outer * levels.scale(i);
                self.equation(f * x, f * y, f * self.z)
            };
            if levels.count == 0 {
                return at(0);
            }
            let v = levels.level(self.field, p);
            let k = (v as usize).min(levels.count - 1);
            let u = v - k as f64;
            let w = u * u * (3. - 2. * u);
            return ((1. - w) * f64::from(at(k)) + w * f64::from(at(k + 1))) as f32;
        }
        let axis = self.field.grid.axis;
        self.field.evaluate(p, |center, t| {
            let scale = if t >= 1. {
                1. + (self.radial[256] - 1.) / t.powi(if axis.is_some() { 2 } else { 3 })
            } else {
                let h = t * 256.;
                let k = h as usize;
                self.radial[k] + h.fract() * (self.radial[k + 1] - self.radial[k])
            };
            let mut q: Point = std::array::from_fn(|i| outer * scale * (p[i] - center[i]));
            if let Some(i) = axis {
                q[i] = inner * p[i];
            }
            self.equation(c * q[0] + s * q[1], c * q[1] - s * q[0], q[2])
        })
    }
}
