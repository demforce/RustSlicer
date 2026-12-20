//! Convert directed slice loops to material before dimensional corrections.
use crate::{dimensions::clean_offset, slice::Point2, walls};
use geo::{
    Area, BooleanOps, IsConvex, LineString, MultiPolygon, Polygon, Simplify, Validation,
    algorithm::{
        bool_ops::FillRule,
        orient::{Direction, Orient},
        sweep::Intersections,
    },
    coordinate_position::{CoordPos, coord_pos_relative_to_ring},
    line_intersection::LineIntersection,
};

pub(crate) const INVALID: &str = "Contorni non validi, sovrapposti o con orientamento errato.";

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlicingMode {
    /// Preserve the original simulator's validation for unconfigured jobs.
    #[default]
    Strict,
    Regular,
    EvenOdd,
    CloseHoles,
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Slicing {
    pub mode: SlicingMode,
    pub closing_radius: Option<f64>,
    pub resolution: f64,
}

impl Slicing {
    pub(crate) const DEFAULT_CLOSING_RADIUS: f64 = 0.049;

    pub fn radius(self) -> f64 {
        self.closing_radius
            .unwrap_or(if self.mode == SlicingMode::Strict {
                0.
            } else {
                Self::DEFAULT_CLOSING_RADIUS
            })
    }

    pub(crate) fn validate(self) -> Result<(), String> {
        if [self.radius(), self.resolution]
            .iter()
            .any(|&v| !v.is_finite() || v < 0.)
        {
            return Err("Raggio di chiusura o risoluzione non validi.".into());
        }
        Ok(())
    }

    pub(crate) fn material(self, rings: &[Vec<Point2>]) -> Result<MultiPolygon, String> {
        if rings.is_empty() || rings.len() > 1024 {
            return Err("Sezione vuota o con troppi contorni.".into());
        }
        let outlines = rings.iter().map(|r| {
            let p = Polygon::new(LineString::from_iter(r.iter().copied()), vec![]);
            (p.signed_area(), p.into_inner().0)
        });
        let mut region = if self.mode == SlicingMode::Strict {
            strict(outlines.collect())?
        } else {
            // Keep the signs until the overlay. Orienting all rings first
            // would also plug legitimate holes in non-zero winding mode.
            let paths = MultiPolygon(
                outlines
                    .map(|(area, mut ring)| {
                        if self.mode == SlicingMode::CloseHoles && area < 0. {
                            ring.0.reverse();
                        }
                        Polygon::new(ring, vec![])
                    })
                    .collect(),
            );
            let rule = if self.mode == SlicingMode::EvenOdd {
                FillRule::EvenOdd
            } else {
                FillRule::NonZero
            };
            paths
                .union_with_fill_rule(&MultiPolygon::empty(), rule)
                .orient(Direction::Default)
        };
        let radius = self.radius();
        // Closing a convex solid cannot change its shape.
        if radius > 0.
            && !matches!(&region.0[..], [p] if p.interiors().is_empty() && p.exterior().is_convex())
        {
            let mut expanded = walls::inset(&region, -radius);
            clean_offset(&mut expanded);
            region = walls::inset(&expanded, radius).orient(Direction::Default);
            clean_offset(&mut region);
        }
        if region.0.is_empty() || region.0.len() > 1024 {
            return Err(INVALID.into());
        }
        // RDP may cross a neighbouring loop on a thin feature. In that
        // case retain the original section, including its holes.
        if self.resolution > 0. {
            // The first point survives closed-loop Douglas-Peucker. Anchor
            // convex curves after the upper extremum, as in the reference
            // polygon sweep, rather than at an arbitrary overlay vertex.
            for poly in &mut region.0 {
                poly.exterior_mut(anchor_curve);
            }
            let reduced = region.simplify(self.resolution);
            if reduced != region && reduced.is_valid() {
                region = reduced.orient(Direction::Default);
            }
        }
        Ok(region)
    }
}

fn anchor_curve(ring: &mut LineString) {
    if ring.0.len() <= 5 || !ring.is_convex() {
        return;
    }
    let n = ring.0.len() - 1;
    let top = (0..n)
        .max_by(|&a, &b| {
            let (p, q) = (ring.0[a], ring.0[b]);
            p.y.total_cmp(&q.y).then(p.x.total_cmp(&q.x))
        })
        .unwrap();
    ring.0[..n].rotate_left((top + 1) % n);
    ring.0[n] = ring.0[0];
}

fn strict(mut outlines: Vec<(f64, LineString)>) -> Result<MultiPolygon, String> {
    // The contour stitcher already guarantees unique incoming/outgoing
    // edges per vertex. Only adjacent edges may meet at an endpoint.
    let edges = outlines.iter().flat_map(|(_, ring)| ring.lines());
    for (a, b, hit) in Intersections::from_iter(edges) {
        if !(a.end == b.start || b.end == a.start)
            || matches!(hit, LineIntersection::Collinear { .. })
        {
            return Err(INVALID.into());
        }
    }
    // With crossing rings excluded, the smallest containing ring is the
    // direct parent. Alternating orientation supports arbitrarily nested islands.
    outlines.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    let mut children = vec![Vec::new(); outlines.len()];
    for (i, (area, ring)) in outlines.iter().enumerate() {
        let parent = (0..i)
            .rev()
            .find(|&j| coord_pos_relative_to_ring(ring.0[0], &outlines[j].1) == CoordPos::Inside);
        if *area == 0. || (*area < 0.) != parent.is_some_and(|j| outlines[j].0 > 0.) {
            return Err(INVALID.into());
        }
        if let Some(j) = parent
            && *area < 0.
        {
            children[j].push(ring.clone());
        }
    }
    let material = MultiPolygon(
        outlines
            .into_iter()
            .zip(children)
            .filter_map(|((area, ring), holes)| (area > 0.).then(|| Polygon::new(ring, holes)))
            .collect(),
    );
    Ok(material)
}

#[cfg(test)]
mod tests {
    use super::{Slicing, SlicingMode::*, *};

    fn square(x: f64, y: f64, w: f64) -> Vec<Point2> {
        vec![[x, y], [x + w, y], [x + w, y + w], [x, y + w], [x, y]]
    }

    fn slice(mode: SlicingMode, rings: &[Vec<Point2>]) -> MultiPolygon {
        Slicing {
            mode,
            closing_radius: Some(0.),
            ..Default::default()
        }
        .material(rings)
        .unwrap()
    }

    #[test]
    fn directed_winding_respects_nested_shells_and_inverted_input() {
        let mut rings = [square(0., 0., 10.), square(2., 2., 6.), square(4., 4., 2.)];
        assert!(Slicing::default().material(&rings).is_err());
        for mode in [Regular, CloseHoles] {
            assert_eq!(slice(mode, &rings).unsigned_area(), 100.);
        }
        assert_eq!(slice(EvenOdd, &rings).unsigned_area(), 68.);
        rings[1].reverse();
        for mode in [Strict, Regular, EvenOdd] {
            let region = slice(mode, &rings);
            assert_eq!(region.signed_area(), 68.);
            assert_eq!(region.0.len(), 2);
        }
        assert_eq!(slice(CloseHoles, &rings).unsigned_area(), 100.);
        for ring in &mut rings {
            ring.reverse();
        }
        assert_eq!(slice(Regular, &rings).signed_area(), 68.);
        assert_eq!(slice(CloseHoles, &rings).signed_area(), 100.);
    }

    #[test]
    fn overlaps_resolve_before_offsetting() {
        let mut rings = [square(0., 0., 8.), square(3., 3., 8.)];
        assert!(Slicing::default().material(&rings).is_err());
        assert_eq!(slice(Regular, &rings).unsigned_area(), 103.);
        assert_eq!(slice(EvenOdd, &rings).unsigned_area(), 78.);
        rings[0].reverse();
        assert_eq!(slice(Regular, &rings).unsigned_area(), 78.);
        assert_eq!(slice(CloseHoles, &rings).unsigned_area(), 103.);
    }

    #[test]
    fn closing_threshold_merges_islands_and_seals_small_holes() {
        let pair = [square(0., 0., 8.), square(8.08, 0., 8.)];
        let mut hole = square(4., 4., 0.08);
        hole.reverse();
        let perforated = [pair[0].clone(), hole];
        for (mode, closing_radius, closed) in [
            (Strict, None, false),
            (Regular, None, true),
            (Regular, Some(0.), false),
            (Strict, Some(0.041), true),
            (Regular, Some(0.039), false),
        ] {
            let settings = Slicing {
                mode,
                closing_radius,
                resolution: 0.,
            };
            let region = settings.material(&pair).unwrap();
            assert_eq!(region.0.len(), if closed { 1 } else { 2 });
            assert!((region.unsigned_area() - if closed { 128.64 } else { 128. }).abs() < 1e-5);
            let section = settings.material(&perforated).unwrap();
            assert_eq!(section.0[0].interiors().is_empty(), closed);
        }
    }

    #[test]
    fn coarse_resolution_is_independent_of_the_first_vertex() {
        let options = Slicing {
            resolution: 0.2,
            ..Default::default()
        };
        let mut points: Vec<_> = (0..64)
            .map(|i| {
                let (s, c) = (std::f64::consts::TAU * f64::from(i) / 64.).sin_cos();
                [8. * c, 8. * s]
            })
            .collect();
        let original = options.material(&[points.clone()]).unwrap();
        assert_eq!(original.0[0].exterior().0.len(), 17);
        for shift in [1, 3, 7, 18] {
            points.rotate_left(shift);
            assert_eq!(options.material(&[points.clone()]).unwrap(), original);
        }
    }

    #[test]
    fn resolution_reduces_vertices_without_crossing_a_hole() {
        let mut outline = square(0., 0., 10.);
        outline.insert(1, [5., -0.1]);
        let coarse = Slicing {
            resolution: 0.2,
            ..Default::default()
        };
        let reduced = coarse.material(&[outline.clone()]).unwrap();
        assert_eq!(reduced.0[0].exterior().0.len(), 5);
        let mut hole = square(4.99, -0.05, 0.1);
        hole.reverse();
        let preserved = coarse.material(&[outline, hole]).unwrap();
        assert!(preserved.is_valid());
        assert_eq!(preserved.0[0].exterior().0.len(), 6);
    }
}
