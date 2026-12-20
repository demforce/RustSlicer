//! Directional ambient occlusion on the original STL. Low-cost flank
//! probes for simple models, area-weighted sampling for curved walls,
//! bores and slopes. Both are deterministic across workers.
use super::{cross, dot, sub};
use crate::{
    mesh::{Mesh, Point, Triangle},
    slice::Point2,
    toolpath::twister::Twister,
};
use std::{f64::consts::PI, sync::OnceLock};

mod aperture;
mod blockers;
mod coverage;
mod prism;
use aperture::Aperture;
use blockers::{Blockers, MAX_FACES, OFFSET, elevation};
use coverage::{BINS, Coverage};

fn rear_bias(rear: bool, normal: Point) -> f64 {
    if rear {
        (0.6 - 0.5 * normal[1]).clamp(0., 1.)
    } else {
        0.
    }
}

fn along(a: Point, d: Point, t: f64) -> Point {
    std::array::from_fn(|i| a[i] + t * d[i])
}

fn unit(v: Point) -> Point {
    let len = dot(v, v).sqrt();
    v.map(|x| x / len)
}

const PARALLEL: f64 = 1e-14;

struct Ray {
    origin: Point,
    direction: Point,
    inverse: Point,
}

impl Ray {
    fn new(origin: Point, direction: Point) -> Self {
        Self {
            origin,
            direction,
            inverse: direction.map(f64::recip),
        }
    }

    fn enters(&self, node: &Node, end: f64) -> bool {
        self.crosses(
            sub(node.low, self.origin),
            sub(node.high, self.origin),
            0.,
            end,
        )
    }

    fn crosses(&self, low: Point, high: Point, mut start: f64, mut end: f64) -> bool {
        for i in 0..3 {
            let a = low[i];
            let b = high[i];
            if self.direction[i] == 0. {
                if a > 0. || b < 0. {
                    return false;
                }
                continue;
            }
            let (a, b) = (a * self.inverse[i], b * self.inverse[i]);
            start = start.max(a.min(b));
            end = end.min(a.max(b));
            if start > end {
                return false;
            }
        }
        true
    }

    fn hit(&self, [a, b, c]: Triangle) -> Option<f64> {
        let (u, v) = (sub(b, a), sub(c, a));
        let p = cross(self.direction, v);
        let det = dot(u, p);
        if det.abs() < PARALLEL {
            return None;
        }
        let from = sub(self.origin, a);
        let s = dot(from, p) / det;
        if !(0. ..=1.).contains(&s) {
            return None;
        }
        let q = cross(from, u);
        let t = dot(self.direction, q) / det;
        if t < 0. || t + s > 1. {
            return None;
        }
        let d = dot(v, q) / det;
        (d > 1e-7).then_some(d)
    }
}

struct Node {
    low: Point,
    high: Point,
    first: usize,
    end: usize,
    children: Option<Box<[Node; 2]>>,
}

impl Node {
    fn build(faces: &[Triangle], ids: &mut [usize], first: usize) -> Self {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for &id in ids.iter() {
            for p in faces[id] {
                for i in 0..3 {
                    low[i] = low[i].min(p[i]);
                    high[i] = high[i].max(p[i]);
                }
            }
        }
        let children = (ids.len() > 6).then(|| {
            let axis = (0..3)
                .max_by(|&i, &j| (high[i] - low[i]).total_cmp(&(high[j] - low[j])))
                .unwrap();
            let middle = ids.len() / 2;
            let center = |i: usize| faces[i].iter().map(|p| p[axis]).sum::<f64>();
            ids.select_nth_unstable_by(middle, |&a, &b| center(a).total_cmp(&center(b)));
            let (left, right) = ids.split_at_mut(middle);
            Box::new([
                Node::build(faces, left, first),
                Node::build(faces, right, first + middle),
            ])
        });
        Self {
            low,
            high,
            first,
            end: first + ids.len(),
            children,
        }
    }
}

pub(super) struct Scene<'a> {
    faces: &'a [Triangle],
    ids: Vec<usize>,
    root: Node,
    sky: [Point; 25],
    pub(super) multipart: bool,
}

#[derive(Clone, Copy)]
struct Flank {
    origin: Point,
    normal: Point,
}

impl Flank {
    fn directions(self, sky: &[Point; 25]) -> [Point; 25] {
        let normal = self.normal;
        let tangent = unit([-normal[1], normal[0], 0.]);
        let up = cross(normal, tangent);
        sky.map(|[x, y, z]| along(along(normal.map(|d| d * x), tangent, y), up, z))
    }
}

impl<'a> Scene<'a> {
    pub fn new(mesh: &'a Mesh) -> Self {
        Self::from_faces(mesh.triangles(), mesh.shells.is_some())
    }

