use super::{Adhesion, Point, Region};
use geo::{
    BooleanOps, Buffer, Closest, ClosestPoint, Contains, Distance, Euclidean, LineString, Polygon,
    algorithm::bool_ops::unary_union,
};

pub(super) type Disc = (Point, f64);

/// When elephant foot compensation splits an island, prefer its surviving
/// fragments to nearby contours from a different island.
pub(super) fn project(discs: &mut [Disc], raw: &Region, corrected: &Region) {
    for (p, _) in discs {
        let local = raw
            .iter()
            .find(|poly| poly.contains(p))
            .map(|poly| corrected.intersection(poly))
            .filter(|r| !r.0.is_empty());
        let target = local.as_ref().unwrap_or(corrected);
        if let Some(q) = target
            .iter()
            .flat_map(|poly| poly.rings())
            .filter_map(|ring| match ring.closest_point(p) {
                Closest::SinglePoint(q) | Closest::Intersection(q) => Some(q),
                _ => None,
            })
            .min_by(|a, b| {
                Euclidean
                    .distance(&*p, a)
                    .total_cmp(&Euclidean.distance(&*p, b))
            })
        {
            *p = q;
        }
    }
}

pub(super) fn patches(discs: &[Disc], model: &Region, a: Adhesion, pitch: f64) -> Vec<Polygon> {
    if discs.is_empty() || model.0.is_empty() {
        return Vec::new();
    }
    let polygons: Vec<_> = discs
        .iter()
        .map(|(p, r)| {
            // Brim.cpp uses exactly 24 sides, regardless of radius.
            let ring = LineString::from_iter((0..24).map(|i| {
                let (s, c) = (std::f64::consts::TAU * f64::from(i) / 24.).sin_cos();
                [p.x() + r * c, p.y() + r * s]
            }));
            Polygon::new(ring, vec![])
        })
        .collect();
    let mut patches = unary_union(&polygons);
    // Outer ears have their own radius even with zero brim width.
    // Inside a hole the configured brim width still limits the band.
    let width = if a.outer_only {
        0.
    } else {
        (a.width / (2. * pitch) + 1e-8).floor() * (2. * pitch)
    };
    let holes: Vec<_> = model
        .iter()
        .flat_map(|p| p.interiors())
        .map(|r| Polygon::new(r.clone(), vec![]))
        .collect();
    if !holes.is_empty() {
        let excluded = unary_union(&holes).buffer(-width - a.gap);
        patches = patches.difference(&excluded);
    }
    patches.0
}
