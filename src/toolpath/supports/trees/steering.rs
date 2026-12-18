//! Converge non-organic branches on a sparse forest. Compute all directions
//! from the same layer, independent of which pairs have already merged.
use super::{
    Branch, EPS, GeomWithData, Origin, Point2, RTree, Region, Tree, TreeStyle, length, mix,
};
use geo::Line;
use rstar::primitives::Line as Edge;

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

pub(super) fn pinned(node: &Branch) -> bool {
    matches!(node.origin, Origin::Corner(_)) && node.depth < 3.
}

pub(super) fn directions(
    nodes: &[Branch],
    index: &RTree<GeomWithData<Point2, usize>>,
    allowed: &Region,
    tree: Tree,
    width: f64,
    z: f64,
) -> Vec<Point2> {
    let mut result = vec![[0.; 2]; nodes.len()];
    let mut parent: Vec<_> = (0..nodes.len()).collect();
    let mut edges = Vec::new();
    let travel = tree.angle.to_radians().tan()
        * (z - if tree.style == TreeStyle::Slim {
            0.
        } else {
            5.
        })
        .max(0.);
    // A hard neighbour cap keeps the graph linear in the number of tips.
    // Two distant groups need no connecting edge if they cannot meet
    // before the roots stop converging (5 mm for Strong and Hybrid).
    for (i, node) in nodes.iter().enumerate() {
        if pinned(node) {
            continue;
        }
        for near in index.nearest_neighbor_iter(&node.center).take(16) {
            let j = near.data;
            if j == i || pinned(&nodes[j]) {
                continue;
            }
            let d = length(node.center, nodes[j].center);
            let foot = tree.radius(node.depth.max(nodes[j].depth) + z, width, true);
            if d <= travel + foot && d > EPS {
                edges.push((d, i.min(j), i.max(j)));
            }
        }
    }
    // Kruskal with node indices as deterministic tie breakers.
    edges.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
    edges.dedup();
    for (d, i, j) in edges {
        let (a, b) = (root(&mut parent, i), root(&mut parent, j));
        if a == b {
            continue;
        }
        let (p, q) = (nodes[i].center, nodes[j].center);
        // Clipping the roof against the allowed area rounds boundary points.
        // Check just inside both ends so a rounding error cannot isolate
        // a tip on an oblique pillar. Placement still projects each center.
        let inset = (EPS / d).min(0.25);
        if !super::super::segments::inside(allowed, Line::new(mix(p, q, inset), mix(q, p, inset))) {
            continue;
        }
        parent[a] = b;
        let weight = if tree.style == TreeStyle::Strong {
            1.
        } else {
            1. / (d * d)
        };
        for k in 0..2 {
            let v = (q[k] - p[k]) * weight;
            result[i][k] += v;
            result[j][k] -= v;
        }
    }
    result
}

// Match TreeSupport's sampled collision radius. This is a steering
// preference. The final cross section still uses the precise XY gap.
const RADIUS_STEP: f64 = 0.2;

pub(super) struct Avoidance {
    edges: RTree<Edge<Point2>>,
    gap: f64,
    roof: bool,
}

impl Avoidance {
    pub(super) fn new(outline: &Region, gap: f64, roof: bool) -> Self {
        let edges = outline
            .iter()
            .flat_map(|p| std::iter::once(p.exterior()).chain(p.interiors()))
            .flat_map(|ring| ring.lines())
            .filter(|l| l.start != l.end)
            .map(|l| Edge::new(l.start.into(), l.end.into()))
            .collect();
        Self {
            edges: RTree::bulk_load(edges),
            gap,
            roof,
        }
    }

    pub(super) fn outward(
        &self,
        node: &Branch,
        tree: Tree,
        h: f64,
        step: f64,
        remaining: usize,
    ) -> Option<Point2> {
        if pinned(node) || step <= EPS {
            return None;
        }
        let a = node.center;
        let foot = self.edges.nearest_neighbor(&a)?.nearest_point(&a);
        let d = length(a, foot);
        if d <= EPS {
            return None;
        }
        // For collision planning Orca grows a 45 degree tip into the
        // shaft, starting at full diameter under interface layers.
        let base = 0.5 * tree.diameter;
        let depth = node.depth + h;
        let tip = if self.roof { base } else { depth.min(base) };
        let radius = (tip + (depth - base).max(0.) * tree.taper.to_radians()).clamp(0.4, 10.);
        let clearance = self.gap + RADIUS_STEP * (radius / RADIUS_STEP - EPS).ceil();
        // The 5 mm cutoff stops attraction, but a growing trunk may
        // still need to move away from the model. If the full offset is
        // unreachable by the plate, retain the clipped shell instead.
        if d >= clearance || clearance - d > step * remaining as f64 + EPS {
            return None;
        }
        Some(mix(a, foot, -step / d))
    }
}
