//! Contact masks are projected down only as far as the next model surface.
//! All distances are in mm, including Z gaps across unequal layer heights.
use super::anchors;
mod bridges;
mod clusters;
mod critical;
mod finish;
mod lightning;
mod paint;
pub(crate) use paint::Annotations;
mod raft;
mod segments;
mod shells;
pub(crate) use raft::Raft;
pub(crate) use shells::Batch;
mod trees;
use super::{Band, EPS, LIMIT, Paths, Region, Surface, walls};
use crate::{
    job::{Role, Settings, bead_pitch},
    support::{BasePattern, Interface, Support, TreeStyle},
};
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, CoordsIter, Intersects, Point, Polygon, Rect, Rotate,
    Simplify, Translate,
    algorithm::{
        bool_ops::unary_union,
        buffer::{BufferStyle, LineJoin},
    },
};
use std::collections::VecDeque;

#[derive(Clone)]
pub(crate) struct Layer {
    origin: geo::Coord,
    pub(super) footprint: Region,
    roof: Region,
    roof_base: Region,
    contact: Region,
    support_index: usize,
    floor: Region,
    solid_base: Region,
    lightning: Vec<geo::LineString>,
}

impl Layer {
    fn column_only(&self) -> bool {
        !self.solid_base.0.is_empty() && self.solid_base == self.footprint
    }
}

fn combine(dest: &mut Region, add: &Region) {
    if add.0.is_empty() {
        return;
    }
    if dest.0.is_empty() {
        dest.clone_from(add)
    } else {
        *dest = dest.union(add)
    }
}

// Snap cells touched by each boundary segment. The original polygon supplies
// the interior, avoiding a scan over the full printer bed for every contact.
fn grid(region: &Region, center: Point, pitch: f64, angle: f64) -> Result<Region, String> {
    if region.0.is_empty() {
        return Ok(Region::empty());
    }
    let aligned = region.rotate_around_point(-angle, center);
    let mut fringe = Vec::new();
    for poly in &aligned {
        for ring in std::iter::once(poly.exterior()).chain(poly.interiors()) {
            for edge in ring.lines() {
                let (a, b) = if edge.start.y < edge.end.y {
                    (edge.start, edge.end)
                } else {
                    (edge.end, edge.start)
                };
                let row = (a.y - center.y()) / pitch;
                // A horizontal edge exactly on a grid line crosses no
                // cell interior. Snapping it to the row above would add
                // a full strip outside a paint mask ending on that line.
                if b.y - a.y < EPS && (row - row.round()).abs() * pitch < EPS {
                    continue;
                }
                let mut y = center.y() + row.floor() * pitch;
                let x_at = |h: f64| a.x + (b.x - a.x) * ((h - a.y) / (b.y - a.y)).clamp(0., 1.);
                loop {
                    let (u, v) = if b.y - a.y < EPS {
                        (a.x, b.x)
                    } else {
                        (x_at(y), x_at(y + pitch))
                    };
                    let lo = center.x() + ((u.min(v) - center.x()) / pitch).floor() * pitch;
                    let hi = center.x() + ((u.max(v) - center.x()) / pitch).ceil() * pitch;
                    if hi - lo > EPS {
                        fringe.push(Rect::new((lo, y), (hi, y + pitch)).to_polygon());
                        if fringe.len() > 100_000 {
                            return Err(LIMIT.into());
                        }
                    }
                    y += pitch;
                    if y >= b.y - EPS {
                        break;
                    }
                }
            }
        }
    }
    Ok(aligned
        .union(&unary_union(&fringe))
        .rotate_around_point(angle, center))
}

// A square join at a right angle extends each tangent by tan(π/8)
// radii. Limit the miter to that length to avoid long corner spikes.
fn square_offset(region: &Region, delta: f64) -> Region {
    region.buffer_with_style(
        BufferStyle::new(delta).line_join(LineJoin::Miter(3. * std::f64::consts::FRAC_PI_4)),
    )
}

fn contacts(current: &Band, previous: &Band, width: f64, opt: Support) -> Region {
    let model = current.section.outline();
    // In Orca's support frame an X rotation changes the Y projection,
    // and vice versa. Only overhang detection sees this translated copy.
    // Gaps, bridge endpoints and column clearance use the real model.
    let [tx, ty] = opt.tilt;
    let shifted = (opt.tilt != [0.; 2]).then(|| {
        let move_by = |a: f64| (a.to_radians().tan() * previous.thickness * 1e6).round() / 1e6;
        previous
            .section
            .outline()
            .translate(move_by(ty), move_by(tx))
    });
    let lower = shifted
        .as_ref()
        .unwrap_or_else(|| previous.section.outline());
    let critical = opt.tree.enabled && opt.tree.critical_only;
    let reach = if current.index < opt.enforce_layers as usize {
        0.
    } else if critical {
        let angle = if opt.threshold == 0 {
            30
        } else {
            (opt.threshold + 1).min(89)
        };
        previous.thickness / f64::from(angle).to_radians().tan()
    } else if opt.threshold == 0 {
        (width - opt.overlap.resolve(width)).max(0.)
    } else {
        let limit = if opt.tree.enabled { 90 } else { 89 };
        previous.thickness / f64::from((opt.threshold + 1).min(limit)).to_radians().tan()
    };
    let expanded = if reach < EPS {
        None
    } else if opt.tree.enabled {
        Some(lower.buffer(reach))
    } else {
        Some(square_offset(lower, reach))
    };
    let support = expanded.as_ref().unwrap_or(lower);
    let mut exposed = model.difference(support);
    if critical && !exposed.0.is_empty() {
        critical::cantilevers(&mut exposed, support, (width - reach).max(0.) + 0.1);
    }
    if exposed.0.is_empty() {
        return exposed;
    }
    // A tree can put tips directly on a thin unsupported edge. Growing
    // it by the angle allowance before the roof-area test would convert
    // a line of tips into a broad interface, even on a shallow slope.
    let edge = opt.tree.enabled && !critical && walls::inset(&exposed, 0.5 * width).0.is_empty();
    let mut overhang = if reach < EPS || edge {
        exposed
    } else {
        let grown = if opt.tree.enabled {
            walls::inset(&exposed, -reach)
        } else {
            square_offset(&exposed, reach)
        };
        grown.intersection(model).difference(lower)
    };
    if !opt.tree.enabled && walls::inset(&overhang, 0.1 * width).0.is_empty() {
        return Region::empty();
    }
    if opt.tree.enabled && opt.remove_small && !critical {
        overhang
            .0
            .retain(|p| p.unsigned_area() >= width * width * 4.);
    }
    overhang
}

