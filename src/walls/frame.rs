//! Geometry shared by narrow frame walls and solid fill around bores.
use super::{Sequence, Track, WallSettings};
use geo::{Coord, Polygon};
use std::f64::consts::SQRT_2;

// Allow for independent micron rounding of the two STL outlines and offsets.
pub(crate) const TOL: f64 = 1e-5;

pub(crate) fn norm(v: Coord) -> f64 {
    v.x.hypot(v.y)
}

pub(crate) struct Corner {
    pub origin: Coord,
    pub u: Coord,
    pub v: Coord,
}

impl Corner {
    pub fn at(&self, x: f64, y: f64) -> Coord {
        self.origin + self.u * x + self.v * y
    }
}

pub(crate) fn axes(outer: &[Coord]) -> [Corner; 4] {
    std::array::from_fn(|i| {
        let origin = outer[i];
        let axis = |j: usize| {
            let a = outer[j] - origin;
            a / norm(a)
        };
        Corner {
            origin,
            u: axis((i + 3) % 4),
            v: axis((i + 1) % 4),
        }
    })
}

// Require four perpendicular sides and a concentric four-sided inner ring.
// The fill polygon alone cannot distinguish a bore from a masked solid island.
pub(crate) fn rectangle(poly: &Polygon) -> Option<([Corner; 4], f64)> {
    let [hole] = poly.interiors() else {
        return None;
    };
    let outer = &poly.exterior().0;
    if outer.len() != 5 || hole.0.len() != 5 {
        return None;
    }
    let corners = axes(outer);
    let span = hole.0[..4]
        .iter()
        .map(|p| norm(*p - outer[0]))
        .fold(f64::INFINITY, f64::min)
        / SQRT_2;
    for c in &corners {
        if (c.u.x * c.v.x + c.u.y * c.v.y).abs() > TOL
            || !hole.0[..4]
                .iter()
                .any(|p| norm(*p - c.at(span, span)) < TOL)
        {
            return None;
        }
    }
    Some((corners, span))
}

