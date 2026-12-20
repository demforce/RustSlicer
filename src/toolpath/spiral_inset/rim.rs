//! Paired solid beads on a uniform rectangular frame with a filleted bore.
use super::{Laps, Solid, Track};
use crate::walls::frame::{norm, rectangle};
use geo::{Area, Polygon};
use std::f64::consts::SQRT_2;

impl Laps {
    pub(super) fn rim(
        &mut self,
        poly: &Polygon,
        pitch: f64,
        width: f64,
        options: &Solid,
        limit: usize,
    ) -> Result<bool, String> {
        let Some((mut corners, gap)) = rectangle(poly) else {
            return Ok(false);
        };
        // Undo the half-pitch inset on both sides of the strip.
        let span = gap + pitch;
        let add = (0.85 * options.nozzle / width).clamp(0.01, 0.99);
        let split = (2. * add - 1.).clamp(0.01, 0.99);
        if span < (1. + split) * pitch || span >= (2. + add) * pitch {
            return Ok(false);
        }
        let half = pitch * 0.5;
        let Some(radius) = options
            .bores
            .spiral_radius(&corners, gap, options.overlap, half)
        else {
            return Ok(false);
        };
        let reach = span + radius;
        // The largest disk touches two outside faces and the inner arc.
        // On the bisector sqrt(2) * (reach - r) = radius + r.
        let r = (SQRT_2 * reach - radius) / (1. + SQRT_2);
        let correction = width - pitch;
        let height = correction / (1. - std::f64::consts::FRAC_PI_4);
        let middle = 2. * r >= (2. + add) * pitch;
        let peak = if middle { pitch } else { r };
        let flat = span * 0.5;
        if 2. * r >= (3. + split) * pitch
            || flat.min(peak) + correction < height
            || corners.iter().enumerate().any(|(i, c)| {
                norm(c.origin - corners[(i + 1) % 4].origin) <= 2. * (reach - half) + pitch
            })
        {
            return Ok(false);
        }
        // Work from the physical outer corner. Inward spirals traverse
        // the outer contour clockwise and the bore counterclockwise.
        for c in &mut corners {
            c.origin = c.at(-half, -half);
        }
        if poly.signed_area() > 0. {
            corners.reverse();
            for c in &mut corners {
                std::mem::swap(&mut c.u, &mut c.v);
            }
        }
        let lower_right = corners
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                a.origin
                    .x
                    .total_cmp(&b.origin.x)
                    .then(b.origin.y.total_cmp(&a.origin.y))
            })
            .unwrap()
            .0;
        corners.rotate_left(lower_right);
        let offset = flat * 0.5;
        let turn = peak * 0.5;
        let inside = reach - (radius + turn) / SQRT_2;
        // Intersect the first arc chord with the tangent. The same
        // angular transition also projects onto the two outer tapers.
        let mark = (0.5 * 10_f64.to_radians()).atan();
        let outer_tangent = if middle { reach } else { reach - span * mark };
        if outer_tangent <= span {
            return Ok(false);
        }
        let inner_tangent = if middle {
            reach
        } else {
            reach - (radius + offset) * mark
        };
        for bore in [false, true] {
            let mut points = vec![];
            let mut widths = vec![];
            for c in &corners {
                let mut add = |x, y, w| {
                    points.push(c.at(x, y).into());
                    widths.push(w + correction);
                };
                if bore {
                    let edge = span - offset;
                    add(inner_tangent, edge, flat);
                    add(inside, inside, peak);
                    add(edge, inner_tangent, flat);
                } else {
                    add(outer_tangent, offset, flat);
                    if middle {
                        add(r, turn, peak);
                        add(turn, turn, peak);
                        add(turn, r, peak);
                    } else {
                        // Enter at the transition before the apex. Leave
                        // room for the connection on the straight, away
                        // from the rounded inner corner.
                        let t = ((span - r) / (outer_tangent - r)).clamp(0., 1.);
                        add(span, turn + (offset - turn) * t, peak + (flat - peak) * t);
                        add(turn, turn, peak);
                    }
                    add(offset, outer_tangent, flat);
                }
            }
            if bore {
                points.reverse();
                widths.reverse();
            }
            points.push(points[0]);
            self.add(Track { points, widths }, limit)?;
            if !bore && !middle {
                self.rings.last_mut().unwrap().entry = Some(1);
            }
        }
        if middle {
            // The residual at each isolated maximum is an open stroke,
            // never a chord across the hole.
            let diameter = 2. * (r - pitch);
            for c in &corners {
                let center = c.at(r, r);
                let track = super::dot(center, diameter, correction);
                self.add(track, limit)?;
            }
        }
        Ok(true)
    }
}