// Add interface layers on the supported side of a contact only. Intersect
// at each step so a roof cannot reappear below an intervening solid.
fn interface(layers: &mut [Layer], i: usize, count: u8, mut patch: Region, roof: bool) {
    for step in 0..usize::from(count) {
        let Some(index) = (if roof {
            i.checked_sub(step)
        } else {
            Some(i + step)
        }) else {
            break;
        };
        let Some(layer) = layers.get_mut(index) else {
            break;
        };
        patch = patch.intersection(&layer.footprint);
        if patch.0.is_empty() {
            break;
        }
        combine(
            if roof {
                &mut layer.roof
            } else {
                &mut layer.floor
            },
            &patch,
        );
    }
}

fn gap_neighbors<'a>(
    bands: &'a VecDeque<Band>,
    band: &'a Band,
    opt: Support,
) -> impl Iterator<Item = &'a Band> {
    let i = band.index;
    let bottom = band.top - band.thickness;
    bands
        .range(..i)
        .rev()
        .take_while(move |b| b.top > bottom - opt.bottom_gap + EPS)
        .chain(
            bands
                .range(i + 1..)
                .take_while(move |b| b.top - b.thickness < band.top + opt.top_gap - EPS),
        )
}

pub(crate) fn plan(
    bands: &VecDeque<Band>,
    s: Settings,
    opt: Support,
    (surface, bottom): (Surface, bool),
    annotations: Annotations,
    (plate, lift): (&crate::bed::Bed, f64),
    floor: Option<crate::belt::Floor>,
) -> Result<Vec<Layer>, String> {
    let mut layers = project(bands, s, opt, (surface, bottom), &annotations, plate, lift)?;
    if !opt.tree.enabled && surface.external.thick && opt.top_gap > EPS {
        bridges::trim_thick(bands, &mut layers, opt, surface, s.width, bottom)?;
    }
    // Normal, hybrid and tree footprints all reach this stage. Trim
    // before contact finishing and lightning so no fill spans the belt.
    if let Some(belt) = floor {
        for (layer, band) in layers.iter_mut().zip(bands) {
            for area in [
                &mut layer.footprint,
                &mut layer.contact,
                &mut layer.roof,
                &mut layer.roof_base,
                &mut layer.floor,
                &mut layer.solid_base,
            ] {
                *area = belt.clip(area, f64::NEG_INFINITY, band.top + lift);
            }
        }
    }
    if opt.ironing || opt.interface_loop {
        finish::exposed_contacts(&mut layers);
    }
    if opt.effective_base() == BasePattern::Lightning {
        lightning::plan(&mut layers, s, opt, surface)?;
    }
    Ok(layers)
}

// Sparse columns and their dense contacts share a cell lattice. Expansion
// widens the shadow, while the top follows the unsupported part of the model.
fn grid_contact(
    patch: &Region,
    lower: &Region,
    width: f64,
    opt: Support,
    origin: Point,
    pitch: f64,
) -> Result<(Region, Region), String> {
    let expanded;
    let shadow = if opt.expansion.abs() > EPS {
        expanded = square_offset(patch, opt.expansion);
        &expanded
    } else {
        patch
    };
    let snap = |region| grid(region, origin, pitch + opt.spacing, opt.angle);
    let cells = snap(shadow)?;
    // Include lines on cell boundaries when slicing. Exclude the
    // boundary itself when propagating a patch to another grid.
    let offset = pitch * 0.5 + 0.000005;
    let direct = if opt.top_gap > EPS {
        let supported = square_offset(&square_offset(lower, -0.5 * width), 1.1 * width);
        let covered = walls::inset(&patch.difference(&supported), -0.1 * width)
            .intersection(&walls::inset(&cells, 0.000003));
        walls::inset(&snap(&covered)?, -offset)
    } else {
        Region::empty()
    };
    Ok((walls::inset(&cells, -offset), direct))
}

fn separate_contact(opt: Support) -> bool {
    !opt.tree.enabled
        && if opt.snug {
            opt.expansion > EPS
        } else {
            opt.top_gap > EPS
        }
}

