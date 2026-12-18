use super::{Point, Ray, Scene, Triangle, along, dot, sub};

// A ray can start anywhere on the source triangle, displaced 0.01 mm
// along its normal. Intersect each of the 15 directions with the box of
// target-minus-source displacements, clipped to their range of heights
// above the source plane. This conservative test only selects triangles.
// The ordinary ray/triangle test still determines the actual hits.
pub(super) const OFFSET: f64 = 0.01;
pub(super) const MAX_FACES: usize = 2048;
const MAX_TESTS: usize = 32;
pub(super) fn elevation(i: usize) -> f64 {
    (i / 5) as f64 * 0.4
}

#[derive(Default)]
struct Candidates {
    ids: [u16; MAX_TESTS],
    count: usize,
}

impl Candidates {
    fn push(&mut self, id: usize) {
        if let Some(slot) = self.ids.get_mut(self.count) {
            *slot = id as u16;
        }
        self.count += 1;
    }

    fn bounded(&self) -> Option<&[u16]> {
        self.ids.get(..self.count)
    }
}

pub(super) struct Blockers {
    pub(super) directions: [Point; 15],
    lists: [Candidates; 15],
}

impl Blockers {
    pub(super) fn candidates(&self, ray: usize) -> Option<&[u16]> {
        self.lists[ray].bounded()
    }

    pub(super) fn new(scene: &Scene, face: usize, n: Point, directions: [Point; 15]) -> Self {
        let source = scene.faces[face];
        let dirs = directions.map(|d| Ray::new([0.; 3], d));
        let mut lists: [Candidates; 15] = std::array::from_fn(|_| Candidates::default());
        let bounds = |[a, b, c]: Triangle| {
            let lo: Point = std::array::from_fn(|i| a[i].min(b[i]).min(c[i]));
            let hi: Point = std::array::from_fn(|i| a[i].max(b[i]).max(c[i]));
            (lo, hi)
        };
        let (lo, hi) = bounds(source);
        let lo = along(lo, n, OFFSET);
        let hi = along(hi, n, OFFSET);
        // Include roundoff at grazing angles and the actual projection
        // spread of skinny source triangles with imprecise normals.
        let margin = 1e-5;
        let [a, b, c] = source.map(|p| dot(p, n) + OFFSET);
        let lower = a.min(b).min(c) - margin;
        let upper = a.max(b).max(c) + margin;
        let mut in_front = 0;
        for (id, &target) in scene.faces.iter().enumerate() {
            let [a, b, c] = target.map(|p| dot(p, n));
            let max_h = a.max(b).max(c) - lower;
            if max_h < 0. {
                continue;
            }
            // Bound setup on deeply concave meshes. If too many
            // faces are in front, use the BVH for every direction.
            in_front += 1;
            if in_front > 384 {
                for list in &mut lists {
                    list.count = MAX_TESTS + 1;
                }
                break;
            }
            let min_h = (a.min(b).min(c) - upper).max(0.);
            let (low, high) = bounds(target);
            let low = sub(low, hi).map(|x| x - margin);
            let high = sub(high, lo).map(|x| x + margin);
            for (i, ray) in dirs.iter().enumerate() {
                let height = elevation(i);
                if height == 0. && min_h > 0. {
                    continue;
                }
                let (start, end) = if height > 0. {
                    (min_h / height, max_h / height)
                } else {
                    (0., f64::INFINITY)
                };
                // One extra count marks an overflowing list. Such
                // directions use the normal BVH instead of a linear scan.
                if lists[i].count <= MAX_TESTS && ray.crosses(low, high, start, end) {
                    lists[i].push(id);
                }
            }
        }
        Self { lists, directions }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Field, cross, unit};
    use super::*;

    fn surface() -> Triangle {
        [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
    }

    #[test]
    fn shortlists_retain_every_hit_from_vertices_edges_and_interiors() {
        let mut faces = vec![
            surface(),
            [[-1., -1., OFFSET], [0., 0., OFFSET], [0., 1., OFFSET]],
            [[0., 0., -1.], [0., 0., 1.], [0., 1., 0.]],
            [[0., 0., 0.], [1., 0., 0.], [1., 1e-8, 1e-7]],
        ];
        let mut rng = super::super::Twister::new(817);
        let mut point = || std::array::from_fn(|_| (rng.next() as f64 / u64::MAX as f64) * 4. - 2.);
        faces.extend((0..24).map(|_| [point(), point(), point()]));
        for shift in [[0.; 3], [-999000., 900000., 17.]] {
            let triangles: Vec<_> = faces
                .iter()
                .map(|t| t.map(|p| along(p, shift, 1.)))
                .collect();
            let scene = Scene::from_faces(&triangles, false);
            let field = Field::new(&scene, false, std::iter::empty());
            let mut hits = 0;
            let mut omitted = 0;
            for (id, &[a, b, c]) in triangles.iter().enumerate() {
                let n = unit(cross(sub(b, a), sub(c, a)));
                let rays = Blockers::new(&scene, id, n, field.oriented(n));
                let mid = along(a, sub(b, a), 0.5);
                for p in [a, b, c, mid, along(mid, sub(c, mid), 1. / 3.)] {
                    for (i, &dir) in rays.directions.iter().enumerate() {
                        let ray = Ray::new(along(p, n, OFFSET), dir);
                        let list = rays.candidates(i).unwrap();
                        omitted += triangles.len() - list.len();
                        for (target, &triangle) in triangles.iter().enumerate() {
                            if ray.hit(triangle).is_some() {
                                hits += 1;
                                assert!(
                                    list.contains(&(target as u16)),
                                    "face {id}, ray {i}, target {target}"
                                );
                            }
                        }
                    }
                }
            }
            assert!(hits > 500 && omitted > 10000);
        }
    }

    #[test]
    fn overflowing_directions_fall_back_instead_of_truncating_the_list() {
        let mut faces = vec![surface()];
        for i in 1..=385 {
            let h = i as f64 * 0.1;
            faces.push([[-100., -100., h], [100., -100., h], [0., 100., h]]);
        }
        let n = [0., 0., 1.];
        for count in [MAX_TESTS, MAX_TESTS + 1, 385] {
            let scene = Scene::from_faces(&faces[..=count], false);
            let field = Field::new(&scene, false, std::iter::empty());
            let rays = Blockers::new(&scene, 0, n, field.oriented(n));
            assert_eq!(rays.candidates(14).is_some(), count == MAX_TESTS);
            if count == 385 {
                assert!(rays.candidates(0).is_none());
            } else {
                assert!(rays.candidates(0).unwrap().is_empty());
            }
        }
    }
}
