//! Where the plane misses the paint contour, test wall samples against
//! the actual 3D surface. A nearby stroke on a different wall must not
//! replace exact paint boundaries already present on a loop.
use super::{EPS, Paint, Perimeter, Point, Priority, Triangle, Zone};
use crate::toolpath::seams::{cross, dot, sub};
use rstar::{AABB, PointDistance, primitives::Line};

fn touches(t: &Triangle, p: Point, r2: f64) -> bool {
    let [a, b, c] = *t;
    let n = cross(sub(b, a), sub(c, a));
    let norm = dot(n, n);
    if norm <= 0. || dot(n, sub(p, a)).powi(2) > r2 * norm {
        return false;
    }
    let mut interior = true;
    for (x, y) in [(a, b), (b, c), (c, a)] {
        if dot(n, cross(sub(y, x), sub(p, x))) < 0. {
            interior = false;
            if Line::new(x, y).distance_2(&p) <= r2 {
                return true;
            }
        }
    }
    interior
}

impl Paint<'_> {
    fn close(&self, point: Point, radius: f64, rank: Priority) -> bool {
        let r2 = radius * radius;
        self.tree.locate_within_distance(point, r2).any(|facet| {
            let (idx, color) = facet.data;
            color == rank && touches(self.triangle(idx), point, r2)
        })
    }

    pub(super) fn nearby(
        &self,
        ring: &Perimeter,
        z: f64,
        area: AABB<Point>,
        reach: f64,
        arcs: &mut Vec<Zone>,
    ) {
        let [a, b, _] = area.lower();
        let [u, v, _] = area.upper();
        let bounds = AABB::from_corners([a, b, z - reach], [u, v, z + reach]);
        let hole = ring.path.is_hole();
        let step = super::super::STEP.max(ring.total / 65536.);
        for (rank, used) in [
            (Priority::Enforced, self.has_green),
            (Priority::Blocked, self.has_red),
        ] {
            if !used
                || arcs
                    .iter()
                    .any(|arc| arc.rank == rank && arc.hi - arc.lo > EPS)
                || !self
                    .tree
                    .locate_in_envelope_intersecting(&bounds)
                    .any(|f| f.data.1 == rank)
            {
                continue;
            }
            let begin = arcs.len();
            let mut first = None;
            let mut last = 0.;
            for (edge, &d) in ring.distances.iter().enumerate() {
                let end = ring.distances.get(edge + 1).copied().unwrap_or(ring.total);
                let count = ((end - d - EPS) / step).ceil().max(1.) as usize;
                for i in 0..count {
                    // Generate the same CCW steps on a clockwise bore,
                    // while visiting them in ascending arc order.
                    let at = if hole && i > 0 {
                        end - (count - i) as f64 * step
                    } else {
                        d + i as f64 * step
                    };
                    let [x, y] = ring.at(at).point;
                    let p = [x - self.offset[0], y - self.offset[1], z];
                    if self.close(p, ring.path.widths[edge], rank) {
                        first.get_or_insert(at);
                        last = at;
                    } else if let Some(lo) = first.take() {
                        arcs.push(Zone {
                            lo,
                            hi: last,
                            rank,
                            sampled: true,
                        });
                    }
                }
            }
            if let Some(lo) = first {
                if lo == 0. || arcs.get(begin).is_some_and(|arc| arc.lo == 0.) {
                    last = ring.total;
                }
                arcs.push(Zone {
                    lo,
                    hi: last,
                    rank,
                    sampled: true,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reach_includes_face_edges_and_corners() {
        let t = [[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]];
        for (p, hit) in [
            ([0.3, 0.2, 0.3], true),
            ([0.3, 0.4, 0.3], false),
            ([0.6, 0.1, 0.6], true),
            ([0.8, 0.1, 0.8], false),
            ([-0.1, 0.1, -0.1], true),
            ([-0.2, 0.1, -0.2], false),
        ] {
            assert_eq!(touches(&t, p, 0.25 * 0.25), hit);
        }
    }
}
