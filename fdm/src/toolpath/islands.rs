//! Order connected components of a single STL. Plan the tour on exterior
//! centroids, then interleave wall and fill passes without splitting beads.
use super::{Paths, Region, Role, length, mix};
use crate::{slice::Point2, travel::PrintOrder};
use geo::{BoundingRect, Centroid, Intersects, Point, Polygon};
use rstar::{
    RTree,
    primitives::{GeomWithData, Rectangle},
};

pub(super) struct Layout {
    bounds: RTree<GeomWithData<Rectangle<Point2>, usize>>,
    centers: Vec<Point2>,
    pub seam_target: Option<Point2>,
    concentric: Vec<usize>,
}

impl Layout {
    pub fn new(region: &Region) -> Option<Self> {
        if region.0.len() < 2 {
            return None;
        }
        let mut centers = Vec::with_capacity(region.0.len());
        let bounds = region
            .iter()
            .enumerate()
            .map(|(i, polygon)| {
                let rect = polygon.bounding_rect().unwrap();
                let exterior = Polygon::new(polygon.exterior().clone(), vec![]);
                centers.push(exterior.centroid().map_or(rect.center(), |p| p.0).into());
                GeomWithData::new(
                    Rectangle::from_corners(rect.min().into(), rect.max().into()),
                    i,
                )
            })
            .collect();
        // Concentric islands have no distinct inward-facing side. Keep
        // the normal aligned-seam preference on the whole stack of rings.
        let seam_target = centers
            .iter()
            .any(|&p| length(p, centers[0]) > super::EPS)
            .then(|| region.bounding_rect().unwrap().center().into());
        // Identical centers leave every tour at zero cost. Visit
        // enclosing frames first, independent of polygon storage order.
        let mut concentric = Vec::new();
        if seam_target.is_none() {
            concentric.extend(0..region.0.len());
            concentric.sort_by_cached_key(|&i| {
                let b = region.0[i].bounding_rect().unwrap();
                std::cmp::Reverse((b.width() * b.height()).to_bits())
            });
        }
        Some(Self {
            concentric,
            bounds: RTree::bulk_load(bounds),
            centers,
            seam_target,
        })
    }

    pub(super) fn candidates(&self, bounds: geo::Rect) -> impl Iterator<Item = usize> + '_ {
        let envelope = rstar::AABB::from_corners(bounds.min().into(), bounds.max().into());
        self.bounds
            .locate_in_envelope_intersecting(&envelope)
            .map(|item| item.data)
    }

    pub fn island(&self, region: &Region, p: Point2) -> usize {
        let mut candidates = self.bounds.locate_all_at_point(&p).map(|item| item.data);
        let Some(first) = candidates.next() else {
            // Rounded offset vertices can lie a few grid units past the box.
            return self.bounds.nearest_neighbor(&p).unwrap().data;
        };
        let Some(second) = candidates.next() else {
            return first;
        };
        [first, second]
            .into_iter()
            .chain(candidates)
            .find(|&i| region.0[i].intersects(&Point::from(p)))
            .unwrap_or(first)
    }
}

#[derive(Default)]
pub(crate) struct Tour {
    layout: Vec<Point2>,
    rank: Vec<usize>,
}

// Held-Karp with island zero fixed. Only called for at most ten islands.
fn exact(n: usize, distance: impl Fn(usize, usize) -> f64) -> Vec<usize> {
    let mut path: Vec<_> = (0..n).collect();
    if n <= 2 {
        return path;
    }
    let mut dp = vec![(f64::INFINITY, 0); n * (1 << (n - 1))];
    for mask in 1usize..(1 << (n - 1)) {
        for j in 1..n {
            let bit = 1 << (j - 1);
            if mask & bit == 0 {
                continue;
            }
            let rest = mask ^ bit;
            dp[mask * n + j] = if rest == 0 {
                (distance(0, j), 0)
            } else {
                (1..n)
                    .filter(|k| rest & (1 << (k - 1)) != 0)
                    .map(|k| (dp[rest * n + k].0 + distance(k, j), k))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .unwrap()
            };
        }
    }
    let mut mask = (1 << (n - 1)) - 1;
    let cost = |j: usize| dp[mask * n + j].0 + distance(j, 0);
    let mut last = (1..n).min_by(|&a, &b| cost(a).total_cmp(&cost(b))).unwrap();
    for i in (1..n).rev() {
        path[i] = last;
        last = dp[mask * n + last].1;
        mask ^= 1 << (path[i] - 1);
    }
    path
}

