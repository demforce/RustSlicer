//! Drop branches from each contact patch, merging close pairs. Work in
//! millimetres so an unequal first layer does not change the angle limit.
mod smooth;
mod steering;
use super::{Band, EPS, LIMIT, Layer, Region, Settings, Support, combine, interface, walls};
use crate::{
    medial::{length, mix},
    slice::Point2,
    support::{Tree, TreeStyle},
};
use geo::{
    BooleanOps, BoundingRect, Buffer, Closest, ClosestPoint, Contains, CoordsIter, InteriorPoint,
    Intersects, Point, Polygon, algorithm::bool_ops::unary_union,
};
use rayon::prelude::*;
use rstar::{RTree, primitives::GeomWithData};
use std::collections::{HashSet, VecDeque};
use std::f64::consts::TAU;
use std::rc::Rc;
use steering::pinned;

const MAX_NODES: usize = 8192;
// Reserve three quarters of a support line between a branch center
// and the free-space boundary, in addition to the model clearance.
const CENTER_MARGIN: f64 = 0.75;

#[derive(Clone, Copy, Debug)]
struct Branch {
    center: Point2,
    depth: f64,
    origin: Origin,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Origin {
    Roof,
    // These tips support the edge itself, without a roof.
    Rim,
    // A non-organic sharp tip carries its own initial radius.
    Corner(f64),
}

impl Origin {
    fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Corner(a), Self::Corner(b)) => Self::Corner(a.max(b)),
            (Self::Rim, Self::Rim) => Self::Rim,
            _ => Self::Roof,
        }
    }
}

impl Tree {
    // These styles must finish converging before the 5 mm trunk.
    fn upright(self) -> bool {
        matches!(self.style, TreeStyle::Strong | TreeStyle::Hybrid)
    }

    fn organic(self) -> bool {
        self.style == TreeStyle::Organic
    }
    fn spread(self, width: f64) -> f64 {
        if self.organic() {
            // The same minimum separation between organic tips applies
            // when the user turns off the interface under a broad roof.
            let extra = (self.tip.min(self.organic_diameter) - width).max(0.);
            (width * 100. / self.top_rate + extra).max(self.organic_distance)
        } else {
            self.distance
        }
    }
    fn reach(self, h: f64, width: f64) -> f64 {
        let angle = if self.organic() {
            self.organic_angle
        } else {
            self.angle
        };
        (angle.to_radians().tan() * h).min(width)
    }
    fn radius(self, depth: f64, width: f64, roof: bool) -> f64 {
        let base = 0.5
            * if self.organic() {
                self.organic_diameter
            } else {
                self.diameter
            };
        // Interface nodes start at the full branch diameter and inherit
        // linear growth in radians per mm from their parent.
        if !self.organic() && roof {
            return (base + depth * self.taper.to_radians())
                .max(width * 0.85)
                .min(10.);
        }
        let tip = if self.organic() {
            (0.5 * self.tip).min(base)
        } else {
            0.4
        };
        let transition = if self.organic() { base } else { base - tip };
        let r = if depth < transition {
            tip + (base - tip) * depth / transition
        } else {
            base + (depth - transition) * self.taper.to_radians().tan()
        };
        r.max(width * 0.85).min(10.)
    }
    fn foot(self, depth: f64, radius: f64, first_expansion: f64) -> f64 {
        if self.organic() {
            first_expansion
        } else if !self.auto_brim {
            self.brim
        } else {
            (0.5 * depth / radius).min(12. - radius).max(2.)
        }
    }
}

// Use a regular field for organic tips. The other styles also sample the
// perimeter, including holes, to catch unsupported corners and thin edges.
fn tips(patch: &Region, opt: Support, width: f64, centers: &Region) -> Result<Vec<Branch>, String> {
    let tree = opt.tree;
    let spacing = tree.spread(width);
    let mut tips = Vec::new();
    let mut budget = 100_000usize;
    for polygon in patch {
        let Some(bounds) = polygon.bounding_rect() else {
            continue;
        };
        let start = tips.len();
        if !tree.organic() {
            for ring in std::iter::once(polygon.exterior()).chain(polygon.interiors()) {
                for edge in ring.lines() {
                    let a = edge.start.into();
                    let b = edge.end.into();
                    let count = (length(a, b) / spacing).ceil().max(1.) as usize;
                    if tips.len() + count > MAX_NODES {
                        return Err(LIMIT.into());
                    }
                    for i in 0..count {
                        tips.push(Branch {
                            center: mix(a, b, i as f64 / count as f64),
                            depth: 0.,
                            origin: Origin::Roof,
                        });
                    }
                }
            }
        }
        // Organic roofs have no perimeter nodes. Limit the distance
        // from the outside rows to the edge to a tip radius, allowing
        // the extra clearance where the model obstructs tip placement.
        let floating = tree.organic() && centers.contains(polygon);
        let count = |d: f64| {
            if floating {
                // Islands without a landing need full edge coverage.
                (d / spacing).ceil().max(1.) as usize
            } else if tree.organic() {
                // At a model boundary the centers move inwards. Don't
                // crowd an extra row of tips into the last partial cell.
                (d / spacing).floor().max(if d > spacing { 2. } else { 1. }) as usize
            } else {
                (d / spacing).round().max(1.) as usize
            }
        };
        let (nx, ny) = (count(bounds.width()), count(bounds.height()));
        budget = budget.checked_sub(nx * ny).ok_or(LIMIT)?;
        let axis = |k: usize, n: usize, d: f64| {
            if tree.organic() && n > 1 {
                let edge = (0.5 * d / n as f64).min(
                    tree.radius(0., width, true)
                        + if floating { 0. } else { CENTER_MARGIN * width },
                );
                edge + (d - 2. * edge) * k as f64 / (n - 1) as f64
            } else {
                (k as f64 + 0.5) * d / n as f64
            }
        };
        // Perimeter tips already support one radius inside the boundary.
        // Leave that belt out of the interior field, including around holes.
        let interior = (!tree.organic())
            .then(|| walls::inset(&Region::from(polygon.clone()), tree.diameter * 0.5));
        for y in 0..ny {
            for x in 0..nx {
                let p = Point::new(
                    bounds.min().x + axis(x, nx, bounds.width()),
                    bounds.min().y + axis(y, ny, bounds.height()),
                );
                if interior
                    .as_ref()
                    .map_or_else(|| polygon.contains(&p), |inner| inner.contains(&p))
                {
                    tips.push(Branch {
                        center: p.into(),
                        depth: 0.,
                        origin: Origin::Roof,
                    });
                }
            }
        }
        if start == tips.len()
            && let Some(p) = polygon.interior_point()
        {
            tips.push(Branch {
                center: p.into(),
                depth: 0.,
                origin: Origin::Roof,
            });
        }
        if tips.len() > MAX_NODES {
            return Err(LIMIT.into());
        }
    }
    Ok(tips)
}

