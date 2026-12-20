//! On a symmetric cross the two tips of the last stitched extrusion
//! compete for the seam. The ideal right angles are indistinguishable,
//! but the quantized skeleton can give them different angle penalties.
use super::grid::{
    Cross, GRID, V, cap, cost, cross_outline, dot, miters, norm, normal, projections, rounded,
    truncated,
};
use super::{Band, Mesh, Point2, Seam, Track, length};

// The root of a straight spoke lies between two reentrant vertices.
// A trailing edge gets an extra sample at the transition angle. On
// the other edges the two endpoint/line bisectors collapse to one node.
fn root(p: &[V; 12], i: usize, tip: V, angle: f64, uncertainty: f64) -> Option<V> {
    let (a, b) = (p[(i + 11) % 12], p[(i + 2) % 12]);
    if tip.y < 0. {
        let axis = normal(b - a);
        let span = norm(axis).trunc();
        let limit = (0.5 * (0.5 * angle.to_radians()).tan()) as f32;
        let shift = (span as f32 * limit).trunc();
        return Some(truncated((a + b) / 2.) + truncated(axis * f64::from(shift) / span));
    }
    let [left, right] = projections(p, i);
    // The fractional placement correction can affect either projection.
    // If their uncertainty intervals overlap across a rounding boundary
    // defer to the geometric comparison.
    if norm(left - right) <= 2. * uncertainty && rounded(left) != rounded(right) {
        return None;
    }
    Some(rounded(if tip.x < 0. || dot(left - right, tip) > 0. {
        left
    } else {
        right
    }))
}

pub(super) fn target(
    band: &Band,
    mesh: &Mesh,
    offset: Point2,
    arm: &Track,
    vertices: [Point2; 4],
) -> Option<usize> {
    let section = &band.section;
    let opts = section.options;
    let &[a, b, c, z] = arm.points.as_slice() else {
        return None;
    };
    if opts.seam != Seam::Aligned || opts.precise_outer_wall {
        return None;
    }
    let shared = |p| vertices.iter().position(|&v| length(v, p) < 1e-5);
    let (entry, exit) = (shared(b)?, shared(c)?);
    let Cross {
        points: p,
        origin,
        residual,
        entry: i,
    } = cross_outline(band, mesh, offset, a, false)?;
    let tol = 0.0001;
    if (norm(V::from(a) - origin) - norm(V::from(z) - origin)).abs() > tol {
        return None;
    }

    let j = (i + 9) % 12;
    // When neither leg carries the angle mark and the exit cap spans
    // the sweep axis, retain the first contact in sweep order.
    if p[i].y + p[(i + 1) % 12].y > 0. && p[j].x * p[(j + 1) % 12].x <= 0. {
        return None;
    }
    let v = miters(p);
    let start = cap(&p, &v, i);
    let end = cap(&p, &v, j);
    let sites = [
        end,
        root(&p, j, end, opts.wall_transition_angle, norm(residual))?,
        root(&p, i, start, opts.wall_transition_angle, norm(residual))?,
        start,
    ];
    // Require all four positions to agree with the printed path. This
    // excludes unsnapped transitions and unrelated shapes or offsets.
    if !sites
        .iter()
        .zip([z, c, b, a])
        .all(|(&site, point)| norm(origin + site / GRID - V::from(point)) < tol)
    {
        return None;
    }
    Some(if cost(sites, 0) < cost(sites, 3) {
        exit
    } else {
        entry
    })
}
