//! Single-pass walls for isolated strips and convex rings with paired sides.
use super::{TOO_THIN, Toolpath};
use geo::{Contains, Coord, IsConvex, LineString, Polygon};

// Allow for STL float32 coordinates and the section grid (millimetres).
const EPS: f64 = 1e-5;

fn length(v: Coord) -> f64 {
    v.x.hypot(v.y)
}

fn dot(a: Coord, b: Coord) -> f64 {
    a.x * b.x + a.y * b.y
}

fn midpoint(a: Coord, b: Coord) -> Coord {
    (a + b) / 2.
}

// Pair edges by their direction, independent of the contour's starting vertex.
// Reversing the hole makes both boundaries run counterclockwise.
fn ring(outer: &LineString, hole: &LineString, nominal: f64) -> Option<Vec<(Coord, f64)>> {
    if outer.0.len() != hole.0.len() || !hole.is_strictly_convex() {
        return None;
    }
    let mut inner: Vec<_> = hole.0.iter().rev().skip(1).copied().collect();
    let first = outer.0[1] - outer.0[0];
    let best = (0..inner.len()).max_by(|&i, &j| {
        let score = |k: usize| {
            let v = inner[(k + 1) % inner.len()] - inner[k];
            dot(first, v) / length(v)
        };
        score(i).total_cmp(&score(j))
    })?;
    inner.rotate_left(best);
    inner.push(inner[0]);
    let mut result = vec![(midpoint(outer.0[0], inner[0]), 0.)];
    for (edge, pair) in outer.lines().zip(inner.windows(2)) {
        let v = edge.end - edge.start;
        let normal = Coord { x: -v.y, y: v.x } / length(v);
        let a = dot(pair[0] - edge.start, normal);
        let b = dot(pair[1] - edge.end, normal);
        if dot(v, pair[1] - pair[0]) <= 0. || (a - b).abs() > EPS || a.max(b) > nominal + EPS {
            return None;
        }
        result.push((midpoint(edge.end, pair[1]), (a + b) / 2.));
    }
    Some(result)
}

// Opposite caps define a straight medial axis. Subdivide a taper so each
// segment uses the local thickness at its midpoint (at most 0.01 mm change).
fn strip(points: &[Coord], minimum: f64, nominal: f64) -> Option<Vec<(Coord, f64)>> {
    if points.len() != 5 {
        return None;
    }
    let cap = if length(points[1] - points[0]) < length(points[2] - points[1]) {
        0
    } else {
        1
    };
    let [a, b, c, d] = std::array::from_fn(|i| points[(i + cap) % 4]);
    let start = midpoint(a, b);
    let end = midpoint(c, d);
    let span = length(end - start);
    let (w0, w1) = (length(b - a), length(d - c));
    if w0.min(w1) + EPS < minimum || w0.max(w1) > nominal + EPS || span <= w0.max(w1) {
        return None;
    }
    let axis = (end - start) / span;
    if dot(axis, b - a).abs() > EPS || dot(axis, d - c).abs() > EPS {
        return None;
    }
    let count = ((w1 - w0).abs() / 0.01).ceil().max(1.) as usize;
    let from = w0 / 2.;
    let step = (span - (w0 + w1) / 2.) / count as f64;
    let mut result = vec![(start + axis * from, 0.)];
    for i in 1..=count {
        let x = from + step * i as f64;
        let width = w0 + (w1 - w0) * (x - step / 2.) / span;
        result.push((start + axis * x, width));
    }
    Some(result)
}

pub(super) fn emit(
    part: &Polygon,
    minimum: f64,
    nominal: f64,
    path: &mut Toolpath,
) -> Result<bool, String> {
    let outer = part.exterior();
    if !outer.is_strictly_convex() {
        return Ok(false);
    }
    let candidate = match part.interiors() {
        [] => strip(&outer.0, minimum, nominal),
        [hole] => ring(outer, hole, nominal),
        _ => None,
    };
    let Some(points) = candidate else {
        return Ok(false);
    };
    let center = LineString::new(points.iter().map(|&(p, _)| p).collect());
    if !part.contains(&center) {
        return Err(TOO_THIN.into());
    }
    path.travel(points[0].0.into())?;
    for (p, width) in points.into_iter().skip(1) {
        if width + EPS < minimum {
            return Err(TOO_THIN.into());
        }
        path.push(
            p.into(),
            width.clamp(minimum, nominal),
            super::MoveRole::OuterWall,
        )?;
    }
    Ok(true)
}
