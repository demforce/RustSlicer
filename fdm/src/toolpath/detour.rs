//! Route the nozzle inside a layer, walking inset boundaries at crossings.
//! Deposited segments, their order, and the layer entry/exit positions stay fixed.
use super::{Band, EPS, Paths, Point2, Rc, Region, Section, length, walls};
use crate::{bridge::Mask, dimensions::clean_offset, job::bead_pitch, scarf::Amount};
use geo::{
    BooleanOps, Closest, ClosestPoint, CoordsIter, Line, LineString, Point,
    line_intersection::{LineIntersection, line_intersection},
};
use rstar::{RTree, RTreeObject, primitives::GeomWithData};

type Edge = GeomWithData<Line, (usize, usize)>;

#[derive(Clone, Copy)]
struct Hit {
    p: Point2,
    ring: usize,
    edge: usize,
}

pub(super) struct Guide {
    material: Mask,
    direct: Mask,
    corridor: Mask,
    rings: Vec<LineString>,
    index: RTree<Edge>,
    reach: f64,
    vertices: usize,
}

fn inside(mask: &Mask, a: Point2, b: Point2) -> bool {
    mask.contains(a) && !mask.intersects(Line::new(a, b))
}

impl Guide {
    fn new(region: &Region, pitch: f64, outer: f64, top: Option<&Region>) -> Self {
        // The quick test uses the external width. The boundary followed
        // by a diverted travel lies 1.5 perimeter pitches inside the part.
        let mut direct = walls::inset(region, 0.6 * outer);
        for factor in [0.5, 0.45] {
            if !direct.0.is_empty() {
                break;
            }
            direct = walls::inset(region, factor * outer);
        }
        let mut boundary = walls::inset(region, 1.5 * pitch);
        // Stay off exposed top skin when walking the perimeter. The
        // skin mask can change even for an otherwise identical section.
        if let Some(top) = top {
            boundary = boundary.difference(&walls::inset(top, 0.6 * pitch));
        }
        clean_offset(&mut boundary);
        // Keep boundary-following legs inside the visibility test by a
        // fraction of a micron, even when tangent to an offset corner.
        let corridor = Mask::new(&walls::inset(&boundary, -0.0001));
        let vertices = region.coords_count() + direct.coords_count() + boundary.coords_count();
        let mut rings = vec![];
        let mut edges = vec![];
        for polygon in boundary {
            let (shell, holes) = polygon.into_inner();
            for ring in std::iter::once(shell).chain(holes) {
                let id = rings.len();
                edges.extend(
                    ring.lines()
                        .enumerate()
                        .map(|(i, edge)| GeomWithData::new(edge, (id, i))),
                );
                rings.push(ring);
            }
        }
        Self {
            vertices,
            material: Mask::new(region),
            direct: Mask::new(&direct),
            corridor,
            rings,
            index: RTree::bulk_load(edges),
            reach: 2. * pitch,
        }
    }

    fn project(&self, p: Point2, toward: Point2) -> Option<(Point2, Option<Hit>)> {
        if self.corridor.contains(p) {
            return Some((p, None));
        }
        let point = Point::from(p);
        // A reentrant corner can have two equally close projections.
        // Prefer the side facing the other endpoint to avoid a U-turn.
        let mut best = None;
        let mut radius = self.reach;
        for edge in self.index.nearest_neighbor_iter(&point) {
            let q: Point2 = match edge.geom().closest_point(&point) {
                Closest::SinglePoint(q) | Closest::Intersection(q) => q.0.into(),
                Closest::Indeterminate => continue,
            };
            let d = length(p, q);
            if d > radius + EPS {
                break;
            }
            radius = radius.min(d);
            if best.is_none_or(|(prev, _)| length(q, toward) < length(prev, toward)) {
                best = Some((q, edge));
            }
        }
        let (q, edge) = best?;
        if length(p, q) > self.reach || !inside(&self.material, p, q) {
            return None;
        }
        Some((
            q,
            Some(Hit {
                p: q,
                ring: edge.data.0,
                edge: edge.data.1,
            }),
        ))
    }

