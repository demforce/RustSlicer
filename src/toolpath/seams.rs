//! Choose seams on model geometry, before fuzzy resampling, reversing,
//! trimming and scarf generation. Shared sections can have different seams
//! at different heights, so none of this state belongs on Section.
use super::{Band, Track, length, mix};
use crate::{
    mesh::{Mesh, Point},
    slice::{Planes, Point2},
    walls::{Generator, Seam, WallSettings},
};
use geo::IsConvex;
use rayon::prelude::*;
use rstar::AABB;
use std::collections::{BTreeMap, VecDeque};

mod alignment;
mod precise;
pub(crate) use precise::Modifiers;
mod spline;
mod visibility;

const SNAP: f64 = 0.0015;
const MAX_PROBES: usize = 15_000;

pub(crate) fn needed(planes: &Planes, first: &Band) -> bool {
    let opts = first.section.options;
    if opts.seam == Seam::Random {
        return false;
    }
    // An isolated convex extrusion casts no shadows on its own sides
    // and its corners already coincide. Keep the streaming fast path.
    opts.staggered_inner_seams
        || !matches!(&first.section.material.0[..],
        [p] if p.interiors().is_empty() && p.exterior().is_convex() && planes.prism)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Start {
    edge: usize,
    pub point: Point2,
}

impl Start {
    pub fn vertex(path: &Track, edge: usize) -> Self {
        Self {
            edge,
            point: path.points[edge],
        }
    }

    pub fn insert(self, path: &mut Track) -> usize {
        if self.point == path.points[self.edge] {
            return self.edge;
        }
        let i = self.edge + 1;
        path.points.insert(i, self.point);
        path.widths.insert(i, path.widths[self.edge]);
        i
    }

    fn project_edge(path: &Track, edge: usize, target: Point2) -> Self {
        let (a, b) = (path.points[edge], path.points[edge + 1]);
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let t = ((target[0] - a[0]) * x + (target[1] - a[1]) * y) / (x * x + y * y).max(1e-18);
        Self::on_edge(path, edge, mix(a, b, t.clamp(0., 1.)))
    }

    fn on_edge(path: &Track, edge: usize, point: Point2) -> Self {
        if length(point, path.points[edge]) < SNAP {
            Self::vertex(path, edge)
        } else if length(point, path.points[edge + 1]) < SNAP {
            Self::vertex(path, (edge + 1) % path.widths.len())
        } else {
            Self { edge, point }
        }
    }

    pub(super) fn advance(mut self, path: &Track, distance: f64) -> Self {
        let n = path.widths.len();
        let mut left = distance % path.length();
        for _ in 0..=n {
            let b = path.points[self.edge + 1];
            let span = length(self.point, b);
            if left < span {
                return Self::on_edge(path, self.edge, mix(self.point, b, left / span));
            }
            left -= span;
            self = Self::vertex(path, (self.edge + 1) % n);
        }
        self
    }
}

// Rotate a closed extrusion without detaching the width of a segment
// from its endpoints. A cut inside an edge splits its bead in two.
pub(super) fn cut_nearest(path: &mut Track, target: Point2) {
    debug_assert!(path.closed());
    let split = project(path, target).insert(path);
    let n = path.widths.len();
    path.points[..n].rotate_left(split);
    path.widths.rotate_left(split);
    path.points[n] = path.points[0];
}

pub(super) fn project(path: &Track, target: Point2) -> Start {
    path.points
        .windows(2)
        .enumerate()
        .map(|(edge, _)| Start::project_edge(path, edge, target))
        .min_by(|a, b| length(a.point, target).total_cmp(&length(b.point, target)))
        .unwrap()
}

fn gauss(x: f64, scale: f64) -> f64 {
    (1. / (1. + scale * x * x)).exp_m1() / 1_f64.exp_m1()
}

fn penalty(turn: f64) -> f64 {
    gauss(turn, 3.) + 1. / (2. + (-turn).exp())
}

// Classic offsets come out of the scanline sweep with the loop cut
// just after the lowest Y extremum. Recover this index independently
// of the boolean library's choice of first vertex. Arachne starts its
// extrusion lines on the skeleton and does not share this ordering.
fn classic_cut(path: &Track) -> usize {
    let n = path.widths.len();
    let p = &path.points;
    let low = (0..n)
        .min_by(|&i, &j| {
            p[i][1]
                .total_cmp(&p[j][1])
                .then(p[j][0].total_cmp(&p[i][0]))
        })
        .unwrap();
    (low + 1) % n
}

// The angle arms cover one nozzle diameter of *arc length*. At the
// Classic cut the two copies of the endpoint are separated by a virtual
// 0.1 mm edge in Orca's candidate polygon. It affects how many short
// facets contribute to the angle, never the printed length or flow.
const CLOSURE: f64 = 0.1;

fn arms(path: &Track, i: usize, nozzle: f64, cut: Option<usize>) -> [Point2; 2] {
    let n = path.widths.len();
    let a = path.points[i];
    [n - 1, 1].map(|step| {
        let mut j = i;
        let mut walked = 0.;
        for _ in 0..(n / 2).clamp(1, 64) {
            let prev = j;
            j = (j + step) % n;
            walked += length(path.points[prev], path.points[j]);
            if Some(j) == cut {
                walked += CLOSURE;
            }
            if walked >= nozzle {
                break;
            }
        }
        let b = path.points[j];
        let d = length(a, b).max(1e-12);
        [(b[0] - a[0]) / d, (b[1] - a[1]) / d]
    })
}

fn candidate_arms(path: &Track, i: usize, nozzle: f64, cut: Option<usize>) -> [Point2; 2] {
    let [back, next] = arms(path, i, nozzle, cut);
    if Some(i) != cut {
        return [back, next];
    }
    // Either occurrence of the closing vertex can win. Collapse the
    // pair to one site while preserving the better of its two scores.
    let [short_back, short_next] = arms(path, i, nozzle - CLOSURE, None);
    let first = [short_back, next];
    let last = [back, short_next];
    if penalty(angle(first)) <= penalty(angle(last)) {
        first
    } else {
        last
    }
}

struct Candidate {
    tangent: Point2,
    turn: f64,
    cost: f64,
}

struct Ring<'a> {
    path: &'a Track,
    ordinal: usize,
    hole: bool,
    reversed: bool,
    bounds: AABB<Point2>,
    candidates: Vec<Candidate>,
    best: usize,
    start: Option<Start>,
}