fn project(
    bands: &VecDeque<Band>,
    s: Settings,
    opt: Support,
    (surface, bottom): (Surface, bool),
    annotations: &Annotations,
    plate: &crate::bed::Bed,
    lift: f64,
) -> Result<Vec<Layer>, String> {
    // Keep sparse rows in the same position as the footprint changes.
    let origin = geo::LineString::from_iter(
        bands
            .iter()
            .filter_map(|b| b.section.outline().bounding_rect())
            .flat_map(|r| [r.min(), r.max()]),
    )
    .bounding_rect()
    .ok_or(LIMIT)?
    .center();
    let mut layers = vec![
        Layer {
            origin,
            footprint: Region::empty(),
            roof: Region::empty(),
            roof_base: Region::empty(),
            contact: Region::empty(),
            support_index: 0,
            solid_base: Region::empty(),
            lightning: vec![],
            floor: Region::empty()
        };
        bands.len()
    ];
    let mut contacts_at = vec![Region::empty(); bands.len()];
    // Geometry can repeat across a height-limited obstruction. Share a
    // printable region only while the same set of volumes is active.
    let clearance = 0.5 * (s.width - bead_pitch(s.width, s.height)) + 0.001;
    let base = std::rc::Rc::new(plate.printable(s.volume, clearance));
    let mut masks = std::collections::HashMap::from([(0, base.clone())]);
    let beds: Vec<_> = bands
        .iter()
        .map(|b| {
            let mask = plate.mask(lift + b.top - b.thickness, lift + b.top);
            masks
                .entry(mask)
                .or_insert_with(|| {
                    std::rc::Rc::new(plate.clip(&base, mask, clearance).into_owned())
                })
                .clone()
        })
        .collect();
    let bed = beds.as_slice();
    let pitch = bead_pitch(opt.width.unwrap_or(s.width), s.height);
    let mut patches = vec![Region::empty(); bands.len()];
    let mut budget = 2_000_000usize;
    let mut tips = (opt.tree.enabled && !opt.manual).then(|| critical::Tips::new(&bands[0]));
    let mut sharp_patches = Vec::new();
    for (i, patch) in patches.iter_mut().enumerate().skip(1) {
        let current = &bands[i];
        let previous = &bands[i - 1];
        if (!opt.manual || i < usize::from(opt.enforce_layers))
            && previous.section.outline() != current.section.outline()
        {
            let width = current.section.options.outer_width.unwrap_or(s.width);
            let mut region = contacts(current, previous, width, opt);
            let skip = if opt.tree.enabled {
                opt.tree.max_bridge > 0.
            } else {
                opt.skip_bridges
            };
            if skip && !region.0.is_empty() {
                region = bridges::remaining(
                    current,
                    previous.section.outline(),
                    region,
                    width,
                    surface,
                    bottom,
                    opt.tree.enabled.then_some(opt.tree.max_bridge),
                )?;
            }
            if let Some(tips) = &mut tips {
                // Floating tips need contact even if the bridge filter or
                // the threshold angle removed their overhang.
                let mut sharp = tips.advance(previous, current, width)?;
                annotations.block(i, &mut sharp);
                if opt.tree.style == TreeStyle::Organic {
                    if !sharp.0.is_empty() {
                        combine(&mut region, &sharp.buffer(0.2));
                    }
                } else {
                    // TreeSupport uses an interface only above 1 mm².
                    // Subtract the remaining roofs from sharp tips so
                    // each area gets a single type of contact.
                    let (roofs, tips) = region.0.into_iter().partition(|p| p.unsigned_area() > 1.);
                    region = Region::new(roofs);
                    let mut tip = Region::new(tips);
                    if !sharp.0.is_empty() {
                        combine(&mut tip, &sharp.difference(&region));
                    }
                    annotations.block(i, &mut tip);
                    if !tip.0.is_empty() {
                        budget = budget.checked_sub(tip.coords_count()).ok_or(LIMIT)?;
                        sharp_patches.push((i, tip));
                    }
                }
            }
            if region.0.is_empty() {
                continue;
            }
            if !opt.tree.enabled && opt.tilt != [0.; 2] {
                // A contact may start inside the unshifted outline, but
                // only one that reaches an exposed edge can support a
                // column. Do not snap buried components onto a grid.
                let lower = previous.section.outline();
                region.0.retain(|p| !p.difference(lower).0.is_empty());
                if region.0.is_empty() {
                    continue;
                }
            }
            if opt.skip_bridges && !opt.tree.enabled && opt.snug {
                // A narrow remaining wall band may only be printable
                // at a corner after snug support closing.
                region = square_offset(&square_offset(&region, 2.), -2.).simplify(0.001);
            }
            if opt.snug && !opt.tree.enabled && opt.expansion.abs() > EPS {
                region = square_offset(&region, opt.expansion);
            }
            annotations.block(i, &mut region);
            budget = budget.checked_sub(region.coords_count()).ok_or(LIMIT)?;
            *patch = region;
        }
    }
    if opt.remove_small && !opt.tree.enabled && !opt.manual {
        clusters::filter(&mut patches, bands, s.width)?;
    }
    let mut sharp_patches = sharp_patches.into_iter().peekable();
    let mut direct = Vec::new();
    let mut j = 0;
    for (i, mut patch) in patches.into_iter().enumerate().skip(1) {
        let prev = &bands[i - 1];
        // Add explicit contacts after the automatic angle, bridge and
        // small-island filters. They still obey gaps and collision clipping.
        if let Some(mut forced) = annotations.enforced(&bands[i], prev) {
            if opt.tree.enabled {
                // TreeSupport3D uses the configured tip diameter, whereas
                // TreeSupport uses a fixed 0.8 mm for a painted contact.
                let expansion = if opt.tree.style == TreeStyle::Organic {
                    opt.tree.tip
                } else {
                    0.8
                };
                forced = forced.buffer(expansion).difference(prev.section.outline());
            } else if opt.snug && opt.expansion.abs() > EPS {
                forced = square_offset(&forced, opt.expansion);
            }
            budget = budget.checked_sub(forced.coords_count()).ok_or(LIMIT)?;
            combine(&mut patch, &forced);
        }
        while j < i && bands[j].top <= prev.top - opt.top_gap + EPS {
            j += 1;
        }
        // Never start a column or a tip on the far side of a solid
        // inside the top gap. Both use the same contact layer.
        let clip = |area: Region| {
            bands
                .range(j..i)
                .fold(area, |r, b| r.difference(b.section.outline()))
        };
        if let Some((_, tip)) = sharp_patches.next_if(|(at, _)| *at == i)
            && j > 0
        {
            let tip = clip(tip);
            if !tip.0.is_empty() {
                direct.push((j - 1, tip));
            }
        }
        if j == 0 || patch.0.is_empty() {
            continue;
        }
        if !opt.snug && !opt.tree.enabled {
            let width = bands[i].section.options.outer_width.unwrap_or(s.width);
            // The sparse projection is trimmed at its destination
            // before snapping. A tilted overhang can overlap the model
            // there even though it reaches beyond the previous layer.
            if opt.tilt != [0.; 2] {
                patch = patch.difference(bands[j - 1].section.outline());
                if patch.0.is_empty() {
                    continue;
                }
            }
            let (shadow, direct) = grid_contact(
                &patch,
                prev.section.outline(),
                width,
                opt,
                origin.into(),
                pitch,
            )?;
            budget = budget
                .checked_sub(shadow.coords_count() + direct.coords_count())
                .ok_or(LIMIT)?;
            combine(&mut layers[j - 1].contact, &direct);
            patch = shadow;
        }
        patch = clip(patch);
        // Expansion widens the column below the contact. Only the part
        // beneath the supported slice receives material at the tip.
        if opt.snug && !opt.tree.enabled && opt.expansion > EPS {
            combine(
                &mut layers[j - 1].contact,
                &patch.intersection(bands[i].section.outline()),
            );
        }
        combine(&mut contacts_at[j - 1], &patch);
    }
    if opt.tree.enabled {
        if opt.tree.style != TreeStyle::Hybrid {
            return trees::plan(bands, s, opt, bed, contacts_at, direct, layers);
        }
        // Large hybrid contacts keep a column. Smaller contacts can
        // converge independently, including on the same layer.
        let mut branches = contacts_at.clone();
        for (columns, tips) in contacts_at.iter_mut().zip(&mut branches) {
            columns.0.retain(|p| p.unsigned_area() > 100.);
            tips.0.retain(|p| p.unsigned_area() <= 100.);
            // Hybrid polygon nodes expand by the XY clearance before
            // collision clipping. Complex contours retain the source mask.
            if opt.xy > 0. && !columns.0.is_empty() {
                let mut expanded = Vec::new();
                for poly in std::mem::take(&mut columns.0) {
                    if poly.exterior().0.len() <= 101 && poly.interiors().len() <= 1 {
                        expanded.extend(walls::inset(&Region::from(poly), -opt.xy).0);
                    } else {
                        expanded.push(poly);
                    }
                }
                *columns = if expanded.len() > 1 {
                    unary_union(&expanded)
                } else {
                    Region::new(expanded)
                };
            }
        }
        let mut trees = trees::plan(bands, s, opt, bed, branches, direct, layers.clone())?;
        let columns = columns(bands, opt, bed, contacts_at, layers, s)?;
        let mut previous_roof = Region::empty();
        for (tree, column) in trees.iter_mut().zip(columns) {
            if !column.roof.0.is_empty() {
                combine(&mut tree.roof_base, &column.roof.difference(&previous_roof));
            }
            combine(&mut tree.footprint, &column.footprint);
            combine(&mut tree.roof, &column.roof);
            combine(&mut tree.contact, &column.contact);
            combine(&mut tree.floor, &column.floor);
            tree.solid_base = column.footprint;
            previous_roof = column.roof;
        }
        return Ok(trees);
    }
    columns(bands, opt, bed, contacts_at, layers, s)
}
fn columns(
    bands: &VecDeque<Band>,
    opt: Support,
    bed: &[std::rc::Rc<Region>],
    contacts_at: Vec<Region>,
    mut layers: Vec<Layer>,
    settings: Settings,
) -> Result<Vec<Layer>, String> {
    let width = opt.width.unwrap_or(settings.width);
    let pitch = bead_pitch(width, settings.height);
    let mut active = Region::empty();
    let mut budget = 2_000_000usize;
    let snug = opt.snug && !opt.tree.enabled;

    let mut first_clearance = Region::empty();
    for i in (0..bands.len()).rev() {
        let expanded_tip = separate_contact(opt) && !contacts_at[i].0.is_empty();
        let tip = expanded_tip.then(|| {
            let mut tip = active.union(&layers[i].contact);
            // Along a sloped face the grid shadow may span one more
            // cell than the dense tip. Keep the sparse part when a
            // column continues onto the next contact layer.
            if !snug
                && let Some(next) = contacts_at.get(i + 1)
                && !next.0.is_empty()
            {
                let continued = contacts_at[i]
                    .iter()
                    .filter(|part| part.intersects(next))
                    .cloned()
                    .collect();
                combine(&mut tip, &Region::new(continued));
            }
            tip
        });
        let merge = snug && !active.0.is_empty() && !contacts_at[i].0.is_empty();
        combine(&mut active, &contacts_at[i]);
        if merge {
            // Close the gaps left by stair-stepped overhangs. Orca uses
            // a 2 mm closing radius for snug support columns.
            active = square_offset(&square_offset(&active, 2.), -2.).simplify(0.001);
        }
        if active.0.is_empty() {
            continue;
        }
        let band = &bands[i];
        let model = band.section.outline();
        // Descend with the usable section. Clipped material cannot
        // reappear below an obstacle or inflate the foot on the bed.
        active = if (snug || i > 0 || opt.raft_layers > 0) && opt.xy > 0. {
            if !snug && !opt.tree.enabled {
                active.difference(&square_offset(model, opt.xy))
            } else {
                active.difference(&model.buffer(opt.xy))
            }
        } else {
            active.difference(model)
        };
        // Preserve the cut when descending out of a restricted height
        // interval. Otherwise a disconnected column could reappear below it.
        if i > 0 && !std::rc::Rc::ptr_eq(&bed[i], &bed[i - 1]) {
            active = active.intersection(bed[i].as_ref());
        }
        // A non-overlapping object layer inside either Z gap still needs
        // a 0.2 mm horizontal clearance, including after foot expansion.
        let mut shape = match tip {
            Some(mask) => active.intersection(&mask),
            None => active.clone(),
        };
        let foot = !snug && i == 0 && opt.raft_layers == 0 && opt.first_expansion > 0.;
        let mut clearance = Region::empty();
        for other in gap_neighbors(bands, band, opt) {
            if foot || !std::rc::Rc::ptr_eq(&other.section, &band.section) {
                if opt.tree.enabled {
                    combine(&mut clearance, other.section.outline());
                } else {
                    combine(&mut clearance, &square_offset(other.section.outline(), 0.2));
                }
            }
        }
        if !clearance.0.is_empty() {
            shape = shape.difference(&clearance);
        }
        if foot && opt.tree.enabled {
            shape = walls::inset(&shape, -opt.first_expansion);
            if !clearance.0.is_empty() {
                shape = shape.difference(&clearance);
            }
        }
        if i == 0 && opt.raft_layers == 0 {
            if !opt.tree.enabled {
                // Smooth small staircase edges before cutting the interface.
                // Otherwise the offset may amplify a single tiny spike.
                for poly in &mut shape.0 {
                    poly.exterior_mut(|r| smooth_foot(r, pitch));
                }
                first_clearance = clearance;
                if !first_clearance.0.is_empty() {
                    shape = shape.difference(&first_clearance);
                }
            }
            shape = if opt.first_gap > 0. {
                shape.difference(&model.buffer(opt.first_gap))
            } else {
                shape.difference(model)
            };
        }
        let area = shape.intersection(bed[i].as_ref());
        budget = budget.checked_sub(area.coords_count()).ok_or(LIMIT)?;
        layers[i].footprint = area;
    }
    let floors = u8::try_from(opt.bottom_layers).unwrap_or(opt.top_layers);
    for i in 1..layers.len() {
        if layers[i].footprint.0.is_empty() {
            continue;
        }
        let below = &layers[i - 1].footprint;
        if opt.plate_only {
            layers[i].footprint = layers[i].footprint.intersection(below);
        } else if floors > 0 {
            let start = layers[i].footprint.difference(below);
            if !start.0.is_empty() {
                interface(&mut layers, i, floors, start, false)
            }
        }
    }
    if opt.top_layers > 0 {
        project_roofs(bands, opt, &contacts_at, &mut layers, pitch)?;
    }
    if !opt.tree.enabled && opt.raft_layers == 0 && opt.first_expansion > 0. {
        let model = bands[0].section.outline();
        if opt.first_gap > 0. {
            combine(&mut first_clearance, &square_offset(model, opt.first_gap));
        } else {
            combine(&mut first_clearance, model);
        }
        expand_foot(
            &mut layers[0],
            &bed[0],
            &first_clearance,
            opt.first_expansion,
            width,
            &mut budget,
        )?;
    }
    Ok(layers)
}

