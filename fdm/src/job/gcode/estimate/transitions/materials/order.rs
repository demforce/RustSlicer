//! Static filament ordering, following ToolOrderUtils.cpp and ToolOrdering.cpp.
//! Internal ids, including those in the cost matrix, are zero-based.
use super::{Config, Details, number};
use std::collections::{BTreeMap, HashMap};

type Matrix = Vec<Vec<f32>>;

fn advance(ids: &mut [usize]) -> bool {
    let Some(i) = (1..ids.len()).rev().find(|&i| ids[i - 1] < ids[i]) else {
        ids.reverse();
        return false;
    };
    let j = (i..ids.len()).rev().find(|&j| ids[j] > ids[i - 1]).unwrap();
    ids.swap(i - 1, j);
    ids[i..].reverse();
    true
}

fn forecast(
    weights: &Matrix,
    mut now: Vec<usize>,
    mut next: Vec<usize>,
    start: Option<usize>,
) -> Vec<usize> {
    // Enumerate in ascending order, comparing change count on a volume
    // tie. Keep the first sequence on a complete tie.
    now.sort_unstable();
    next.sort_unstable();
    let mut best = (f32::INFINITY, usize::MAX);
    let mut order = Vec::new();
    loop {
        let mut from = start;
        let mut head = (0., 0usize);
        for &id in &now {
            if let Some(i) = from {
                head.0 += weights[i][id];
                head.1 += usize::from(i != id);
            }
            from = Some(id);
        }
        if head.0 <= best.0 {
            loop {
                let mut cost = head;
                let mut i = *now.last().unwrap();
                for &j in &next {
                    cost.0 += weights[i][j];
                    cost.1 += usize::from(i != j);
                    i = j;
                }
                if cost < best {
                    best = cost;
                    order.clone_from(&now);
                }
                if !advance(&mut next) {
                    break;
                }
            }
        }
        if !advance(&mut now) {
            break;
        }
    }
    order
}

// Hold the start outside the mask. Only non-start endpoints are stored.
// This bounds the state table at 20 * 2^20 cells even with an external start.
fn shortest(weights: &Matrix, mut ids: Vec<usize>, previous: Option<usize>) -> Vec<usize> {
    let first = previous.unwrap_or(ids[0]);
    let include = ids.contains(&first);
    if include {
        let i = ids.iter().position(|&x| x == first).unwrap();
        ids.swap(0, i);
        ids.remove(0);
    }
    let n = ids.len();
    let end = (1usize << n) - 1;
    let mut cost = vec![f32::INFINITY; (end + 1) * n];
    let mut predecessor = vec![0u8; cost.len()];
    for mask in 1..=end {
        let mut remaining = mask;
        while remaining > 0 {
            let i = remaining.trailing_zeros() as usize;
            remaining &= remaining - 1;
            let cell = mask * n + i;
            let mut candidates = mask ^ (1 << i);
            if candidates == 0 {
                cost[cell] = weights[first][ids[i]];
                continue;
            }
            let prior = candidates * n;
            while candidates > 0 {
                let j = candidates.trailing_zeros() as usize;
                candidates &= candidates - 1;
                let total = cost[prior + j] + weights[ids[j]][ids[i]];
                if total < cost[cell] {
                    cost[cell] = total;
                    predecessor[cell] = j as u8;
                }
            }
        }
    }
    let mut i = (0..n)
        .min_by(|a, b| cost[end * n + a].total_cmp(&cost[end * n + b]))
        .unwrap();
    let mut mask = end;
    let mut order = Vec::new();
    while mask != 0 {
        order.push(ids[i]);
        let prev = predecessor[mask * n + i];
        mask ^= 1 << i;
        i = prev as usize;
    }
    if include {
        order.push(first);
    }
    order.reverse();
    order
}

