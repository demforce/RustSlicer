//! Decide which internal solids need bridge flow. Keep this mask separate
//! from the sparse raster: a rejected bridge still needs ordinary solid fill.
use super::{Band, EPS, Move, Point2, Process, Region, Role, Section, Surface};
use crate::{job::bead_pitch, surface::BridgeFilter, walls::inset};
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, Contains, InteriorPoint, Intersects, MultiPolygon,
    Point,
};
use rstar::{AABB, RTree, primitives::GeomWithData};
use std::{borrow::Cow, rc::Rc};

mod clearance;
pub(crate) use clearance::Clearance;
mod pockets;
pub(super) use pockets::{SupportRows, anchor_pockets};

impl Band {
    pub(crate) fn bridge_footprint(&self, area: &Region, overlap: f64) -> Region {
        self.section.expand(area, overlap, None).into_owned()
    }

    pub(crate) fn repeat_patch(&self, first: &Region, width: f64, overlap: f64) -> Region {
        // Orca measures the available space on the post-overlap surfaces.
        // On a thin frame, the two wall overlaps can make the difference
        // between a usable second bridge and a rejected narrow strip.
        let s = &self.section;
        let fill = s.expand(&s.fill, overlap, None);
        let open = |area: &Region| inset(&inset(area, width), -width);
        let mut bridge = open(&fill.intersection(first));
        if bridge.0.is_empty() {
            return bridge;
        }
        let solid = open(&fill.difference(first));
        let mut gaps = fill.difference(&bridge).difference(&solid);
        if !gaps.0.is_empty() {
            // Recover narrow leftovers sharing at least half a line
            // with the bridge, without absorbing disconnected islands.
            let probe = 0.0002;
            let contact = areas(&gaps, &gaps.intersection(&inset(&bridge, -probe)));
            let mut contact = contact.into_iter();
            gaps.0
                .retain(|_| contact.next().is_some_and(|a| a > 0.5 * width * probe));
            if !gaps.0.is_empty() {
                bridge = bridge.union(&gaps);
            }
        }
        bridge.intersection(&s.fill)
    }

    pub(super) fn fit_bridge_bores(&self, area: &mut Cow<'_, Region>, overlap: f64) -> bool {
        if self.section.options.generator != crate::walls::Generator::Arachne
            || !area.iter().any(|poly| !poly.interiors().is_empty())
        {
            return false;
        }
        let bores = super::corners::Bores::new(self);
        let mut fitted = false;
        for poly in area.to_mut() {
            fitted |= bores.fit(poly, overlap, 0.);
        }
        fitted
    }

    pub(super) fn bridge_anchor(
        &self,
        next: &Self,
        plan: &Region,
        region: &Region,
        surface: Surface,
        extra: Option<&super::extra::Extra>,
        bottom: bool,
    ) -> Region {
        let s = &self.section;
        // Only the part of the bridge rim over a perimeter
        // needs an anchor. An interior patch needs no loop.
        let pitch = surface
            .internal_width
            .map_or(s.pitch, |width| bead_pitch(width, self.thickness));
        let all = s.expand(&s.fill, surface.overlap, extra);
        let rim = all.difference(&inset(&all, pitch));
        let patch = if bottom && !next.section.fill.difference(s.outline()).0.is_empty() {
            // A bottom bridge lands on this perimeter as well.
            s.expand(&plan.intersection(region), surface.overlap, extra)
                .into_owned()
        } else {
            next.section
                .expand(plan, surface.overlap, None)
                .into_owned()
        };
        let edge = patch.difference(&inset(&patch, pitch));
        rim.intersection(&edge)
    }

