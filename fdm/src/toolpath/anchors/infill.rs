//! Model infill linked along the inset wall boundary.
mod diagonal;
mod line;
pub(in crate::toolpath) mod multiline;
mod zag;
use super::{
    Arc, Grid, Hit, Link, Paths, Pattern, Region, Role, open_ends, ring_arcs, root, row_cores,
};
use crate::medial::{length, mix};
use crate::{job::Infill, slice::Point2, toolpath::Band, walls};
use geo::{Area, Buffer, Intersects, IsConvex, Line, Polygon};
use multiline::Copies;
use rstar::{RTree, RTreeObject, primitives::GeomWithData};
use std::f64::consts::FRAC_1_SQRT_2;

// A plane path may have a free endpoint inside the material. It can
// participate in short stitches but has no neighbors on any boundary.
const INTERIOR: usize = usize::MAX;

fn contour_arcs(poly: &Polygon, hits: &[Hit]) -> Vec<Arc> {
    let mut by_ring = vec![vec![]; 1 + poly.interiors().len()];
    for (i, h) in hits.iter().enumerate() {
        if h.ring != INTERIOR {
            by_ring[h.ring].push(i);
        }
    }
    let mut arcs = vec![];
    for (ring, mut ids) in std::iter::once(poly.exterior())
        .chain(poly.interiors())
        .zip(by_ring)
    {
        let start = arcs.len();
        arcs.extend(ring_arcs(ring, hits, &mut ids));
        // A polygon overlay can rotate the start of a convex contour.
        // Anchor equal-length return choices at its lowest point.
        if ids.len() >= 2 && ring.0.len() > 5 && ring.is_convex() {
            let origin = (0..ring.0.len() - 1)
                .min_by(|&i, &j| {
                    let (p, q) = (ring.0[i], ring.0[j]);
                    p.y.total_cmp(&q.y).then(q.x.total_cmp(&p.x))
                })
                .unwrap();
            let cut = ids.partition_point(|&i| hits[i].edge < origin);
            arcs[start..].rotate_left(cut);
        }
    }
    arcs
}

impl Grid {
    pub(in crate::toolpath) fn model(origin: Point2, angle: f64, spacing: f64, bead: f64) -> Self {
        Self {
            origin: origin.into(),
            angle,
            spacing,
            bead,
            pattern: Pattern::First,
        }
    }
}

// Free ends almost reach the wall. Keep linked ends half a bead inside.
// Use the containing span, since an offset can split a narrow channel.
fn free_end(hits: &[Hit], id: usize, outer: &[Hit]) -> Point2 {
    let h = &hits[id];
    let pos = outer.partition_point(|p| p.row < h.row || p.row == h.row && p.along > h.along);
    if pos.is_multiple_of(2) || outer[pos].row != h.row {
        return h.point;
    }
    let index = if id.is_multiple_of(2) { pos - 1 } else { pos };
    let end = &outer[index];
    // Two spans in one outer interval must not extend into each other.
    let neighbor = if id.is_multiple_of(2) {
        id.checked_sub(1)
    } else {
        Some(id + 1)
    };
    if neighbor
        .and_then(|i| hits.get(i))
        .is_some_and(|p| p.row == h.row && (p.along - h.along).abs() <= (end.along - h.along).abs())
    {
        return h.point;
    }
    end.point
}

// Even-numbered rows start at the positive end unless we flip the
// sweep. The connector leaves the other end and alternates each row.
fn flipped(hits: &[Hit], arc: &Arc) -> bool {
    let first = arc.a.min(arc.b);
    first.is_multiple_of(2) != (hits[first].row % 2 != 0)
}

// A slanted strip with an odd number of rows visits each flank equally
// often. Its two alternating paths have the same geometric return length.
// Measure the links in scan order, as in FillRectilinear, before deciding
// how to enter the strip. Only straight, uninterrupted flanks qualify.
fn oblique_entry(hits: &[Hit], spacing: f64, quadrilateral: bool) -> Option<bool> {
    let count = hits.len() / 2;
    if count < 3 || count.is_multiple_of(2) {
        return None;
    }
    let shifts = [0, 1].map(|i| hits[i + 2].along - hits[i].along);
    let gentle = shifts[0].abs().max(shifts[1].abs()) <= 0.5 * spacing;
    if shifts[0] * shifts[1] <= 0.
        || (gentle && (!quadrilateral || shifts[0] <= shifts[1]))
        || !hits.iter().enumerate().all(|(i, hit)| {
            let first = &hits[i % 2];
            hit.edge == first.edge && hit.ring == first.ring
        })
    {
        return None;
    }

    // A clipped triangle has two uninterrupted sides and a flat tip.
    // Entering from the tip, follow the drift into the widening rows.
    // From the broad cap retain the ordinary corner preference.
    let odd = hits[0].row % 2 != 0;
    if gentle {
        return Some((shifts[0] > 0.) != odd);
    }

    // Orca accumulates half the perimeter distance as single-precision
    // values in scaled coordinates and then converts the totals to mm.
    let links = shifts.map(|dx| 0.5 * (spacing.hypot(dx) * 1e6) as f32);
    let mut costs = [0_f32; 2];
    for _ in 0..count / 2 {
        costs[0] += links[0];
        costs[0] += links[1];
        costs[1] += links[1];
        costs[1] += links[0];
    }
    let [positive, negative] = costs.map(|cost| cost * 1e-6);
    // For a tie, enter along the displacement of the strip. The first
    // connector then continues in the same direction along the row.
    let turn_at_positive = if positive == negative {
        shifts[0] > 0.
    } else {
        positive < negative
    };
    Some(turn_at_positive != odd)
}

// On a continuous sweep the first endpoint determines every subsequent
// turn. Compare the two possible sums of boundary lengths. Break
// ties on oblique strips by entry direction, otherwise at the
// leftmost rounded step. Square turns retain the
// default entry. Compare lengths at the export resolution.
fn sweep_flip(arcs: &[Arc], hits: &[Hit], spacing: f64, contour: &Polygon) -> Option<bool> {
    if hits.len() < 4
        || hits
            .iter()
            .step_by(2)
            .zip(hits.iter().skip(2).step_by(2))
            .any(|(a, b)| b.row != a.row + 1)
    {
        return None;
    }
    let mut costs = [0.; 2];
    let tol = crate::toolpath::EXPORT_STEP;
    let mut largest = 0.;
    let mut preferred = false;
    let mut left = f64::INFINITY;
    for arc in arcs {
        if arc.a ^ 1 == arc.b {
            continue;
        }
        if arc.a.abs_diff(arc.b) != 2 {
            return None;
        }
        let flip = flipped(hits, arc);
        let cost = arc.length(hits);
        costs[usize::from(flip)] += cost;
        let x = hits[arc.a].point[0] + hits[arc.b].point[0];
        let square = spacing + (hits[arc.a].along - hits[arc.b].along).abs();
        if cost + tol < square && (cost > largest + tol || (cost - largest).abs() < tol && x < left)
        {
            largest = cost;
            left = x;
            preferred = flip;
        }
    }
    Some(if (costs[0] - costs[1]).abs() < tol {
        let quad = contour.exterior().0.len() == 5 && contour.interiors().is_empty();
        oblique_entry(hits, spacing, quad).unwrap_or(preferred)
    } else {
        costs[1] < costs[0]
    })
}

