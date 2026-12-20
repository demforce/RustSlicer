//! Clip the model-aligned sparse grid once and use the order of its
//! intersections around each ring to grow anchors along free edges.
use super::{LIMIT, Paths, Region, Role};
mod infill;
mod route;
use crate::{
    coverage,
    medial::{length, mix},
    slice::Point2,
    slicing::INVALID,
};
use geo::{Coord, Line};
pub(super) use infill::Contour;
pub(crate) use infill::SpanCache;
pub(super) use infill::multiline::{Bands, Groups, Strokes, outlines, rejoin};
pub(crate) use route::Cache;
use rstar::{PointDistance, RTree};
use std::cell::OnceCell;

struct Hit {
    row: i64,
    along: f64,
    point: Point2,
    ring: usize,
    edge: usize,
    fraction: f64,
}

struct Arc {
    a: usize,
    b: usize,
    via: Vec<Point2>,
}

// Take returns around holes first, then protect deep corners before
// filling in straight zigzags. Ties use scan order at micron precision.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Cap,
    Zigzag,
    Deep(u64),
    Hole,
}

impl Arc {
    fn length(&self, hits: &[Hit]) -> f64 {
        let mut last = hits[self.a].point;
        let mut distance = 0.;
        for &point in &self.via {
            distance += length(last, point);
            last = point;
        }
        distance + length(last, hits[self.b].point)
    }

    fn depth(&self, hits: &[Hit]) -> f64 {
        let chord = Line::new(hits[self.a].point, hits[self.b].point);
        self.via
            .iter()
            .map(|&p| chord.distance_2(&p.into()))
            .fold(0., f64::max)
            .sqrt()
    }

    fn priority(&self, hits: &[Hit], grid: &Grid) -> Priority {
        if grid.pattern != Pattern::Sparse {
            return Priority::Zigzag;
        }
        let (a, b) = (self.a, self.b);
        if hits[a].row == hits[b].row && a ^ 1 != b {
            return Priority::Hole;
        }
        let depth = self.depth(hits);
        if depth > 1.3 * grid.spacing {
            Priority::Deep((depth * 1000.).round() as u64)
        } else if a ^ 1 == b {
            Priority::Cap
        } else {
            Priority::Zigzag
        }
    }

    fn partial(&self, hits: &[Hit], from: usize, remove: f64) -> Vec<Point2> {
        self.partial_on_side(hits, from == self.b, remove)
    }

    // Specify the direction explicitly when a ring has only one hit.
    fn partial_on_side(&self, hits: &[Hit], reverse: bool, remove: f64) -> Vec<Point2> {
        let mut path = Vec::with_capacity(self.via.len() + 2);
        path.push(hits[self.a].point);
        path.extend(&self.via);
        path.push(hits[self.b].point);
        if reverse {
            path.reverse();
        }
        trim(&mut path, remove);
        path.remove(0);
        path
    }

    // Only one end may touch the raster. Leave half a bead of space
    // before the other end to avoid closing a chain or overfilling a T.
    fn attach(mut self, hits: &[Hit], links: &mut [Link], bead: f64, prefer_first: bool) {
        let (a, b) = (self.a, self.b);
        let (start, end) = if links[a].free() && (!links[b].free() || !prefer_first || a < b) {
            (a, b)
        } else if links[b].free() {
            self.via.reverse();
            (b, a)
        } else {
            return;
        };
        self.via.insert(0, hits[start].point);
        self.via.push(hits[end].point);
        trim(&mut self.via, bead * 0.5);
        links[start].via = self.via.split_off(1);
    }
}

// Exclude the tips, where the outline is meant to meet the raster.
// Any closer parallel return along the middle would deposit twice.
fn row_cores(hits: &[Hit], pitch: f64) -> RTree<Line> {
    let rows = hits.chunks_exact(2).filter_map(|pair| {
        let (p, q) = (pair[0].point, pair[1].point);
        let len = length(p, q);
        let trim = 1.7 * pitch;
        (len > 2. * trim).then(|| Line::new(mix(p, q, trim / len), mix(q, p, trim / len)))
    });
    RTree::bulk_load(rows.collect())
}

