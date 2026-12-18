//! Propagate the lift of external beads through the closest previous wall.
//! Distances are measured between centerlines. The previous material mask
//! distinguishes a growing edge from one stepping inwards.
use super::{Band, Edge, Mask, Point2, State, length, mix};
use crate::{job::MAX_MOVES, medial::Track};
use geo::{Line, Point};
use rstar::{PointDistance, RTree};

fn lift(d: f64, turn: f64, h: f64, w: f64, parent: f64) -> f64 {
    let mut z = if d.abs() < 3. * w {
        (parent - 0.75 * h).max(0.)
    } else {
        0.
    };
    if d > 0.2 * w && d < 1.1 * w {
        z += 0.25 * (d - h).max(0.);
        if turn > 0.01 {
            z += (d * d - w * w / (100. * turn)).max(0.).sqrt();
        }
        z = z.min(10. * h);
    }
    z
}

// Sample the two arms by arc length. Looking up the end of each arm
// avoids quadratic walks over densely tessellated corners.
fn curvature(points: &[Point2]) -> Vec<f64> {
    let mut arc = Vec::with_capacity(points.len());
    arc.push(0.);
    for pair in points.windows(2) {
        arc.push(arc.last().unwrap() + length(pair[0], pair[1]));
    }
    let total = *arc.last().unwrap();
    if total < 1e-6 {
        return vec![0.; points.len()];
    }
    let closed = points.first() == points.last();
    let at = |s: f64| {
        let s = if closed {
            s.rem_euclid(total)
        } else {
            s.clamp(0., total)
        };
        let i = arc.partition_point(|&v| v <= s);
        if i == arc.len() {
            return points[i - 1];
        }
        mix(
            points[i - 1],
            points[i],
            (s - arc[i - 1]) / (arc[i] - arc[i - 1]),
        )
    };
    points
        .iter()
        .zip(arc.iter())
        .map(|(&[x, y], &s)| {
            let mut strongest = 0_f64;
            for span in [3., 9., 16.] {
                let [ax, ay] = at(s - 0.5 * span);
                let [bx, by] = at(s + 0.5 * span);
                let (u, v, r, t) = (x - ax, y - ay, bx - x, by - y);
                if u.hypot(v) < 1e-8 || r.hypot(t) < 1e-8 {
                    continue;
                }
                let k = (u * t - v * r).atan2(u * r + v * t) / span;
                if k.abs() > strongest.abs() {
                    strongest = k;
                }
            }
            strongest
        })
        .collect()
}

fn vertices(track: &Track, width: f64, budget: usize) -> Result<Vec<Point2>, String> {
    let mut points = vec![track.points[0]];
    for p in track.points.windows(2) {
        let len = length(p[0], p[1]);
        let mut distance = 16.;
        while distance < len - 0.25 * width {
            if points.len() > budget {
                return Err(super::super::LIMIT.into());
            }
            points.push(mix(p[0], p[1], distance / len));
            distance += 16.;
        }
        if points.len() > budget {
            return Err(super::super::LIMIT.into());
        }
        points.push(p[1]);
    }
    Ok(points)
}

impl State {
    pub(super) fn predict(
        &mut self,
        band: &Band,
        boundary: Option<&Mask>,
        nominal: f64,
        detect: bool,
    ) -> Result<(), String> {
        let opts = band.section.options;
        let width = opts.outer_width.unwrap_or(nominal);
        let mut edges = Vec::new();
        self.raised = false;
        for track in band.section.walls.first().into_iter().flatten() {
            let mut points = vertices(track, width, MAX_MOVES - edges.len())?;
            if points.len() > MAX_MOVES - edges.len() {
                return Err(super::super::LIMIT.into());
            }
            if track.closed()
                && let Some(i) = crate::walls::rectangular_start(&points, opts.generator)
            {
                points.pop();
                points.rotate_left(i);
                points.push(points[0]);
            }
            let mut turns = curvature(&points);
            // Both ends of a closed wall represent the same turn. Attribute
            // it to the leading sample, retaining the integrated curvature.
            if track.closed() {
                turns[0] *= 2.;
                *turns.last_mut().unwrap() = 0.;
            }
            // Include the point sample before the first span. At a growing
            // convex corner it can project farther than either span midpoint.
            points.insert(0, points[0]);
            turns.insert(0, turns[0]);
            for (p, k) in points.windows(2).zip(turns.windows(2)) {
                let mid = mix(p[0], p[1], 0.5);
                let mut z = 0.;
                if let Some(mask) = boundary {
                    let distance = mask.signed_distance(mid);
                    // A completely unsupported span is printed as a bridge,
                    // not an edge that can transmit the previous lift.
                    if distance > 0.5 * opts.nozzle && detect {
                        continue;
                    }
                    let q = Point::from(mid);
                    if let Some(prev) = self.previous.nearest_neighbor(&q) {
                        let mut d = prev.distance_2(&q).sqrt();
                        let parent = if p[0] == p[1] {
                            // Equal distances to a vertex and both incident
                            // edges are common. Carry the vertex history.
                            self.previous
                                .nearest_neighbor_iter(&q)
                                .take_while(|e| e.distance_2(&q) <= d * d + 1e-10)
                                .find(|e| e.geom().start == e.geom().end)
                                .unwrap_or(prev)
                                .data
                        } else {
                            prev.data
                        };
                        if distance < -0.5 * width {
                            d = -d;
                        }
                        z = lift(d, 0.5 * (k[0] + k[1]), band.thickness, width, parent);
                    }
                }
                self.raised |= z > 0.1;
                edges.push(Edge::new(Line::new(p[0], p[1]), z));
            }
        }
        self.previous = RTree::bulk_load(edges);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_growing_convex_wall_increases_lift_from_tension() {
        let base = lift(0.28, 0., 0.2, 0.4, 0.);
        assert!((base - 0.02).abs() < 1e-9);
        assert_eq!(lift(0.28, -0.5, 0.2, 0.4, 0.), base);
        assert!(lift(0.28, 0.5, 0.2, 0.4, 0.) > base);
        assert_eq!(lift(0.28, 0.5, 0.2, 0.4, 2.), 2.);
        assert!((lift(-0.28, 0.5, 0.2, 0.4, 1.) - 0.85).abs() < 1e-9);
        assert_eq!(lift(1.3, 0.5, 0.2, 0.4, 1.), 0.);
        assert_eq!(curvature(&[[0., 0.]; 3]), [0.; 3]);
    }
}