// A straight stroke occupies the outer interval, while a return
// requires half a pitch of clearance. If a tip of a hole reaches only
// into the inner interval, the row can continue past it uninterrupted.
// Construct arcs before removing those hits: they still block turns
// from adjacent rows onto a stroke which passes straight through.
fn straight_runs(hits: &mut Vec<Hit>, outer: &[Hit], arcs: &mut Vec<Arc>) {
    if hits.len() <= 2 || outer.is_empty() {
        return;
    }
    let mut index = Vec::new();
    let mut pos = 0;
    for i in (1..hits.len() - 1).step_by(2) {
        let (a, b) = (&hits[i], &hits[i + 1]);
        if a.row != b.row {
            continue;
        }
        while pos < outer.len()
            && (outer[pos].row < a.row || outer[pos].row == a.row && outer[pos].along > a.along)
        {
            pos += 1;
        }
        if !pos.is_multiple_of(2) && outer[pos].row == b.row && outer[pos].along < b.along {
            if index.is_empty() {
                index = (0..hits.len()).collect();
            }
            index[i] = usize::MAX;
            index[i + 1] = usize::MAX;
        }
    }
    if index.is_empty() {
        return;
    }
    let mut kept = 0;
    for (i, dst) in index.iter_mut().enumerate() {
        if *dst != usize::MAX {
            hits.swap(i, kept);
            *dst = kept;
            kept += 1;
        }
    }
    hits.truncate(kept);
    arcs.retain_mut(|arc| {
        arc.a = index[arc.a];
        arc.b = index[arc.b];
        arc.a != usize::MAX && arc.b != usize::MAX
    });
}

// A scan grazing a tip or hole may cross the half-bead contour twice
// while the actual nozzle centre still has an uninterrupted span on the
// free-end contour. Join those intervals only on the same scan and only
// when the outer contour confirms there is material across the whole gap.
fn merge_free_spans(hits: &mut Vec<Hit>, outer: &[Hit]) {
    let mut end = 0;
    for start in (0..hits.len()).step_by(2) {
        let join = if end > 0 && hits[end - 1].row == hits[start].row {
            let prev = &hits[end - 1];
            let pos = outer
                .partition_point(|p| p.row < prev.row || p.row == prev.row && p.along > prev.along);
            !pos.is_multiple_of(2)
                && outer[pos].row == prev.row
                && outer[pos].along <= hits[start].along
        } else {
            false
        };
        if join {
            hits.swap(end - 1, start + 1);
        } else {
            hits.swap(end, start);
            hits.swap(end + 1, start + 1);
            end += 2;
        }
    }
    hits.truncate(end);
}

// In a monotonic pass, finish each strip before crossing a hole. Keep
// consecutive rows linked only while both ends see the same boundaries.
// A split or merge starts fresh free ends instead of a diagonal stroke.
fn ironing_links(hits: &[Hit], arcs: Vec<Arc>, limit: f64) -> Vec<Link> {
    let mut links = vec![Link::default(); hits.len()];
    let mut exits = vec![None; hits.len()];
    let mut start = 0;
    let mut previous = 0..0;
    let mut parity = false;
    while start < hits.len() {
        let n = hits[start..].partition_point(|h| h.row == hits[start].row);
        let row = start..start + n;
        let continuous = previous.len() == n
            && hits[previous.start].row + 1 == hits[start].row
            && hits[previous.clone()]
                .iter()
                .zip(&hits[row.clone()])
                .all(|(a, b)| a.ring == b.ring);
        if continuous {
            for j in (0..n).step_by(2) {
                let side = usize::from(parity ^ (j % 4 != 0));
                exits[previous.start + j + side] = Some(start + j + side);
            }
        }
        parity = continuous && !parity;
        previous = row;
        start += n;
    }
    for arc in arcs {
        let (a, b) = (arc.a, arc.b);
        if (exits[a] == Some(b) || exits[b] == Some(a)) && arc.length(hits) <= limit {
            links[b] = Link {
                to: Some(a),
                via: arc.via.iter().rev().copied().collect(),
            };
            links[a] = Link {
                to: Some(b),
                via: arc.via,
            };
        }
    }
    links
}

// Prefer continuing to the next row. If neither adjacent row is
// available, a return around a hole can reach a second span on this row.
fn zigzags(
    arcs: Vec<Arc>,
    hits: &[Hit],
    limit: f64,
    mirror: Option<bool>,
    solid: Option<(f64, &Polygon)>,
) -> Vec<Link> {
    let mut links = vec![Link::default(); hits.len()];
    if limit <= 0. {
        return links;
    }
    if let Some(flip) = solid.and_then(|(step, contour)| sweep_flip(&arcs, hits, step, contour)) {
        // With one span per row no search or chain merging is needed.
        for arc in arcs {
            let (a, b) = (arc.a, arc.b);
            if a.abs_diff(b) == 2 && flipped(hits, &arc) == flip {
                links[b] = Link {
                    to: Some(a),
                    via: arc.via.iter().copied().rev().collect(),
                };
                links[a] = Link {
                    to: Some(b),
                    via: arc.via,
                };
            }
        }
        return links;
    }
    let mut choices = vec![vec![]; hits.len()];
    for (i, arc) in arcs.iter().enumerate() {
        let (a, b) = (arc.a, arc.b);
        let rows = hits[a].row.abs_diff(hits[b].row);
        // Adjacent rows turn at matching ends. Crossing to another span
        // on this row needs opposite ends and must not close a loop.
        let same_end = (a ^ b).is_multiple_of(2);
        if a ^ 1 == b || rows > 1 || same_end == (rows == 0) {
            continue;
        }
        let length = arc.length(hits);
        if length <= limit {
            let priority = (rows == 0, (length * 1e6).round() as u64);
            choices[a].push((priority, i, b));
            choices[b].push((priority, i, a));
        }
    }
    let mut used = vec![false; hits.len() / 2];
    // A consistent pattern starts each disconnected span at the end
    // selected by the full model row number, even after clipping.
    let mut first = 0;
    for start in (0..hits.len()).step_by(2) {
        if hits[start].row != hits[first].row {
            first = start;
        }
        let mut entry = start;
        if mirror.is_some_and(|flip| (hits[start].row % 2 != 0) != flip) {
            let count = hits[first..].partition_point(|p| p.row == hits[start].row);
            entry = first + count - 1 - (start - first);
        }
        while !used[entry / 2] {
            used[entry / 2] = true;
            let exit = entry ^ 1;
            let Some(&(_, i, next)) = choices[exit]
                .iter()
                .filter(|(_, _, other)| {
                    !used[other / 2] && (mirror.is_none() || hits[*other].row >= hits[exit].row)
                })
                .min()
            else {
                break;
            };
            let arc = &arcs[i];
            let mut via = arc.via.clone();
            if exit != arc.a {
                via.reverse();
            }
            links[next] = Link {
                to: Some(exit),
                via: via.iter().rev().copied().collect(),
            };
            links[exit] = Link {
                to: Some(next),
                via,
            };
            entry = next;
        }
    }
    links
}

// Only the scan intersections change when an infill grid turns. Keep a
// few recent offset pairs per job, including separate top and sparse
// overlaps. Never use a bounding box or a rounded width as the key.
#[derive(Default)]
pub(crate) struct SpanCache(std::collections::VecDeque<SpanEntry>);

struct SpanEntry {
    source: Polygon,
    bead: f64,
    offsets: std::rc::Rc<Offsets>,
}

struct Offsets {
    outer: Region,
    inner: Region,
}

impl SpanCache {
    fn offsets(&mut self, poly: &Polygon, bead: f64) -> std::rc::Rc<Offsets> {
        let small = poly.interiors().is_empty() && poly.exterior().0.len() <= 128;
        if small && let Some(entry) = self.0.iter().find(|e| e.bead == bead && &e.source == poly) {
            return entry.offsets.clone();
        }
        let mut outer = walls::inset(&geo::MultiPolygon(vec![poly.clone()]), 0.05 * bead);
        crate::dimensions::clean_offset(&mut outer);
        let mut inner = walls::inset(&outer, 0.45 * bead);
        crate::dimensions::clean_offset(&mut inner);
        // FillRectilinear discards remnants smaller than one percent
        // of the squared inset. A tiny island can otherwise start a
        // full stroke on the surrounding free-end contour.
        let min_area = 0.01 * (0.5 * bead).powi(2);
        inner.0.retain(|p| p.unsigned_area() >= min_area);
        let offsets = std::rc::Rc::new(Offsets { outer, inner });
        if small {
            if self.0.len() == 8 {
                self.0.pop_front();
            }
            self.0.push_back(SpanEntry {
                source: poly.clone(),
                bead,
                offsets: offsets.clone(),
            });
        }
        offsets
    }
}

enum Rows<'a> {
    Face(Role),
    Sparse(Option<&'a Contour>),
    Zag(zag::Phase),
}