fn greedy(points: &[Point2], mut from: Point2) -> Vec<usize> {
    let mut tree = RTree::bulk_load(
        points
            .iter()
            .enumerate()
            .map(|(i, &p)| GeomWithData::new(p, i))
            .collect(),
    );
    let mut path = Vec::with_capacity(points.len());
    while let Some(next) = tree.pop_nearest_neighbor(&from) {
        path.push(next.data);
        from = points[next.data];
    }
    path
}

// Build an open chain from short links anywhere on the layer. The
// previous nozzle position reserves one free end on the nearest island.
// Each active vertex needs only its nearest valid edge. Candidates can
// become stale as chains grow, but their cost can only increase.
fn chain(points: &[Point2], entry: Option<Point2>) -> Vec<usize> {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let n = points.len();
    let node = |i| GeomWithData::new(points[i], i);
    let mut tree = RTree::bulk_load((0..n).map(node).collect());
    let first = entry.map(|p| tree.nearest_neighbor(&p).unwrap().data);
    // For a chain end, partner identifies the other free end. Never
    // connect these to one another, even for coincident centers.
    let mut partner: Vec<_> = (0..n).collect();
    let mut links = vec![[None; 2]; n];
    let mut queue = BinaryHeap::new();
    let candidate = |i: usize, tree: &RTree<GeomWithData<Point2, usize>>, other: usize| {
        let p = points[i];
        let j = tree
            .nearest_neighbor_iter(&p)
            .find(|v| v.data != i && v.data != other)?
            .data;
        // A regular grid has many equal links. Break ties in descending
        // scan order rather than relying on the STL triangle order.
        let key = (length(p, points[j]) * 1e6).round() as u64;
        Some((
            Reverse(key),
            (p[1] * 1e6).round() as i64,
            (p[0] * 1e6).round() as i64,
            i,
            j,
        ))
    };
    for i in 0..n {
        queue.extend(candidate(i, &tree, i));
    }
    let mut joined = 0;
    while let Some((_, _, _, a, b)) = queue.pop() {
        let closed =
            |i: usize| links[i][1].is_some() || (Some(i) == first && links[i][0].is_some());
        if closed(a) {
            continue;
        }
        if closed(b) || partner[a] == b {
            queue.extend(candidate(a, &tree, partner[a]));
            continue;
        }
        let (x, y) = (partner[a], partner[b]);
        partner[x] = y;
        partner[y] = x;
        for (i, j) in [(a, b), (b, a)] {
            let slot = usize::from(links[i][0].is_some());
            links[i][slot] = Some(j);
            if slot == 1 || Some(i) == first {
                tree.remove(&node(i));
            }
        }
        joined += 1;
        if joined == n - 1 {
            break;
        }
        if links[a][1].is_none() && Some(a) != first {
            queue.extend(candidate(a, &tree, partner[a]));
        }
    }
    let mut path = Vec::with_capacity(n);
    let mut at = first.or_else(|| links.iter().position(|ends| ends[1].is_none()));
    while let Some(i) = at {
        at = links[i]
            .into_iter()
            .flatten()
            .find(|j| Some(j) != path.last());
        path.push(i);
    }
    debug_assert_eq!(path.len(), n);
    path
}

