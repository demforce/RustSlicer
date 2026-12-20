//! Partition the corrected cross-section before wall generation. A slot of
//! zero keeps the process role's material. The physical outline is retained
//! separately so an interface floor is supported even when its slot changes.
use super::{COMPLEX, Mesh, Planes, Point2, Process, Section, Settings, beams, visit};
use crate::{
    job::{Move, Role},
    toolpath::{Band, Paths, internal::Below},
    travel::PrintOrder,
    walls::inset,
};
use geo::{
    Area, BooleanOps, BoundingRect, CoordsIter, Intersects, MultiPolygon as Shape, Polygon, Rect,
    SimplifyVwPreserve, algorithm::bool_ops::unary_union,
};
use std::{
    collections::{BTreeMap, VecDeque},
    rc::Rc,
};

pub(super) type Partition = BTreeMap<u8, Shape>;
type History = (Option<Below>, Vec<(Role, Shape, f64)>);

pub(in crate::job) struct Regions {
    layers: Vec<BTreeMap<u8, Band>>,
    missing: Vec<Band>,
    history: BTreeMap<u8, History>,
    bridge_owner: Option<BridgeOwner>,
    shells: bool,
    order: PrintOrder,
}

// Both parts follow the island's angle and use its filament.
#[derive(Clone, Copy)]
struct BridgeOwner {
    frame: u8,
    island: u8,
    angle: f64,
}

impl Settings {
    pub(in crate::job) fn regional(self, mesh: &Mesh, vase: bool) -> bool {
        !vase
            && !mesh.filament_map().is_empty()
            && (self.beams
                || self.shells
                || self.width > 0.
                || self.depth > 0.
                || self.top > 0
                || self.bottom > 0)
    }
}

// A uniform flat roof/floor is an exact inset, even around a bore. Detect
// this once for a whole prism rather than ray casting over all its layers.
fn caps(s: &Section<'_>) -> Option<[u8; 2]> {
    let mut ids = [None, None];
    let mut heights = [None, None];
    for f in s.surfaces.iter() {
        let h = f.t[0][2];
        if f.t.iter().any(|p| (p[2] - h).abs() > 1e-8) {
            return None;
        }
        let dir = if h > s.z[s.z.len() - 1] {
            0
        } else if h < s.z[0] {
            1
        } else {
            return None;
        };
        if *heights[dir].get_or_insert(h) != h || *ids[dir].get_or_insert(f.id) != f.id {
            return None;
        }
    }
    Some([ids[0]?, ids[1]?])
}

fn insert(out: &mut Partition, id: u8, shape: Shape) {
    if !shape.0.is_empty() {
        if let Some(old) = out.get_mut(&id) {
            *old = old.union(&shape);
        } else {
            out.insert(id, shape);
        }
    }
}

