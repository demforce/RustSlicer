//! Preferences act on points, including both ends of an interval. Classify
//! outgoing edges separately for sampling, so a boundary never gives its
//! priority to the entire next edge.
use super::{Band, EPS, Modifiers, Perimeter, Pin, Seam, SeamTarget, Start};
use crate::{
    toolpath::seams::{angle, arms, penalty},
    walls,
};

mod paint;
pub(super) use paint::Paint;

const GUARD: f64 = 0.001;
const STEP: f64 = 0.2;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Blocked,
    Normal,
    Enforced,
}

struct Sample {
    at: f64,
    point: Priority,
    after: Priority,
}

struct Zone {
    lo: f64,
    hi: f64,
    rank: Priority,
    sampled: bool,
}

fn samples(ring: &Perimeter, zones: &[Zone], painted: usize, scale: f64) -> Vec<Sample> {
    let total = ring.total;
    let mut cuts = ring.distances.clone();
    let hole = painted > 0 && ring.path.is_hole();
    for (i, &Zone { lo, hi, rank, .. }) in zones.iter().enumerate() {
        if hi - lo >= total - EPS {
            continue;
        }
        if i < painted {
            let next = zones[..painted]
                .get(i + 1)
                .filter(|v| v.rank == rank)
                .unwrap_or_else(|| zones[..painted].iter().find(|v| v.rank == rank).unwrap());
            let gap = (next.lo - hi).rem_euclid(total);
            cuts.extend([lo, hi, hi + gap * 0.5].map(|s| s.rem_euclid(total)));
            if !zones[i].sampled {
                cuts.push(lo.midpoint(hi).rem_euclid(total));
            }
            if rank == Priority::Blocked {
                let guard = (2. * GUARD).min(gap * 0.25);
                cuts.extend([hi + guard, next.lo - guard].map(|s| s.rem_euclid(total)));
            } else {
                let step = STEP.max(total / 65536.);
                let mut d = step;
                while d < hi - lo - GUARD {
                    let s = if hole { hi - d } else { lo + d };
                    cuts.push(s.rem_euclid(total));
                    d += step;
                }
            }
            continue;
        }
        let guard = GUARD.min((total - (hi - lo)) * 0.25);
        cuts.extend([lo - guard, lo, hi, hi + guard].map(|s| s.rem_euclid(total)));
    }
    // A computed midpoint can precede the actual vertex by a few
    // nanometres. Deduplication must preserve the original edge index
    // or the vertex loses its angle and becomes a straight sample.
    if painted != 0 {
        for d in &mut cuts[ring.distances.len()..] {
            let i = ring.distances.partition_point(|&v| v < *d - EPS);
            let vertex = ring.distances.get(i).copied().unwrap_or(total);
            if (vertex - *d).abs() < EPS {
                *d = if vertex == total { 0. } else { vertex };
            }
        }
    }
    cuts.sort_unstable_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < EPS);
    let mut vertices: Vec<_> = cuts
        .iter()
        .map(|&at| Sample {
            at,
            point: Priority::Normal,
            after: Priority::Normal,
        })
        .collect();
    // Zones are already in reverse object order. A wrapping interval is
    // stored with a negative start so the loop origin lies in its interior.
    for &Zone { lo, hi, rank, .. } in zones {
        for offset in [0., total] {
            let (a, b) = (lo + offset, hi + offset);
            if a >= total - EPS {
                continue;
            }
            let start = cuts.partition_point(|&x| x < a - EPS);
            let stop = cuts.partition_point(|&x| x <= b + EPS);
            for v in &mut vertices[start..stop] {
                v.point = rank;
                if v.at < b - EPS {
                    v.after = rank;
                }
            }
        }
        if hi >= total - EPS {
            vertices[0].point = rank;
        }
    }
    if painted == zones.len() {
        // Already stepped from the exact paint boundary. Subdividing
        // again would bias the sample count on rotated instances.
        return vertices;
    }
    // Bound the extra samples even for a long winding contour. No extra
    // extrusion moves are created by this sampling.
    let step = STEP.max(total / 65536.);
    let mut result = Vec::with_capacity(vertices.len());
    for (i, v) in vertices.into_iter().enumerate() {
        let span = cuts.get(i + 1).copied().unwrap_or(total) - v.at;
        let count = if v.after == Priority::Enforced {
            ((span * scale - 1e-10) / step).ceil().max(1.) as usize
        } else {
            1
        };
        let at = v.at;
        result.push(v);
        for j in 1..count {
            result.push(Sample {
                at: at + span * j as f64 / count as f64,
                point: Priority::Enforced,
                after: Priority::Enforced,
            });
        }
    }
    result
}

