//! A straight rib between two rectangular bodies, or with a free tip.
//! Work in the current perimeter's frame so rotations and deeper offsets
//! use the same test. The next offset must not enter a consumed rib.
use super::{Point2, Region, Track, inset, length, mix, rectangle, slot_line};
use geo::{LineString, MultiPolygon, Polygon};

pub(super) struct Branch {
    // Start at the first inside corner, pointing along the rib.
    points: Vec<Point2>,
    pub span: f64,
}

impl Branch {
    pub fn find(outline: &LineString, width: f64) -> Option<Self> {
        if !(9..=49).contains(&outline.0.len()) {
            return None;
        }
        // A very short edge can be below the section grid but above
        // the angular tolerance. Remove those stubs before measuring.
        let mut outline = outline.clone();
        crate::dimensions::clean_ring(&mut outline);
        // A miter can keep collinear tangent points on either side of
        // the corner, including at the seam. Classify turns cyclically
        // before counting corners, without changing the source outline.
        let ring = &outline.0[..outline.0.len() - 1];
        let mut points = Vec::with_capacity(12);
        let mut turns = vec![];
        for (i, &b) in ring.iter().enumerate() {
            let a = ring[(i + ring.len() - 1) % ring.len()];
            let c = ring[(i + 1) % ring.len()];
            let (x, y) = (b.x - a.x, b.y - a.y);
            let (u, v) = (c.x - b.x, c.y - b.y);
            let cross = x * v - y * u;
            let dot = x * u + y * v;
            if dot > 0. && cross.abs() <= 1e-5 * dot {
                continue;
            }
            if cross.abs() < 1e-8 || dot.abs() > 1e-5 * cross.abs() || points.len() == 12 {
                return None;
            }
            if cross < 0. {
                turns.push(points.len());
            }
            points.push([b.x, b.y]);
        }
        let n = points.len();
        if !matches!(n, 8 | 12) {
            return None;
        }
        let first = turns.iter().copied().find(|&i| {
            let inside = |j| turns.contains(&((i + j) % n));
            if n == 8 {
                turns.len() == 2 && inside(3)
            } else {
                turns.len() == 4 && inside(1) && inside(6) && inside(7)
            }
        })?;
        points.rotate_left(first);
        let last = n - 5;
        let span = length(points[0], points[last]);
        // Both shoulders must be coincident along the axis. Reject a
        // stepped or skewed neck, and bars that need their own medial line.
        let run = length(points[0], points[1]);
        if run < 2. * width
            || (length(points[1], points[last - 1]) - span).abs() > 2e-5
            || (length(points[last], points[last - 1]) - run).abs() > 2e-5
        {
            return None;
        }
        let branch = Self { points, span };
        for bar in branch.bars() {
            if !rectangle(&bar) || length(bar[0], bar[1]).min(length(bar[1], bar[2])) <= 2. * width
            {
                return None;
            }
        }
        Some(branch)
    }