    fn from_faces(faces: &'a [Triangle], multipart: bool) -> Self {
        let mut ids = (0..faces.len()).collect::<Vec<_>>();
        let root = Node::build(faces, &mut ids, 0);
        // Equal solid angles. Sample symmetrically across both tangent axes.
        let sky = std::array::from_fn(|i| {
            let z = (i / 5) as f64 * 0.4 - 0.8;
            let r = (1. - z * z).sqrt();
            let (s, c) = ((i as f64 % 5. - 2.) * PI / 5.).sin_cos();
            [r * c, r * s, z]
        });
        Self {
            faces,
            ids,
            root,
            sky,
            multipart,
        }
    }

    // Query only the triangles at a sweep vertex, using the same BVH
    // as the visibility rays. Do not retain all triangle/layer pairs.
    fn face_at(
        &self,
        node: &Node,
        p: Point,
        test: &impl Fn(&Triangle) -> bool,
    ) -> Option<&Triangle> {
        if (0..3).any(|i| p[i] < node.low[i] - 1e-6 || p[i] > node.high[i] + 1e-6) {
            return None;
        }
        if let Some(children) = &node.children {
            return children
                .iter()
                .find_map(|child| self.face_at(child, p, test));
        }
        self.ids[node.first..node.end]
            .iter()
            .map(|&id| &self.faces[id])
            .find(|face| test(face))
    }

    pub(super) fn outgoing(&self, p: Point) -> Option<Point2> {
        let segment = |face: &Triangle| crate::slice::facet_segment(face, 0., p[2], [0.; 2]);
        let face = self.face_at(&self.root, p, &|face| {
            segment(face).is_some_and(|[a, _]| super::length(a, [p[0], p[1]]) < 1e-6)
        })?;
        let [_, end] = segment(face)?;
        let i = (0..3).find(|&i| face[i][2] < p[2] && face[(i + 1) % 3][2] > p[2])?;
        let [a, b, c] = [face[i], face[(i + 1) % 3], face[(i + 2) % 3]];
        let normal = cross(sub(b, a), sub(c, a));
        if normal[2] >= 0. {
            return None;
        }
        let opposite = |other: &Triangle| {
            (0..3)
                .find(|&i| other[i] == b && other[(i + 1) % 3] == a)
                .map(|i| other[(i + 2) % 3])
        };
        let other = self.face_at(&self.root, [end[0], end[1], p[2]], &|t| {
            opposite(t).is_some()
        })?;
        let d = opposite(other)?;
        // Orca's TriangleMeshSlicer suppresses a triangulation edge
        // only if *both* opposite vertices lie within one grid unit
        // of the other plane. A tiny turn in XY alone is insufficient.
        let other_normal = cross(sub(a, b), sub(d, b));
        let near = |n: Point, v: Point| dot(n, v).abs() <= 1e-6 * dot(n, n).sqrt();
        if dot(normal, other_normal) > 0.
            && near(normal, sub(d, a))
            && near(other_normal, sub(c, b))
        {
            return None;
        }
        Some(end)
    }

    pub(super) fn has_sloped_faces(&self) -> bool {
        self.faces.iter().any(|&[a, b, c]| {
            let [x, y, z] = cross(sub(b, a), sub(c, a));
            z != 0. && (x != 0. || y != 0.)
        })
    }

    // A plane with the whole mesh on its inner side cannot be
    // shadowed. The corner farthest along n bounds every vertex in
    // a node, so only boxes straddling the plane need refinement.
    fn supporting(&self, node: &Node, p: Point, n: Point) -> bool {
        let corner = std::array::from_fn(|i| {
            if n[i] >= 0. {
                node.high[i]
            } else {
                node.low[i]
            }
        });
        let behind = |q| dot(sub(q, p), n) <= 1e-9;
        if behind(corner) {
            return true;
        }
        if let Some(children) = &node.children {
            children.iter().all(|child| self.supporting(child, p, n))
        } else {
            self.ids[node.first..node.end]
                .iter()
                .all(|&id| self.faces[id].into_iter().all(behind))
        }
    }

    fn trace(&self, node: &Node, ray: &Ray, hit: &mut (f64, usize), any: bool) -> bool {
        if !ray.enters(node, hit.0) {
            return false;
        }
        if let Some(children) = &node.children {
            let found = self.trace(&children[0], ray, hit, any);
            if any && found {
                return true;
            }
            return self.trace(&children[1], ray, hit, any) || found;
        }
        let mut found = false;
        for &id in &self.ids[node.first..node.end] {
            if let Some(d) = ray.hit(self.faces[id])
                && d < hit.0
            {
                *hit = (d, id);
                if any {
                    return true;
                }
                found = true;
            }
        }
        found
    }

