//! Grow compatible seam strings in both directions from the least exposed
//! corners. Fit in physical Z, so a short layer or a raft doesn't change
//! the smoothing radius. Keep sharp corners locked to their vertices.
use super::{Band, Ring, Seam, Start, Track, length, mix, penalty};
use crate::slice::Point2;
use rstar::Envelope;
use rstar::{RTree, primitives::GeomWithData};
use std::collections::VecDeque;

type Index = RTree<GeomWithData<Point2, (usize, usize)>>;

#[derive(Clone, Copy)]
struct Site {
    z: usize,
    ring: usize,
    vertex: usize,
}

impl Site {
    fn point(self, layers: &[Vec<Ring>]) -> Point2 {
        layers[self.z][self.ring].path.points[self.vertex]
    }
}

fn extend(
    seed: Site,
    forward: bool,
    layers: &[Vec<Ring>],
    indices: &[Index],
    limit: f64,
    result: &mut Vec<Site>,
) {
    let mut site = seed;
    let hole = layers[seed.z][seed.ring].hole;
    while let Some(z) = site
        .z
        .checked_add_signed(if forward { 1 } else { -1 })
        .filter(|&z| z < layers.len())
    {
        let ring = &layers[site.z][site.ring];
        let radius = 4. * ring.path.widths[site.vertex];
        let t = ring.candidates[site.vertex].tangent;
        let p = site.point(layers);
        // On an isolated, repeated hub the corresponding vertex is the
        // nearest point. If it is too exposed, SeamPlacer tries the best
        // nearby candidate. Four-contact loops may match open paths
        // instead, so keep their tangent and branch checks below.
        if ring.junction.is_some()
            && ring.candidates.len() > 4
            && let [next] = layers[z].as_slice()
            && next.junction.is_some()
            && next.start.is_none()
            && ring.path.points == next.path.points
        {
            let vertex =
                if next.candidates[site.vertex].cost < next.candidates[next.best].cost + limit {
                    site.vertex
                } else {
                    next.best
                };
            if length(p, next.path.points[vertex]) <= radius {
                site = Site { z, ring: 0, vertex };
                result.push(site);
                continue;
            }
        }
        let Some((_, _, ring, vertex)) = indices[z]
            .locate_within_distance(p, radius * radius)
            .filter_map(|item| {
                let (r, i) = item.data;
                let candidate = &layers[z][r];
                let score = candidate.candidates[i].cost;
                let other = candidate.candidates[i].tangent;
                // A terminating island must not steal the seam of a
                // nearby, still-continuing island across a narrow slot.
                (candidate.hole == hole
                    && ring.bounds.intersects(&candidate.bounds)
                    && t[0] * other[0] + t[1] * other[1] > 0.
                    && candidate.start.is_none()
                    && score <= candidate.candidates[candidate.best].cost + limit)
                    .then(|| (length(p, candidate.path.points[i]), score, r, i))
            })
            .min_by(|a, b| a.partial_cmp(b).unwrap())
        else {
            break;
        };
        site = Site { z, ring, vertex };
        result.push(site);
    }
}

pub(super) const SHARP: f64 = 55_f64.to_radians();

fn smooth(
    sites: &[Site],
    layers: &[Vec<Ring>],
    bands: &VecDeque<Band>,
    mode: Seam,
) -> Option<Vec<Point2>> {
    use super::spline::{Observation, fit};
    let angle = |s: Site| layers[s.z][s.ring].candidates[s.vertex].turn;
    if sites.iter().all(|&s| angle(s).abs() >= SHARP) {
        return None;
    }
    let points = sites
        .iter()
        .map(|&s| {
            let layer = &bands[s.z];
            Observation {
                z: layer.top - 0.5 * layer.thickness,
                point: s.point(layers),
                weight: 1. / (0.1 + penalty(angle(s))),
            }
        })
        .collect::<Vec<_>>();
    // Oscillation between adjacent facets should not buy more spline
    // segments. Discount a bend sharper than twice the local wall turn.
    let mut distance = 0.;
    let mut prev = [0.; 3];
    let mut last_length = 0.;
    for (i, pair) in points.windows(2).enumerate() {
        let a = &pair[0];
        let b = &pair[1];
        let d = [b.point[0] - a.point[0], b.point[1] - a.point[1], b.z - a.z];
        let len = length(a.point, b.point).hypot(d[2]);
        let dir = d.map(|x| x / len);
        let dot = dir.iter().zip(prev).map(|(x, y)| x * y).sum::<f64>();
        if i > 0 && dot.clamp(-1., 1.).acos() > 2. * angle(sites[i]).abs() {
            distance -= 1.8 * last_length;
        }
        distance += len;
        prev = dir;
        last_length = len;
    }
    if mode == Seam::Back {
        distance *= 0.3;
    }
    fit(&points, (distance / 4.) as usize)
}

