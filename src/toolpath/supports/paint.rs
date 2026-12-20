//! Combine solid support masks with painted contact regions.
//! Project the downward-facing part of each painted triangle onto the first
//! slice above it. A sloping facet may contribute to several different masks.
use super::{Band, EPS, LIMIT, Polygon, Region, unary_union};
use crate::{
    mesh::{Mesh, PaintTarget, Point, SeamPaint, SupportVolumeKind},
    slice::Planes,
};
use geo::{Area, BooleanOps, Buffer};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Annotations(BTreeMap<usize, Mask>);

struct Mask {
    enforced: Region,
    blocked: Region,
}

fn clip(vertices: &[Point], z: f64, above: bool) -> Vec<Point> {
    let mut out = Vec::with_capacity(vertices.len() + 1);
    let Some(&start) = vertices.last() else {
        return out;
    };
    let mut a = start;
    let inside = |p: Point| (p[2] >= z) == above;
    for &b in vertices {
        if inside(a) != inside(b) {
            let t = (z - a[2]) / (b[2] - a[2]);
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), z]);
        }
        if inside(b) {
            out.push(b);
        }
        a = b;
    }
    out
}

impl Annotations {
    pub(crate) fn new(
        mesh: &Mesh,
        offset: [f64; 2],
        planes: &Planes,
        tree: bool,
    ) -> Result<Self, String> {
        let target = PaintTarget::Support;
        let map = mesh.facet_map(target);
        if planes.len() < 2 || (map.labels().is_empty() && mesh.support_volumes().len() == 0) {
            return Ok(Self::default());
        }
        let z: Vec<_> = (0..planes.len())
            .map(|i| planes.mesh_z(i) - mesh.base())
            .collect();
        let mut pieces = BTreeMap::<usize, [Vec<Polygon>; 2]>::new();
        let mut budget = 2_000_000usize;
        let slicing = crate::slicing::Slicing {
            mode: crate::slicing::SlicingMode::Regular,
            closing_radius: Some(0.),
            ..Default::default()
        };
        for (kind, faces) in mesh.support_volumes() {
            let slot = usize::from(kind == SupportVolumeKind::Blocker);
            planes.visit_mask(faces, offset, &mut budget, 1, |i, layer| {
                pieces.entry(i).or_default()[slot].extend(slicing.material(&layer.contours)?.0);
                Ok(())
            })?;
        }
        let count = if map.labels().is_empty() {
            0
        } else {
            mesh.face_count()
        };
        for face in 0..count {
            if map.uniform(face) == Some(SeamPaint::Clear) {
                continue;
            }
            mesh.visit_painted_face(target, face, |triangle, color| {
                if color == SeamPaint::Clear || budget == 0 {
                    return;
                }
                let [a, b, c] = triangle;
                if (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) >= -1e-12 {
                    return;
                }
                let t = triangle.map(|[x, y, h]| [x + offset[0], y + offset[1], h - mesh.base()]);
                let [a, b, c] = t.map(|p| p[2]);
                let first = z.partition_point(|&v| v <= a.min(b).min(c)).max(1);
                let last = z
                    .partition_point(|&v| v <= a.max(b).max(c))
                    .min(z.len() - 1);
                for i in first..=last {
                    let vertices = clip(&clip(&t, z[i - 1], true), z[i], false);
                    budget = budget.saturating_sub(vertices.len() + 1);
                    if budget == 0 {
                        break;
                    }
                    if vertices.len() < 3 {
                        continue;
                    }
                    let poly = Polygon::new(
                        vertices.into_iter().rev().map(|[x, y, _]| (x, y)).collect(),
                        vec![],
                    );
                    if poly.unsigned_area() > EPS * EPS {
                        pieces.entry(i).or_default()[usize::from(color == SeamPaint::Blocked)]
                            .push(poly);
                    }
                }
            });
            if budget == 0 {
                return Err(LIMIT.into());
            }
        }
        Ok(Self(
            pieces
                .into_iter()
                .map(|(i, [yes, no])| {
                    // SupportMaterial.cpp expands blockers by 1000 * EPSILON (0.1 mm).
                    let blocked = if no.is_empty() {
                        Region::empty()
                    } else {
                        unary_union(&no).buffer(if tree { 0.2 } else { 0.1 })
                    };
                    let enforced = if yes.is_empty() {
                        Region::empty()
                    } else {
                        unary_union(&yes)
                    };
                    (i, Mask { enforced, blocked })
                })
                .collect(),
        ))
    }

    pub(super) fn block(&self, i: usize, region: &mut Region) {
        if let Some(mask) = self.0.get(&i)
            && !mask.blocked.0.is_empty()
            && !region.0.is_empty()
        {
            *region = region.difference(&mask.blocked);
        }
    }

    pub(super) fn enforced(&self, current: &Band, previous: &Band) -> Option<Region> {
        let mask = self.0.get(&current.index)?;
        if mask.enforced.0.is_empty() {
            return None;
        }
        let area = mask
            .enforced
            .intersection(current.section.outline())
            .difference(previous.section.outline());
        (!area.0.is_empty()).then_some(area)
    }
}