// The longest continuous patch is measured by number of eligible points.
// On a sharp patch choose its middle corner, otherwise its middle sample.
fn central(
    points: &[Sample],
    turn: &[f64],
    painted: &[Zone],
    total: f64,
    repeat_cut: bool,
) -> Option<usize> {
    let n = points.len();
    let first = points.iter().position(|p| p.point != Priority::Enforced)?;
    let mut best = (0, 0);
    let mut run = 0;
    for j in first + 1..=first + n {
        if points[j % n].point == Priority::Enforced {
            run += 1;
        } else {
            if run > best.1 {
                best = (j - run, run);
            }
            run = 0;
        }
    }
    let (begin, count) = best;
    if count == 0 {
        return None;
    }
    // Several adjacent nozzle-length measurements can describe a single
    // corner. Keep its peak so an extra sample cannot push the seam off it.
    let mut peaks: Vec<usize> = Vec::new();
    let mut in_corner = false;
    for j in begin..begin + count {
        let i = j % n;
        let sharp = turn[i].abs() > 55_f64.to_radians();
        if sharp {
            if !painted.is_empty() {
                peaks.push(i);
                // Ordinary extrusion loops include both copies of the cut.
                // Count its angle twice without adding a zero-length move.
                if repeat_cut && i == 0 {
                    peaks.push(i);
                }
            } else if in_corner && let Some(last) = peaks.last_mut() {
                if turn[i].abs() > turn[*last].abs() {
                    *last = i;
                }
            } else {
                peaks.push(i);
            }
        }
        in_corner = sharp;
    }
    if peaks.is_empty() && !painted.is_empty() {
        let mut best = None;
        let mut centers = painted
            .iter()
            .filter(|v| v.rank == Priority::Enforced && !v.sampled)
            .map(|v| (v.lo.midpoint(v.hi).rem_euclid(total), v.hi - v.lo))
            .collect::<Vec<_>>();
        centers.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for j in begin..begin + count {
            let i = j % n;
            let at = points[i].at;
            let k = centers.partition_point(|&(d, _)| d < at - EPS);
            if let Some(&(mid, len)) = centers.get(k)
                && (at - mid).abs() < EPS
                && best.is_none_or(|(size, _)| len > size)
            {
                best = Some((len, i));
            }
        }
        if let Some((_, i)) = best {
            return Some(i);
        }
    }
    Some(
        peaks
            .get(peaks.len() / 2)
            .copied()
            .unwrap_or((begin + count / 2) % n),
    )
}

// Slide two arc-length cursors through the marked contour. Reusing the
// single-precision running distances preserves the comparison at exactly
// one nozzle diameter, including on densely sampled corners.
fn angles(starts: &[Start], nozzle: f64) -> Vec<f64> {
    let n = starts.len();
    let mut spans: Vec<_> = (0..n)
        .map(|i| super::length(starts[i].point, starts[(i + 1) % n].point) as f32)
        .collect();
    spans[n - 1] = spans[n - 1].max(0.1);
    let reach = (nozzle as f32).min(spans.iter().sum::<f32>() * 0.49);
    let (mut prev, mut next) = (n, n);
    let (mut before, mut after) = (0_f32, 0_f32);
    while prev > 0 && before < reach {
        prev -= 1;
        before += spans[prev];
    }
    (n..2 * n)
        .map(|i| {
            while prev + 1 < i && before - spans[prev % n] > reach {
                before -= spans[prev % n];
                prev += 1;
            }
            while next + 1 < i + n && after < reach {
                after += spans[next % n];
                next += 1;
            }
            let p = starts[i % n].point;
            let directions = [prev, next].map(|j| {
                let q = starts[j % n].point;
                [q[0] - p[0], q[1] - p[1]]
            });
            before += spans[i % n];
            after -= spans[i % n];
            angle(directions)
        })
        .collect()
}