// Preserve the generator's cut at equal-cost rectangular corners.
// Classic hole offsets wind clockwise, starting on the opposite side.
// The Arachne cut on an interleaved frame is an approximation to the
// order of branches in the segment Voronoi sweep.
fn rectangle_cut(path: &Track, generator: Generator, overlap: bool) -> Option<usize> {
    let i = crate::walls::rectangular_start(&path.points, generator)?;
    if path.is_hole() || (generator == Generator::Arachne && overlap) {
        let p = &path.points;
        return (0..4).min_by(|&a, &b| {
            p[a][0]
                .total_cmp(&p[b][0])
                .then(p[b][1].total_cmp(&p[a][1]))
        });
    }
    Some(i)
}

// Round the combined score once, at the same precision used to rank
// Orca's seam candidates. Keep the samples and geometry in f64. Stable
// ordering prefers the first equally good layer. If several vertices on
// it tie, prefer a corner that stays hidden on more of the other layers.
fn rounded_seed(layers: &[Vec<Ring>], ring: usize) -> usize {
    let cost = |c: &Candidate| c.cost as f32;
    let score = layers
        .iter()
        .flat_map(|rings| &rings[ring].candidates)
        .map(cost)
        .fold(f32::INFINITY, f32::min);
    let first = layers
        .iter()
        .map(|rings| &rings[ring])
        .find(|r| r.candidates.iter().any(|c| cost(c) == score))
        .unwrap();
    let points = &first.path.points;
    (0..first.candidates.len())
        .filter(|&i| cost(&first.candidates[i]) == score)
        .map(|i| {
            let count = layers
                .iter()
                .filter(|rings| cost(&rings[ring].candidates[i]) == score)
                .count();
            (count, points[i][1], points[i][0], i)
        })
        .max_by(|a, b| a.partial_cmp(b).unwrap())
        .unwrap()
        .3
}

