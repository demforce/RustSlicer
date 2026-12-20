//! A layer's forest in parent-before-child order. Passes over this
//! arena never recurse, even for long, thin support chains.
use super::{LIMIT, Region, hash, norm, snap};
use geo::{BoundingRect, Coord, Intersects, Line, LineString, MultiLineString};
use rstar::{RTree, RTreeObject, primitives::GeomWithData};

fn unit(p: Coord) -> Coord {
    p / norm(p).max(1.)
}

fn trunc(p: Coord) -> Coord {
    Coord {
        x: p.x.trunc(),
        y: p.y.trunc(),
    }
}

#[derive(Default)]
pub(super) struct Forest {
    nodes: Vec<Node>,
}

struct Node {
    p: Coord,
    parent: Option<usize>,
    children: Vec<usize>,
}

const CELL: f64 = 4e6;

pub(super) struct Boundary {
    mask: Region,
    edges: RTree<Line>,
    origin: Coord,
}

impl Boundary {
    pub(super) fn new(mask: Region) -> Self {
        let origin = mask.bounding_rect().unwrap().min();
        let edges = mask
            .iter()
            .flat_map(|poly| {
                std::iter::once(poly.exterior())
                    .chain(poly.interiors())
                    .flat_map(|r| r.lines())
            })
            .collect();
        Self {
            edges: RTree::bulk_load(edges),
            mask,
            origin,
        }
    }
    fn closest(&self, p: Coord) -> Coord {
        let edge = self.edges.nearest_neighbor(&p.into()).unwrap();
        let d = edge.end - edge.start;
        let v = p - edge.start;
        let t = ((v.x * d.x + v.y * d.y) / (d.x * d.x + d.y * d.y).max(1.)).clamp(0., 1.);
        snap(edge.start + d * t)
    }
    fn blocked(&self, a: Coord, b: Coord) -> bool {
        let path = Line::new(a, b);
        self.edges
            .locate_in_envelope_intersecting(&path.envelope())
            .any(|edge| edge.intersects(&path))
    }
    // The projected intersection used when propagating a tree is
    // different from a visibility check. In the 2.5.4 model frame it
    // tests the child along the parent vector against the contour start
    // along the negative end vector, within two locator cells.
    fn projected_cut(&self, p: Coord, parent: Coord) -> bool {
        if norm(parent) >= 2. * CELL {
            return false;
        }
        let ray = Line::new(p, p + parent);
        let a = self.cell(p);
        let b = self.cell(parent);
        let min = std::array::from_fn(|i| a[i].min(b[i]));
        let max = std::array::from_fn(|i| a[i].max(b[i]));
        let at = |c: [i64; 2], extra: f64| {
            self.origin
                + Coord {
                    x: c[0] as f64 + extra,
                    y: c[1] as f64 + extra,
                } * CELL
        };
        let env = rstar::AABB::from_corners(at(min, 0.).into(), at(max, 1.).into());
        self.edges
            .locate_in_envelope_intersecting(&env)
            .any(|e| ray.intersects(&Line::new(e.start, e.start - e.end)))
    }

    fn cell(&self, p: Coord) -> [i64; 2] {
        let delta = p - self.origin;
        [delta.x, delta.y].map(|v| (v / CELL) as i64)
    }
}

type Locator = RTree<GeomWithData<[i64; 2], usize>>;