    fn flank(&self, p: Point, outward: Point, nozzle: f64) -> Flank {
        // Search from the bead toward the skin. Use its actual tilted
        // normal on a slope. A compensated path may have no surface here.
        let mut hit = (2. * nozzle, 0);
        let mut normal = outward;
        let mut surface = along(p, outward, 0.5 * nozzle);
        if self.trace(&self.root, &Ray::new(p, outward), &mut hit, false) {
            let [a, b, c] = self.faces[hit.1];
            let n = unit(cross(sub(b, a), sub(c, a)));
            normal = if dot(n, outward) < 0. {
                n.map(|x| -x)
            } else {
                n
            };
            surface = along(p, outward, hit.0);
        }
        Flank {
            origin: along(surface, normal, 0.01),
            normal,
        }
    }

    fn flanks(&self, p: Point, arms: [Point2; 2], nozzle: f64) -> [Flank; 2] {
        let flank = |[x, y]: Point2, sign: f64| {
            let origin = [p[0] + x * 0.5 * nozzle, p[1] + y * 0.5 * nozzle, p[2]];
            self.flank(origin, [sign * y, -sign * x, 0.], nozzle)
        };
        [flank(arms[0], -1.), flank(arms[1], 1.)]
    }

    pub fn exposure(&self, p: Point, arms: [Point2; 2], nozzle: f64, rear: bool) -> f64 {
        let [a, b] = self.flanks(p, arms, nozzle);
        0.5 * (self.flank_exposure(a, rear) + self.flank_exposure(b, rear))
    }

    fn flank_exposure(&self, flank: Flank, rear: bool) -> f64 {
        let Flank { origin, normal } = flank;
        let free = flank
            .directions(&self.sky)
            .iter()
            .filter(|&&dir| {
                !self.trace(
                    &self.root,
                    &Ray::new(origin, dir),
                    &mut (f64::INFINITY, 0),
                    true,
                )
            })
            .count();
        free as f64 / self.sky.len() as f64 + rear_bias(rear, normal)
    }
}

// For changing curved surfaces a flank ray may land on the wrong side
// of a narrow facet. Interpolate from area-uniform points on the mesh
// instead. Only trace points reached by a seam query, at most once.
struct Sample {
    position: Point,
    normal: Point,
    face: usize,
    value: OnceLock<f64>,
}

// Every query has the same radius. Binning samples by radius avoids
// sorting the entire point cloud for each job. Walk cells in fixed
// order so parallel scheduling cannot change the sum.
fn cell(p: Point, radius: f64) -> [i64; 3] {
    p.map(|x| (x / radius).floor() as i64)
}

// A query visits 27 distinct slots in a folded 32³ grid. Distant
// samples sharing a slot always fail the exact radius check. Keep the
// insertion order within each bucket for reproducible weighted sums.
struct Neighborhoods {
    // MAX is outside all queries, zero is empty, the rest are 1-based.
    slots: Vec<u16>,
    buckets: Vec<Vec<Sample>>,
}

impl Default for Neighborhoods {
    fn default() -> Self {
        Self {
            slots: vec![u16::MAX; 32 * 32 * 32],
            buckets: Vec::new(),
        }
    }
}

impl Neighborhoods {
    fn key([x, y, z]: [i64; 3]) -> usize {
        ((x as usize & 31) << 10) | ((y as usize & 31) << 5) | (z as usize & 31)
    }

    fn include(&mut self, [x, y, z]: [i64; 3]) {
        for i in x - 1..=x + 1 {
            for j in y - 1..=y + 1 {
                for k in z - 1..=z + 1 {
                    self.slots[Self::key([i, j, k])] = 0;
                }
            }
        }
    }

    fn bucket(&mut self, cell: [i64; 3]) -> Option<&mut Vec<Sample>> {
        let slot = &mut self.slots[Self::key(cell)];
        if *slot == u16::MAX {
            return None;
        }
        if *slot == 0 {
            self.buckets.push(Vec::new());
            *slot = self.buckets.len() as u16;
        }
        Some(&mut self.buckets[*slot as usize - 1])
    }

    fn get(&self, cell: [i64; 3]) -> &[Sample] {
        let slot = self.slots[Self::key(cell)];
        match slot {
            0 | u16::MAX => &[],
            n => &self.buckets[n as usize - 1],
        }
    }
}

const COUNT: usize = 30_000;

// The seed and sample count are common to every mesh. Store the uniform
// variates in read-only memory, keeping the square root in the projection
// so it rounds exactly as in the original runtime stream.
static DRAWS: [[f64; 3]; COUNT] = {
    const SCALE: f64 = 1. / (u64::MAX as f64 + 1.);
    let mut stream = Twister::new(27_644_437);
    let mut samples = [[0.; 3]; COUNT];
    let mut i = 0;
    while i < COUNT {
        samples[i] = [
            stream.next() as f64 * SCALE,
            stream.next() as f64 * SCALE,
            stream.next() as f64 * SCALE,
        ];
        i += 1;
    }
    samples
};

