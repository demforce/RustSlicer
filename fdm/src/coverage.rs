//! Exact segment coverage by a union of rounded bead footprints.
//! Project each nearby capsule onto the query segment and merge intervals.
//! Testing only points at a fixed pitch can miss thin unsupported gaps.
use crate::medial::length;
use crate::slice::Point2;
use geo::{Line, Point};
use rstar::{AABB, PointDistance};

pub(crate) fn dot(a: Point2, b: Point2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub(crate) fn sub(a: Point2, b: Point2) -> Point2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn clip(span: &mut (f64, f64), origin: f64, rate: f64, low: f64, high: f64) -> bool {
    if rate.abs() < 1e-12 {
        return (low..=high).contains(&origin);
    }
    let a = (low - origin) / rate;
    let b = (high - origin) / rate;
    span.0 = span.0.max(a.min(b));
    span.1 = span.1.min(a.max(b));
    span.0 <= span.1
}

pub(crate) fn bounds(a: Point2, b: Point2, r: f64) -> AABB<Point> {
    AABB::from_corners(
        Point::new(a[0].min(b[0]) - r, a[1].min(b[1]) - r),
        Point::new(a[0].max(b[0]) + r, a[1].max(b[1]) + r),
    )
}

// Distances along the query in mm. Each rounded line footprint is
// the union of a rectangle and two discs, so intervals may overlap.
pub(crate) fn intervals<'a>(
    from: Point2,
    to: Point2,
    r: f64,
    edges: impl Iterator<Item = &'a Line>,
    mut record: impl FnMut(f64, f64),
) {
    let d = length(from, to);
    if d < 1e-9 {
        return;
    }
    let dir = sub(to, from).map(|v| v / d);

    for edge in edges {
        if edge.distance_2(&from.into()) <= r * r && edge.distance_2(&to.into()) <= r * r {
            record(0., d);
            return;
        }
        let a: Point2 = edge.start.into();
        let b: Point2 = edge.end.into();
        for p in [a, b] {
            let v = sub(p, from);
            let along = dot(v, dir);
            let cross = v[0] * dir[1] - v[1] * dir[0];
            if cross.abs() <= r {
                let half = (r * r - cross * cross).sqrt();
                let lo = (along - half).max(0.);
                let hi = (along + half).min(d);
                if lo <= hi {
                    record(lo, hi);
                }
            }
        }
        let len = length(a, b);
        if len < 1e-9 {
            continue;
        }
        let tangent = sub(b, a).map(|v| v / len);
        let normal = [-tangent[1], tangent[0]];
        let start = sub(from, a);
        let mut span = (0., d);
        if clip(&mut span, dot(start, tangent), dot(dir, tangent), 0., len)
            && clip(&mut span, dot(start, normal), dot(dir, normal), -r, r)
        {
            record(span.0, span.1);
        }
    }
}

pub(crate) fn covered<'a>(
    from: Point2,
    to: Point2,
    r: f64,
    edges: impl Iterator<Item = &'a Line>,
) -> bool {
    let d = length(from, to);
    if d < 1e-9 {
        return true;
    }
    let mut spans = Vec::new();
    intervals(from, to, r, edges, |a, b| spans.push((a, b)));
    spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut end = 0.;
    for (a, b) in spans {
        if a > end + 1e-8 {
            break;
        }
        end = end.max(b);
        if end + 1e-8 >= d {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intersecting_a_rounded_tip_clips_at_the_circle() {
        let line = Line::new([1., 0.], [3., 0.]);
        let mut spans = Vec::new();
        intervals([0.7, -1.], [0.7, 1.], 0.5, [&line].into_iter(), |a, b| {
            spans.push((a, b))
        });
        assert_eq!(spans.len(), 1);
        assert!((spans[0].0 - 0.6).abs() < 1e-8);
        assert!((spans[0].1 - 1.4).abs() < 1e-8);
    }

    #[test]
    fn coverage_rejects_sub_sample_gaps_and_accepts_touching_caps() {
        let span = |x| {
            let walls = [
                Line::new([0., 0.], [0.65, 0.]),
                Line::new([x, 0.], [2., 0.]),
            ];
            covered([0., 0.], [2., 0.], 0.4, walls.iter())
        };
        assert!(span(1.45));
        assert!(!span(1.4501));
        assert!(!span(1.46));
    }

    #[test]
    fn coverage_can_change_between_parallel_beads() {
        let lines = [
            Line::new([0., 0.], [8., 0.]),
            Line::new([0., 0.8], [8., 0.8]),
        ];
        assert!(covered([2., 0.], [6., 0.8], 0.4, lines.iter()));
        assert!(!covered([2., 0.], [6., 0.8], 0.3999, lines.iter()));
    }
}