fn project_roofs(
    bands: &VecDeque<Band>,
    opt: Support,
    contacts_at: &[Region],
    layers: &mut [Layer],
    pitch: f64,
) -> Result<(), String> {
    let snug = opt.snug && !opt.tree.enabled;
    let mut projection_budget = 2_000_000usize;
    for (i, patch) in contacts_at.iter().enumerate() {
        if patch.0.is_empty() {
            continue;
        }
        let separate = separate_contact(opt);
        if (opt.ironing || opt.interface_loop) && !separate {
            layers[i].contact = patch.clone();
        }
        if !snug {
            let direct = if separate { &layers[i].contact } else { patch };
            interface(layers, i, opt.top_layers, direct.clone(), true);
            continue;
        }
        // Project the untrimmed overhang. Its center may be entirely
        // inside the clearance on the contact layer, yet the wider roof
        // on a lower layer may extend onto a printable column.
        let mut projection = patch.clone();
        let start = (i + 1).saturating_sub(usize::from(opt.top_layers));
        for j in (start..i).rev() {
            projection = projection.difference(bands[j].section.outline());
            if projection.0.is_empty() {
                break;
            }
            projection_budget = projection_budget
                .checked_sub(projection.coords_count())
                .ok_or(LIMIT)?;
            combine(&mut layers[j].roof, &projection);
        }
    }
    if snug {
        // Widen projected roofs by one interface pitch. Keep the actual
        // contact at its original size and trim both to usable support.
        let radius = pitch + opt.interface_spacing;
        let smooth = pitch * 1.5;
        for (layer, direct) in layers.iter_mut().zip(contacts_at) {
            if layer.footprint.0.is_empty() {
                layer.roof = Region::empty();
                continue;
            }
            if !layer.roof.0.is_empty() {
                layer.roof = square_offset(&square_offset(&layer.roof, radius + smooth), -smooth)
                    .simplify(0.001);
            }
            combine(
                &mut layer.roof,
                if opt.expansion > EPS {
                    &layer.contact
                } else {
                    direct
                },
            );
            if !layer.roof.0.is_empty() {
                layer.roof = layer.roof.intersection(&layer.footprint);
            }
        }
    }
    Ok(())
}