    // Follow the shorter of the two arcs from one boundary hit to the
    // other. The ring includes its closing vertex.
    fn walk(&self, from: Hit, to: Hit, out: &mut Vec<Point2>) {
        let ring = &self.rings[from.ring].0;
        let n = ring.len() - 1;
        let count = (to.edge + n - from.edge) % n;
        if count == 0 {
            return;
        }
        let forward = (1..=count).map(|k| Point2::from(ring[(from.edge + k) % n]));
        let backward = (0..n - count).map(|k| Point2::from(ring[(from.edge + n - k) % n]));
        let cost = |points: &mut dyn Iterator<Item = Point2>| {
            let mut last = from.p;
            let mut total = 0.;
            for p in points {
                total += length(last, p);
                last = p;
            }
            total + length(last, to.p)
        };
        if cost(&mut forward.clone()) <= cost(&mut backward.clone()) {
            out.extend(forward);
        } else {
            out.extend(backward);
        }
    }

    fn around(
        &self,
        a: Point2,
        b: Point2,
        start: Option<Hit>,
        end: Option<Hit>,
    ) -> Option<Vec<Point2>> {
        let line = Line::new(a, b);
        let mut hits = Vec::new();
        hits.extend(start);
        for edge in self.index.locate_in_envelope_intersecting(&line.envelope()) {
            if let Some(LineIntersection::SinglePoint { intersection, .. }) =
                line_intersection(line, *edge.geom())
            {
                hits.push(Hit {
                    p: intersection.into(),
                    ring: edge.data.0,
                    edge: edge.data.1,
                });
            }
        }
        hits.extend(end);
        hits.sort_by(|u, v| length(a, u.p).total_cmp(&length(a, v.p)));
        hits.dedup_by(|u, v| u.ring == v.ring && length(u.p, v.p) < EPS);
        // Skip intervals inside the part. In particular, endpoints on
        // the outer rim must not hide a hole crossed between them.
        let mut path = vec![a];
        for pair in hits.windows(2) {
            let (first, next) = (pair[0], pair[1]);
            if first.ring == next.ring && !inside(&self.corridor, first.p, next.p) {
                path.push(first.p);
                self.walk(first, next, &mut path);
                path.push(next.p);
            }
        }
        path.push(b);
        path.dedup_by(|u, v| length(*u, *v) < EPS);
        // String pulling removes collinear contacts and unnecessary
        // corners. Reject paths through disconnected inset components.
        let mut result = vec![a];
        for pair in path.windows(2) {
            let last = *result.last().unwrap();
            if !inside(&self.corridor, last, pair[1]) {
                if length(last, pair[0]) < EPS || !inside(&self.corridor, pair[0], pair[1]) {
                    return None;
                }
                result.push(pair[0]);
            }
        }
        result.push(b);
        Some(result)
    }

    fn route(
        &self,
        section: &Section,
        from: Point2,
        to: Point2,
        limit: Amount,
    ) -> Option<Vec<Point2>> {
        if inside(&self.direct, from, to) {
            return None;
        }
        let separate = section.layout.as_ref().is_some_and(|layout| {
            layout.island(&section.material, from) != layout.island(&section.material, to)
        });
        self.detour(from, to, limit, separate)
    }

    fn detour(
        &self,
        from: Point2,
        to: Point2,
        limit: Amount,
        separate: bool,
    ) -> Option<Vec<Point2>> {
        let (a, start) = self.project(from, to)?;
        let (b, end) = self.project(to, a)?;
        let mut path = if length(a, b) < EPS {
            vec![a]
        } else if separate || inside(&self.corridor, a, b) {
            vec![a, b]
        } else {
            self.around(a, b, start, end)?
        };
        // Crossing air between disconnected islands is unavoidable. Enter
        // and leave from the interior rather than following an outer seam.
        path.retain(|&p| length(from, p) > EPS && length(p, to) > EPS);
        if path.is_empty() {
            return None;
        }
        let direct = length(from, to);
        let mut distance = 0.;
        let mut last = from;
        for &p in &path {
            distance += length(last, p);
            last = p;
        }
        let extra = distance + length(last, to) - direct;
        if extra < EPS || limit.value > 0. && extra > limit.resolve(direct) + EPS {
            return None;
        }
        Some(path)
    }
}

// Retraction is decided after adhesion and model ordering. Keep only the
// spatial indices needed to re-route from the actual end of a wipe. Cap
// the retained geometry on jobs with many distinct cross-sections.
#[derive(Default)]
pub(crate) struct WipeRoutes {
    layers: Vec<Option<Rc<Guide>>>,
    vertices: usize,
}

