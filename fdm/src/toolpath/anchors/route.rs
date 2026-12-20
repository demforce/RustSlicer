//! Order reversible sparse paths after the wall hooks and short stitches
//! are known. A path is indivisible. Its length is independent of direction,
//! so the cost includes only travel from the nozzle and between paths.
use super::{Hit, Link, Point2};
use rstar::{RTree, primitives::GeomWithData};

const EXACT: usize = 8;

// A prism often repeats the same tips every one, two or three layers.
// Only the permutation depends on the tips. Rebuild the live geometry,
// including interior vertices and any varying bead widths, on each layer.
#[derive(Default)]
pub(crate) struct Cache(std::collections::VecDeque<Visit>);

struct Visit {
    nozzle: Point2,
    tips: Vec<Point2>,
    sweep: bool,
    order: Vec<usize>,
}

impl Cache {
    fn order(&mut self, nozzle: Point2, tips: &[Point2], rows: bool) -> Vec<usize> {
        let retain = (8..=1024).contains(&tips.len());
        if retain
            && let Some(v) = self
                .0
                .iter()
                .find(|v| v.sweep == rows && v.nozzle == nozzle && v.tips == tips)
        {
            return v.order.clone();
        }
        let order = if rows {
            sweep(nozzle, tips)
        } else {
            plan(nozzle, tips)
        };
        if retain {
            if self.0.len() == 4 {
                self.0.pop_front();
            }
            self.0.push_back(Visit {
                nozzle,
                tips: tips.to_vec(),
                sweep: rows,
                order: order.clone(),
            });
        }
        order
    }

    pub(in crate::toolpath) fn rows(&mut self, nozzle: Point2, tips: &[Point2]) -> Vec<usize> {
        self.order(nozzle, tips, true)
    }

    pub(super) fn starts(&mut self, nozzle: Point2, hits: &[Hit], links: &[Link]) -> Vec<usize> {
        let mut ids = Vec::new();
        let mut seen = vec![false; hits.len()];
        for (entry, link) in links.iter().enumerate() {
            if link.to.is_some() || seen[entry] {
                continue;
            }
            let mut end = entry ^ 1;
            while let Some(next) = links[end].to {
                end = next ^ 1;
            }
            seen[end] = true;
            ids.extend([entry, end]);
        }
        let tips: Vec<_> = ids
            .iter()
            .map(|&i| links[i].via.last().copied().unwrap_or(hits[i].point))
            .collect();
        let mut route = self.order(nozzle, &tips, false);
        for entry in &mut route {
            *entry = ids[*entry];
        }
        route
    }
}

const GAIN: f64 = 0.0001;

// Coordinates have already been checked against the build volume.
fn length(a: Point2, b: Point2) -> f64 {
    let (x, y) = (a[0] - b[0], a[1] - b[1]);
    (x * x + y * y).sqrt()
}

fn cost(mut from: Point2, tips: &[Point2], order: &[usize]) -> f64 {
    order
        .iter()
        .map(|&entry| {
            let d = length(from, tips[entry]);
            from = tips[entry ^ 1];
            d
        })
        .sum()
}

fn plan(nozzle: Point2, tips: &[Point2]) -> Vec<usize> {
    if tips.len() <= 2 * EXACT {
        return exact(nozzle, tips);
    }
    let mut order = greedy(nozzle, tips);
    improve(nozzle, tips, &mut order);
    // A nearest-first sweep can leave two distant groups to connect at
    // the end. On medium-sized fills, try building from both ends too.
    if tips.len() <= 128 {
        let mut other = fragments(nozzle, tips);
        improve(nozzle, tips, &mut other);
        if cost(nozzle, tips, &other) + GAIN < cost(nozzle, tips, &order) {
            return other;
        }
    }
    order
}