// Keep the spacing continuous through corners. Restart it at each hole.
fn sample_edges(
    poly: &Polygon,
    spacing: f64,
    mut insert: impl FnMut(Point2) -> Result<(), String>,
) -> Result<(), String> {
    for ring in std::iter::once(poly.exterior()).chain(poly.interiors()) {
        let mut offset = 0.;
        for edge in ring.lines() {
            let (a, b) = (edge.start.into(), edge.end.into());
            let d = length(a, b);
            while offset < d {
                insert(mix(a, b, offset / d))?;
                offset += spacing;
            }
            offset -= d;
        }
    }
    Ok(())
}

// The contour doubles back along the inside of a narrow rim. Skip
// points that would duplicate a nearby tip on the opposite edge.
fn edge_tips(
    nodes: &mut Vec<Branch>,
    area: &Polygon,
    centers: &Region,
    spacing: f64,
    separation: f64,
    radius: f64,
    depth: f64,
) -> Result<(), String> {
    let mut placed = RTree::new();
    let mut budget = 100_000usize;
    let mut add = |target| -> Result<(), String> {
        budget = budget.checked_sub(1).ok_or(LIMIT)?;
        if let Some(center) = project(target, centers)
            && length(target, center) <= radius + EPS
            && placed
                .nearest_neighbor(&center)
                .is_none_or(|&p| length(p, center) >= separation)
        {
            if nodes.len() >= MAX_NODES {
                return Err(LIMIT.into());
            }
            placed.insert(center);
            nodes.push(Branch {
                center,
                depth,
                origin: if depth > 0. {
                    Origin::Rim
                } else {
                    Origin::Roof
                },
            });
        }
        Ok(())
    };
    if depth > 0. {
        // Keep a tip at each end of a narrow ledge. Prioritizing
        // endpoints prevents a return stroke from stealing a corner.
        let ring = area.exterior();
        if let Some(first) = ring.0.first() {
            let from = (*first).into();
            let farthest = ring
                .0
                .iter()
                .map(|p| (*p).into())
                .max_by(|&a, &b| length(from, a).total_cmp(&length(from, b)))
                .unwrap();
            add(from)?;
            add(farthest)?;
        }
    }
    sample_edges(area, spacing, add)
}

// A sharp tip rests directly on the branches. Give corners priority,
// then space samples by arc length around each complete boundary.
fn direct_tips(
    nodes: &mut Vec<Branch>,
    area: &Region,
    space: &Region,
    tree: Tree,
    depth: f64,
    origin: Point2,
) -> Result<(), String> {
    let base = 0.5 * tree.diameter;
    let mut budget = 100_000usize;
    for poly in area {
        let Some(rect) = poly.bounding_rect() else {
            continue;
        };
        let radius = (0.5 * rect.width().hypot(rect.height())).clamp(0.4, base);
        let mut occupied = HashSet::new();
        let mut insert = |p: Point2| -> Result<(), String> {
            budget = budget.checked_sub(1).ok_or(LIMIT)?;
            // Quantize relative to the object, independent of bed placement.
            let cell: [i64; 2] =
                std::array::from_fn(|i| ((p[i] - origin[i]) / (base + 0.000001)) as i64);
            if occupied.insert(cell)
                && let Some(center) = project(p, space)
                && length(center, p) <= radius + EPS
            {
                if nodes.len() >= MAX_NODES {
                    return Err(LIMIT.into());
                }
                nodes.push(Branch {
                    center,
                    depth,
                    origin: Origin::Corner(radius),
                });
            }
            Ok(())
        };
        let boundary = poly.exterior();
        if let Some(last) = boundary.lines().last() {
            let mut u = last.delta();
            for edge in boundary.lines() {
                let v = edge.delta();
                if u.x * v.x + u.y * v.y < 0.7 * u.x.hypot(u.y) * v.x.hypot(v.y) {
                    insert(edge.start.into())?;
                }
                u = v;
            }
        }
        sample_edges(poly, tree.distance, insert)?;
    }
    Ok(())
}

fn discs(nodes: &[Branch], radius: impl Fn(&Branch) -> f64) -> Region {
    let shapes: Vec<Polygon> = nodes
        .iter()
        .map(|node| {
            let r = radius(node);
            let count = (TAU * r / 0.35).ceil().clamp(16., 64.) as usize;
            Polygon::new(
                (0..count)
                    .map(|i| {
                        let (s, c) = (TAU * i as f64 / count as f64).sin_cos();
                        [node.center[0] + c * r, node.center[1] + s * r]
                    })
                    .collect(),
                vec![],
            )
        })
        .collect();
    unary_union(&shapes)
}

