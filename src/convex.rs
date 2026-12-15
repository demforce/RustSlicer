use crate::slice::Point2;

const EPS: f64 = 1e-8;
const MAX_VERTICES: usize = 256;

struct HalfPlane {
    origin: Point2,
    inward: Point2,
}

impl HalfPlane {
    fn distance(&self, p: Point2) -> f64 {
        (p[0] - self.origin[0]) * self.inward[0] + (p[1] - self.origin[1]) * self.inward[1]
    }
}

pub(crate) struct ConvexSection<'a> {
    vertices: &'a [Point2],
    planes: Vec<HalfPlane>,
}

impl<'a> ConvexSection<'a> {
    pub(crate) fn from_ring(ring: &'a [Point2]) -> Option<Self> {
        let vertices = ring.strip_suffix(&[*ring.first()?])?;
        if !(3..=MAX_VERTICES).contains(&vertices.len()) || signed_double_area(vertices) <= EPS {
            return None;
        }
        let planes = edges(vertices)
            .map(|(a, b)| {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let length = dx.hypot(dy);
                (length > EPS).then(|| HalfPlane {
                    origin: a,
                    inward: [-dy / length, dx / length],
                })
            })
            .collect::<Option<Vec<_>>>()?;
        // A turn-sign check alone can accept a self-intersecting ring.
        if planes
            .iter()
            .any(|plane| vertices.iter().any(|&p| plane.distance(p) < -EPS))
        {
            return None;
        }
        Some(Self { vertices, planes })
    }

    pub(crate) fn inset(&self, amount: f64) -> Option<Vec<Point2>> {
        let mut polygon = self.vertices.to_vec();
        for plane in &self.planes {
            let mut next = Vec::new();
            for (a, b) in edges(&polygon) {
                let (da, db) = (plane.distance(a) - amount, plane.distance(b) - amount);
                if (da >= 0.) != (db >= 0.) {
                    let t = da / (da - db);
                    push_distinct(
                        &mut next,
                        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
                    );
                }
                if db >= 0. {
                    push_distinct(&mut next, b);
                }
            }
            if next.len() > 1 && near(next[0], next[next.len() - 1]) {
                next.pop();
            }
            if next.len() < 3 || signed_double_area(&next) <= EPS {
                return None;
            }
            polygon = next;
        }
        Some(polygon)
    }
}

pub(crate) fn horizontal_span(polygon: &[Point2], y: f64) -> Option<(f64, f64)> {
    let (mut left, mut right) = (f64::INFINITY, f64::NEG_INFINITY);
    for (a, b) in edges(polygon) {
        if (a[1] <= y) != (b[1] <= y) {
            let x = a[0] + (b[0] - a[0]) * ((y - a[1]) / (b[1] - a[1]));
            left = left.min(x);
            right = right.max(x);
        }
    }
    (right - left > EPS).then_some((left, right))
}

fn edges(polygon: &[Point2]) -> impl Iterator<Item = (Point2, Point2)> + '_ {
    polygon
        .iter()
        .copied()
        .zip(polygon.iter().copied().cycle().skip(1))
}

fn signed_double_area(p: &[Point2]) -> f64 {
    let origin = p[0];
    edges(p)
        .map(|(a, b)| {
            (a[0] - origin[0]) * (b[1] - origin[1]) - (a[1] - origin[1]) * (b[0] - origin[0])
        })
        .sum()
}

fn near(a: Point2, b: Point2) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= EPS
}

fn push_distinct(out: &mut Vec<Point2>, p: Point2) {
    if out.last().is_none_or(|&last| !near(last, p)) {
        out.push(p);
    }
}