    /// A step may be completely covered by the walls. Project the
    /// adjacent layer's actual infill boundary to find the portion that
    /// still needs solid backing. Filter slight slopes below 0.65 pitch.
    pub(super) fn backed_shell(
        &self,
        adjacent: &Section,
        fill: &Region,
        surface: Surface,
    ) -> Region {
        let pitch = surface.internal_width.map_or(self.section.pitch, |width| {
            bead_pitch(width, self.thickness)
        });
        let inner = adjacent.expand(&adjacent.fill, surface.overlap, None);
        // Orca compares fill_expolygons on both layers, including
        // their wall overlap. Testing the bare current footprint against
        // the expanded neighbor can erase a printable sloping rim.
        let outer = self.section.expand(fill, surface.overlap, None);
        let projection = outer.difference(&*inner);
        let radius = 0.5 * 0.65 * 1.05 * pitch;
        if projection.0.is_empty() {
            return projection;
        }
        let core = inset(&projection, radius);
        inset(&core, -radius - 0.2 * 1.05 * pitch).intersection(fill)
    }

    /// Reserve the lower walls beside an opening up to the penultimate
    /// bottom shell. Other bodies on the same layer keep their sparse fill.
    pub(super) fn project_bottom(
        &self,
        other: &Self,
        fill: &Region,
        inside: Region,
        surface: Surface,
        p: Process,
        nominal: f64,
    ) -> Region {
        let lower = &other.section;
        let exposed = fill.difference(lower.outline());
        let current = &self.section;
        let distance = self.index - other.index;
        let depth = (self.top - self.thickness) - (other.top - other.thickness);
        let pitch = surface
            .internal_width
            .map_or(current.pitch, |w| bead_pitch(w, self.thickness));
        let projects = distance < p.bottom || depth + EPS < surface.bottom.thickness;
        if exposed.0.is_empty() {
            return if projects && p.walls > 1 {
                inside.difference(&self.backed_shell(lower, fill, surface))
            } else {
                inside
            };
        }
        let (projection, margin) = if projects {
            let opening = lower.expand(&lower.fill, surface.overlap, None);
            let mut projected = fill.difference(&*opening);
            projected
                .0
                .retain(|component| component.intersects(&exposed));
            (projected, 0.)
        } else {
            // At the last shell only the exposed footprint remains, plus
            // face expansion and an outer-wall anchor for a single shell.
            let anchor = if distance == 1 {
                current.pitch + current.options.outer_width.unwrap_or(nominal) - nominal
            } else {
                0.
            };
            (exposed, 0.05 * pitch + anchor)
        };
        // Vertical shells overlap sparse material by 20% of the clearance.
        inside.difference(&inset(&projection, -(margin + 0.2 * 1.05 * pitch)))
    }
}

// For a complete roof we can decide one layer early, so only the relevant
// islands get anchor rings. For a changing shell wait for its solid mask.
#[derive(Clone)]
pub(crate) enum Below {
    Selected {
        plan: Region,
        uncombined: Option<Rc<[Move]>>,
    },
    Sparse(Region),
}

// Attribute each clipped piece to its parent, including disconnected
// fragments within one island. A hole must not claim an island inside it.
fn areas(components: &Region, clipped: &Region) -> Vec<f64> {
    if components.0.len() == 1 {
        return vec![clipped.unsigned_area()];
    }
    let index = RTree::bulk_load(
        clipped
            .iter()
            .filter_map(|piece| {
                let p = piece.interior_point()?;
                Some(GeomWithData::new([p.x(), p.y()], piece.unsigned_area()))
            })
            .collect(),
    );
    components
        .iter()
        .map(|poly| {
            let Some(bounds) = poly.bounding_rect() else {
                return 0.;
            };
            let bbox = AABB::from_corners(bounds.min().into(), bounds.max().into());
            index
                .locate_in_envelope(&bbox)
                .filter(|item| poly.contains(&Point::from(*item.geom())))
                .map(|item| item.data)
                .sum()
        })
        .collect()
}