// Sharp bore corners can be farther from the mesh than the sample
// radius on some layers. Among corners tied on the seed layer, avoid
// jumping to full exposure while the opening is otherwise in shadow.
// Retain the usual loop cut when several corners are equally reliable.
fn sharp_seed(layers: &[Vec<Ring>], ring: usize, seed: &Ring) -> usize {
    let best = seed.candidates[seed.best].cost as f32;
    let rank = |i: usize| {
        let exposed = (1. + 0.6 * penalty(seed.candidates[i].turn)) as f32;
        let gaps = layers
            .iter()
            .filter(|rs| {
                let candidates = &rs[ring].candidates;
                candidates[i].cost as f32 >= exposed
                    && candidates.iter().any(|c| c.cost as f32 == best)
            })
            .count();
        (gaps, i != seed.best, seed.path.points[i][0])
    };
    (0..4)
        .filter(|&i| seed.candidates[i].cost as f32 == best)
        .map(|i| (rank(i), i))
        .min_by(|a, b| a.partial_cmp(b).unwrap())
        .unwrap()
        .1
}

// On a uniform frame every layer has a continuation at exactly the
// same vertex. Use the least exposed seed of each ring through the whole
// stack. A single noisy visibility estimate near a cap must not force a
// jump across the opening. Paint and local modifiers still apply later.
fn align_frame(layers: &mut [Vec<Ring>]) -> bool {
    if layers.len() < 6 || layers[0].len() != 2 || layers[0][0].hole == layers[0][1].hole {
        return false;
    }
    if !layers[1..].iter().all(|rings| {
        rings.len() == 2
            && rings.iter().zip(&layers[0]).all(|(a, b)| {
                a.hole == b.hole && a.path.points == b.path.points && a.path.widths == b.path.widths
            })
    }) {
        return false;
    }
    for i in 0..2 {
        let r = &layers[0][i];
        let seed = if r.hole && r.candidates.len() > 4 {
            rounded_seed(layers, i)
        } else {
            let seed = layers
                .iter()
                .map(|rings| &rings[i])
                .min_by(|a, b| {
                    a.candidates[a.best]
                        .cost
                        .total_cmp(&b.candidates[b.best].cost)
                })
                .unwrap();
            if r.hole && r.candidates.len() == 4 {
                sharp_seed(layers, i, seed)
            } else {
                seed.best
            }
        };
        for rings in layers.iter_mut() {
            rings[i].best = seed;
        }
    }
    true
}