// Keep each edge at least one pitch long in its original direction.
// Tilting even a short straight side can shift a miter by several beads.
fn smooth_foot(ring: &mut geo::LineString, pitch: f64) {
    let n = ring.0.len() - 1;
    let mut breaks: Vec<_> = ring
        .lines()
        .enumerate()
        .filter(|(_, l)| l.dx().hypot(l.dy()) >= pitch)
        .map(|(i, _)| i)
        .collect();
    if breaks.is_empty() || breaks.len() == n {
        return;
    }
    breaks.push(breaks[0] + n);
    let mut points = Vec::with_capacity(n + 1);
    for pair in breaks.windows(2) {
        let start = pair[0];
        let end = pair[1];
        points.push(ring.0[start % n]);
        if end > start + 1 {
            let mut arc = geo::LineString::from_iter((start + 1..=end).map(|i| ring.0[i % n]))
                .simplify(0.2 * pitch);
            arc.0.pop();
            points.extend(arc.0);
        }
    }
    if points.len() >= 3 {
        points.push(points[0]);
        ring.0 = points;
    }
}

// The interface is already clipped to the original footprint. Expand
// only the base, clipping every step so it cannot jump across a wall.
fn expand_foot(
    layer: &mut Layer,
    bed: &Region,
    trim: &Region,
    expansion: f64,
    width: f64,
    budget: &mut usize,
) -> Result<(), String> {
    let base = layer.footprint.difference(&layer.roof);
    if base.0.is_empty() {
        return Ok(());
    }
    // Clear submicron remnants along shared edges before mitering.
    let mut base = walls::inset(&walls::inset(&base, 0.00001), -0.00001).simplify(0.001);
    let count = ((expansion / width).ceil() as usize).max(5);
    let step = expansion / count as f64;
    let miter = 2. * (1.0_f64 / 3.).asin();
    for _ in 0..count {
        for poly in &mut base.0 {
            poly.exterior_mut(crate::dimensions::bevel_sharp);
        }
        base = base
            .buffer_with_style(BufferStyle::new(step).line_join(LineJoin::Miter(miter)))
            .difference(trim)
            .simplify(0.001);
        *budget = budget.checked_sub(base.coords_count()).ok_or(LIMIT)?;
    }
    layer.footprint = base.intersection(bed).union(&layer.roof);
    Ok(())
}

