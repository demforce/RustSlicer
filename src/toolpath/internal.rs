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
pub(super) use pockets::anchor_pockets;

impl Band {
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
        let projection = fill.difference(&*inner);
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
        let projects = distance < usize::from(p.bottom) || depth + EPS < surface.bottom.thickness;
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
    let deep = clearance.available(next, expanded).buffer(1.5 * spacing);
    let room = inset(&deep, 4.5 * spacing);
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
    let clearance = areas(&viable, &room.intersection(&viable));
    MultiPolygon(
        viable
            .0
            .into_iter()
            .zip(clearance)
            .filter_map(|(poly, area)| (area > 0.).then_some(poly))
            .collect(),
    )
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
    let s = &next.section;
    // Without a top shell even the last exposed layer can be an
    // inserted internal bridge. There is no top face to subtract.
    if process.top == 0 {
        return (next.extra_solid && !s.fill.0.is_empty()).then_some(Cow::Borrowed(&s.fill));
    }
    if next.index + 1 >= count {
        return None;
    }
    let top = usize::from(process.top);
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
            let face = next.expand_top(upper, None, surface, nominal, process);
            Cow::Owned(target.difference(&face))
        } else {
            Cow::Owned(target.intersection(upper.outline()))
        };
    }
    (!target.0.is_empty()).then_some(target)
}