// A row may already cover the middle of a boundary arc. Retain the
// unobstructed length at either end for a return to the nearest row.
fn open_ends(
    rows: &RTree<Line>,
    start: Point2,
    via: &[Point2],
    end: Point2,
    pitch: f64,
) -> Option<(f64, f64, f64)> {
    let radius = 0.8 * pitch;
    let (mut first, mut last) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut prev = start;
    let mut total = 0.;
    for &p in via.iter().chain([&end]) {
        let bounds = coverage::bounds(prev, p, radius);
        coverage::intervals(
            prev,
            p,
            radius,
            rows.locate_in_envelope_intersecting(&bounds),
            |a, b| {
                first = first.min(total + a);
                last = last.max(total + b);
            },
        );
        total += length(prev, p);
        prev = p;
    }
    (last > first).then_some((first, total - last, total))
}

fn trim(points: &mut Vec<Point2>, mut distance: f64) {
    while points.len() >= 2 {
        let b = points.pop().unwrap();
        let a = *points.last().unwrap();
        let len = length(a, b);
        if len > distance {
            points.push(mix(b, a, distance / len));
            break;
        }
        distance -= len;
    }
}

#[derive(Default, Clone)]
struct Link {
    to: Option<usize>,
    via: Vec<Point2>,
}

impl Link {
    fn free(&self) -> bool {
        self.to.is_none() && self.via.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pattern {
    /// Short links only, inside an already printed perimeter.
    First,
    /// Anchor open rows along unused parts of the outline.
    Sparse,
    /// Two perpendicular sets of lines with shared links.
    Crossed,
}

pub(super) struct Grid {
    pub origin: Coord,
    pub angle: f64,
    pub spacing: f64,
    pub bead: f64,
    pub pattern: Pattern,
}

struct Tip {
    other: Option<usize>,
    id: usize,
    long_gap: bool,
    path: Vec<Point2>,
}

// Follow an almost parallel contour before making a turn. Reserve that
// endpoint and let the adjacent row approach it with a trimmed return.
// The transverse and longitudinal limits follow FillBase.cpp.
fn extend_rows(arcs: &mut Vec<Arc>, hits: &[Hit], tips: &mut Vec<Tip>, grid: &Grid, axis: Point2) {
    let normal = [-axis[1], axis[0]];
    let mut preferred = vec![None; hits.len()];
    for arc in arcs.iter() {
        if arc.via.is_empty() || hits[arc.a].row == hits[arc.b].row {
            continue;
        }
        for id in [arc.a, arc.b] {
            let sign = if id.is_multiple_of(2) { 1. } else { -1. };
            let mut reach = 0.;
            for i in 0..arc.via.len() {
                let j = if id == arc.a {
                    i
                } else {
                    arc.via.len() - 1 - i
                };
                let delta = coverage::sub(arc.via[j], hits[id].point);
                if coverage::dot(delta, normal).abs() > 0.33 * grid.spacing {
                    break;
                }
                reach = sign * coverage::dot(delta, axis);
            }
            if reach > 0.5 * grid.spacing && preferred[id].is_none_or(|(d, _)| reach > d) {
                preferred[id] = Some((reach, arc.a));
            }
        }
    }
    // Each ring hit starts exactly one directed arc, so arc.a identifies it.
    arcs.retain(|arc| {
        for (id, other) in [(arc.a, arc.b), (arc.b, arc.a)] {
            if preferred[id].is_some_and(|(_, i)| i != arc.a) {
                if preferred[other].is_none() {
                    let path = arc.partial(hits, other, grid.bead * 0.5);
                    tips.push(Tip {
                        id: other,
                        other: None,
                        long_gap: false,
                        path,
                    });
                }
                return false;
            }
        }
        true
    });
}

// One disjoint-set node per raster span. A T may meet an interior
// point of a chain, so testing just the two free ends is insufficient.
fn root(parents: &mut [usize], hit: usize) -> usize {
    let mut i = hit / 2;
    while parents[i] != i {
        parents[i] = parents[parents[i]];
        i = parents[i];
    }
    i
}

// Consecutive hits along each closed ring bound the only wall
// intervals we can use without passing another extrusion endpoint.
fn ring_arcs<'a>(
    ring: &'a geo::LineString,
    hits: &'a [Hit],
    ids: &'a mut [usize],
) -> impl Iterator<Item = Arc> + 'a {
    ids.sort_by(|&a, &b| {
        hits[a]
            .edge
            .cmp(&hits[b].edge)
            .then_with(|| hits[a].fraction.total_cmp(&hits[b].fraction))
    });
    let n = ring.0.len() - 1;
    let ids = &*ids;
    ids.iter().enumerate().map(move |(i, &a)| {
        let b = ids[(i + 1) % ids.len()];
        let end = hits[b].edge + if i + 1 == ids.len() { n } else { 0 };
        let via: Vec<Point2> = (hits[a].edge + 1..=end)
            .map(|j| ring.0[j % n].into())
            .collect();
        Arc { a, b, via }
    })
}

