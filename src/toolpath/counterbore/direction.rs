//! Automatic directions for isolated convex counterbores.
mod grid;
use super::{Region, clean_offset, inset};
use geo::{Centroid, Coord, LineString, MultiPolygon, Polygon};

/// The short principal axis of the whole sacrificial membrane. Integrate
/// second moments over triangles about the centroid so remeshing a side
/// with more vertices cannot change its weight.
pub(super) fn minor_axis(pocket: &Polygon) -> f64 {
    let center = pocket.centroid().unwrap().0;
    let (mut xx, mut yy, mut xy2) = (0., 0., 0.);
    for edge in pocket.exterior().lines() {
        let a = edge.start - center;
        let b = edge.end - center;
        let area = a.x * b.y - a.y * b.x;
        xx += area * (a.x * a.x + a.x * b.x + b.x * b.x);
        yy += area * (a.y * a.y + a.y * b.y + b.y * b.y);
        xy2 += area * (2. * (a.x * a.y + b.x * b.y) + a.x * b.y + b.x * a.y);
    }
    if (xx - yy).hypot(xy2) <= (xx + yy).abs() * 1e-5 {
        // There is no unique short axis on an isotropic section.
        return if pocket.exterior().0.len() == 5 {
            90.
        } else {
            0.
        };
    }
    (0.5 * xy2.atan2(xx - yy).to_degrees() + 90.).rem_euclid(180.)
}

fn candidates(pocket: &Polygon, bore: &Polygon) -> Vec<f64> {
    let mut angles: Vec<_> = (0..180).step_by(5).map(f64::from).collect();
    for p in [pocket, bore] {
        angles.extend(p.exterior().lines().map(|edge| {
            let d = edge.delta();
            d.y.atan2(d.x).to_degrees().rem_euclid(180.)
        }));
    }
    angles.sort_unstable_by(f64::total_cmp);
    angles.dedup_by(|a, b| *a - *b <= 1.);
    angles.retain(|a| *a < 179.);
    angles
}

struct Trial {
    angle: f64,
    covered: f64,
    longest: f64,
}

struct Probe<'a> {
    anchor: &'a LineString,
    outer: &'a LineString,
    hole: &'a LineString,
    step: f64,
    integer: bool,
}

impl Probe<'_> {
    fn score(&self, angle: f64, lengths: &mut Vec<Coord>) -> Trial {
        let (sin, cos) = angle.to_radians().sin_cos();
        let x = |p: Coord| p.x * cos + p.y * sin;
        let y = |p: Coord| p.y * cos - p.x * sin;
        let extent = |ring: &LineString| {
            ring.0
                .iter()
                .copied()
                .map(y)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                    (a.min(v), b.max(v))
                })
        };
        let (mut origin, mut end) = extent(self.anchor);
        let mut endpoints = (0., 0.);
        if self.integer {
            origin = origin.round();
            end = end.round();
            endpoints = self
                .anchor
                .0
                .iter()
                .copied()
                .map(x)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                    (a.min(v.round()), b.max(v.round()))
                });
        }
        let point = |u: f64, v: f64| Coord {
            x: (cos * u - sin * v).round(),
            y: (cos * v + sin * u).round(),
        };
        let (lo, hi) = extent(self.hole);
        let n = ((end - origin) / self.step).floor() as usize + 1;
        lengths.clear();
        lengths.resize(n, Coord::default());
        // Signed intersections of the convex outline give one chord
        // per row in a single sweep. Count shared vertices only once.
        let row = |v: f64| (((v - origin) / self.step).ceil() as usize).min(n);
        for edge in self.outer.lines() {
            let (a, b) = (y(edge.start), y(edge.end));
            let (start, stop) = (row(a.min(b)), row(a.max(b)));
            if start == stop {
                continue;
            }
            let dx = x(edge.end) - x(edge.start);
            let slope = dx / (b - a);
            let sign = (b - a).signum();
            for (i, len) in lengths[start..stop].iter_mut().enumerate() {
                let v = origin + (start + i) as f64 * self.step;
                if self.integer {
                    let p = point(endpoints.0, v);
                    let q = point(endpoints.1, v);
                    let hit = grid::intersection(p, q, edge.start, edge.end)
                        .unwrap_or_else(|| edge.start + edge.delta() * ((v - a) / (b - a)));
                    *len = *len + hit * sign;
                } else {
                    len.x += sign * (x(edge.start) + (v - a) * slope);
                }
            }
        }
        // A chord that meets the pilot splits into two single-ended
        // segments. Neither is supported at both ends.
        let mut trial = Trial {
            angle,
            covered: 0.,
            longest: 0.,
        };
        for (i, len) in lengths.iter().enumerate() {
            let v = origin + i as f64 * self.step;
            if v < lo || v > hi {
                let len = len.x.hypot(len.y);
                trial.covered += len;
                trial.longest = trial.longest.max(len);
            }
        }
        trial
    }
    fn select(&self, angles: Vec<f64>) -> f64 {
        let mut lengths = Vec::new();
        let mut trials: Vec<_> = angles
            .into_iter()
            .map(|angle| self.score(angle, &mut lengths))
            .collect();
        // Resolve sub-micron numerical ties by angle, including square holes.
        trials.sort_by_key(|t| -(t.covered * 1e6).round() as i64);
        let mut best = &trials[0];
        for trial in &trials[1..] {
            if best.covered - trial.covered >= self.step {
                break;
            }
            if trial.longest + 1e-6 < best.longest {
                best = trial;
            }
        }
        best.angle
    }
}