// Close sub-bead slits and small pockets between neighboring direct
// contacts. Clip to the model clearance afterwards so it remains open.
fn close_tips(shape: Region, width: f64) -> Region {
    let shape = shape.buffer(0.5 * width).buffer(-0.5 * width);
    Region::new(
        shape
            .0
            .into_iter()
            .map(|poly| {
                let (outer, mut holes) = poly.into_inner();
                holes.retain(|hole| {
                    hole.bounding_rect()
                        .is_some_and(|b| b.width() >= 2. || b.height() >= 2.)
                });
                Polygon::new(outer, holes)
            })
            .collect(),
    )
}

fn project(p: Point2, free: &Region) -> Option<Point2> {
    match free.closest_point(&Point::from(p)) {
        Closest::Intersection(pt) | Closest::SinglePoint(pt) => Some(pt.into()),
        Closest::Indeterminate => None,
    }
}

// A point may use the full angle to avoid an obstacle. Ordinary convergence
// follows the preferred angle. No discontinuous jumps at a merge.
fn descend(
    nodes: &[Branch],
    allowed: &Region,
    tree: Tree,
    width: f64,
    band: &Band,
    avoid: Option<&steering::Avoidance>,
) -> (Vec<Branch>, Vec<Option<usize>>) {
    // Each node has at most one continuation in the next lower layer.
    // Two entries pointing at the same child mark a fixed junction.
    let mut links = Vec::new();
    if tree.upright() {
        links.resize(nodes.len(), None);
    }
    let h = band.thickness;
    let limit = tree.reach(h, width);
    let step = match tree.style {
        TreeStyle::Organic => limit.min(tree.slow_angle.to_radians().tan() * h),
        TreeStyle::Slim => limit,
        _ if band.top <= 5. => 0.,
        _ => limit,
    };
    let index = RTree::bulk_load(
        nodes
            .iter()
            .enumerate()
            .map(|(i, b)| GeomWithData::new(b.center, i))
            .collect(),
    );
    let steering = (!tree.organic() && step > 0.)
        .then(|| steering::directions(nodes, &index, allowed, tree, width, band.top));
    let mut taken = vec![false; nodes.len()];
    let mut next = Vec::new();
    for (i, node) in nodes.iter().enumerate() {
        if taken[i] {
            continue;
        }
        let a = node.center;
        let neighbor = if pinned(node) {
            None
        } else {
            index
                .nearest_neighbor_iter(&a)
                .take(16)
                .map(|entry| entry.data)
                .find(|&j| j != i && !taken[j] && !pinned(&nodes[j]))
        };
        let place = |from: Point2, target: Point2| {
            project(target, allowed)
                .filter(|p| length(from, *p) <= limit + EPS)
                .or_else(|| project(from, allowed).filter(|p| length(from, *p) <= limit + EPS))
        };
        taken[i] = true;
        if let Some(j) = neighbor {
            let b = nodes[j].center;
            let d = length(a, b);
            // Once the shells are a bead apart, converge before two
            // separate loops collide and fragment into narrow holes.
            let step = if tree.organic()
                && d <= tree.radius(node.depth, width, false)
                    + tree.radius(nodes[j].depth, width, false)
                    + 2. * width
            {
                limit
            } else {
                step
            };
            if d <= step * 2. + EPS
                && let Some(p) = project(mix(a, b, 0.5), allowed)
                && length(a, p) <= limit + EPS
                && length(b, p) <= limit + EPS
            {
                taken[j] = true;
                if tree.upright() {
                    links[i] = Some(next.len());
                    links[j] = Some(next.len());
                }
                next.push(Branch {
                    center: p,
                    depth: node.depth.max(nodes[j].depth) + h,
                    origin: node.origin.join(nodes[j].origin),
                });
                continue;
            }
            // Move both sides of each pair. A one-sided update makes the
            // trunk drift towards whichever tip appeared last in the input.
            if tree.organic() && d > EPS && step > 0. {
                taken[j] = true;
                for (branch, other) in [(*node, b), (nodes[j], a)] {
                    let mut goal = other;
                    if branch.origin == Origin::Roof {
                        // Bias the next step towards reachable branches from
                        // the same height. A narrow tip on a lower terrace
                        // must not pull the trunk away from the upper roof.
                        let range = (tree.organic_angle.to_radians().tan() * band.top)
                            .max(tree.organic_diameter);
                        let mut sum = [0.; 2];
                        for entry in index.nearest_neighbor_iter(&branch.center).take(32) {
                            let peer = &nodes[entry.data];
                            let distance = length(branch.center, peer.center);
                            if distance > range {
                                break;
                            }
                            if peer.origin == Origin::Roof
                                && distance > EPS
                                && (peer.depth - branch.depth).abs() < EPS
                            {
                                for (i, s) in sum.iter_mut().enumerate() {
                                    *s += (peer.center[i] - branch.center[i]) / distance;
                                }
                            }
                        }
                        let norm = length(sum, [0.; 2]);
                        if norm > EPS {
                            let target =
                                std::array::from_fn(|i| branch.center[i] + d * sum[i] / norm);
                            goal = mix(other, target, 0.25);
                        }
                    }
                    let t = (step / length(branch.center, goal).max(EPS)).min(1.);
                    if let Some(p) = place(branch.center, mix(branch.center, goal, t)) {
                        next.push(Branch {
                            center: p,
                            depth: branch.depth + h,
                            ..branch
                        });
                    }
                }
                continue;
            }
        }
        let goal = if let Some(p) = avoid.and_then(|a| a.outward(node, tree, h, limit, band.index))
            && allowed.intersects(&Point::from(node.center))
        {
            p
        } else if let Some(moves) = &steering {
            let dir = moves[i];
            let t = step / length([0.; 2], dir).max(EPS);
            [a[0] + t * dir[0], a[1] + t * dir[1]]
        } else {
            a
        };
        if let Some(p) = place(a, goal) {
            if tree.upright() {
                links[i] = Some(next.len());
            }
            next.push(Branch {
                center: p,
                depth: node.depth + h,
                ..*node
            });
        }
    }
    (next, links)
}