    fn bars(&self) -> impl Iterator<Item = Vec<Point2>> + '_ {
        let p = &self.points;
        std::iter::once(p.len() - 4)
            .chain((p.len() == 12).then_some(2))
            .map(|start| {
                let mut corners = p[start..start + 4].to_vec();
                corners.push(corners[0]);
                corners
            })
    }

    pub fn bodies(&self) -> Region {
        MultiPolygon(
            self.bars()
                .map(|p| Polygon::new(p.into(), vec![]))
                .collect(),
        )
    }

    pub fn core(&self, distance: f64) -> Region {
        inset(&self.bodies(), distance)
    }

    // Use the two shoulder midpoints directly. A Voronoi sweep of a
    // rotated strip can create short spurs at its clipped end.
    pub fn single(&self, bead: f64) -> Track {
        let p = &self.points;
        let j = p.len() - 5;
        let a = mix(p[0], p[j], 0.5);
        let b = mix(p[1], p[j - 1], 0.5);
        let end = if j == 3 {
            mix(b, a, 0.5 * self.span / length(a, b))
        } else {
            b
        };
        Track::uniform(vec![a, end], bead)
    }

    pub fn gap(&self, spacing: f64, correction: f64, minimum: f64) -> Option<Track> {
        let p = &self.points;
        let j = p.len() - 5;
        let a = mix(p[0], p[j], 0.5);
        let b = mix(p[1], p[j - 1], 0.5);
        // A free cap consumes half a spacing. At a junction the gap
        // instead reaches half a spacing into the bar.
        let trim = 0.5 * spacing / length(a, b);
        let end = if j == 3 { trim } else { -trim };
        slot_line(
            mix(a, b, -trim),
            mix(b, a, end),
            0.,
            self.span - spacing,
            correction,
            minimum,
        )
    }

    pub fn pair(&self, width: f64, bead: f64, radius: f64, tolerance: f64) -> Option<Track> {
        let p = &self.points;
        let last = p.len() - 5;
        let delta = 0.5 * (bead - width);
        let mut result = Track::uniform(vec![*p.last()?], width);
        let step = 2. * (1. - tolerance / radius).clamp(0., 1.).acos();
        // Once the center shift exceeds the chord tolerance, use the
        // straight width transition between the two tangent points.
        let steps = if delta > tolerance && radius < width * 0.5 {
            1
        } else {
            (std::f64::consts::FRAC_PI_2 / step).ceil() as usize
        };
        for i in 0..p.len() {
            let prev = p[(i + p.len() - 1) % p.len()];
            let next = p[(i + 1) % p.len()];
            let q = p[i];
            if last == 3 && (i == 1 || i == 2) {
                let (side, cap) = if i == 1 { (prev, next) } else { (next, prev) };
                let a = mix(q, side, delta / length(q, side));
                let b = mix(q, cap, delta / length(q, cap));
                result.ramp([a[0] + b[0] - q[0], a[1] + b[1] - q[1]], bead, bead);
            } else if [0, 1, last - 1, last].contains(&i) {
                // Both wall centers move inwards by half the width change.
                // Blend the offset along the arc about the reentrant corner.
                let incoming = if i == 1 || i == last { bead } else { width };
                let outgoing = if i == 1 || i == last { width } else { bead };
                let unit = |v: Point2| [(v[0] - q[0]) / length(q, v), (v[1] - q[1]) / length(q, v)];
                if length(q, prev).min(length(q, next)) <= radius {
                    return None;
                }
                let (a, b) = (unit(prev), unit(next));
                let mut from = incoming;
                for k in 0..=steps {
                    let t = k as f64 / steps as f64;
                    let to = incoming + (outgoing - incoming) * t;
                    let (s, c) = (t * std::f64::consts::FRAC_PI_2).sin_cos();
                    let reach = radius + 0.5 * (to - width);
                    let point = std::array::from_fn(|j| {
                        q[j] + radius * (a[j] + b[j]) - reach * (a[j] * s + b[j] * c)
                    });
                    result.ramp(point, from, to);
                    from = to;
                }
            } else {
                result.ramp(q, width, width);
            }
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collinear_shoulder_samples_do_not_change_a_rotated_link() {
        let points = [
            (0., 0.),
            (4., 0.),
            (4., 2.),
            (4.2, 2.),
            (16., 2.),
            (16., 0.),
            (20., 0.),
            (20., 6.),
            (16., 6.),
            (16., 2.46),
            (4., 2.46),
            (4., 6.),
            (0., 6.),
        ];
        let (s, c) = 30_f64.to_radians().sin_cos();
        let mut ring: Vec<_> = points
            .into_iter()
            .map(|(x, y)| [c * x - s * y, s * x + c * y])
            .collect();
        for _ in 0..ring.len() {
            let mut closed = ring.clone();
            closed.push(closed[0]);
            let link = Branch::find(&closed.into(), 0.4).unwrap();
            let gap = link.gap(0.4, 0.043, 0.).unwrap();
            assert!((gap.length() - 12.4).abs() < 1e-6);
            assert!((gap.widths[0] - 0.103).abs() < 1e-6);
            ring.rotate_left(1);
        }
    }
}
