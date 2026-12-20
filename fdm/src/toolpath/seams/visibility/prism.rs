//! Vertical walls often have the same flank on many layers. For each
//! azimuth, project the triangles once and test only the rays that can
//! reach them. The 3D ray test still decides each individual hit.
use super::{Flank, Node, Point, Point2, Ray, Scene, Triangle, along, rear_bias};

struct Query {
    flank: Flank,
    index: usize,
    blocked: u32,
}

impl Query {
    fn key(&self) -> [u64; 4] {
        let Flank {
            origin: [x, y, _],
            normal: [a, b, _],
        } = self.flank;
        [x, y, a, b].map(f64::to_bits)
    }
}

// The five elevations share a horizontal direction up to roundoff.
// Pad the projection bounds, including for rays grazing an edge.
const MARGIN: f64 = 1e-6;

fn projected(face: Triangle, origin: Point, dir: Point) -> Option<(f64, f64)> {
    let mut above = true;
    let mut below = true;
    let mut near = f64::INFINITY;
    let mut far = f64::NEG_INFINITY;
    for [x, y, _] in face {
        let (dx, dy) = (x - origin[0], y - origin[1]);
        let side = dx * dir[1] - dy * dir[0];
        above &= side > MARGIN;
        below &= side < -MARGIN;
        let distance = dx * dir[0] + dy * dir[1];
        near = near.min(distance);
        far = far.max(distance);
    }
    (!above && !below && far >= -MARGIN).then_some((near.max(0.), far.max(0.)))
}

fn leaves<'a>(node: &'a Node, out: &mut Vec<&'a Node>) {
    if let Some(children) = &node.children {
        for child in children.iter() {
            leaves(child, out);
        }
    } else {
        out.push(node);
    }
}

impl Scene<'_> {
    pub(in crate::toolpath::seams) fn can_batch(&self, count: usize) -> bool {
        count >= 12 && self.faces.len() <= 128
    }

    pub(in crate::toolpath::seams) fn prism_exposures(
        &self,
        probes: &[(Point, [Point2; 2])],
        nozzle: f64,
        rear: bool,
    ) -> Vec<f64> {
        let mut queries = Vec::with_capacity(probes.len() * 2);
        for &(p, arms) in probes {
            for flank in self.flanks(p, arms, nozzle) {
                queries.push(Query {
                    flank,
                    index: queries.len(),
                    blocked: 0,
                });
            }
        }
        // Keep the original probe order for interpolation and tie breaking.
        queries.sort_unstable_by_key(Query::key);
        let mut nodes = Vec::new();
        leaves(&self.root, &mut nodes);
        let mut values = vec![0.; probes.len()];
        for group in queries.chunk_by_mut(|a, b| a.key() == b.key()) {
            if group.len() < 4 || group.iter().any(|q| q.flank.normal[2] != 0.) {
                for q in group {
                    values[q.index / 2] += 0.5 * self.flank_exposure(q.flank, rear);
                }
                continue;
            }
            self.batch(group, &nodes);
            for q in group {
                let free = 25 - q.blocked.count_ones();
                values[q.index / 2] +=
                    0.5 * (f64::from(free) / 25. + rear_bias(rear, q.flank.normal));
            }
        }
        values
    }

    fn batch(&self, group: &mut [Query], nodes: &[&Node]) {
        let flank = group[0].flank;
        // All sky rays point outwards. Keep a small clearance even for
        // origins just outside a supporting plane.
        let inside = along(flank.origin, flank.normal, -MARGIN);
        if self.supporting(&self.root, inside, flank.normal) {
            return;
        }
        let directions = flank.directions(&self.sky);
        for i in 0..5 {
            let horizontal = directions[10 + i];
            for &node in nodes {
                for &id in &self.ids[node.first..node.end] {
                    let face = self.faces[id];
                    let Some((near, far)) = projected(face, flank.origin, horizontal) else {
                        continue;
                    };
                    let [a, b, c] = face.map(|p| p[2]);
                    let bottom = a.min(b).min(c) - MARGIN;
                    let top = a.max(b).max(c) + MARGIN;
                    for j in (i..25).step_by(5) {
                        let dir = directions[j];
                        let slope = dir[2] / (dir[0] * horizontal[0] + dir[1] * horizontal[1]);
                        let lo = bottom - (near * slope).max(far * slope);
                        let hi = top - (near * slope).min(far * slope);
                        let mask = 1 << j;
                        let mut ray = Ray::new(flank.origin, dir);
                        for q in &mut *group {
                            let z = q.flank.origin[2];
                            if q.blocked & mask == 0 && z >= lo && z <= hi {
                                ray.origin[2] = z;
                                // Match the BVH at grazing edges. Entering a leaf
                                // implies entering all its enclosing boxes.
                                if ray.hit(face).is_some() && ray.enters(node, f64::INFINITY) {
                                    q.blocked |= mask;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walls() -> Vec<Triangle> {
        // A narrow open channel and an offset, shorter screen.
        let mut faces = Vec::new();
        for (x, y, h) in [(0., -3., 4.), (1., -3., 4.), (2., 0., 1.), (3., -2., 2.)] {
            let a = [x, y, 0.];
            let b = [x, 3., 0.];
            let c = [x, 3., h];
            let d = [x, y, h];
            faces.extend([[a, b, c], [c, d, a]]);
        }
        faces
    }

    #[test]
    fn interleaved_prism_probes_retain_height_and_rear_bias() {
        let faces = walls();
        let scene = Scene::from_faces(&faces, false);
        let mut probes = vec![];
        for z in [2., 0.1, 3.9, 0., 1., 4., 2.] {
            for x in [-0.1, 0.9, 2.9] {
                probes.push(([x, 0., z], [[0., -1.], [0., 1.]]));
            }
        }
        probes.push(([0.5, 0.5, 1.], [[1., 0.], [0., 1.]]));
        assert!(scene.can_batch(probes.len()));
        for rear in [false, true] {
            let grouped = scene.prism_exposures(&probes, 0.4, rear);
            assert!(grouped[0] < grouped[3]);
            assert!(grouped[0] < grouped[2]);
            for (&(p, arms), value) in probes.iter().zip(grouped) {
                assert_eq!(value, scene.exposure(p, arms, 0.4, rear));
            }
        }
    }

    #[test]
    fn projected_rays_match_the_tree_at_edges_and_oblique_angles() {
        let faces = walls();
        let scene = Scene::from_faces(&faces, false);
        let mut nodes = Vec::new();
        leaves(&scene.root, &mut nodes);
        for angle in 0..72 {
            let (s, c) = (angle as f64 * std::f64::consts::PI / 36.).sin_cos();
            for y in [-3., -2., 0., 2.999999999, 3.] {
                let mut group: Vec<_> = (0..=32)
                    .map(|index| Query {
                        flank: Flank {
                            origin: [0.25, y, index as f64 / 8.],
                            normal: [c, s, 0.],
                        },
                        index,
                        blocked: 0,
                    })
                    .collect();
                scene.batch(&mut group, &nodes);
                for q in group {
                    for (i, dir) in q.flank.directions(&scene.sky).into_iter().enumerate() {
                        let ray = Ray::new(q.flank.origin, dir);
                        let hit = scene.trace(&scene.root, &ray, &mut (f64::INFINITY, 0), true);
                        assert_eq!(
                            q.blocked & (1 << i) != 0,
                            hit,
                            "{angle} {y} {} {i}",
                            q.index
                        );
                    }
                }
            }
        }
    }
}