impl Paths {
    pub(in crate::toolpath) fn sparse_rows(
        &mut self,
        poly: &Polygon,
        grid: &Grid,
        limit: f64,
        contour: Option<&Contour>,
    ) -> Result<(), String> {
        self.span_rows(poly, grid, limit, Rows::Sparse(contour))
    }

    pub(in crate::toolpath) fn face_rows(
        &mut self,
        poly: &Polygon,
        grid: &Grid,
        role: Role,
        connect: bool,
    ) -> Result<(), String> {
        self.span_rows(
            poly,
            grid,
            if connect { 3. * grid.spacing } else { 0. },
            Rows::Face(role),
        )
    }

    // Unconnected monotonic lines still alternate direction.
    fn emit_free_rows(&mut self, hits: &[Hit], links: &[Link], role: Role) -> Result<(), String> {
        for (i, pair) in hits.chunks_exact(2).enumerate() {
            let start = 2 * i + usize::from(pair[0].row % 2 != 0);
            self.emit_chain(hits, links, role, start, &[])?;
        }
        Ok(())
    }

    fn span_rows(
        &mut self,
        poly: &Polygon,
        grid: &Grid,
        limit: f64,
        kind: Rows<'_>,
    ) -> Result<(), String> {
        let (role, zag, fitted) = match kind {
            Rows::Face(role) => (role, None, None),
            Rows::Sparse(contour) => (Role::Sparse, None, contour),
            Rows::Zag(phase) => (Role::Sparse, Some(phase), None),
        };
        let bead = grid.bead;
        let axes = grid.angle.to_radians().sin_cos();
        let rows = zag.map_or(i64::MIN..i64::MAX, |z| 0..z.rows);
        let budget = self.remaining.saturating_mul(2);
        // Preserve the straight sides of clipped pockets and zigzag
        // bands. The latter already follow the actual rounded bore.
        let (outer_region, inner_region, offsets);
        let (outer_contours, inner) = if let Some(Contour {
            mask,
            boundary: Some(boundary),
        }) = fitted
        {
            // Trace the same facets as the innermost adaptive wall, including
            // the half-pitch contour already computed for the turns.
            outer_region = walls::inset(&geo::MultiPolygon(vec![boundary.clone()]), 0.05 * bead);
            (&outer_region, mask)
        } else if zag.is_some() || role == Role::Ironing || poly.interiors().is_empty() {
            offsets = self.span_cache.offsets(poly, bead);
            (&offsets.outer, &offsets.inner)
        } else {
            inner_region = poly.buffer(-0.5 * bead);
            outer_region = poly.buffer(-0.05 * bead);
            (&outer_region, &inner_region)
        };
        let scan = |region: &Region| -> Result<Vec<Hit>, String> {
            let mut hits = vec![];
            for contour in region {
                grid.scan_range(contour, axes, &mut hits, budget, rows.clone())?;
            }
            if region.0.len() > 1 {
                hits.sort_by(|a, b| a.row.cmp(&b.row).then_with(|| b.along.total_cmp(&a.along)));
            }
            Ok(hits)
        };
        // A half-bead inset can split a region without interrupting
        // a straight stroke. Process all islands together so a shared
        // free-end interval is emitted once. Turns still need a single
        // contour and its own edge indices.
        let mut separate = false;
        if inner.0.len() > 1
            && matches!(kind, Rows::Face(Role::Top | Role::Bottom) | Rows::Sparse(_))
        {
            let mut hits = scan(inner)?;
            if hits.is_empty() {
                return Ok(());
            }
            if limit == 0. || hits[0].row == hits[hits.len() - 1].row {
                let outer = scan(outer_contours)?;
                merge_free_spans(&mut hits, &outer);
                for i in 0..hits.len() {
                    hits[i].point = free_end(&hits, i, &outer);
                }
                let links = vec![Link::default(); hits.len()];
                if role.is_solid() && limit == 0. {
                    return self.emit_free_rows(&hits, &links, role);
                }
                return self.emit_chains(&hits, &links, role);
            }
            // Independent islands can share the outer contour for free
            // ends if no row visits two spans. Turns remain local to
            // their island, and no free end can overlap a second span.
            separate = matches!(role, Role::Top | Role::Bottom)
                && hits
                    .chunks_exact(2)
                    .map(|pair| pair[0].row)
                    .is_sorted_by(|a, b| a < b);
        }
        let outer = if separate || inner.0.len() == 1 {
            scan(outer_contours)?
        } else {
            vec![]
        };
        for contour in inner {
            let mut hits = vec![];
            grid.scan_range(contour, axes, &mut hits, budget, rows.clone())?;
            // A shallow indentation can split a line on the turn inset
            // without interrupting the free-end contour. A bridge grazing
            // the pilot of a stepped hole can cross this inset in one
            // stroke. Keep the two spans if the actual hole interrupts it.
            if !outer.is_empty()
                && (role == Role::Ironing
                    || role == Role::Bridge && !poly.interiors().is_empty()
                    || limit == 0. && matches!(kind, Rows::Face(Role::Top | Role::Bottom)))
            {
                merge_free_spans(&mut hits, &outer);
            }
            let clipped = zag.map(|_| zag::prepare(contour, &mut hits, &outer));
            let mut arcs = if limit > 0. {
                contour_arcs(contour, &hits)
            } else {
                vec![]
            };
            if matches!(kind, Rows::Sparse(_)) {
                // Both directions around a ring cut by a single scan
                // lead back to the same point. Neither is a return.
                if !arcs.is_empty() && !contour.interiors().is_empty() {
                    let mut counts = vec![0; contour.interiors().len() + 1];
                    for h in &hits {
                        counts[h.ring] += 1;
                    }
                    arcs.retain(|a| counts[hits[a.a].ring] > 2);
                }
                straight_runs(&mut hits, &outer, &mut arcs);
            }
            let mut links = if role == Role::Ironing {
                ironing_links(&hits, arcs, limit)
            } else {
                zigzags(
                    arcs,
                    &hits,
                    limit,
                    zag.map(|z| z.mirror),
                    role.is_solid().then_some((grid.spacing, contour)),
                )
            };
            // A scan can hit the same corner twice after XY rounding.
            // Keep the row endpoint and omit the submicron turn stub.
            if role.is_solid() {
                let near = |p: Point2, q: Point2| {
                    (p[0] - q[0]).abs().max((p[1] - q[1]).abs()) < crate::toolpath::EXPORT_STEP
                };
                for (id, link) in links.iter_mut().enumerate() {
                    if let Some(other) = link.to {
                        link.via
                            .retain(|&p| !near(p, hits[id].point) && !near(p, hits[other].point));
                    }
                }
            }
            for (id, link) in links.iter().enumerate() {
                let keep_turn = clipped.as_ref().is_some_and(|c| {
                    c[id] && links[if id.is_multiple_of(2) { id - 1 } else { id + 1 }].free()
                });
                if link.free() && !outer.is_empty() && !keep_turn {
                    hits[id].point = free_end(&hits, id, &outer);
                }
            }
            if zag.is_some_and(|z| !z.locked) {
                close_gaps(poly, &hits, &mut links, stitch_limit(bead), &[], None)?;
            }
            if role.is_solid() && limit == 0. {
                self.emit_free_rows(&hits, &links, role)?;
            } else {
                self.emit_chains(&hits, &links, role)?;
            }
        }
        Ok(())
    }
}

