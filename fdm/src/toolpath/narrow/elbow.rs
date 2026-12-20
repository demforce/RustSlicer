//! Diagonal solid fill in a right-angle strip with two square ends.
//! The anti-vibration scan either leaves long rows at the corner
//! or sends the whole strip to concentric internal fill.
use super::{Fill, TOL, Track, square_turns, walls};
use geo::Polygon;
use std::f64::consts::{FRAC_1_SQRT_2, SQRT_2};
use walls::frame::Elbow;

// WallToolPaths uses separate thresholds to add a central bead
// and to split a central bead into a pair.
fn thresholds(fill: &Fill) -> (f64, f64) {
    let ratio = 0.85 * fill.nozzle / fill.width;
    (
        fill.pitch * ratio.clamp(0.01, 0.99),
        fill.pitch * (2. * ratio).clamp(1.01, 1.99),
    )
}

impl Elbow {
    fn whole(&self, fill: &Fill, step: f64, middle: f64) -> Option<Vec<Track>> {
        let p = fill.pitch;
        let s = self.span;
        let at = |x, y| self.corner.at(x, y).into();
        let mut paths = Vec::new();
        // The largest disk touches the two outside edges and the
        // re-entrant vertex. Spread its residual between the inner
        // beads until a fifth bead fits at the center.
        let r = s * (2. - SQRT_2);
        let correction = fill.width - p;
        let core = 2. * (r - 2. * p);
        let (add, split) = thresholds(fill);
        let mut bend = p;
        if middle == 0. {
            if core >= split {
                return None;
            }
            if core < add {
                bend = r - p;
            } else {
                paths.push(walls::center_loop(
                    self.corner.at(r, r),
                    core,
                    correction,
                    Default::default(),
                    true,
                ));
            }
        } else {
            // With an odd number of beads the two medial strokes
            // meet the loop around the wider junction on adjacent sides.
            if core >= split + p {
                return None;
            }
            let mid = 0.5 * s;
            let turn = s - mid * FRAC_1_SQRT_2;
            let join = s - 0.5 * middle;
            let width = middle + correction;
            paths.push(Track::uniform(
                vec![at(mid, self.y - mid), at(mid, s)],
                width,
            ));
            paths.push(Track::uniform(
                vec![
                    at(mid, s),
                    at(turn, turn),
                    at(join, mid),
                    at(mid, mid),
                    at(mid, s),
                ],
                width,
            ));
            paths.push(Track::uniform(
                vec![at(join, mid), at(self.x - mid, mid)],
                width,
            ));
        }
        let offset = p + step * 0.5;
        let x = self.x - offset;
        let y = self.y - offset;
        let inner = s - offset;
        let edge = p + bend * 0.5;
        let apex = s - edge * FRAC_1_SQRT_2;
        let peak = bend + correction;
        let flat = step + correction;
        let mut ring = Track::uniform(vec![at(inner, s)], flat);
        ring.ramp(at(apex, apex), flat, peak);
        ring.ramp(at(s, inner), peak, flat);
        for pt in [at(x, inner), at(x, offset), at(s, offset)] {
            ring.ramp(pt, flat, flat);
        }
        if middle == 0. {
            ring.ramp(at(r, edge), flat, peak);
        }
        ring.ramp(at(edge, edge), peak, peak);
        if middle == 0. {
            ring.ramp(at(edge, r), peak, peak);
        }
        ring.ramp(at(offset, s), peak, flat);
        for pt in [at(offset, y), at(inner, y), at(inner, s)] {
            ring.ramp(pt, flat, flat);
        }
        paths.push(ring);
        let a = p * 0.5;
        let b = s - a;
        let m = s - a * FRAC_1_SQRT_2;
        let pts = [
            (s, b),
            (self.x - a, b),
            (self.x - a, a),
            (a, a),
            (a, self.y - a),
            (b, self.y - a),
            (b, s),
            (m, m),
            (s, b),
        ];
        paths.push(Track::uniform(
            pts.map(|(x, y)| at(x, y)).to_vec(),
            fill.width,
        ));
        Some(paths)
    }

