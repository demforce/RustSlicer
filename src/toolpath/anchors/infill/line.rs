//! Line infill alternates a straight stroke and a tilted one. The
//! oscillation depends on the full island span, before clipping holes.
use crate::toolpath::{Band, LIMIT, Paths, Region, anchors, plane, walls};
use geo::{BooleanOps, Coord, LineString, MultiLineString, MultiPolygon};

impl Paths {
    pub(in crate::toolpath) fn line_fill(
        &mut self,
        layer: &Band,
        region: &Region,
        angle: f64,
        spacing: f64,
        bead: f64,
        stitch: bool,
    ) -> Result<(), String> {
        let (s, c) = angle.to_radians().sin_cos();
        // X runs across the rows, Y advances along each stroke.
        let x = Coord { x: -s, y: c };
        let y = Coord { x: -c, y: -s };
        let contours = layer.sparse_contours(region, bead, self.surface.overlap);
        for (poly, contour) in region.iter().zip(contours.iter()) {
            let center = Coord::from(self.frames.sparse_center(layer, poly));
            for mask in &contour.mask {
                let mut lo = [f64::INFINITY; 2];
                let mut hi = [f64::NEG_INFINITY; 2];
                for &p in mask.exterior().coords() {
                    let v = p - center;
                    for (i, u) in [x, y].into_iter().enumerate() {
                        let d = v.x * u.x + v.y * u.y;
                        lo[i] = lo[i].min(d);
                        hi[i] = hi[i].max(d);
                    }
                }
                let [left, bottom] = lo.map(|d| (d / spacing).floor() * spacing);
                let n = ((hi[0] + 0.0001 - left) / spacing).floor() as usize + 1;
                if n > self.remaining.saturating_mul(2).max(64) {
                    return Err(LIMIT.into());
                }
                let lines = MultiLineString(
                    (0..n)
                        .map(|i| {
                            let mid = left + i as f64 * spacing;
                            let delta = if i % 2 == 1 { spacing - bead } else { 0. };
                            LineString(vec![
                                center + x * (mid - delta) + y * bottom,
                                center + x * (mid + delta) + y * hi[1],
                            ])
                        })
                        .collect(),
                );
                // Leave room inside the original half-pitch inset for
                // the axial extension of each clipped stroke.
                let pad = 0.02_f64.min(0.19 * bead);
                let clipped = if mask.interiors().is_empty()
                    && let Some(rect) = walls::box_bounds(mask.exterior())
                {
                    let extra = Coord { x: pad, y: pad };
                    let rect = geo::Rect::new(rect.min() - extra, rect.max() + extra);
                    MultiLineString(
                        lines
                            .iter()
                            .flat_map(|l| plane::clip_box(l, rect).0)
                            .collect(),
                    )
                } else {
                    walls::inset(&MultiPolygon(vec![mask.clone()]), -pad).clip(&lines, false)
                };
                let mut segments = Vec::new();
                for line in anchors::rejoin(clipped) {
                    let a = line.0[0];
                    let b = *line.0.last().unwrap();
                    let d = b - a;
                    let extend = y * (0.3 * bead);
                    let (a, b) = if d.x * y.x + d.y * y.y > 0. {
                        (a, b)
                    } else {
                        (b, a)
                    };
                    segments.push([(a - extend).into(), (b + extend).into()]);
                }
                self.line_chains(
                    contour.boundary.as_ref().unwrap_or(poly),
                    segments,
                    x,
                    spacing,
                    bead,
                    stitch,
                )?;
            }
        }
        Ok(())
    }
}

// Link nearby tips in order of distance. A path can turn onto the next
// line only if both projected gaps fit and the connector stays in material.
impl Paths {
    fn line_chains(
        &mut self,
        source: &geo::Polygon,
        segments: Vec<[crate::slice::Point2; 2]>,
        x: Coord,
        spacing: f64,
        bead: f64,
        stitch: bool,
    ) -> Result<(), String> {
        use super::{Hit, INTERIOR, Link, Role, close_gaps, root};
        use geo::{Contains, Line};
        use rstar::{RTree, primitives::GeomWithData};
        let mut parents: Vec<_> = (0..segments.len()).collect();
        let hits: Vec<_> = segments
            .into_iter()
            .flatten()
            .map(|point| Hit {
                point,
                row: 0,
                along: 0.,
                edge: 0,
                ring: INTERIOR,
                fraction: 0.,
            })
            .collect();
        if hits.len() > self.remaining.saturating_mul(2) {
            return Err(LIMIT.into());
        }
        let tree = RTree::bulk_load(
            hits.iter()
                .enumerate()
                .map(|(i, h)| GeomWithData::new(h.point, i))
                .collect(),
        );
        let mut offers = vec![];
        for (i, h) in hits.iter().enumerate() {
            for tip in tree.locate_within_distance(h.point, 8. * spacing * spacing) {
                let j = tip.data;
                if j / 2 <= i / 2 {
                    continue;
                }
                let line = Line::new(h.point, *tip.geom());
                let across = (line.dx() * x.x + line.dy() * x.y).abs();
                let along = (line.dy() * x.x - line.dx() * x.y).abs();
                if (bead - 0.001..=2. * spacing - bead + 0.001).contains(&across)
                    && along <= 2. * spacing
                {
                    if offers.len() >= hits.len().saturating_mul(12) {
                        return Err(LIMIT.into());
                    }
                    let length = (across.hypot(along) * 1e6).round() as u64;
                    offers.push((length, i, j));
                }
            }
        }
        offers.sort_unstable();
        let mut links = vec![Link::default(); hits.len()];
        for (_, i, j) in offers {
            if !links[i].free() || !links[j].free() {
                continue;
            }
            let (a, b) = (root(&mut parents, i), root(&mut parents, j));
            if a != b && source.contains(&Line::new(hits[i].point, hits[j].point)) {
                parents[a] = b;
                links[i].to = Some(j);
                links[j].to = Some(i);
            }
        }
        if stitch {
            close_gaps(
                source,
                &hits,
                &mut links,
                super::stitch_limit(bead),
                &[],
                None,
            )?;
        }
        self.emit_chains(&hits, &links, Role::Sparse)
    }
}