fn place(site: Site, layers: &[Vec<Ring>], fitted: Option<Point2>) -> Start {
    let ring = &layers[site.z][site.ring];
    let turn = ring.candidates[site.vertex].turn.abs();
    let Some(line) = fitted.filter(|_| turn < SHARP) else {
        return Start::vertex(ring.path, site.vertex);
    };
    let point = site.point(layers);
    let target = mix(line, point, (turn / SHARP).powi(3));
    project_local(ring.path, site.vertex, target)
}

// Interpolate unit tangents along a chord, then solve for the point
// whose normal passes through the spline target. A projection onto the
// straight chord alone can jump at a vertex as the target moves.
fn tangent(path: &Track, i: usize) -> Point2 {
    let n = path.widths.len();
    let unit = |v: Point2| {
        let d = v[0].hypot(v[1]);
        if d > 1e-12 { v.map(|x| x / d) } else { [0.; 2] }
    };
    let before = unit(sub(path.points[i], path.points[(i + n - 1) % n]));
    let after = unit(sub(path.points[(i + 1) % n], path.points[i]));
    unit([before[0] + after[0], before[1] + after[1]])
}

fn sub(a: Point2, b: Point2) -> Point2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: Point2, b: Point2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn roots(d: Point2, offset: Point2, a: Point2, b: Point2) -> [f64; 2] {
    let delta = sub(b, a);
    let quadratic = dot(d, delta);
    let linear = dot(d, a) - dot(offset, delta);
    let constant = -dot(offset, a);
    if quadratic.abs() < 1e-12 {
        let t = if linear.abs() >= 1e-12 {
            -constant / linear
        } else if constant.abs() < 1e-12 {
            (dot(d, offset) / dot(d, d)).clamp(0., 1.)
        } else {
            -1.
        };
        return [t, -1.];
    }
    let disc = linear * linear - 4. * quadratic * constant;
    if disc < 0. {
        return [-1.; 2];
    }
    let q = -0.5 * (linear + disc.sqrt().copysign(linear));
    if q == 0. {
        [0., -1.]
    } else {
        [q / quadratic, constant / q]
    }
}

// Limit the search by arc length in both directions. A spatially close
// segment on the far side of a thin neck must not steal the seam.
fn project_local(path: &Track, vertex: usize, target: Point2) -> Start {
    let n = path.widths.len();
    let mut best = Start::vertex(path, vertex);
    let mut error = f64::INFINITY;
    for step in [1, n - 1] {
        let mut i = vertex;
        let mut reach = 4. * path.widths[i];
        let mut a = tangent(path, i);
        for _ in 0..n {
            let j = (i + step) % n;
            let (p, q) = (path.points[i], path.points[j]);
            let len = length(p, q);
            let b = tangent(path, j);
            if len > 0. {
                let d = sub(q, p);
                let offset = sub(target, p);
                let turns = if a == [0.; 2] || b == [0.; 2] {
                    [dot(d, offset) / dot(d, d), -1.]
                } else {
                    roots(d, offset, a, b)
                };
                for t in turns {
                    if (0. ..=1.).contains(&t) && t * len <= reach {
                        let hit = mix(p, q, t);
                        let distance = length(hit, target);
                        if distance < error {
                            error = distance;
                            best = Start::on_edge(path, if step == 1 { i } else { j }, hit);
                        }
                    }
                }
            }
            reach -= len;
            if reach <= 0. {
                break;
            }
            i = j;
            a = b;
        }
    }
    best
}

