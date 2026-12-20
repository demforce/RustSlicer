//! Route bundles before offsetting. In the rotating sweep frame every
//! stroke moves to the right. At a crossing the highest and lowest slopes
//! exchange destinations, keeping neighboring bundles in vertical order.
use super::LIMIT;
use geo::{
    Coord, Line, LineString, MultiLineString, Simplify,
    line_intersection::{LineIntersection, line_intersection},
};
use rstar::{RTree, RTreeObject, primitives::GeomWithData};

const EPS: f64 = 0.002;
fn length(d: Coord) -> f64 {
    d.x.hypot(d.y)
}
fn direction(line: &Line) -> Coord {
    line.delta() * (1. / length(line.delta()))
}

struct Crossing {
    p: Coord,
    lines: Vec<usize>,
}

// Indexing the finite chords avoids testing all pairs. Three lines
// meeting at a common vertex form a single event with a straight middle.
fn crossings(rows: &[Line], budget: usize) -> Result<Vec<Crossing>, String> {
    let index = RTree::bulk_load(
        rows.iter()
            .enumerate()
            .map(|(i, &l)| GeomWithData::new(l, i))
            .collect(),
    );
    let mut hits = vec![];
    for (i, &l) in rows.iter().enumerate() {
        for n in index.locate_in_envelope_intersecting(&l.envelope()) {
            let j = n.data;
            if j <= i {
                continue;
            }
            if let Some(LineIntersection::SinglePoint {
                intersection: p, ..
            }) = line_intersection(l, rows[j])
                && [l, rows[j]]
                    .iter()
                    .all(|l| length(p - l.start) > EPS && length(p - l.end) > EPS)
            {
                if hits.len() >= budget {
                    return Err(LIMIT.into());
                }
                hits.push((p, i, j));
            }
        }
    }
    hits.sort_unstable_by(|a, b| {
        a.0.x
            .total_cmp(&b.0.x)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    let mut result: Vec<Crossing> = vec![];
    let mut last = vec![None::<usize>; rows.len()];
    for (p, i, j) in hits {
        let id = [last[i], last[j]]
            .into_iter()
            .flatten()
            .find(|&k| length(result[k].p - p) < EPS)
            .unwrap_or_else(|| {
                result.push(Crossing {
                    p,
                    lines: Vec::with_capacity(3),
                });
                result.len() - 1
            });
        for k in [i, j] {
            if last[k] != Some(id) {
                result[id].lines.push(k);
                last[k] = Some(id);
            }
        }
    }
    Ok(result)
}

#[derive(Clone, Copy)]
struct Bend {
    p: Coord,
    slope: f64,
    sign: f64,
    offset: f64,
    other: usize,
    sharp: bool,
    push: Option<f64>,
}

// A bend is flattened by a line parallel to the angle bisector. Clamp
// the local section of the profile against it, inserting exact crossings.
fn bevel(path: &mut Vec<Coord>, bend: Bend, offset: f64, range: [f64; 2]) {
    let signed = |p: Coord| offset - bend.sign * (p.y - bend.p.y - bend.slope * (p.x - bend.p.x));
    let lo = path.partition_point(|p| p.x < range[0]).saturating_sub(1);
    let hi = (path.partition_point(|p| p.x <= range[1]) + 1).min(path.len());
    let mut patch = vec![];
    for pair in path[lo..hi].windows(2) {
        let (p, q) = (pair[0], pair[1]);
        let (a, b) = (signed(p), signed(q));
        let at = |t: f64| p + (q - p) * t;
        let inside = |x: f64| range[0] <= x && x <= range[1];
        if inside(p.x) && a > 0. {
            patch.push(Coord {
                x: p.x,
                y: p.y + bend.sign * a,
            });
        } else {
            patch.push(p);
        }
        if (a > 0.) != (b > 0.) {
            let mid = at(a / (a - b));
            if inside(mid.x) {
                patch.push(mid);
            }
        }
    }
    let mut end = path[hi - 1];
    if end.x <= range[1] && signed(end) > 0. {
        end.y += bend.sign * signed(end);
    }
    patch.push(end);
    path.splice(lo..hi, patch);
}

struct Route {
    start: Coord,
    end: Coord,
    bends: Vec<usize>,
}

impl Route {
    fn shape(&self, bends: &[Bend], width: f64) -> LineString {
        let mut path = vec![self.start];
        path.extend(self.bends.iter().map(|&i| bends[i].p));
        path.push(self.end);
        // The small triangular regions require oblique cuts first, then
        // horizontal cuts at their tips and finally the displaced neighbors.
        for stage in 0..3 {
            for (k, &i) in self.bends.iter().enumerate() {
                let b = bends[i];
                let neighbor = |delta: isize| {
                    self.bends
                        .get(k.wrapping_add_signed(delta))
                        .map(|&j| bends[j])
                };
                let mut lower = b.p.x - 4. * width;
                let mut upper = b.p.x + 4. * width;
                if !b.sharp {
                    if let Some(prev) = neighbor(-1)
                        && prev.sign != b.sign
                    {
                        lower = lower.max(prev.p.x);
                    }
                    if let Some(next) = neighbor(1)
                        && next.sign != b.sign
                    {
                        upper = upper.min(next.p.x);
                    }
                }
                if stage == usize::from(b.sharp) {
                    bevel(&mut path, b, b.offset * b.slope.hypot(1.), [lower, upper]);
                } else if stage == 2 && !b.sharp {
                    let neighbor_path = &bends[b.other];
                    if let Some(level) = neighbor_path.push {
                        bevel(
                            &mut path,
                            Bend {
                                p: Coord { x: b.p.x, y: level },
                                slope: 0.,
                                ..b
                            },
                            0.,
                            [lower, upper],
                        );
                    }
                }
            }
        }
        LineString(path).simplify(0.000002)
    }
}

pub(super) fn route(
    rows: MultiLineString,
    group: usize,
    bead: f64,
    count: u8,
    budget: usize,
) -> Result<MultiLineString, String> {
    let width = bead * f64::from(count);
    let (sin, cos) = ((group % 3) as f64 * std::f64::consts::FRAC_PI_3).sin_cos();
    let rotate = |p: Coord, s: f64| Coord {
        x: cos * p.x - s * p.y,
        y: s * p.x + cos * p.y,
    };
    let rows: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            let a = rotate(row.0[0], -sin);
            let b = rotate(row.0[1], -sin);
            if length(b - a) < EPS {
                return None;
            }
            Some(if a.x < b.x {
                Line::new(a, b)
            } else {
                Line::new(b, a)
            })
        })
        .collect();
    let mut routes: Vec<_> = rows
        .iter()
        .map(|l| Route {
            start: l.start,
            end: l.end,
            bends: vec![],
        })
        .collect();
    let mut bends = vec![];
    let mut active: Vec<_> = (0..rows.len()).collect();
    for mut hit in crossings(&rows, budget)? {
        hit.lines
            .sort_by(|&a, &b| direction(&rows[a]).y.total_cmp(&direction(&rows[b]).y));
        let first = hit.lines[0];
        let last = *hit.lines.last().unwrap();
        let delta = direction(&rows[last]) - direction(&rows[first]);
        if delta.y.abs() < 0.1 {
            continue;
        }
        let slope = -delta.x / delta.y;
        let offset = if hit.lines.len() > 2 {
            width
        } else {
            width * 0.5
        };
        for (row, sign) in [(first, 1.), (last, -1.)] {
            let path = &mut routes[active[row]];
            path.bends.push(bends.len());
            bends.push(Bend {
                p: hit.p,
                slope,
                sign,
                offset,
                other: bends.len() ^ 1,
                sharp: slope.abs() < 0.01,
                push: None,
            });
        }
        active.swap(first, last);
    }
    for (i, &id) in active.iter().enumerate() {
        routes[id].end = rows[i].end;
    }
    // If the tip reaches the base of its triangle before half the
    // bundle width, transfer the remaining distance to the opposite side.
    for path in &routes {
        for (k, &i) in path.bends.iter().enumerate() {
            let b = bends[i];
            if !b.sharp {
                continue;
            }
            for &j in path.bends[k.saturating_sub(1)..(k + 2).min(path.bends.len())].iter() {
                let next = bends[j];
                if b.sign == next.sign {
                    continue;
                }
                let room = ((next.p.y - b.p.y) * b.sign).max(0.);
                if room < bends[i].offset {
                    bends[i].offset = room;
                    bends[b.other].offset = width - room;
                }
            }
        }
    }
    for path in &routes {
        for pair in path.bends.windows(2) {
            let (mut i, mut j) = (pair[0], pair[1]);
            if !bends[i].sharp {
                std::mem::swap(&mut i, &mut j);
            }
            let b = bends[i];
            if b.sharp && !bends[j].sharp && b.sign != bends[j].sign {
                bends[j].push = Some(b.p.y + b.sign * (b.offset + width));
            }
        }
    }
    let mut paths = Vec::with_capacity(routes.len());
    let mut remaining = budget;
    for path in routes {
        let mut line = path.shape(&bends, width);
        remaining = remaining.checked_sub(line.0.len()).ok_or(LIMIT)?;
        for p in &mut line.0 {
            *p = rotate(*p, sin);
        }
        if line.0.len() >= 2 {
            paths.push(line);
        }
    }
    trim_ends(&mut paths, width, bead);
    paths.retain(|p| p.0.len() > 1);
    Ok(MultiLineString(paths))
}