// A probe can only receive samples from within its search sphere.
// Reject a triangle if the sphere misses its plane, or if the disk
// cut out by that plane lies entirely outside any one edge.
struct Surface {
    face: Triangle,
    normal: Point,
    inward: [Point; 3],
}

impl Surface {
    fn new(face: Triangle, normal: Point) -> Self {
        let inward = std::array::from_fn(|i| {
            let edge = sub(face[(i + 1) % 3], face[i]);
            unit(cross(normal, edge))
        });
        Self {
            face,
            normal,
            inward,
        }
    }

    fn reachable(&self, p: Point, radius_sq: f64) -> bool {
        let height = dot(sub(p, self.face[0]), self.normal);
        let disk = radius_sq - height * height;
        if disk < 0. {
            return false;
        }
        let mut outside = false;
        for (&n, a) in self.inward.iter().zip(self.face) {
            let side = dot(sub(p, a), n);
            if side < 0. {
                if side * side > disk {
                    return false;
                }
                outside = true;
            }
        }
        // Near an acute corner a disk can reach both extended edge
        // lines but miss the triangle. When the projection lies behind
        // both edges at a vertex, that vertex is the nearest point.
        if outside {
            for i in 0..3 {
                let a = self.face[i];
                let v = sub(p, a);
                if dot(v, sub(self.face[(i + 1) % 3], a)) <= 0.
                    && dot(v, sub(self.face[(i + 2) % 3], a)) <= 0.
                {
                    return dot(v, v) <= radius_sq;
                }
            }
        }
        true
    }
}

// Enclose the search spheres in one box. If the probes occupy only
// a small part of the mesh, most draws can be rejected using just one
// coordinate. Project onto the axis with the largest relative span.
struct Window {
    lo: Point,
    hi: Point,
}

impl Window {
    fn new() -> Self {
        Self {
            lo: [f64::INFINITY; 3],
            hi: [f64::NEG_INFINITY; 3],
        }
    }

    fn include(&mut self, p: Point, radius: f64) {
        for (i, x) in p.into_iter().enumerate() {
            self.lo[i] = self.lo[i].min(x - radius);
            self.hi[i] = self.hi[i].max(x + radius);
        }
    }

    fn local(&self, root: &Node) -> bool {
        (0..3).any(|i| (self.hi[i] - self.lo[i]) * 2. < root.high[i] - root.low[i])
    }

    // In normalized coordinates the interval of interest is [-1, 1].
    // These are the constant and the two barycentric coefficients.
    fn project(&self, [a, b, c]: Triangle) -> Point {
        let mut clip = [0.; 3];
        let mut best = 0.;
        for k in 0..3 {
            let lo = a[k].min(b[k]).min(c[k]);
            let hi = a[k].max(b[k]).max(c[k]);
            let margin = 1e-7 + 64. * f64::EPSILON * lo.abs().max(hi.abs());
            let span = self.hi[k] - self.lo[k] + 2. * margin;
            let score = (hi - lo) / span;
            if score > best {
                best = score;
                let scale = 2. / span;
                clip = [
                    (a[k] - self.lo[k] + margin) * scale - 1.,
                    (b[k] - a[k]) * scale,
                    (c[k] - a[k]) * scale,
                ];
            }
        }
        clip
    }
}

pub(super) struct Field {
    aperture: Option<Aperture>,
    blockers: Vec<OnceLock<Box<Blockers>>>,
    samples: Neighborhoods,
    radius: f64,
    rear: bool,
    directions: [Point; 15],
}