impl Ring<'_> {
    // SeamPlacer assesses support independently of overhang flow and speed.
    // Measure the bead against a 45 degree slope on the previous section.
    // Prefer supported corners even in rear/nearest mode, but allow a seam
    // string to follow a neighbouring vertex within 10% of one bead.
    fn prefer_support(&mut self, lower: &crate::bridge::Mask, height: f64, mode: Seam) {
        let start = self.chosen();
        let overhang =
            |point, width: f64| (lower.signed_distance(point) + 0.65 * width - height).max(0.);
        let current = overhang(start.point, self.path.widths[start.edge]);
        if mode != Seam::Nearest && current == 0. {
            return;
        }
        let distances: Vec<_> = self
            .path
            .widths
            .iter()
            .enumerate()
            .map(|(i, &width)| overhang(self.path.points[i], width))
            .collect();
        let best = distances.iter().copied().fold(f64::INFINITY, f64::min);
        if !best.is_finite() {
            return;
        }
        if mode == Seam::Nearest {
            // The entry position is only known at emission time.
            for (i, (c, d)) in self.candidates.iter_mut().zip(distances).enumerate() {
                if d - best > 0.1 * self.path.widths[i] {
                    c.cost = f64::INFINITY;
                } else {
                    c.cost += d - best;
                }
            }
        } else if current - best > 0.1 * self.path.widths[start.edge] {
            let rank = |i: usize| {
                (
                    (self.candidates[i].cost * 1e6).round(),
                    -self.path.points[i][1],
                    length(start.point, self.path.points[i]),
                )
            };
            if let Some(i) = (0..distances.len())
                .filter(|&i| distances[i] <= best + 1e-6)
                .min_by(|&a, &b| rank(a).partial_cmp(&rank(b)).unwrap())
            {
                self.start = Some(Start::vertex(self.path, i));
            }
        }
    }

    fn choose(&mut self, center: Option<Point2>, rear: bool, prefer_left: bool) {
        let points = &self.path.points;
        // Allow a ray of uncertainty on each side of the corner. Prefer
        // the rear of the part for otherwise equivalent exposed corners.
        let min = self
            .candidates
            .iter()
            .map(|c| c.cost)
            .fold(f64::INFINITY, f64::min);
        let key = |i: usize| {
            let delta = self.candidates[i].cost - min;
            let cost = if rear && delta <= 2. / 50. + 1e-8 {
                0.
            } else {
                (delta * 1e6).round()
            };
            (
                cost,
                if rear { -points[i][1] } else { 0. },
                center.map_or(-points[i][1], |c| length(c, points[i])),
                // Classic hole offsets wind clockwise. Among equally
                // ranked rear corners the left one occurs first.
                if prefer_left {
                    points[i][0]
                } else {
                    -points[i][0]
                },
            )
        };
        self.best = (0..self.candidates.len())
            .min_by(|&a, &b| key(a).partial_cmp(&key(b)).unwrap())
            .unwrap();
    }

    fn chosen(&self) -> Start {
        self.start
            .unwrap_or_else(|| Start::vertex(self.path, self.best))
    }
}

fn angle([a, b]: [Point2; 2]) -> f64 {
    (a[1] * b[0] - a[0] * b[1]).atan2(-a[0] * b[0] - a[1] * b[1])
}

fn printed_angle([a, b]: [Point2; 2], reversed: bool) -> f64 {
    angle(if reversed { [b, a] } else { [a, b] })
}

fn inner(outer: &Track, seam: Start, path: &Track, nozzle: f64, stagger: bool) -> (Start, f64) {
    let mut foot = project(path, seam.point);
    let distance = length(seam.point, foot.point);
    let [a, b] = arms(outer, seam.edge, nozzle, None);
    let turn = angle([a, b]);
    let beta = (turn / 2.).cos();
    let mut depth = distance * beta / std::f64::consts::SQRT_2;
    if turn < -1e-6 && beta > 0.05 && seam.point == outer.points[seam.edge] {
        depth = distance * std::f64::consts::SQRT_2 / beta;
        // The angle sets the depth, but its direction uses the two
        // immediate chords. A full-nozzle arm across a fillet can pull
        // the inner seam past the tangent into the external wipe entry.
        let [a, b] = arms(outer, seam.edge, 0., None);
        let target = std::array::from_fn(|k| seam.point[k] - 0.5 * depth * (a[k] + b[k]));
        foot = project(path, target);
    }
    if stagger {
        foot = foot.advance(path, depth.max(path.widths[foot.edge]));
    }
    (foot, distance)
}

// Leading segment and size identify a candidate even on a copied layer.
type Key = (usize, usize, [u64; 2], [u64; 2]);
fn key(depth: usize, path: &Track) -> Key {
    (
        depth,
        path.widths.len(),
        path.points[0].map(f64::to_bits),
        path.points[1].map(f64::to_bits),
    )
}

#[derive(PartialEq)]
enum Choice {
    Fixed(Start),
    Nearest(Vec<f64>),
    // Resolve against the live entry point, including inside-out prints.
    Follow(usize),
}

#[derive(Default)]
pub(crate) struct Plan {
    layers: Vec<BTreeMap<Key, Choice>>,
    // Only the live layer, after any ledge-specific wall rebuild.
    pins: BTreeMap<Key, precise::Pin>,
}

impl Plan {
    pub fn same(&self, a: usize, b: usize) -> bool {
        self.layers.get(a) == self.layers.get(b)
    }