fn partition(
    s: &Section<'_>,
    body: &Shape,
    ends: Option<[u8; 2]>,
    work: &mut usize,
) -> Result<Partition, String> {
    let mut result = Partition::new();
    let mut remaining = body.clone();
    if let Some(ends) = ends {
        let steps = [s.z.len() - 1 - s.layer, s.layer];
        let mut order = [0, 1];
        order.sort_by_key(|&j| super::priority(steps[j], ends[j]));
        let mut covered = usize::MAX;
        for dir in order {
            let depth = steps[dir];
            if depth >= s.penetration[dir].max(1) || depth >= covered {
                continue;
            }
            if depth == 0 {
                insert(&mut result, ends[dir], remaining);
                return Ok(result);
            }
            let inner = inset(body, depth as f64 * s.inset);
            let part = if covered == usize::MAX {
                inner
            } else {
                remaining.intersection(&inner)
            };
            remaining = remaining.difference(&part);
            insert(&mut result, ends[dir], part);
            covered = depth;
        }
    }
    let flat = ends.is_some() || !s.project;
    if flat
        && s.width > 0.
        && body
            .bounding_rect()
            .is_some_and(|b| 2. * s.width < b.width().min(b.height()))
    {
        let core = inset(body, s.width).intersection(&remaining);
        remaining = remaining.difference(&core);
        insert(&mut result, 0, core);
    }
    if flat
        && let Some(id) = s.edges.iter().next().map(|e| e.data)
        && s.edges.iter().all(|e| e.data == id)
    {
        insert(&mut result, id, remaining);
        return Ok(result);
    }
    // Mixed side colors and tilted facets need a local classification.
    // Union runs before clipping to preserve the original outside contour.
    let mut runs = BTreeMap::<u8, Vec<Polygon>>::new();
    for piece in &remaining {
        let Some(bounds) = piece.bounding_rect() else {
            continue;
        };
        let count = |v: f64| (v / 0.08).ceil().max(1.) as usize;
        let (nx, ny) = (count(bounds.width()), count(bounds.height()));
        if piece.unsigned_area() < 1e-9 {
            continue;
        }
        if nx.saturating_mul(ny) > *work {
            return Err(COMPLEX.into());
        }
        let x = |i: usize| bounds.min().x + bounds.width() * i as f64 / nx as f64;
        let y = |j: usize| bounds.min().y + bounds.height() * j as f64 / ny as f64;
        for j in 0..ny {
            let (mut slot, mut begin) = (0, 0);
            for i in 0..=nx {
                let next = if i == nx {
                    0
                } else {
                    let p = [x(i).midpoint(x(i + 1)), y(j).midpoint(y(j + 1))];
                    if flat {
                        *work = work.checked_sub(1).ok_or(COMPLEX)?;
                        s.edges.nearest_neighbor(&p).map_or(0, |edge| edge.data)
                    } else {
                        s.sample(p, work)?
                    }
                };
                if slot != next {
                    if slot != 0 {
                        let group = runs.entry(slot).or_default();
                        if group.len() >= 100_000 {
                            return Err(COMPLEX.into());
                        }
                        group.push(Rect::new([x(begin), y(j)], [x(i), y(j + 1)]).to_polygon());
                    }
                    slot = next;
                    begin = i;
                }
            }
        }
    }
    for (id, rects) in runs {
        let mask = unary_union(&rects).simplify_vw_preserve(0.004);
        let assigned = remaining.intersection(&mask);
        remaining = remaining.difference(&mask);
        insert(&mut result, id, assigned);
    }
    insert(&mut result, 0, remaining);
    Ok(result)
}