impl Field {
    pub fn new(scene: &Scene, rear: bool, probes: impl Iterator<Item = Point>) -> Self {
        let mut total = 0_f32;
        let areas: Vec<_> = scene
            .faces
            .iter()
            .map(|&[a, b, c]| {
                let n = cross(sub(b, a), sub(c, a));
                total += (0.5 * dot(n, n).sqrt()) as f32;
                total
            })
            .collect();
        // A coarse index on cumulative surface area skips the binary
        // search when a stratum lies inside a single triangle.

        let mut next = 0;
        let hints: [usize; BINS] = std::array::from_fn(|i| {
            let lower = i as f64 * f64::from(total) / BINS as f64;
            while next + 1 < areas.len() && f64::from(areas[next]) <= lower {
                next += 1;
            }
            next
        });
        let radius = (4. * f64::from(total) / (-0.9f64.ln() * PI * COUNT as f64)).sqrt();
        // The short lists only handle an any-hit query. Overlapping
        // shells require the nearest hit and its orientation.
        let blockers = if scene.faces.len() <= MAX_FACES && !scene.multipart {
            (0..scene.faces.len()).map(|_| OnceLock::new()).collect()
        } else {
            Vec::new()
        };
        // Supporting-plane proof on bounded meshes, including
        // disconnected shells where nearest-hit orientation matters.
        let planes = (scene.faces.len() <= MAX_FACES).then(|| {
            scene
                .faces
                .iter()
                .map(|&[a, b, c]| {
                    let n = unit(cross(sub(b, a), sub(c, a)));
                    // Include the full extent of even a skinny triangle
                    // whose computed normal has lost precision.
                    let exposed = dot(sub(b, a), n).abs() <= 1e-9
                        && dot(sub(c, a), n).abs() <= 1e-9
                        && scene.supporting(&scene.root, a, n);
                    (n, exposed)
                })
                .collect::<Vec<_>>()
        });
        // With no rear bias, supporting faces and empty neighborhoods
        // both return exactly 1. Only a nearby recessed face can change
        // the answer. Bound the work on tall or highly detailed models.
        let recessed = planes
            .as_ref()
            .filter(|info| {
                !rear
                    && probes
                        .size_hint()
                        .1
                        .is_some_and(|n| n.saturating_mul(info.len()) <= 131_072)
            })
            .map(|info| {
                scene
                    .faces
                    .iter()
                    .zip(info)
                    .filter(|(_, plane)| !plane.1)
                    .map(|(&face, &(normal, _))| Surface::new(face, normal))
                    .collect::<Vec<_>>()
            });
        let mut samples = Neighborhoods::default();
        let mut active = false;
        let radius_sq = (radius + 1e-7).powi(2);
        let mut window = Window::new();
        // Bound both the number of tiles and the work of projecting
        // probe disks. Dense meshes still use the original grid.
        let bounded = probes
            .size_hint()
            .1
            .is_some_and(|n| n.saturating_mul(scene.faces.len()) <= 65_536)
            && scene.faces.len() <= 256;
        let mut nearby = Vec::new();
        for p in probes {
            window.include(p, radius + 1e-7);
            if recessed
                .as_ref()
                .is_none_or(|faces| faces.iter().any(|f| f.reachable(p, radius_sq)))
            {
                if bounded {
                    nearby.push(p);
                }
                samples.include(cell(p, radius));
                active = true;
            }
        }
        let local = active && window.local(&scene.root);
        // Only a bin wholly inside one face has a known projection.
        // On a straddling bin the zero coefficients let all draws through.
        let clips = local.then(|| {
            let mut clips = vec![[0.; 3]; BINS];
            for (i, &id) in hints.iter().enumerate() {
                let end = (i + 1) as f64 * f64::from(total) / BINS as f64;
                if f64::from(areas[id]) > end {
                    clips[i] = window.project(scene.faces[id]);
                }
            }
            clips
        });
        let coverage = planes
            .as_ref()
            .filter(|_| active && bounded && !local)
            .map(|info| Coverage::new(scene.faces, info, &nearby, radius, &hints, &areas));
        let random = if active { DRAWS.as_slice() } else { &[] };
        for (i, &[pick, u, v]) in random.iter().enumerate() {
            if coverage.as_ref().is_some_and(|m| !m.contains(i)) {
                continue;
            }
            let bin = ((pick * BINS as f64) as usize).min(BINS - 1);
            let u = u.sqrt();
            let x = u * (1. - v);
            let y = u * v;
            if let Some(clips) = &clips {
                let [offset, b, c] = clips[bin];
                if (offset + b * x + c * y).abs() > 1. {
                    continue;
                }
            }
            let area = pick * f64::from(total);
            let start = hints[bin];
            let index = if f64::from(areas[start]) > area {
                start
            } else {
                (start + areas[start..].partition_point(|&v| f64::from(v) <= area))
                    .min(areas.len() - 1)
            };

            let [a, b, c] = scene.faces[index];
            let point = along(along(a, sub(b, a), x), sub(c, a), y);
            if local && (0..3).any(|i| point[i] < window.lo[i] || point[i] > window.hi[i]) {
                continue;
            }
            let bin = cell(point, radius);
            let Some(bucket) = samples.bucket(bin) else {
                continue;
            };
            let (normal, exposed) = planes.as_ref().map_or_else(
                || (unit(cross(sub(b, a), sub(c, a))), false),
                |info| info[index],
            );
            let value = if exposed {
                OnceLock::from(1. + rear_bias(rear, normal))
            } else {
                OnceLock::new()
            };
            bucket.push(Sample {
                position: point,
                face: index,
                normal,
                value,
            });
        }
        // Fold a 5 by 5 sphere sample grid across the tangent plane.
        // Each off-equator direction occurs twice.
        let directions = std::array::from_fn(|i| {
            let height = elevation(i);
            let r = (1. - height * height).sqrt();
            let (s, c) = ((2 * (i % 5) + 1) as f64 * PI / 5.).sin_cos();
            [r * c, r * s, height]
        });
        Self {
            aperture: planes
                .as_ref()
                .filter(|_| active && scene.faces.len() <= 256)
                .and_then(|p| Aperture::new(scene, p, |n| Self::orient(directions, n))),
            blockers,
            samples,
            radius,
            rear,
            directions,
        }
    }

