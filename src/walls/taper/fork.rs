//! Contacts on the straight branch of the medial axis. Rounding on the
//! integer grid decides whether an odd center bead reaches its node and
//! whether an even pair extends back to a coincident transition end.
use super::{Polygon, WallSettings};
use crate::walls::{
    Sequence,
    grid::{
        GRID, Placement, cap, cap_pitch, dot, miters, norm, placed_outline, projection, truncated,
    },
};

// The redistributed outer pair is fixed. For four or more inner beads,
// DistributedBeadingStrategy sums half-widths with integer division.
fn innermost(radius: i64, depth: usize, outer: i64, inner: i64) -> i64 {
    let last = radius - outer - (depth as i64 - 1) * inner;
    if depth == 1 {
        outer + last / 2
    } else {
        outer + inner / 2 + (depth as i64 - 2) * inner + (inner + last) / 2
    }
}

// The center bead (odd count) or zero-width infill marker (even count)
// must lie within one grid unit of its medial node.
// DistributedBeadingStrategy rounds each signed width adjustment toward
// zero and halves adjacent integer widths before adding them. Applying
// the analytical share to the whole half-strip would lose those steps.
fn center_fits(radius: i64, beads: usize, outer: i64, inner: i64, distribution: i32) -> bool {
    let count = beads - 2; // exclude the two fixed outer walls
    let middle = (count - 1) as f32 * 0.5;
    let spread = (distribution - 1) as f32;
    let inverse = 1. / spread / spread;
    let weight = |i: usize| {
        let d = i as f32 - middle;
        (1. - inverse * d * d).max(0.)
    };
    let total: f32 = (0..count).map(weight).sum();
    let excess = (2 * (radius - outer) - count as i64 * inner) as f32;
    let mut position = outer;
    let mut previous = 0;
    for i in 0..count.div_ceil(2) {
        let width = inner + (excess * (weight(i) / total)) as i64;
        position += (previous + width) / 2;
        previous = width;
    }
    if count.is_multiple_of(2) {
        // LimitedBeadingStrategy places the marker half a bead beyond
        // the innermost contact on this side.
        position += previous / 2;
    }
    position <= radius + 1
}

#[derive(Default)]
pub(super) struct Contacts {
    pub detached: Vec<usize>,
    pub missing_centers: Vec<usize>,
    pub clip_incoming: bool,
    pub wide_start: bool,
    pub snapped_split: Option<usize>,
    pub infill_marker: Option<usize>,
}

// Preserve the nominal pitches at coincident ends. For nonzero ramps,
// recreate Flow's f32 spacing and the widths used by WallToolPaths
// when it sets the two transition thresholds.
struct Flow {
    pitches: [i64; 2],
    widths: [f64; 2],
    delta: f64,
}

impl Flow {
    fn new(pitches: [f64; 2], correction: f64, ramp: f64) -> Self {
        let height = (correction / (1. - std::f64::consts::FRAC_PI_4)) as f32;
        let [outer, inner] = pitches.map(|pitch| {
            if ramp == 0. {
                return (pitch * GRID).floor() as i64;
            }
            // Flow stores width and spacing separately as floats. Truncate
            // them independently before subtracting them on the grid.
            let width = (pitch + correction) as f32;
            let spacing = width - height * (1. - std::f64::consts::FRAC_PI_4) as f32;
            (f64::from(spacing) * GRID) as i64
        });
        let raw_width = (pitches[0] + correction) as f32;
        let delta = if ramp == 0. {
            (correction * GRID).ceil()
        } else {
            (f64::from(raw_width) * GRID).trunc() - outer as f64
        };
        let width = |pitch: i64| {
            if ramp == 0. {
                return pitch as f64 + correction * GRID;
            }
            let spacing = pitch as f32 * 1e-6_f32;
            let width = f64::from(spacing) + f64::from(height) * (1. - std::f64::consts::FRAC_PI_4);
            f64::from(width as f32) * GRID
        };
        Self {
            pitches: [outer, inner],
            widths: [width(outer), width(inner)],
            delta,
        }
    }
}

