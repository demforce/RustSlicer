//! Slice only selected side facets at the same Z as the model. Project
//! their spans onto external beads before texture sampling, so a diagonal
//! between adjacent triangles does not create an extra smooth spot.
use crate::{
    mesh::{Mesh, PaintTarget, SeamPaint, Triangle},
    slice::{Point2, facet_segment},
};
use rstar::{
    AABB, RTree,
    primitives::{GeomWithData, Line, Rectangle},
};
use std::rc::Rc;

type Facet = GeomWithData<Rectangle<[f64; 3]>, Triangle>;

pub(crate) struct Paint {
    facets: RTree<Facet>,
    base: f64,
    offset: Point2,
}

pub(crate) struct Selection(RTree<Line<Point2>>);

impl Paint {
    pub fn new(mesh: &Mesh, offset: Point2) -> Option<Self> {
        let target = PaintTarget::FuzzySkin;
        let mut sides = Vec::new();
        let base = mesh.base();
        for (face, &label) in mesh.facet_map(target).labels().iter().enumerate() {
            if label == SeamPaint::Clear && mesh.facet_map(target).uniform(face).is_some() {
                continue;
            }
            mesh.visit_painted_face(target, face, |triangle, color| {
                if color != SeamPaint::Enforced {
                    return;
                }
                let bounds = AABB::from_points(&triangle);
                let (mut lo, mut hi) = (bounds.lower(), bounds.upper());
                // The slicer compares heights relative to the base as f32.
                lo[2] = f64::from((lo[2] - base) as f32);
                hi[2] = f64::from((hi[2] - base) as f32);
                if lo[2] < hi[2] {
                    sides.push(GeomWithData::new(Rectangle::from_corners(lo, hi), triangle));
                }
            });
        }
        (!sides.is_empty()).then(|| Self {
            facets: RTree::bulk_load(sides),
            base,
            offset,
        })
    }

    pub fn layer(&self, z: f64) -> Option<Rc<Selection>> {
        let h = z - self.base;
        let plane = f64::from(h as f32);
        let slab = AABB::from_corners([f64::MIN, f64::MIN, plane], [f64::MAX, f64::MAX, plane]);
        let segments: Vec<_> = self
            .facets
            .locate_in_envelope_intersecting(&slab)
            .filter_map(|side| {
                let [a, b] = facet_segment(&side.data, self.base, h, self.offset)?;
                Some(Line::new(a, b))
            })
            .collect();
        (!segments.is_empty()).then(|| Rc::new(Selection(RTree::bulk_load(segments))))
    }
}

impl Selection {
    // Clip the projected facet to the bead's longitudinal extent and
    // one wall width across it. A perpendicular facet touches a corner
    // but does not select the next wall.
    pub fn spans(&self, a: Point2, b: Point2, d: f64, width: f64, out: &mut Vec<(f64, f64)>) {
        out.clear();
        let area = AABB::from_corners(
            std::array::from_fn(|i| a[i].min(b[i]) - width),
            std::array::from_fn(|i| a[i].max(b[i]) + width),
        );
        let u = (b[0] - a[0]) / d;
        let v = (b[1] - a[1]) / d;
        let local = |p: Point2| {
            let (x, y) = (p[0] - a[0], p[1] - a[1]);
            ((u * x + v * y) / d, u * y - v * x)
        };
        for segment in self.0.locate_in_envelope_intersecting(&area) {
            let (x, y) = local(segment.from);
            let (s, t) = local(segment.to);
            let dx = s - x;
            let dy = t - y;
            if dx.abs() * d < dy.abs() || dx.abs() * d < 1e-6 {
                continue;
            }
            let mut lo = x.min(s).max(0.);
            let mut hi = x.max(s).min(1.);
            if dy.abs() > 1e-9 {
                let p = x + dx * (-width - y) / dy;
                let q = x + dx * (width - y) / dy;
                lo = lo.max(p.min(q));
                hi = hi.min(p.max(q));
            } else if y.abs() > width {
                continue;
            }
            if (hi - lo) * d > 1e-6 {
                out.push((lo, hi));
            }
        }
        out.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        out.dedup_by(|next, prev| {
            if (next.0 - prev.1) * d > 1e-6 {
                return false;
            }
            prev.1 = prev.1.max(next.1);
            true
        });
    }
}