// Cut a terminating bundle back to a half-bead overlap with a neighboring
// wall. The portion covered by multiple bends is a union of intervals.
fn trim_tip(path: &mut Vec<Coord>, walls: &RTree<Line>, radius: f64) {
    use crate::coverage;
    let mut spans = Vec::new();
    for i in 1..path.len() {
        let (a, b) = (path[i - 1], path[i]);
        let d = length(b - a);
        if d < 1e-8 {
            continue;
        }
        let bounds = coverage::bounds(a.into(), b.into(), radius);
        spans.clear();
        coverage::intervals(
            a.into(),
            b.into(),
            radius,
            walls.locate_in_envelope_intersecting(&bounds),
            |lo, hi| spans.push((lo, hi)),
        );
        spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut stop = 0.;
        for &(lo, hi) in &spans {
            if lo > stop + 1e-7 {
                break;
            }
            stop = stop.max(hi);
        }
        if stop < d - 1e-7 {
            path[i - 1] = a + (b - a) * (stop / d);
            path.drain(..i - 1);
            return;
        }
    }
    path.clear();
}

fn trim_ends(paths: &mut [LineString], width: f64, bead: f64) {
    use geo::{Euclidean, Length};
    let mut index = RTree::bulk_load(paths.iter().flat_map(|l| l.lines()).collect());
    let original = paths.to_vec();
    // Allow a second pass to reclaim material where a neighbor pulled
    // back, then resolve any remaining contacts without lengthening.
    for pass in 0..3 {
        for (i, path) in paths.iter_mut().enumerate() {
            for edge in path.lines() {
                index.remove(&edge);
            }
            if pass == 1 {
                path.clone_from(&original[i]);
            }
            for _ in 0..2 {
                trim_tip(&mut path.0, &index, width - 0.5 * bead);
                path.0.reverse();
            }
            if Euclidean.length(&*path) < width {
                path.0.clear();
            }
            for edge in path.lines() {
                index.insert(edge);
            }
        }
    }
}