// Restrict both the shell and its centerline. In plate-only mode the
// reachable centerline envelope grows upwards by at most one step.
struct Space {
    free: Region,
    centers: Region,
}
fn spaces(
    bands: &VecDeque<Band>,
    beds: &[Rc<Region>],
    opt: Support,
    width: f64,
    n: usize,
) -> Result<Vec<Rc<Space>>, String> {
    let mut result = Vec::<Rc<Space>>::with_capacity(n);
    let mut previous_key = None;
    let mut budget = 2_000_000usize;
    for band in bands.iter().take(n) {
        let i = band.index;
        let bed = &beds[i];
        let gap = if i == 0 && opt.raft_layers == 0 {
            opt.first_gap
        } else {
            opt.xy
        };
        // The build-plate-only envelope depends on the preceding layer.
        // Also bypass reuse near steps where either Z gap clips a
        // different section. Keep the first layer's XY gap in the key.
        let key = (!opt.plate_only
            && super::gap_neighbors(bands, band, opt)
                .all(|b| Rc::ptr_eq(&band.section, &b.section)))
        .then_some((Rc::as_ptr(&band.section), gap, Rc::as_ptr(bed)));
        if key.is_some() && key == previous_key {
            result.push(Rc::clone(result.last().unwrap()));
            continue;
        }
        previous_key = key;
        let material = band.section.outline();
        let available = |mut free: Region| {
            for b in super::gap_neighbors(bands, band, opt) {
                if !Rc::ptr_eq(&band.section, &b.section) {
                    free = free.difference(b.section.outline())
                }
            }
            free
        };
        // Plan centers with the usual steering margin. Keep the finer
        // extrusion boundary independent so extra arc vertices do not
        // change nearest-point ties and branch pairing.
        let space = available(if gap > 0. {
            bed.difference(&material.buffer(gap))
        } else {
            bed.difference(material)
        });
        let mut centers = walls::inset(&space, width * CENTER_MARGIN);
        let free = if gap > 0. {
            let step = (2. * (1. - 0.00025 / gap).clamp(0., 1.).acos()).min(0.2);
            let style = super::BufferStyle::new(gap).line_join(super::LineJoin::Round(step));
            available(bed.difference(&material.buffer_with_style(style)))
        } else {
            space
        };
        if opt.plate_only
            && let Some(prev) = result.last()
        {
            let reach = opt.tree.reach(bands[i - 1].thickness, width);
            let accessible = if reach > EPS {
                prev.centers.buffer(reach)
            } else {
                prev.centers.clone()
            };
            centers = centers.intersection(&accessible);
        }
        budget = budget
            .checked_sub(centers.coords_count() + free.coords_count())
            .ok_or(LIMIT)?;
        result.push(Rc::new(Space { free, centers }));
    }
    Ok(result)
}

// A wide roof sits on a field of branches. Along a remaining wall strip,
// sample the perimeter instead: a bounding-box grid can miss every arm.
fn organic_contact(
    usable: Region,
    centers: &Region,
    opt: Support,
    nominal: f64,
    band: &Band,
    immediate: &mut Vec<Branch>,
) -> Result<(Vec<Branch>, Region), String> {
    let tree = opt.tree;
    let width = opt.width.unwrap_or(nominal);
    let pitch = crate::job::bead_pitch(width, band.thickness);
    let radius = tree.radius(0., width, true);
    let spacing = tree.spread(width);
    let outer = band.section.options.outer_width.unwrap_or(nominal);
    let clearance = opt.xy.min(0.5 * outer) + radius + 0.005;
    // Reserve room for a tip and the 5 micron collision margin.
    let reserved = band.section.outline().buffer(clearance);
    let mut field = Region::empty();
    let mut rim = Region::empty();
    let mut points = Vec::new();
    let mut branches = Vec::new();
    for polygon in usable {
        let part = Region::new(vec![polygon]);
        if !walls::inset(&part, 0.5 * spacing).0.is_empty() {
            field.0.extend(part.0);
            continue;
        }
        let line = walls::inset(&part, 0.5 * pitch);
        if line.0.is_empty() || opt.top_layers == 0 {
            // Recover a small circular roof on each tip for zero gap
            // or when the tip itself exceeds the 1 mm² roof minimum.
            let recover = opt.top_layers > 0
                && (opt.top_gap <= EPS || std::f64::consts::PI * radius * radius > 1.);
            if recover {
                for edge in part.difference(&reserved) {
                    edge_tips(
                        &mut points,
                        &edge,
                        centers,
                        spacing,
                        spacing - width,
                        radius,
                        band.thickness,
                    )?;
                }
            } else {
                edge_tips(
                    immediate,
                    &part.0[0],
                    centers,
                    spacing,
                    0.5 * spacing,
                    radius,
                    band.thickness,
                )?;
            }
        } else {
            for strip in line {
                edge_tips(
                    &mut branches,
                    &strip,
                    centers,
                    spacing,
                    spacing - width,
                    radius,
                    0.,
                )?;
            }
            rim.0.extend(part.0);
        }
    }
    branches.extend(tips(&field, opt, width, centers)?);
    field.0.extend(rim.0);
    if branches.len() + points.len() > MAX_NODES {
        return Err(LIMIT.into());
    }
    let mut roof = field.difference(&reserved);
    if !points.is_empty() {
        combine(&mut roof, &discs(&points, |_| radius));
        branches.extend(points);
    }
    Ok((branches, roof))
}