impl WipeRoutes {
    pub(crate) fn prepend(&mut self, n: usize) {
        if !self.layers.is_empty() {
            self.layers.splice(..0, std::iter::repeat_n(None, n));
        }
    }
    fn remember(&mut self, index: usize, guide: &Rc<Guide>) {
        let previous = self.layers.last().and_then(Option::as_ref);
        if !previous.is_some_and(|g| Rc::ptr_eq(g, guide)) {
            if self.vertices + guide.vertices > 300_000 {
                return;
            }
            self.vertices += guide.vertices;
        }
        self.layers.resize(index, None);
        self.layers.push(Some(guide.clone()));
    }

    pub(crate) fn repeat(&mut self, index: usize) {
        if let Some(Some(guide)) = self.layers.get(index - 2).cloned() {
            self.layers.resize(index, None);
            self.layers.push(Some(guide));
        }
    }

    pub(crate) fn approach(
        &self,
        index: usize,
        from: Point2,
        to: Point2,
        limit: Amount,
    ) -> Option<Vec<Point2>> {
        let guide = self.layers.get(index)?.as_ref()?;
        if inside(&guide.direct, from, to) {
            return Some(vec![]);
        }
        // Never introduce a shortcut between separate components. When
        // no continuous corridor exists retain the original checked path.
        guide.detour(from, to, limit, false)
    }
}