impl Regions {
    pub(in crate::job) fn build(
        mesh: &Mesh,
        offset: Point2,
        planes: &Planes,
        process: Process,
        motion: &crate::profile::Motion,
        width: f64,
        window: &VecDeque<Band>,
    ) -> Result<Self, String> {
        let cfg = motion.color;
        let mut split = vec![Partition::new(); planes.len()];
        let mut cap = None;
        let mut budget = 2_000_000usize;
        visit(mesh, offset, planes, process, cfg, width, |s, work| {
            let body = window[s.layer].section.body();
            let parts = partition(s, body, *cap.get_or_insert_with(|| caps(s)), work)?;
            for region in parts.values() {
                budget = budget.checked_sub(region.coords_count()).ok_or(COMPLEX)?;
            }
            split[s.layer] = parts;
            Ok(())
        })?;
        for (pieces, band) in split.iter_mut().zip(window) {
            if pieces.is_empty() {
                budget = budget
                    .checked_sub(band.section.body().coords_count())
                    .ok_or(COMPLEX)?;
                insert(pieces, 0, band.section.body().clone());
            }
        }
        if cfg.beams {
            beams::apply(&mut split, mesh.xy_bounds(offset).center(), cfg)?;
        }
        let mut layers: Vec<BTreeMap<u8, Band>> = Vec::new();
        let mut missing = Vec::new();
        let mut points = 2_000_000usize;
        for (band, parts) in window.iter().zip(split) {
            let mut row = BTreeMap::new();
            for (id, mut region) in parts {
                region.0.retain(|p| p.unsigned_area() > 1e-6);
                if region.0.is_empty() {
                    continue;
                }
                // Repeated prisms and alternating beam phases can share
                // wall geometry, never the material history or infill.
                let reuse = layers
                    .iter()
                    .rev()
                    .take(4)
                    .filter_map(|row| row.get(&id))
                    .find(|b| {
                        Rc::ptr_eq(&window[b.index].section, &band.section)
                            && *b.section.body() == region
                    });
                let section = if let Some(b) = reuse {
                    Band {
                        index: band.index,
                        top: band.top,
                        thickness: band.thickness,
                        shells: band.shells.clone(),
                        local_insert: band.local_insert.clone(),
                        extra_solid: band.extra_solid,
                        section: b.section.clone(),
                    }
                } else {
                    let piece = band.partition(region)?;
                    points = points
                        .checked_sub(piece.section.retained_points())
                        .ok_or(COMPLEX)?;
                    piece
                };
                row.insert(id, section);
            }
            missing.push(band.partition(Shape::empty())?);
            layers.push(row);
        }
        Ok(Self {
            layers,
            missing,
            history: BTreeMap::new(),
            bridge_owner: None,
            shells: cfg.shells,
            order: motion.print_order,
        })
    }
    pub(in crate::job) fn emit(
        &mut self,
        paths: &mut Paths,
        window: &VecDeque<Band>,
        range: std::ops::Range<usize>,
        i: usize,
        p: Process,
        lower: &[Move],
    ) -> Result<(), String> {
        let mut next = BTreeMap::new();
        let upper = self.layers.get(i + 1).filter(|row| {
            !self.shells
                && (row.len() > 1
                    || self.layers[i].len() > 1
                    || !row.keys().eq(self.layers[i].keys()))
        });
        let owner = self.bridge_owner.take();
        paths.clearance.painted_angle = owner.map(|bridge| bridge.angle);
        let mut extension = None;
        if let Some(row) = upper {
            paths
                .clearance
                .painted_roof
                .extend(row.values().map(|b| Rc::clone(&b.section)));
            if row.len() == 2
                && self.layers[i].len() <= 2
                && i >= p.bottom
                && i > 0
                && i + 1 + p.top < self.layers.len()
                && i + 2 < self.layers.len()
                && paths.surface.min_sparse_area > 0.
                && let Some(layer) = window.range(range.clone()).find(|b| b.index == i)
                && (p.bottom == 0
                    || layer.top - layer.thickness + 1e-6 >= paths.surface.bottom.thickness)
            {
                for (&slot, island) in row {
                    if p.top > 0
                        && window.back().is_some_and(|last| {
                            last.top - island.top + 1e-6 < paths.surface.top.thickness
                        })
                    {
                        break;
                    }
                    let Some((&rim, frame)) = row.iter().find(|(id, _)| **id != slot) else {
                        continue;
                    };
                    let lower = &self.layers[i];
                    let Some(base) = (if lower.len() == 1 {
                        lower.values().next()
                    } else {
                        lower.get(&slot)
                    }) else {
                        continue;
                    };
                    if let Some(bridge) = paths.land_painted(
                        layer,
                        base,
                        lower.get(&rim).filter(|_| lower.len() == 2),
                        island,
                        frame,
                        p,
                    )? {
                        paths.clearance.painted_landing = Some(bridge.landing);
                        extension = Some((
                            BridgeOwner {
                                frame: rim,
                                island: slot,
                                angle: bridge.angle,
                            },
                            bridge.wings,
                        ));
                        break;
                    }
                }
            }
        }
        for (&slot, band) in &self.layers[i] {
            let start = paths.moves.len();
            (paths.sparse_below, paths.second) = self.history.remove(&slot).unwrap_or_default();
            let neighbors = window.range(range.clone()).map(|b| {
                if self.shells || i == b.index {
                    self.layers[b.index]
                        .get(&slot)
                        .unwrap_or(&self.missing[b.index])
                } else {
                    b
                }
            });
            paths.layer(band, neighbors, self.layers.len(), p, self.order, lower)?;
            for m in &mut paths.moves[start..] {
                if m.extrude {
                    m.filament = match owner {
                        Some(bridge) if bridge.frame == slot && m.role == Role::InternalBridge => {
                            bridge.island
                        }
                        _ => slot,
                    };
                }
            }
            next.insert(
                slot,
                (paths.sparse_below.take(), std::mem::take(&mut paths.second)),
            );
        }
        paths.clearance.painted_roof.clear();
        paths.clearance.painted_landing = None;
        paths.clearance.painted_angle = None;
        if let Some(row) = upper {
            transfer_bridges(&mut next, row);
            if let Some((bridge, plan)) = extension
                && matches!(
                    next.get(&bridge.island),
                    Some((Some(Below::Selected { .. }), _))
                )
                && !matches!(
                    next.get(&bridge.frame),
                    Some((Some(Below::Selected { .. }), _))
                )
            {
                next.entry(bridge.frame).or_default().0 = Some(Below::Selected {
                    plan,
                    uncombined: None,
                });
                self.bridge_owner = Some(bridge);
            }
            if paths.surface.bridge.second {
                transfer_repeats(
                    &mut next,
                    &self.layers[i],
                    row,
                    paths.surface.internal_width.unwrap_or(paths.nominal),
                    paths.surface.overlap,
                );
            }
        }
        self.history = next;
        Ok(())
    }
}

