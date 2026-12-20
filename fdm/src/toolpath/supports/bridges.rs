//! Bridge exclusion and clearance for automatic supports. A cantilever can
//! have bridge fill on the inside and unsupported turns around the edge.
use super::{Band, EPS, LIMIT, Layer, Region, Support, Surface, combine, square_offset, walls};
use crate::{
    bridge::Mask,
    medial::{length, mix},
};
use geo::{
    BooleanOps, BoundingRect, Buffer, CoordsIter, Intersects, Line, MapCoords,
    algorithm::bool_ops::unary_union,
};
use std::collections::VecDeque;

fn bridge_fill(current: &Band, surface: Surface) -> Region {
    let section = &current.section;
    walls::inset(
        &section.fill,
        -section.overlap_pitch * surface.overlap / 100.,
    )
}

// A short bridge may cover part of a cantilever even if the outer
// perimeter turns in mid-air. Compare both dimensions of the fill after
// anchoring it into the previous layer, including the wall overlap.
fn tree_edges(
    current: &Band,
    lower: &Region,
    patch: Region,
    width: f64,
    surface: Surface,
    limit: f64,
) -> Result<Region, String> {
    let section = &current.section;
    let exposed = section.fill.difference(lower);
    if exposed.0.is_empty() {
        return Ok(patch);
    }
    let reach = section.bridge_reach(width);
    let fill = bridge_fill(current, surface);
    let complexity = fill.coords_count() + lower.coords_count() + patch.coords_count();
    let mut budget = 2_000_000usize;
    let mut short = Vec::new();
    for piece in exposed {
        let Some(bounds) = piece.bounding_rect() else {
            continue;
        };
        if bounds.width() >= limit || bounds.height() >= limit {
            continue;
        }
        budget = budget.checked_sub(complexity).ok_or(LIMIT)?;
        if !piece.intersects(&patch) {
            continue;
        }
        let expanded = walls::inset(&Region::new(vec![piece.clone()]), -reach);
        for span in expanded.intersection(&fill) {
            if span.intersects(&piece)
                && span.intersects(lower)
                && span
                    .bounding_rect()
                    .is_some_and(|b| b.width() < limit && b.height() < limit)
            {
                short.push(span);
            }
        }
    }
    Ok(if short.is_empty() {
        patch
    } else {
        patch.difference(&unary_union(&short))
    })
}

enum WallTest {
    Clearance,
    Normal(f64),
    Tree { width: f64, limit: f64, split: bool },
}

// Split each wall at the support boundary. A straight piece
// can carry itself only if extending it by one wall width in both
// directions meets the actual lower slice. For thick-bead clearance
// include the dangling pieces as well, without extending them.
fn wall_areas(
    current: &Band,
    lower: &Region,
    radius: f64,
    test: WallTest,
) -> Result<Region, String> {
    let section = &current.section;
    let nozzle = section.options.nozzle;
    let (cut, extension, max_length) = match test {
        WallTest::Clearance => (nozzle, None, None),
        WallTest::Normal(width) => (nozzle, Some(width), None),
        WallTest::Tree { width, limit, .. } => (width, Some(width), Some(limit)),
    };
    // When overhang walls have already been split, Orca clips their
    // integer-coordinate paths a second time for tree contacts. Approximate
    // those junctions on a layer-local grid so moving the model on the bed
    // does not change the phase of the grid.
    let origin = if matches!(test, WallTest::Tree { split: true, .. }) {
        section.outline().bounding_rect().map(|b| b.min())
    } else {
        None
    };
    let snap = |p: [f64; 2]| {
        const SCALE: f64 = 1_000_000.;
        let Some(origin) = origin else { return p };
        let offset = [origin.x, origin.y];
        [0, 1].map(|i| offset[i] + ((p[i] - offset[i]) * SCALE).round() / SCALE)
    };
    let mut expanded = square_offset(lower, cut * 0.5);
    if origin.is_some() {
        expanded = expanded.map_coords(|p| geo::Coord::from(snap(p.into())));
    }
    let limits = Mask::new(&expanded);
    let lands = extension.map(|_| Mask::new(lower));
    let mut spans = vec![];
    let mut cuts = vec![];
    let mut budget = 2_000_000usize;
    for track in section.walls.iter().flatten() {
        for pair in track.points.windows(2) {
            let (a, b) = (snap(pair[0]), snap(pair[1]));
            let len = length(a, b);
            if len < EPS {
                continue;
            }
            cuts.clear();
            cuts.extend([0., 1.]);
            limits.cuts(Line::new(a, b), &mut cuts);
            budget = budget.checked_sub(cuts.len()).ok_or(LIMIT)?;
            cuts.sort_unstable_by(f64::total_cmp);
            for span in cuts.windows(2) {
                let (start, end) = (span[0], span[1]);
                if (end - start) * len < EPS || limits.contains(mix(a, b, (start + end) * 0.5)) {
                    continue;
                }
                let delta = extension.unwrap_or(0.) / len;
                let (p, q) = (mix(a, b, start - delta), mix(a, b, end + delta));
                if max_length.is_some_and(|max| length(p, q) > max + 0.00001) {
                    continue;
                }
                if lands
                    .as_ref()
                    .is_some_and(|mask| !mask.contains(p) || !mask.contains(q))
                {
                    continue;
                }
                // A rounded cut just outside the supporting slice leaves a
                // short turn. Retain the contact under this wall. Original
                // endpoints have already passed the extension test above.
                if origin.is_some() {
                    let landed = |t| limits.covers(snap(mix(a, b, t)));
                    if (start > 0. && !landed(start)) || (end < 1. && !landed(end)) {
                        continue;
                    }
                }
                let area = Line::new(p, q).buffer(radius);
                budget = budget.checked_sub(area.coords_count()).ok_or(LIMIT)?;
                spans.extend(area.0);
            }
        }
    }
    Ok(unary_union(&spans))
}