impl Paths {
    pub(crate) fn route(
        &mut self,
        band: &Band,
        above: Option<&Band>,
        start: usize,
        limit: Amount,
        wipes: Option<&mut WipeRoutes>,
    ) -> Result<(), String> {
        let section = &band.section;
        let exposed;
        let local = std::cell::OnceCell::new();
        let top = if self.moves.iter().any(|m| m.role == crate::job::Role::Top) {
            if let Some(upper) = above {
                exposed = section.fill.difference(upper.section.outline());
                Some(&exposed)
            } else {
                Some(&section.fill)
            }
        } else {
            None
        };
        let cache = if top.is_some() {
            &local
        } else {
            &section.guide
        };
        let mut routed = Vec::new();
        let mut next = 0;
        for i in start..self.moves.len() {
            let m = self.moves[i];
            if m.role != crate::job::Role::Travel {
                continue;
            }
            let guide = cache.get_or_init(|| {
                let opts = section.options;
                let spacing = bead_pitch(opts.inner_width.unwrap_or(self.nominal), band.thickness);
                Rc::new(Guide::new(
                    &section.material,
                    spacing,
                    opts.outer_width.unwrap_or(self.nominal),
                    top,
                ))
            });
            if let Some(via) = guide.route(section, m.from, m.to, limit) {
                self.charge(via.len())?;
                routed.extend_from_slice(&self.moves[next..i]);
                let mut from = m.from;
                for to in via {
                    routed.push(crate::job::Move { from, to, ..m });
                    from = to;
                }
                routed.push(crate::job::Move { from, ..m });
                next = i + 1;
            }
        }
        if let (Some(routes), Some(guide)) = (wipes, cache.get()) {
            routes.remember(band.index + self.raft_layers, guide);
        }
        if next > 0 {
            routed.extend_from_slice(&self.moves[next..]);
            self.moves = routed;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walls::WallSettings;
    use geo::Contains;
    const UNLIMITED: Amount = Amount {
        value: 0.,
        percent: false,
    };

    fn frame() -> Section {
        let outer = vec![[0., 0.], [20., 0.], [20., 20.], [0., 20.], [0., 0.]];
        let hole = vec![[6., 6.], [6., 14.], [14., 14.], [14., 6.], [6., 6.]];
        Section::test_section(vec![outer, hole], 0.4, 0.36, 1, WallSettings::classic()).unwrap()
    }

    fn distance(section: &Section, guide: &Guide, from: Point2, to: Point2) -> f64 {
        let path = guide
            .route(section, from, to, UNLIMITED)
            .expect("reachable");
        let mut a = from;
        let mut total = 0.;
        for b in path.into_iter().chain([to]) {
            assert!(section.material.contains(&Line::new(a, b)), "{a:?}->{b:?}");
            assert!(length(a, b) > EPS);
            total += length(a, b);
            a = b;
        }
        total
    }

    #[test]
    fn wipe_routes_share_repeated_layers_and_respect_the_detour_limit() {
        let s = frame();
        let g = Rc::new(Guide::new(&s.material, 0.36, 0.4, None));
        let mut routes = WipeRoutes::default();
        routes.remember(2, &g);
        routes.remember(3, &g);
        routes.repeat(4);
        assert_eq!(routes.vertices, g.vertices);
        let (from, to) = ([3., 8.], [17., 8.]);
        let limited = Amount {
            value: 0.1,
            percent: false,
        };
        assert!(routes.approach(1, from, to, UNLIMITED).is_none());
        assert!(routes.approach(4, from, to, limited).is_none());
        let via = routes.approach(4, from, to, UNLIMITED).unwrap();
        assert_eq!(via, g.route(&s, from, to, UNLIMITED).unwrap());
        assert!(
            routes
                .approach(2, from, [3., 16.], limited)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn visibility_follows_the_short_arc_in_both_directions() {
        let s = frame();
        let g = Guide::new(&s.material, 0.36, 0.4, None);
        for (from, to) in [
            ([3., 8.], [17., 8.]),
            ([0.2, 8.], [19.8, 8.]),
            ([5.8, 8.], [14.2, 8.]),
        ] {
            let d = distance(&s, &g, from, to);
            assert!((d - distance(&s, &g, to, from)).abs() < EPS);
            let path = g.route(&s, from, to, UNLIMITED).unwrap();
            assert!(path.iter().all(|p| p[1] <= 8.0 + EPS));
            assert!(path.iter().any(|p| (p[1] - 5.46).abs() < EPS));
        }
        assert!(g.route(&s, [1., 1.], [18., 1.], UNLIMITED).is_none());
    }

    #[test]
    fn cap_counts_only_extra_distance_and_allows_equality() {
        let s = frame();
        let g = Guide::new(&s.material, 0.36, 0.4, None);
        let (a, b) = ([4., 9.], [16., 9.]);
        let extra = distance(&s, &g, a, b) - length(a, b);
        for percent in [true, false] {
            let value = if percent {
                100. * extra / length(a, b)
            } else {
                extra
            };
            assert!(g.route(&s, a, b, Amount { value, percent }).is_some());
            assert!(
                g.route(
                    &s,
                    a,
                    b,
                    Amount {
                        value: value - 0.01,
                        percent
                    }
                )
                .is_none()
            );
            assert!(g.route(&s, a, b, Amount { value: 0., percent }).is_some());
        }
    }

    #[test]
    fn walks_multiple_holes_without_cutting_the_separating_wall() {
        let s = Section::test_section(
            vec![
                vec![[0., 0.], [30., 0.], [30., 20.], [0., 20.], [0., 0.]],
                vec![[4., 5.], [4., 12.], [10., 12.], [10., 5.], [4., 5.]],
                vec![[16., 8.], [16., 16.], [24., 16.], [24., 8.], [16., 8.]],
            ],
            0.4,
            0.36,
            1,
            WallSettings::classic(),
        )
        .unwrap();
        let g = Guide::new(&s.material, 0.36, 0.4, None);
        assert!(distance(&s, &g, [1., 10.], [29., 10.]) > 28.);
    }

    #[test]
    fn top_mask_keeps_a_boundary_walk_away_from_exposed_skin() {
        let s = frame();
        let top = Region::new(vec![geo::Rect::new((1., 1.), (19., 5.)).to_polygon()]);
        let g = Guide::new(&s.material, 0.36, 0.4, Some(&top));
        let path = g.route(&s, [0.2, 2.5], [19.8, 2.5], UNLIMITED).unwrap();
        assert!(path.iter().any(|p| p[1] < 1.3));
        assert!(path.iter().all(|p| p[1] <= 3.));
    }

    #[test]
    fn concavity_and_collapsed_corridor() {
        let s = Section::test_section(
            vec![vec![
                [0., 0.],
                [20., 0.],
                [20., 6.],
                [6., 6.],
                [6., 20.],
                [0., 20.],
                [0., 0.],
            ]],
            0.4,
            0.36,
            1,
            WallSettings::classic(),
        )
        .unwrap();
        let g = Guide::new(&s.material, 0.36, 0.4, None);
        let (a, b) = ([15., 3.], [3., 15.]);
        assert!(distance(&s, &g, a, b) > length(a, b));
        let empty = Guide::new(&s.material, 10., 0.4, None);
        assert!(empty.route(&s, a, b, UNLIMITED).is_none());
    }
}