// An inward offset of the entire sparse region cannot survive if its
// projection in any direction is shorter than twice the margin. Test
// across a long edge to catch rotated ribs. Include every island, and
// leave near-threshold decisions to the normal offset algorithm.
fn too_narrow(region: &Region, margin: f64) -> bool {
    let Some(poly) = region.0.first() else {
        return true;
    };
    let mut longest = 0.;
    let mut axis = geo::Coord { x: 0., y: 0. };
    for line in poly.exterior().lines() {
        let v = line.delta();
        let d = v.x * v.x + v.y * v.y;
        if d > longest {
            longest = d;
            axis = v;
        }
    }
    if longest == 0. {
        return false;
    }
    let origin = poly.exterior().0[0];
    let limit = (2. * margin - EPS) * longest.sqrt();
    let (mut low, mut high) = (0_f64, 0_f64);
    for p in region.iter().flat_map(|p| p.exterior().coords()) {
        let v = *p - origin;
        let projection = axis.x * v.y - axis.y * v.x;
        low = low.min(projection);
        high = high.max(projection);
        if high - low >= limit {
            return false;
        }
    }
    true
}

pub(super) fn select(
    lower: &Section,
    sparse: &Region,
    expanded: &Region,
    target: &Region,
    next: &Band,
    surface: Surface,
    clearance: &Clearance,
) -> Region {
    if sparse.0.is_empty() || target.0.is_empty() {
        return Region::empty();
    }
    let mode = surface.bridge.filter;
    let pitch = surface.internal_width.map_or(next.section.pitch, |width| {
        bead_pitch(width, next.thickness)
    });
    let margin = pitch
        * if mode == BridgeFilter::Standard {
            3.
        } else {
            1.
        };
    let mut unsupported = if sparse == &lower.fill {
        if too_narrow(expanded, margin) {
            return Region::empty();
        }
        inset(expanded, margin)
    } else {
        let all = lower.expand(&lower.fill, surface.overlap, None);
        let solids = inset(&all.difference(expanded), pitch);
        inset(&all, margin).difference(&inset(&solids, -pitch - margin))
    };
    if unsupported.0.is_empty() {
        return Region::empty();
    }
    if sparse != target || sparse != &lower.fill {
        // A thin lower shell can have already used the adjoining
        // sparse area for bottom fill. Let a fitted line reach across
        // that boundary when filtering is disabled.
        unsupported = if mode == BridgeFilter::None
            && sparse != &lower.fill
            && surface.detect_narrow
            && inset(target, 0.5 * pitch).0.is_empty()
        {
            unsupported.intersection(&inset(target, -pitch))
        } else {
            unsupported.intersection(target)
        };
        if unsupported.0.is_empty() {
            return Region::empty();
        }
    }

    // Orca reserves room using the round bridge flow even when the
    // generated lines use the flat cross section. The 1.5-pitch expansion
    // before erosion can join adjacent patches on opposite sides of a rib.
    let mut round = surface;
    round.bridge.thick = true;
    let nozzle = next.section.options.nozzle;
    let spacing = round
        .bridge_bead(true, nozzle, nozzle, next.thickness)
        .spacing;
    let pockets = if sparse == &lower.fill {
        clearance.shared.as_ref().unwrap_or(expanded)
    } else {
        expanded
    };
    let available = clearance.available(next, pockets);
    // A mitered rectangular pocket keeps its four corners. Rounded
    // corners here change the bridge grid and create tiny disconnected
    // strokes where the overlap reaches the perimeter of a wider color.
    let deep = if !clearance.painted_roof.is_empty()
        && let [poly] = available.0.as_slice()
        && crate::walls::box_bounds(poly.exterior()).is_some()
    {
        inset(&available, -1.5 * spacing)
    } else {
        available.buffer(1.5 * spacing)
    };
    let mut room = inset(&deep, 4.5 * spacing);
    // Expanding a filleted seat by more than its radius loses the
    // tangencies. A subsequent mitered inset then tests a square corner.
    // Also test the net clearance on the original sparse pocket, after
    // removing any solids and bridges within reach of the round bead.
    if !lower.spans.is_empty()
        && lower.options.generator == crate::walls::Generator::Arachne
        && sparse != &lower.fill
    {
        let direct = inset(&available, 3. * spacing);
        if !direct.0.is_empty() {
            room = room.union(&direct);
        }
    }
    if room.0.is_empty() {
        return Region::empty();
    }

    let mut viable = if mode == BridgeFilter::None {
        target.clone()
    } else {
        let uncovered = areas(target, &unsupported);
        MultiPolygon(
            target
                .iter()
                .zip(uncovered)
                .filter(|(poly, area)| {
                    *area > 0.
                        && (*area > 9. * pitch * pitch || *area + EPS >= poly.unsigned_area())
                })
                .map(|(poly, _)| poly.clone())
                .collect(),
        )
    };
    if viable.0.is_empty() {
        return viable;
    }
    if target != sparse || mode == BridgeFilter::None && viable.0.len() > 1 {
        // Reach one bridge spacing into the surrounding sparse fill.
        // Unfiltered candidates can also grow beyond the solid surface.
        let candidate = if mode == BridgeFilter::None {
            inset(&unsupported, -4. * pitch)
        } else {
            viable
        };
        viable = inset(&candidate, -spacing)
            .intersection(&deep)
            .intersection(&next.section.fill);
    }
    if next.extra_solid && viable != *target {
        viable = viable.intersection(target);
        // Small wedges at the round offset of an outside corner cannot
        // accommodate a separate solid line. Keep them in the bridge.
        let mut gaps = target.difference(&viable);
        let previous = gaps.0.len();
        gaps.0
            .retain(|poly| poly.unsigned_area() > pitch * pitch || !poly.intersects(&viable));
        if gaps.0.len() != previous {
            viable = target.difference(&gaps);
        }
    }
    retain_covered(&mut viable, &room);
    viable
}

