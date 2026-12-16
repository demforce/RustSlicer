//! Reproducible, closed height fields for non-planar slicer regressions.
//! Dimensions are in mm. Each cell has the same SW to NE diagonal.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Shape {
    #[default]
    Ramp,
    Wave,
    Dome,
    Saddle,
}
impl Shape {
    pub const ALL: [Shape; 4] = [Self::Ramp, Self::Wave, Self::Dome, Self::Saddle];
    pub fn name(self) -> &'static str {
        match self {
            Self::Ramp => "Rampa",
            Self::Wave => "Onda",
            Self::Dome => "Cupola",
            Self::Saddle => "Sella",
        }
    }
    fn height(self, x: f64, y: f64) -> f64 {
        let (u, v) = (2. * x - 1., 2. * y - 1.);
        match self {
            Self::Ramp => x,
            Self::Wave => 0.5 + 0.5 * (x * std::f64::consts::TAU).sin(),
            Self::Dome => (1. - u * u) * (1. - v * v),
            Self::Saddle => 0.5 + 0.5 * (u * u - v * v),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub shape: Shape,
    pub size: [f64; 2],
    pub base: f64,
    pub relief: f64,
    pub cells: usize,
}
impl Default for Sample {
    fn default() -> Self {
        Self {
            shape: Shape::Ramp,
            size: [12., 12.],
            base: 1.6,
            relief: 0.4,
            cells: 4,
        }
    }
}
impl Sample {
    /// Binary STL. Reject excessive grids and non-finite dimensions before allocating.
    pub fn stl(&self) -> Result<Vec<u8>, String> {
        let n = self.cells;
        if !(4..=32).contains(&n)
            || self.size.iter().any(|d| !(4.0..=64.).contains(d))
            || !(0.4..=12.).contains(&self.base)
            || !(0.0..=8.).contains(&self.relief)
        {
            return Err("Dimensioni del campione fuori intervallo.".into());
        }
        let count = (4 * n * n + 8 * n) as u32;
        let mut data = vec![0; 80];
        data.extend(count.to_le_bytes());
        let point = |i: usize, j: usize| {
            let (x, y) = (i as f64 / n as f64, j as f64 / n as f64);
            [
                self.size[0] * x,
                self.size[1] * y,
                self.base + self.relief * self.shape.height(x, y),
            ]
        };
        let bed = |[x, y, _]: [f64; 3]| [x, y, 0.];
        let mut triangle = |t: [[f64; 3]; 3]| {
            data.extend([0; 12]);
            for x in t.into_iter().flatten() {
                data.extend((x as f32).to_le_bytes());
            }
            data.extend([0; 2]);
        };
        for j in 0..n {
            for i in 0..n {
                let [a, b, c, d] = [
                    point(i, j),
                    point(i + 1, j),
                    point(i + 1, j + 1),
                    point(i, j + 1),
                ];
                for [p, q, r] in [[a, b, c], [a, c, d]] {
                    triangle([p, q, r]);
                    triangle([bed(r), bed(q), bed(p)]);
                }
                for (outer, p, q) in [
                    (j == 0, a, b),
                    (i + 1 == n, b, c),
                    (j + 1 == n, c, d),
                    (i == 0, d, a),
                ] {
                    if outer {
                        triangle([q, p, bed(p)]);
                        triangle([q, bed(p), bed(q)]);
                    }
                }
            }
        }
        Ok(data)
    }
}
