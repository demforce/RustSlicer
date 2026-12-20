//! Automatic direction of an external bridge, before the anchor overlap.
//! Only the outline left outside the layer below can force turns in air.
use super::Mask;
use geo::{Centroid, Coord, MultiPolygon, Polygon};

pub(crate) struct Contacts(Mask);
impl Contacts {
    pub fn new(lower: &MultiPolygon) -> Self {
        Self(Mask::new(lower))
    }

    pub fn angle(&self, polygon: &Polygon) -> f64 {
        let mut edges = Vec::new();
        let mut cuts = Vec::new();
        for edge in std::iter::once(polygon.exterior())
            .chain(polygon.interiors())
            .flat_map(|ring| ring.lines())
        {
            let d = edge.delta();
            let len = d.x.hypot(d.y);
            if len < 1e-6 {
                continue;
            }
            // Clipping can leave an entire collinear side with only part
            // of it on a support. Accumulate its actual floating length.
            cuts.clear();
            cuts.extend([0., 1.]);
            self.0.cuts(edge, &mut cuts);
            cuts.sort_unstable_by(f64::total_cmp);
            let free: f64 = cuts
                .windows(2)
                .filter_map(|pair| {
                    let t = (pair[0] + pair[1]) * 0.5;
                    let span = pair[1] - pair[0];
                    (span * len > 1e-6
                        && self.0.signed_distance((edge.start + d * t).into()) > 1e-4)
                        .then_some(span)
                })
                .sum();
            if free > 0. {
                edges.push(d * free);
            }
        }
        free_axis(edges).map_or_else(|| minor_axis(polygon), |(angle, _)| angle)
    }
}

// For a direction u, each edge e contributes |cross(u, e)|. Sorting
// unoriented edges through half a turn puts all negative contributions
// before u. Two vector sums then score every candidate in O(n log n)
// overall, even on a highly tessellated curve.
pub(crate) fn free_axis(edges: impl IntoIterator<Item = Coord>) -> Option<(f64, f64)> {
    let mut total = Coord::default();
    let mut sorted = Vec::new();
    for mut d in edges {
        let len = d.x.hypot(d.y);
        if len <= 1e-6 {
            continue;
        }
        if d.y < 0. || (d.y == 0. && d.x < 0.) {
            d = -d;
        }
        total = total + d;
        sorted.push((d.y.atan2(d.x), d, len));
    }
    sorted.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut best = None;
    let mut cost = f64::INFINITY;
    for (angle, d, len) in sorted {
        // total is the sum of the remaining edges minus the prefix.
        let score = (d.x * total.y - d.y * total.x).abs() / len;
        if score < cost - 1e-6 {
            let a = angle.to_degrees();
            best = Some((if a > 90. { a - 180. } else { a }, score));
            cost = score;
        }
        total = total - d * 2.;
    }
    best
}

/// The short principal axis of the covered area. Integrate
/// second moments over triangles about the centroid so remeshing a side
/// with more vertices cannot change its weight.
pub(crate) fn minor_axis(pocket: &Polygon) -> f64 {
    let Some(center) = pocket.centroid().map(|p| p.0) else {
        return 0.;
    };
    let (mut xx, mut yy, mut xy2) = (0., 0., 0.);
    for (i, ring) in std::iter::once(pocket.exterior())
        .chain(pocket.interiors())
        .enumerate()
    {
        let sign = ring
            .lines()
            .map(|edge| {
                let a = edge.start - center;
                let b = edge.end - center;
                a.x * b.y - a.y * b.x
            })
            .sum::<f64>()
            .signum()
            * if i == 0 { 1. } else { -1. };
        for edge in ring.lines() {
            let a = edge.start - center;
            let b = edge.end - center;
            let area = sign * (a.x * b.y - a.y * b.x);
            xx += area * (a.x * a.x + a.x * b.x + b.x * b.x);
            yy += area * (a.y * a.y + a.y * b.y + b.y * b.y);
            xy2 += area * (2. * (a.x * a.y + b.x * b.y) + a.x * b.y + b.x * a.y);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Rect;

    #[test]
    fn collinear_support_trims_only_the_covered_part_of_each_side() {
        let span = Rect::new([0., 0.], [8., 3.]).to_polygon();
        for (gap, expected) in [(1., 90.), (2., 0.)] {
            let below = MultiPolygon(vec![
                Rect::new([gap, -1.], [8. - gap, 0.]).to_polygon(),
                Rect::new([gap, 3.], [8. - gap, 4.]).to_polygon(),
            ]);
            // Both horizontal midpoints touch the support. The combined
            // floating length is 4 * gap against 6 mm of vertical edges.
            assert_eq!(Contacts::new(&below).angle(&span), expected);
        }
    }

    #[test]
    fn angular_sweep_matches_direct_projected_edge_sum() {
        assert_eq!(free_axis(vec![]), None);
        let mut edges = vec![Coord { x: -1., y: 0. }, Coord { x: 0., y: 1. }];
        for i in 1..100 {
            let d = Coord {
                x: f64::from(i * 19 % 23 - 11),
                y: f64::from(i * 37 % 31 - 15),
            };
            if d != Coord::default() {
                edges.extend([d * 0.25, -d * 0.75]);
            }
            let cost = |angle: f64| {
                let (s, c) = angle.sin_cos();
                edges.iter().map(|e| (e.x * s - e.y * c).abs()).sum::<f64>()
            };
            let best = edges
                .iter()
                .map(|e| cost(e.y.atan2(e.x)))
                .fold(f64::INFINITY, f64::min);
            let (got, score) = free_axis(edges.clone()).unwrap();
            assert!((score - best).abs() < 1e-8);
            assert!((cost(got.to_radians()) - best).abs() < 1e-8);
        }
    }
}
