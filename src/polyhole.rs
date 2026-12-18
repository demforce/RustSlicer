//! Convert a run of near-circular holes to circumscribed regular polygons.
//! The first member anchors the radius and center so a small per-layer drift
//! cannot propagate through the entire model.
use crate::scarf::Amount;
use geo::{Centroid, Coord, LineString, MultiPolygon, Polygon, Validation};
use std::f64::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Polyholes {
    pub enabled: bool,
    pub threshold: Amount,
    pub twist: bool,
    pub max_edges: usize,
}

impl Default for Polyholes {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold: Amount {
                value: 0.01,
                percent: false,
            },
            twist: true,
            max_edges: 50,
        }
    }
}

impl Polyholes {
    pub(crate) fn validate(self) -> Result<(), String> {
        if self.max_edges < 3 || !self.threshold.value.is_finite() || self.threshold.value < 0. {
            return Err("Parametri dei fori poligonali non validi.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Circle {
    center: Coord,
    radius: f64,
    tolerance: f64,
}

fn distance(a: Coord, b: Coord) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

impl Circle {
    fn detect(ring: &LineString, threshold: Amount) -> Option<Self> {
        let n = ring.0.len().checked_sub(1)?;
        if n <= 8 {
            return None;
        }
        let center = Polygon::new(ring.clone(), vec![]).centroid()?.0;
        let mut sum = 0.;
        let mut lo = f64::INFINITY;
        let mut hi = 0_f64;
        let mut mid_lo = f64::INFINITY;
        let mut mid_hi = 0_f64;
        for i in 0..n {
            let (a, b, c) = (ring.0[(i + n - 1) % n], ring.0[i], ring.0[i + 1]);
            let (u, v) = (b - a, c - b);
            // Hole contours run clockwise. Reject any re-entrant vertex.
            if u.x * v.y - u.y * v.x > 1e-10 {
                return None;
            }
            let r = distance(center, b);
            let m = distance(center, (b + c) * 0.5);
            sum += r;
            lo = lo.min(r);
            hi = hi.max(r);
            mid_lo = mid_lo.min(m);
            mid_hi = mid_hi.max(m);
        }
        let tolerance = threshold.resolve(sum / n as f64).max(0.0001);
        (hi - lo < 2. * tolerance && mid_hi - mid_lo < 2. * tolerance).then_some(Self {
            center,
            radius: hi,
            tolerance,
        })
    }

    fn matches(self, other: Self) -> bool {
        distance(self.center, other.center) < self.tolerance
            && (self.radius - other.radius).abs() < self.tolerance
    }

    fn polygon(self, config: Polyholes, nozzle: f64, layer: usize) -> LineString {
        let n = ((1.6 * self.radius / nozzle).round() as usize).clamp(3, config.max_edges);
        // Advancing two fifths of a side on each layer avoids stacking
        // corners on top of one another while preserving a five-layer cycle.
        let phase = if config.twist {
            (2 * (layer % 5) % 5) as f64 / 5.
        } else {
            0.
        };
        let radius = self.radius / (PI / n as f64).cos();
        let mut points = Vec::with_capacity(n + 1);
        for i in 0..n {
            let (y, x) = (TAU * (phase - i as f64) / n as f64).sin_cos();
            points.push(self.center + Coord { x, y } * radius);
        }
        points.push(points[0]);
        LineString(points)
    }
}

struct Candidate {
    island: usize,
    hole: usize,
    circle: Circle,
    confirmed: bool,
}

#[derive(Default)]
pub(crate) struct Candidates(Vec<Candidate>);

impl Candidates {
    pub fn detect(material: &MultiPolygon, config: Polyholes, first: bool) -> Self {
        let mut found = Vec::new();
        for (island, p) in material.iter().enumerate() {
            for (hole, ring) in p.interiors().iter().enumerate() {
                if let Some(circle) = Circle::detect(ring, config.threshold) {
                    found.push(Candidate {
                        island,
                        hole,
                        circle,
                        confirmed: first,
                    });
                }
            }
        }
        Self(found)
    }

    pub fn link(&mut self, next: &mut Self) {
        for current in &mut self.0 {
            if let Some(other) = next
                .0
                .iter_mut()
                .filter(|c| !c.confirmed && current.circle.matches(c.circle))
                .min_by(|a, b| {
                    distance(current.circle.center, a.circle.center)
                        .total_cmp(&distance(current.circle.center, b.circle.center))
                })
            {
                current.confirmed = true;
                other.confirmed = true;
                other.circle = current.circle;
            }
        }
    }

    pub fn replace(
        self,
        material: &mut MultiPolygon,
        config: Polyholes,
        nozzle: f64,
        layer: usize,
    ) -> Result<(), String> {
        if !self.0.iter().any(|c| c.confirmed) {
            return Ok(());
        }
        for c in self.0.into_iter().filter(|c| c.confirmed) {
            material.0[c.island]
                .interiors_mut(|rings| rings[c.hole] = c.circle.polygon(config, nozzle, layer));
        }
        // A low edge cap may push a vertex outside the part or into another
        // hole. Never plan a wall on a self-intersecting section.
        if !material.is_valid() {
            return Err("Foro poligonale sovrapposto o fuori dal profilo. Aumenta il limite di lati o disattiva la conversione.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{MultiPolygon, Rect};

    fn bore(x: f64, radius: f64) -> LineString {
        let mut points = (0..32)
            .map(|i| {
                let (s, c) = (-TAU * i as f64 / 32.).sin_cos();
                Coord {
                    x: x + radius * c,
                    y: radius * s,
                }
            })
            .collect::<Vec<_>>();
        points.push(points[0]);
        LineString(points)
    }

    fn plate(rings: Vec<LineString>) -> MultiPolygon {
        let outside = Rect::new((-10., -5.), (10., 5.)).to_polygon();
        MultiPolygon(vec![Polygon::new(outside.into_inner().0, rings)])
    }

    #[test]
    fn polygon_is_tangent_and_follows_the_five_layer_sequence() {
        let mut cfg = Polyholes::default();
        let circle = Circle::detect(&bore(0., 2.), cfg.threshold).unwrap();
        for (i, k) in [0., 2., 4., 1., 3., 0.].into_iter().enumerate() {
            let ring = circle.polygon(cfg, 0.4, i);
            assert_eq!(ring.0.len(), 9);
            let p = ring.0[0];
            assert!((p.y.atan2(p.x) - k * TAU / 40.).abs() < 1e-8);
            for edge in ring.lines() {
                let mid = (edge.start + edge.end) * 0.5;
                assert!((mid.x.hypot(mid.y) - 2.).abs() < 1e-8);
            }
        }
        cfg.twist = false;
        assert_eq!(circle.polygon(cfg, 0.4, 1), circle.polygon(cfg, 0.4, 3));
        assert_eq!(circle.polygon(cfg, 0.6, 1).0.len(), 6);
        cfg.max_edges = 3;
        assert_eq!(circle.polygon(cfg, 0.4, 1).0.len(), 4);
    }

    #[test]
    fn matching_survives_reordered_holes_without_accumulating_drift() {
        let cfg = Polyholes::default();
        let mut a = Candidates::detect(&plate(vec![bore(-3., 2.), bore(3., 1.)]), cfg, false);
        let mut b = Candidates::detect(&plate(vec![bore(3., 1.), bore(-2.992, 2.)]), cfg, false);
        let mut c = Candidates::detect(&plate(vec![bore(-2.984, 2.)]), cfg, false);
        a.link(&mut b);
        b.link(&mut c);
        assert!(a.0.iter().chain(&b.0).all(|candidate| candidate.confirmed));
        assert!((b.0[1].circle.center.x + 3.).abs() < 1e-6);
        assert!(!c.0[0].confirmed);
    }

    #[test]
    fn a_single_layer_bore_only_qualifies_at_the_plate() {
        let cfg = Polyholes::default();
        for first in [false, true] {
            let mut geometry = plate(vec![bore(0., 2.)]);
            Candidates::detect(&geometry, cfg, first)
                .replace(&mut geometry, cfg, 0.4, 0)
                .unwrap();
            assert_eq!(
                geometry.0[0].interiors()[0].0.len(),
                if first { 9 } else { 33 }
            );
        }
        let mut geometry = plate(vec![bore(7.5, 2.)]);
        let limit = Polyholes {
            max_edges: 3,
            ..cfg
        };
        assert!(
            Candidates::detect(&geometry, limit, true)
                .replace(&mut geometry, limit, 0.4, 0)
                .is_err()
        );
    }

    #[test]
    fn convexity_and_midpoint_checks_reject_non_circular_profiles() {
        let cfg = Polyholes::default();
        let mut partial = bore(0., 2.);
        partial.0.drain(3..9);
        assert!(Circle::detect(&partial, cfg.threshold).is_none());
        let mut dent = bore(0., 2.);
        dent.0[1] = Coord { x: 1., y: 0. };
        assert!(
            Circle::detect(
                &dent,
                Amount {
                    value: 100.,
                    percent: true
                }
            )
            .is_none()
        );
    }
}