// Single-object list mode has no closing leg. A virtual start vertex
// makes the same solver usable with an optional approach and a free end.
fn open_order(p: &[Point2], entry: Option<Point2>) -> Vec<usize> {
    let mut path = if p.len() <= 4 {
        exact(p.len() + 1, |a, b| {
            if b == 0 {
                0.
            } else if a == 0 {
                entry.map_or(0., |start| length(start, p[b - 1]))
            } else {
                length(p[a - 1], p[b - 1])
            }
        })
        .into_iter()
        .skip(1)
        .map(|i| i - 1)
        .collect()
    } else {
        chain(p, entry)
    };
    // With no previous position the two directions have equal cost.
    // Start the chain at the end with the longer approach to its
    // neighbor. Break ties by finishing closer to the plate origin.
    if entry.is_none() {
        let n = path.len();
        let key = |i: usize, j: usize| {
            let outer = p[path[i]];
            let leg = if n > 4 { length(outer, p[path[j]]) } else { 0. };
            ((leg * 1e6).round() as u64, length(outer, [0.; 2]))
        };
        if key(0, 1) < key(n - 1, n - 2) {
            path.reverse();
        }
    }
    path
}

fn snake(p: &[Point2]) -> Vec<usize> {
    let mut ys: Vec<_> = p.iter().map(|v| v[1]).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup();
    let mut gaps: Vec<_> = ys.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort_by(f64::total_cmp);
    let step =
        if !gaps.is_empty() && (ys.len() * 2 <= p.len() || gaps[gaps.len() - 1] < 2. * gaps[0]) {
            let median = gaps[gaps.len() / 2];
            0.5 * if median < 1.5 * gaps[0] {
                gaps[0]
            } else {
                median
            }
        } else {
            ((ys[ys.len() - 1] - ys[0]) * 0.02).max(0.01)
        };
    let row = |i: usize| (p[i][1] / step).floor() as i64;
    let mut path: Vec<_> = (0..p.len()).collect();
    path.sort_by_key(|&i| (row(i), p[i][0] as i64));
    let mut prev = None;
    for chunk in path.chunk_by_mut(|&i, &j| row(i) == row(j)) {
        if let Some(last) = prev
            && length(last, p[chunk[0]]) > length(last, p[chunk[chunk.len() - 1]])
        {
            chunk.reverse();
        }
        prev = Some(p[chunk[chunk.len() - 1]]);
    }
    path
}

// Uncross the cycle with bounded 2-opt passes. Limit work for large arrays.
fn improve(path: &mut [usize], points: &[Point2]) {
    let n = path.len();
    if n < 4 {
        return;
    }
    let span = n.min(512);
    // Take the largest improvement first. Cap pair comparisons on unusually
    // large layers and cache the result for identical layouts.
    let passes = (2_000_000 / (n * span)).clamp(1, 32);
    for _ in 0..passes {
        let mut gain = 1e-8;
        let mut best = None;
        for i in 0..n - 2 {
            let a = points[path[i]];
            let b = points[path[i + 1]];
            let ab = length(a, b);
            for j in i + 2..n.min(i + span) {
                if i == 0 && j == n - 1 {
                    continue;
                }
                let c = points[path[j]];
                let d = points[path[(j + 1) % n]];
                let saved = ab + length(c, d) - length(a, c) - length(b, d);
                if saved > gain {
                    best = Some(i + 1..=j);
                    gain = saved;
                }
            }
        }
        let Some(range) = best else { break };
        path[range].reverse();
    }
}

fn score(path: &[usize], points: &[Point2]) -> (f64, f64) {
    path.iter()
        .zip(path.iter().cycle().skip(1))
        .fold((0., 0.), |(sum, max), (&a, &b)| {
            let d = length(points[a], points[b]);
            (sum + d, max.max(d))
        })
}

