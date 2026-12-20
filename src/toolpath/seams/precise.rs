//! Clip finished wall centerlines in the modifier's unit cube. Arc length
//! stays in bed coordinates, including when material scaling is anisotropic.
use super::{
    Band, Mesh, Plan, Point2, Start, Track, cross, dot, inner_choices, key, length, mix, sub,
};
use crate::{
    mesh::{Point, SeamTarget},
    toolpath::Section,
    walls::Seam,
};
use std::rc::{Rc, Weak};

mod zones;

pub(super) enum Pin {
    Fixed(Start),
    Nearest(Vec<(Start, f64)>),
    Follow(usize),
}

impl Pin {
    pub(super) fn resolve(&self, entry: Point2) -> Option<Start> {
        match self {
            Self::Fixed(start) => Some(*start),
            Self::Nearest(candidates) => {
                let score =
                    |(s, cost): &(Start, f64)| cost - super::gauss(length(s.point, entry), 0.005);
                candidates
                    .iter()
                    .min_by(|a, b| score(a).total_cmp(&score(b)))
                    .map(|x| x.0)
            }
            Self::Follow(_) => None,
        }
    }
}

const EPS: f64 = 1e-7;

struct Volume {
    target: SeamTarget,
    origin: Point,
    inverse: [Point; 3],
    bottom: f64,
    top: f64,
    used: bool,
}

pub(crate) struct Modifiers<'a> {
    paint: zones::Paint<'a>,
    volumes: Vec<Volume>,
    pub blocked: bool,
    instance_scale: f64,
    last: Option<(Weak<Section>, f64)>,
}

impl<'a> Modifiers<'a> {
    pub fn new(mesh: &'a Mesh, offset: Point2) -> Self {
        // The build item in an Orca 3MF uses single-precision coefficients.
        // Its norm can change ceil(length / step) at an integral multiple
        // of the sampling pitch. Apply this only to the subdivision count.
        let (s, c) = mesh.instance_z.to_radians().sin_cos();
        Self {
            paint: zones::Paint::new(mesh, offset),
            instance_scale: f64::from(s as f32).hypot(f64::from(c as f32)),
            last: None,
            blocked: false,
            volumes: mesh
                .seam_boxes()
                .map(|(spec, vertices)| {
                    let origin = vertices[0];
                    let [x, y, z] = [1, 2, 4].map(|i| sub(vertices[i], origin));
                    let det = dot(x, cross(y, z));
                    let inverse =
                        [cross(y, z), cross(z, x), cross(x, y)].map(|v| v.map(|c| c / det));
                    Volume {
                        target: spec.target,
                        origin: [origin[0] + offset[0], origin[1] + offset[1], origin[2]],
                        inverse,
                        bottom: vertices.iter().map(|v| v[2]).fold(f64::INFINITY, f64::min),
                        top: vertices
                            .iter()
                            .map(|v| v[2])
                            .fold(f64::NEG_INFINITY, f64::max),
                        used: false,
                    }
                })
                .collect(),
        }
    }

    /// Two layers can share pins or whole move lists only if every
    /// active clipping volume has the same horizontal cross section.
    pub fn same(&self, a: f64, b: f64) -> bool {
        self.paint.empty()
            && self
                .volumes
                .iter()
                .all(|v| match (v.active(a), v.active(b)) {
                    (false, false) => true,
                    (true, true) => v.inverse.iter().any(|row| row[0] == 0. && row[1] == 0.),
                    _ => false,
                })
    }

    pub fn can_align_paint(&self) -> bool {
        self.volumes.is_empty() && self.paint.has_green
    }

    pub fn align_paint(
        &mut self,
        bands: &std::collections::VecDeque<Band>,
        planes: &crate::slice::Planes,
    ) {
        self.paint.align(bands, planes);
    }

    pub fn unused(&self) -> usize {
        self.volumes.iter().filter(|v| !v.used).count()
    }

    pub fn apply(&mut self, plan: &mut Plan, band: &Band, z: f64) {
        // Repeated prisms share the same finished tracks. Keep only a weak
        // reference, so a streamed section is released as soon as possible.
        if band.section.options.seam != Seam::Random
            && (plan.layers.is_empty() || self.volumes.iter().all(|v| v.target.exact()))
            && let Some((section, prev)) = &self.last
            && section.as_ptr() == Rc::as_ptr(&band.section)
            && self.same(*prev, z)
        {
            return;
        }
        self.last = Some((Rc::downgrade(&band.section), z));
        let pins = &mut plan.pins;
        pins.clear();
        let Some(outer) = band.section.walls.first() else {
            return;
        };
        if self.paint.empty() && !self.volumes.iter().any(|v| v.active(z)) {
            return;
        }
        let mut pinned = Vec::new();
        for (i, path) in outer.iter().enumerate().filter(|(_, path)| path.closed()) {
            let ring = Perimeter::new(path);
            let fixed = self
                .volumes
                .iter_mut()
                .filter(|v| v.target.exact() && v.active(z))
                .find_map(|v| {
                    let start = v.choose(&ring, z)?;
                    v.used = true;
                    Some(Pin::Fixed(start))
                });
            let pin = fixed.or_else(|| {
                let automatic = plan
                    .layers
                    .get(band.index)
                    .and_then(|layer| layer.get(&key(0, path)));
                zones::select(self, &ring, band, z, automatic)
            });
            if let Some(pin) = pin {
                if band.section.walls.len() > 1
                    && let Some(start) = pin.resolve([0.; 2])
                {
                    pinned.push((i, path, start));
                }
                pins.insert(key(0, path), pin);
            }
        }
        if !pinned.is_empty() {
            inner_choices(band, false, pinned, |k, s, i| {
                let pin = if matches!(pins.get(&key(0, &outer[i])), Some(Pin::Nearest(_))) {
                    Pin::Follow(i)
                } else {
                    Pin::Fixed(s)
                };
                pins.insert(k, pin);
            });
        }
    }
}