impl Grid {
    fn scan(
        &self,
        poly: &geo::Polygon,
        axes: (f64, f64),
        hits: &mut Vec<Hit>,
        limit: usize,
    ) -> Result<(), String> {
        self.scan_range(poly, axes, hits, limit, i64::MIN..i64::MAX)
    }

    fn scan_range(
        &self,
        poly: &geo::Polygon,
        (sin, cos): (f64, f64),
        hits: &mut Vec<Hit>,
        limit: usize,
        rows: std::ops::Range<i64>,
    ) -> Result<(), String> {
        let Self {
            spacing,
            bead,
            origin,
            pattern,
            ..
        } = *self;
        let crossed = pattern == Pattern::Crossed;
        let across = |[x, y]: Point2| (y - origin.y) * cos - (x - origin.x) * sin;
        let first = hits.len();
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for (ring, contour) in std::iter::once(poly.exterior())
            .chain(poly.interiors())
            .enumerate()
        {
            for (edge, line) in contour.lines().enumerate() {
                let (p, q) = (line.start.into(), line.end.into());
                let (lo, hi) = (across(p), across(q));
                if crossed {
                    low = low.min(lo);
                    high = high.max(lo);
                }
                // Half-open intervals assign a shared vertex just once.
                let start = (lo.min(hi) / spacing).ceil() as i64;
                let end = (lo.max(hi) / spacing).ceil() as i64;
                for row in start.max(rows.start)..end.min(rows.end) {
                    if hits.len() >= limit {
                        return Err(LIMIT.into());
                    }
                    let fraction = ((row as f64 * spacing - lo) / (hi - lo)).clamp(0., 1.);
                    let point = mix(p, q, fraction);
                    hits.push(Hit {
                        row,
                        along: point[0] * cos + point[1] * sin,
                        point,
                        ring,
                        edge,
                        fraction,
                    });
                }
            }
        }
        // Orca scans vertical lines after rotating the region by
        // -(angle + 90°). Its increasing Y is our decreasing along.
        hits[first..].sort_by(|a, b| a.row.cmp(&b.row).then_with(|| b.along.total_cmp(&a.along)));
        // Consecutive pairs are material spans, even across a hole.
        if !hits.len().is_multiple_of(2)
            || hits[first..].chunks_exact(2).any(|p| p[0].row != p[1].row)
        {
            return Err(INVALID.into());
        }
        // Drop tangent hits in pairs. A crossed interface also leaves
        // half a pitch clear at both outside edges.
        let mut end = first;
        for i in (first..hits.len()).step_by(2) {
            let v = hits[i].row as f64 * spacing;
            if crossed && (v < low + 0.5 * bead || v > high - 0.5 * bead) {
                continue;
            }
            if length(hits[i].point, hits[i + 1].point) > 0.0001 {
                hits.swap(end, i);
                hits.swap(end + 1, i + 1);
                end += 2;
            }
        }
        hits.truncate(end);

        Ok(())
    }
}

