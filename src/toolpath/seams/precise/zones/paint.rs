//! Map the painted surface onto each finished extrusion loop. Project the
//! section of each labelled triangle, then union touching arcs before
//! sampling. An internal STL diagonal must not become a seam candidate.
use super::{EPS, Perimeter, Priority, Start, Zone};
use crate::{
    mesh::{Mesh, Point, SeamPaint, Triangle},
    slice::{Point2, facet_segment},
    toolpath::{length, seams::Key},
};
use rstar::{
    AABB, PointDistance, RTree,
    primitives::{GeomWithData, Line, Rectangle},
};
use std::collections::BTreeMap;

mod align;
mod near;

type Facet = GeomWithData<Rectangle<Point>, (usize, Priority)>;

pub(crate) struct Paint<'a> {
    tree: RTree<Facet>,
    faces: &'a [Triangle],
    parts: Vec<Triangle>,
    offset: Point2,
    base: f64,
    pub has_green: bool,
    has_red: bool,
    fitted: BTreeMap<(usize, Key), Point2>,
}

impl<'a> Paint<'a> {
    pub fn new(mesh: &'a Mesh, offset: Point2) -> Self {
        let mut facets = Vec::new();
        let faces = mesh.triangles();
        let mut parts = Vec::new();
        let mut add = |idx: usize, t: &Triangle, color: SeamPaint| {
            let priority = match color {
                SeamPaint::Clear => return,
                SeamPaint::Enforced => Priority::Enforced,
                SeamPaint::Blocked => Priority::Blocked,
            };
            let mut bounds = AABB::from_points(t);
            if bounds.lower()[2] == bounds.upper()[2] {
                return;
            }
            // Plane tests round Z relative to the object base to f32.
            let (mut lo, mut hi) = (bounds.lower(), bounds.upper());
            let pad = (hi[2] - mesh.base()) * f64::from(f32::EPSILON) + EPS;
            lo[2] -= pad;
            hi[2] += pad;
            bounds = AABB::from_corners(lo, hi);
            facets.push(GeomWithData::new(
                Rectangle::from_aabb(bounds),
                (idx, priority),
            ));
        };
        for (i, &color) in mesh.seam_paint().iter().enumerate() {
            add(i, &faces[i], color);
        }
        for i in mesh.seam_map().split_faces() {
            mesh.visit_seam_face(i, |t, color| {
                if color != SeamPaint::Clear {
                    add(faces.len() + parts.len(), &t, color);
                    parts.push(t);
                }
            });
        }
        let tree = RTree::bulk_load(facets);
        let has_green = tree.iter().any(|e| e.data.1 == Priority::Enforced);
        let has_red = tree.iter().any(|e| e.data.1 == Priority::Blocked);
        Self {
            has_red,
            faces,
            parts,
            has_green,
            tree,
            offset,
            base: mesh.base(),
            fitted: BTreeMap::new(),
        }
    }

    pub fn empty(&self) -> bool {
        self.tree.size() == 0
    }

    pub(super) fn zones(&self, ring: &Perimeter, z: f64) -> Vec<Zone> {
        if self.empty() {
            return Vec::new();
        }
        let path = ring.path;
        let reach = path.widths.iter().copied().fold(0., f64::max);
        let bounds = AABB::from_points(&path.points);
        let [x, y] = self.offset;
        let [a, b] = bounds.lower();
        let [u, v] = bounds.upper();
        let area = AABB::from_corners(
            [a - x - reach, b - y - reach, z],
            [u - x + reach, v - y + reach, z],
        );
        let mut arcs = self.direct(ring, z, area);
        self.nearby(ring, z, area, reach, &mut arcs);
        merge(arcs, ring.total)
    }

    fn triangle(&self, i: usize) -> &Triangle {
        self.faces
            .get(i)
            .unwrap_or_else(|| &self.parts[i - self.faces.len()])
    }