// A sweep is a family of parallel lines with its own rotation and
// transverse displacement. A period contains one row from each family.
fn sweeps(
    pattern: Infill,
    z: f64,
    spacing: f64,
    bead: f64,
    surface: &crate::surface::Surface,
) -> (f64, Vec<(f64, f64)>) {
    let passes = match pattern {
        Infill::Rectilinear | Infill::Aligned => vec![(0., 0.)],
        Infill::LateralLattice => surface
            .lateral_lattice_angles
            .map(|angle| (90., z * angle.to_radians().tan()))
            .to_vec(),
        Infill::LateralHoneycomb => {
            // A vertical rib splits into two for the last third of each
            // cell. The next row of junctions is half a period across.
            let half = spacing * (2. / 3.);
            let phase =
                (z * surface.infill_overhang_angle.to_radians().tan() / half).rem_euclid(6.);
            let center = if phase < 3. { 0. } else { half };
            let t = phase % 3.;
            let passes = if t < 2. {
                vec![(90., center)]
            } else {
                let d = half * (t - 2.);
                vec![(90., center + d), (90., center - d)]
            };
            return (2. * half, passes);
        }
        Infill::Grid => vec![(0., 0.), (90., 0.)],
        Infill::Triangles => vec![(0., 0.), (60., 0.), (120., 0.)],
        Infill::Stars => vec![(0., 0.), (60., 0.), (120., spacing * 1.5)],
        Infill::Cubic => {
            let d = z * FRAC_1_SQRT_2;
            vec![(0., d), (60., -d), (120., d)]
        }
        Infill::QuarterCubic => {
            let period = 4. * spacing;
            let phase = |height: f64| {
                let t = (height * FRAC_1_SQRT_2).rem_euclid(period);
                t.min(period - t).clamp(0.5 * bead, 0.5 * (period - bead))
            };
            let (a, b) = (phase(z), phase(z + period));
            vec![(0., a), (0., -a), (90., b), (90., -b)]
        }
        _ => unreachable!("not a line pattern"),
    };
    (spacing * passes.len() as f64, passes)
}

// Keep the clipping contour and its matching stitch boundary together.
// Around a fitted bore, the nominal square corner cuts across the gap
// between two valid endpoints. Follow the actual Arachne wall there.
#[derive(Clone)]
pub(in crate::toolpath) struct Contour {
    pub mask: Region,
    pub boundary: Option<Polygon>,
}

impl Band {
    pub(in crate::toolpath) fn sparse_contours(
        &self,
        region: &Region,
        bead: f64,
        overlap: f64,
    ) -> std::borrow::Cow<'_, [Contour]> {
        use std::borrow::Cow;
        let section = &self.section;
        // Test identity, not just equal dimensions. Partial masks and
        // combined infill clearances belong only to the current pass.
        let shared = std::ptr::eq(region, &section.fill)
            || section
                .sparse_area
                .get()
                .is_some_and(|full| std::ptr::eq(region, full));
        let bores = crate::toolpath::corners::Bores::sparse(self);
        let contract = |source: &Polygon| {
            let mut contracted = walls::inset(&geo::MultiPolygon(vec![source.clone()]), 0.5 * bead);
            let mut boundary = None;
            if self.section.options.generator == walls::Generator::Arachne
                && !source.interiors().is_empty()
            {
                for poly in &mut contracted.0 {
                    if bores.fit(poly, overlap, 0.5 * bead) && boundary.is_none() {
                        let mut outer = source.clone();
                        if bores.fit(&mut outer, overlap, 0.) {
                            boundary = Some(outer);
                        }
                    }
                }
            }
            Contour {
                mask: contracted,
                boundary,
            }
        };
        let build = || region.iter().map(contract).collect();
        if shared {
            Cow::Borrowed(section.sparse_contours.get_or_init(build))
        } else {
            Cow::Owned(build())
        }
    }
}

impl Paths {
    pub(in crate::toolpath) fn crossed_rows(
        &mut self,
        region: &Region,
        pattern: Infill,
        angle: f64,
        spacing: f64,
        stitch: bool,
        layer: &Band,
    ) -> Result<(), String> {
        let bead = self.sparse_pitch;
        let z = layer.top + self.raft_lift;
        let (period, passes) = sweeps(pattern, z, spacing, bead, &self.surface);
        let limit = self.surface.anchor_max.resolve(bead);
        let anchor = self.surface.anchor.resolve(bead).min(limit);
        let contours = layer.sparse_contours(region, bead, self.surface.overlap);
        for (source, contour) in region.iter().zip(contours.iter()) {
            let contracted = &contour.mask;
            let area = if contracted.0.is_empty() {
                std::slice::from_ref(source)
            } else {
                &contracted.0
            };
            // The one-pitch margin is measured on the original
            // projection. A mitered inset changes that projection
            // differently at corners and at flat edges.
            let bounds = self.frames.sparse_bounds(layer, source);
            let center: Point2 = bounds.center().into();
            let grids: Vec<_> = passes
                .iter()
                .map(|&(delta, shift)| {
                    let rotation = angle + delta;
                    let (sin, cos) = rotation.to_radians().sin_cos();
                    let origin = [center[0] + sin * shift, center[1] - cos * shift];
                    let grid = Grid::model(origin, rotation, period, bead);
                    let mut lo = f64::INFINITY;
                    let mut hi = f64::NEG_INFINITY;
                    for p in &source.exterior().0 {
                        let across = (p.y - origin[1]) * cos - (p.x - origin[0]) * sin;
                        lo = lo.min(across);
                        hi = hi.max(across);
                    }
                    let first = ((lo + bead + 0.0001) / period).ceil() as i64;
                    let last = ((hi - bead - 0.0001) / period).floor() as i64;
                    (grid, (sin, cos), first..last + 1)
                })
                .collect();
            for poly in area {
                let mut hits = vec![];
                for (grid, axes, rows) in &grids {
                    grid.scan_range(
                        poly,
                        *axes,
                        &mut hits,
                        self.remaining.saturating_mul(2),
                        rows.clone(),
                    )?;
                }
                let clip_order =
                    pattern == Infill::Grid || passes.iter().any(|&(_, shift)| shift != 0.);
                // Without perimeter anchors Orca chains the rows before
                // stitching. Anchored grid rows keep their scan direction.
                // Only complete sections borrow the cached contour. The
                // support loop below a bridge trims the perimeter, so its
                // apparent center is not a full-grid tie.
                let whole = stitch && matches!(contours, std::borrow::Cow::Borrowed(_));
                let mut grid = (pattern == Infill::Grid && limit >= 0.05).then(|| {
                    let mut grid = GridEnds::new(hits.len(), whole);
                    if whole && hits.len() == 12 {
                        grid.diagonal = diagonal::Diagonal::new(self, layer, bounds, angle, period);
                    }
                    grid
                });
                let mut links = connect(
                    poly,
                    &hits,
                    limit,
                    anchor,
                    bead,
                    None,
                    ReturnOrder {
                        clip_order,
                        grid: grid.as_mut(),
                    },
                );
                if stitch {
                    close_gaps(
                        contour.boundary.as_ref().unwrap_or(source),
                        &hits,
                        &mut links,
                        stitch_limit(bead),
                        &[],
                        grid.as_ref(),
                    )?;
                }
                if let Some(grid) = grid.filter(|_| stitch) {
                    let reverse = (layer.index + self.raft_layers) % 2 == 1;
                    grid.emit(self, &hits, &links, reverse)?;
                } else {
                    self.emit_chains(&hits, &links, Role::Sparse)?;
                }
            }
        }
        Ok(())
    }
}

// In a repeating grid the shortest arc can leave many isolated
// spans. Try visiting nearly equal arcs in contour order in both
// directions and keep the ordering with the most complete returns.
struct Return {
    arc: Arc,
    length: f64,
    blocked: Option<(f64, f64, f64)>,
}

// Approximate the clipping sweep from the upper endpoint of each stroke.
// Full horizontal scanlines close after the sloped edges. A horizontal
// piece cut off at a hole is already available at its intersection.
fn clip_rank(hits: &[Hit], j: usize, straight: bool) -> (bool, i64, i64, bool, usize) {
    let nm = |value: f64| (value * 1e6).round() as i64;
    let [x, y] = hits[j].point.map(nm);
    let [u, v] = hits[j ^ 1].point.map(nm);
    let left = match y.cmp(&v) {
        std::cmp::Ordering::Greater => x,
        std::cmp::Ordering::Less => u,
        std::cmp::Ordering::Equal => x.min(u),
    };
    let horizontal = straight && y == v && hits[j].ring == hits[j ^ 1].ring;
    (horizontal, -y.max(v), left, x > u, j)
}