    fn divided(&self, fill: &Fill, step: f64, middle: f64, overlap: f64) -> Option<Vec<Track>> {
        let p = fill.pitch;
        let s = self.span;
        let margin = 0.5 * p - overlap;
        // A row at x+y=k reaches both outer edges until it crosses
        // the inset notch. Thereafter the two arms scan independently.
        let stride = SQRT_2 * p;
        let last = ((2. * (s - margin) + 2. * overlap) / stride).floor();
        let end = last * stride - 2. * overlap;
        let cut = end + stride * 0.5;
        let start = 1.5 * stride - 2. * overlap;
        if !(4. ..=32.).contains(&last)
            || (end - 2. * margin) * SQRT_2 < 4.
            || cut + p * FRAC_1_SQRT_2 < 2. * s - p + TOL
            || cut > 2. * s + p
        {
            return None;
        }
        let mut paths = Vec::new();
        for (vertical, len) in [(true, self.y), (false, self.x)] {
            let at = |x, y| {
                if vertical {
                    self.corner.at(y, x).into()
                } else {
                    self.corner.at(x, y).into()
                }
            };
            if middle > 0. {
                let mid = 0.5 * s;
                let start = cut + (SQRT_2 - 1.) * mid;
                paths.push(Track::uniform(
                    vec![at(start, mid), at(len - mid, mid)],
                    middle + fill.width - p,
                ));
            }
            let a = p + step * 0.5;
            let b = s - a;
            let limit = cut + SQRT_2 * a;
            let points = [
                at(limit - b, b),
                at(limit - a, a),
                at(len - a, a),
                at(len - a, b),
                at(limit - b, b),
            ];
            paths.push(Track::uniform(points.to_vec(), step + fill.width - p));
            let a = p * 0.5;
            let b = s - a;
            let limit = cut + SQRT_2 * a;
            let points = [
                at(limit - b, b),
                at(cut, limit - cut),
                at(cut, a),
                at(len - a, a),
                at(len - a, b),
                at(limit - b, b),
            ];
            paths.push(Track::uniform(points.to_vec(), fill.width));
        }
        // Keep the crossing strokes, alternating the connected end.
        let mut rows = Vec::new();
        for i in 0..last as usize - 1 {
            let k = cut - i as f64 * stride;
            let mut ends: [[f64; 2]; 2] = [
                self.corner.at(margin, k - margin).into(),
                self.corner.at(k - margin, margin).into(),
            ];
            if i % 2 != 0 {
                ends.reverse();
            }
            rows.extend(ends);
        }
        paths.push(Track::uniform(rows, fill.width));
        let radius = start * (1. - FRAC_1_SQRT_2);
        paths.push(walls::center_loop(
            self.corner.at(radius, radius),
            (2. * radius).max(0.85 * fill.nozzle),
            fill.width - p,
            Default::default(),
            true,
        ));
        Some(paths)
    }
}

pub(super) fn diagonal(
    poly: &Polygon,
    angle: f64,
    overlap: f64,
    fill: &Fill,
) -> Option<Vec<Track>> {
    let p = fill.pitch;
    let elbow = Elbow::fit(&square_turns(poly.exterior(), 6, p)?)?;
    let s = elbow.span;
    let (sin, cos) = angle.to_radians().sin_cos();
    let c = &elbow.corner;
    let across = c.u.x * cos + c.u.y * sin;
    let along = c.v.x * cos + c.v.y * sin;
    // At least six adjacent short lines in each straight arm.
    let chord = (s - p + 2. * overlap) * SQRT_2;
    if (across.abs() - FRAC_1_SQRT_2).abs() > TOL
        || chord >= 4.
        || overlap >= 0.5 * p
        || elbow.x.min(elbow.y) - s < 6. * SQRT_2 * p
    {
        return None;
    }
    let (add, split) = thresholds(fill);
    // Distributed beading assigns the excess to the inner pair until
    // the residual is wide enough for a separate, printable center.
    if s < 2. * p + split || s >= 4. * p + split {
        return None;
    }
    let middle = if s >= 4. * p + add { s - 4. * p } else { 0. };
    let step = (s - middle) * 0.5 - p;
    if across * along > 0. {
        elbow.whole(fill, step, middle)
    } else {
        elbow.divided(fill, step, middle, overlap)
    }
}