    fn oriented(&self, normal: Point) -> [Point; 15] {
        Self::orient(self.directions, normal)
    }
    fn orient(directions: [Point; 15], normal: Point) -> [Point; 15] {
        let axis = if normal[0].abs() > 0.99 {
            [0., 1., 0.]
        } else {
            [1., 0., 0.]
        };
        let y = unit(cross(normal, axis));
        let x = cross(y, normal);
        directions.map(|[a, b, c]| along(along(normal.map(|d| d * c), x, a), y, b))
    }

    fn trace(&self, scene: &Scene, sample: &Sample) -> f64 {
        let normal = sample.normal;
        let origin = along(sample.position, normal, OFFSET);
        if let Some(visible) = self
            .aperture
            .as_ref()
            .and_then(|a| a.visible(scene, sample.face, origin))
        {
            return visible as f64 / 25. + rear_bias(self.rear, normal);
        }
        let blockers = self.blockers.get(sample.face).map(|b| {
            b.get_or_init(|| {
                Box::new(Blockers::new(
                    scene,
                    sample.face,
                    normal,
                    self.oriented(normal),
                ))
            })
        });
        let direct;
        let directions = if let Some(b) = blockers {
            &b.directions
        } else {
            direct = self.oriented(normal);
            &direct
        };
        // Empty shortlists prove visibility for the whole source
        // triangle. Visit only directions that could still lose light.
        let mut visible = 25;
        let mut pending = blockers.map_or(blockers::ALL_RAYS, |b| b.possible);
        while pending != 0 {
            let i = pending.trailing_zeros() as usize;
            pending &= pending - 1;
            let direction = directions[i];
            let candidates = blockers.and_then(|b| b.candidates(i));
            let mut first = (f64::INFINITY, 0);
            let ray = Ray::new(origin, direction);
            let hit = if let Some(ids) = candidates {
                ids.iter()
                    .any(|&id| ray.hit(scene.faces[id as usize]).is_some())
            } else {
                scene.trace(&scene.root, &ray, &mut first, !scene.multipart)
            };
            // Overlapping shells can put the start inside another volume.
            // A ray leaving that volume through a back face is unobstructed.
            if hit
                && !(scene.multipart && {
                    let [a, b, c] = scene.faces[first.1];
                    dot(direction, cross(sub(b, a), sub(c, a))) > 0.
                })
            {
                visible -= if i < 5 { 1 } else { 2 };
            }
        }
        f64::from(visible) / 25. + rear_bias(self.rear, normal)
    }

