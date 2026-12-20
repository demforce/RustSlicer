//! Sample the two inside turns of an orthogonal T from the medial
//! parabola and the bisector between its corners.
use super::{Point2, WallSettings, length};

pub(super) struct Tee {
    first: usize,
    angles: Vec<f64>,
}

impl Tee {
    pub(super) fn find(points: &[Point2], radius: f64) -> Option<Self> {
        if points.len() != 9 {
            return None;
        }
        let p = |i: usize| points[i % 8];
        let mut turns = Vec::new();
        for i in 0..8 {
            let (a, b, c) = (p(i + 7), p(i), p(i + 1));
            let (u, v) = (b[0] - a[0], b[1] - a[1]);
            let (s, t) = (c[0] - b[0], c[1] - b[1]);
            let cross = u * t - v * s;
            if (u * s + v * t).abs() > 1e-5 * cross.abs() {
                return None;
            }
            if cross < 0. {
                turns.push(i);
            }
        }
        let [a, b] = turns[..] else { return None };
        let first = match b - a {
            3 => a,
            5 => b,
            _ => return None,
        };
        let span = length(p(first), p(first + 3)) + 2. * radius;
        let depth = length(p(first + 6), p(first + 7)) + 2. * radius;
        let half = span * 0.5;
        if half >= depth
            || length(p(first), p(first + 7)).min(length(p(first + 3), p(first + 4))) <= radius
        {
            return None;
        }
        // The parabola with focus at a shoulder and directrix on the
        // opposite edge ends on the stem bisector. Its polar angle is
        // twice the half-angle obtained from the projected distance.
        let step = 0.8;
        let count = (half / step).round().max(1.) as usize;
        let rise = (depth * depth - half * half) / (2. * depth);
        let divisions = ((rise / step).round() as usize).div_ceil(2).max(1) * 2;
        if count + divisions > 128 {
            return None;
        }
        let mut angles: Vec<_> = (1..=count)
            .map(|i| 2. * (half * i as f64 / (count as f64 * depth)).atan())
            .collect();
        for i in (0..divisions).rev() {
            angles.push(half.atan2(rise * i as f64 / divisions as f64));
        }
        Some(Self { first, angles })
    }

    pub(super) fn samples(
        &self,
        index: usize,
        radius: f64,
        opts: WallSettings,
    ) -> Option<(f64, Vec<f64>)> {
        let tolerance = opts.wall_maximum_deviation;
        let reverse = index == self.first;
        let mut angles = self.angles.clone();
        let quadrant = std::f64::consts::FRAC_PI_2;
        // The transition boundary is a separate sample on the parabola.
        let mark = 2.
            * (opts.wall_transition_angle.to_radians() * 0.5)
                .atan()
                .atan();
        if mark > 0. && mark < angles[0] {
            angles.insert(0, mark);
        }
        angles.insert(0, 0.);
        if reverse {
            angles.reverse();
        }
        let mut kept = vec![angles[0]];
        for i in 1..angles.len() - 1 {
            let a = *kept.last()?;
            let (b, c) = (angles[i], angles[i + 1]);
            // Maximum sagitta over the entire merged chord.
            if radius * (1. - ((c - a) * 0.5).cos()) > tolerance
                || 2. * radius * ((b - a).abs() * 0.5).sin() >= opts.wall_maximum_resolution
            {
                kept.push(b);
            }
        }
        kept.push(*angles.last()?);
        if kept
            .windows(2)
            .any(|p| radius * (1. - ((p[1] - p[0]) * 0.5).cos()) > tolerance)
        {
            return None;
        }
        if reverse {
            kept.reverse();
        } else {
            for a in &mut kept {
                *a = quadrant - *a;
            }
            kept.reverse();
        }
        kept.remove(0);
        kept.pop();
        let mut shift = 0.;
        // Meet the long straight side on its tangent rather than leaving
        // a short stub. The new corner must stay inside the error band.
        if reverse && kept.len() >= 2 && kept[0] == mark {
            let x = radius * (mark.sin() - (1. - mark.cos()) / ((mark + kept[1]) * 0.5).tan());
            if x > 0. && x.hypot(radius) - radius <= tolerance {
                shift = x;
                kept.remove(0);
            }
        }
        Some((shift, kept))
    }
}