// One arc-length table shared by every modifier touching this ring.
struct Perimeter<'a> {
    path: &'a Track,
    distances: Vec<f64>,
    total: f64,
}

impl<'a> Perimeter<'a> {
    fn new(path: &'a Track) -> Self {
        let mut distances = Vec::with_capacity(path.widths.len());
        let mut total = 0.;
        for pair in path.points.windows(2) {
            distances.push(total);
            total += length(pair[0], pair[1]);
        }
        Self {
            path,
            distances,
            total,
        }
    }

    fn at(&self, d: f64) -> Start {
        let d = d.rem_euclid(self.total);
        let edge = self
            .distances
            .partition_point(|&x| x <= d)
            .saturating_sub(1);
        let (a, b) = (self.path.points[edge], self.path.points[edge + 1]);
        let t = ((d - self.distances[edge]) / length(a, b).max(1e-15)).clamp(0., 1.);
        Start {
            edge,
            point: mix(a, b, t),
        }
    }
}

impl Volume {
    fn active(&self, z: f64) -> bool {
        // A horizontal section on a shared face belongs to the lower volume.
        z > self.bottom + EPS && z <= self.top + EPS
    }

    fn intervals(&self, ring: &Perimeter, z: f64) -> Vec<[f64; 2]> {
        let path = ring.path;
        let local = |[x, y]: Point2| {
            let delta = sub([x, y, z], self.origin);
            self.inverse.map(|row| dot(row, delta))
        };
        let mut intervals: Vec<[f64; 2]> = Vec::new();

        let mut a = local(path.points[0]);
        for (&total, pair) in ring.distances.iter().zip(path.points.windows(2)) {
            let b = local(pair[1]);
            let d = length(pair[0], pair[1]);
            if let Some([l, r]) = clip(a, b) {
                let (lo, hi) = (total + l * d, total + r * d);
                if hi - lo > EPS {
                    if let Some(last) = intervals.last_mut()
                        && lo <= last[1] + EPS
                    {
                        last[1] = hi;
                    } else {
                        intervals.push([lo, hi]);
                    }
                }
            }
            a = b;
        }
        if intervals.len() > 1
            && intervals[0][0] < EPS
            && ring.total - intervals.last().unwrap()[1] < EPS
        {
            // A covered corner can straddle vertex zero.
            intervals[0][0] = intervals.pop().unwrap()[0] - ring.total;
        }
        intervals
    }

    fn choose(&self, ring: &Perimeter, z: f64) -> Option<Start> {
        let intervals = self.intervals(ring, z);
        if intervals.is_empty() || intervals[0][1] - intervals[0][0] >= ring.total - EPS {
            return None;
        }
        let clockwise = ring.path.is_hole();
        let mut best: Option<(f64, Start)> = None;
        for [lo, hi] in intervals {
            let d = match self.target {
                SeamTarget::Center => lo.midpoint(hi),
                SeamTarget::Left if !clockwise => lo,
                SeamTarget::Right if clockwise => lo,
                _ => hi,
            };
            let at = ring.at(d);
            let start = Start::on_edge(ring.path, at.edge, at.point);
            let span = hi - lo;
            let [x, y] = start.point;
            if best.is_none_or(|(prev, s)| {
                let [px, py] = s.point;
                span > prev + EPS
                    || ((span - prev).abs() <= EPS
                        && (y > py + EPS || ((y - py).abs() <= EPS && x < px)))
            }) {
                best = Some((span, start));
            }
        }
        best.map(|(_, s)| s)
    }
}

fn clip(a: Point, b: Point) -> Option<[f64; 2]> {
    let (mut lo, mut hi) = (0_f64, 1_f64);
    for (a, b) in a.into_iter().zip(b) {
        let delta = b - a;
        if delta.abs() < 1e-12 {
            if !(-1e-10..=1. + 1e-10).contains(&a) {
                return None;
            }
        } else {
            let (l, r) = (-a / delta, (1. - a) / delta);
            lo = lo.max(l.min(r));
            hi = hi.min(l.max(r));
            if lo >= hi {
                return None;
            }
        }
    }
    Some([lo, hi])
}