    pub(super) fn single_entry(&self, band: &Band, from: Point2) -> Option<Point2> {
        let [walls] = band.section.walls.as_slice() else {
            return None;
        };
        let [wall] = walls.as_slice() else {
            return None;
        };
        if !self.pins.is_empty() || !wall.closed() || band.section.options.fuzzy.enabled() {
            return None;
        }
        self.lookup(band, 0, wall, from).map(|start| start.point)
    }

    pub(super) fn pinned(&self, depth: usize, path: &Track) -> bool {
        !self.pins.is_empty() && self.pins.contains_key(&key(depth, path))
    }

    pub(super) fn lookup(
        &self,
        band: &Band,
        depth: usize,
        path: &Track,
        entry: Point2,
    ) -> Option<Start> {
        let k = key(depth, path);
        if let Some(pin) = self.pins.get(&k) {
            return match pin {
                precise::Pin::Follow(ordinal) => self.follow(band, depth, path, entry, *ordinal),
                _ => pin.resolve(entry),
            };
        }
        match self.layers.get(band.index)?.get(&k)? {
            // Reducing the wall count over a ledge can rebuild an inner
            // loop with the same leading edge and vertex count. Never
            // insert a point from the old loop into a different edge.
            Choice::Fixed(start) if depth > 0 && band.section.ledge => {
                let live = Start::project_edge(path, start.edge, start.point);
                (length(live.point, start.point) < SNAP).then_some(live)
            }
            Choice::Fixed(start) => Some(*start),
            Choice::Follow(ordinal) => self.follow(band, depth, path, entry, *ordinal),
            Choice::Nearest(costs) => {
                let score = |i: usize| costs[i] - gauss(length(path.points[i], entry), 0.005);
                let i = (0..costs.len())
                    .min_by(|&i, &j| score(i).total_cmp(&score(j)))
                    .unwrap();
                Some(Start::vertex(path, i))
            }
        }
    }

    fn follow(
        &self,
        band: &Band,
        depth: usize,
        path: &Track,
        entry: Point2,
        ordinal: usize,
    ) -> Option<Start> {
        let opts = band.section.options;
        let outer = band.section.walls.first()?.get(ordinal)?;
        let seam = self.lookup(band, 0, outer, entry)?;
        let (start, distance) = inner(outer, seam, path, opts.nozzle, opts.staggered_inner_seams);
        (distance <= 2. * (depth + 1) as f64 * opts.nozzle).then_some(start)
    }

