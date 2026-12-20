//! Fit planar arcs at export, after seam placement, speed bands and retraction
//! planning. Preview and travel planning retain the original polyline.
use super::{Move, Role};
use crate::slice::Point2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArcFitting {
    #[default]
    Disabled,
    Enabled,
    Sparse,
}

impl ArcFitting {
    pub(super) fn tolerance(self, role: Role, resolution: f64) -> f64 {
        match (self, role) {
            (Self::Disabled, _) | (_, Role::Skirt | Role::Brim) => 0.,
            (_, Role::Sparse) => 0.04,
            (Self::Sparse, _) => 0.,
            (_, Role::Support | Role::SupportInterface | Role::SupportIroning) => 0.0375,
            _ => resolution,
        }
    }
}

/// A G2/G3 radius word chooses one of two centers. The center is
/// relative to the starting point, just like the I,J words of a fitted arc.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RadiusArc {
    pub center: Point2,
    pub sweep: f64,
}

impl RadiusArc {
    pub(crate) fn new([x, y]: Point2, r: f64, ccw: bool) -> Option<Self> {
        let chord = x.hypot(y);
        let half = chord * 0.5;
        let radius = r.abs();
        if !radius.is_finite()
            || !chord.is_finite()
            || chord <= 1e-8
            || half > radius + 1e-9
            || radius <= 1e-8
        {
            return None;
        }
        let sine = (half / radius).min(1.);
        let height = radius * (1. - sine * sine).sqrt();
        let side = if (r > 0.) == ccw { height } else { -height };
        let center = [x * 0.5 - y / chord * side, y * 0.5 + x / chord * side];
        let short = 2. * sine.asin();
        let angle = if r > 0. {
            short
        } else {
            std::f64::consts::TAU - short
        };
        Some(Self {
            center,
            sweep: if ccw { angle } else { -angle },
        })
    }
}

pub(super) struct Arc {
    pub count: usize,
    pub ccw: bool,
    pub offset: Point2,
    pub length: f64,
    error: f64,
}

fn sub(a: Point2, b: Point2) -> Point2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: Point2, b: Point2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: Point2, b: Point2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn candidate(moves: &[Move], tol: f64, grid: f64, shift: Point2) -> Option<Arc> {
    let count = moves.len();
    let middle = moves[(count - 1) / 2].to;
    if count > 2 && moves[0].role == Role::Sparse {
        // A chord across the middle of the run balances deviation at the
        // sampled vertices against deviation inside the segments.
        let lo = moves[(count - 3) / 2].to;
        let hi = moves[count / 2].to;
        let mid = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        if let Some(arc) = through(moves, mid, tol, grid, shift) {
            return Some(arc);
        }
        // Keep the search bounded on dense contours. For short runs,
        // try off-centre samples and minimize the squared radial error.
        if count <= 16 {
            return moves[..count - 1]
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != (count - 1) / 2)
                .filter_map(|(_, m)| through(moves, m.to, tol, grid, shift))
                .min_by(|a, b| a.error.total_cmp(&b.error));
        }
    }
    through(moves, middle, tol, grid, shift)
}

fn through(moves: &[Move], point: Point2, tol: f64, grid: f64, shift: Point2) -> Option<Arc> {
    let count = moves.len();
    let first = moves[0];
    let last = moves[count - 1].to;
    let start = first.from;
    let middle = sub(point, start);
    let chord = sub(last, start);
    let det = cross(middle, chord);
    if det.abs() <= 0.0001 {
        return None;
    }
    // Solve the two perpendicular bisectors relative to the first point.
    let a = dot(middle, middle) / (2. * det);
    let b = dot(chord, chord) / (2. * det);
    let offset = [a * chord[1] - b * middle[1], b * middle[0] - a * chord[0]];
    let radius = offset[0].hypot(offset[1]);
    if !(grid..=2000.).contains(&radius) {
        return None;
    }
    let center = [start[0] + offset[0], start[1] + offset[1]];
    let origin = sub(start, center);
    let side = det.signum();
    let mut prev = origin;
    let mut total = 0.;
    let mut error = 0.;
    let mut end = start;
    let outer = (radius + tol).powi(2);
    let inner = (radius - tol).max(0.).powi(2);
    for (i, m) in moves.iter().enumerate() {
        if !m.extrude
            || m.scarf.is_some()
            || m.spiral.is_some()
            || m.contoured()
            || m.role != first.role
            || m.local_rate != first.local_rate
            || m.from != end
            || (i > 0 && (m.seam || m.starts_path))
            || m.width != first.width
            || m.extra_height != first.extra_height
            || m.curled_speed != first.curled_speed
            || m.overhang != first.overhang
            || m.bridge_edge != first.bridge_edge
            || m.partial_support != first.partial_support
            || m.small_perimeter != first.small_perimeter
        {
            return None;
        }
        let next = sub(m.to, center);
        // Keep monotonically turning sweeps at most a half-circle long.
        // This excludes reversals, closed arcs and ambiguous full turns.
        if side * cross(prev, next) <= 0.
            || side * cross(origin, next) < -1e-10
            || dot(next, next) > outer
        {
            return None;
        }
        // The largest radial error can be inside the chord, even if all
        // vertices lie exactly on the circle.
        let d = sub(next, prev);
        let square = dot(d, d);
        let t = (-dot(prev, d) / square).clamp(0., 1.);
        let near = [prev[0] + t * d[0], prev[1] + t * d[1]];
        if dot(near, near) < inner {
            return None;
        }
        if first.role == Role::Sparse && count <= 16 {
            error += (dot(next, next).sqrt() - radius).powi(2);
            if t > 0. && t < 1. {
                error += (dot(near, near).sqrt() - radius).powi(2);
            }
        }
        prev = next;
        end = m.to;
        total += square.sqrt();
    }
    let sweep = cross(origin, prev).abs().atan2(dot(origin, prev));
    let length = radius * sweep;
    if (length - total).abs() >= 0.05 * total {
        return None;
    }
    // Rounding both endpoints to the same XY would turn a short arc into
    // a full circle. Also avoid collapsed I/J and inconsistent end radii.
    let round = |p: Point2| p.map(|x| (x / grid).round_ties_even() * grid);
    let start = round(sub(start, shift));
    let end = round(sub(end, shift));
    let ij = round(offset);
    let c = [start[0] + ij[0], start[1] + ij[1]];
    let u = sub(start, c);
    let v = sub(end, c);
    let written_sweep = (side * cross(u, v))
        .atan2(dot(u, v))
        .rem_euclid(std::f64::consts::TAU);
    if start == end
        || ij == [0., 0.]
        || (written_sweep - sweep).abs() * radius > 3. * grid
        || (super::length(c, start) - super::length(c, end)).abs() > 2. * grid
    {
        return None;
    }
    // A very short, nearly radial segment can change angular direction
    // on the output grid even when the unrounded sweep is monotone.
    let mut previous = u;
    for m in moves {
        let next = sub(round(sub(m.to, shift)), c);
        if side * cross(previous, next) <= 0. {
            return None;
        }
        previous = next;
    }
    Some(Arc {
        count,
        ccw: det > 0.,
        offset,
        length,
        error,
    })
}