    pub fn exposure(&self, scene: &Scene, p: Point) -> f64 {
        if self.samples.buckets.is_empty() {
            return 1.;
        }
        let mut weight = 0.;
        let mut value = 0.;
        let [x, y, z] = cell(p, self.radius);
        for i in x - 1..=x + 1 {
            for j in y - 1..=y + 1 {
                for k in z - 1..=z + 1 {
                    for sample in self.samples.get([i, j, k]) {
                        let d = sub(sample.position, p);
                        let d2 = dot(d, d);
                        if d2 > self.radius * self.radius {
                            continue;
                        }
                        let w = 2. * self.radius - dot(d, sample.normal).abs() - d2.sqrt();
                        value += w * sample.value.get_or_init(|| self.trace(scene, sample));
                        weight += w;
                    }
                }
            }
        }
        if weight > 0. { value / weight } else { 1. }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_nonplanar_facet_joint_can_split_a_sloping_wall() {
        let a = [0., 0., 0.];
        let b = [4., 0., 0.];
        let c = [4., -1., 1.];
        for (error, expected) in [(0., None), (1e-6, None), (2e-6, Some([2., -0.5]))] {
            let d = [0., -1. + error, 1.];
            let faces = [[a, b, c], [a, c, d]];
            let scene = Scene::from_faces(&faces, false);
            assert_eq!(scene.outgoing([0., d[1] * 0.5, 0.5]), expected);
        }
    }

    #[test]
    fn embedded_draws_match_the_runtime_seam_stream() {
        let mut stream = Twister::new(27_644_437);
        for &sample in &DRAWS {
            for value in sample {
                assert_eq!(value, stream.next() as f64 / (u64::MAX as f64 + 1.));
            }
        }
    }

    #[test]
    fn projected_window_keeps_boundary_samples_at_large_offsets() {
        for origin in [-1e6, 0., 1e6] {
            for axis in 0..3 {
                let mut area = Window::new();
                area.include([origin; 3], 0.125);
                let mut a = [origin; 3];
                let mut b = a;
                let mut c = a;
                a[axis] -= 200.;
                b[axis] += 200.;
                c[(axis + 1) % 3] += 1e-6;
                let [offset, u, v] = area.project([a, b, c]);
                for t in [-0.125, 0., 0.125] {
                    let x = 0.25 + t / 400.;
                    let y = 0.5;
                    assert!((offset + u * x + v * y).abs() <= 1.);
                }
                assert!(offset.abs() > 1.);
                assert!((offset + u).abs() > 1.);
            }
        }
    }

    #[test]
    fn local_sampling_retains_the_exact_exposure_of_a_full_window() {
        // The small faces straddle the area bins of the two long walls.
        // Include both extremes in the reference to disable the local cut.
        let mut faces = Vec::new();
        for (z, span) in [(0., 15.), (0.25, 0.08), (0.5, 14.)] {
            let a = [-span, -1., z];
            let b = [span, -1., z];
            let c = [span, 1., z];
            let d = [-span, 1., z];
            faces.extend([[a, b, c], [c, d, a]]);
        }
        let probes: Vec<_> = (-8..=8)
            .flat_map(|x| (0..=4).map(move |z| [x as f64 / 12., 0.03, z as f64 / 8.]))
            .collect();
        let scene = Scene::from_faces(&faces, false);
        for rear in [false, true] {
            let small = Field::new(&scene, rear, probes.iter().copied());
            let full = Field::new(
                &scene,
                rear,
                probes
                    .iter()
                    .copied()
                    .chain([scene.root.low, scene.root.high]),
            );
            let size = |f: &Field| f.samples.buckets.iter().map(Vec::len).sum::<usize>();
            assert!(size(&small) > 0 && size(&small) < size(&full));
            let mut occluded = false;
            for &p in &probes {
                let reference = full.exposure(&scene, p);
                occluded |= reference < 1.;
                assert_eq!(small.exposure(&scene, p), reference);
            }
            assert!(occluded);
        }
    }

    #[test]
    fn probe_sphere_can_reach_an_edge_but_miss_the_adjacent_plane_patch() {
        let face = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        let tri = Surface::new(face, [0., 0., 1.]);
        assert!(tri.reachable([0.3, 0.3, 0.25], 0.25_f64.powi(2)));
        assert!(tri.reachable([-0.15, 0.3, -0.2], 0.251_f64.powi(2)));
        assert!(!tri.reachable([-0.15, 0.3, 0.2], 0.249_f64.powi(2)));
        assert!(!tri.reachable([0.7, 0.7, 0.], 0.25_f64.powi(2)));
    }

    #[test]
    fn probe_beyond_a_sharp_tip_must_reach_the_vertex() {
        let face = [[0., 0., 0.], [7., 0., 0.], [7., 2., 0.]];
        let tri = Surface::new(face, [0., 0., 1.]);
        // Both extended lines pass within the search radius.
        assert!(!tri.reachable([-0.27, 0.1, 0.], 0.24_f64.powi(2)));
        assert!(tri.reachable([-0.18, 0.1, 0.], 0.24_f64.powi(2)));
        assert!(tri.reachable([1., -0.1, 0.], 0.24_f64.powi(2)));
    }

    #[test]
    fn skip_exposed_samples_only_without_rear_bias_or_nearby_recesses() {
        let faces = [
            [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            [[0., 0., -0.5], [1., 0., -0.5], [0., 1., -0.5]],
        ];
        let scene = Scene::from_faces(&faces, false);
        let top = [0.2, 0.3, 0.];
        let bottom = [0.2, 0.3, -0.5];
        let flat = Field::new(&scene, false, [top].into_iter());
        assert!(flat.samples.buckets.is_empty());
        assert_eq!(flat.exposure(&scene, top), 1.);
        let biased = Field::new(&scene, true, [top].into_iter());
        assert!(biased.exposure(&scene, top) > 1.);
        let pair = [top, bottom];
        let mixed = Field::new(&scene, false, pair.into_iter());
        // Unknown iterator length forces the full grid.
        let full = Field::new(
            &scene,
            false,
            pair.into_iter().chain(std::iter::from_fn(|| None)),
        );
        assert!(mixed.exposure(&scene, bottom) < 1.);
        for p in pair {
            assert_eq!(mixed.exposure(&scene, p), full.exposure(&scene, p));
        }
    }

    #[test]
    fn sample_neighborhood_wraps_without_losing_adjacent_cells() {
        for p in [
            [0, 0, 0],
            [-1, -1, -1],
            [31, 32, 63],
            [-32, -33, -64],
            [100, 200, -300],
        ] {
            let mut cells = Neighborhoods::default();
            cells.include(p);
            for x in -2..=2i64 {
                for y in -2..=2i64 {
                    for z in -2..=2i64 {
                        let hit = cells.bucket([p[0] + x, p[1] + y, p[2] + z]).is_some();
                        assert_eq!(hit, x.abs().max(y.abs()).max(z.abs()) <= 1);
                    }
                }
            }
        }
    }
    #[test]
    fn folded_buckets_do_not_mix_exposure_across_distant_surfaces() {
        let faces = [[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]];
        let scene = Scene::from_faces(&faces, false);
        let mut field = Field::new(&scene, false, std::iter::empty());
        field.radius = 1.;
        field.samples.include([0; 3]);
        for (x, score) in [(0., 0.25), (32., 1.), (-32., 0.5)] {
            field
                .samples
                .bucket([x as i64, 0, 0])
                .unwrap()
                .push(Sample {
                    position: [x, 0., 0.],
                    normal: [0., 0., 1.],
                    face: 0,
                    value: OnceLock::from(score),
                });
        }
        assert_eq!(field.samples.get([0; 3]).len(), 3);
        assert_eq!(field.exposure(&scene, [0.; 3]), 0.25);
        assert_eq!(field.exposure(&scene, [-32., 0., 0.]), 0.5);
        assert_eq!(field.exposure(&scene, [64., 0., 0.]), 1.);
    }

    #[test]
    fn field_matches_full_tree_and_preserves_weighted_sample_order() {
        let faces: Vec<Triangle> = (0..60)
            .map(|i| {
                let t = i as f64 * PI / 30.;
                let (s, c) = t.sin_cos();
                [
                    [c, s, 0.],
                    [c, s, 0.9],
                    [c * 0.97 - 0.1 * s, s * 0.97 + 0.1 * c, 0.],
                ]
            })
            .collect();
        let scene = Scene::from_faces(&faces, false);
        let points = [[1., 0., 0.2], [0., 1., 0.2], [-1., 0., 0.1]];
        let fast = Field::new(&scene, true, points.into_iter());
        let mut slow = Field::new(&scene, true, points.into_iter());
        slow.blockers.clear();
        let mut values = Vec::new();
        for p in points {
            let result = fast.exposure(&scene, p);
            assert_eq!(result, slow.exposure(&scene, p));
            values.push(result);
        }
        assert!(values.iter().any(|&v| v != 1.));
        assert!(fast.blockers.iter().any(|b| b.get().is_some()));
        assert!(
            Field::new(&Scene::from_faces(&faces, true), false, points.into_iter())
                .blockers
                .is_empty()
        );
    }

    #[test]
    fn supporting_plane_query_matches_vertex_scan_on_many_facets() {
        let faces: Vec<_> = (0..256)
            .map(|i| {
                let at = |j| {
                    let (s, c) = (j as f64 * PI / 128.).sin_cos();
                    [c, s, 0.]
                };
                let [x, y, _] = at(i);
                [at(i), at(i + 1), [x, y, 1.]]
            })
            .collect();
        let scene = Scene::from_faces(&faces, false);
        for &[a, b, c] in &faces {
            let outward = unit(cross(sub(b, a), sub(c, a)));
            for n in [outward, outward.map(|x| -x), [0., 0., 1.], [0., 0., -1.]] {
                for shift in [-1e-8, 0., 1e-8] {
                    let p = along(a, n, shift);
                    let expected = faces.iter().flatten().all(|&q| dot(sub(q, p), n) <= 1e-9);
                    assert_eq!(scene.supporting(&scene.root, p, n), expected);
                }
            }
        }
        let p = [1., 0., 0.5];
        let field = Field::new(&scene, false, [p].into_iter());
        assert!(field.samples.buckets.is_empty());
        assert_eq!(field.exposure(&scene, p), 1.);
    }

    #[test]
    fn curved_bore_matches_rays_without_plane_or_candidate_shortcuts() {
        let mut faces = Vec::new();
        // Outer wall and recessed bore with opposite normals.
        for i in 0..96 {
            for radius in [1., 2.] {
                let at = |j, z| {
                    let (s, c) = (j as f64 * PI / 48.).sin_cos();
                    [radius * c, radius * s, z]
                };
                let (a, b, c, d) = (at(i, 0.), at(i + 1, 0.), at(i + 1, 2.), at(i, 2.));
                if radius == 2. {
                    faces.extend([[a, b, c], [c, d, a]]);
                } else {
                    faces.extend([[a, d, c], [c, b, a]]);
                }
            }
        }
        let scene = Scene::from_faces(&faces, false);
        let probes = [[1., 0., 1.], [2., 0., 1.], [0., 1., 0.15], [0., -2., 1.9]];
        for rear in [false, true] {
            let reduced = Field::new(&scene, rear, probes.into_iter());
            let mut reference = Field::new(
                &scene,
                rear,
                probes.into_iter().chain(std::iter::from_fn(|| None)),
            );
            reference.blockers.clear();
            for s in reference.samples.buckets.iter_mut().flatten() {
                s.value = OnceLock::new();
            }
            for p in probes {
                assert_eq!(reduced.exposure(&scene, p), reference.exposure(&scene, p));
            }
        }
    }
}