// Orca gathers support from all lower regions, but the upper region owns
// the extrusion. A newly appearing color can span another color's infill.
fn transfer_bridges(history: &mut BTreeMap<u8, History>, upper: &BTreeMap<u8, Band>) {
    let mut plans = Vec::new();
    for (below, _) in history.values_mut() {
        if let Some(Below::Selected { plan, uncombined }) =
            below.take_if(|b| matches!(b, Below::Selected { .. }))
            && !plan.0.is_empty()
        {
            plans.push((plan, uncombined));
        }
    }
    if plans.is_empty() {
        return;
    }
    for (&slot, band) in upper {
        let fill = band.section.interior();
        let mut parts = Vec::new();
        for (plan, rows) in &plans {
            if fill.intersects(plan) {
                let area = fill.intersection(plan);
                if !area.0.is_empty() {
                    parts.push((area, rows.clone()));
                }
            }
        }
        let Some((mut plan, mut uncombined)) = parts.pop() else {
            continue;
        };
        for (area, _) in parts {
            plan = plan.union(&area);
            uncombined = None;
        }
        history.entry(slot).or_default().0 = Some(Below::Selected { plan, uncombined });
    }
}

// Orca collects the first internal bridges across all regions before
// intersecting the next layer. The last bridge sets the repeat angle.
// External repeats retain their own direction and region.
fn transfer_repeats(
    history: &mut BTreeMap<u8, History>,
    lower: &BTreeMap<u8, Band>,
    upper: &BTreeMap<u8, Band>,
    width: f64,
    overlap: f64,
) {
    let mut masks = Vec::new();
    let mut angle = 0.;
    for (&slot, (_, passes)) in history.iter_mut() {
        for (_, area, direction) in
            passes.extract_if(.., |(role, _, _)| *role == Role::InternalBridge)
        {
            masks.push(lower[&slot].bridge_footprint(&area, overlap));
            angle = direction;
        }
    }
    if masks.is_empty() {
        return;
    }
    let open = |area: &Shape| inset(&inset(area, width), -width);
    let common = open(&unary_union(&masks));
    if common.0.is_empty() {
        return;
    }
    for (&slot, band) in upper {
        let interior = band.section.interior();
        if !interior.intersects(&common) {
            continue;
        }
        let patch = band.repeat_patch(&common, width, overlap);
        if !patch.0.is_empty() {
            history
                .entry(slot)
                .or_default()
                .1
                .push((Role::InternalBridge, patch, angle));
        }
    }
}
