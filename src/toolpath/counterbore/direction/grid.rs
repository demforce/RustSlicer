//! Reproduce the integer construction of the search geometry for faceted
//! holes. A few grid units can distinguish otherwise symmetric trials.
//! These coordinates are never used as extrusion positions.
use super::{Probe, candidates};
use geo::{BoundingRect, Coord, IsConvex, LineString, Polygon};

// OrcaSlicer stores one million coordinate units per millimeter.
const SCALE: f64 = 1e6;
const SAFETY_OFFSET: f64 = 10.;

fn round(p: Coord) -> Coord {
    Coord {
        x: p.x.round(),
        y: p.y.round(),
    }
}
fn cross(a: Coord, b: Coord) -> f64 {
    a.x * b.y - a.y * b.x
}

fn outline(p: &Polygon, origin: Coord) -> Polygon {
    Polygon::new(
        p.exterior()
            .0
            .iter()
            .map(|&q| round((q - origin) * SCALE))
            .collect(),
        vec![],
    )
}

// A convex offset that keeps each original side. On contraction, the
// shifted sides intersect after their endpoints are rounded. On expansion,
// round the miter instead. Use the general planner if a side collapses.
fn shift(p: &Polygon, d: f64) -> Option<Polygon> {
    let points = &p.exterior().0;
    let n = points.len() - 1;
    let mut ring = Vec::with_capacity(n + 1);
    let normalize = |v: Coord| v / v.x.hypot(v.y);
    let normal = |v: Coord| Coord { x: v.y, y: -v.x };
    let mut before = normalize(points[0] - points[n - 1]);
    for i in 0..n {
        let q = points[i];
        let after = normalize(points[i + 1] - q);
        let turn = cross(before, after);
        let dot = before.x * after.x + before.y * after.y;
        if !(turn > 1e-5 && dot > -0.5) {
            return None;
        }
        let miter = normal(before + after) * (d / (1. + dot));
        let v = if d > 0. {
            round(q + miter)
        } else {
            let a = round(normal(before) * d);
            let b = round(normal(after) * d);
            let pos = q + a + before * (cross(b - a, after) / turn);
            Coord {
                x: pos.x.trunc(),
                y: pos.y.trunc(),
            }
        };
        // Almost collinear sides can amplify a one-unit rounding
        // error. Fall back above 0.0001 mm of displacement.
        let delta = v - q - miter;
        if delta.x.hypot(delta.y) > 100. {
            return None;
        }
        ring.push(v);
        before = after;
    }
    ring.push(ring[0]);
    let ring = LineString(ring);
    if !ring.is_convex()
        || ring
            .lines()
            .zip(p.exterior().lines())
            .any(|(a, b)| a.dx() * b.dx() + a.dy() * b.dy() <= 0.)
    {
        return None;
    }
    Some(Polygon::new(ring, vec![]))
}

pub(super) fn select(pocket: &Polygon, bore: &Polygon, pitch: f64) -> Option<f64> {
    let origin = pocket.bounding_rect()?.center();
    let pitch = (pitch * SCALE).floor();
    let step = (pitch * 0.25).floor();
    // A safety inset and a one-pitch opening precede bridge detection.
    // The pilot is a hole, so its offsets have the opposite signs.
    let p = shift(&outline(pocket, origin), -SAFETY_OFFSET)?;
    let p = shift(&shift(&p, -pitch)?, pitch)?;
    let q = shift(&shift(&outline(bore, origin), pitch)?, -pitch)?;
    let rim = shift(&p, step)?;
    let outer = shift(&p, step * 0.5)?;
    let hole = shift(&q, -step * 0.5)?;
    let bounds = rim.bounding_rect()?;
    if step <= 0. || bounds.width().hypot(bounds.height()) > 8192. * step {
        return None;
    }
    let probe = Probe {
        anchor: rim.exterior(),
        outer: outer.exterior(),
        hole: hole.exterior(),
        step,
        integer: true,
    };
    Some(probe.select(candidates(&p, &q)))
}

// The two ends of the search line are snapped before clipping. Use
// signed endpoints to accumulate the span independent of traversal order.
pub(super) fn intersection(a: Coord, b: Coord, p: Coord, q: Coord) -> Option<Coord> {
    let r = b - a;
    let s = q - p;
    let denom = cross(r, s);
    if denom == 0. {
        return None;
    }
    let t = (cross(p - a, s) / denom).clamp(0., 1.);
    let v = a + r * t;
    Some(Coord {
        x: v.x.trunc(),
        y: v.y.trunc(),
    })
}