pub(super) fn retain_covered(parts: &mut Region, mask: &Region) {
    let coverage = areas(parts, &mask.intersection(parts));
    let mut coverage = coverage.into_iter();
    parts
        .0
        .retain(|_| coverage.next().is_some_and(|area| area > 0.));
}

// The window includes one more layer than the requested top shell. Look
// for a newly exposed ledge entering the shell at the next layer. Faces
// exposed on that very layer get top-surface treatment, never a bridge.
pub(super) fn roof<'a>(
    next: &'a Band,
    later: impl Iterator<Item = &'a Band> + Clone,
    count: usize,
    process: Process,
    surface: Surface,
) -> Option<Cow<'a, Region>> {
    let Some(zones) = next.shells.as_ref().filter(|z| !z.parts.is_empty()) else {
        let (process, surface) = next.shell_profile(process, surface);
        return region_roof(next, later, count, process, surface);
    };
    let mut target = Region::empty();
    for (spec, area) in &zones.parts {
        let (p, s) = spec.apply(process, surface);
        if let Some(roof) = region_roof(next, later.clone(), count, p, s) {
            let patch = roof.intersection(area);
            target = if target.0.is_empty() {
                patch
            } else {
                target.union(&patch)
            };
        }
    }
    super::discard_roundoff(&mut target);
    if target.0.is_empty() {
        return None;
    }
    if next.section.fill.difference(&target).0.is_empty() {
        return Some(Cow::Borrowed(&next.section.fill));
    }
    Some(Cow::Owned(target))
}

fn region_roof<'a>(
    next: &'a Band,
    later: impl Iterator<Item = &'a Band> + Clone,
    count: usize,
    process: Process,
    surface: Surface,
) -> Option<Cow<'a, Region>> {
    let normal = shell_roof(next, later.clone(), count, process, surface);
    let Some(insert) = next.local_insert.as_deref() else {
        return normal;
    };
    if next.extra_solid || process.top > 0 && next.index + 1 >= count {
        return normal;
    }
    // A scheduled patch can require a landing loop even when the
    // ordinary top shell is disabled. Preserve exposed top faces.
    let mut patch = insert.intersection(&next.section.fill);
    if process.top > 0
        && let Some(upper) = later.clone().find(|b| b.index == next.index + 1)
        && !Rc::ptr_eq(&next.section, &upper.section)
    {
        patch = patch.intersection(upper.section.outline());
    }
    if patch.0.is_empty() {
        return normal;
    }
    Some(Cow::Owned(if let Some(mask) = normal {
        mask.union(&patch)
    } else {
        patch
    }))
}