    pub fn build(
        mesh: &Mesh,
        planes: &Planes,
        offset: Point2,
        bands: &VecDeque<Band>,
        twisted: bool,
    ) -> Self {
        let opts = bands[0].section.options;
        let mode = opts.seam;
        let count: usize = bands
            .iter()
            .flat_map(|b| b.section.walls.first().into_iter().flatten())
            .filter(|t| t.closed())
            .map(|r| r.widths.len())
            .sum();
        if count == 0 || count > crate::job::MAX_MOVES {
            return Self::default();
        }
        let mut layers: Vec<Vec<_>> = bands
            .iter()
            .map(|b| {
                b.section
                    .walls
                    .first()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .filter(|(_, t)| t.closed())
                    .map(|(ordinal, path)| {
                        let hole = path.is_hole();
                        Ring {
                            path,
                            ordinal,
                            hole,
                            reversed: b.section.reverse_at_seam(path, hole),
                            bounds: AABB::from_points(&path.points),
                            candidates: Vec::with_capacity(path.widths.len()),
                            best: 0,
                            start: None,
                        }
                    })
                    .collect()
            })
            .collect();
        // One closed medial wall borders both the outside and the bore.
        // Sample both surfaces regardless of the path winding.
        let thin_frame = opts.generator == Generator::Arachne
            && planes.prism
            && layers[0].len() == 1
            && matches!(&bands[0].section.material.0[..], [p] if crate::walls::frame::rectangle(p).is_some());
        let sampled = score(&mut layers, mesh, planes, offset, opts, count, thin_frame);
        let mut uniform_frame = true;
        for (rings, band) in layers.iter_mut().zip(bands) {
            let center = band.section.layout.as_ref().and_then(|l| l.seam_target);
            // Preserve a common tie direction for concentric islands.
            let concentric = band.section.layout.is_some() && center.is_none();
            let frame = match &band.section.material.0[..] {
                [poly] if planes.prism && mode == Seam::Aligned && center.is_none() => {
                    super::corners::frame_overlap(poly)
                }
                _ => None,
            };
            uniform_frame &= frame.is_some();
            // The roof above separate pillars can be a single exposed
            // rectangle. Apply the same equal-score cut as a standalone
            // rectangle, without overriding a less visible corner.
            let rectangle = frame.or_else(|| {
                (mode == Seam::Aligned && matches!(&rings[..], [r] if !r.hole)).then_some(false)
            });
            for r in rings {
                r.choose(
                    center.filter(|_| mode != Seam::Back),
                    mode == Seam::AlignedBack && !sampled,
                    r.hole && opts.generator == Generator::Classic && !concentric,
                );
                // When the two ends of the rightmost branch tie,
                // preserve the lower-Y sweep cut on a lone outer wall.
                if thin_frame && frame == Some(false) && !r.hole {
                    let points = &r.path.points;
                    let best = r.candidates[r.best].cost as f32;
                    if let Some(i) = (0..r.candidates.len())
                        .filter(|&i| r.candidates[i].cost as f32 == best)
                        .max_by(|&a, &b| {
                            points[a][0]
                                .total_cmp(&points[b][0])
                                .then(points[b][1].total_cmp(&points[a][1]))
                        })
                    {
                        r.best = i;
                    }
                }
                if let Some(overlap) = rectangle
                    && let Some(i) = rectangle_cut(r.path, opts.generator, overlap)
                    && r.candidates[i].cost <= r.candidates[r.best].cost + 0.5e-6
                {
                    r.best = i;
                }
            }
        }
        if mode != Seam::Nearest && !(uniform_frame && align_frame(&mut layers)) {
            alignment::align(
                &mut layers,
                bands,
                mode,
                twisted,
                uniform_frame && thin_frame,
            );
        }
        // An unsupported corner on the underside of a ledge must not pull
        // the aligned seam away from the preferred cut on the entire roof.
        for (z, rings) in layers.iter_mut().enumerate().skip(1) {
            let band = &bands[z];
            let lower = bands[z - 1].section.outline();
            let current = band.section.outline();
            if !rings.is_empty() && !std::ptr::eq(lower, current) && lower != current {
                let support = crate::bridge::Mask::new(lower);
                for ring in rings {
                    ring.prefer_support(&support, band.thickness, mode);
                }
            }
        }
        Self {
            pins: Default::default(),
            layers: layers
                .into_iter()
                .zip(bands)
                .map(|(rings, band)| for_layer(rings, band))
                .collect(),
        }
    }
}

fn inner_choices<'a>(
    band: &Band,
    rings: impl IntoIterator<Item = (usize, &'a Track, Start)>,
    mut emit: impl FnMut(Key, Start, usize),
) {
    let opts = band.section.options;
    let nozzle = opts.nozzle;
    // An adjacent island can be closer than the opposite
    // side of this island, especially with several shells.
    let island = |path: &Track| {
        band.section
            .layout
            .as_ref()
            .map_or(0, |l| l.island(&band.section.material, path.points[0]))
    };
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    if band.section.walls.len() > 1 {
        for (i, path, start) in rings {
            groups
                .entry((island(path), path.is_hole()))
                .or_default()
                .push((i, path, start));
        }
    }
    for (depth, paths) in band.section.walls.iter().enumerate().skip(1) {
        for path in paths.iter().filter(|p| p.closed()) {
            let Some(outer) = groups.get(&(island(path), path.is_hole())) else {
                continue;
            };
            let reach = 2. * (depth + 1) as f64 * nozzle;
            if let Some((start, _, ordinal)) = outer
                .iter()
                .map(|&(i, track, seam)| {
                    let (start, distance) =
                        inner(track, seam, path, nozzle, opts.staggered_inner_seams);
                    (start, distance, i)
                })
                .filter(|&(_, distance, _)| distance <= reach)
                .min_by(|a, b| a.1.total_cmp(&b.1))
            {
                emit(key(depth, path), start, ordinal);
            }
        }
    }
}