fn order(points: &[Point2], strategy: PrintOrder) -> Vec<usize> {
    // Orca rotates the exact cycle towards the origin only when
    // there are more than two nodes. For a pair, recover the reversed
    // scanline order independently of polygon storage order.
    if let [a, b] = points
        && strategy != PrintOrder::Snake
    {
        return if a[1] > b[1] || (a[1] == b[1] && a[0] <= b[0]) {
            vec![0, 1]
        } else {
            vec![1, 0]
        };
    }
    let origin = [0.; 2];
    let start = (0..points.len())
        .min_by(|&a, &b| length(origin, points[a]).total_cmp(&length(origin, points[b])))
        .unwrap();
    let rotate = |path: &mut [usize]| {
        let pos = path.iter().position(|&i| i == start).unwrap();
        path.rotate_left(pos);
    };
    let default = || {
        if points.len() <= 10 {
            let mut path = exact(points.len(), |i, j| length(points[i], points[j]));
            rotate(&mut path);
            if length(points[start], points[path[1]])
                > length(points[start], points[*path.last().unwrap()])
            {
                path[1..].reverse();
            }
            path
        } else {
            let mut path = greedy(points, origin);
            improve(&mut path, points);
            path
        }
    };
    let rows = || {
        let mut path = snake(points);
        improve(&mut path, points);
        rotate(&mut path);
        path
    };
    let mut path = match strategy {
        PrintOrder::Default => default(),
        PrintOrder::Snake => rows(),
        PrintOrder::BestOf => {
            let a = default();
            let b = rows();
            if score(&b, points) < score(&a, points) {
                b
            } else {
                a
            }
        }
        PrintOrder::ObjectList => unreachable!(),
    };
    path.reverse();
    path
}

impl Tour {
    pub(super) fn plan(&mut self, layout: &Layout, strategy: PrintOrder, entry: Option<Point2>) {
        let path = if strategy == PrintOrder::ObjectList {
            open_order(&layout.centers, entry)
        } else if !layout.concentric.is_empty() && strategy != PrintOrder::Snake {
            self.layout.clear();
            layout.concentric.clone()
        } else {
            let grid = layout.centers.iter().map(|p| p.map(f64::round));
            if grid.clone().eq(self.layout.iter().copied()) {
                return;
            }
            self.layout = grid.collect();
            order(&self.layout, strategy)
        };
        self.rank.resize(path.len(), 0);
        for (rank, i) in path.into_iter().enumerate() {
            self.rank[i] = rank;
        }
    }

    pub(super) fn rank(&self, layout: &Layout, region: &Region, p: Point2) -> usize {
        self.rank[layout.island(region, p)]
    }
}