    fn direct(&self, ring: &Perimeter, z: f64, area: AABB<Point>) -> Vec<Zone> {
        let path = ring.path;
        let mut sections = self
            .tree
            .locate_in_envelope_intersecting(&area)
            .filter_map(|face| {
                let (i, rank) = face.data;
                let t = self.triangle(i);
                Some((
                    facet_segment(t, self.base, z - self.base, self.offset)?,
                    rank,
                ))
            })
            .peekable();
        if sections.peek().is_none() {
            return Vec::new();
        }
        let edges = RTree::bulk_load(
            path.points
                .windows(2)
                .enumerate()
                .map(|(i, e)| GeomWithData::new(Line::new(e[0], e[1]), i))
                .collect(),
        );
        let hole = path.is_hole();
        enum Projection {
            At(f64),
            Ambiguous,
        }
        let project = |p, direction: Point2| {
            let mut nearest = edges.nearest_neighbor_iter_with_distance_2(&p);
            let (item, d) = nearest.next()?;
            let mut edge = item.data;
            let mut start = Start::project_edge(path, edge, p);
            if hole {
                // In a bore the corner of the original STL can be
                // equidistant from two sides of the offset loop. Break
                // the tie in bed coordinates, independently of R-tree
                // order, so adjacent facets always share their endpoint.
                for (other, _) in nearest.take_while(|(_, dist)| *dist <= d + 1e-12) {
                    let alt = Start::project_edge(path, other.data, p);
                    // A sharp reentrant corner has two equally near
                    // projections on incident edges. Sample coverage
                    // if the bead still reaches the facet at the vertex.
                    let n = path.widths.len();
                    for i in [edge, (edge + 1) % n] {
                        if (other.data == i || (other.data + 1) % n == i)
                            && length(path.points[i], p)
                                <= path.widths[i].min(path.widths[(i + n - 1) % n])
                        {
                            return Some(Projection::Ambiguous);
                        }
                    }
                    if (alt.point[1], alt.point[0]) < (start.point[1], start.point[0]) {
                        start = alt;
                        edge = other.data;
                    }
                }
            }
            if length(p, start.point) > path.widths[edge] + EPS {
                return None;
            }
            // At a reentrant corner the nearest point may be on the side
            // perpendicular to the painted facet. Its tangent cannot
            // determine which side of the projected end is painted.
            let [u, v] = std::array::from_fn(|i| path.points[edge + 1][i] - path.points[edge][i]);
            let tangent = hole
                && (direction[0] * u + direction[1] * v).abs()
                    <= 1e-6 * direction[0].hypot(direction[1]) * u.hypot(v);
            Some(if tangent {
                Projection::Ambiguous
            } else {
                Projection::At(
                    ring.distances[start.edge] + length(path.points[start.edge], start.point),
                )
            })
        };
        let mut arcs = Vec::new();
        let mut ambiguous = [false; 2];
        for ([from, to], rank) in sections {
            let direction = [to[0] - from[0], to[1] - from[1]];
            let (Some(a), Some(b)) = (project(from, direction), project(to, direction)) else {
                continue;
            };
            let (Projection::At(a), Projection::At(b)) = (a, b) else {
                ambiguous[usize::from(rank == Priority::Blocked)] = true;
                continue;
            };
            let (lo, hi) = (a.min(b), a.max(b));
            if hi - lo < EPS {
                continue;
            }
            // Both projections may be close to the paint even though
            // the wall between them detours around a slot. The capsule
            // of a section is convex, so checking its vertices suffices.
            let stroke = Line::new(from, to);
            let covered = |lo: f64, hi: f64| {
                let begin = ring.distances.partition_point(|&d| d < lo);
                let end = ring.distances.partition_point(|&d| d <= hi);
                (begin..end)
                    .all(|i| stroke.distance_2(&path.points[i]) <= (path.widths[i] + EPS).powi(2))
            };
            if hi - lo > ring.total * 0.5 {
                if covered(hi, ring.total) && covered(0., lo) {
                    arcs.push(Zone {
                        lo: hi,
                        hi: ring.total,
                        rank,
                        sampled: false,
                    });
                    arcs.push(Zone {
                        lo: 0.,
                        hi: lo,
                        rank,
                        sampled: false,
                    });
                }
            } else if covered(lo, hi) {
                arcs.push(Zone {
                    lo,
                    hi,
                    rank,
                    sampled: false,
                });
            }
        }
        // Fall back to the existing 3D paint samples for this color.
        // Mixing accurate and ambiguous endpoints can leave half a
        // painted face when the other triangle crosses its diagonal.
        arcs.retain(|v| !ambiguous[usize::from(v.rank == Priority::Blocked)]);
        arcs
    }
}

fn merge(mut arcs: Vec<Zone>, total: f64) -> Vec<Zone> {
    // Blocked paint wins at a common endpoint. Weak boxes will be
    // applied after both colours, in their own priority order.
    arcs.sort_unstable_by(|a, b| b.rank.cmp(&a.rank).then(a.lo.total_cmp(&b.lo)));
    let mut result: Vec<Zone> = Vec::new();
    for arc in arcs {
        if let Some(last) = result.last_mut()
            && arc.rank == last.rank
            && arc.lo <= last.hi + EPS
        {
            last.hi = last.hi.max(arc.hi);
        } else {
            result.push(arc);
        }
    }
    for rank in [Priority::Blocked, Priority::Enforced] {
        let Some(first) = result.iter().position(|v| v.rank == rank) else {
            continue;
        };
        let last = result.iter().rposition(|v| v.rank == rank).unwrap();
        if first != last && result[first].lo <= EPS && result[last].hi >= total - EPS {
            result[first].lo = result.remove(last).lo - total;
        }
    }
    result
}