fn solve(
    weights: &Matrix,
    mut ids: Vec<usize>,
    next: Vec<usize>,
    previous: Option<usize>,
) -> Vec<usize> {
    if ids.len() < 2 {
        return ids;
    }
    if ids.len() <= 5 && next.len() <= 5 {
        return forecast(weights, ids, next, previous);
    }
    if ids.len() <= 20 {
        return shortest(weights, ids, previous);
    }
    let mut from = previous.unwrap_or(ids[0]);
    let mut result = Vec::with_capacity(ids.len());
    while !ids.is_empty() {
        let mut best = 0;
        // The greedy reference keeps the running threshold as an integer.
        let mut limit = f32::INFINITY;
        for (i, &id) in ids.iter().enumerate() {
            let w = weights[from][id];
            if w < limit || (w == limit && id == from) {
                best = i;
                limit = w.trunc();
            }
        }
        from = ids.remove(best);
        result.push(from);
    }
    result
}

fn sequence(d: &Details, key: &str) -> Vec<usize> {
    d.entries()
        .find(|&(k, _)| k == key)
        .map(|(_, v)| v.iter().map(|s| s.parse().unwrap()).collect())
        .unwrap_or_default()
}

struct Preferences {
    first: Vec<usize>,
    ranges: Vec<Vec<usize>>,
    cyclic: Option<Vec<usize>>,
    cyclic_first: bool,
    pub ignored: bool,
}
impl Preferences {
    fn new(d: &Details, n: usize) -> Self {
        let first = sequence(d, "first_layer_print_sequence");
        let later = sequence(d, "other_layers_print_sequence");
        let count = number(d, "other_layers_print_sequence_nums") as usize;
        let valid = count > 0 && later.len().is_multiple_of(count) && later.len() / count >= 3;
        let ranges = if valid {
            later.chunks(later.len() / count).map(Vec::from).collect()
        } else {
            vec![]
        };
        let cyclic = (d.get("toolchange_ordering") == "cyclic").then(|| {
            let mut rank = vec![usize::MAX; n];
            for (i, token) in d.get("toolchange_cyclic_order").split(',').enumerate() {
                if let Ok(id) = token.trim().parse::<usize>()
                    && (1..=n).contains(&id)
                {
                    rank[id - 1] = rank[id - 1].min(i);
                }
            }
            rank
        });
        Self {
            first,
            ranges,
            cyclic,
            cyclic_first: d.get("toolchange_cyclic_first_layer") == "1",
            ignored: count > 0 && !valid,
        }
    }

    fn fixed(&self, index: usize, ids: &[usize]) -> Option<Vec<usize>> {
        let mut ordered = ids.to_vec();
        let wanted = if index == 0 {
            Some(&self.first[..])
        } else {
            self.ranges
                .iter()
                .rev()
                .find(|r| (r[0]..=r[1]).contains(&(index + 1)))
                .map(|r| &r[2..])
        };
        if let Some(want) = wanted
            && want.len() >= ordered.len()
        {
            // A malformed partial list must never delete material paths.
            let mut filtered = Vec::new();
            for id in want.iter().filter_map(|x| x.checked_sub(1)) {
                if ids.contains(&id) && !filtered.contains(&id) {
                    filtered.push(id);
                }
            }
            if filtered.len() == ids.len() {
                if index != 0 {
                    return Some(filtered);
                }
                ordered = filtered;
            }
        }
        if let Some(rank) = &self.cyclic
            && (index > 0 || self.cyclic_first)
        {
            ordered.sort_unstable_by_key(|&id| (rank[id], id));
            return Some(ordered);
        }
        (index == 0).then_some(ordered)
    }
}

pub(super) type Group = (usize, i32);

/// State inherited from the preceding range of layers.
#[derive(Clone, Default)]
pub(super) struct State {
    /// Last material through the nozzle, even after retraction.
    pub loaded: BTreeMap<Group, usize>,
    pub retracted: std::collections::BTreeSet<Group>,
    pub last: Option<Group>,
}

pub(super) struct Ordering<'a> {
    config: &'a Config,
    prefs: Preferences,
    matrices: HashMap<usize, Matrix>,
    pub per_nozzle: bool,
}

