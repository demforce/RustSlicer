//! Reconstruct candidate positions on the integer slicing grid for seam scoring.
use super::{Band, Mesh, Point2};
pub(super) use crate::walls::grid::*;
use geo::Area;

// SeamPlacer uses single precision for both the angle penalty and the
// final score. Rounding just once after a double calculation changes ties.
pub(super) fn cost(p: Quad, i: usize) -> f32 {
    let (a, b) = (p[i] - p[(i + 3) % 4], p[(i + 1) % 4] - p[i]);
    let turn = cross(a, b).atan2(dot(a, b)) as f32;
    let g = ((1. / (1. + 3. * turn * turn)).exp() - 1.) / (1_f32.exp() - 1.);
    1. + 0.6 * (g + 1. / (2. + (-turn).exp()))
}

pub(super) fn scaled(v: f64) -> f64 {
    (f64::from(v as f32) * GRID).trunc()
}

pub(super) struct Cross {
    pub points: [V; 12],
    pub origin: V,
    pub residual: V,
    pub entry: usize,
}

// Locate the requested cap independently of winding and of the
// starting vertex chosen by the polygon library.
pub(super) fn cross_outline(
    band: &Band,
    mesh: &Mesh,
    offset: Point2,
    tip: Point2,
    close_junction: bool,
) -> Option<Cross> {
    let section = &band.section;
    let opts = section.options;
    let [poly] = section.material.0.as_slice() else {
        return None;
    };
    let rim = &poly.exterior().0;
    if rim.len() != 13 || !poly.interiors().is_empty() || mesh.instance_z != 0. {
        return None;
    }
    let mut grid = Placement::new(mesh, offset);
    let origin = grid.origin();
    let residual = grid.residual;
    let mut p: [V; 12] = std::array::from_fn(|i| grid.local(rim[i]));
    if poly.signed_area() < 0. {
        p.reverse();
    }
    if close_junction {
        grid.closing_radius = section.closing_radius;
        let shift = grid.volume_shift();
        p = grid.close_junction(p.map(|v| v + shift));
    }
    let width = opts.outer_width.unwrap_or(section.plan.0);
    let precise = opts.precise_outer_wall && opts.sequence == crate::walls::Sequence::InnerOuter;
    let delta = scaled(width) - scaled(crate::job::bead_pitch(width, band.thickness));
    let points = outline(
        p,
        if precise { delta } else { delta / 2. },
        opts.wall_maximum_deviation,
    );
    let target = (V::from(tip) - origin) * GRID;
    let dist = |i: usize| norm((points[i] + points[(i + 1) % 12]) / 2. - target);
    let entry = (0..12).min_by(|&i, &j| dist(i).total_cmp(&dist(j)))?;
    Some(Cross {
        points,
        origin,
        residual,
        entry,
    })
}