// A rectangular raster already alternates direction. There are four
// natural sweeps, starting from either end of the first or last row.
// For long sweeps preserve locality while choosing the cheapest entry.
fn sweep(nozzle: Point2, tips: &[Point2]) -> Vec<usize> {
    if tips.len() <= 2 * EXACT {
        return exact(nozzle, tips);
    }
    let mut order: Vec<_> = (0..tips.len()).step_by(2).collect();
    let mut best = order.clone();
    let mut distance = cost(nozzle, tips, &order);
    for pass in 0..3 {
        if pass == 1 {
            order.reverse();
        } else {
            for entry in &mut order {
                *entry ^= 1;
            }
        }
        let candidate = cost(nozzle, tips, &order);
        if candidate + GAIN < distance {
            best.copy_from_slice(&order);
            distance = candidate;
        }
    }
    improve(nozzle, tips, &mut best);
    best
}

// Subset DP for an open tour. Each pair of consecutive tips represents
// one path. Entering at tip i means the nozzle next leaves from i ^ 1.
fn exact(nozzle: Point2, tips: &[Point2]) -> Vec<usize> {
    let m = tips.len();
    if m == 0 {
        return vec![];
    }
    if m == 2 {
        return vec![usize::from(
            length(nozzle, tips[1]) < length(nozzle, tips[0]),
        )];
    }
    let full = (1 << (m / 2)) - 1;
    let bit = |i: usize| 1usize << (i / 2);
    let mut costs = vec![f64::INFINITY; (full + 1) * m];
    let mut prev = vec![0u8; costs.len()];
    let mut gaps = [[0.; 2 * EXACT]; 2 * EXACT];
    for (i, &p) in tips.iter().enumerate() {
        costs[bit(i) * m + i] = length(nozzle, p);
        for (j, &q) in tips[..i].iter().enumerate() {
            gaps[i][j] = length(p, q);
            gaps[j][i] = gaps[i][j];
        }
    }
    for mask in 1..full {
        for i in 0..m {
            let cost = costs[mask * m + i];
            if !cost.is_finite() {
                continue;
            }
            let mut remaining = full ^ mask;
            while remaining != 0 {
                let j = 2 * remaining.trailing_zeros() as usize;
                remaining &= remaining - 1;
                for to in [j, j + 1] {
                    let k = (mask | bit(to)) * m + to;
                    let candidate = cost + gaps[i ^ 1][to];
                    if candidate < costs[k] {
                        costs[k] = candidate;
                        prev[k] = i as u8;
                    }
                }
            }
        }
    }
    let mut mask = full;
    let mut at = (0..m)
        .min_by(|&a, &b| costs[full * m + a].total_cmp(&costs[full * m + b]))
        .unwrap();
    let mut order = Vec::with_capacity(m / 2);
    while mask != 0 {
        order.push(at);
        let last = at;
        at = prev[mask * m + at] as usize;
        mask ^= bit(last);
    }
    order.reverse();
    order
}

fn greedy(mut nozzle: Point2, tips: &[Point2]) -> Vec<usize> {
    let tip = |i: usize| GeomWithData::new(tips[i], i);
    let mut tree = RTree::bulk_load((0..tips.len()).map(tip).collect());
    let mut order = Vec::with_capacity(tips.len() / 2);
    while let Some(entry) = tree.pop_nearest_neighbor(&nozzle) {
        let end = entry.data ^ 1;
        order.push(entry.data);
        tree.remove(&tip(end));
        nozzle = tips[end];
    }
    order
}