impl Paths {
    pub(super) fn support_grid(
        &mut self,
        region: &Region,
        role: Role,
        grid: Grid,
    ) -> Result<(), String> {
        let Grid {
            angle,
            spacing,
            bead,
            origin,
            pattern,
        } = grid;
        let caps = pattern == Pattern::Sparse;
        let crossed = pattern == Pattern::Crossed;
        let (sin, cos) = angle.to_radians().sin_cos();
        let across = |[x, y]: Point2| (y - origin.y) * cos - (x - origin.x) * sin;
        for poly in region {
            let rings = std::iter::once(poly.exterior()).chain(poly.interiors());
            let mut hits = vec![];
            // Combine both directions before walking the rings. Two
            // independent passes would both claim the same boundary arcs.
            let limit = self.remaining.saturating_mul(2);
            grid.scan(poly, (sin, cos), &mut hits, limit)?;
            if crossed {
                grid.scan(poly, (cos, -sin), &mut hits, limit)?;
            }
            let mut by_ring = vec![vec![]; 1 + poly.interiors().len()];
            for (i, h) in hits.iter().enumerate() {
                by_ring[h.ring].push(i)
            }
            let mut arcs = vec![];
            let cores = OnceCell::new();
            let mut tips = vec![];
            for (ring, mut ids) in rings.zip(by_ring) {
                if ids.is_empty() {
                    if !caps {
                        continue;
                    }
                    let mut path: Vec<_> = ring.0.iter().copied().map(Into::into).collect();
                    trim(&mut path, bead * 0.15);
                    if path.windows(2).map(|p| length(p[0], p[1])).sum::<f64>() > spacing * 0.5 {
                        self.push(path[0], Role::Travel)?;
                        for &point in &path[1..] {
                            self.push(point, role)?
                        }
                    }
                    continue;
                }
                for arc in ring_arcs(ring, hits.as_slice(), &mut ids) {
                    let (a, b) = (arc.a, arc.b);
                    if crossed {
                        if a ^ 1 != b
                            && open_ends(
                                cores.get_or_init(|| row_cores(&hits, bead)),
                                hits[a].point,
                                &arc.via,
                                hits[b].point,
                                bead,
                            )
                            .is_none()
                        {
                            arcs.push(arc);
                        }
                        continue;
                    }
                    if !caps {
                        if hits[a].row != hits[b].row && arc.length(&hits) <= 2.5 * spacing {
                            arcs.push(arc);
                        }
                        continue;
                    }
                    let via = &arc.via;
                    // A shallow return across its own line would double-print it.
                    // On spans shorter than a bead only the rounded
                    // end overlaps the turn. Leave room for a short cap.
                    let clearance = if length(hits[a].point, hits[b].point) < bead {
                        0.5 * bead
                    } else {
                        0.75 * bead
                    };
                    if a ^ 1 == b
                        && via
                            .iter()
                            .all(|&p| (across(p) - across(hits[a].point)).abs() < clearance)
                    {
                        continue;
                    }
                    // A straight link between adjacent rows can only
                    // reach a trimmed core at a shallow angle (sin <=
                    // 0.8 / 1.7), so its length must exceed two spacings.
                    if (!via.is_empty() || length(hits[a].point, hits[b].point) > 2. * spacing)
                        && let Some((left, right, total)) = open_ends(
                            cores.get_or_init(|| row_cores(&hits, bead)),
                            hits[a].point,
                            via,
                            hits[b].point,
                            bead,
                        )
                    {
                        let cross_gap = hits[a].row == hits[b].row && a ^ 1 != b;
                        let min_turn = bead * 0.5;
                        for (id, len) in [(a, left), (b, right)] {
                            if len <= min_turn {
                                continue;
                            }
                            // At the start of a row follow the outgoing arc,
                            // at the end the incoming one. A hole can split a
                            // row into spans with two short returns per tip.
                            let forward = (id == a) == id.is_multiple_of(2);
                            let long_gap = cross_gap && len > 1.3 * spacing;
                            if cross_gap && !long_gap && !forward {
                                continue;
                            }
                            // Bound a straight, nearly parallel tail. A
                            // return around a corner needs its full outline.
                            let len = if via.is_empty() {
                                len.min(6. * bead)
                            } else {
                                len
                            };
                            let path = arc.partial(&hits, id, total - len);
                            let line = Line::new(hits[id].point, hits[id ^ 1].point);
                            if path
                                .iter()
                                .any(|&p| line.distance_2(&p.into()) > (bead * 0.5).powi(2))
                            {
                                // A return around a corner can reach the
                                // next row. Do not let it close its own chain.
                                let reserve_turn = a ^ 1 != b
                                    && !via.is_empty()
                                    && (forward
                                        || path.last().is_some_and(|&p| {
                                            (across(p) - across(hits[id].point)).abs()
                                                > 0.5 * spacing
                                        }));
                                tips.push(Tip {
                                    id,
                                    other: reserve_turn.then_some(if id == a { b } else { a }),
                                    long_gap,
                                    path,
                                });
                            }
                        }
                        continue;
                    }
                    arcs.push(arc);
                }
            }
            if caps {
                extend_rows(&mut arcs, &hits, &mut tips, &grid, [cos, sin]);
            }
            if crossed {
                arcs.sort_by_cached_key(|arc| (arc.length(&hits) * 1000.).round() as u64);
            } else {
                arcs.sort_by_cached_key(|arc| {
                    (
                        std::cmp::Reverse(arc.priority(&hits, &grid)),
                        arc.a.min(arc.b),
                    )
                });
            }
            self.anchor_chains(&hits, arcs, &grid, role, tips)?;
        }
        Ok(())
    }

