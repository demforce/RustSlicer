//! Equal-turn approximations of sparse infill corners, in millimeters.
//! Cache normalized geometry for repeated angles within one job.
use super::{LIMIT, Region};
use geo::{Contains, Coord, IsConvex, LineString, Triangle, Validation};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Smoothing {
    ratio: f64,
    tolerance: f64,
    curvature: HashMap<i64, f64>,
    shapes: HashMap<(i64, usize), Shape>,
}

struct Shape {
    vertices: Vec<Coord>,
    deviation: f64,
}

// Work in the (incoming, outgoing) basis. With unit reach and three
// equally spaced controls on each leg, the quintic has coordinates
// (-leg(1-t), leg(t)). The curvature vanishes at both ends.
fn leg(t: f64) -> f64 {
    t * t * t * (4. + t * (-4.5 + t * 1.5))
}

fn speed(t: f64) -> f64 {
    t * t * (12. + t * (-18. + t * 7.5))
}

fn accel(t: f64) -> f64 {
    t * (24. + t * (-54. + t * 30.))
}

fn norm(v: Coord, cosine: f64) -> f64 {
    (v.x * v.x + v.y * v.y + 2. * cosine * v.x * v.y)
        .max(0.)
        .sqrt()
}

fn peak(cosine: f64) -> f64 {
    let sine = (1. - cosine * cosine).sqrt();
    // The second half mirrors the first.
    (0..=128)
        .map(|i| {
            let t = i as f64 / 256.;
            let v = Coord {
                x: speed(1. - t),
                y: speed(t),
            };
            let area = v.x * accel(t) + v.y * accel(1. - t);
            sine * area / norm(v, cosine).powi(3)
        })
        .fold(0., f64::max)
}

fn cross(a: Coord, b: Coord) -> f64 {
    a.x * b.y - a.y * b.x
}