impl<'a> Ordering<'a> {
    pub fn new(config: &'a Config, d: &Details, single_region: bool) -> Self {
        let mut prefs = Preferences::new(d, config.filaments.len());
        // Orca applies this preference between outer-wall materials of
        // different regions. One sliced Job has only one such material.
        if single_region {
            prefs.first.clear();
        }
        Self {
            config,
            prefs,
            matrices: HashMap::new(),
            per_nozzle: false,
        }
    }
    pub fn weights(&mut self, head: usize) -> &Matrix {
        self.matrices
            .entry(head)
            .or_insert_with(|| self.config.order_weights(head))
    }
}

impl Config {
    pub(super) fn group(&self, id: usize) -> Group {
        let f = &self.filaments[id];
        (f.head, f.nozzle)
    }

    pub(super) fn ordered(
        &self,
        d: &Details,
        layers: &[Vec<usize>],
        single_region: bool,
    ) -> Result<(Vec<Vec<usize>>, bool), String> {
        let n = self.filaments.len();

        for (i, ids) in layers.iter().enumerate() {
            if ids.is_empty() || ids.len() > n {
                return Err(format!("Strato {}: elenco di filamenti non valido.", i + 1));
            }
            let mut seen = 0_u64;
            for &id in ids {
                if id >= n
                    || self.filaments[id].settings.get("filament_is_mixed") == "1"
                    || seen & (1 << id) != 0
                {
                    return Err(format!(
                        "Strato {}: T{id} assente, virtuale o ripetuto.",
                        i + 1
                    ));
                }
                seen |= 1 << id;
            }
        }
        let mut ordering = Ordering::new(self, d, single_region);
        let mapping: Vec<_> = (0..n).map(|id| self.group(id)).collect();
        let result = ordering.range(layers, 0, &mapping, &State::default());
        Ok((result, ordering.prefs.ignored))
    }
}

impl Ordering<'_> {
    /// Layer numbers in the sequence preferences are global even when
    /// lookahead and filament assignment are local to a combo range.
    pub fn range(
        &mut self,
        layers: &[Vec<usize>],
        offset: usize,
        mapping: &[Group],
        state: &State,
    ) -> Vec<Vec<usize>> {
        let mut groups = BTreeMap::new();
        for &id in layers.iter().flatten() {
            let group = mapping[id];
            groups
                .entry(group)
                .or_insert_with(|| state.loaded.get(&group).copied());
        }
        let mut cache = HashMap::new();
        let mut last = state.last;
        let mut output = Vec::with_capacity(layers.len());
        for (i, ids) in layers.iter().enumerate() {
            let mut order = Vec::new();
            if let Some(fixed) = self.prefs.fixed(i + offset, ids) {
                for &id in &fixed {
                    groups.insert(mapping[id], Some(id));
                }
                order = fixed;
            } else {
                let next = layers.get(i + 1).map_or(&[][..], Vec::as_slice);
                let mut keys: Vec<_> = groups.keys().copied().collect();
                keys.sort_by_key(|g| Some(*g) != last);
                for group in keys {
                    let members = |list: &[usize]| {
                        list.iter()
                            .copied()
                            .filter(|&j| mapping[j] == group)
                            .collect::<Vec<_>>()
                    };
                    let current = members(ids);
                    if current.is_empty() {
                        continue;
                    }
                    let future = if self.per_nozzle {
                        Vec::new()
                    } else {
                        members(next)
                    };
                    let head = group.0;
                    let previous = groups[&group];
                    let key = (head, previous, current.clone(), future.clone());
                    let result = cache.entry(key).or_insert_with(|| {
                        // ToolOrderUtils disables inter-layer forecast for
                        // the per-nozzle grouping solver.
                        if self.per_nozzle && (2..=20).contains(&current.len()) {
                            shortest(self.weights(head), current, previous)
                        } else {
                            solve(self.weights(head), current, future, previous)
                        }
                    });
                    groups.insert(group, result.last().copied());
                    order.extend_from_slice(result);
                }
            }
            last = order.last().map(|&id| mapping[id]);
            output.push(order);
        }
        output
    }
}