// Reserve the endpoint nearest the nozzle. Join the shortest free
// pair anywhere in the group, unless it would close a cycle. The table
// is bounded at 8,064 pairs and discarded before local improvement.
fn fragments(nozzle: Point2, tips: &[Point2]) -> Vec<usize> {
    let m = tips.len();
    let first = (0..m)
        .min_by_key(|&i| length(nozzle, tips[i]).to_bits())
        .unwrap();
    let mut edges = Vec::with_capacity(m * (m - 2) / 2);
    for a in 2..m {
        for b in 0..(a & !1) {
            edges.push((length(tips[a], tips[b]).to_bits(), a as u8, b as u8));
        }
    }
    edges.sort_unstable();
    let mut mate: Vec<_> = (0..m).map(|i| i ^ 1).collect();
    let mut links = vec![None; m];
    let mut remaining = m / 2 - 1;
    for (_, a, b) in edges {
        let (a, b) = (a as usize, b as usize);
        if a == first || b == first || links[a].is_some() || links[b].is_some() || mate[a] == b {
            continue;
        }
        let (x, y) = (mate[a], mate[b]);
        mate[x] = y;
        mate[y] = x;
        links[a] = Some(b);
        links[b] = Some(a);
        remaining -= 1;
        if remaining == 0 {
            break;
        }
    }
    let order: Vec<_> = std::iter::successors(Some(first), |&i| links[i ^ 1]).collect();
    debug_assert_eq!(order.len(), m / 2);
    order
}

fn flip(run: &mut [usize]) {
    run.reverse();
    for entry in run {
        *entry ^= 1;
    }
}

// Or-opt. Move up to three consecutive paths into a different gap,
// keeping or reversing the run. Only three travel distances change.
fn relocate(nozzle: Point2, tips: &[Point2], order: &mut [usize], i: usize, window: usize) -> bool {
    let n = order.len();
    let entry = |k: usize| tips[order[k]];
    let before = |k: usize| {
        if k == 0 {
            nozzle
        } else {
            tips[order[k - 1] ^ 1]
        }
    };
    let to_next = |p, k| if k == n { 0. } else { length(p, entry(k)) };
    let mut best = GAIN;
    let mut choice = None;
    let first = entry(i);
    let from = before(i);
    for end in i + 1..=n.min(i + 3) {
        let last = before(end);
        let saved = length(from, first) + to_next(last, end) - to_next(from, end);
        for gap in i.saturating_sub(window)..=n.min(end + window) {
            if (i..=end).contains(&gap) {
                continue;
            }
            let p = before(gap);
            let budget = saved + to_next(p, gap);
            let keep = length(p, first) + to_next(last, gap);
            let reverse = length(p, last) + to_next(first, gap);
            let gain = budget - keep.min(reverse);
            if gain > best {
                best = gain;
                choice = Some((end, gap, reverse < keep));
            }
        }
    }
    let Some((end, gap, reverse)) = choice else {
        return false;
    };
    if reverse {
        flip(&mut order[i..end]);
    }
    if gap < i {
        order[gap..end].rotate_right(end - i);
    } else {
        order[i..gap].rotate_left(end - i);
    }
    true
}

