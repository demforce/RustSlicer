//! Single-bead junctions with straight orthogonal arms. Resolve the
//! contacts on the inset outline before splitting ramps for flow control.
mod contacts;
pub(crate) use contacts::spoke_order;
mod hub;
use super::{
    Sequence, Track, WallSettings,
    frame::{TOL, norm},
    grid::{GRID, Placement, dot, placed_outline},
};
use geo::{Coord, Orient, Polygon, orient::Direction};

struct Arm {
    cap: usize,
    tip: Coord,
    side: Coord,
    width: f64,
}

// Starting at a reentrant vertex, each pair of convex vertices is a
// free end. Validate both long sides before treating it as a straight rib.
fn arms(poly: &Polygon) -> Option<(Vec<Arm>, Polygon)> {
    let n = poly.exterior().0.len().checked_sub(1)?;
    if !matches!(n, 8 | 12) || !poly.interiors().is_empty() {
        return None;
    }
    let outline = poly.orient(Direction::Default);
    let at = |i: usize| outline.exterior().0[i % n];
    let edge = |i: usize| at(i + 1) - at(i);
    // Estimate both axes from a long edge. On an STL the endpoints of
    // a short cap can be rounded by several microns independently.
    let long = (0..n)
        .map(edge)
        .max_by(|a, b| norm(*a).total_cmp(&norm(*b)))?;
    if norm(long) < TOL {
        return None;
    }
    let u = long / norm(long);
    let mut arms = Vec::with_capacity(4);
    let mut reflex = 0;
    let mut cap = None;
    for i in 0..n {
        let v = edge(i);
        let width = norm(v);
        if width < TOL {
            return None;
        }
        let side = if dot(u, v).abs() < TOL {
            Coord { x: -u.y, y: u.x } * (u.x * v.y - u.y * v.x).signum()
        } else {
            u * dot(u, v).signum()
        };
        if norm(v - side * width) > TOL {
            return None;
        }
        let turn = |u: Coord| side.x * u.y - side.y * u.x;
        if dot(side, edge(i + 1)).abs() > TOL || dot(side, edge(i + n - 1)).abs() > TOL {
            return None;
        }
        if turn(edge(i + 1)) < 0. {
            reflex += 1;
        }
        if turn(edge(i + n - 1)) < 0. && turn(edge(i + 1)) > 0. {
            // The one cap flanked by two concave turns is the stem of a T.
            let before = edge(i + n - 2);
            let after = edge(i + 2);
            // The back of a T also has convex endpoints, but neither
            // of its adjacent edges ends in a reentrant vertex.
            if dot(side, before) < 0. && dot(side, after) < 0. {
                continue;
            }
            if dot(side, before) > 0. && dot(side, after) > 0. {
                cap = Some(arms.len());
            }
            let tip = at(i)
                + v * 0.5
                + Coord {
                    x: -side.y,
                    y: side.x,
                } * (width * 0.5);
            arms.push(Arm {
                cap: i,
                tip,
                side,
                width,
            });
        }
    }
    if (n, reflex, arms.len()) != (8, 2, 3) && (n, reflex, arms.len()) != (12, 4, 4) {
        return None;
    }
    arms.rotate_left(cap?);
    Some((arms, outline))
}

// For collinear segments the area of a shortcut only changes through
// truncation of its length-weighted pitch. Work on Orca's integer grid
// (10^-6 mm) before applying the 2,000,000 square grid unit tolerance.
fn merge_stem(run: f64, ramp: f64, from: f64, to: f64) -> bool {
    merge_contact(run, ramp, from, from, to)
}

fn merge_contact(run: f64, ramp: f64, from: f64, middle: f64, to: f64) -> bool {
    let units = |v: f64| (v * GRID).round() as u64;
    let (a, b) = (units(run), units(ramp));
    fits_area_tolerance([a, b, a + b], [units(from), units(middle), units(to)])
}