fn for_layer(rings: Vec<Ring>, band: &Band) -> BTreeMap<Key, Choice> {
    let opts = band.section.options;
    let mode = opts.seam;
    let mut choices = BTreeMap::new();
    inner_choices(
        band,
        rings.iter().map(|r| (r.ordinal, r.path, r.chosen())),
        |k, start, ordinal| {
            let choice = if mode == Seam::Nearest {
                Choice::Follow(ordinal)
            } else {
                Choice::Fixed(start)
            };
            choices.insert(k, choice);
        },
    );
    for ring in rings {
        let choice = if mode == Seam::Nearest {
            Choice::Nearest(ring.candidates.into_iter().map(|c| c.cost).collect())
        } else {
            Choice::Fixed(ring.chosen())
        };
        choices.insert(key(0, ring.path), choice);
    }

    choices
}

fn score(
    layers: &mut [Vec<Ring>],
    mesh: &Mesh,
    planes: &Planes,
    offset: Point2,
    opts: WallSettings,
    count: usize,
    thin_frame: bool,
) -> bool {
    let mode = opts.seam;
    let nozzle = opts.nozzle;
    let scene = (mode != Seam::Back).then(|| visibility::Scene::new(mesh));
    let stride = count.div_ceil(MAX_PROBES);
    let mut probes = Vec::new();
    let mut id = 0;
    for (z, rings) in layers.iter_mut().enumerate() {
        for ring in rings {
            let cut = (opts.generator == Generator::Classic && !ring.hole)
                .then(|| classic_cut(ring.path));
            for (i, &p) in ring.path.points[..ring.path.widths.len()]
                .iter()
                .enumerate()
            {
                let [a, b] = candidate_arms(ring.path, i, nozzle, cut);
                // Score the turn in extrusion order. Keep the probe normals
                // in material order so they always point into open space.
                let turn = printed_angle([a, b], ring.reversed);
                let cost = match mode {
                    Seam::Back => -p[1],
                    Seam::Nearest => penalty(turn),
                    _ => 0.6 * penalty(turn),
                };
                if scene.is_some() && id % stride == 0 {
                    probes.push((
                        [p[0] - offset[0], p[1] - offset[1], planes.mesh_z(z)],
                        [a, b],
                    ));
                }
                ring.candidates.push(Candidate {
                    turn,
                    cost,
                    tangent: [b[0] - a[0], b[1] - a[1]],
                });
                id += 1;
            }
        }
    }
    // An axial flank probe cannot represent the field around an
    // enclosed bore, or the tilted rear normals of a sloping wall.
    let sampled = scene.as_ref().is_some_and(|scene| {
        // Where one connected mesh splits into separate islands the
        // roof or floor can shadow just one end of a wall. Centered
        // flank rays miss these differences even on four-sided loops.
        let split = mesh.shells.is_none()
            && layers
                .iter()
                .any(|rs| rs.iter().filter(|r| !r.hole).nth(1).is_some());
        // Keep direct flank probes for concentric Classic rings.
        // Arachne rounds the bore corners even on nested islands.
        let bore = (mesh.shells.is_none() || opts.generator == Generator::Arachne)
            && layers.iter().flatten().any(|r| r.hole);
        let slope = mode == Seam::AlignedBack && scene.has_sloped_faces();
        thin_frame || bore || (!planes.prism && (count >= 512 || split || slope))
    });
    if let Some(scene) = scene {
        let field = sampled.then(|| {
            visibility::Field::new(
                &scene,
                mode == Seam::AlignedBack,
                probes.iter().map(|p| p.0),
            )
        });
        let expose = |&(p, [a, b]): &([f64; 3], [Point2; 2])| {
            if let Some(field) = &field {
                return field.exposure(&scene, p);
            }
            let flank = |[x, y]: Point2, sign: f64| {
                let origin = [p[0] + x * 0.5 * nozzle, p[1] + y * 0.5 * nozzle, p[2]];
                scene.exposure(
                    origin,
                    [sign * y, -sign * x, 0.],
                    nozzle,
                    mode == Seam::AlignedBack,
                )
            };
            0.5 * (flank(a, -1.) + flank(b, 1.))
        };
        let values: Vec<_> = if probes.len() > 512 || (sampled && probes.len() >= 64) {
            probes.par_iter().with_min_len(32).map(expose).collect()
        } else {
            probes.iter().map(expose).collect()
        };
        // On dense meshes interpolate in contour order, never across
        // islands or from the last probe of the preceding layer.
        let mut first = 0usize;
        for ring in layers.iter_mut().flatten() {
            let n = ring.candidates.len();
            let start = first.div_ceil(stride) * stride;
            if start < first + n {
                let end = (first + n - 1) / stride * stride;
                for (i, c) in ring.candidates.iter_mut().enumerate() {
                    let j = (first + i).clamp(start, end);
                    let a = values[j / stride];
                    let b = values[j.div_ceil(stride)];
                    c.cost += a + (b - a) * ((j % stride) as f64 / stride as f64);
                }
            }
            first += n;
        }
    }
    sampled
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        a[j] * b[k] - a[k] * b[j]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_facet_at_classic_closure_has_the_same_turn_after_cyclic_rotation() {
        let mut points = [[0., 0.], [0.31, 0.01], [1., 0.25], [1., 2.], [-1., 1.]];
        for _ in 0..points.len() {
            let path = Track::uniform(points.iter().copied().chain([points[0]]).collect(), 0.4);
            let cut = classic_cut(&path);
            assert_eq!(path.points[cut], [0.31, 0.01]);
            let i = (cut + 4) % 5;
            let with_cut = candidate_arms(&path, i, 0.4, Some(cut))[1];
            let continuous = candidate_arms(&path, i, 0.4, None)[1];
            assert!((with_cut[1] / with_cut[0] - 0.01 / 0.31).abs() < 1e-10);
            assert!((continuous[1] / continuous[0] - 0.25).abs() < 1e-10);
            // At a larger nozzle the same short edge no longer spans an arm.
            assert_eq!(candidate_arms(&path, i, 0.5, Some(cut))[1], continuous);
            points.rotate_left(1);
        }
    }

    #[test]
    fn corner_arms_measure_length_along_the_contour() {
        let path = Track::uniform(
            vec![
                [0., 0.],
                [0.22, 0.],
                [0.22, 0.22],
                [1., 0.22],
                [1., 1.],
                [0., 1.],
                [0., 0.],
            ],
            0.4,
        );
        let direction = arms(&path, 0, 0.4, None)[1];
        // The chord is only 0.311 mm but the two facets cover 0.44 mm.
        assert!((direction[0] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-10);
        assert_eq!(direction[0], direction[1]);
    }

    #[test]
    fn inserted_seam_keeps_width_and_walks_across_the_closing_edge() {
        let mut path = Track {
            points: vec![[0., 0.], [2., 0.], [2., 1.], [0., 1.], [0., 0.]],
            widths: vec![0.31, 0.42, 0.5, 0.45],
        };
        let cut = project(&path, [0., 0.2]);
        let stagger = cut.advance(&path, 6.6);
        assert!(length(stagger.point, [0.4, 0.]) < 1e-8);
        let index = cut.insert(&mut path);
        assert_eq!(index, 4);
        assert_eq!(path.widths, [0.31, 0.42, 0.5, 0.45, 0.45]);
        assert!(path.closed());
        assert_eq!(path.length(), 6.);
        // At a micron from the endpoint use the vertex, even on the wrap.
        assert_eq!(project(&path, [0., 0.001]).edge, 0);
        cut_nearest(&mut path, [3., 0.5]);
        assert_eq!(path.points[0], [2., 0.5]);
        assert_eq!(path.widths, [0.42, 0.5, 0.45, 0.45, 0.31, 0.42]);
        assert!(path.closed());
        assert_eq!(path.length(), 6.);
    }
}