impl Paths {
    fn support_rings(&mut self, region: &Region, role: Role) -> Result<(), String> {
        for poly in region {
            for ring in std::iter::once(poly.exterior()).chain(poly.interiors()) {
                for (n, p) in ring.0.iter().enumerate() {
                    self.push((*p).into(), if n == 0 { Role::Travel } else { role })?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn support(
        &mut self,
        band: &Band,
        layer: &Layer,
        opt: Support,
        prepared: Option<shells::Prepared>,
    ) -> Result<(), String> {
        if layer.footprint.0.is_empty() {
            return Ok(());
        }
        let original = self.nominal;
        let first = band.index == 0 && opt.raft_layers == 0;
        self.nominal = opt.width.unwrap_or(original);
        let start = self.moves.len();
        let angle = opt.angle
            + match opt.interface {
                Interface::Rectilinear if opt.snug && !opt.tree.enabled => 45.,
                Interface::Interlaced => {
                    if band.index.is_multiple_of(2) {
                        45.
                    } else {
                        135.
                    }
                }
                Interface::Grid => 0.,
                _ => 90.,
            };
        let bead = bead_pitch(self.nominal, band.thickness);
        let mut body = layer.footprint.clone();
        if !first || !opt.tree.enabled {
            for (area, gap, upper) in [
                (&layer.roof, opt.interface_spacing, true),
                (&layer.floor, opt.bottom_spacing, false),
            ] {
                if area.0.is_empty() {
                    continue;
                }
                let mut mask = area.intersection(&body);
                body = body.difference(area);
                if upper && !layer.roof_base.0.is_empty() {
                    let edge = mask.intersection(&layer.roof_base);
                    self.support_rings(
                        &walls::inset(&edge, self.nominal * 0.5),
                        Role::SupportInterface,
                    )?;
                    mask = mask.difference(&edge);
                    combine(&mut mask, &walls::inset(&edge, bead));
                }
                if upper && opt.interface_loop && !opt.tree.enabled && !layer.contact.0.is_empty() {
                    let center = self.contact_loop(&layer.contact)?;
                    mask = mask.difference(&layer.contact);
                    combine(&mut mask, &center);
                }
                let solid = upper && opt.ironing;
                let gap = if solid { 0. } else { gap };
                let role = Role::SupportInterface;
                let contact_gap = if opt.top_layers > 0 {
                    opt.top_gap
                } else {
                    opt.bottom_gap
                };
                if opt.interface == Interface::SpiralInset {
                    self.spiral_inset(&mask, bead, bead + gap, role, None)?;
                } else if opt.interface == Interface::Concentric
                    || opt.interface == Interface::Auto && contact_gap == 0.
                {
                    self.concentric(&mask, bead + gap, role)?;
                } else {
                    let grid = opt.interface == Interface::Grid;
                    if solid && !grid {
                        self.solid_support(&mask, angle, bead, role)?;
                        continue;
                    }
                    let anchored = !opt.tree.enabled
                        || opt.tree.style == TreeStyle::Organic
                        || layer.column_only();
                    let region = walls::inset(
                        &mask,
                        if anchored && (!grid || gap > 0.) {
                            bead * 0.5
                        } else {
                            self.nominal * 0.5
                        },
                    );
                    let spacing = (bead + gap) * if grid { 2. } else { 1. };
                    if anchored && gap > 0. {
                        self.support_grid(
                            &region,
                            role,
                            anchors::Grid {
                                origin: layer.origin,
                                angle,
                                spacing,
                                bead,
                                pattern: if grid {
                                    anchors::Pattern::Crossed
                                } else {
                                    anchors::Pattern::Sparse
                                },
                            },
                        )?;
                        continue;
                    }
                    self.raster(
                        &region,
                        angle,
                        spacing,
                        role,
                        (!grid && (!opt.tree.enabled || opt.tree.style != TreeStyle::Organic))
                            .then_some(bead),
                    )?;
                    if grid {
                        self.raster(&region, angle + 90., spacing, role, None)?
                    }
                }
            }
        }
        if let Some(walls) = prepared {
            walls.emit(self)?;
        } else {
            self.support_body(&body, band, layer, opt, bead)?;
        }
        if !first && opt.small_threshold > 0. {
            finish::mark_short_paths(&mut self.moves[start..], opt.small_threshold);
        }
        if opt.ironing && !first && !layer.contact.0.is_empty() {
            self.iron_contact(layer, angle, opt, bead)?;
        }
        self.nominal = original;
        Ok(())
    }

    fn support_body(
        &mut self,
        body: &Region,
        band: &Band,
        layer: &Layer,
        opt: Support,
        bead: f64,
    ) -> Result<(), String> {
        let first = band.index == 0 && opt.raft_layers == 0;
        let pattern = if opt.base == BasePattern::Default && layer.column_only() {
            BasePattern::Rectilinear
        } else {
            opt.effective_base()
        };
        let organic_fill = opt.tree.enabled
            && opt.tree.style == TreeStyle::Organic
            && !first
            && !matches!(pattern, BasePattern::Default | BasePattern::Hollow);
        let normal = !opt.tree.enabled || organic_fill;
        let filled_tree = !first
            && !normal
            && matches!(
                pattern,
                BasePattern::Rectilinear | BasePattern::Grid | BasePattern::Honeycomb
            );
        let mut region = walls::inset(
            body,
            if !first && (!opt.tree.enabled || filled_tree) {
                bead * 0.5
            } else {
                self.nominal * 0.5
            },
        );
        if pattern == BasePattern::Lightning && !first {
            self.hollow_branches(&region, opt.tree.walls, bead)?;
            for line in &layer.lightning {
                for (i, p) in line.0.iter().enumerate() {
                    self.push(
                        (*p).into(),
                        if i == 0 { Role::Travel } else { Role::Support },
                    )?;
                }
            }
            return Ok(());
        }
        if filled_tree {
            // Slim, strong and hybrid trees need a wall only where a full
            // infill cell cannot fit. Decide independently for each island.
            let mut inside = Region::empty();
            for poly in region {
                let mut part = Region::from(poly);
                let count = if opt.tree.walls == 0 {
                    u8::from(walls::inset(&part, bead + 1.5 * opt.spacing).0.is_empty())
                } else {
                    opt.tree.walls
                };
                for _ in 0..count {
                    self.support_rings(&part, Role::Support)?;
                    part = walls::inset(&part, bead);
                }
                inside.0.extend(part.0);
            }
            region = inside;
        } else if !normal && !first {
            if !opt.filled_branches()
                && (layer.solid_base.0.is_empty() || pattern == BasePattern::Hollow)
            {
                return self.hollow_branches(&region, opt.tree.walls, bead);
            }
            // Default hybrid columns and the legacy infill switch.
            self.support_rings(&region, Role::Support)?;
            let mut doubled = region.clone();
            doubled.0.retain(|poly| {
                opt.tree.walls == 2
                    || opt.tree.walls == 0
                        && poly.unsigned_area() > std::f64::consts::PI * 2.5_f64.powi(2)
            });
            if !doubled.0.is_empty() {
                self.support_rings(&walls::inset(&doubled, bead), Role::Support)?;
            }
            if !opt.filled_branches() {
                region = region.intersection(&layer.solid_base);
                doubled = doubled.intersection(&layer.solid_base);
            }
            region = walls::inset(&region, bead).difference(&doubled);
            combine(&mut region, &walls::inset(&doubled, 2. * bead));
        }
        if organic_fill {
            self.support_rings(&region, Role::Support)?;
            region = walls::inset(&region, bead * 0.9);
        }
        let spacing = if first {
            self.support_rings(&region, Role::Support)?;
            // The first-layer raster overlaps its perimeter by 10%.
            region = walls::inset(&region, if normal { bead * 0.9 } else { bead });
            bead * 100. / opt.first_density
        } else {
            bead + opt.spacing
        };
        if !first && pattern == BasePattern::Honeycomb {
            return self.support_hexagons(&region, layer.origin, opt.angle, bead, spacing);
        }
        let angle = if (first && normal) || pattern == BasePattern::Grid && band.index % 2 == 1 {
            opt.angle + 90.
        } else {
            opt.angle
        };
        if normal || filled_tree {
            self.support_grid(
                &region,
                Role::Support,
                anchors::Grid {
                    origin: layer.origin,
                    angle,
                    spacing,
                    bead,
                    pattern: if first {
                        anchors::Pattern::First
                    } else {
                        anchors::Pattern::Sparse
                    },
                },
            )
        } else {
            self.raster(&region, angle, spacing, Role::Support, Some(bead))
        }
    }
}

// Both endpoints are clipped to the inset support boundary. Walk the
// shorter arc between them instead of cutting through a concave corner.
pub(super) fn link(
    poly: &Polygon,
    from: [f64; 2],
    to: [f64; 2],
    limit: f64,
) -> Option<Vec<[f64; 2]>> {
    use crate::medial::length;
    use geo::{Distance, Euclidean};
    if length(from, to) > limit {
        return None;
    }
    for ring in std::iter::once(poly.exterior()).chain(poly.interiors()) {
        let find = |p: [f64; 2]| {
            ring.lines()
                .position(|line| Euclidean.distance(&Point::from(p), &line) < EPS * 10.)
        };
        let (Some(a), Some(b)) = (find(from), find(to)) else {
            continue;
        };
        if a == b {
            return Some(vec![]);
        }
        let n = ring.0.len() - 1;
        let walk = |forward: bool| {
            let mut via = vec![];
            let mut i = a;
            let mut last = from;
            let mut total = 0.;
            while i != b {
                let v = if forward { i + 1 } else { i };
                let point = ring.0[v].into();
                total += length(last, point);
                if total > limit {
                    return None;
                }
                via.push(point);
                last = point;
                i = if forward {
                    (i + 1) % n
                } else {
                    (i + n - 1) % n
                };
            }
            total += length(last, to);
            (total <= limit).then_some((total, via))
        };
        return [walk(true), walk(false)]
            .into_iter()
            .flatten()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, via)| via);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{slice::Volume, toolpath::Section, walls::WallSettings};

    #[test]
    fn paint_ending_on_a_grid_line_does_not_add_a_row_across_it() {
        for (y, lo, hi) in [(-1.5, -2., 0.), (1.5, 0., 2.)] {
            let paint = Region::from(Rect::new((0.2, 0.), (1.7, y)).to_polygon());
            let bounds = grid(&paint, Point::new(0., 0.), 2., 0.)
                .unwrap()
                .bounding_rect()
                .unwrap();
            assert_eq!(bounds, Rect::new((0., lo), (2., hi)));
        }
    }

    fn settings() -> Settings {
        Settings {
            volume: Volume {
                x: 25.,
                y: 15.,
                z: 10.,
            },
            position: [0., 0.],
            height: 0.2,
            width: 0.4,
        }
    }
    pub(super) fn section(index: usize, x: f64) -> Band {
        let ring = vec![[1., 1.], [x, 1.], [x, 10.], [1., 10.], [1., 1.]];
        let section = Section::test_section(
            vec![ring],
            0.4,
            bead_pitch(0.4, 0.2),
            1,
            WallSettings::default(),
        )
        .unwrap();
        Band {
            shells: None,
            local_insert: None,
            extra_solid: false,
            index,
            section: std::rc::Rc::new(section),
            top: 0.2 * (index + 1) as f64,
            thickness: 0.2,
        }
    }
    #[test]
    fn bottom_contacts_stop_at_the_model_and_respect_plate_only() {
        let bands = (0..20)
            .map(|i| section(i, if (2..12).contains(&i) { 5. } else { 22. }))
            .collect();
        let mut opt = Support {
            enabled: true,
            snug: true,
            bottom_layers: -1,
            bottom_gap: 0.4,
            ..Default::default()
        };
        let layers = plan(
            &bands,
            settings(),
            opt,
            (Surface::default(), true),
            Annotations::default(),
            (&Default::default(), 0.),
            None,
        )
        .unwrap();
        for (i, l) in layers.iter().enumerate() {
            assert_eq!(!l.footprint.0.is_empty(), (4..11).contains(&i));
            assert_eq!(!l.floor.0.is_empty(), (4..7).contains(&i));
            assert_eq!(!l.roof.0.is_empty(), (8..11).contains(&i));
        }
        opt.plate_only = true;
        assert!(
            plan(
                &bands,
                settings(),
                opt,
                (Surface::default(), true),
                Annotations::default(),
                (&Default::default(), 0.),
                None
            )
            .unwrap()
            .iter()
            .all(|l| l.footprint.0.is_empty())
        );
    }

    #[test]
    fn only_exposed_contact_areas_are_ironed() {
        let bands = (0..20)
            .map(|i| {
                section(
                    i,
                    match i {
                        0..=6 => 5.,
                        7..=13 => 11.,
                        _ => 22.,
                    },
                )
            })
            .collect();
        let opt = Support {
            enabled: true,
            snug: true,
            ironing: true,
            ..Default::default()
        };
        let layers = plan(
            &bands,
            settings(),
            opt,
            (Surface::default(), true),
            Annotations::default(),
            (&Default::default(), 0.),
            None,
        )
        .unwrap();
        for (i, l) in layers.iter().enumerate() {
            assert_eq!(!l.contact.0.is_empty(), i == 5 || i == 12);
        }
        let mut overlap = layers.clone();
        let covered = overlap[6].footprint.clone();
        overlap[5].contact = overlap[5].footprint.clone();
        overlap[5].roof = overlap[5].contact.clone();
        finish::exposed_contacts(&mut overlap);
        let patch = &overlap[5].contact;
        assert!(patch.unsigned_area() > 0.);
        assert!(patch.intersection(&covered).unsigned_area() < EPS);
    }

    #[test]
    fn angle_overlap_and_enforcement_gate_a_shallow_step() {
        let (a, b) = (section(1, 5.), section(2, 5.25));
        let mut opt = Support {
            enabled: true,
            snug: true,
            ..Default::default()
        };
        let found = |opt| !contacts(&b, &a, 0.4, opt).0.is_empty();
        assert!(!found(opt));
        opt.threshold = 60;
        assert!(found(opt));
        opt.threshold = 0;
        assert!(found(opt));
        opt.overlap.value = 20.;
        assert!(!found(opt));
        opt.enforce_layers = 3;
        assert!(found(opt));
        opt.skip_bridges = true;
        assert!(found(opt));
    }

    #[test]
    fn tilt_projects_the_previous_band_in_the_perpendicular_axis() {
        let (mut a, b) = (section(1, 5.), section(2, 5.28));
        let mut opt = Support {
            enabled: true,
            tilt: [0., -30.],
            ..Default::default()
        };
        let patch = contacts(&b, &a, 0.4, opt).bounding_rect().unwrap();
        assert!((patch.min().x - 4.88453).abs() < 1e-6);
        assert!((patch.max().x - 5.28).abs() < 1e-6);
        a.thickness = 0.30;
        assert!(contacts(&b, &a, 0.4, opt).0.is_empty());
        opt.threshold = 0;
        opt.overlap.value = 50.;
        assert!(!contacts(&b, &a, 0.4, opt).0.is_empty());
        opt.tilt[1] = 30.;
        assert!(contacts(&b, &a, 0.4, opt).0.is_empty());
    }

    #[test]
    fn tilt_does_not_snap_a_buried_contact_to_an_exterior_grid_cell() {
        let bands = (0..12).map(|i| section(i, 5.)).collect();
        let opt = Support {
            enabled: true,
            tilt: [-89., 89.],
            ..Default::default()
        };
        let layers = plan(
            &bands,
            settings(),
            opt,
            (Surface::default(), true),
            Annotations::default(),
            (&Default::default(), 0.),
            None,
        )
        .unwrap();
        assert!(layers.iter().all(|l| l.footprint.0.is_empty()));
    }

    #[test]
    fn hybrid_contacts_switch_to_columns_only_for_large_overhangs() {
        let mut opt = Support {
            enabled: true,
            ..Default::default()
        };
        opt.tree.enabled = true;
        opt.tree.style = TreeStyle::Hybrid;
        for (extent, column) in [(23., true), (12., false)] {
            let bands = (0..12)
                .map(|i| section(i, if i < 10 { 5. } else { extent }))
                .collect();
            let layers = plan(
                &bands,
                settings(),
                opt,
                (Surface::default(), true),
                Annotations::default(),
                (&Default::default(), 0.),
                None,
            )
            .unwrap();
            assert!(!layers[1].footprint.0.is_empty());
            assert_eq!(!layers[1].solid_base.0.is_empty(), column);
        }
    }

    #[test]
    fn tree_on_model_requires_a_valid_landing_above_the_bottom_gap() {
        let bands = (0..20)
            .map(|i| section(i, if (2..12).contains(&i) { 5. } else { 22. }))
            .collect();
        let mut opt = Support {
            enabled: true,
            bottom_layers: 2,
            ..Default::default()
        };
        opt.tree.enabled = true;
        opt.tree.organic_angle = 0.;
        let layers = plan(
            &bands,
            settings(),
            opt,
            (Surface::default(), true),
            Annotations::default(),
            (&Default::default(), 0.),
            None,
        )
        .unwrap();
        assert!(layers[..3].iter().all(|l| l.footprint.0.is_empty()));
        assert!(!layers[3].floor.0.is_empty() && !layers[4].floor.0.is_empty());
        opt.plate_only = true;
        assert!(
            plan(
                &bands,
                settings(),
                opt,
                (Surface::default(), true),
                Annotations::default(),
                (&Default::default(), 0.),
                None
            )
            .unwrap()
            .iter()
            .all(|l| l.footprint.0.is_empty())
        );
    }

    #[test]
    fn supports_clipped_to_bed_even_with_a_large_foot() {
        let bands = (0..10)
            .map(|i| section(i, if i < 8 { 5. } else { 24. }))
            .collect();
        let opt = Support {
            enabled: true,
            first_expansion: 20.,
            angle: 30.,
            ..Default::default()
        };
        let s = settings();
        let layers = plan(
            &bands,
            s,
            opt,
            (Surface::default(), true),
            Annotations::default(),
            (&Default::default(), 0.),
            None,
        )
        .unwrap();
        for layer in &layers[..7] {
            let b = layer.footprint.bounding_rect().unwrap();
            assert!(b.min().x >= -EPS && b.min().y >= -EPS);
            assert!(b.max().x <= s.volume.x + EPS && b.max().y <= s.volume.y + EPS);
        }
    }
}