// Orca truncates the length of the shortcut independently. Even for
// collinear grid points it can be one unit longer than the sum.
fn fits_area_tolerance([a, b, c]: [u64; 3], [w, m, v]: [u64; 3]) -> bool {
    if a + b == 0 {
        return true;
    }
    let diff = w.abs_diff(m).max(v.abs_diff(m));
    if diff <= 1 {
        return diff * a.min(b) <= 2_000_000;
    }
    let area = a * ((w + m) / 2) + b * ((m + v) / 2);
    area.abs_diff(area / (a + b) * c) <= 2_000_000
}

fn last_cap(arms: &[Arm], radius: f64) -> usize {
    // The sweep reaches a cap at the smaller x of its two inset
    // corners. The last cap reached determines where simplification
    // starts on a ring or a single-bead cross. A longer arm can
    // enter last even if it is less horizontal than its neighbor.
    let entry = |arm: &Arm| arm.tip.x + radius * (arm.side.y - arm.side.x.abs());
    (0..arms.len())
        .max_by(|&a, &b| {
            let (a, b) = (&arms[a], &arms[b]);
            let dx = entry(a) - entry(b);
            if dx.abs() <= TOL {
                a.tip.y.total_cmp(&b.tip.y)
            } else {
                dx.total_cmp(&0.)
            }
        })
        .unwrap()
}

// Rotate the inset outline to begin at the stem cap, so its two
// shoulders are always vertices N-1 and 2. Keep the integer offset
// steps separate: rounding just the final offset can change whether
// a contact survives ExtrusionLine::simplify.
fn contacts<const N: usize>(
    rim: &Polygon,
    cap: usize,
    inset: f64,
    deviation: f64,
    placement: Option<Placement>,
) -> [Coord; N] {
    let points = std::array::from_fn(|i| rim.exterior().0[(i + cap) % N]);
    placed_outline(points, inset, deviation, placement)
}

fn crossing(
    arms: &[Arm],
    center: Coord,
    radius: f64,
    p: [Coord; 12],
    floor: f64,
    correction: f64,
    opts: WallSettings,
) -> Vec<Track> {
    // Pair each incoming arm with its clockwise neighbor. The
    // opposite pair carries the extra transition-angle sample.
    let lead = (last_cap(arms, radius) + 1) % 4;
    let flat = (2. * radius).max(floor);
    let contacts = contacts::Contacts::new(&p, (floor * GRID).round() as u64);
    let peak = contacts.peak as f64 / GRID;
    let mut paths = Vec::with_capacity(2);
    for i in [lead, lead + 2] {
        let start = arms[i % 4].tip;
        let end = arms[(i + 3) % 4].tip;
        let outgoing = norm(end - center);
        let w = flat + correction;
        // A short final contact followed by a long straight line can
        // move to their intersection, retaining the outgoing width.
        let extend = contacts.legs[(i + 3) % 4].direct(contacts.peak);
        let approach_contact = contacts.approach(&p, i % 4, opts.wall_transition_angle);
        if peak <= flat
            || (!extend
                && radius < opts.wall_maximum_resolution
                && outgoing - radius > 2. * opts.wall_maximum_resolution)
        {
            let mut path = Track::uniform(vec![start.into(), center.into(), end.into()], w);
            if let Some((_, width)) = approach_contact {
                path.widths[0] = width + correction;
            }
            paths.push(path);
            continue;
        }
        let mut path = Track::uniform(vec![start.into()], w);
        let at = |tip: Coord, dist: f64| center + (tip - center) * (dist / norm(tip - center));
        let mut last = w;
        if let Some((run, contact)) = approach_contact {
            last = contact + correction;
            path.ramp(at(start, run).into(), w, last);
        }
        let wide = peak + correction;
        path.ramp(center.into(), last, wide);
        if extend {
            path.ramp(end.into(), wide, w);
        } else {
            path.ramp(at(end, radius).into(), wide, w);
            path.ramp(end.into(), w, w);
        }
        paths.push(path);
    }
    paths
}

