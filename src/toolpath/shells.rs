//! Propagate exposed surfaces through the existing layer window. For
//! horizontal shell modes a perimeter can block a projection before
//! it reaches the target layer. Growth is local to the recipient layer.
use super::{Band, EPS, Process, Region, Section, Surface};
use crate::{
    surface::VerticalShell,
    walls::{self, inset},
};
use geo::{BooleanOps, Intersects};
use std::rc::Rc;

// Exact opening of rectangular strips avoids repeated buffer and
// difference operations on the most common single sloping wall.
fn narrow_parts(region: &Region, radius: f64) -> Region {
    if let [piece] = region.0.as_slice()
        && piece.interiors().is_empty()
        && let Some(bounds) = walls::box_bounds(piece.exterior())
    {
        return if bounds.width().min(bounds.height()) <= 2. * radius + EPS {
            region.clone()
        } else {
            Region::empty()
        };
    }
    region.difference(&inset(&inset(region, radius), -radius - 1e-5))
}

struct Filter {
    margin: Option<f64>,
    growth: f64,
}

impl Filter {
    fn growth(mode: VerticalShell) -> f64 {
        if mode == VerticalShell::None { 1. } else { 3. }
    }

    fn new(surface: Surface, density: u8) -> Self {
        let margin = match (density, surface.vertical_shell) {
            (0, _) => Some(1.),
            (_, VerticalShell::None) => Some(0.5),
            (_, VerticalShell::Critical) => Some(0.2),
            _ => None,
        };
        Self {
            margin,
            growth: Self::growth(surface.vertical_shell),
        }
    }

    fn project(
        &self,
        source: &Band,
        path: &[&Band],
        mut patch: Region,
        surface: Surface,
    ) -> Region {
        // The hull is intersected with internal infill at every step for
        // Critical, None and hollow parts. Moderate may cross empty layers.
        // Keep the original shadow unless a narrow portion was trimmed.
        let width = |b: &Band| b.section.pitch - crate::job::bead_pitch(0., b.thickness);
        let target = path[0];
        let path = if self.margin.is_none() {
            &path[..1]
        } else {
            path
        };
        let mut previous = None;
        for &layer in path.iter().rev() {
            let section = &layer.section;
            if previous.is_some_and(|p| Rc::ptr_eq(section, p)) && layer.index != target.index {
                continue;
            }
            previous = Some(section);
            let interior = section.expand(&section.fill, surface.overlap, None);
            let mut inside = patch.intersection(&*interior);
            if inside.0.is_empty() {
                return inside;
            }
            if let Some(factor) = self.margin {
                let r = factor * section.options.outer_width.unwrap_or_else(|| width(layer));
                let thin = narrow_parts(&inside, r);
                if !thin.0.is_empty() {
                    if thin == inside {
                        return Region::empty();
                    }
                    inside = inside.difference(&thin);
                    if inside.0.is_empty() {
                        return inside;
                    }
                    if layer.index != target.index {
                        patch = inside.clone();
                    }
                }
            }
            if layer.index == target.index {
                let r = self.growth * surface.internal_width.unwrap_or_else(|| width(source));
                let narrow = narrow_parts(&inside, r);
                if !narrow.0.is_empty() {
                    let mut extra = inset(&narrow, -r).intersection(&*interior);
                    extra.0.retain(|component| component.intersects(&narrow));
                    inside = if narrow == inside {
                        extra
                    } else {
                        inside.union(&extra)
                    };
                }
                return inside.intersection(&section.fill);
            }
        }
        Region::empty()
    }
}

// Returns the solids projected onto the current layer. The exposed face
// of the layer itself is partitioned separately in Paths::model.
pub(super) fn horizontal<'a>(
    layer: &Band,
    window: impl Iterator<Item = &'a Band> + Clone,
    surface: Surface,
    process: Process,
    top: bool,
) -> Region {
    let (count, minimum) = if top {
        (process.top, surface.top.thickness)
    } else {
        (process.bottom, surface.bottom.thickness)
    };
    if count == 0 || count == 1 && minimum <= EPS {
        return Region::empty();
    }
    // Avoid allocating a path on a repeated section of a prism.
    let relevant = |b: &Band| {
        if top {
            b.index > layer.index
        } else {
            b.index < layer.index
        }
    };
    if !window
        .clone()
        .any(|b| relevant(b) && !Rc::ptr_eq(&layer.section, &b.section))
    {
        return Region::empty();
    }
    let mut path = vec![layer];
    for other in window {
        if relevant(other) {
            path.push(other);
        }
    }
    if !top {
        path[1..].reverse();
    }
    let filter = Filter::new(surface, process.density);
    let mut solid = Region::empty();
    for (i, pair) in path.windows(2).enumerate().skip(1) {
        let (source, other) = (pair[0], pair[1]);
        let depth = if top {
            source.top - layer.top
        } else {
            layer.top - layer.thickness - (source.top - source.thickness)
        };
        if i >= count && depth + EPS >= minimum {
            break;
        }
        if Rc::ptr_eq(&source.section, &other.section)
            || source.section.outline() == other.section.outline()
        {
            continue;
        }
        let visible = source.section.outline().difference(other.section.outline());
        if !visible.0.is_empty() {
            let patch = filter.project(source, &path[..i], visible, surface);
            if !patch.0.is_empty() {
                solid = if solid.0.is_empty() {
                    patch
                } else {
                    solid.union(&patch)
                };
            }
        }
    }
    solid
}