// 2-opt on an open chain. Reversing a run and flipping each extrusion
// preserves every internal gap. Only its two boundary gaps can change.
// Limit work per path even on layers with thousands of disconnected lines.
fn improve(nozzle: Point2, tips: &[Point2], order: &mut [usize]) {
    let n = order.len();
    let window = (4096 / n).clamp(4, 32);
    for _ in 0..4 {
        let mut changed = false;
        let mut from = nozzle;
        for i in 0..n {
            let first = tips[order[i]];
            let before = length(from, first);
            let mut best = GAIN;
            let mut end = i;
            for j in i..n.min(i + window) {
                let last = tips[order[j] ^ 1];
                let mut gain = before - length(from, last);
                if j + 1 < n {
                    let next = tips[order[j + 1]];
                    gain += length(last, next) - length(first, next);
                }
                if gain > best {
                    best = gain;
                    end = j;
                }
            }
            if best > GAIN {
                flip(&mut order[i..=end]);
                changed = true;
            }
            from = tips[order[i] ^ 1];
        }
        for i in 0..n {
            changed |= relocate(nozzle, tips, order, i, window);
        }
        if !changed {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(n: usize) -> Vec<Point2> {
        (0..2 * n)
            .map(|i| {
                [
                    ((i * i + 17 * i) % 43) as f64,
                    ((31 * i + i / 3) % 37) as f64,
                ]
            })
            .collect()
    }

    fn complete(order: &[usize], n: usize) {
        let mut ids: Vec<_> = order.iter().map(|&entry| entry / 2).collect();
        ids.sort_unstable();
        assert!(ids.into_iter().eq(0..n));
    }

    #[test]
    fn exact_order_minimizes_every_orientation_and_permutation() {
        fn brute(from: Point2, tips: &[Point2], left: usize) -> f64 {
            if left == 0 {
                return 0.;
            }
            let mut min = f64::INFINITY;
            for (i, &p) in tips.iter().enumerate() {
                let bit = 1 << (i / 2);
                if bit & left != 0 {
                    min = min.min(length(from, p) + brute(tips[i ^ 1], tips, left ^ bit));
                }
            }
            min
        }
        let start = [4., 11.];
        for n in 0..=6 {
            let tips = points(n);
            let order = plan(start, &tips);
            complete(&order, n);
            let expected = brute(start, &tips, (1 << n) - 1);
            assert!((cost(start, &tips, &order) - expected).abs() < 1e-8);
        }
    }

    #[test]
    fn a_hook_can_move_the_cheapest_entry_to_the_other_stroke() {
        let hits = [[1., 0.], [8., 0.], [8., 1.], [2., 1.], [2., 2.], [3., 2.]].map(|point| Hit {
            point,
            ring: 0,
            edge: 0,
            row: 0,
            along: 0.,
            fraction: 0.,
        });
        let mut links = vec![Link::default(); 6];
        let mut cache = Cache::default();
        links[1].to = Some(2);
        links[2].to = Some(1);
        assert_eq!(cache.starts([0., 0.], &hits, &links), [0, 4]);
        links[0].via.push([1., 10.]);
        assert_eq!(cache.starts([0., 0.], &hits, &links), [4, 3]);
    }

    #[test]
    fn cached_permutations_require_the_same_tips_nozzle_and_raster() {
        let mut cache = Cache::default();
        let mut tips = points(12);
        let nozzle = [5., 7.];
        assert_eq!(cache.order(nozzle, &tips, false), plan(nozzle, &tips));
        assert_eq!(cache.order(nozzle, &tips, false), plan(nozzle, &tips));
        assert_eq!(cache.0.len(), 1);
        assert_eq!(cache.rows(nozzle, &tips), sweep(nozzle, &tips));
        assert_eq!(cache.order(tips[0], &tips, false), plan(tips[0], &tips));
        tips.swap(0, 1);
        assert_eq!(cache.order(nozzle, &tips, false), plan(nozzle, &tips));
        assert_eq!(cache.0.len(), 4);
        tips.swap(1, 2);
        assert_eq!(cache.order(nozzle, &tips, false), plan(nozzle, &tips));
        assert_eq!(cache.0.len(), 4);
        assert!(cache.0.iter().all(|v| v.tips.len() == 24));
    }

    #[test]
    fn long_routes_preserve_every_path_and_never_raise_the_greedy_cost() {
        for n in [8, 9, 16, 64, 65, 257] {
            let tips = points(n);
            let start = [3., 11.];
            let order = plan(start, &tips);
            complete(&order, n);
            assert_eq!(order, plan(start, &tips));
            assert!(cost(start, &tips, &order) <= cost(start, &tips, &greedy(start, &tips)) + 1e-8);
            let rows = sweep(start, &tips);
            complete(&rows, n);
            let input: Vec<_> = (0..tips.len()).step_by(2).collect();
            assert!(cost(start, &tips, &rows) <= cost(start, &tips, &input) + 1e-8);
        }
    }

    #[test]
    fn an_open_tour_can_start_farther_away_to_finish_sooner() {
        let tips = [[1., 0.], [10., 0.], [0., 2.], [1., 2.]];
        let start = [0., 0.];
        let order = plan(start, &tips);
        assert_eq!(order, [2, 0]);
        assert_eq!(cost(start, &tips, &order), 4.);
        assert!(cost(start, &tips, &greedy(start, &tips)) > 10.);
    }
}