// For a single layer of returns beside the bore, pair split rows
// bottom-up at the hole and top-down at the exterior. Pair full rows
// from the outside in, starting at opposite ends above and below.
// Only break ties between equally long returns. The normal clearance,
// anchor limits and cycle checks still decide whether to join them.
fn row_priority(item: &Return, hits: &[Hit], center: f64) -> (u8, i64, bool) {
    let (a, b) = (item.arc.a, item.arc.b);
    let y = (hits[a].point[1] + hits[b].point[1]) * 0.5 - center;
    let level = (y * 1e6).round() as i64;
    if hits[a].ring != 0 {
        (0, level, false)
    } else if hits[a ^ 1].ring != 0 && hits[b ^ 1].ring != 0 {
        (1, -level, false)
    } else {
        let left = hits[a].point[1] > hits[b].point[1];
        (2, -level.abs(), (level > 0) != left)
    }
}

// Two parallel walls can offer equally long returns to the same grid
// row. For normal crossings the scan fixes both ends, so compare the
// clipped coordinates on the integer grid before falling back to
// contour order. Keep the usual tolerance for oblique intersections.
fn grid_return_length(item: &Return, hits: &[Hit]) -> f64 {
    let arc = &item.arc;
    if arc.via.is_empty() {
        let (p, q) = (hits[arc.a].point, hits[arc.b].point);
        let normal = |i: usize| {
            let (a, b) = (hits[i].point, hits[i ^ 1].point);
            let dot = (a[0] - b[0]) * (p[0] - q[0]) + (a[1] - b[1]) * (p[1] - q[1]);
            dot.abs() <= 1e-6 * length(a, b) * item.length
        };
        if normal(arc.a) && normal(arc.b) {
            let snap = |x: f64| (x * 1e6).round();
            return length(p.map(snap), q.map(snap)) * 1e-6;
        }
    }
    (item.length * 1e6).round() * 1e-6
}

// With a centered three-by-three grid, each side has two equally short
// returns competing for its middle row. Walking the perimeter in either
// direction leaves two separate chains. Start at the upper corner and
// alternate the winning end on successive sides so that corner stays free.
fn centered_grid_order(
    poly: &Polygon,
    hits: &[Hit],
    arcs: &[Return],
    join: f64,
    diagonal: Option<&diagonal::Diagonal>,
    lengths: &mut Option<[f64; 12]>,
) -> Option<Vec<usize>> {
    if hits.len() != 12 || arcs.len() != hits.len() || !poly.interiors().is_empty() {
        return None;
    }
    let ring = walls::rectangular_ring(poly.exterior())?;
    let top = (0..4).max_by(|&a, &b| {
        ring[a]
            .y
            .total_cmp(&ring[b].y)
            .then(ring[a].x.total_cmp(&ring[b].x))
    })?;
    let pitch = arcs[0].length;
    let margin = 0.5 * arcs[2].length;
    if 2. * margin <= pitch || 2. * margin >= join {
        return None;
    }
    for edge in 0..4 {
        let i = edge * 3;
        let [a, b, corner] = &arcs[i..i + 3] else {
            return None;
        };
        if !a.arc.via.is_empty()
            || !b.arc.via.is_empty()
            || corner.arc.via.len() != 1
            || [a, b, corner].iter().any(|r| {
                r.blocked.is_some()
                    || hits[r.arc.a].edge != edge
                    || hits[r.arc.a ^ 1].edge != (edge + 2) % 4
            })
            || (a.length - pitch).abs() > 0.000001
            || (b.length - pitch).abs() > 0.000001
            || (length(ring[edge].into(), hits[a.arc.a].point) - margin).abs() > 0.000001
            || (length(ring[edge + 1].into(), hits[corner.arc.a].point) - margin).abs() > 0.000001
        {
            return None;
        }
    }
    if let Some((order, measured)) = diagonal.and_then(|grid| grid.order(ring, top, hits, arcs)) {
        *lengths = Some(measured);
        return Some(order);
    }
    let mut order: Vec<_> = (0..arcs.len()).collect();
    order.sort_unstable_by_key(|&i| {
        let side = (i / 3 + 4 - top) % 4;
        match i % 3 {
            2 => (2, (side + 1) % 4),
            end => (usize::from(end == side % 2), side),
        }
    });
    Some(order)
}

fn order_returns(
    arcs: &[Return],
    hits: &[Hit],
    join: f64,
    anchor: f64,
    bead: f64,
    copies: Option<Copies<'_>>,
    clip_order: bool,
) -> Vec<usize> {
    let count = hits.len();
    // Prefer long returns between groups. Inside a group the second
    // pass visits endpoints in stroke order, trying the nearer side first.
    let neighbors = copies.map(|_| {
        let mut neighbors = vec![[usize::MAX; 2]; count];
        for (i, item) in arcs.iter().enumerate() {
            neighbors[item.arc.a][1] = i;
            neighbors[item.arc.b][0] = i;
        }
        for pair in &mut neighbors {
            if pair[0] == usize::MAX {
                continue;
            }
            pair.sort_by_key(|&i| (arcs[i].length * 1e6).round() as u64);
        }
        neighbors
    });
    let count_joins = |order: &[usize]| {
        let mut parents: Vec<_> = (0..count / 2).collect();
        let mut used = vec![false; count];
        let mut connected = 0;
        for &idx in order {
            let item = &arcs[idx];
            let (a, b) = (item.arc.a, item.arc.b);
            if used[a]
                || used[b]
                || item.blocked.is_some()
                || copies.is_some_and(|c| c.same_group(item.length))
            {
                continue;
            }
            let (x, y) = (root(&mut parents, a), root(&mut parents, b));
            if x == y {
                continue;
            }
            if item.length < join {
                parents[x] = y;
                connected += 1;
            } else if anchor == 0. {
                continue;
            }
            used[a] = true;
            used[b] = true;
        }
        if let Some(neighbors) = &neighbors {
            for (id, pair) in neighbors.iter().enumerate() {
                if used[id] || pair[0] == usize::MAX {
                    continue;
                }
                used[id] = anchor > 0.;
                for &i in pair {
                    let item = &arcs[i];
                    let other = if item.arc.a == id {
                        item.arc.b
                    } else {
                        item.arc.a
                    };
                    if used[other] || item.length > join || item.blocked.is_some() {
                        continue;
                    }
                    let (x, y) = (root(&mut parents, id), root(&mut parents, other));
                    if x != y {
                        parents[x] = y;
                        used[id] = true;
                        used[other] = true;
                        connected += 1;
                        break;
                    }
                }
            }
        }
        connected
    };
    let mut best: Vec<_> = (0..arcs.len()).collect();
    // When a sweep is split across a bore, use the receiving stroke
    // to break equal-cost ties. Walking from an arbitrary polygon
    // vertex instead pairs both sides with the same diagonal pass.
    let split = hits.iter().any(|h| h.ring != 0 && h.ring != INTERIOR);
    if let Some(center) = copies.and_then(|c| c.hatch_tie?.tight_rows) {
        best.sort_by_cached_key(|&i| {
            let item = &arcs[i];
            (
                (item.length * 1e6).round() as u64,
                row_priority(item, hits, center),
                clip_rank(hits, item.arc.a, false),
            )
        });
    } else if split && clip_order {
        // Phase-shifted sweeps and clipped curves can be emitted in a
        // different order by the polygon overlay. Recover the scan order
        // from the upper endpoint of each stroke, then from left to right.
        // On a regular run, start at exposed rows so a long chain does
        // not strand a single row at its far end.
        let nm = |value: f64| (value * 1e6).round() as i64;
        // If a fold returns to the bore and no stroke runs from one
        // exterior edge to another, break ties at the bore first. This
        // leaves both short outer returns available. Alternating the
        // two rings can force a detour around an entire side instead.
        let bore_first = copies.is_some_and(|c| c.hatch_tie.is_some())
            && !hits
                .chunks_exact(2)
                .any(|p| p[0].ring == 0 && p[1].ring == 0)
            && hits
                .chunks_exact(2)
                .any(|p| p[0].ring == 1 && p[1].ring == 1);
        best.sort_by_cached_key(|&i| {
            let item = &arcs[i];
            let j = item.arc.a;
            let d = nm(item.length);
            let middle = neighbors.as_ref().is_some_and(|edges| {
                hits[j].ring != hits[j ^ 1].ring
                    && [j, j ^ 1].iter().all(|&end| {
                        edges[end].iter().all(|&k| {
                            k != usize::MAX && arcs[k].blocked.is_none() && nm(arcs[k].length) == d
                        })
                    })
            });
            (
                d,
                middle,
                bore_first && hits[j].ring == 0,
                clip_rank(hits, j, copies.is_none()),
            )
        });
    } else if clip_order {
        best.sort_by_cached_key(|&i| {
            let len = grid_return_length(&arcs[i], hits);
            ((len * 1e9).round() as u64, i)
        });
    } else {
        best.sort_unstable_by_key(|&i| {
            let end = arcs[i].arc.b;
            let outer = hits[end].ring == 0;
            let rank = if split && copies.is_none() && outer {
                end
            } else {
                i
            };
            ((arcs[i].length * 1e6).round() as u64, !outer, rank)
        });
    }
    let mut joins = count_joins(&best);
    for reverse in [false, true] {
        if joins + 1 >= count / 2 {
            break;
        }
        let mut order: Vec<_> = (0..arcs.len()).collect();
        order.sort_unstable_by_key(|&i| {
            (
                (arcs[i].length * 2. / bead).round() as u64,
                if reverse { arcs.len() - i } else { i },
            )
        });
        let candidate = count_joins(&order);
        if candidate > joins {
            best = order;
            joins = candidate;
        }
    }
    best
}

