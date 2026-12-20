//! Preserve the supporting chords of a crossed grid. A second grid
//! line crossing a chord is not an endpoint of that chord.
use super::{EPS, Infill, Line, Move, Rect, Region, Role, dominant_normal, mix, sample_ring};
use crate::{toolpath::plane::box_interval, walls::box_bounds};
use geo::{Coord, Point};
use rstar::{PointDistance, RTreeObject};

pub(super) fn supported(pattern: Infill) -> bool {
    matches!(
        pattern,
        Infill::Grid | Infill::Cubic | Infill::Stars | Infill::Triangles | Infill::QuarterCubic
    )
}

pub(super) struct Anchors {
    outline: Rect,
    center: Vec<Line>,
    pub(super) frame: Vec<Line>,
}

fn add(rows: &mut Vec<Line>, m: &Move, a: f64, b: f64) {
    if a < b {
        let row = Line::new(mix(m.from, m.to, a), mix(m.from, m.to, b));
        if row.dx().abs().max(row.dy().abs()) > EPS {
            rows.push(row);
        }
    }
}

// Rotate one corner of the square into the vertical scan frame. Its
// quarter-turn neighbors give both intersections at the row's X.
fn diagonal_scan(radius: f64, x: f64, (sin, cos): (f64, f64)) -> Line {
    let u = (cos * radius + sin * radius).round();
    let v = (cos * radius - sin * radius).round();
    let (major, minor) = if u.abs() > v.abs() { (u, v) } else { (v, -u) };
    let tilt = minor * major.signum();
    let span = major.abs();
    let rotate = |y: f64| Coord {
        x: (cos * x - sin * y.round()).round(),
        y: (sin * x + cos * y.round()).round(),
    };
    Line::new(
        rotate(tilt + (span - tilt) * (span - x) / (span + tilt)),
        rotate(tilt - (span + tilt) * (span - x) / (span - tilt)),
    )
}

fn clip_square(segment: Line, extent: f64) -> Option<Line> {
    let (lo, hi) = box_interval(segment, Rect::new([-extent, -extent], [extent, extent]));
    // Horizontal intersections round X on the scanline. At a vertical
    // edge the interpolated Y is truncated toward the object origin.
    let point = |t: f64| {
        let p = segment.start + (segment.end - segment.start) * t;
        Coord {
            x: p.x.round(),
            y: if (p.y.abs() - extent).abs() < 1e-6 {
                p.y.round()
            } else {
                p.y.trunc()
            },
        }
    };
    (hi > lo).then(|| Line::new(point(lo), point(hi)))
}

impl Anchors {
    pub(super) fn clip(target: &Region, mask: &Region, moves: &[Move], step: f64) -> Option<Self> {
        let [poly] = target.0.as_slice() else {
            return None;
        };
        let rect = box_bounds(poly.exterior())?;
        if rect.width().min(rect.height()) <= 2. * step {
            return None;
        }
        let delta = Coord { x: step, y: step };
        let core = Rect::new(rect.min() + delta, rect.max() - delta);
        let rim = match mask.0.as_slice() {
            [] => None,
            [rim] if rim.interiors().len() == 1 => Some((
                box_bounds(rim.exterior())?,
                box_bounds(&rim.interiors()[0])?,
            )),
            _ => return None,
        };
        let mut center = Vec::new();
        let mut frame = Vec::new();
        // Keep the direct nearest-line search bounded. Larger jobs use
        // the general polygon clip and spatial index.
        let samples = 2. * (rect.width() + rect.height() + 4. * step).ceil();
        for m in moves.iter().filter(|m| m.extrude && m.role == Role::Sparse) {
            if (center.len() + frame.len()) as f64 * samples > 16_384. {
                return None;
            }
            let line = Line::new(m.from, m.to);
            let (a, b) = box_interval(line, core);
            add(&mut center, m, a, b);
            if let Some((outer, hole)) = rim {
                let (lo, hi) = box_interval(line, outer);
                if lo >= hi {
                    continue;
                }
                let (begin, end) = box_interval(line, hole);
                if begin < end {
                    add(&mut frame, m, lo, begin.min(hi));
                    add(&mut frame, m, end.max(lo), hi);
                } else {
                    add(&mut frame, m, lo, hi);
                }
            }
        }
        Some(Self {
            outline: Rect::new(rect.min() - delta, rect.max() + delta),
            center,
            frame,
        })
    }

