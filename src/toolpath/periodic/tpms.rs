//! Analytic slices of the gyroid and Schwarz D surfaces.
use super::{LIMIT, Slice, point};
use geo::{Coord, LineString, MultiLineString, Rect};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

// Sample one period by bisecting until the midpoint error meets the
// requested metric. Every repetition reuses the same set of chords.
fn period(
    start: f64,
    n: usize,
    wave: impl Fn(f64) -> f64,
    refine: impl Fn(f64, f64) -> bool,
) -> Vec<Coord> {
    let mut pts = vec![point(start, wave(start))];
    let mut stack = Vec::new();
    for i in 1..=n {
        let x = start + TAU * i as f64 / n as f64;
        stack.push(point(x, wave(x)));
        while let Some(b) = stack.pop() {
            let a = *pts.last().unwrap();
            let x = (a.x + b.x) * 0.5;
            let y = wave(x);
            let error = (y - (a.y + b.y) * 0.5).abs();
            if b.x - a.x > 1e-6 && refine(b.x - a.x, error) {
                stack.extend([b, point(x, y)]);
            } else {
                pts.push(b);
            }
        }
    }
    pts
}

fn grid_origin(bounds: Rect, unit: f64) -> Coord {
    // Match the integer-micron lattice used to place successive periods.
    let period = (TAU * (unit * 1e6).floor()).floor() * 1e-6;
    let lo = bounds.min();
    point((lo.x / period).floor(), (lo.y / period).floor()) * period
}

impl Slice {
    pub(super) fn gyroid(self, bounds: Rect, mut budget: usize) -> Result<MultiLineString, String> {
        let span = self.bead * f64::from(self.count);
        let unit = span / (2.44 * self.density);
        let (s, c) = (self.z / unit).sin_cos();
        // Solve for the better-conditioned axis. The other branch of the
        // inverse sine gives the alternating wave one half-period away.
        let vertical = s.abs() <= c.abs();
        let axes = |p: Coord| if vertical { point(p.y, p.x) } else { p };
        let origin = grid_origin(bounds, unit) - point(1., 1.) * (10. * self.bead);
        let lo = axes(bounds.min() - origin - point(span, span)) / unit;
        let hi = axes(bounds.max() - origin + point(span, span)) / unit;
        let tolerance = ((0.5 * self.bead).min(0.2) / unit).powi(2);
        let mut lines = Vec::new();
        for sign in [1., -1.] {
            let wave = |x: f64| {
                let (u, v) = x.sin_cos();
                let (a, b, d, phase) = if vertical {
                    (-c.signum() * u, c.abs(), -c.signum() * s * v, 0.)
                } else {
                    (s.signum() * v, s.abs(), s.signum() * c * u, FRAC_PI_2)
                };
                phase + a.atan2(b) + sign * (d / a.hypot(b)).clamp(-1., 1.).asin()
            };
            let samples = period(0., 4, wave, |dx, error| dx * error > tolerance);
            let (min, max) = samples
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                    (a.min(p.y), b.max(p.y))
                });
            let shift = if sign > 0. { 0. } else { PI };
            let first = ((lo.y - max - shift) / TAU).ceil() as i64;
            let last = ((hi.y - min - shift) / TAU).floor() as i64;
            for k in first..=last {
                let mut row = vec![];
                let dy = k as f64 * TAU + shift;
                for i in (lo.x / TAU).floor() as i64..=(hi.x / TAU).floor() as i64 {
                    let dx = i as f64 * TAU;
                    for pair in samples.windows(2) {
                        if pair[1].x + dx < lo.x || pair[0].x + dx > hi.x {
                            continue;
                        }
                        for p in &pair[usize::from(!row.is_empty())..] {
                            budget = budget.checked_sub(1).ok_or(LIMIT)?;
                            row.push(origin + axes(*p + point(dx, dy)) * unit);
                        }
                    }
                }
                lines.push(LineString(row));
            }
        }
        Ok(MultiLineString(lines))
    }

    pub(super) fn diamond(
        self,
        bounds: Rect,
        mut budget: usize,
    ) -> Result<MultiLineString, String> {
        // In the diagonal coordinates u=x-y, v=x+y, Schwarz D satisfies
        // (sin z - cos z) cos u = (sin z + cos z) cos v.
        let unit = self.bead * f64::from(self.count) / (2.1 * self.density);
        let origin = grid_origin(bounds, unit);
        let extent = (bounds.max() - origin) / ((unit * 1e6).floor() * 1e-6);
        let (w, h) = (extent.x.ceil() + 1., extent.y.ceil() + 1.);
        let (s, c) = (self.z / unit).sin_cos();
        let (a, b) = (s - c, s + c);
        let (start, end, lo, hi, ratio, orientation) = if a.abs() <= b.abs() {
            (-h, w, 0., w + h, a / b, 1.)
        } else {
            (0., w + h, -h, w, b / a, -1.)
        };
        let tolerance = (self.bead * 0.5).min(0.1) / unit;
        let samples = period(
            start,
            16,
            |u| (ratio * u.cos()).acos(),
            |_, err| err > tolerance,
        );
        let mut lines = Vec::new();
        for j in (lo / TAU).floor() as i64..=(hi / TAU).ceil() as i64 {
            for sign in [-1., 1.] {
                let mut row = Vec::new();
                'wave: for k in 0..=((end - start) / TAU).ceil() as usize {
                    for p in &samples[..samples.len() - 1] {
                        let u = p.x + k as f64 * TAU;
                        let v = j as f64 * TAU + sign * p.y;
                        budget = budget.checked_sub(1).ok_or(LIMIT)?;
                        row.push(origin + point(u + v, orientation * (v - u)) * (0.5 * unit));
                        if u >= end {
                            break 'wave;
                        }
                    }
                }
                lines.push(LineString(row));
            }
        }
        Ok(MultiLineString(lines))
    }
}