// A perimeter return can turn either of its two chains. Once the
// returns are fixed, FillGrid permits only end-to-start stitches and
// reverses every chain together on alternate layers.
struct GridEnds {
    whole: bool,
    diagonal: Option<diagonal::Diagonal>,
    opposite: Vec<usize>,
    start: Vec<bool>,
}

impl GridEnds {
    fn new(count: usize, whole: bool) -> Self {
        Self {
            whole,
            diagonal: None,
            opposite: (0..count).map(|i| i ^ 1).collect(),
            start: (0..count).map(|i| i % 2 == 0).collect(),
        }
    }

    fn join(&mut self, a: usize, b: usize) {
        let (first, last) = (self.opposite[a], self.opposite[b]);
        self.opposite[first] = last;
        self.opposite[last] = first;
        self.start[first] = true;
        self.start[last] = false;
    }

    fn emit(
        &self,
        paths: &mut Paths,
        hits: &[Hit],
        links: &[Link],
        reverse: bool,
    ) -> Result<(), String> {
        // Only the entry of each directed chain is a travel candidate.
        let mut entries = RTree::bulk_load(
            links
                .iter()
                .enumerate()
                .filter(|(i, l)| l.to.is_none() && self.start[*i] != reverse)
                .map(|(i, l)| GeomWithData::new(l.via.last().copied().unwrap_or(hits[i].point), i))
                .collect(),
        );
        while let Some(entry) = entries.pop_nearest_neighbor(&paths.last) {
            paths.emit_chain(hits, links, Role::Sparse, entry.data, &[])?;
        }
        Ok(())
    }
}

struct ReturnOrder<'a> {
    clip_order: bool,
    grid: Option<&'a mut GridEnds>,
}

fn connect(
    poly: &Polygon,
    hits: &[Hit],
    limit: f64,
    anchor: f64,
    bead: f64,
    copies: Option<Copies<'_>>,
    ReturnOrder {
        clip_order,
        mut grid,
    }: ReturnOrder<'_>,
) -> Vec<Link> {
    let mut links = vec![Link::default(); hits.len()];
    if limit < 0.05 || hits.is_empty() {
        return links;
    }
    // If two facing anchors would touch, print one continuous return.
    let join = if anchor > 0.0001 {
        limit.max(2. * anchor + bead)
    } else {
        limit
    };
    let cores = copies.map_or_else(|| row_cores(hits, bead), |c| c.cores(bead));
    let mut parents: Vec<_> = (0..hits.len() / 2).collect();
    let mut arcs: Vec<_> = contour_arcs(poly, hits)
        .into_iter()
        .map(|arc| {
            let blocked = open_ends(&cores, hits[arc.a].point, &arc.via, hits[arc.b].point, bead);
            Return {
                length: arc.length(hits),
                blocked,
                arc,
            }
        })
        .collect();
    let by_clip = clip_order
        && (hits.iter().any(|h| h.ring != 0 && h.ring != INTERIOR)
            || grid.is_some() && !poly.exterior().is_convex());
    let mut measured = None;
    let order = grid
        .as_ref()
        .filter(|grid| grid.whole)
        .and_then(|grid| {
            centered_grid_order(
                poly,
                hits,
                &arcs,
                join,
                grid.diagonal.as_ref(),
                &mut measured,
            )
        })
        .unwrap_or_else(|| order_returns(&arcs, hits, join, anchor, bead, copies, by_clip));
    for index in order {
        let Return {
            arc,
            blocked,
            length,
        } = &mut arcs[index];
        let (a, b) = (arc.a, arc.b);
        let length = *length;
        if copies.is_some_and(|c| c.same_group(length)) || !links[a].free() || !links[b].free() {
            continue;
        }
        let (x, y) = (root(&mut parents, a), root(&mut parents, b));
        if x != y && blocked.is_none() && length < join {
            if let Some(ends) = &mut grid {
                ends.join(a, b);
            }
            parents[x] = y;
            links[b] = Link {
                to: Some(a),
                via: arc.via.iter().rev().copied().collect(),
            };
            links[a] = Link {
                to: Some(b),
                via: std::mem::take(&mut arc.via),
            };
        } else if anchor > 0. && blocked.is_none() && x != y {
            // Both anchors fit without meeting. Reserve this interval
            // before a longer arc can claim either endpoint.
            for id in [a, b] {
                links[id].via = arc.partial(hits, id, length - anchor);
            }
        }
    }
    if anchor > 0. || copies.is_some() {
        hook_ends(
            (&arcs, hits, measured.as_ref()),
            clip_order,
            &mut links,
            &mut parents,
            anchor,
            bead,
            copies.map(|c| (c, join)),
        );
    }
    links
}