pub(super) fn contacts(
    poly: &Polygon,
    limit: usize,
    pitches: [f64; 2],
    correction: f64,
    opts: WallSettings,
    placement: Option<Placement>,
    reversed: bool,
) -> Contacts {
    let ramp = opts.nozzle * opts.wall_transition_length / 100.;
    // With at most three weighted inner beads, rounding cannot move the
    // middle more than one unit beyond the radius. Coincident ends also
    // need the clipping and infill-marker checks on reversed branches.
    if limit < 4 || (!reversed && (limit < 8 || opts.wall_distribution_count < 4)) {
        return Contacts::default();
    }
    let ring = &poly.exterior().0;
    // Rib::new already checked that this is a convex quadrilateral.
    let len = |i: usize| norm(ring[i + 1] - ring[i]);
    let narrow = (0..4).min_by(|&i, &j| len(i).total_cmp(&len(j))).unwrap();
    let points = std::array::from_fn::<_, 4, _>(|i| ring[(narrow + i) % 4]);
    let precise = opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
    let flow = Flow::new(pitches, correction, ramp);
    let [outer, inner] = flow.pitches;
    if outer <= 0 || inner <= 0 {
        return Contacts::default();
    }
    let inset = flow.delta / GRID * if precise { 1. } else { 0.5 };
    let p = placed_outline(points, inset, opts.wall_maximum_deviation, placement);
    let directions = miters(p);
    let lo = cap(&p, &directions, 0);
    let hi = cap(&p, &directions, 2);
    let span = norm(hi - lo).floor();
    let low = (cap_pitch(&p, 0, lo) / 2) as i64;
    let high = (cap_pitch(&p, 2, hi) / 2) as i64;
    if low >= high || span < 1. {
        return Contacts::default();
    }
    let minimum = (opts.min_bead_width * opts.nozzle * GRID / 100.).round();
    let split = (2. * minimum / flow.widths[0] - 1.).clamp(0.01, 0.99);
    let add = (minimum / flow.widths[1]).clamp(0.01, 0.99);
    // insertNode leaves the distance from the second incident side.
    // Each projection shortens the remaining side for the next node.
    let (a, b, fixed, moving) = if reversed {
        (p[0], p[3], lo, hi)
    } else {
        (p[1], p[2], hi, lo)
    };
    let start = truncated(projection(fixed, a, b));
    let mut end = truncated(projection(moving, a, b));
    let mut project = |distance: f64| {
        if start == end {
            return None;
        }
        let node = moving + truncated((fixed - moving) * distance / span);
        let v = end - start;
        let fraction = (dot(node - start, v) / dot(v, v)).clamp(0., 1.);
        end = truncated(start + v * fraction);
        Some(norm(node - end) as i64)
    };
    let midpoint = |count: usize| {
        let radius = if count == 1 {
            ((1. + split) * outer as f64) as i64 / 2
        } else {
            let extra = if count == limit {
                inner - (0.01 * GRID) as i64
            } else {
                (inner as f64 * if count % 2 == 1 { split } else { add }) as i64
            };
            outer + ((count as i64 - 2) * inner + extra) / 2
        };
        if radius <= low || radius >= high {
            return None;
        }
        Some(span as i64 * (radius - low) / (high - low))
    };
    if ramp > 0. {
        let length = (ramp * GRID).round();
        if length >= span {
            return Contacts::default();
        }
        // applyTransitions splits the remaining side at each end in
        // axial order. Each truncated foot changes all later projections.
        let mut ends = Vec::new();
        for count in 1..limit {
            let Some(mid) = midpoint(count) else { continue };
            let pitch = if count == 1 { outer } else { inner };
            let fraction = if count % 2 == 1 { split } else { add };
            let extra = (pitch as f64 * fraction).trunc();
            let anchor = 1.0_f32 - extra as f32 / pitch as f32;
            let lower = mid - (anchor * length as f32) as i64;
            let upper = mid + ((1. - f64::from(anchor)) * length) as i64;
            if lower <= 0 || upper >= span as i64 {
                continue;
            }
            ends.push((lower, count));
            ends.push((upper, count + 1));
        }
        ends.sort_unstable();
        if reversed {
            ends.reverse();
        }
        let mut result = Contacts::default();
        for (pos, beads) in ends {
            let distance = if reversed {
                span - pos as f64
            } else {
                pos as f64
            };
            let Some(radius) = project(distance) else {
                return Contacts::default();
            };
            // Truncating a negative width adjustment can put the
            // center beyond the radius. Check both ends of an odd band.
            if beads >= 7
                && beads % 2 == 1
                && !center_fits(radius, beads, outer, inner, opts.wall_distribution_count)
            {
                result.missing_centers.push(beads / 2);
            }
        }
        return result;
    }
    let mut contacts = Contacts::default();
    // The ordering of the inset outline decides which width survives
    // clipping at a coincident tip. All nested pairs share that order,
    // even if a short segment was removed from just one of the pairs.
    // The wide cap must lie entirely to the left of the narrow one.
    contacts.clip_incoming = reversed && p[2].x.max(p[3].x) < p[0].x.min(p[1].x);
    // Overlapping X projections place the loop closure on the wide flank.
    contacts.wide_start =
        reversed && !contacts.clip_incoming && p[0].x.max(p[1].x) >= p[2].x.min(p[3].x);
    let mut next = None;
    for index in 1..limit {
        let count = if reversed { limit + 1 - index } else { index };
        let Some(pos) = midpoint(count).map(|pos| pos as f64) else {
            continue;
        };
        let distance = if reversed { span - pos } else { pos };
        // applyTransitions reuses the wide node when the higher
        // count already lives there. The lower contact stays at pos.
        let snapped = reversed && count % 2 == 1 && distance < 0.02 * GRID;
        if snapped {
            contacts.snapped_split = Some(count / 2);
        }
        let mut distances = [0; 2];
        for value in &mut distances[usize::from(snapped)..] {
            let Some(radius) = project(distance) else {
                contacts.detached.clear();
                contacts.missing_centers.clear();
                return contacts;
            };
            *value = radius;
        }
        if !reversed {
            // At the transition from an even count to an odd count,
            // the second projection carries the new center bead.
            if count >= 6
                && count.is_multiple_of(2)
                && !center_fits(
                    distances[1],
                    count + 1,
                    outer,
                    inner,
                    opts.wall_distribution_count,
                )
            {
                contacts.missing_centers.push(count / 2);
            }
            continue;
        }
        // The infill marker closes the split at the center only if the
        // requested wall count is reached and its junction survived.
        if count + 1 == limit
            && (opts.wall_distribution_count <= 2
                || center_fits(
                    distances[1],
                    limit,
                    outer,
                    inner,
                    opts.wall_distribution_count,
                ))
        {
            contacts.infill_marker = Some(count / 2);
        }
        // The first inner pair is alone inside the fixed outer pair,
        // whatever the distribution radius. Deeper shared beads start
        // at the fork by construction. Still project every preceding rib
        // because truncation of its foot affects the next distance.
        if opts.wall_distribution_count > 2 && count > 3 {
            continue;
        }
        if count % 2 == 1 {
            next = Some(innermost(distances[1], count / 2, outer, inner));
        } else if let Some(contact) = next.take()
            && contact < distances[0]
        {
            // generateJunctions stops before a bead below the lower
            // radius. Equality still produces a contact.
            contacts.detached.push(count / 2);
        }
    }
    contacts
}
