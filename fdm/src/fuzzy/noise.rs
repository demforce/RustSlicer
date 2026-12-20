//! Object-space textures. A local sequence for the sampling grid avoids
//! coupling the result to worker scheduling, travel order or previous jobs.
use super::{Fuzzy, Noise};

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

pub(super) struct Sequence(pub u64);
impl Sequence {
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        (mix(self.0) >> 11) as f64 / (1_u64 << 53) as f64
    }
}

fn lattice([x, y, z]: [i32; 3], seed: u8) -> u32 {
    (1619 * i64::from(x) + 31337 * i64::from(y) + 6971 * i64::from(z) + 1013 * i64::from(seed))
        as u32
}

// Cubic interpolation of gradient projections at the eight cell corners.
fn perlin(p: [f64; 3], octave: u8) -> f64 {
    let origin = p.map(|x| x.floor() as i32);
    let offset = p.map(|x| x - x.floor());
    let fade = offset.map(|x| x * x * (3. - 2. * x));
    let mut total = 0.;
    for i in 0..8 {
        let corner: [i32; 3] = std::array::from_fn(|k| (i >> k) & 1);
        let seed = lattice(std::array::from_fn(|k| origin[k] + corner[k]), octave);
        let gradient = super::gradients::DIRECTIONS[((seed ^ (seed >> 8)) & 255) as usize];
        let mut dot = 0.;
        let mut weight = 1.;
        for k in 0..3 {
            weight *= if corner[k] == 0 {
                1. - fade[k]
            } else {
                fade[k]
            };
            dot += gradient[k] * (offset[k] - f64::from(corner[k]));
        }
        total += weight * dot;
    }
    total * 2.12
}

// Reproduce the signed 32-bit lattice values observed in the Linux
// 2.5.4 CLI. The value can exceed 1, so a textured wall can overhang
// even on two layers whose source outlines are identical.
fn cell_value(cell: [i32; 3], seed: u8) -> f64 {
    use std::num::Wrapping;
    let h = lattice(cell, seed) & 0x7fff_ffff;
    let n = Wrapping((h ^ (h >> 13)) as i32);
    let hash = n * (n * n * Wrapping(60493) + Wrapping(19990303)) + Wrapping(1376312589);
    1. - f64::from(hash.0) / 1073741824.
}

fn voronoi(p: [f64; 3]) -> f64 {
    let [x, y, z] = p.map(|v| if v > 0. { v as i32 } else { v as i32 - 1 });
    let mut best = f64::INFINITY;
    let mut closest = [0.; 3];
    for k in z - 2..=z + 2 {
        for j in y - 2..=y + 2 {
            for i in x - 2..=x + 2 {
                let cell = [i, j, k];
                let site = std::array::from_fn(|axis| {
                    f64::from(cell[axis]) + cell_value(cell, axis as u8)
                });
                let d =
                    (p[0] - site[0]).powi(2) + (p[1] - site[1]).powi(2) + (p[2] - site[2]).powi(2);
                if d < best {
                    best = d;
                    closest = site;
                }
            }
        }
    }
    cell_value(closest.map(|v| v.floor() as i32), 0)
}

impl Fuzzy {
    pub(super) fn coherent(&self, xyz: [f64; 3]) -> f64 {
        let mut p = xyz.map(|x| x / self.scale);
        if self.noise == Noise::Voronoi {
            return voronoi(p);
        }
        let (mut value, mut gain, mut weight) = (0., 1., 1.);
        for octave in 0..self.octaves {
            let g = perlin(p, octave);
            let signal = match self.noise {
                Noise::Billow => 2. * g.abs() - 1.,
                Noise::RidgedMulti => {
                    let ridge = (1. - g.abs()).powi(2) * weight;
                    weight = (2. * ridge).clamp(0., 1.);
                    ridge
                }
                _ => g,
            };
            value += signal * gain;
            gain *= if self.noise == Noise::RidgedMulti {
                0.5
            } else {
                self.persistence
            };
            p = p.map(|x| 2. * x);
        }
        match self.noise {
            Noise::RidgedMulti => value * 1.25 - 1.,
            Noise::Billow => value + 0.5,
            _ => value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_fields_at_known_points_on_the_second_cube_layer() {
        // Object coordinates reconstructed from the Linux 2.5.4 CLI's
        // four-decimal XY output. Check magnitudes and signs separately
        // from the random positions at which either slicer samples them.
        let mut cfg = Fuzzy {
            noise: Noise::Perlin,
            ..Fuzzy::default()
        };
        for (x, expected) in [(2.68, -0.2545), (-1.579, 0.4655), (0.091, 0.7525)] {
            assert!((cfg.coherent([x, 3.8, 0.3]) - expected).abs() < 0.003);
        }
        cfg.noise = Noise::Voronoi;
        for (x, expected) in [(2.772, 1.8505), (2.405, -0.751), (-1.455, 0.0565)] {
            assert!((cfg.coherent([x, 3.8, 0.3]) - expected).abs() < 0.001);
        }
    }
}