// A wide projected strip stays separate from the next one. Face growth
// stops at that strip's inner edge. Narrow projections, on the other hand,
// are expanded by Filter::project and can overlap the next projection.
fn limit<'a>(
    near: &Section,
    far: Option<&'a Section>,
    surface: Surface,
    nominal: f64,
) -> Option<&'a Region> {
    let far = far?.outline();
    let width = surface.internal_width.unwrap_or(nominal);
    let margin = Filter::growth(surface.vertical_shell) * width;
    if 2. * margin >= near.bridge_reach(nominal) || near.outline() == far {
        return None;
    }
    let strip = near.outline().difference(far);
    let [component] = strip.0.as_slice() else {
        return None;
    };
    if !component.interiors().is_empty() {
        return None;
    }
    let bounds = walls::box_bounds(component.exterior())?;
    (bounds.width().min(bounds.height()) > 2. * margin + EPS).then_some(far)
}

pub(super) struct Masks<'a> {
    pub full: bool,
    pub core: Option<Region>,
    pub above: Option<&'a Rc<Section>>,
    pub below: Option<&'a Rc<Section>>,
    pub expanded_top: Option<Region>,
    pub bottom_limit: Option<&'a Region>,
}

pub(super) fn plan<'a>(
    current: &Band,
    neighbors: impl Iterator<Item = &'a Band> + Clone,
    fill: &Region,
    n: usize,
    p: Process,
    surface: Surface,
    nominal: f64,
) -> Masks<'a> {
    let Some(zones) = current.shells.as_ref().filter(|z| !z.parts.is_empty()) else {
        let (p, surface) = current.shell_profile(p, surface);
        return uniform(current, neighbors, fill, n, (p, surface), nominal, None);
    };
    // First project each shell on the uncut model. Only its recipient
    // area is limited by the modifier, not the geometry casting a shadow.
    let mut dense = Region::empty();
    let mut top = Region::empty();
    let mut result = None;
    for (spec, area) in &zones.parts {
        let (local, s) = spec.apply(p, surface);
        let mut masks = uniform(
            current,
            neighbors.clone(),
            fill,
            n,
            (local, s),
            nominal,
            Some(area),
        );
        let patch = if masks.full {
            Some(fill.intersection(area))
        } else {
            masks
                .core
                .take()
                .map(|core| fill.difference(&core).intersection(area))
        };
        if let Some(part) = patch.filter(|a| !a.0.is_empty()) {
            dense = if dense.0.is_empty() {
                part
            } else {
                dense.union(&part)
            };
        }
        if let Some(growth) = masks.expanded_top.take() {
            let part = growth.intersection(area);
            top = if top.0.is_empty() {
                part
            } else {
                top.union(&part)
            };
        }
        result = Some(masks);
    }
    let mut masks = result.unwrap();
    masks.bottom_limit = None;
    masks.expanded_top = (!top.0.is_empty()).then_some(top);
    masks.full = false;
    if !dense.0.is_empty() {
        let mut sparse = fill.difference(&dense);
        super::discard_roundoff(&mut sparse);
        masks.full = sparse.0.is_empty();
        masks.core = (!masks.full).then_some(sparse);
    }
    masks
}