pub(super) fn single(
    poly: &Polygon,
    nominal: f64,
    correction: f64,
    opts: WallSettings,
    placement: Option<Placement>,
) -> Option<Vec<Track>> {
    let (arms, rim) = arms(poly)?;
    let outer = opts.outer_width.unwrap_or(nominal);
    let pitch = outer - correction;
    let precise = opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
    let inset = (correction * 1e6).ceil() * 1e-6 * if precise { 1. } else { 0.5 };
    let floor = opts.min_bead_width * opts.nozzle / 100.;
    let min = opts.min_feature_size * opts.nozzle / 100.;
    let height = correction / (1. - std::f64::consts::FRAC_PI_4);
    let split = (2. * floor / outer - 1.).clamp(0.01, 0.99);
    for arm in &arms {
        let spacing = arm.width - 2. * inset;
        if spacing < min.max(0.01)
            || spacing >= (1. + split) * pitch
            || spacing.max(floor) + correction < height
        {
            return None;
        }
    }
    let stem = &arms[0];
    let bar = &arms[1];
    let up = Coord {
        x: stem.side.y,
        y: -stem.side.x,
    };
    let axis = stem.side;
    let center = stem.tip + up * dot(bar.tip - stem.tip, up);
    // Opposite arms must share a centerline. The offset end contacts
    // must also lie beyond the corners of the junction.
    for arm in &arms {
        let offset = arm.tip - center;
        if dot(offset, arm.side).abs() > TOL
            || arm.side.y * offset.x - arm.side.x * offset.y < stem.width.max(bar.width)
        {
            return None;
        }
    }
    let a = bar.width - 2. * inset;
    let b = stem.width - 2. * inset;
    // Longer branches between corners require additional Voronoi
    // samples at half the 0.8 mm discretization step and beyond.
    if a.max(b) * 0.5 >= 0.4 {
        return None;
    }
    let mut paths = if arms.len() == 4 {
        if arms.iter().any(|arm| (arm.width - stem.width).abs() > TOL) {
            return None;
        }
        let radius = 0.125 * arms.iter().map(|arm| arm.width).sum::<f64>() - inset;
        let threshold = (1. + split) * pitch;
        let deviation = opts.wall_transition_filter_deviation * opts.nozzle / 100.;
        let peak = 2. * radius * std::f64::consts::SQRT_2;
        if peak > threshold + deviation {
            hub::plan(&arms, center, radius, nominal, correction, opts)?
        } else {
            // The half inset can fall on a half-grid coordinate. The
            // integer offset operation rounds it before simplification.
            let radius = if precise {
                radius
            } else {
                (radius * 1e6).round() * 1e-6
            };
            let p = contacts(
                &rim,
                stem.cap,
                inset,
                opts.wall_maximum_deviation,
                placement,
            );
            crossing(&arms, center, radius, p, floor, correction, opts)
        }
    } else {
        if (bar.width - arms[2].width).abs() > TOL {
            return None;
        }
        // The middle disk touches the back of the bar and both shoulders:
        // (a/2 + rise)^2 = (a/2 - rise)^2 + (b/2)^2.
        let rise = if b >= 2. * a {
            (b - a) * 0.5
        } else {
            b * b / (8. * a)
        };
        let top = center + up * rise;
        let mut stem_path = Track::uniform(vec![stem.tip.into()], 0.);
        // A longer side of an asymmetric bar can enter the sweep
        // after the stem even when the stem points further east.
        let join = if last_cap(&arms, b * 0.5) == 0 {
            1
        } else if up.y > TOL {
            2
        } else {
            0
        };
        let cut = join != 0
            && rise <= opts.wall_maximum_deviation
            && rise.hypot(b / 2.) < opts.wall_maximum_resolution;
        let run = norm(stem.tip - center) - a * 0.5;
        let ramp = a * 0.5 - rise;
        let outgoing = join == 1
            && ramp >= 0.005
            && ramp < opts.wall_maximum_resolution
            && run > 2. * opts.wall_maximum_resolution;
        let contacts::Tee {
            peak,
            contact,
            exit,
        } = if b >= 2. * a {
            contacts::Tee {
                peak: 2. * ((0.5 * a + rise) * GRID).floor() / GRID,
                contact: None,
                exit: None,
            }
        } else {
            let p = contacts(
                &rim,
                stem.cap,
                inset,
                opts.wall_maximum_deviation,
                placement,
            );
            let angle = (join == 0 && up.y < -TOL).then_some(opts.wall_transition_angle);
            contacts::tee(&p, (floor * GRID).round() as u64, angle, outgoing)
        };
        if peak >= 2. * pitch {
            return None;
        }
        let contact = contact.filter(|_| ramp >= 0.005);
        let flat = b.max(floor) + correction;
        let wide = peak.max(floor) + correction;
        // A short segment leading into a long outgoing stem can move to
        // the intersection, replacing the apex width on this path only.
        let mut last = flat;
        if let Some((distance, width)) = contact
            && exit.is_none()
            && (!cut || (a.max(floor) - b.max(floor)).abs() > TOL)
        {
            last = width + correction;
            stem_path.ramp((top + up * distance).into(), flat, last);
        }
        let end_width = if cut {
            a.max(floor) + correction
        } else if let Some([_, end]) = exit {
            end as f64 / GRID + correction
        } else {
            wide
        };
        stem_path.ramp(if cut { center } else { top }.into(), last, end_width);
        let side = |i: usize| {
            let arm = &arms[i];
            let at = center + axis * (if i == 1 { b / 2. } else { -b / 2. });
            let w = a.max(floor) + correction;
            let mut path = Track::uniform(vec![arm.tip.into()], 0.);
            if cut && join == i {
                path.ramp(center.into(), w, w);
            } else {
                path.ramp(at.into(), w, w);
                if i == join
                    && let Some([start, end]) = exit
                {
                    let steps = start.abs_diff(end).div_ceil(50_000);
                    path.ramp_steps(
                        top.into(),
                        start as f64 / GRID + correction,
                        end_width,
                        steps as usize,
                    );
                } else {
                    path.ramp(top.into(), w, if i == join { end_width } else { wide });
                }
            }
            path
        };
        let (mut through, mut second, spare) = match join {
            1 => (stem_path, side(1), side(2)),
            2 => (stem_path, side(2), side(1)),
            _ => (side(1), side(2), stem_path),
        };
        second.reverse();
        through.points.extend_from_slice(&second.points[1..]);
        through.widths.extend(second.widths);
        vec![through, spare]
    };
    paths.retain(|p| p.keep_open_wall(opts.min_length_factor, correction));
    Some(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::LineString;

    #[test]
    fn only_isolated_orthogonal_single_bead_outlines_are_eligible() {
        let contour = |w: f64, skew: f64| {
            LineString::from(vec![
                (-3., -w),
                (3., -w),
                (3., w),
                (w, w),
                (w + skew, 3.),
                (-w, 3.),
                (-w, w),
                (-3., w),
                (-3., -w),
            ])
        };
        let solve = |outer, holes| {
            single(
                &Polygon::new(outer, holes),
                0.4,
                0.2 * (1. - std::f64::consts::FRAC_PI_4),
                WallSettings::default(),
                None,
            )
        };
        let mut ring = contour(0.25, 0.);
        let paths = solve(ring.clone(), vec![]).unwrap();
        ring.0.reverse();
        assert_eq!(paths.len(), 2);
        let reversed = solve(ring.clone(), vec![]).unwrap();
        for (a, b) in paths.iter().zip(reversed) {
            assert_eq!(a.points, b.points);
            assert_eq!(a.widths, b.widths);
        }
        let hole = LineString::from(vec![(-0.1, 0.), (0., 0.1), (0.1, 0.), (-0.1, 0.)]);
        assert!(solve(ring, vec![hole]).is_none());
        assert!(solve(contour(0.25, 0.01), vec![]).is_none());
        assert!(solve(contour(0.04, 0.), vec![]).is_none());
        assert!(solve(contour(0.4, 0.), vec![]).is_none());
    }
}
