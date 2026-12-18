//! Unsupported points on a vertical scan lattice. Work in integer
//! nanometers relative to the object center, including for the tie-break.
use super::{Region, hash, norm};
use geo::{BoundingRect, Coord, Line};
use rstar::{PointDistance, RTree};
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Sample {
    p: Coord,
    depth: i64,
    priority: u8,
}

fn merge(samples: &mut [Sample], split: usize, radius: i64, scratch: &mut Vec<Sample>) {
    scratch.clear();
    let (a, b) = samples.split_at(split);
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if b[j].earlier(a[i], radius) {
            scratch.push(b[j]);
            j += 1;
        } else {
            scratch.push(a[i]);
            i += 1;
        }
    }
    scratch.extend_from_slice(&a[i..]);
    scratch.extend_from_slice(&b[j..]);
    samples.copy_from_slice(scratch);
}

impl Sample {
    fn earlier(self, other: Self, radius: i64) -> bool {
        if self.depth.abs_diff(other.depth) > radius as u64 {
            self.depth < other.depth
        } else {
            self.priority < other.priority
        }
    }
}

// The radius-based preference isn't transitive, so it isn't a valid
// comparator for slice::sort. Use a fixed stable merge schedule matching
// the Linux reference, with insertion runs of seven in each half.
fn prioritize(samples: &mut [Sample], radius: i64) {
    let n = samples.len().div_ceil(2);
    let mut scratch = Vec::with_capacity(samples.len());
    for half in samples.chunks_mut(n.max(1)) {
        for run in half.chunks_mut(7) {
            for i in 1..run.len() {
                let item = run[i];
                let mut k = if item.earlier(run[0], radius) { 0 } else { i };
                while k > 0 && item.earlier(run[k - 1], radius) {
                    k -= 1;
                }
                run[k..=i].rotate_right(1);
            }
        }
        let mut step = 7;
        while step < half.len() {
            for part in half.chunks_mut(2 * step) {
                if part.len() > step {
                    merge(part, step, radius, &mut scratch);
                }
            }
            step *= 2;
        }
    }
    if samples.len().is_multiple_of(2) {
        merge(samples, n, radius, &mut scratch);
    } else {
        scratch.clear();
        scratch.extend_from_slice(&samples[n..]);
        let (mut i, mut j) = (n, scratch.len());
        while j > 0 {
            if i > 0 && scratch[j - 1].earlier(samples[i - 1], radius) {
                i -= 1;
                samples[i + j] = samples[i];
            } else {
                j -= 1;
                samples[i + j] = scratch[j];
            }
        }
    }
}

pub(super) fn tips(roof: &Region, radius: f64) -> Result<Vec<Coord>, String> {
    let Some(bounds) = roof.bounding_rect() else {
        return Ok(vec![]);
    };
    let step = (radius / 6.).floor();
    let first = bounds.min().x;
    let mut samples = vec![];
    let mut work = 40_000_000usize;
    for poly in roof {
        let Some(b) = poly.bounding_rect() else {
            continue;
        };
        let edges: Vec<Line> = std::iter::once(poly.exterior())
            .chain(poly.interiors())
            .flat_map(|r| r.lines())
            .collect();
        let tree = RTree::bulk_load(edges);
        let mut cuts = vec![];
        let left = ((b.min().x - first) / step).ceil() as i64;
        let right = ((b.max().x - first) / step).ceil() as i64;
        for i in left..right {
            let x = first + i as f64 * step;
            cuts.clear();
            let ray = Line::new([x, b.min().y], [x, b.max().y]);
            for edge in tree.locate_in_envelope_intersecting(&rstar::RTreeObject::envelope(&ray)) {
                work = work.checked_sub(1).ok_or(super::LIMIT)?;
                if (edge.start.x <= x) != (edge.end.x <= x) {
                    cuts.push((edge.start.y + edge.dy() * (x - edge.start.x) / edge.dx()).round());
                }
            }
            cuts.sort_unstable_by(f64::total_cmp);
            for span in cuts.chunks_exact(2) {
                let mut y = ((span[0] / step).floor() + 1.) * step;
                while y < span[1] {
                    if samples.len() >= 2_000_000 {
                        return Err("Griglia Lightning troppo complessa.".into());
                    }
                    let p = Coord { x, y };
                    let nearest = tree.nearest_neighbor(&p.into()).unwrap();
                    samples.push(Sample {
                        p,
                        depth: nearest.distance_2(&p.into()).sqrt() as i64,
                        priority: (hash(p) % 191) as u8,
                    });
                    y += step;
                }
            }
        }
    }
    prioritize(&mut samples, radius as i64);
    Ok(samples.into_iter().map(|s| s.p).collect())
}

#[derive(Default)]
// Sparse 8 x 8 tiles avoid allocating a dense bitmap across the
// empty space between disconnected bodies.
pub(super) struct Covered(HashMap<(i64, i64), u64>);

impl Covered {
    // At the rim of a support disk, test the grid cell corner as well
    // as the actual sample. Keep the samples beside the branch whose
    // corners lie outside the disk and project onto its interior.
    pub(super) fn contains(&self, tip: Coord, origin: Coord, radius: f64) -> bool {
        let q = (tip - origin) / (radius / 6.).floor();
        let (x, y) = (q.x as i64, q.y as i64);
        self.0
            .get(&(x >> 3, y >> 3))
            .is_some_and(|bits| bits & (1 << ((x & 7) + 8 * (y & 7))) != 0)
    }
    pub(super) fn mark(&mut self, tip: Coord, base: Coord, origin: Coord, radius: f64) {
        let step = (radius / 6.).floor();
        let q = (tip - origin) / step;
        let (x, y) = (q.x as i64, q.y as i64);
        let v = tip - base;
        let len = norm(v);
        for dx in -6..=6 {
            for dy in -6..=6 {
                if dx * dx + dy * dy > 36 {
                    continue;
                }
                let corner = origin
                    + Coord {
                        x: (x + dx) as f64,
                        y: (y + dy) as f64,
                    } * step;
                if norm(corner - tip) > radius {
                    let delta = corner - base;
                    let proj = delta.x * v.x + delta.y * v.y;
                    if (0.0..=len * len).contains(&proj)
                        && (delta.x * v.y - delta.y * v.x).abs() * radius > len
                    {
                        continue;
                    }
                }
                let (i, j) = (x + dx, y + dy);
                *self.0.entry((i >> 3, j >> 3)).or_default() |= 1 << ((i & 7) + 8 * (j & 7));
            }
        }
    }
}
