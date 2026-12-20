//! FilamentMixer.cpp uses arithmetic mean slopes with a Fritsch-Carlson
//! limiter. Compute defaults once per recipe, then apply one-sided overrides.
#[derive(Clone, Copy)]
struct Anchor {
    x: f64,
    y: f64,
    left: Option<f64>,
    right: Option<f64>,
}

pub(super) struct Curve(Vec<Anchor>);

fn finite(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

impl Curve {
    pub fn parse(text: &str) -> Result<Option<Self>, String> {
        if text.is_empty() {
            return Ok(None);
        }
        let mut points: Vec<_> = text
            .split('|')
            .filter_map(|row| {
                let f: Vec<_> = row.split(',').collect();
                if !matches!(f.len(), 2 | 4) {
                    return None;
                }
                Some(Anchor {
                    x: finite(f[0])?.clamp(0., 1.),
                    y: finite(f[1])?.clamp(0.1, 0.9),
                    left: f.get(2).and_then(|v| finite(v)),
                    right: f.get(3).and_then(|v| finite(v)),
                })
            })
            .collect();
        if points.len() < 2 {
            return Err("filament_mixed_gradient_curve richiede almeno due punti validi.".into());
        }
        points.sort_by(|a, b| a.x.total_cmp(&b.x));
        let slopes: Vec<_> = points
            .windows(2)
            .map(|p| (p[1].y - p[0].y) / (p[1].x - p[0].x).max(1e-12))
            .collect();
        let mut m = vec![slopes[0]];
        m.extend(slopes.windows(2).map(|d| (d[0] + d[1]) * 0.5));
        m.push(*slopes.last().unwrap());
        for (i, &d) in slopes.iter().enumerate() {
            if d == 0. {
                m[i] = 0.;
                m[i + 1] = 0.;
                continue;
            }
            let (a, b) = (m[i] / d, m[i + 1] / d);
            let sum = a * a + b * b;
            if sum > 9. {
                let k = 3. / sum.sqrt();
                m[i] = k * a * d;
                m[i + 1] = k * b * d;
            }
        }
        for (p, slope) in points.iter_mut().zip(m) {
            p.left.get_or_insert(slope);
            p.right.get_or_insert(slope);
        }
        Ok(Some(Self(points)))
    }
    pub fn sample(&self, t: f64) -> f64 {
        let pts = &self.0;
        if t <= pts[0].x {
            return pts[0].y;
        }
        let last = pts.last().unwrap();
        if t >= last.x {
            return last.y;
        }
        let i = pts.partition_point(|p| p.x < t);
        let (a, b) = (pts[i - 1], pts[i]);
        let h = (b.x - a.x).max(1e-12);
        let u = (t - a.x) / h;
        let v = u * u;
        let w = v * u;
        let y = (2. * w - 3. * v + 1.) * a.y
            + (w - 2. * v + u) * h * a.right.unwrap()
            + (-2. * w + 3. * v) * b.y
            + (w - v) * h * b.left.unwrap();
        y.clamp(0.1, 0.9)
    }
}