pub(super) fn fit(moves: &[Move], tolerance: f64, digits: usize, shift: Point2) -> Option<Arc> {
    if tolerance <= 0. || moves.len() < 2 {
        return None;
    }
    let grid = 10_f64.powi(-(digits as i32));
    let attempt = |n| candidate(&moves[..n], tolerance, grid, shift);
    let mut best = attempt(2)?;
    // Grow geometrically, then refine only the failed interval. In
    // particular, avoid rescanning every prefix of a dense round wall.
    let mut limit = moves.len().min(1024);
    if moves[0].role == Role::Sparse {
        for n in 3..=limit.min(8) {
            let Some(arc) = attempt(n) else {
                return Some(best);
            };
            best = arc;
        }
    }
    while best.count < limit {
        let n = (best.count * 2).min(limit);
        if let Some(arc) = attempt(n) {
            best = arc;
        } else {
            limit = n - 1;
            break;
        }
    }
    while best.count < limit {
        let n = (best.count + limit).div_ceil(2);
        if let Some(arc) = attempt(n) {
            best = arc;
        } else {
            limit = n - 1;
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn circle(count: usize, direction: f64) -> Vec<Move> {
        let point = |i| {
            let (s, c) = (direction * std::f64::consts::TAU * i as f64 / count as f64).sin_cos();
            [50. + 10. * c, 50. + 10. * s]
        };
        (0..count)
            .map(|i| {
                let mut m = Move::transit(point(i), point(i + 1), Role::OuterWall);
                m.width = 0.4;
                m.extrude = true;
                m
            })
            .collect()
    }
    #[test]
    fn fits_both_directions_and_checks_the_chord_interior() {
        for d in [1., -1.] {
            let ring = circle(128, d);
            let half = fit(&ring, 0.01, 4, [0.; 2]).unwrap();
            assert_eq!(half.count, 64);
            assert_eq!(half.ccw, d > 0.);
            assert!((half.length - 10. * std::f64::consts::PI).abs() < 1e-8);
            assert!((half.offset[0] + 10.).hypot(half.offset[1]) < 1e-8);
            assert!(fit(&ring, 0.002, 4, [0.; 2]).is_none());
        }
    }

    #[test]
    fn never_merges_across_flow_or_path_boundaries() {
        let mut path = circle(128, 1.);
        let original = path[4];
        for change in [
            Move {
                local_rate: 1,
                ..original
            },
            Move {
                role: Role::InnerWall,
                ..original
            },
            Move {
                width: 0.41,
                ..original
            },
            Move {
                starts_path: true,
                ..original
            },
            Move {
                seam: true,
                ..original
            },
            Move {
                overhang: 1,
                ..original
            },
            Move {
                small_perimeter: true,
                ..original
            },
            Move {
                extra_height: 0.1,
                ..original
            },
            Move {
                extrude: false,
                ..original
            },
            Move {
                from: [0., 0.],
                ..original
            },
        ] {
            path[4] = change;
            assert_eq!(fit(&path, 0.01, 3, [0.; 2]).unwrap().count, 4);
        }
    }

    #[test]
    fn fixed_tolerances_are_scoped_by_role() {
        use ArcFitting::*;
        assert_eq!(Disabled.tolerance(Role::Sparse, 0.2), 0.);
        assert_eq!(Sparse.tolerance(Role::Support, 0.2), 0.);
        assert_eq!(Sparse.tolerance(Role::OuterWall, 0.2), 0.);
        assert_eq!(Sparse.tolerance(Role::Sparse, 0.), 0.04);
        assert_eq!(Enabled.tolerance(Role::SupportInterface, 0.), 0.0375);
        assert_eq!(Enabled.tolerance(Role::Bottom, 0.01), 0.01);
        assert_eq!(Enabled.tolerance(Role::OuterWall, 0.), 0.);
    }
}