fn tangent(turn: f64, part: f64) -> (Coord, Coord) {
    // The tangent direction has coefficients proportional to the
    // sines of its angles with the opposite legs. Solve for the point
    // with that direction using the monotone derivative ratio.
    let direction = Coord {
        x: (turn * (1. - part)).sin(),
        y: (turn * part).sin(),
    };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..44 {
        let t = (lo + hi) * 0.5;
        if speed(t) * direction.x < speed(1. - t) * direction.y {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) * 0.5;
    (
        Coord {
            x: -leg(1. - t),
            y: leg(t),
        },
        direction,
    )
}

fn shape(cosine: f64, n: usize) -> Shape {
    let turn = cosine.acos();
    let mut vertices = Vec::with_capacity(n);
    let mut deviation = 0_f64;
    let (mut point, mut dir) = (Coord { x: -1., y: 0. }, Coord { x: 1., y: 0. });
    for i in 1..=n {
        let (next, heading) = tangent(turn, i as f64 / n as f64);
        let vertex = point + dir * (cross(next - point, heading) / cross(dir, heading));
        let (middle, _) = tangent(turn, (i as f64 - 0.5) / n as f64);
        deviation = deviation.max(norm(vertex - middle, cosine));
        vertices.push(vertex);
        (point, dir) = (next, heading);
    }
    Shape {
        vertices,
        deviation,
    }
}

impl Smoothing {
    pub fn new(percent: f64, resolution: f64) -> Self {
        Self {
            ratio: percent * 0.005,
            tolerance: resolution.max(0.005),
            ..Self::default()
        }
    }

    // The cached shapes are normalized. Changing the corner reach leaves
    // both the shape cache and the job's geometric tolerance intact.
    pub(super) fn set_factor(&mut self, percent: f64) {
        self.ratio = percent * 0.005;
    }

    pub(super) fn enabled(&self) -> bool {
        self.ratio > 0.
    }

    fn vertices(&mut self, cosine: f64, reach: f64) -> &[Coord] {
        let key = (cosine * 1e12).round() as i64;
        let cos = key as f64 * 1e-12;
        if !(-0.9..1.).contains(&cos) {
            return &[];
        }
        if self.curvature.len() >= 4096 {
            self.curvature.clear();
        }
        let k = *self.curvature.entry(key).or_insert_with(|| peak(cos));
        // Limit the subdivision to turns which survive simplification.
        let steps = cos.acos() * (reach / (2. * k * self.tolerance)).sqrt();
        let limit = (steps as usize).min(256);
        let mut n = limit.min((0.5 * steps - 1e-4).ceil() as usize);
        if n < 2 {
            return &[];
        }
        loop {
            if self.shapes.len() >= 4096 {
                self.shapes.clear();
            }
            let entry = self.shapes.entry((key, n)).or_insert_with(|| shape(cos, n));
            let ratio = entry.deviation * reach / self.tolerance;
            if ratio <= 1. || n == limit {
                break;
            }
            n = limit.min((n + 1).max((n as f64 * ratio.sqrt()).ceil() as usize));
        }
        &self.shapes[&(key, n)].vertices
    }

    // Open lattice rows are clipped after smoothing. Closed rings have
    // no free ends and must remain inside their original fill region.
    fn rounded(
        &mut self,
        line: &LineString,
        closed: bool,
        cap: f64,
        guard: Option<&Region>,
        budget: usize,
    ) -> Result<LineString, String> {
        let points = &line.0;
        let len = points.len() - usize::from(closed);
        let mut out = Vec::with_capacity(points.len());
        for i in 0..len {
            let b = points[i];
            if out.len() >= budget {
                return Err(LIMIT.into());
            }
            if !closed && (i == 0 || i + 1 == len) {
                out.push(b);
                continue;
            }
            let a = points[(i + len - 1) % len];
            let c = points[(i + 1) % len];
            let (u, v) = (b - a, c - b);
            let (l, r) = (u.x.hypot(u.y), v.x.hypot(v.y));
            let reach = (self.ratio * l.min(r)).min(cap);
            if reach < 1e-6 {
                out.push(b);
                continue;
            }
            let (u, v) = (u / l, v / r);
            let curve = self.vertices(u.x * v.x + u.y * v.y, reach);
            if curve.is_empty()
                || guard.is_some_and(|region| {
                    // The whole turn lies in this triangle. A chord-only test
                    // could miss an island or a thin notch inside the sweep.
                    !region.contains(&Triangle::new(b - u * reach, b, b + v * reach).to_polygon())
                })
            {
                out.push(b);
                continue;
            }
            if out.len() + curve.len() > budget {
                return Err(LIMIT.into());
            }
            out.extend(curve.iter().map(|p| b + (u * p.x + v * p.y) * reach));
        }
        if closed && !out.is_empty() {
            out.push(out[0]);
        }
        Ok(LineString(out))
    }

    pub(super) fn rows(
        &mut self,
        lines: &mut geo::MultiLineString,
        budget: usize,
    ) -> Result<(), String> {
        self.capped_rows(lines, budget, f64::INFINITY)
    }

    pub(super) fn capped_rows(
        &mut self,
        lines: &mut geo::MultiLineString,
        mut budget: usize,
        cap: f64,
    ) -> Result<(), String> {
        if self.enabled() {
            for line in lines {
                if line.0.len() > 2 {
                    *line = self.rounded(line, false, cap, None, budget)?;
                }
                budget = budget.checked_sub(line.0.len()).ok_or(LIMIT)?;
            }
        }
        Ok(())
    }

    pub(super) fn rings(
        &mut self,
        region: &Region,
        cap: f64,
        mut budget: usize,
    ) -> Result<Region, String> {
        let mut result = Vec::with_capacity(region.0.len());
        for poly in region {
            let convex = poly.interiors().is_empty() && poly.exterior().is_convex();
            let mut ring = |line: &LineString| -> Result<LineString, String> {
                let rounded = self.rounded(line, true, cap, (!convex).then_some(region), budget)?;
                budget = budget.checked_sub(rounded.0.len()).ok_or(LIMIT)?;
                Ok(rounded)
            };
            let outer = ring(poly.exterior())?;
            let holes = poly
                .interiors()
                .iter()
                .map(ring)
                .collect::<Result<Vec<_>, _>>()?;
            let candidate = geo::Polygon::new(outer, holes);
            result.push(if convex || candidate.is_valid() {
                candidate
            } else {
                poly.clone()
            });
        }
        Ok(geo::MultiPolygon(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{MultiLineString, MultiPolygon, Polygon};

    #[test]
    fn equal_turns_preserve_open_ends_and_respect_budget() {
        let path = LineString::from(vec![[-5., 0.], [0., 0.], [0., 5.]]);
        let mut lines = MultiLineString(vec![path.clone()]);
        let mut s = Smoothing::new(100., 0.001);
        assert!(s.rows(&mut lines, 4).is_err());
        s.rows(&mut lines, 256).unwrap();
        let out = &lines.0[0];
        assert_eq!(out.0.first(), path.0.first());
        assert_eq!(out.0.last(), path.0.last());
        let delta = std::f64::consts::FRAC_PI_2 / (out.0.len() - 2) as f64;
        for (i, line) in out.lines().enumerate() {
            assert!((line.dy().atan2(line.dx()) - i as f64 * delta).abs() < 1e-8);
        }
    }

    #[test]
    fn corners_that_cut_through_a_hole_and_hairpins_stay_sharp() {
        let outer = geo::Rect::new([0., 0.], [8., 8.]).to_polygon();
        let inner = geo::Rect::new([0.3, 0.3], [1., 1.]).to_polygon();
        let region = MultiPolygon(vec![Polygon::new(
            outer.exterior().clone(),
            vec![inner.exterior().clone()],
        )]);
        let mut s = Smoothing::new(100., 0.005);
        let result = s.rings(&region, 3., 1024).unwrap();
        let ring = result.0[0].exterior();
        assert!(ring.0.contains(&Coord { x: 0., y: 0. }));
        assert!(!ring.0.contains(&Coord { x: 8., y: 8. }));
        assert_eq!(result.0[0].interiors(), region.0[0].interiors());
        let reverse = LineString::from(vec![[0., 0.], [4., 0.], [0., 0.]]);
        assert_eq!(s.rounded(&reverse, false, 3., None, 16).unwrap(), reverse);
    }
}