pub(super) fn remaining(
    current: &Band,
    lower: &Region,
    mut patch: Region,
    width: f64,
    surface: Surface,
    bottom: bool,
    max_length: Option<f64>,
) -> Result<Region, String> {
    if bottom && !current.section.fill.0.is_empty() {
        // The patch already excludes the previous section. Only the
        // unsupported part of the fill mask can intersect it.
        patch = if let Some(limit) = max_length {
            tree_edges(current, lower, patch, width, surface, limit)?
        } else {
            patch.difference(&bridge_fill(current, surface))
        };
    }
    if patch.0.is_empty() {
        return Ok(patch);
    }
    let bead = surface.bridge_bead(
        false,
        current.section.options.nozzle,
        width,
        current.thickness,
    );
    let (test, margin) = match max_length {
        Some(limit) => (
            WallTest::Tree {
                width,
                limit,
                split: surface.external.detect_walls,
            },
            0.00001,
        ),
        None => (WallTest::Normal(width), 0.001),
    };
    let radius = 0.5 * bead.width.max(bead.spacing) + margin;
    let spans = wall_areas(current, lower, radius, test)?;
    Ok(if spans.0.is_empty() {
        patch
    } else {
        patch.difference(&spans)
    })
}

// A round strand may extend below the nominal bottom of the object
// layer. Trim the projected columns after assigning interface depths so
// the lost roof layer isn't replaced by a denser layer farther down.
pub(super) fn trim_thick(
    bands: &VecDeque<Band>,
    layers: &mut [Layer],
    opt: Support,
    surface: Surface,
    nominal: f64,
    bottom: bool,
) -> Result<(), String> {
    let mut budget = 2_000_000usize;
    for i in 1..bands.len() {
        let current = &bands[i];
        let lower = bands[i - 1].section.outline();
        let nozzle = current.section.options.nozzle;
        let width = current.section.options.outer_width.unwrap_or(nominal);
        let bead = surface.bridge_bead(false, nozzle, width, current.thickness);
        if bead.width <= current.thickness + EPS || lower == current.section.outline() {
            continue;
        }
        let floor = current.top - bead.width;
        let mut masks = [None, None];
        let ceiling = bands[i - 1].top - opt.top_gap + EPS;
        let end = bands.partition_point(|band| band.top <= ceiling);
        for j in (0..end).rev() {
            let z = bands[j].top;
            if z <= floor - opt.top_gap + EPS {
                break;
            }
            if layers[j].footprint.0.is_empty() {
                continue;
            }
            let overlap = z > floor + EPS;
            let mask = &mut masks[usize::from(overlap)];
            let trim = if let Some(area) = mask {
                area
            } else {
                let mut area = Region::empty();
                if bottom && !current.section.fill.0.is_empty() {
                    let fill = bridge_fill(current, surface).difference(lower);
                    if !fill.0.is_empty() {
                        area = square_offset(&fill, if overlap { opt.xy } else { 0.2 });
                    }
                }
                if surface.external.detect_walls {
                    combine(
                        &mut area,
                        &wall_areas(
                            current,
                            lower,
                            bead.width * 0.5 + opt.xy,
                            WallTest::Clearance,
                        )?,
                    );
                }
                mask.insert(area)
            };
            if !trim.0.is_empty() {
                let layer = &mut layers[j];
                layer.footprint = layer.footprint.difference(trim);
                budget = budget
                    .checked_sub(layer.footprint.coords_count())
                    .ok_or(LIMIT)?;
            }
        }
    }
    Ok(())
}