impl Forest {
    pub(super) fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    fn add(&mut self, p: Coord, parent: Option<usize>) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            p,
            parent,
            children: vec![],
        });
        if let Some(i) = parent {
            self.nodes[i].children.push(id);
        }
        id
    }

    fn root(&self, mut i: usize) -> usize {
        while let Some(p) = self.nodes[i].parent {
            i = p;
        }
        i
    }

    fn attach(&mut self, mut child: usize, mut target: usize) {
        while let Some(parent) = self.nodes[child].parent {
            self.nodes[parent].children.retain(|&x| x != child);
            self.nodes[child].parent = Some(target);
            self.nodes[target].children.push(child);
            target = child;
            child = parent;
        }
        self.nodes[child].parent = Some(target);
        self.nodes[target].children.push(child);
    }

    fn reorder(&mut self) {
        let old = std::mem::take(&mut self.nodes);
        let mut stack = vec![];
        for (i, node) in old.iter().enumerate() {
            if node.parent.is_none() && !node.children.is_empty() {
                stack.push((i, None));
                while let Some((id, parent)) = stack.pop() {
                    let new = self.add(old[id].p, parent);
                    stack.extend(old[id].children.iter().rev().map(|&j| (j, Some(new))));
                }
            }
        }
    }

    // Drop branches outside the sparse region and detach surviving
    // subtrees whose ground has moved. Reconnect them after new growth.
    fn realign(&mut self, mask: &Region, boundary: &Boundary, changed: bool) -> Vec<usize> {
        let old = std::mem::take(&mut self.nodes);

        let mut roots = vec![];
        // Reattach descendants before their former parent, preserving
        // sibling order, even after pruning has removed whole subtrees.
        enum Step {
            Visit(usize, Option<usize>),
            Detached(usize),
        }
        let mut stack = vec![];
        for (i, node) in old.iter().enumerate() {
            if node.parent.is_none() {
                stack.push(Step::Visit(i, None));
            }
            while let Some(step) = stack.pop() {
                let (j, mut parent) = match step {
                    Step::Visit(j, parent) => (j, parent),
                    Step::Detached(id) => {
                        roots.push(id);
                        continue;
                    }
                };
                let node = &old[j];
                if node.parent.is_none() && node.children.is_empty() {
                    continue;
                }
                let p = node.p;
                if changed && !mask.intersects(&geo::Point::from(p)) {
                    stack.extend(node.children.iter().rev().map(|&id| Step::Visit(id, None)));
                    continue;
                }
                if let Some(id) = parent {
                    let from = self.nodes[id].p;
                    if boundary.projected_cut(p, from)
                        || changed
                            && boundary.blocked(from + unit(p - from) * 2., p - unit(p - from) * 2.)
                    {
                        parent = None;
                    }
                }
                let id = self.add(p, parent);
                if parent.is_none() && (node.parent.is_some() || changed) {
                    stack.push(Step::Detached(id));
                }
                stack.extend(
                    node.children
                        .iter()
                        .rev()
                        .map(|&k| Step::Visit(k, Some(id))),
                );
            }
        }
        roots
    }

    pub(super) fn grow(
        &mut self,
        boundary: &Boundary,
        tips: Vec<Coord>,
        radius: f64,
        margin: f64,
        changed: bool,
    ) -> Result<(), String> {
        if tips.is_empty() && self.nodes.is_empty() {
            return Ok(());
        }
        let origin = boundary.origin;
        let detached = self.realign(&boundary.mask, boundary, changed);
        if detached.is_empty() && tips.is_empty() {
            return Ok(());
        }

        let mut nearby = Locator::bulk_load(
            self.nodes
                .iter()
                .enumerate()
                .map(|(i, node)| GeomWithData::new(boundary.cell(node.p), i))
                .collect(),
        );
        let mut work = 40_000_000usize;
        let mut covered = super::field::Covered::default();
        for (tip, root_id) in tips.into_iter().map(|tip| (tip, None)).chain(
            detached
                .iter()
                .map(|&id| (self.nodes[id].p, Some(id)))
                .collect::<Vec<_>>(),
        ) {
            if root_id.is_none() && covered.contains(tip, origin, radius) {
                continue;
            }
            let wall = boundary.closest(tip);
            let reach = norm(wall - tip).floor();
            // Prefer a nearby junction of degree 1..3. The cell and
            // reverse insertion index break equal costs deterministically.
            let mut best = (reach as i64, i64::MIN, i64::MIN, 0);
            let mut parent = None;
            if reach >= margin - if root_id.is_some() { 100. } else { 0. } {
                let d = Coord { x: reach, y: reach };
                let range =
                    rstar::AABB::from_corners(boundary.cell(tip - d), boundary.cell(tip + d));
                for entry in nearby.locate_in_envelope(&range) {
                    work = work.checked_sub(1).ok_or(LIMIT)?;
                    let i = entry.data;
                    let node = &self.nodes[i];
                    let degree = node.children.len() + usize::from(node.parent.is_some());
                    let dist = norm(node.p - tip) as i64;
                    let bonus = if (1..4).contains(&degree) {
                        4 * radius as i64
                    } else {
                        0
                    };
                    let [x, y] = *entry.geom();
                    let key = (dist - bonus, y, x, usize::MAX - i);
                    if key < best
                        && root_id.is_none_or(|id| self.root(i) != id)
                        && !boundary.blocked(tip, node.p)
                    {
                        best = key;
                        parent = Some(i);
                    }
                }
            }
            let start = self.nodes.len();
            if let Some(id) = root_id {
                if reach == 0. {
                    continue;
                }
                let target = parent.unwrap_or_else(|| self.add(wall, None));
                let q = self.nodes[target].p;
                let mut closest = id;
                let mut stack = vec![id];
                while let Some(j) = stack.pop() {
                    work = work.checked_sub(1).ok_or(LIMIT)?;
                    if norm(self.nodes[j].p - q) < norm(self.nodes[closest].p - q) {
                        closest = j;
                    }
                    stack.extend(&self.nodes[j].children);
                }
                self.attach(closest, target);
            } else {
                let root = parent.unwrap_or_else(|| self.add(wall, None));
                covered.mark(tip, self.nodes[root].p, origin, radius);
                self.add(tip, Some(root));
            }
            for i in start..self.nodes.len() {
                nearby.insert(GeomWithData::new(boundary.cell(self.nodes[i].p), i));
            }
        }
        if !detached.is_empty() {
            self.reorder();
        }
        Ok(())
    }

    // Shorten every root-to-leaf path by a common amount. Only shorten
    // a shared trunk once all descendants are exhausted.
    pub(super) fn prune(&mut self, distance: f64) {
        let nodes = &mut self.nodes;
        let mut keep = vec![true; nodes.len()];
        let mut used = vec![0_f64; nodes.len()];
        for i in (0..nodes.len()).rev() {
            if let Some(parent) = nodes[i].parent {
                let v = nodes[parent].p - nodes[i].p;
                let len = norm(v).floor();
                let remaining = distance - used[i];
                if remaining > 0. && remaining >= len {
                    keep[i] = false;
                } else {
                    nodes[i].p = nodes[i].p + trunc(unit(v) * remaining);
                }
                used[parent] = used[parent].max((used[i] + len).min(distance));
            }
        }
        let mut ids = vec![0; nodes.len()];
        for (i, node) in std::mem::take(nodes).into_iter().enumerate() {
            if keep[i] && (node.parent.is_some() || node.children.iter().any(|&j| keep[j])) {
                ids[i] = self.add(node.p, node.parent.map(|p| ids[p]));
            }
        }
    }

    pub(super) fn straighten(&mut self, amount: f64) {
        let nodes = &mut self.nodes;
        let mut previous = Vec::<(Coord, f64)>::with_capacity(nodes.len());
        for node in nodes.iter() {
            let mut start = (node.p, 0.);
            if let Some(i) = node.parent {
                start = if nodes[i].children.len() == 1 {
                    previous[i]
                } else {
                    (nodes[i].p, 0.)
                };
                start.1 += norm(nodes[i].p - node.p).floor();
            }
            previous.push(start);
        }
        let mut end: Vec<(Coord, f64)> = vec![(Coord { x: 0., y: 0. }, 0.); nodes.len()];
        for i in (0..nodes.len()).rev() {
            let (a, t) = previous[i];
            let p = nodes[i].p;
            if let [j] = nodes[i].children[..] {
                let (b, total) = end[j];
                let target = a + trunc((b - a) * t / total.max(1.));
                nodes[i].p = if norm(target - p) <= amount {
                    target
                } else {
                    p + trunc(unit(target - p) * amount)
                };
                end[i] = end[j];
                // Collapse a straight chain only within half a locator cell.
                // Keep longer legs split to bound later reattachment work.
                let j = nodes[i].children[0];
                if let Some(parent) = nodes[i].parent {
                    let v = nodes[j].p - nodes[parent].p;
                    let len = norm(v);
                    let u = nodes[i].p - nodes[parent].p;
                    let t = (u.x * v.x + u.y * v.y) / (len * len).max(1.);
                    if len < 0.5 * CELL && norm(u - v * t.clamp(0., 1.)) < 10. {
                        nodes[j].parent = Some(parent);
                        if let Some(child) = nodes[parent].children.iter_mut().find(|x| **x == i) {
                            *child = j;
                        }
                        nodes[i].children.clear();
                        nodes[i].parent = None;
                    }
                }
            } else {
                if nodes[i].parent.is_some()
                    && nodes[i].children.iter().all(|&j| end[j].1 >= amount)
                    && !nodes[i].children.is_empty()
                {
                    let towards = |q| trunc(unit(q - p) * 1000.);
                    let v = nodes[i]
                        .children
                        .iter()
                        .fold(towards(a), |v, &j| v + towards(end[j].0));
                    let limit = (0.75 * amount).floor();
                    nodes[i].p = nodes[i].p
                        + if norm(v) > limit {
                            trunc(unit(v) * limit)
                        } else {
                            v
                        };
                }
                end[i] = (nodes[i].p, t);
            }
        }
    }

    pub(super) fn polylines(
        &self,
        trim: f64,
        budget: &mut usize,
    ) -> Result<MultiLineString, String> {
        *budget = budget.checked_sub(self.nodes.len()).ok_or(LIMIT)?;
        let mut lines: Vec<LineString> = vec![];
        for (root, node) in self.nodes.iter().enumerate() {
            if node.parent.is_some() || node.children.is_empty() {
                continue;
            }
            // Independent root seeds keep branches stable across traversal orders.
            let mut rng = crate::toolpath::twister::Twister::new(hash(node.p));
            let mut stack = vec![(root, None)];
            while let Some((id, line)) = stack.pop() {
                let node = &self.nodes[id];
                let line = line.unwrap_or_else(|| {
                    let start = node.parent.map_or_else(Vec::new, |p| vec![self.nodes[p].p]);
                    lines.push(LineString(start));
                    lines.len() - 1
                });
                lines[line].0.push(node.p);
                let n = node.children.len();
                if n > 0 {
                    let first = rng.next() as usize % n;
                    for k in (0..n).rev() {
                        stack.push((node.children[(first + k) % n], (k == 0).then_some(line)));
                    }
                }
            }
        }
        for line in &mut lines {
            line.0.reverse();
            let mut cut = trim;
            while cut > 0. && line.0.len() > 1 {
                let last = line.0.len() - 1;
                let v = line.0[last - 1] - line.0[last];
                let length = norm(v).floor();
                if length >= cut {
                    line.0[last] = line.0[last] + trunc(v * cut / length);
                    break;
                }
                line.0.pop();
                cut -= length;
            }
        }
        lines.retain(|l| l.0.len() > 1);
        Ok(MultiLineString(lines))
    }
}
