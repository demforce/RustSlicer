//! Two opposing outer beads in the band between a rectangle and its bore.
use super::{Sequence, TOL, Track, WallSettings, norm, rectangle, sweep_order};
use geo::{Orient, Polygon, orient::Direction};
use std::f64::consts::{FRAC_PI_4, SQRT_2};

pub(in crate::walls) fn pair(
    poly: &Polygon,
    nominal: f64,
    correction: f64,
    opts: WallSettings,
) -> Option<(Vec<Track>, Vec<Polygon>)> {
    let (mut corners, span) = rectangle(poly)?;
    let width = opts.outer_width.unwrap_or(nominal);
    let pitch = width - correction;
    let precise = opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
    let site = if precise {
        correction
    } else {
        correction * 0.5
    };
    let reach = span - site;
    let depth = span - 2. * site;
    let flat = depth * 0.5 + correction;
    let ratio = opts.min_bead_width * opts.nozzle / (100. * width);
    let split = pitch * (1. + (2. * ratio - 1.).clamp(0.01, 0.99));
    // The limited strategy starts reserving the core 10 microns before
    // the next pitch fits. Continuous cores belong to the regular offset.
    let transition = 2. * pitch + opts.inner_width.unwrap_or(nominal) - correction - 0.01;
    if opts.wall_distribution_count != 1
        || depth < split
        || depth >= transition - 2e-6
        || flat < correction / (1. - FRAC_PI_4)
        || corners.iter().enumerate().any(|(i, c)| {
            c.u.x.abs().min(c.u.y.abs()) > TOL
                || norm(c.origin - corners[(i + 1) % 4].origin)
                    <= 2. * (reach + opts.wall_maximum_resolution)
        })
    {
        return None;
    }
    sweep_order(&mut corners, false);

    // From the side tangent to the bisector the medial radius follows a
    // parabola. A mark at the transition angle shortens its central arm.
    let radius = depth * (2. - SQRT_2);
    let delta = radius - depth * 0.5;
    let branch = depth - radius;
    let slope = (opts.wall_transition_angle.to_radians() * 0.5).atan();
    let run = depth * slope;
    let rise = 0.5 * run * slope;
    if run >= branch || branch >= 1.2 {
        return None;
    }
    let full = branch.hypot(delta);
    let marked = (branch - run).hypot(delta - rise);
    let cutoff = opts.nozzle * opts.wall_transition_length / 100.;
    let peak = radius + correction;
    let shoulder = radius + site;
    let edge = (width + pitch) * 0.5;
    let side = span - flat * 0.5;
    let apex = reach - (peak * 0.5 - site) / SQRT_2;
    let short = apex - side <= opts.wall_maximum_deviation + 0.0005
        && reach - side < opts.wall_maximum_resolution;
    let mut outside = Track::uniform(vec![corners[0].at(reach, flat * 0.5).into()], flat);
    let mut bore = Track::uniform(vec![corners[0].at(reach, side).into()], flat);
    let mut pockets = Vec::new();
    for (i, c) in corners.iter().enumerate() {
        // The X sweep visits the right lower site before either mark,
        // the left sites between marks and the upper right after both.
        let arm = match i {
            1 => full,
            2 => marked,
            _ => marked + 0.5 * run.hypot(rise),
        };
        // A mixed pair of arms must also reach the next bead count
        // within the maximum deviation of the two opposite sites.
        let near = i == 1 || depth + 2. * rise + 2. * opts.wall_maximum_deviation >= transition;
        let open = near
            && 2. * radius >= transition
            && arm + 0.0005 > cutoff
            && shoulder > edge
            && span * 0.5 > edge;
        let outer_in = c.at(reach, flat * 0.5).into();
        let bore_in = c.at(reach, side).into();
        if i > 0 {
            outside.ramp(outer_in, flat, flat);
            bore.ramp(bore_in, flat, flat);
        }
        let out = c.at(flat * 0.5, reach).into();
        if open {
            outside.ramp(c.at(shoulder, width * 0.5).into(), flat, width);
            outside.ramp(c.at(width * 0.5, width * 0.5).into(), width, width);
            outside.ramp(c.at(width * 0.5, shoulder).into(), width, width);
            outside.ramp(out, width, flat);
            bore.ramp(c.at(side, reach).into(), flat, flat);
            // Clip the residual by the bore chamfer. The surface planner
            // applies overlap to this unexpanded mask exactly once.
            let pts = vec![
                c.at(edge, edge),
                c.at(shoulder, edge),
                c.at(reach, span * 0.5),
                c.at(span * 0.5, reach),
                c.at(edge, shoulder),
            ];
            pockets.push(Polygon::new(pts.into(), vec![]).orient(Direction::Default));
        } else {
            outside.ramp(c.at(peak * 0.5, peak * 0.5).into(), flat, peak);
            if i == 1 {
                outside.ramp_steps(out, peak, flat, 1);
            } else {
                outside.ramp(out, peak, flat);
            }
            if short {
                let shift = (reach - side) * (apex - side) / (reach - apex);
                bore.ramp(c.at(side, side + shift).into(), flat, flat);
            } else {
                bore.ramp(c.at(apex, apex).into(), flat, peak);
                bore.ramp(c.at(side, reach).into(), peak, flat);
            }
        }
    }
    outside.ramp(outside.points[0], flat, flat);
    bore.ramp(bore.points[0], flat, flat);
    bore.reverse();
    Some((vec![bore, outside], pockets))
}
