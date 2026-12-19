use super::{Point, Ray, Scene, Triangle, along, cross, dot, sub};

// A ray can start anywhere on the source triangle, displaced 0.01 mm
// along its normal. Intersect each of the 15 directions with the box of
// target-minus-source displacements, clipped to their range of heights
// above the source plane. This conservative test only selects triangles.
// The ordinary ray/triangle test still determines the actual hits.
pub(super) const OFFSET: f64 = 0.01;
pub(super) const MAX_FACES: usize = 2048;
const MAX_TESTS: usize = 32;
const MAX_TARGETS: usize = 384;
const MARGIN: f64 = 1e-5;
pub(super) const ALL_RAYS: u16 = (1 << 15) - 1;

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
    pub(super) possible: u16,
}

// A hit requires all three barycentric coordinates on the target
// to be nonnegative. For parallel rays their unnormalized numerators
// are affine in the origin, hence attain their maxima at the source
// vertices. Keep grazing cases for the exact per-sample test.
fn overlaps(origins: Triangle, dir: Point, [a, b, c]: Triangle) -> bool {
    let (u, v) = (sub(b, a), sub(c, a));
    let p = cross(dir, v);
    let det = dot(u, p);
    if det.abs() < super::PARALLEL {
        return false;
    }
    let q = cross(u, dir);
    let sign = det.signum();
    let mut max_s = f64::NEG_INFINITY;
    let mut max_t = f64::NEG_INFINITY;
    let mut min_sum = f64::INFINITY;
    for origin in origins {
        let r = sub(origin, a);
        let s = sign * dot(r, p);
        let t = sign * dot(r, q);
        max_s = max_s.max(s);
        max_t = max_t.max(t);
        min_sum = min_sum.min(s + t);
    }
    // Numerators are in square millimeters. Scale the positional
    // tolerance by an upper bound on the two edge lengths.
    let margin =
        MARGIN * (u[0].abs() + u[1].abs() + u[2].abs() + v[0].abs() + v[1].abs() + v[2].abs());
    max_s >= -margin && max_t >= -margin && min_sum <= det.abs() + margin
}

impl Blockers {
    pub(super) fn candidates(&self, ray: usize) -> Option<&[u16]> {
        self.lists[ray].bounded()
    }

    pub(super) fn new(scene: &Scene, face: usize, n: Point, directions: [Point; 15]) -> Self {
        let source = scene.faces[face];
        let origins = source.map(|p| along(p, n, OFFSET));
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
        let [a, b, c] = source.map(|p| dot(p, n) + OFFSET);
        let lower = a.min(b).min(c) - MARGIN;
        let upper = a.max(b).max(c) + MARGIN;
        // Avoid building 15 incomplete lists when a deeply recessed
        // face will require the full tree anyway.
        if scene.faces.len() > MAX_TARGETS
            && scene
                .faces
                .iter()
                .filter(|t| t.iter().any(|&v| dot(v, n) >= lower))
                .nth(MAX_TARGETS)
                .is_some()
        {
            for list in &mut lists {
                list.count = MAX_TESTS + 1;
            }
            return Self {
                lists,
                directions,
                possible: ALL_RAYS,
            };
        }
        let mut possible = 0;
        for (id, &target) in scene.faces.iter().enumerate() {
            let [a, b, c] = target.map(|p| dot(p, n));
            let max_h = a.max(b).max(c) - lower;
            if max_h < 0. {
                continue;
            }
            let min_h = (a.min(b).min(c) - upper).max(0.);
            let (low, high) = bounds(target);
            let low = sub(low, hi).map(|x| x - MARGIN);
            let high = sub(high, lo).map(|x| x + MARGIN);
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
                if lists[i].count <= MAX_TESTS
                    && ray.crosses(low, high, start, end)
                    && overlaps(origins, ray.direction, target)
                {
                    lists[i].push(id);
                    possible |= 1 << i;
                }
            }
        }
        Self {
            lists,
            directions,
            possible,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Field, unit};
    use super::*;

    fn surface() -> Triangle {
        [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
    }

    #[test]
    fn triangular_shadows_reject_empty_box_corners_but_keep_tangencies() {
        let target = surface();
        let outside = target.map(|p| along(p, [0.65, 0.65, 1.], 1.));
        let tangent = target.map(|p| along(p, [0.5, 0.5, 1.], 1.));
        for face in [target, [target[0], target[2], target[1]]] {
            assert!(!overlaps(outside, [0., 0., -1.], face));
            assert!(overlaps(tangent, [0., 0., -1.], face));
        }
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
                        assert_eq!(rays.possible & (1 << i) == 0, list.is_empty());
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
                assert_eq!(rays.possible, ALL_RAYS);
                assert!(rays.candidates(0).is_none());
            } else {
                assert!(rays.candidates(0).unwrap().is_empty());
            }
        }
    }
}