impl Paths {
    pub(super) fn regroup(
        &mut self,
        layout: &Layout,
        region: &Region,
        start: usize,
        entry: Point2,
    ) -> Result<(), String> {
        let model = &self.moves[start..];
        let mut travels = 0;
        let mut blocks = Vec::new();
        let mut i = 0;
        while i < model.len() {
            if !model[i].extrude {
                travels += 1;
                i += 1;
                continue;
            }
            let j = i;
            while i < model.len() && model[i].extrude {
                i += 1
            }
            let rank = self
                .tour
                .rank(layout, region, mix(model[j].from, model[j].to, 0.5));
            blocks.push((rank, j..i));
        }
        // A wall-only layer is usually in tour order already.
        if blocks.is_sorted_by_key(|(rank, _)| *rank) {
            return Ok(());
        }
        let model = self.moves.split_off(start);
        self.remaining += travels;
        // Keep the original pass order, including bridge anchors, scarf
        // ramps and ironing. Only the connecting travels are regenerated.
        blocks.sort_by_key(|(rank, _)| *rank);
        self.last = entry;
        for (_, range) in blocks {
            self.push(model[range.start].from, Role::Travel)?;
            self.last = model[range.end - 1].to;
            self.moves.extend_from_slice(&model[range]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::polygon;

    #[test]
    fn same_center_does_not_merge_nested_islands() {
        let frame = polygon!(
            exterior: [(x:0.,y:0.),(x:20.,y:0.),(x:20.,y:20.),(x:0.,y:20.)],
            interiors: [[(x:3.,y:3.),(x:3.,y:17.),(x:17.,y:17.),(x:17.,y:3.)]]
        );
        let core = polygon![(x:7.,y:7.),(x:13.,y:7.),(x:13.,y:13.),(x:7.,y:13.)];
        let region = Region::new(vec![frame, core]);
        let layout = Layout::new(&region).unwrap();
        assert_eq!(layout.seam_target, None);
        assert_eq!(layout.island(&region, [8., 9.]), 1);
        assert_eq!(layout.island(&region, [8., 2.]), 0);
        for mode in [
            PrintOrder::Default,
            PrintOrder::Snake,
            PrintOrder::BestOf,
            PrintOrder::ObjectList,
        ] {
            let mut tour = Tour::default();
            tour.plan(&layout, mode, None);
            assert_ne!(tour.rank[0], tour.rank[1]);
            if matches!(mode, PrintOrder::Default | PrintOrder::BestOf) {
                assert_eq!(tour.rank, [0, 1]);
            }
        }
    }

    #[test]
    fn open_tour_joins_rows_from_both_ends_and_resumes_at_the_last_island() {
        let centers: Vec<_> = (0..12)
            .map(|i| [12. * (i / 3) as f64, 16. * (i % 3) as f64])
            .collect();
        let mut order = open_order(&centers, None);
        assert_eq!(order, [9, 6, 3, 0, 1, 4, 7, 10, 11, 8, 5, 2]);
        order.reverse();
        assert_eq!(open_order(&centers, Some([1., 31.])), order);
    }

    #[test]
    fn open_chains_keep_coincident_centers_and_never_close_early() {
        for n in [5, 7, 23, 243] {
            let points: Vec<_> = (0..n).map(|i| [(i % 5) as f64, (i % 7) as f64]).collect();
            for entry in [None, Some([0., 0.]), Some([5., 5.])] {
                let mut path = open_order(&points, entry);
                assert_eq!(path, open_order(&points, entry));
                path.sort_unstable();
                assert!(path.into_iter().eq(0..n));
            }
        }
    }

    #[test]
    fn pair_follows_vertical_sweep_independent_of_storage_and_origin() {
        for strategy in [PrintOrder::Default, PrintOrder::BestOf] {
            for pair in [
                [[92., 100.], [108., 100.]],
                [[80., 103.], [120., 97.]],
                [[-20., -10.], [-80., -30.]],
            ] {
                assert_eq!(order(&pair, strategy), [0, 1]);
                assert_eq!(order(&[pair[1], pair[0]], strategy), [1, 0]);
            }
        }
        // Snake explicitly rotates the pair towards the origin.
        assert_eq!(
            order(&[[92., 100.], [108., 100.]], PrintOrder::Snake),
            [1, 0]
        );
    }

    #[test]
    fn exact_cycle_visits_every_grid_point_once_and_ends_near_origin() {
        let points: Vec<_> = (0..10)
            .map(|i| [10. + (i % 5) as f64 * 12., 10. + (i / 5) as f64 * 16.])
            .collect();
        let mut path = order(&points, PrintOrder::Default);
        assert_eq!(path.last(), Some(&0));
        assert_eq!(score(&path, &points), (128., 16.));
        path.sort_unstable();
        assert_eq!(path, (0..10).collect::<Vec<_>>());
    }

    #[test]
    fn choose_the_shorter_cycle_and_recompute_changed_layouts() {
        let mut tour = Tour::default();
        for n in [15, 11, 6, 12] {
            let p: Vec<_> = (0..n)
                .map(|i| [(i * 37 % 47) as f64, (i * i * 31 % 53) as f64])
                .collect();
            let best = order(&p, PrintOrder::BestOf);
            for strategy in [PrintOrder::Default, PrintOrder::Snake] {
                assert!(score(&best, &p).0 <= score(&order(&p, strategy), &p).0 + 1e-8);
            }
            let layout = Layout {
                centers: p,
                concentric: Vec::new(),
                seam_target: None,
                bounds: RTree::new(),
            };
            tour.plan(&layout, PrintOrder::BestOf, None);
            tour.plan(&layout, PrintOrder::BestOf, Some([100.; 2]));
            for (rank, i) in best.into_iter().enumerate() {
                assert_eq!(tour.rank[i], rank)
            }
        }
    }
}