    fn anchor_chains(
        &mut self,
        hits: &[Hit],
        arcs: Vec<Arc>,
        grid: &Grid,
        role: Role,
        mut tips: Vec<Tip>,
    ) -> Result<(), String> {
        let Grid {
            bead,
            spacing,
            pattern,
            ..
        } = *grid;
        let caps = pattern == Pattern::Sparse;
        let crossed = pattern == Pattern::Crossed;
        let mut unused = vec![];
        let mut parents: Vec<_> = (0..hits.len() / 2).collect();
        let mut links = vec![Link::default(); hits.len()];
        // Give long returns between disjoint spans on a row precedence
        // over shorter zigzags that would leave the gap unsupported.
        tips.retain_mut(|tip| {
            if tip.long_gap {
                links[tip.id].via = std::mem::take(&mut tip.path);
            }
            !tip.long_gap
        });
        // Give a forward T joint the same turn in scan order as a
        // full zigzag. Recheck reverse joints after joining the rows.
        tips.sort_by_key(|t| t.id);
        let mut next = 0;
        for arc in arcs {
            if next < tips.len() && arc.priority(hits, grid) == Priority::Zigzag {
                while let Some(tip) = tips.get_mut(next).filter(|t| t.id <= arc.a.min(arc.b)) {
                    next += 1;
                    if let Some(other) = tip.other
                        && tip.id < other
                        && links[tip.id].free()
                        && root(&mut parents, other) != root(&mut parents, tip.id)
                    {
                        links[tip.id].via = std::mem::take(&mut tip.path);
                    }
                }
            }
            let (a, b) = (arc.a, arc.b);
            let (first, second) = (links[a].free(), links[b].free());
            let (x, y) = (root(&mut parents, a), root(&mut parents, b));
            if first && second && x != y {
                parents[x] = y;
                links[b] = Link {
                    to: Some(a),
                    via: arc.via.iter().rev().copied().collect(),
                };
                links[a] = Link {
                    to: Some(b),
                    via: arc.via,
                };
            } else if crossed {
                if first || second {
                    unused.push(arc);
                }
            } else if hits[a].row == hits[b].row && (first || second) {
                let prefer_first = a ^ 1 != b
                    || hits[a].ring != hits[a ^ 1].ring
                    || arc.depth(hits) > 1.3 * spacing;
                arc.attach(hits, &mut links, bead, prefer_first);
            } else if caps && (first || second) {
                // Take forward T joints during the sweep. Only use
                // backwards returns if no later row claims that end.
                if x != y {
                    if links[a.min(b)].free() {
                        arc.attach(hits, &mut links, bead, true);
                    } else {
                        unused.push(arc);
                    }
                }
            } else if caps {
                // Both endpoints are occupied. Cover an outlying edge
                // separately with a half-bead clearance at each end.
                let min = if a ^ 1 == b {
                    0.5 * spacing
                } else {
                    3. * spacing
                };
                if arc.depth(hits) > min {
                    let mut via = arc.via;
                    via.insert(0, hits[a].point);
                    via.push(hits[b].point);
                    trim(&mut via, bead * 0.5);
                    via.reverse();
                    trim(&mut via, bead * 0.5);
                    if via.len() >= 2 {
                        self.push(via[0], Role::Travel)?;
                        for &point in &via[1..] {
                            self.push(point, role)?;
                        }
                    }
                }
            }
        }
        // Add short returns from an open end to a different chain. Stop
        // half a pitch before its line to keep the T joint from bulging.
        for arc in unused {
            if crossed || root(&mut parents, arc.a) != root(&mut parents, arc.b) {
                arc.attach(hits, &mut links, bead, false);
            }
        }
        for tip in tips {
            if links[tip.id].free()
                && tip
                    .other
                    .is_none_or(|other| root(&mut parents, other) != root(&mut parents, tip.id))
            {
                links[tip.id].via = tip.path;
            }
        }
        self.emit_chains(hits, &links, role)
    }