/// A single bead runs halfway between the two offset contours. At the
/// corner the nearest point of the bore changes from a line to a vertex.
/// Each arm then follows a parabola until it reaches the 45° bisector.
pub(super) fn single(
    poly: &Polygon,
    nominal: f64,
    correction: f64,
    opts: WallSettings,
) -> Option<Track> {
    let (mut corners, span) = rectangle(poly)?;
    let precise = opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
    let inset = if precise {
        correction
    } else {
        0.5 * correction
    };
    let depth = span - 2. * inset;
    let outer = opts.outer_width.unwrap_or(nominal);
    let floor = opts.nozzle * opts.min_bead_width / 100.;
    let split = (2. * floor / outer - 1.).clamp(0.01, 0.99);
    let height = correction / (1. - std::f64::consts::FRAC_PI_4);
    let mark = (0.5 * opts.wall_transition_angle.to_radians()).atan();
    let transition = mark.min(SQRT_2 - 1.);
    let flat = floor.max(depth) + correction;
    // Leave interrupted paths, bead count transitions and longer arcs
    // with more than one 0.8 mm Voronoi sampling interval to the sweep.
    if depth < (opts.nozzle * opts.min_feature_size / 100.).max(0.01)
        || depth * (1. + transition * transition) >= (1. + split) * (outer - correction)
        || depth * (SQRT_2 - 1.) >= 1.2
        || flat < height
    {
        return None;
    }

    let mid = 0.5 * span;
    let tangent = span - inset;
    let radius = depth * (2. - SQRT_2);
    let peak = floor.max(2. * radius) + correction;
    let apex = inset + radius;
    let delta = apex - mid;
    let run = tangent - apex;
    let chord = run.hypot(delta);
    let resolution = opts.wall_maximum_resolution;
    let tolerance = opts.wall_maximum_deviation;

    // Project the transition angle on the parabola y = x² / (2d).
    let x = depth * mark;
    let rise = 0.5 * x * mark;
    let marked = run - x > TOL && x.hypot(rise) >= 0.005;
    let mark_area = delta * x - run * rise;
    let keeps_mark = marked && (x.hypot(rise) >= resolution || mark_area > tolerance * chord);

    // Events in the segment sweep are ordered by X. When the inner
    // corners interleave the outer ones the single closed line winds as
    // a bore. Test the actual offset sites, even for near-axial frames.
    let mut sites = corners.each_ref().map(|c| c.at(inset, inset).x);
    sites.sort_by(f64::total_cmp);
    let first_bore = corners
        .iter()
        .map(|c| c.at(tangent, tangent).x)
        .fold(f64::INFINITY, f64::min);
    let clockwise = sites[1] > first_bore + TOL;
    if clockwise {
        corners.reverse();
        for c in &mut corners {
            std::mem::swap(&mut c.u, &mut c.v);
        }
    }

    let half = depth * 0.5;
    let shift = delta * half / run;
    let mut path = Track {
        points: Vec::with_capacity(24),
        widths: Vec::with_capacity(24),
    };
    for (i, c) in corners.iter().enumerate() {
        let prev = corners[(i + 3) % 4].origin;
        let next = corners[(i + 1) % 4].origin;
        let straight = norm(c.origin - prev) - 2. * tangent;
        if straight <= 2. * resolution {
            return None;
        }
        // A parabolic arm receives a transition sample when its first
        // Voronoi cell visits the tangent before the bisector. Compare
        // the start of that segment site with the inner point site.
        let origin = c.at(inset, inset).x;
        let focus = c.at(tangent, tangent).x;
        let earlier = |axis: Coord, edge: Coord| {
            let other = origin + axis.x * (norm(edge - c.origin) - 2. * inset);
            origin.min(other) < focus - TOL
        };
        let incoming = marked && earlier(c.u, prev) == clockwise;
        let outgoing = marked && earlier(c.v, next) != clockwise;
        let closure = clockwise && (origin - sites[3]).abs() < TOL;

        // At the closing cut the transition can be the first retained
        // vertex. Preserve its chord slope when extending to the side
        // before testing whether the bisector can be removed as well.
        let (along, normal) = if closure && incoming && !keeps_mark {
            (half - mark_area / (delta - rise), half)
        } else {
            (half - x, half - rise)
        };
        // Include the area of a discarded sample on the opposite arm.
        let area = along * run - normal * delta + if outgoing { mark_area } else { 0. };
        let cut_mark = incoming
            && !keeps_mark
            && chord < resolution
            && area.abs() <= tolerance * along.hypot(normal);
        let simplify = !keeps_mark
            && chord < resolution
            && straight * delta <= tolerance * (straight + run).hypot(delta)
            && (half - shift) * delta <= tolerance * chord;
        let approach = if cut_mark {
            mid + half * along / normal
        } else if simplify {
            mid + shift
        } else if closure && incoming && !keeps_mark {
            mid + along
        } else {
            tangent
        };
        let start = c.at(approach, mid).into();
        if path.points.is_empty() {
            path.points.push(start);
        } else {
            path.ramp(start, flat, flat);
        }
        let end = c.at(mid, tangent).into();
        if simplify || cut_mark {
            path.ramp(end, flat, flat);
        } else {
            let w = floor.max(depth + 2. * rise) + correction;
            let apex = c.at(apex, apex).into();
            if incoming && keeps_mark {
                path.ramp(c.at(tangent - x, mid + rise).into(), flat, w);
                path.ramp(apex, w, peak);
            } else {
                path.ramp(apex, flat, peak);
            }
            if outgoing && keeps_mark {
                path.ramp(c.at(mid + rise, tangent - x).into(), peak, w);
                path.ramp(end, w, flat);
            } else {
                path.ramp(end, peak, flat);
            }
        }
    }
    path.ramp(path.points[0], flat, flat);
    Some(path)
}