struct CrossSection<'a> {
    index: usize,
    thickness: f64,
    top: f64,
    nodes: Vec<Branch>,
    links: Vec<Option<usize>>,
    free: &'a Region,
    layer: &'a mut Layer,
}

pub(super) fn plan(
    bands: &VecDeque<Band>,
    s: Settings,
    opt: Support,
    bed: &[Rc<Region>],
    contacts: Vec<Region>,
    direct: Vec<(usize, Region)>,
    mut layers: Vec<Layer>,
) -> Result<Vec<Layer>, String> {
    let Some(top) = contacts
        .iter()
        .rposition(|r| !r.0.is_empty())
        .max(direct.last().map(|(i, _)| *i))
    else {
        return Ok(layers);
    };
    let width = opt.width.unwrap_or(s.width);
    let tree = opt.tree;
    let radius = |depth| tree.radius(depth, width, opt.top_layers > 0);
    let spaces = spaces(bands, bed, opt, width, top + 1)?;
    let mut starts = vec![Vec::<Branch>::new(); top + 1];
    let mut budget = 2_000_000usize;
    for (i, area) in direct {
        direct_tips(
            &mut starts[i],
            &area,
            &spaces[i].centers,
            tree,
            bands[i].thickness,
            layers[i].origin.into(),
        )?;
    }
    for (i, area) in contacts.into_iter().enumerate() {
        if area.0.is_empty() {
            continue;
        }
        let base = i.saturating_sub(usize::from(opt.top_layers));
        let mut usable = area.intersection(&spaces[i].free);
        if opt.plate_only {
            // Shorten the contact to what the branches can reach from
            // the bed, instead of suspending an entire roof on one tip.
            let reach = radius(0.) + tree.reach(bands[i].top - bands[base].top, f64::INFINITY);
            usable = usable.intersection(&spaces[base].centers.buffer(reach));
        }
        let (mut branches, mut roof) = if tree.organic() {
            organic_contact(
                usable,
                &spaces[i].centers,
                opt,
                s.width,
                &bands[i],
                &mut starts[i],
            )?
        } else {
            let branches = tips(&area, opt, width, &spaces[i].centers)?;
            // A corner on the model boundary is a candidate, not an
            // allowed branch center. Move it before sweeping the roof.
            let mut anchors = branches.clone();
            anchors.retain_mut(|node| {
                if let Some(p) = project(node.center, &usable)
                    && length(p, node.center) <= radius(0.) + EPS
                {
                    node.center = p;
                    true
                } else {
                    false
                }
            });
            let mut roof = discs(&anchors, |_| radius(opt.top_gap));
            if !opt.plate_only && opt.top_layers > 0 {
                combine(&mut roof, &area);
            }
            (branches, roof)
        };
        for j in (base + 1..=i).rev() {
            roof = roof.intersection(&spaces[j].free);
            combine(&mut layers[j].roof, &roof);
            if j == i && opt.ironing {
                // Organic roofs can extend beyond the tips to meet an adjacent
                // interface. Only iron the part reachable by branch centers.
                if tree.organic() {
                    combine(
                        &mut layers[j].contact,
                        &roof.intersection(&spaces[j].centers),
                    );
                } else {
                    combine(&mut layers[j].contact, &roof);
                }
            }
            if !tree.organic() && j == base + 1 {
                combine(&mut layers[j].roof_base, &roof);
            }
        }
        // At a pillar corner several points can have the same clearance.
        // Prefer a center under the overhang before looking outside it.
        let under_roof = (!tree.organic()).then(|| area.intersection(&spaces[base].centers));
        branches.retain_mut(|node| {
            if let Some(p) = under_roof
                .as_ref()
                .and_then(|r| project(node.center, r))
                .filter(|p| length(node.center, *p) <= radius(0.) + EPS)
                .or_else(|| project(node.center, &spaces[base].centers))
                && length(node.center, p) <= radius(0.) + EPS
                && (opt.top_layers == 0 || roof.intersects(&Point::from(p)))
            {
                node.center = p;
                if tree.organic() {
                    node.depth = bands[base].thickness;
                } else {
                    // Include the virtual gap and all intervening interface
                    // layers in the distance from the supported surface.
                    node.depth = bands[i].top - bands[base].top + opt.top_gap;
                }
                true
            } else {
                false
            }
        });
        starts[base].extend(branches);
    }
    // Branch centers depend on the layer above. Once located, each
    // cross section can be unioned and clipped independently.
    let draw = |work: &mut CrossSection| {
        let i = work.index;
        let active = &work.nodes;
        let branch_radius = |node: &Branch| {
            let depth = node.depth;
            // Organic diameters vary continuously. Sample the center
            // of the current band, not the bottom of the next one.
            let section_depth = if tree.organic() && node.origin == Origin::Roof {
                (depth - work.thickness * 0.5).max(0.)
            } else {
                depth
            };
            let mut r = match node.origin {
                Origin::Corner(tip) => (tip + depth * tree.taper.to_radians().tan()).min(10.),
                _ => radius(section_depth),
            };
            if tree.organic() {
                // Flare mature trunks near the bed, limiting growth to
                // half a line per layer and keeping short tips narrow.
                let growth = 0.7_f64.tan().min(width * 0.5 / s.height);
                let height = work.top - work.thickness;
                let flare = (3.75 - height * growth).min(
                    (depth - 0.5 * tree.organic_diameter).max(0.) * growth
                        + 0.5 * tree.organic_diameter,
                );
                if depth >= 0.5 * tree.organic_diameter {
                    r = r.max(flare);
                }
            }
            if i == 0 && opt.raft_layers == 0 {
                r + tree.foot(depth, r, opt.first_expansion)
            } else {
                r
            }
        };
        let mut shape = if active.iter().any(|b| matches!(b.origin, Origin::Corner(_))) {
            let (tips, branches): (Vec<_>, Vec<_>) = active
                .iter()
                .copied()
                .partition(|b| matches!(b.origin, Origin::Corner(_)));
            let mut shape = close_tips(discs(&tips, branch_radius), width);
            if !branches.is_empty() {
                combine(&mut shape, &discs(&branches, branch_radius));
            }
            shape
        } else {
            discs(active, branch_radius)
        };
        combine(&mut shape, &work.layer.roof);
        work.layer.footprint = shape.intersection(work.free);
    };
    let mut active = vec![];
    let mut batch = Vec::new();
    let mut obstacle = None;
    let mut outline = None;
    let mut nodes = 0;
    for (i, layer) in layers[..=top].iter_mut().enumerate().rev() {
        active.append(&mut starts[i]);
        if active.len() > MAX_NODES {
            return Err(LIMIT.into());
        }
        let (below, links) = if i > 0 {
            let band = &bands[i - 1];
            // Reuse the edge index down a prism. The section includes any
            // model compensation, but excludes all support geometry.
            if tree.upright() && !active.is_empty() && outline != Some(Rc::as_ptr(&band.section)) {
                outline = Some(Rc::as_ptr(&band.section));
                obstacle = Some(steering::Avoidance::new(
                    band.section.outline(),
                    opt.xy,
                    opt.top_layers > 0,
                ));
            }
            descend(
                &active,
                &spaces[i - 1].centers,
                tree,
                width,
                band,
                obstacle.as_ref(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        nodes += active.len();
        batch.push(CrossSection {
            index: i,
            thickness: bands[i].thickness,
            top: bands[i].top,
            nodes: active,
            links,
            free: &spaces[i].free,
            layer,
        });
        active = below;

        // Limit temporary input to fewer than two full layers of
        // nodes, even on a tall model with many independent roofs.
        let window = if tree.upright() { 128 } else { 32 };
        if i == 0 || batch.len() == window || nodes >= MAX_NODES {
            if tree.upright() {
                smooth::branches(&mut batch, &spaces, tree, width);
            }
            if nodes >= 64 && batch.len() > 1 {
                batch.par_iter_mut().for_each(draw);
            } else {
                batch.iter_mut().for_each(draw);
            }
            for work in batch.drain(..) {
                budget = budget
                    .checked_sub(work.layer.footprint.coords_count())
                    .ok_or(LIMIT)?;
            }
            nodes = 0;
        }
    }

    // Remove detached components, including unsupported roofs. A branch
    // rooted on a model surface may start only above its bottom Z gap.
    let floors = u8::try_from(opt.bottom_layers).unwrap_or(opt.top_layers);
    for i in 1..=top {
        let (prev, rest) = layers.split_at_mut(i);
        let below = &prev[i - 1].footprint;
        let layer = &mut rest[0];
        let bottom = bands[i].top - bands[i].thickness;
        let landing = (!opt.plate_only)
            .then(|| {
                bands
                    .range(..i)
                    .rev()
                    .find(|b| b.top <= bottom - opt.bottom_gap + EPS)
                    .map(|b| b.section.outline())
            })
            .flatten();
        layer
            .footprint
            .0
            .retain(|p| below.intersects(p) || landing.is_some_and(|r| r.intersects(p)));
        if floors > 0
            && let Some(model) = landing
        {
            let start = layer.footprint.intersection(model);
            if !start.0.is_empty() {
                interface(&mut layers, i, floors, start, false)
            }
        }
    }
    Ok(layers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{MultiPolygon, Rect};
    fn descend(
        nodes: &[Branch],
        allowed: &Region,
        tree: Tree,
        width: f64,
        band: &Band,
    ) -> Vec<Branch> {
        super::descend(nodes, allowed, tree, width, band, None).0
    }

    fn free(x: f64) -> Region {
        MultiPolygon(vec![Rect::new((x, 0.), (20., 20.)).to_polygon()])
    }
    fn node(x: f64) -> Branch {
        Branch {
            center: [x, 5.],
            depth: 0.,
            origin: Origin::Roof,
        }
    }
    #[test]
    fn clearance_reuse_respects_first_gap_steps_and_plate_reachability() {
        let bed = MultiPolygon(vec![Rect::new((0., 0.), (20., 20.)).to_polygon()]);
        let surface = Rc::new(bed);
        let bed = vec![surface; 5];
        let mut bands: VecDeque<_> = (0..5)
            .map(|i| super::super::tests::section(i, if i == 4 { 8. } else { 4. }))
            .collect();
        for i in 1..4 {
            bands[i].section = Rc::clone(&bands[0].section);
        }
        let mut opt = Support::default();
        let masks = spaces(&bands, &bed, opt, 0.4, 4).unwrap();
        assert!(!Rc::ptr_eq(&masks[0], &masks[1]));
        assert!(Rc::ptr_eq(&masks[1], &masks[2]));
        assert!(masks[0].free.contains(&Point::new(4.3, 5.)));
        assert!(!masks[1].free.contains(&Point::new(4.3, 5.)));
        // A wider section above the last branch clips its top Z gap.
        assert!(masks[2].free.contains(&Point::new(6., 5.)));
        assert!(!masks[3].free.contains(&Point::new(6., 5.)));
        opt.plate_only = true;
        let masks = spaces(&bands, &bed, opt, 0.4, 4).unwrap();
        assert!(!Rc::ptr_eq(&masks[1], &masks[2]));
    }

    #[test]
    fn convergence_obeys_displacement_and_merges_without_jumping() {
        let tree = Tree::default();
        let band = super::super::tests::section(10, 4.);
        let available = free(1.);
        let mut branches = vec![node(4.), node(8.)];
        for _ in 0..30 {
            let below = descend(&branches, &available, tree, 0.4, &band);
            for b in &branches {
                assert!(
                    below
                        .iter()
                        .any(|v| length(v.center, b.center) <= tree.reach(0.2, 0.4) + EPS)
                );
            }
            branches = below;
        }
        assert_eq!(branches.len(), 1);
        assert!(length(branches[0].center, [6., 5.]) < EPS);
        assert!((branches[0].depth - 6.).abs() < EPS);
    }

    #[test]
    fn angle_zero_and_obstacles_cannot_teleport_a_branch() {
        let band = super::super::tests::section(10, 4.);
        let mut tree = Tree {
            organic_angle: 0.,
            ..Default::default()
        };
        let nodes = [node(4.), node(4.2)];
        let below = descend(&nodes, &free(1.), tree, 0.4, &band);
        assert_eq!(below.len(), 2);
        assert_eq!(below[0].center, nodes[0].center);
        tree.organic_angle = 40.;
        let shifted = descend(&nodes[..1], &free(4.1), tree, 0.4, &band);
        assert!((shifted[0].center[0] - 4.1).abs() < EPS);
        assert!(descend(&nodes, &free(5.), tree, 0.4, &band).is_empty());
    }
    #[test]
    fn tip_taper_wall_and_brim_settings_use_millimetres() {
        let mut tree = Tree::default();
        assert_eq!(tree.radius(0., 0.4, true), 0.4);
        assert_eq!(tree.radius(1., 0.4, true), 1.);
        assert!(tree.radius(6., 0.4, true) > 1.);
        tree.taper = 0.;
        assert_eq!(tree.radius(6., 0.4, true), 1.);
        tree.auto_brim = false;
        tree.brim = 1.5;
        assert_eq!(tree.foot(10., 1., 2.), 2.);
        tree.style = TreeStyle::Slim;
        assert_eq!(tree.foot(10., 1., 2.), 1.5);
        assert_eq!(tree.radius(0., 0.4, true), 2.5);
        assert_eq!(tree.radius(0., 0.4, false), 0.4);
    }

    #[test]
    fn slim_steering_uses_all_neighbors_before_merging() {
        let tree = Tree {
            style: TreeStyle::Slim,
            ..Default::default()
        };
        let band = super::super::tests::section(60, 4.);
        let space = free(1.);
        let step = tree.reach(band.thickness, 0.4);
        for order in [[4., 9., 14.], [14., 4., 9.], [9., 14., 4.]] {
            let mut below = descend(&order.map(node), &space, tree, 0.4, &band);
            below.sort_by(|a, b| a.center[0].total_cmp(&b.center[0]));
            assert_eq!(below.len(), 3);
            for (p, x) in below.iter().zip([4. + step, 9., 14. - step]) {
                assert!(length(p.center, [x, 5.]) < EPS);
            }
        }
        let nodes = [node(4.), node(4.1), node(8.)];
        let joined = descend(&nodes, &space, tree, 0.4, &band);
        assert_eq!(joined.len(), 2);
        assert!(length(joined[1].center, [8. - step, 5.]) < EPS);
    }

    #[test]
    fn steering_respects_clearance_and_remaining_height() {
        let band = super::super::tests::section(60, 4.);
        let foot = super::super::tests::section(1, 4.);
        let tree = Tree {
            style: TreeStyle::Slim,
            ..Default::default()
        };
        let nodes = [node(4.), node(10.)];
        let sides = MultiPolygon(vec![
            Rect::new((0., 0.), (5., 10.)).to_polygon(),
            Rect::new((6., 0.), (11., 10.)).to_polygon(),
        ]);
        for (region, layer, style) in [
            (&sides, &band, tree),
            (&free(1.), &foot, tree),
            (
                &free(1.),
                &foot,
                Tree {
                    style: TreeStyle::Strong,
                    ..tree
                },
            ),
        ] {
            let below = descend(&nodes, region, style, 0.4, layer);
            assert_eq!(below.len(), 2);
            assert_eq!(below[0].center, nodes[0].center);
            assert_eq!(below[1].center, nodes[1].center);
        }
    }

    #[test]
    fn supported_roof_taper_uses_radians_and_automatic_foot() {
        for style in [TreeStyle::Slim, TreeStyle::Strong, TreeStyle::Hybrid] {
            let tree = Tree {
                style,
                taper: 10.,
                ..Default::default()
            };
            let r = tree.radius(14., 0.4, true);
            assert!((r - (2.5 + 14. * 10_f64.to_radians())).abs() < EPS);
            assert_eq!(tree.foot(14., r, 2.), 2.);
            assert_eq!(tree.radius(200., 0.4, true), 10.);
        }
    }

    #[test]
    fn rounded_projection_can_still_steer_away_from_a_pillar() {
        let band = super::super::tests::section(60, 4.);
        let tree = Tree {
            style: TreeStyle::Slim,
            ..Default::default()
        };
        let space = free(4.);
        let step = tree.reach(band.thickness, 0.4);
        // Polygon intersections can round a center a fraction of a
        // micrometre across the clearance contour.
        let x = 4. - 0.1 * EPS;
        let next = descend(&[node(x), node(8.)], &space, tree, 0.4, &band);
        assert_eq!(next.len(), 2);
        assert!(length(next[0].center, [x + step, 5.]) < EPS);
        assert!(length(next[1].center, [8. - step, 5.]) < EPS);
    }

    #[test]
    fn tapered_trunk_avoids_pillar_before_clipping_its_shell() {
        let band = super::super::tests::section(60, 4.);
        let pillar = band.section.outline();
        let avoid = steering::Avoidance::new(pillar, 0.35, true);
        let bare = steering::Avoidance::new(pillar, 0.35, false);
        let mut branch = node(7.1);
        for style in [TreeStyle::Strong, TreeStyle::Hybrid] {
            let tree = Tree {
                style,
                ..Default::default()
            };
            let step = tree.reach(0.2, 0.4);
            let lower =
                |b: Branch| super::descend(&[b], &free(4.65), tree, 0.4, &band, Some(&avoid)).0[0];
            branch.depth = 0.;
            assert_eq!(lower(branch).center, branch.center);
            branch.depth = 12.;
            assert!(length(lower(branch).center, [7.1 + step, 5.]) < EPS);
            assert!(bare.outward(&node(5.), tree, 0.2, step, 60).is_none());
            assert!(avoid.outward(&node(5.), tree, 0.2, step, 60).is_some());
            assert!(avoid.outward(&node(5.), tree, 0.2, 0., 60).is_none());
            let corner = Branch {
                origin: Origin::Corner(0.5),
                ..node(5.)
            };
            assert!(avoid.outward(&corner, tree, 0.2, step, 60).is_none());
        }
    }

    #[test]
    fn upright_trunk_knee_obeys_angle_and_keeps_merge_links() {
        let tree = Tree {
            style: TreeStyle::Hybrid,
            ..Default::default()
        };
        let base = super::super::tests::section(24, 4.);
        let band = super::super::tests::section(25, 4.);
        let avoid = steering::Avoidance::new(base.section.outline(), 0.35, true);
        let pair = [node(8.), node(8.2)];
        let (above, links) = super::descend(&pair, &free(4.65), tree, 0.4, &band, Some(&avoid));
        assert_eq!(links, [Some(0), Some(0)]);
        assert_eq!(above.len(), 1);
        let (lower, links) = super::descend(&above, &free(4.65), tree, 0.4, &base, Some(&avoid));
        assert_eq!(links, [Some(0)]);
        assert_eq!(lower[0].center, above[0].center);
    }

    #[test]
    fn short_roots_move_only_when_full_clearance_is_reachable() {
        let tree = Tree {
            style: TreeStyle::Hybrid,
            ..Default::default()
        };
        let base = super::super::tests::section(4, 4.);
        let mid = super::super::tests::section(20, 4.);
        let avoid = steering::Avoidance::new(base.section.outline(), 0.35, true);
        let shift = |band: &Band| {
            super::descend(&[node(5.)], &free(4.65), tree, 0.4, band, Some(&avoid)).0[0].center[0]
                - 5.
        };
        assert!(shift(&base).abs() < EPS);
        assert!((shift(&mid) - tree.reach(0.2, 0.4)).abs() < EPS);
    }

    #[test]
    fn smoothing_preserves_junctions_endpoints_and_pillar_clearance() {
        let tree = Tree {
            style: TreeStyle::Hybrid,
            ..Default::default()
        };
        let air = free(1.);
        let space = |centers| {
            Rc::new(Space {
                free: air.clone(),
                centers,
            })
        };
        let mut spaces = vec![space(air.clone()); 5];
        let mut layers = vec![
            Layer {
                origin: geo::Coord { x: 0., y: 0. },
                footprint: Region::empty(),
                roof: Region::empty(),
                roof_base: Region::empty(),
                contact: Region::empty(),
                support_index: 0,
                floor: Region::empty(),
                solid_base: Region::empty(),
                lightning: vec![],
            };
            5
        ];
        let mut batch: Vec<_> = layers
            .iter_mut()
            .zip([4., 4.1, 4., 4.1, 4.])
            .enumerate()
            .map(|(i, (layer, x))| CrossSection {
                index: 4 - i,
                thickness: 0.2,
                top: 0.2 * (5 - i) as f64,
                nodes: vec![node(x)],
                links: vec![Some(0)],
                free: &air,
                layer,
            })
            .collect();
        batch[1].nodes.push(node(3.9));
        batch[1].links.push(Some(0));
        // A pillar limits the first bend. The second may relax.
        spaces[3] = space(free(4.05));
        smooth::branches(&mut batch, &spaces, tree, 0.4);
        assert_eq!(batch[0].nodes[0].center, [4., 5.]);
        assert_eq!(batch[1].nodes[0].center, [4.1, 5.]);
        assert_eq!(batch[1].nodes[1].center, [3.9, 5.]);
        assert_eq!(batch[2].nodes[0].center, [4., 5.]);
        assert!(length(batch[3].nodes[0].center, [4., 5.]) < EPS);
        assert_eq!(batch[4].nodes[0].center, [4., 5.]);
        spaces[3] = space(air.clone());
        smooth::branches(&mut batch, &spaces, tree, 0.4);
        assert!(length(batch[1].nodes[0].center, [4., 5.]) < EPS);
    }
}