fn uniform<'a>(
    current: &Band,
    neighbors: impl Iterator<Item = &'a Band> + Clone,
    fill: &Region,
    n: usize,
    (p, surface): (Process, Surface),
    nominal: f64,
    scope: Option<&Region>,
) -> Masks<'a> {
    let s = &current.section;
    let z0 = current.top - current.thickness;
    let at_top = neighbors.clone().find(|b| b.index + 1 == n);
    let floor = current.index < p.bottom || p.bottom > 0 && z0 + EPS < surface.bottom.thickness;
    let roof = current.index + p.top >= n
        || p.top > 0
            && at_top.is_some_and(|last| last.top - current.top + EPS < surface.top.thickness);
    let full = current.extra_solid || p.density == 100 || floor || roof;
    let (mut second_above, mut second_below) = (None, None);
    let mut core = None::<Region>;
    let (mut above, mut below) = (None, None);
    let mut projected_top = None;
    let vertical = surface.vertical_shell == VerticalShell::All;
    if !full && !vertical {
        for top in [true, false] {
            let projection = horizontal(current, neighbors.clone(), surface, p, top);
            if !projection.0.is_empty() {
                core = Some(core.as_ref().unwrap_or(fill).difference(&projection));
            }
        }
    }
    for other in neighbors {
        if other.index == current.index + 1 {
            above = Some(&other.section);
        }
        if other.index + 1 == current.index {
            below = Some(&other.section);
        }
        if other.index == current.index + 2 {
            second_above = Some(other.section.as_ref());
        }
        if other.index + 2 == current.index {
            second_below = Some(other.section.as_ref());
        }
        let visible = if other.index > current.index {
            p.top > 0
                && (other.index - current.index <= p.top
                    || other.top - other.thickness - current.top + EPS < surface.top.thickness)
        } else {
            // Orca treats the layer above an external bridge as another
            // bottom surface before projecting the lower shell. The floor
            // touching the bed keeps its original number of layers.
            p.bottom > 0
                && (current.index - other.index <= p.bottom + usize::from(surface.external.second)
                    || z0 - other.top + EPS < surface.bottom.thickness)
        };
        if !full
            && visible
            && other.index != current.index
            && (vertical || other.index.abs_diff(current.index) == 1)
            && !Rc::ptr_eq(s, &other.section)
        {
            let upper = other.section.outline();
            // The first layer can have different wall settings on an
            // identical footprint. Re-clipping an unchanged pocket can
            // leave slivers that steal the overlap from sparse rows.
            if s.material == *upper {
                continue;
            }
            if !vertical {
                if !fill.difference(upper).0.is_empty() {
                    core = Some(core.as_ref().unwrap_or(fill).intersection(upper));
                }
                continue;
            }
            let mut inside = core.as_ref().unwrap_or(fill).intersection(upper);
            // At the last projected top layer the exposed slice can
            // extend past the footprint of the preceding walls.
            if other.index > current.index + 1
                && other.index - current.index >= p.top
                && other.top - current.top + EPS >= surface.top.thickness
                && above.is_some_and(|a| {
                    !Rc::ptr_eq(a, s) && a.outline() != s.outline() && a.outline() != upper
                })
            {
                let exposed = fill.difference(upper);
                if !exposed.0.is_empty() {
                    let pitch = surface.internal_width.map_or(s.pitch, |width| {
                        crate::job::bead_pitch(width, current.thickness)
                    });
                    inside =
                        inside.difference(&walls::inset(&exposed, -(0.05 + 0.2 * 1.05) * pitch));
                }
            }
            if other.index < current.index && !inside.0.is_empty() {
                inside = current.project_bottom(other, fill, inside, surface, p, nominal);
            }
            // Between the first solid and the top face, project
            // the perimeter of the raised part into the shell.
            if other.index > current.index
                && (other.index - current.index < p.top
                    || other.top - current.top + EPS < surface.top.thickness)
                && !inside.0.is_empty()
            {
                let visible = fill.difference(upper);
                if p.walls > 1 && !s.ledge {
                    let projection = current.backed_shell(&other.section, fill, surface);
                    inside = inside.difference(&projection);
                    if !visible.0.is_empty() && other.index == current.index + 1 {
                        let mut face = walls::inset(&visible, -s.bridge_reach(nominal))
                            .intersection(&projection);
                        face.0.retain(|area| area.intersects(&visible));
                        projected_top = Some(face);
                    }
                } else if !visible.0.is_empty() {
                    let width = s.options.outer_width.unwrap_or(nominal);
                    let projection = walls::inset(&visible, -width).intersection(fill);
                    inside = inside.difference(&projection);
                    if other.index == current.index + 1 {
                        projected_top = Some(projection);
                    }
                }
            }
            core = Some(inside);
        }
    }
    if !vertical && let Some(sparse) = core.as_mut() {
        // A projected strip and its exposed face can share an edge
        // rounded on two different polygon grids.
        super::discard_roundoff(sparse);
    }
    // Expansion consumes sparse infill as well as solid infill. Reserve
    // the additional surface before partitioning either of those roles.
    let mut expanded_top = above
        .filter(|upper| {
            p.top > 0
                && surface.top.density > 0.
                && (!vertical
                    // A single roof over a hollow core also needs support
                    // under the next perimeter on planar layers.
                    || (surface.contour.enabled || p.density == 0) && p.top == 1 && surface.top.thickness <= current.thickness + EPS
                    || current.extra_solid
                    || s.options.only_one_wall_top && p.walls > 1
                    || surface.top_expansion > 0.)
                && !Rc::ptr_eq(s, upper)
                && s.material != *upper.outline()
                && (current.index > 0 || p.bottom == 0)
        })
        .map(|upper| current.expand_top(upper, below.map(Rc::as_ref), surface, nominal, p, scope))
        .filter(|area| !area.0.is_empty());
    expanded_top = match (expanded_top, projected_top) {
        (Some(growth), Some(projected)) if scope.is_some() => Some(growth.union(&projected)),
        (growth, projected) => growth.or(projected),
    };
    // A face can extend one pitch into sparse infill, or up to the
    // full anchoring distance inside the surrounding solid shell.
    if let Some(upper) = above
        && p.top > 0
        && surface.top.density > 0.
        && p.density < 100
        && !s.ledge
        && !current.extra_solid
        && (!vertical || below.is_some_and(|b| b.outline() != s.outline()))
        && !Rc::ptr_eq(upper, s)
        && (full || core.is_some())
    {
        let face = fill.difference(upper.outline());
        if !face.0.is_empty() {
            let mut claim = walls::inset(&face, -s.bridge_reach(nominal)).intersection(fill);
            if let Some(sparse) = &core {
                claim = claim.difference(sparse);
            }
            if !vertical
                && !floor
                && p.top >= 2
                && let Some(boundary) = limit(upper, second_above, surface, nominal)
            {
                claim = claim.difference(boundary);
            }
            claim.0.retain(|component| component.intersects(&face));
            expanded_top = Some(match expanded_top {
                Some(old) => old.union(&claim),
                None => claim,
            });
        }
    }
    // If even the wall overlap is covered, the outer shell on the
    // next contour can still require a supporting solid bead. Discard
    // projections that cannot accommodate the minimum bead pitch.
    if !full
        && vertical
        && surface.contour.enabled
        && p.top == 1
        && surface.top.thickness <= current.thickness + EPS
        && expanded_top.is_none()
        && surface.top.density > 0.
        && let Some(upper) = above
        && !Rc::ptr_eq(upper, s)
        && s.material != *upper.outline()
    {
        let reach = s.options.outer_width.unwrap_or(nominal) - nominal + 1.26 * s.pitch;
        let edge = s.material.difference(upper.outline());
        let mut belt = inset(&edge, -reach).intersection(fill);
        let minimum = s.options.min_bead_width * s.options.nozzle / 100. - (nominal - s.pitch);
        // A closing core narrower than one more half pitch has no
        // alternative anchor. Use a single minimum-width central bead.
        let closing = inset(&fill.difference(&belt), 0.25 * s.pitch).0.is_empty();
        let minimum = if closing { 0.5 * s.pitch } else { minimum };
        belt.0.retain(|component| {
            !inset(&Region::from(component.clone()), 0.5 * minimum.max(EPS))
                .0
                .is_empty()
        });
        if !belt.0.is_empty() {
            core = Some(core.as_ref().unwrap_or(fill).difference(&belt));
        }
    }
    if !full && let Some(area) = &expanded_top {
        core = Some(core.as_ref().unwrap_or(fill).difference(area));
    }
    if !full && p.density > 0 && surface.min_sparse_area > 0. {
        let sparse = core.as_ref().unwrap_or(fill);
        let outer = current.index == 0 || current.index + 1 == n;
        let small = s.small_fill(sparse, surface, outer);
        if !small.0.is_empty() {
            core = Some(sparse.difference(&small));
        }
    }
    let bottom_limit =
        if !vertical && !roof && p.bottom >= 2 && p.density < 100 && !current.extra_solid {
            below
                .filter(|b| !Rc::ptr_eq(b, s))
                .and_then(|b| limit(b, second_below, surface, nominal))
        } else {
            None
        };
    Masks {
        full,
        core,
        above,
        below,
        expanded_top,
        bottom_limit,
    }
}
