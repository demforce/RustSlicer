//! An intact band around a convex footprint has two boundaries. Follow
//! both while they remain convex, otherwise defer to polygon clipping.
use super::Band;
use geo::{Coord, IsConvex, LineString, Simplify};

const SCALE: f64 = 1_000_000.;
const RESOLUTION: f64 = 0.0125 * SCALE;

fn snap(p: Coord) -> Coord {
    Coord {
        x: p.x.round(),
        y: p.y.round(),
    }
}

fn dot(a: Coord, b: Coord) -> f64 {
    a.x * b.x + a.y * b.y
}

// Match the scanline cut before Douglas-Peucker. Using an arbitrary
// starting vertex changes which short facets survive the next pass.
fn simplify(mut points: Vec<Coord>, direction: f64) -> Option<LineString> {
    let low = points
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            a.y.total_cmp(&b.y)
                .then_with(|| (direction * b.x).total_cmp(&(direction * a.x)))
        })?
        .0;
    points.rotate_left(low + 1);
    points.push(points[0]);
    let ring = LineString(points).simplify(RESOLUTION);
    (ring.0.len() >= 4 && ring.is_strictly_convex()).then_some(ring)
}

// Positive distances expand a boundary. A round join advances in
// fixed angular steps with the last point on the next edge normal.
// The inner boundary is constructed clockwise and printed in reverse.
fn offset(ring: &LineString, distance: f64, direction: f64) -> Option<LineString> {
    let normals: Vec<_> = ring
        .lines()
        .map(|line| {
            let v = line.delta();
            Coord { x: v.y, y: -v.x } * (direction / v.x.hypot(v.y))
        })
        .collect();
    let mut points = Vec::new();
    let radius = distance.abs();
    let step = 2. * (1. - (RESOLUTION / radius).min(0.25)).acos();
    let (sin, cos) = (direction * step).sin_cos();
    for (i, &next) in normals.iter().enumerate() {
        let prev = normals[(i + normals.len() - 1) % normals.len()];
        let corner = ring.0[i];
        let cosine = dot(prev, next).clamp(-1., 1.);
        if distance > 0. {
            let count = (cosine.acos() / step).round().max(1.) as usize;
            let mut v = prev * radius;
            for _ in 0..count {
                points.push(snap(corner + v));
                v = Coord {
                    x: v.x * cos - v.y * sin,
                    y: v.x * sin + v.y * cos,
                };
            }
            points.push(snap(corner + next * radius));
        } else {
            if cosine <= -0.999 {
                return None;
            }
            points.push(snap(corner + (prev + next) * (distance / (1. + cosine))));
        }
    }
    // A vanished edge calls for a boolean offset instead of extending
    // adjacent lines beyond their intersection.
    if distance < 0.
        && ring
            .lines()
            .enumerate()
            .any(|(i, l)| dot(l.delta(), points[(i + 1) % points.len()] - points[i]) <= 0.)
    {
        return None;
    }
    simplify(points, direction)
}

pub(super) fn loops(band: Band, pitch: f64, mut budget: usize) -> Option<Vec<LineString>> {
    let Band {
        outline,
        pairs,
        gap,
    } = band;
    let scaled = (pitch * SCALE).floor();
    let mut inside = LineString(outline.0.iter().map(|&p| snap(p * SCALE)).collect());
    // Clip only small convex rings analytically. Keep the general
    // planner for narrow tips, large outlines and very wide brims.
    if pairs > 64 || !inside.is_strictly_ccw_convex() {
        return None;
    }
    let gap = (gap * SCALE).round();
    if gap > 0. {
        inside = offset(&inside, gap, 1.)?;
    }
    let mut outside = offset(&inside, 2. * pairs as f64 * scaled, 1.)?;
    inside.0.reverse();
    let mut outer = Vec::new();
    let mut inner = Vec::new();
    for i in 0..pairs {
        let step = if i == 0 { 0.5 } else { 1.3 };
        outside = offset(&outside, -step * scaled, 1.)?;
        inside = offset(&inside, step * scaled, -1.)?;
        if i != 0 {
            outside = offset(&outside, 0.3 * scaled, 1.)?;
            inside = offset(&inside, -0.3 * scaled, -1.)?;
        }
        budget = budget.checked_sub(outside.0.len() + inside.0.len())?;
        outer.push(LineString(outside.0.iter().map(|&p| p / SCALE).collect()));
        inner.push(LineString(
            inside.0.iter().rev().map(|&p| p / SCALE).collect(),
        ));
    }
    outer.extend(inner.into_iter().rev());
    Some(outer)
}