pub(super) fn align(
    layers: &mut [Vec<Ring>],
    bands: &VecDeque<Band>,
    mode: Seam,
    twisted: bool,
    thin_frame: bool,
) {
    if layers.len() < 6 {
        return;
    }
    let limit = if mode == Seam::Back { 1.5 } else { 0.3 };
    let mut seeds = Vec::new();
    let mut indices = Vec::new();
    for (z, rings) in layers.iter().enumerate() {
        let mut vertices = Vec::new();
        for (r, ring) in rings.iter().enumerate() {
            let best = ring.candidates[ring.best].cost;
            seeds.push((
                best + ring.seed_overhang,
                Site {
                    z,
                    ring: r,
                    vertex: ring.best,
                },
            ));
            for (i, candidate) in ring.candidates.iter().enumerate() {
                if candidate.cost <= best + limit {
                    vertices.push(GeomWithData::new(ring.path.points[i], (r, i)));
                }
            }
        }
        indices.push(RTree::bulk_load(vertices));
    }
    seeds.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut sites = Vec::new();
    let mut alternative = Vec::new();
    for (_, seed) in seeds {
        if layers[seed.z][seed.ring].start.is_some() {
            continue;
        }
        let trace = |start, result: &mut Vec<Site>| {
            result.clear();
            extend(start, false, layers, &indices, limit, result);
            result.reverse();
            result.push(start);
            extend(start, true, layers, &indices, limit, result);
        };
        trace(seed, &mut sites);
        // A single medial wall has no second loop to hide a seam.
        // Another preferred corner within a partial string can continue
        // through more layers. Sample up to twenty alternative seeds.
        if thin_frame && sites.len() < layers.len() {
            let step = 1 + sites.len() / 20;
            let mut k = 0;
            while k < sites.len() && sites.len() < layers.len() && k < 20 * step {
                let Site { z, ring, .. } = sites[k];
                let vertex = layers[z][ring].best;
                if vertex != sites[k].vertex {
                    trace(Site { z, ring, vertex }, &mut alternative);
                    if alternative.len() > sites.len() {
                        std::mem::swap(&mut sites, &mut alternative);
                    }
                }
                k += step;
            }
        }
        if sites.len() >= 6 {
            let fitted = smooth(&sites, layers, bands, mode);
            for (i, site) in sites.iter().enumerate() {
                let start = place(*site, layers, fitted.as_ref().map(|p| p[i]));
                layers[site.z][site.ring].start = Some(start);
            }
        }
    }

    // A short remnant of a seam string can have one noisy sample on
    // the opposite side of a junction. Bridge it only between identical
    // cuts and within the same tolerance as a normal continuation.
    for z in 1..layers.len() - 1 {
        let ([a], [b], [c]) = (
            layers[z - 1].as_slice(),
            layers[z].as_slice(),
            layers[z + 1].as_slice(),
        ) else {
            continue;
        };
        if b.junction.is_none()
            || b.start.is_some()
            || a.path.points != b.path.points
            || b.path.points != c.path.points
        {
            continue;
        }
        let at = a.chosen();
        if at.point == c.chosen().point
            && at.point == b.path.points[at.edge]
            && length(at.point, b.chosen().point) > b.path.widths[b.best] * 0.25
            && b.candidates[at.edge].cost <= b.candidates[b.best].cost + limit
        {
            layers[z][0].best = at.edge;
        }
    }

    // Repeated orientations of a twisted bore must use exactly the same
    // cut and end gap. Keep the first fitted split for each orientation.
    if twisted {
        for z in 5..layers.len() {
            let (before, after) = layers.split_at_mut(z);
            for (prev, ring) in before[z - 5].iter().zip(&mut after[0]) {
                if ring.hole && prev.path.points == ring.path.points {
                    ring.start = Some(
                        prev.start
                            .unwrap_or_else(|| Start::vertex(prev.path, prev.best)),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_normal_projection_is_continuous_across_a_facet_joint() {
        let path = Track::uniform(vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]], 0.4);
        // Vertex normals point away from the center. A radial line from
        // there through (0.8, 0.3) intersects the right edge at y = 1/6.
        let hit = project_local(&path, 1, [0.8, 0.3]);
        assert_eq!(hit.edge, 1);
        assert!(length(hit.point, [1., 1. / 6.]) < 1e-10);
        let hit = project_local(&path, 1, [0.8, 0.2]);
        assert_eq!(hit.point, [1., 0.]);
    }

    #[test]
    fn a_candidate_cannot_jump_across_a_thin_neck() {
        let path = Track::uniform(
            vec![
                [0., 0.],
                [5., 0.],
                [10., 0.],
                [10., 0.4],
                [5., 0.4],
                [0., 0.4],
                [0., 0.],
            ],
            0.4,
        );
        let hit = project_local(&path, 1, [5., 0.37]);
        assert_eq!(hit.point, [5., 0.]);
    }
}