fn random(ring: &Perimeter, samples: &[Sample], rank: Priority, z: f64) -> Option<Start> {
    // Choose by permitted arc length rather than vertex count. Exclude a
    // closed blocked endpoint even when the adjoining segment is neutral.
    let spans = || {
        samples.iter().enumerate().filter_map(|(i, a)| {
            if a.after != rank {
                return None;
            }
            let b = &samples[(i + 1) % samples.len()];
            let length = (b.at - a.at).rem_euclid(ring.total);
            let guard = GUARD.min(length * 0.25);
            let lo = a.at + if a.point != rank { guard } else { 0. };
            let hi = a.at + length - if b.point != rank { guard } else { 0. };
            (hi > lo).then_some((lo, hi - lo))
        })
    };
    let total = spans().map(|(_, d)| d).sum::<f64>();
    let [x, y] = ring.path.points[0];
    let seed = (x * 12.9898 + y * 78.233 + z * 133.3333).sin() * 43758.5453;
    let mut d = seed.abs().fract() * total;
    for (lo, span) in spans() {
        if d < span {
            return Some(ring.at(lo + d));
        }
        d -= span;
    }
    samples
        .iter()
        .find(|p| p.point == rank)
        .map(|p| ring.at(p.at))
}

pub(super) fn select(
    modifiers: &mut Modifiers,
    ring: &Perimeter,
    band: &Band,
    z: f64,
    automatic: Option<&super::super::Choice>,
) -> Option<Pin> {
    let mut zones = modifiers.paint.zones(ring, z);
    let painted = zones.len();
    for v in modifiers
        .volumes
        .iter_mut()
        .rev()
        .filter(|v| !v.target.exact() && v.active(z))
    {
        let rank = match v.target {
            SeamTarget::Enforced => Priority::Enforced,
            SeamTarget::Blocked => Priority::Blocked,
            SeamTarget::Neutral => Priority::Normal,
            _ => unreachable!(),
        };
        for [lo, hi] in v.intervals(ring, z) {
            if hi - lo < GUARD {
                continue;
            }
            v.used = true;
            zones.push(Zone {
                lo,
                hi,
                rank,
                sampled: false,
            });
        }
    }
    let opts = band.section.options;
    if painted == zones.len()
        && let Some(s) = modifiers.paint.fitted_start(ring, &zones, band)
    {
        return Some(Pin::Fixed(s));
    }
    // Uniform green paint has no effect unless a local override
    // restores neutral or blocked portions.
    if zones.is_empty()
        || (painted == 1
            && zones.len() == 1
            && zones[0].rank == Priority::Enforced
            && zones[0].hi - zones[0].lo >= ring.total - EPS)
    {
        return None;
    }
    let mut candidates = samples(ring, &zones, painted, modifiers.instance_scale);
    let rank = candidates.iter().map(|v| v.point).max()?;
    if rank == Priority::Blocked {
        modifiers.blocked = true;
        return None;
    }
    if rank == Priority::Normal
        && candidates
            .iter()
            .all(|v| v.point == rank && v.after == rank)
    {
        return None;
    }
    if opts.seam == Seam::Random {
        return random(ring, &candidates, rank, z).map(Pin::Fixed);
    }
    // Keep an automatic seam selected by 3D visibility and alignment
    // whenever it is still permitted and no enforced patch supersedes it.
    if rank == Priority::Normal
        && let Some(&super::super::Choice::Fixed(start)) = automatic
    {
        let d =
            ring.distances[start.edge] + super::length(ring.path.points[start.edge], start.point);
        let i = candidates
            .partition_point(|p| p.at <= d + EPS)
            .saturating_sub(1);
        let site = &candidates[i];
        let class = if (site.at - d).abs() <= EPS {
            site.point
        } else {
            site.after
        };
        if class == Priority::Normal {
            return Some(Pin::Fixed(start));
        }
    }
    let cut_corner = if painted > 0 && modifiers.volumes.is_empty() {
        super::super::rectangle_cut(ring.path, opts.generator, false)
    } else {
        None
    };
    let origin = cut_corner.unwrap_or_else(|| {
        walls::seam(
            ring.path,
            [0.; 2],
            None,
            band.index,
            crate::walls::WallSettings {
                seam: Seam::Aligned,
                ..opts
            },
        )
    });
    let cut = candidates.partition_point(|c| c.at < ring.distances[origin] - EPS);
    candidates.rotate_left(cut);
    let mut starts: Vec<_> = candidates.iter().map(|v| ring.at(v.at)).collect();
    // Paint marks are inserted after measuring the original perimeter.
    // They neither change the angle arms nor add any corners.
    let hole = ring.path.is_hole();
    let reversed = band.section.reverse_at_seam(ring.path, hole);
    let turn_at = |i| super::super::printed_angle(arms(ring.path, i, opts.nozzle, None), reversed);
    let mut turns = if painted > 0 {
        starts
            .iter()
            .map(|start| {
                let i = start.edge;
                if super::length(start.point, ring.path.points[i]) < EPS {
                    turn_at(i)
                } else {
                    0.
                }
            })
            .collect()
    } else {
        angles(&starts, opts.nozzle)
    };
    // Orca chooses the central enforcer in CCW order, even on a bore.
    if hole {
        candidates[1..].reverse();
        starts[1..].reverse();
        turns[1..].reverse();
    }
    if matches!(opts.seam, Seam::Aligned | Seam::AlignedBack)
        && let Some(i) = central(
            &candidates,
            &turns,
            &zones[..painted],
            ring.total,
            cut_corner.is_some(),
        )
    {
        return Some(Pin::Fixed(starts[i]));
    }
    // Preserve the per-layer visibility field on a painted bore. Extra
    // samples have no corner penalty in the field, only the interpolated
    // exposure of their two neighbours.
    let exposure = match automatic {
        Some(super::super::Choice::Nearest(costs)) if painted > 0 && hole => Some(
            costs
                .iter()
                .enumerate()
                .map(|(i, c)| c - penalty(turn_at(i)))
                .collect::<Vec<_>>(),
        ),
        _ => None,
    };
    let viable = candidates
        .iter()
        .enumerate()
        .filter(|(_, v)| v.point == rank)
        .map(|(i, _)| {
            let start = starts[i];
            let cost = penalty(turns[i]);
            if let Some(field) = &exposure {
                let j = start.edge;
                let [a, b] = [ring.path.points[j], ring.path.points[j + 1]];
                let t = super::length(start.point, a) / super::length(a, b).max(1e-15);
                return (
                    start,
                    cost + field[j] + t * (field[(j + 1) % field.len()] - field[j]),
                );
            }
            if opts.seam != Seam::AlignedBack {
                return (start, cost);
            }
            // Bias toward rear-facing wall normals. Choosing the highest
            // Y instead would implement Back and ignore candidate sharpness.
            let [a, b] = if start.point == ring.path.points[start.edge] {
                arms(ring.path, start.edge, 0., None)
            } else {
                let b = arms(ring.path, start.edge, 0., None)[1];
                [b.map(|x| -x), b]
            };
            let rear = |x: f64| (0.6 + 0.5 * x).clamp(0., 1.);
            (start, 0.6 * cost + 0.5 * (rear(-a[0]) + rear(b[0])))
        });
    if opts.seam == Seam::Nearest {
        return Some(Pin::Nearest(viable.collect()));
    }
    viable
        .min_by(|(a, pa), (b, pb)| {
            let rear = opts.seam == Seam::Back;
            let dy = b.point[1] - a.point[1];
            if rear && dy.abs() > EPS {
                dy.total_cmp(&0.)
            } else if (pa - pb).abs() > EPS {
                pa.total_cmp(pb)
            } else if rear && painted > 0 && rank == Priority::Normal {
                b.point[0].total_cmp(&a.point[0])
            } else if opts.seam == Seam::AlignedBack {
                b.point[1]
                    .total_cmp(&a.point[1])
                    .then(b.point[0].total_cmp(&a.point[0]))
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .map(|(s, _)| Pin::Fixed(s))
}