pub(super) fn partial_angle(cavity: &Region, bore: &Polygon, pitch: f64) -> f64 {
    let pocket = &cavity.0[0];
    if pocket.exterior().0.len() > 5
        && let Some(angle) = grid::select(pocket, bore, pitch)
    {
        return angle;
    }
    let cell = (pitch * 250_000.).floor().max(1.) * 1e-6;
    let mut anchor = inset(cavity, -cell);
    let mut clip = inset(cavity, -cell * 0.5);
    let mut shadow = inset(&MultiPolygon(vec![bore.clone()]), cell * 0.5);
    for area in [&mut anchor, &mut clip, &mut shadow] {
        clean_offset(area);
    }
    let ([rim], [outer]) = (anchor.0.as_slice(), clip.0.as_slice()) else {
        return minor_axis(pocket);
    };
    // Bound the scratch buffer for very large parts. Keep the same
    // sampling pitch at all angles to keep the scores comparable.
    use geo::BoundingRect;
    let bounds = rim.bounding_rect().unwrap();
    let probe = Probe {
        anchor: rim.exterior(),
        outer: outer.exterior(),
        hole: shadow.0.first().unwrap_or(bore).exterior(),
        integer: false,
        step: cell.max(bounds.width().hypot(bounds.height()) / 8192.),
    };
    probe.select(candidates(pocket, bore))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oval(radius: f64, angle: f64) -> Polygon {
        let (sin, cos) = angle.to_radians().sin_cos();
        let ring = (0..48)
            .map(|i| {
                let (y, x) = (std::f64::consts::TAU * f64::from(i) / 48.).sin_cos();
                (
                    40. + radius * (cos * x - 0.75 * sin * y),
                    75. + radius * (sin * x + 0.75 * cos * y),
                )
            })
            .collect::<LineString>();
        Polygon::new(ring, vec![])
    }

    #[test]
    fn short_axis_uses_the_section_even_between_search_angles() {
        for angle in [2.4, 33.25, 82.4, 145.7] {
            let axis = minor_axis(&oval(4., angle));
            assert!((axis - (angle + 90.).rem_euclid(180.)).abs() < 1e-8);
        }
    }

    #[test]
    fn pilot_shadow_favors_oblique_chords_on_an_oval() {
        for angle in [0., 30., 65.] {
            let cavity = MultiPolygon(vec![oval(4., angle)]);
            let pilot = oval(1.5, angle);
            let result = partial_angle(&cavity, &pilot, crate::job::bead_pitch(0.4, 0.2));
            // Either reflected optimum clears the same fraction of the pilot.
            let delta = (result - angle + 90.).rem_euclid(180.) - 90.;
            assert!((delta.abs() - 15.).abs() < 1e-6, "{result}");
        }
    }
}
