//! Visibility from inside an empty rectangular column. An open end
//! lets a ray escape. At a side, check the original triangles.
use super::{Point, Ray, Scene};

pub(super) struct Aperture {
    lo: Point,
    hi: Point,
    sides: [[usize; 2]; 4],
    rays: Vec<Option<Box<[Ray; 15]>>>,
}

impl Aperture {
    pub(super) fn new(
        scene: &Scene,
        planes: &[(Point, bool)],
        orient: impl Fn(Point) -> [Point; 15],
    ) -> Option<Self> {
        if scene.multipart {
            return None;
        }
        let mut lo = scene.root.high;
        let mut hi = scene.root.low;
        for (face, &(_, exposed)) in scene.faces.iter().zip(planes) {
            if !exposed {
                for &p in face {
                    for i in 0..3 {
                        lo[i] = lo[i].min(p[i]);
                        hi[i] = hi[i].max(p[i]);
                    }
                }
            }
        }
        lo[2] = scene.root.low[2];
        hi[2] = scene.root.high[2];
        if (0..3).any(|i| hi[i] - lo[i] < 2. * super::OFFSET || lo[i].abs().max(hi[i].abs()) > 1e6)
        {
            return None;
        }
        let mut sides = [[usize::MAX; 2]; 4];
        for (id, face) in scene.faces.iter().enumerate() {
            // Every triangle must lie wholly outside the vertical
            // column. This rules out a roof, a ledge or another island.
            let side = (0..4).find(|j| {
                let i = j / 2;
                if j % 2 == 0 {
                    face.iter().all(|p| p[i] <= lo[i])
                } else {
                    face.iter().all(|p| p[i] >= hi[i])
                }
            })?;
            let axis = side / 2;
            let bound = if side % 2 == 0 { lo[axis] } else { hi[axis] };
            if face.iter().all(|p| p[axis] == bound) {
                let slot = sides[side].iter_mut().find(|i| **i == usize::MAX)?;
                *slot = id;
            } else if !(0..3).any(|i| face.iter().all(|p| p[i] == face[0][i])) {
                return None;
            }
        }
        if sides.iter().flatten().any(|&i| i == usize::MAX) {
            return None;
        }
        let rays = planes
            .iter()
            .map(|&(n, exposed)| {
                (!exposed).then(|| Box::new(orient(n).map(|d| Ray::new([0.; 3], d))))
            })
            .collect();
        Some(Self {
            lo,
            hi,
            sides,
            rays,
        })
    }

    pub(super) fn visible(&self, scene: &Scene, face: usize, p: Point) -> Option<usize> {
        const MARGIN: f64 = 1e-6;
        if !(0..3).all(|i| p[i] > self.lo[i] + MARGIN && p[i] < self.hi[i] - MARGIN) {
            return None;
        }
        let mut visible = 0;
        for (i, d) in self.rays[face].as_ref()?.iter().enumerate() {
            let exit = |i: usize| {
                let positive = d.inverse[i].is_sign_positive();
                let bound = if positive { self.hi[i] } else { self.lo[i] };
                ((bound - p[i]) * d.inverse[i], 2 * i + usize::from(positive))
            };
            let x = exit(0);
            let y = exit(1);
            let (t, side) = if x.0 < y.0 { x } else { y };
            let (z, _) = exit(2);
            if z < t {
                // At a grazing edge let the general tracer resolve
                // rounding and possible contact with either triangle.
                for (k, &start) in p[..2].iter().enumerate() {
                    let end = start + z * d.direction[k];
                    if end <= self.lo[k] + MARGIN || end >= self.hi[k] - MARGIN {
                        return None;
                    }
                }
                visible += if i < 5 { 1 } else { 2 };
            } else {
                let ray = Ray { origin: p, ..*d };
                if !self.sides[side]
                    .iter()
                    .any(|&id| ray.hit(scene.faces[id]).is_some())
                {
                    return None;
                }
            }
        }
        Some(visible)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Field, Triangle};
    use super::*;

    fn bore() -> Vec<Triangle> {
        let mut faces = Vec::new();
        let bottom = [[0., 0., 0.], [6., 0., 0.], [6., 4., 0.], [0., 4., 0.]];
        for i in 0..4 {
            let a = bottom[i];
            let b = bottom[(i + 1) % 4];
            let c = [b[0], b[1], 3.];
            let d = [a[0], a[1], 3.];
            faces.extend([[a, c, b], [a, d, c]]);
        }
        faces
    }

    #[test]
    fn empty_column_matches_the_full_trace_on_all_four_sides() {
        let faces = bore();
        let scene = Scene::from_faces(&faces, false);
        let mut points = vec![];
        for h in [0.001, 0.1, 0.5, 1.5, 2.9, 2.999] {
            for s in [0.01, 0.25, 0.5, 0.999] {
                points.extend([
                    [6. * s, 0., h],
                    [6., 4. * s, h],
                    [6. * s, 4., h],
                    [0., 4. * s, h],
                ]);
            }
        }
        for rear in [false, true] {
            let fast = Field::new(&scene, rear, points.iter().copied());
            assert!(fast.aperture.is_some());
            // Unknown length disables the tile filter in this reference.
            let mut reference = Field::new(
                &scene,
                rear,
                points.iter().copied().chain(std::iter::from_fn(|| None)),
            );
            reference.aperture = None;
            reference.blockers.clear();
            let samples = |f: &Field| f.samples.buckets.iter().map(Vec::len).sum::<usize>();
            assert!(samples(&fast) < samples(&reference));
            for &p in &points {
                assert_eq!(fast.exposure(&scene, p), reference.exposure(&scene, p));
            }
        }
    }

    #[test]
    fn caps_and_multiple_shells_disable_the_column_shortcut() {
        let mut faces = bore();
        let probes = [[0., 1., 0.1], [6., 3., 2.9]];
        let multipart = Scene::from_faces(&faces, true);
        assert!(
            Field::new(&multipart, false, probes.into_iter())
                .aperture
                .is_none()
        );
        faces.push([[0., 0., 3.], [6., 0., 3.], [6., 4., 3.]]);
        let roof = Scene::from_faces(&faces, false);
        assert!(
            Field::new(&roof, false, probes.into_iter())
                .aperture
                .is_none()
        );
    }
}