// Connections form chains. A hook on a free endpoint should approach
// another chain along the boundary, even when the other side is longer.
fn hook_ends(
    (arcs, hits, measured): (&[Return], &[Hit], Option<&[f64; 12]>),
    clip_order: bool,
    links: &mut [Link],
    parents: &mut [usize],
    anchor: f64,
    bead: f64,
    copies: Option<(Copies<'_>, f64)>,
) {
    // Two entries per endpoint: clockwise (back to arc.a), then
    // counterclockwise (on to arc.b). Every hit starts and ends one arc.
    let mut neighbors = vec![[0, 0]; hits.len()];
    let mut free = Vec::with_capacity(arcs.len());
    for (i, item) in arcs.iter().enumerate() {
        neighbors[item.arc.a][1] = i;
        neighbors[item.arc.b][0] = i;
        let (a, b, _) = item
            .blocked
            .unwrap_or((item.length, item.length, item.length));
        free.push([b, a]);
    }
    // Reserving an edge for one hook shortens the opposite hook's
    // available run. Visit free ends in the same order used for ties.
    let mut ends = Vec::new();
    if clip_order && copies.is_none() && hits.iter().any(|h| h.ring != 0 && h.ring != INTERIOR) {
        ends.extend((0..hits.len()).filter(|&id| links[id].free() && hits[id].ring != INTERIOR));
        ends.sort_by_cached_key(|&j| clip_rank(hits, j, true));
    }
    let count = if ends.is_empty() {
        hits.len()
    } else {
        ends.len()
    };
    for i in 0..count {
        let id = ends.get(i).copied().unwrap_or(i);
        if hits[id].ring == INTERIOR || !links[id].free() {
            continue;
        }
        let group = root(parents, id);
        // For grouped infill, join free neighboring copies in stroke
        // order. Once a hook is taken that edge is no longer available.
        if let Some((_, join)) = copies {
            let mut candidates = neighbors[id];
            candidates.sort_by_key(|&i| (arcs[i].length * 1e6).round() as u64);
            for i in candidates {
                let item = &arcs[i];
                let arc = &item.arc;
                let other = if arc.a == id { arc.b } else { arc.a };
                if item.length > join || item.blocked.is_some() || !links[other].free() {
                    continue;
                }
                let second = root(parents, other);
                if group == second {
                    continue;
                }
                parents[group] = second;
                links[arc.a] = Link {
                    to: Some(arc.b),
                    via: arc.via.clone(),
                };
                links[arc.b] = Link {
                    to: Some(arc.a),
                    via: arc.via.iter().rev().copied().collect(),
                };
                break;
            }
            if links[id].to.is_some() || anchor == 0. {
                continue;
            }
        }
        // Match the bounded contour walk in FillBase. An endpoint
        // with a short hook is still open, a joined endpoint is not.
        let mut nearest = |side: usize| {
            let mut distance = 0.;
            let mut point = id;
            for _ in 0..64 {
                let index = neighbors[point][side];
                let item = &arcs[index];
                point = if side == 0 { item.arc.a } else { item.arc.b };
                if point == id {
                    break;
                }
                distance += measured.map_or(item.length, |lengths| lengths[index]);
                if links[point].to.is_none() && root(parents, point) != group {
                    return (distance, point);
                }
            }
            (f64::INFINITY, id)
        };
        let ((left, prev_tip), (right, next_tip)) = (nearest(0), nearest(1));
        let [a, b] = neighbors[id];
        let (l, r) = (free[a][0], free[b][1]);
        // Opposite tips on a symmetric ring are equidistant. Polygon
        // clipping can perturb the two walks by less than a nanometer.
        // When neither side leads to another tip, use the longer free edge.
        // With only two hits on the exterior and a horizontal approach,
        // a half-grid displacement also breaks the single-chain tie.
        let shifted_pair = arcs[a].arc.a == arcs[b].arc.b
            && copies.is_some_and(|(c, _)| {
                c.hatch_tie.is_some_and(|tie| tie.shifted()) && c.exit(id)[1].abs() < 1e-6
            });
        let side = if let Some(lengths) = measured {
            // Compare both walks in the same integer-coordinate frame
            // as the joins. A rounding tie can reverse the final hook.
            if left == right {
                usize::from(lengths[b] >= lengths[a])
            } else {
                usize::from(right < left)
            }
        } else if left + 1e-6 < right && l > 0.0001 {
            0
        } else if right + 1e-6 < left && r > 0.0001 {
            1
        } else if (copies.is_none() || shifted_pair)
            && prev_tip == id
            && next_tip == id
            && hits[id].ring == 0
            && (l - r).abs() <= 1e-6
            && hits[id ^ 1].ring != 0
        {
            // With a single chain and equal free edges on the exterior,
            // keep both hooks behind their contour crossings.
            0
        } else if (copies.is_none()
            || copies.is_some_and(|(c, _)| c.scan_order && hits[id].ring == 0))
            && prev_tip == next_tip
            && prev_tip != id
            && (left - right).abs() <= 1e-6
            && l.min(r) > 0.5 * bead + 0.0001
        {
            // At diametrically opposed tips both sides have room. Keep
            // them parallel on opposite faces, independent of winding.
            let prev = &arcs[a].arc;
            let next = &arcs[b].arc;
            let p = prev.via.last().copied().unwrap_or(hits[prev.a].point);
            let q = next.via.first().copied().unwrap_or(hits[next.b].point);
            let axis = usize::from((q[1] - p[1]).abs() > (q[0] - p[0]).abs());
            if let Some((rows, _)) = copies
                && let Some(tie) = rows.hatch_tie
            {
                tie.side(axis, q[axis] - p[axis], rows.exit(id))
                    .unwrap_or_else(|| usize::from(r + 1e-6 >= l))
            } else if let Some((rows, _)) = copies {
                // In a fold, prefer to leave the first stroke along
                // its tangent. Near a normal approach, less than a
                // quarter of the direction projects along the edge.
                // Keep the longer free edge in that case.
                let first = if hits[id].point[axis] > hits[prev_tip].point[axis] {
                    id
                } else {
                    prev_tip
                };
                let tangent = rows.exit(first);
                let d = tangent[axis];
                if d.abs() < 0.25 * tangent[0].hypot(tangent[1]) {
                    usize::from(r + 1e-6 >= l)
                } else {
                    usize::from((q[axis] - p[axis]) * d > 0.)
                }
            } else {
                usize::from(q[axis] < p[axis])
            }
        } else {
            usize::from(r + 1e-6 >= l)
        };
        let i = neighbors[id][side];
        let item = &arcs[i];
        let other = if side == 0 { item.arc.a } else { item.arc.b };
        let gap = copies.map_or(0.5 * bead, |(c, _)| {
            c.clearance(id, hits[other].point, bead)
        });
        let take = anchor.min(free[i][side]).min(item.length - gap);
        if take > 0.0001 {
            links[id].via = item
                .arc
                .partial_on_side(hits, side == 0, item.length - take);
            free[i][1 - side] = free[i][1 - side].min(item.length - take);
        }
    }
}

// Allow one nanometer of rounding at either end of an unquantized
// two-pitch gap, including quarter-cubic rows at their phase limit.
fn stitch_limit(bead: f64) -> f64 {
    2. * bead + 0.000002
}

// A final short stitch is independent of perimeter anchoring. Work on
// the actual tips (including one-ended anchors) and reject any shortcut
// through the boundary, another extrusion, or an earlier stitch.
fn close_gaps(
    source: &Polygon,
    hits: &[Hit],
    links: &mut [Link],
    max_gap: f64,
    paths: &[geo::LineString],
    grid: Option<&GridEnds>,
) -> Result<(), String> {
    let ends: Vec<_> = links
        .iter()
        .enumerate()
        .filter(|(_, l)| l.to.is_none())
        .map(|(i, l)| GeomWithData::new(l.via.last().copied().unwrap_or(hits[i].point), i))
        .collect();
    if ends.len() < 4 {
        return Ok(());
    }
    let mut parents: Vec<_> = (0..hits.len() / 2).collect();
    for (i, l) in links.iter().enumerate() {
        if let Some(j) = l.to.filter(|j| *j > i) {
            let (a, b) = (root(&mut parents, i), root(&mut parents, j));
            parents[a] = b;
        }
    }
    let mut first: Vec<Option<(usize, Point2)>> = vec![None; parents.len()];
    let mut trailing = vec![false; hits.len()];
    for end in &ends {
        let id = root(&mut parents, end.data);
        if let Some((i, [x, y])) = first[id] {
            let (dx, dy): (f64, f64) = (end.geom()[0] - x, end.geom()[1] - y);
            // Ties on diagonal strokes must not depend on translation.
            let forward = if dx.abs() + 1e-8 >= dy.abs() {
                dx >= 0.
            } else {
                dy >= 0.
            };
            trailing[if forward { end.data } else { i }] = true;
        } else {
            first[id] = Some((end.data, *end.geom()));
        }
    }
    let ends = RTree::bulk_load(ends);
    let mut candidates = vec![];
    for a in &ends {
        for b in ends.locate_within_distance(*a.geom(), max_gap * max_gap) {
            let (i, j) = (a.data, b.data);
            if i >= j
                || grid.is_some_and(|g| g.start[i] == g.start[j])
                || root(&mut parents, i) == root(&mut parents, j)
            {
                continue;
            }
            if candidates.len() >= 8 * hits.len() {
                return Err(super::LIMIT.into());
            }
            let d = length(*a.geom(), *b.geom());
            let left = if source.interiors().is_empty() || !paths.is_empty() {
                0
            } else {
                (a.geom()[0].min(b.geom()[0]) * 1e6).round() as i64
            };
            let key = (
                d > 0.0001,
                d > 0.0001 && (trailing[i] || trailing[j]),
                (d * 1e6).round() as u64,
                left,
                i,
                j,
            );
            candidates.push((key, *a.geom(), *b.geom()));
        }
    }
    if candidates.is_empty() {
        return Ok(());
    }
    candidates.sort_unstable_by_key(|v| v.0);
    let mut edges: Vec<_> = source
        .exterior()
        .lines()
        .chain(source.interiors().iter().flat_map(|r| r.lines()))
        .collect();
    for (i, l) in links.iter().enumerate() {
        if i.is_multiple_of(2) {
            if let Some(path) = paths.get(i / 2) {
                edges.extend(path.lines());
            } else {
                edges.push(Line::new(hits[i].point, hits[i + 1].point));
            }
        }
        if l.to.is_some_and(|j| j < i) {
            continue;
        }
        let mut prev = hits[i].point;
        for next in l.via.iter().copied().chain(l.to.map(|j| hits[j].point)) {
            edges.push(Line::new(prev, next));
            prev = next;
        }
    }
    let mut edges = RTree::bulk_load(edges);
    for ((_, _, _, _, i, j), a, b) in candidates {
        if links[i].to.is_some() || links[j].to.is_some() {
            continue;
        }
        let (x, y) = (root(&mut parents, i), root(&mut parents, j));
        if x == y {
            continue;
        }
        let dist = length(a, b);
        if dist > 0.0002 {
            let trim = 0.0001 / dist;
            let inner = Line::new(mix(a, b, trim), mix(b, a, trim));
            if edges
                .locate_in_envelope_intersecting(&inner.envelope())
                .any(|edge| edge.intersects(&inner))
            {
                continue;
            }
            edges.insert(Line::new(a, b));
        }
        parents[x] = y;
        let mut via = std::mem::take(&mut links[i].via);
        via.extend(links[j].via.iter().rev().copied());
        links[j] = Link {
            to: Some(i),
            via: via.iter().rev().copied().collect(),
        };
        links[i] = Link { to: Some(j), via };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oblique_entry_requires_uninterrupted_sloping_flanks() {
        let strip = |first: i64, left: f64, right: f64| {
            std::array::from_fn::<_, 8, _>(|i| {
                let edge = i % 2;
                let step = (i / 2) as i64;
                let row = first + step;
                let along = if edge == 0 {
                    4. + right * step as f64
                } else {
                    left * step as f64
                };
                Hit {
                    point: [along, row as f64],
                    row,
                    along,
                    ring: 0,
                    edge,
                    fraction: 0.,
                }
            })
        };
        let mut hits = strip(0, 0.8, 0.75);
        assert_eq!(oblique_entry(&hits[..6], 1., false), Some(true));
        assert_eq!(
            oblique_entry(&strip(1, 0.8, 0.75)[..6], 1., false),
            Some(false)
        );
        assert_eq!(
            oblique_entry(&strip(0, -0.8, -0.75)[..6], 1., false),
            Some(false)
        );
        assert_eq!(oblique_entry(&hits, 1., false), None);
        for (left, right) in [(0.8, 0.), (0.5, 0.4), (-0.8, 0.75)] {
            assert_eq!(oblique_entry(&strip(0, left, right)[..6], 1., false), None);
        }
        assert_eq!(
            oblique_entry(&strip(0, 0.25, 0.4)[..6], 1., true),
            Some(true)
        );
        assert_eq!(
            oblique_entry(&strip(0, -0.4, -0.25)[..6], 1., true),
            Some(false)
        );
        assert_eq!(oblique_entry(&strip(0, 0.4, 0.25)[..6], 1., true), None);
        hits[5].edge += 1;
        assert_eq!(oblique_entry(&hits[..6], 1., false), None);
        hits[5].edge -= 1;
        hits[2].ring += 1;
        assert_eq!(oblique_entry(&hits[..6], 1., false), None);
    }

    #[test]
    fn span_offsets_require_the_same_outline_and_pitch() {
        use std::rc::Rc;
        let mut cache = SpanCache::default();
        let poly = geo::Rect::new((0., 0.), (5., 4.)).to_polygon();
        let first = cache.offsets(&poly, 0.4);
        let mut cut = poly.clone();
        cut.exterior_mut(|ring| ring.0[1].x -= 0.5);
        let changed = cache.offsets(&cut, 0.4);
        assert_ne!(first.outer, changed.outer);
        assert_ne!(first.inner, changed.inner);
        let narrower = cache.offsets(&poly, 0.39);
        assert_ne!(first.inner, narrower.inner);
        assert!(Rc::ptr_eq(&first, &cache.offsets(&poly.clone(), 0.4)));
        for i in 0..10 {
            cache.offsets(&poly, 0.41 + 0.01 * i as f64);
        }
        let rebuilt = cache.offsets(&poly, 0.4);
        assert!(!Rc::ptr_eq(&first, &rebuilt));
        assert_eq!(first.outer, rebuilt.outer);
        assert_eq!(first.inner, rebuilt.inner);
    }

    #[test]
    fn joining_shallow_cuts_preserves_other_voids_and_adjacent_turns() {
        let hit = |row: i64, along| Hit {
            point: [along, row as f64],
            row,
            along,
            ring: 0,
            edge: 0,
            fraction: 0.,
        };
        // One row grazes two corners and crosses a third opening.
        let mut hits = Vec::from([9., 8., 7., 6., 4., 3., 2., 1.].map(|x| hit(0, x)));
        hits.extend([hit(1, 9.), hit(1, 1.)]);
        let outer = [
            hit(0, 9.5),
            hit(0, 5.5),
            hit(0, 4.5),
            hit(0, 0.5),
            hit(1, 9.5),
            hit(1, 0.5),
        ];
        let mut arcs = [(8, 0), (1, 2), (3, 4), (5, 6), (7, 9)]
            .map(|(a, b)| Arc { a, b, via: vec![] })
            .into_iter()
            .collect();
        straight_runs(&mut hits, &outer, &mut arcs);
        assert_eq!(
            hits.iter().map(|h| h.along).collect::<Vec<_>>(),
            [9., 6., 4., 1., 9., 1.]
        );
        assert_eq!(
            arcs.iter().map(|a| (a.a, a.b)).collect::<Vec<_>>(),
            [(4, 0), (1, 2), (3, 5)]
        );
    }

    #[test]
    fn curved_returns_have_a_stable_origin_after_overlay() {
        let mut points = vec![
            [0., -2.],
            [2., -1.],
            [2., 1.],
            [0., 2.],
            [-2., 1.],
            [-2., -1.],
        ];
        for offset in 0..6 {
            let poly = Polygon::new(geo::LineString::from(points.clone()), vec![]);
            let hits = [0, 2, 4].map(|i| {
                let edge = (i + 6 - offset) % 6;
                Hit {
                    point: points[edge],
                    row: 0,
                    along: 0.,
                    ring: 0,
                    edge,
                    fraction: 0.,
                }
            });
            let arcs = contour_arcs(&poly, &hits);
            assert_eq!(arcs.iter().map(|arc| arc.a).collect::<Vec<_>>(), [0, 1, 2]);
            points.rotate_left(1);
        }
    }

    #[test]
    fn hooks_prefer_the_nearest_other_chain_and_share_the_remaining_edge() {
        // Two vertical spans. Each tip has a long path to the opposite
        // end of its own span and a shorter edge to the other span.
        let hits = [[0., 0.], [0., 3.], [1.5, 0.], [1.5, 3.]].map(|point| Hit {
            point,
            row: 0,
            along: 0.,
            ring: 0,
            edge: 0,
            fraction: 0.,
        });
        let arcs = [(0, 2), (2, 3), (3, 1), (1, 0)].map(|(a, b)| Return {
            arc: Arc { a, b, via: vec![] },
            length: length(hits[a].point, hits[b].point),
            blocked: None,
        });
        let mut links = vec![Link::default(); 4];
        hook_ends(
            (&arcs, &hits, None),
            false,
            &mut links,
            &mut [0, 1],
            1.,
            0.4,
            None,
        );
        for (i, y) in [0., 3.].into_iter().enumerate() {
            assert_eq!(links[i].via, vec![[1., y]]);
            assert_eq!(links[i + 2].via, links[i].via);
        }
    }
}