    fn emit_chains(&mut self, hits: &[Hit], links: &[Link], role: Role) -> Result<(), String> {
        self.emit_rows(hits, links, role, &[])
    }

    fn emit_rows(
        &mut self,
        hits: &[Hit],
        links: &[Link],
        role: Role,
        paths: &[geo::LineString],
    ) -> Result<(), String> {
        if role == Role::Sparse {
            for start in self.routes.starts(self.last, hits, links) {
                self.emit_chain(hits, links, role, start, paths)?;
            }
        } else {
            // Support contacts and solid rows retain their scan order.
            let starts = (0..hits.len()).filter(|&i| links[i].to.is_none());
            let mut emitted = vec![false; hits.len()];
            for start in starts {
                if !emitted[start] {
                    let end = self.emit_chain(hits, links, role, start, paths)?;
                    emitted[end] = true;
                }
            }
        }
        Ok(())
    }

    fn emit_chain(
        &mut self,
        hits: &[Hit],
        links: &[Link],
        role: Role,
        start: usize,
        paths: &[geo::LineString],
    ) -> Result<usize, String> {
        let mut next = Role::Travel;
        for &p in links[start].via.iter().rev() {
            self.push(p, next)?;
            next = role;
        }
        let mut id = start;
        loop {
            self.push(hits[id].point, next)?;
            next = role;
            if let Some(path) = paths.get(id / 2) {
                let n = path.0.len() - 1;
                for i in 1..n {
                    let k = if id.is_multiple_of(2) { i } else { n - i };
                    self.push(path.0[k].into(), role)?;
                }
            }
            id ^= 1;
            self.push(hits[id].point, role)?;
            for &p in &links[id].via {
                self.push(p, role)?
            }
            let Some(other) = links[id].to else { break };
            id = other;
        }
        Ok(id)
    }
}
