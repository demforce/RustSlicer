//! Weighted cubic B-spline in slice height. Only four consecutive basis
//! functions contribute to a row, so assembling and solving both coordinates
//! costs linear space and time even on tall, finely sliced objects.
use crate::slice::Point2;

pub(super) struct Observation {
    pub z: f64,
    pub point: Point2,
    pub weight: f64,
}

fn basis(u: f64, segments: usize) -> [(usize, f64); 4] {
    let i = (u.floor() as usize).min(segments - 1);
    let t = (u - i as f64).clamp(0., 1.);
    let s = 1. - t;
    let middle = |v: f64| (4. - v * v * (6. - 3. * v)) / 6.;
    // Repeat the endpoint controls outside the fitted interval.
    [
        (i.saturating_sub(1), s.powi(3) / 6.),
        (i, middle(t)),
        (i + 1, middle(s)),
        ((i + 2).min(segments), t.powi(3) / 6.),
    ]
}

fn subtract(a: Point2, factor: f64, b: Point2) -> Point2 {
    [a[0] - factor * b[0], a[1] - factor * b[1]]
}

// Cholesky in place on the lower band. Row i contains columns i, i-1, ...
// A large height jump can leave a control unconstrained. In that case the
// caller retries with a coarser knot spacing.
fn solve(rows: &mut [[f64; 4]], xy: &mut [Point2]) -> bool {
    for i in 0..rows.len() {
        let start = i.saturating_sub(3);
        for j in start..=i {
            let mut value = rows[i][i - j];
            for k in start..j {
                value -= rows[i][i - k] * rows[j][j - k];
            }
            if i == j {
                if value < 1e-10 {
                    return false;
                }
                rows[i][0] = value.sqrt();
                for a in &mut xy[i] {
                    *a /= rows[i][0];
                }
            } else {
                let factor = value / rows[j][0];
                rows[i][i - j] = factor;
                xy[i] = subtract(xy[i], factor, xy[j]);
            }
        }
    }
    for i in (0..rows.len()).rev() {
        xy[i] = xy[i].map(|v| v / rows[i][0]);
        for j in i.saturating_sub(3)..i {
            xy[j] = subtract(xy[j], rows[i][i - j], xy[i]);
        }
    }
    true
}

pub(super) fn fit(points: &[Observation], segments: usize) -> Option<Vec<Point2>> {
    let origin = points.first()?;
    let span = points.last()?.z - origin.z;
    if span <= 0. {
        return None;
    }
    let mut n = segments.clamp(1, points.len() - 1);
    loop {
        let at = |z| basis((z - origin.z) * n as f64 / span, n);
        let mut rows = vec![[0.; 4]; n + 1];
        let mut control = vec![[0.; 2]; n + 1];
        for p in points {
            let terms = at(p.z);
            for (i, a) in terms {
                let w = p.weight * a;
                for (j, b) in terms {
                    // Include both cross terms when two basis functions
                    // share the same control at a clamped endpoint.
                    if i >= j {
                        rows[i][i - j] += w * b;
                    }
                }
                for (k, v) in control[i].iter_mut().enumerate() {
                    *v += w * (p.point[k] - origin.point[k]);
                }
            }
        }
        if solve(&mut rows, &mut control) {
            return Some(
                points
                    .iter()
                    .map(|p| {
                        let mut xy = origin.point;
                        for (i, w) in at(p.z) {
                            for (coord, delta) in xy.iter_mut().zip(control[i]) {
                                *coord += w * delta;
                            }
                        }
                        xy
                    })
                    .collect(),
            );
        }
        if n == 1 {
            return None;
        }
        n /= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_cubic_fit_at_irregular_heights_and_repeated_end_controls() {
        let controls = [2., -1., 4., 1.];
        let points = (0..23)
            .map(|i| {
                let u = 3. * (i as f64 / 22.).powi(2);
                let x = basis(u, 3)
                    .map(|(i, w)| w * controls[i])
                    .iter()
                    .sum::<f64>();
                Observation {
                    z: 17. + u,
                    point: [100. + x, 80. - 2. * x],
                    weight: 1. + u,
                }
            })
            .collect::<Vec<_>>();
        let fitted = fit(&points, 3).unwrap();
        for (p, xy) in points.iter().zip(fitted) {
            for (a, b) in p.point.into_iter().zip(xy) {
                assert!((a - b).abs() < 1e-10);
            }
        }
    }

    #[test]
    fn missing_knot_support_coarsens_the_grid() {
        let points = (0..80)
            .map(|i| Observation {
                z: f64::from(i) * 0.02 + if i < 40 { 0. } else { 10. },
                point: [3., 1.],
                weight: 1.,
            })
            .collect::<Vec<_>>();
        assert_eq!(fit(&points, 12).unwrap(), vec![[3., 1.]; 80]);
    }
}
