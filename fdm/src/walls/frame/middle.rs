//! An odd number of wall beads on the straight sides of a frame can
//! become even at its corners. Each fork belongs to both sides, so
//! construct the lines together before reducing the remaining polygon.
use super::{Sequence, TOL, Track, WallSettings, norm, rectangle, sweep_order};
use crate::walls::grid::GRID;
use geo::Polygon;
use std::f64::consts::SQRT_2;

pub(in crate::walls) fn split(
    poly: &Polygon,
    inset: f64,
    depth: u8,
    nominal: f64,
    correction: f64,
    opts: WallSettings,
) -> Option<Vec<Track>> {
    let (mut corners, span) = rectangle(poly)?;
    if opts.wall_distribution_count != 1
        || corners.iter().any(|c| c.u.x.abs().min(c.u.y.abs()) > TOL)
    {
        return None;
    }
    sweep_order(&mut corners, false);
    let precise = opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
    let width = opts.inner_width.unwrap_or(nominal);
    let pitch = width - correction;
    let height = correction / (1. - std::f64::consts::FRAC_PI_4);
    // Restore the original sites of the distance field. The first
    // precise offset consumes half a correction beyond the bead pitch.
    let used = inset - if precise { 0.5 * correction } else { 0. };
    let outer = if precise {
        correction
    } else {
        0.5 * correction
    };
    let size = span + 2. * inset;
    let t = size - 2. * outer;
    let single = t - 2. * used;
    let radius = t * (2. - SQRT_2);
    let double = 2. * (radius - used);
    let ratio = opts.nozzle * opts.min_bead_width / (100. * width);
    let split = pitch * (1. + (2. * ratio - 1.).clamp(0.01, 0.99));
    let middle = pitch * ratio.clamp(0.01, 0.99);
    let slope = (0.5 * opts.wall_transition_angle.to_radians()).atan();
    let run = t * slope;
    let rise = 0.5 * run * slope;
    // Leave further transitions and multi-sample parabolas to the
    // general planner. Both branches must fit without overlapping.
    if single < middle
        || single + 2. * rise >= split
        || double < split
        || double >= 2. * pitch + middle
        || t * (SQRT_2 - 1.) >= 1.2
        || single.min(double * 0.5) + correction < height
        || run < 0.005
        || run >= t - radius
        || run.hypot(rise) >= opts.wall_maximum_resolution
        || rise > opts.wall_maximum_deviation
    {
        return None;
    }
    let half = span * 0.5;
    let tangent = half + t * 0.5;
    let turn = half + (double * 0.5 - single) * 0.5;
    let apex = tangent - (used + double * 0.25) / SQRT_2;
    let shoulder = half + radius - 0.5 * t;
    if apex <= turn + TOL || shoulder >= tangent - run || turn <= 0. {
        return None;
    }

    // Evaluate the marked parabola on the integer Voronoi grid. A
    // segment site measures the normal distance, a point site uses
    // the hypotenuse to the focus. These can differ after truncation.
    let outer_width = opts.outer_width.unwrap_or(nominal);
    let first_pitch = ((outer_width - correction) * GRID).floor();
    let loss = (outer_width * GRID).floor() - first_pitch;
    let count = f64::from(depth - 1);
    let taken = first_pitch + count * (pitch * GRID).floor();
    // With an odd width minus pitch, the half-grid tie at the
    // closing (positive X) site is taken on the opposite side.
    let diameter = |closing: bool| {
        let inset = if precise {
            loss
        } else if closing {
            (loss * 0.5).ceil()
        } else {
            (loss * 0.5).floor()
        };
        (size * GRID).round() - 2. * inset
    };
    let peak = ((diameter(false) * (2. - SQRT_2)).trunc() - taken) / GRID + correction;
    let node = |marked: bool, closing: bool| {
        let d = diameter(closing);
        let bead = |r: f64| 2. * (r.trunc() - taken) / GRID + correction;
        if marked {
            let x = (d * slope).trunc();
            let y = (x * x / (2. * d)).trunc() + (0.5 * d).trunc();
            let distance = if closing { y } else { x.hypot(d - y) };
            (tangent - run, half + rise, bead(distance))
        } else {
            (tangent, half, bead(d * 0.5))
        }
    };
    let mut turns = Vec::with_capacity(4);
    let mut sides = Vec::with_capacity(4);
    for (i, c) in corners.iter().enumerate() {
        let next = &corners[(i + 1) % 4];
        if norm(next.origin - c.origin) - 2. * tangent <= 2. * opts.wall_maximum_resolution {
            return None;
        }
        let focus = c.at(tangent, tangent).x;
        let earlier = |j: usize| c.origin.x.min(corners[j].origin.x) < focus - TOL;
        let incoming = !earlier((i + 3) % 4);
        let outgoing = earlier((i + 1) % 4);
        let (a, b, w) = node(incoming, c.v.x < 0.);
        let (u, v, z) = node(outgoing, c.u.x < 0.);
        let start = c.at(a, b).into();
        let end = c.at(v, u).into();
        let mut path = Track::uniform(vec![start], w);
        path.ramp(c.at(turn, turn).into(), w, peak);
        path.ramp(c.at(turn, shoulder).into(), peak, peak);
        path.ramp(end, peak, z);
        path.ramp(c.at(apex, apex).into(), z, peak);
        path.ramp(start, peak, w);
        turns.push(path);

        let base = node(false, c.u.x < 0.).2;
        let mut line = Track::uniform(vec![end], z);
        if outgoing {
            line.ramp(c.at(half, tangent).into(), z, base);
        }
        line.ramp(next.at(tangent, half).into(), base, base);
        if !earlier((i + 1) % 4) {
            let (a, b, w) = node(true, next.v.x < 0.);
            line.ramp(next.at(a, b).into(), base, w);
        }
        if !line.keep_open_wall(opts.min_length_factor, correction) {
            return None;
        }
        sides.push(line);
    }
    // Visit the first unmarked fork with its two incident sides. The
    // other turn loops follow the sweep from left to right.
    sides.insert(1, turns.remove(1));
    turns[1..].reverse();
    sides.extend(turns);
    Some(sides)
}