    // In a centered diagonal grid the midpoint of a side may be equally
    // close to two short chords. Reconstruct the ends on Orca's integer
    // grid, keeping the original direction and clipping topology.
    pub(super) fn diagonals(&mut self, step: f64, angle: f64, pitch: f64, density: u8) {
        if density == 0
            || angle.rem_euclid(90.) != 45.
            || (self.outline.width() - self.outline.height()).abs() > EPS
        {
            return;
        }
        let center = self.outline.center();
        let radius = (0.5 * self.outline.width() - step) / EPS;
        let outer = (radius + 0.5 * pitch / EPS).floor();
        let inner = (radius - 0.5 * pitch / EPS).round();
        let core = (radius - step / EPS).round();
        if inner < core || core < 1. {
            return;
        }
        let period = 200. * pitch / (EPS * f64::from(density));
        // FillGrid adds the two quarter turns separately in float.
        let base = angle.to_radians() as f32 + std::f32::consts::FRAC_PI_2;
        let sweeps = [base, base + std::f32::consts::FRAC_PI_2].map(|a| f64::from(a).sin_cos());
        for row in &mut self.center {
            let a = row.start - center;
            let b = row.end - center;
            // Keep only intact chords connecting the two edges of a corner.
            if a.x * b.x <= 0.
                || a.y * b.y <= 0.
                || (row.dx().abs() - row.dy().abs()).abs() > EPS
                || (a.x.abs().max(b.x.abs()) / EPS - core).abs() > 1.
                || (a.y.abs().max(b.y.abs()) / EPS - core).abs() > 1.
            {
                continue;
            }
            let offset = (a.x.abs() + a.y.abs()) * std::f64::consts::FRAC_1_SQRT_2 / EPS;
            let k = (offset / period).round();
            if k < 1. || (offset - k * period).abs() > 1. {
                continue;
            }
            let second = (a.x * a.y > 0.) == (angle.rem_euclid(180.) == 45.);
            let scan = diagonal_scan(outer, k * period.floor(), sweeps[usize::from(second)]);
            // First clip at the inset for sparse beads, then at the
            // bridge support boundary. Change only the free coordinate.
            if let Some(line) = clip_square(scan, inner).and_then(|line| clip_square(line, core)) {
                let x = line.start.x.abs().min(line.end.x.abs()) * EPS;
                let y = line.start.y.abs().min(line.end.y.abs()) * EPS;
                for p in [&mut row.start, &mut row.end] {
                    let q = *p - center;
                    if q.x.abs() < q.y.abs() {
                        p.x = center.x + x.copysign(q.x);
                    } else {
                        p.y = center.y + y.copysign(q.y);
                    }
                }
            }
        }
    }

    pub(super) fn normal(&self) -> Option<f64> {
        let mut angles = Vec::new();
        let mut tied = Vec::new();
        let lines = self
            .center
            .iter()
            .chain(&self.frame)
            .map(|row| {
                let bounds = row.envelope();
                let a = (row.dy().atan2(row.dx()).to_degrees() * 1e4).round() as i64;
                (row, bounds, a.rem_euclid(1_800_000))
            })
            .collect::<Vec<_>>();
        if lines.is_empty() {
            return None;
        }
        sample_ring(self.outline.to_polygon().exterior(), true, |p| {
            let p = Point::from(p);
            let mut best = (i64::MAX, i64::MAX);
            tied.clear();
            // The reference visits the nearer bounding box first and
            // only replaces a row on strict improvement. Break endpoint
            // ties the same way, at the resolution of its integer grid.
            for (row, bounds, angle) in &lines {
                let key = (
                    (row.distance_2(&p).sqrt() / EPS).round() as i64,
                    (bounds.distance_2(&p).sqrt() / EPS).round() as i64,
                );
                if key < best {
                    tied.clear();
                    best = key;
                }
                if key == best {
                    tied.push(*angle);
                }
            }
            // At a junction shared by several anchors retain the
            // distinct directions. A single unresolved pair follows
            // ascending orientation, except for an orthogonal grid
            // where the other supports can decide between its axes.
            tied.sort_unstable();
            let pair = matches!(tied.as_slice(), [a, b] if b - a != 900_000);
            tied.dedup();
            if lines.len() == 2 || pair {
                tied.truncate(1);
            }
            angles.extend(tied.iter().map(|&a| a as f64 / 1e4));
            Some(())
        })?;
        dominant_normal(angles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{MultiPolygon, Polygon};

    #[test]
    fn crossing_rows_keep_their_full_span_and_skip_the_frame_walls() {
        let square = |r: f64| Rect::new([-r, -r], [r, r]).to_polygon().exterior().clone();
        let mask = MultiPolygon(vec![Polygon::new(square(3.), vec![square(2.5)])]);
        let island = MultiPolygon(vec![Polygon::new(square(1.4), vec![])]);
        let mut x = Move::transit([-4., 0.], [4., 0.], Role::Sparse);
        let mut y = Move::transit([0., -4.], [0., 4.], Role::Sparse);
        let travel = x;
        x.extrude = true;
        y.extrude = true;
        let anchors = Anchors::clip(&island, &mask, &[x, travel, y], 0.4).unwrap();
        assert_eq!(anchors.center.len(), 2);
        assert_eq!(anchors.frame.len(), 4);
        for row in &anchors.center {
            assert!((row.dx().hypot(row.dy()) - 2.).abs() < EPS);
        }
        for row in &anchors.frame {
            assert!((row.dx().hypot(row.dy()) - 0.5).abs() < EPS);
        }
        let other = Anchors::clip(&island, &mask, &[y, x], 0.4).unwrap();
        assert_eq!(anchors.normal(), other.normal());
    }
}