fn shell_roof<'a>(
    next: &'a Band,
    later: impl Iterator<Item = &'a Band> + Clone,
    count: usize,
    process: Process,
    surface: Surface,
) -> Option<Cow<'a, Region>> {
    let s = &next.section;
    // Without a top shell even the last exposed layer can be an
    // inserted internal bridge. There is no top face to subtract.
    if process.top == 0 {
        return (next.extra_solid && !s.fill.0.is_empty()).then_some(Cow::Borrowed(&s.fill));
    }
    if next.index + 1 >= count {
        return None;
    }
    let top = process.top;
    let mut full = next.extra_solid || next.index + top >= count;
    let mut exposed = None;
    let mut limit = None;
    let mut previous = s;
    for b in later.clone().filter(|b| b.index > next.index) {
        if b.index == count - 1 && b.top - next.top + EPS < surface.top.thickness {
            full = true;
        }
        let before = std::mem::replace(&mut previous, &b.section);
        if Rc::ptr_eq(&b.section, s) || Rc::ptr_eq(&b.section, before) {
            continue;
        }
        if b.index == next.index + 1 {
            limit = Some(&b.section);
        } else if b.index == next.index + top
            || (b.top - b.thickness - next.top + EPS < surface.top.thickness
                && b.top - b.thickness - next.top + next.thickness + EPS >= surface.top.thickness)
        {
            exposed = Some((before, b.section.outline()));
        }
    }
    let mut target = if full {
        Cow::Borrowed(&s.fill)
    } else if surface.vertical_shell != crate::surface::VerticalShell::All {
        exposed?;
        Cow::Owned(super::shells::horizontal(
            next, later, surface, process, true,
        ))
    } else {
        // An unchanged step at the far end of the window is already
        // inside the shell. Only seed the part newly revealed there.
        let (before, above) = exposed?;
        let mut visible = s.fill.difference(above);
        if !Rc::ptr_eq(before, s) {
            visible = visible.intersection(before.outline());
        }
        if visible.0.is_empty() {
            return None;
        }
        // The first solid accounts for the projected top face (5%)
        // and the small overlap of the regularized vertical shell.
        let pitch = surface
            .internal_width
            .map_or(s.pitch, |w| bead_pitch(w, next.thickness));
        let overlap = (0.05 + 0.2 * 1.05) * pitch;
        Cow::Owned(inset(&visible, -overlap).intersection(&s.fill))
    };
    if let Some(upper) = limit {
        target = if next.extra_solid && surface.top.density > 0. {
            let nominal = s.pitch - bead_pitch(0., next.thickness);
            let face = next.expand_top(upper, None, surface, nominal, process, None);
            Cow::Owned(target.difference(&face))
        } else {
            Cow::Owned(target.intersection(upper.outline()))
        };
    }
    (!target.0.is_empty()).then_some(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{Rect, Rotate};

    #[test]
    fn bridge_margin_rejects_only_provably_narrow_spans() {
        let strip = |width: f64, angle: f64| {
            let rect = Rect::new((0., 0.), (20., width)).to_polygon();
            MultiPolygon(vec![rect.rotate_around_centroid(angle)])
        };
        for angle in [0., 5., 30., 45., 89., 90., 135.] {
            let thin = strip(1.9, angle);
            assert!(too_narrow(&thin, 1.));
            assert!(inset(&thin, 1.).0.is_empty());
            assert!(!too_narrow(&thin, 0.3));
            assert!(!too_narrow(&strip(2. - EPS * 0.5, angle), 1.));
            assert!(!too_narrow(&strip(2.1, angle), 1.));
        }
    }

    #[test]
    fn bridge_margin_includes_islands_beyond_the_first_strip() {
        let mut area = MultiPolygon(vec![Rect::new((0., 0.), (20., 1.)).to_polygon()]);
        area.0.push(Rect::new((25., 0.), (35., 6.)).to_polygon());
        assert!(!too_narrow(&area, 1.));
        assert!(!inset(&area, 1.).0.is_empty());
    }
}
