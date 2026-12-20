//! Solid elbows and tees too narrow for the ordinary line pattern.
//! Work in the scan frame, before expanding the perimeter overlap.
use super::{Fill, Region, TOL, Track, walls};
use crate::{dimensions, medial::skeleton};
use geo::{Area, BooleanOps, BoundingRect, Contains, Coord, MultiPolygon, Polygon, Rect, Rotate};

struct Arms {
    span: f64,
    center: Coord,
    tips: [bool; 4],
}

impl Arms {
    // Look for equal terminal widths on two perpendicular axes. Require
    // both complete strips and allow only the fillets between them.
    fn measure(area: &Region, bounds: Rect, limit: f64) -> Option<Self> {
        let (lo, hi) = (bounds.min(), bounds.max());
        let mut tips = [false; 4];
        let mut center = [None, None];
        let mut span = None;
        for l in area.0[0].exterior().lines() {
            let (a, b) = (l.start, l.end);
            let (side, mid, width) = if (a.x - b.x).abs() < TOL {
                let i = if (a.x - lo.x).abs() < TOL {
                    0
                } else if (a.x - hi.x).abs() < TOL {
                    1
                } else {
                    continue;
                };
                (i, (a.y + b.y) * 0.5, (a.y - b.y).abs())
            } else if (a.y - b.y).abs() < TOL {
                let i = if (a.y - lo.y).abs() < TOL {
                    2
                } else if (a.y - hi.y).abs() < TOL {
                    3
                } else {
                    continue;
                };
                (i, (a.x + b.x) * 0.5, (a.x - b.x).abs())
            } else {
                continue;
            };
            if width >= limit {
                continue;
            }
            if tips[side]
                || (width - *span.get_or_insert(width)).abs() > TOL
                || (mid - *center[side / 2].get_or_insert(mid)).abs() > TOL
            {
                return None;
            }
            tips[side] = true;
        }
        let span = span?;
        let center = Coord {
            x: center[1]?,
            y: center[0]?,
        };
        let r = span * 0.5;
        let horizontal = Rect::new((lo.x, center.y - r), (hi.x, center.y + r)).to_polygon();
        let vertical = Rect::new((center.x - r, lo.y), (center.x + r, hi.y)).to_polygon();
        let cross = horizontal.union(&vertical);
        // Each end is independently rounded to the mesh grid. Compare
        // area errors against a tolerance strip along both arm lengths.
        let tolerance = TOL * (bounds.width() + bounds.height());
        if cross.difference(area).unsigned_area() > tolerance {
            return None;
        }
        // Additional material must be confined to the rounded junction.
        let margin = limit + r;
        let local = Rect::new(
            (center.x - margin, center.y - margin),
            (center.x + margin, center.y + margin),
        );
        if area
            .difference(&cross)
            .difference(&local.to_polygon())
            .unsigned_area()
            > tolerance
        {
            return None;
        }
        Some(Self { span, center, tips })
    }
}

struct Beads {
    count: usize,
    step: f64,
    middle: f64,
}

impl Beads {
    fn new(span: f64, fill: &Fill) -> Option<Self> {
        let Fill {
            pitch,
            width,
            height,
            nozzle,
        } = *fill;
        let ratio = 0.85 * nozzle / width;
        let split = 1. + (2. * ratio - 1.).clamp(0.01, 0.99);
        let add = 2. + ratio.clamp(0.01, 0.99);
        let correction = width - pitch;
        let (count, step, middle) = if span < 0.25 * nozzle {
            return None;
        } else if span < split * pitch {
            (1, 0., span.max(0.85 * nozzle))
        } else if span < add * pitch {
            (2, span * 0.5, 0.)
        } else if span < (2. + split) * pitch {
            (3, pitch, span - 2. * pitch)
        } else {
            return None;
        };
        if count > 1 && step + correction < height || count != 2 && middle + correction < height {
            return None;
        }
        Some(Self {
            count,
            step,
            middle,
        })
    }
}

// Probe the opening used for short-line detection. At a tee there may
// still be a wide row through the junction, even if all three arms vanish
// under erosion. Limit acute miters before growing that small core back.
fn junction(area: &Region, bounds: Rect, overlap: f64, pitch: f64) -> Option<Rect> {
    let mut core = walls::inset(area, 2. * pitch - overlap);
    if core.0.len() != 1 {
        return None;
    }
    dimensions::clean_offset(&mut core);
    core.0[0].exterior_mut(dimensions::bevel_sharp);
    let open = walls::inset(&core, -3. * pitch).intersection(&walls::inset(area, -overlap));
    let scan = walls::inset(&open, 0.5 * pitch);
    let [poly] = scan.0.as_slice() else {
        return None;
    };
    let mut first = None;
    let mut wide = None;
    let mut end = 0.;
    let top = bounds.max().y + overlap;
    for i in 1..=((bounds.height() + 2. * overlap) / pitch).floor() as usize {
        let y = top - i as f64 * pitch;
        let mut hits = poly.exterior().lines().filter_map(|line| {
            let (a, b) = (line.start, line.end);
            ((a.y <= y) != (b.y <= y)).then(|| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
        });
        let Some(x) = hits.next() else {
            continue;
        };
        let u = hits.next()?;
        if hits.next().is_some() {
            return None;
        }
        if (u - x).abs() <= pitch {
            continue;
        }
        first.get_or_insert(y);
        if (u - x).abs() >= 4. {
            wide = Some((x.min(u), x.max(u)));
            end = y;
        }
    }
    let (left, right) = wide?;
    Some(Rect::new(
        (left - 0.5 * pitch, end - 0.5 * pitch),
        (right + 0.5 * pitch, first? + 0.5 * pitch),
    ))
}

fn shell(area: &Region, step: f64, correction: f64) -> Option<Track> {
    let mut center = walls::inset(area, 0.5 * step);
    dimensions::clean_offset(&mut center);
    let [poly] = center.0.as_slice() else {
        return None;
    };
    if !poly.interiors().is_empty() {
        return None;
    }
    Some(Track::uniform(
        poly.exterior().0.iter().copied().map(Into::into).collect(),
        step + correction,
    ))
}

// A projected vertical shell can lose the redundant vertices of the
// source fill. Recognize an isolated, uniform L on its own outline,
// independent of which layer supplied the polygon.
pub(in crate::toolpath) fn uniform_elbow(
    poly: &Polygon,
    pitch: f64,
    width: f64,
    height: f64,
    options: &walls::WallSettings,
) -> Option<Vec<Track>> {
    let ring = poly.exterior();
    if !(7..=25).contains(&ring.0.len()) || !poly.interiors().is_empty() {
        return None;
    }
    let ring = super::projection(ring);
    let elbow = walls::frame::Elbow::fit(&ring)?;
    if elbow.x.min(elbow.y) < elbow.span + 4. * pitch {
        return None;
    }
    let beads = Beads::new(
        elbow.span,
        &Fill {
            pitch,
            width,
            height,
            nozzle: options.nozzle,
        },
    )?;
    if beads.count == 1 && elbow.span > pitch {
        let mut line = elbow.medial_line(0., width - pitch, elbow.span * 0.5)?;
        walls::clip_fill_end(&mut line, options.nozzle * options.seam_gap / 100.);
        return (!line.widths.is_empty()).then_some(vec![line]);
    }
    if beads.count != 2 {
        return None;
    }
    let area = MultiPolygon(vec![Polygon::new(ring, vec![])]);
    Some(vec![shell(&area, beads.step, width - pitch)?])
}

// Join a straight arm to the first intersection of its centerline
// with the small loop at the junction. The width ramps on the loop,
// leaving the long, parallel part of the arm at constant flow.
fn spokes(
    bounds: Rect,
    arms: &Arms,
    core: &Region,
    ring: &mut Track,
    width: f64,
) -> Option<Vec<Track>> {
    let mut tracks = Vec::new();
    for (i, present) in arms.tips.iter().enumerate() {
        if !present {
            continue;
        }
        let axis = i / 2;
        let cross = 1 - axis;
        let mut tip: [f64; 2] = arms.center.into();
        let lower: [f64; 2] = bounds.min().into();
        let upper: [f64; 2] = bounds.max().into();
        tip[axis] = if i % 2 == 0 {
            lower[axis] + 0.5 * arms.span
        } else {
            upper[axis] - 0.5 * arms.span
        };
        let (edge, foot) = ring
            .points
            .windows(2)
            .enumerate()
            .filter_map(|(j, p)| {
                let (a, b) = (p[0], p[1]);
                if (b[cross] - a[cross]).abs() < TOL {
                    return None;
                }
                let t = ((tip[cross] - a[cross]) / (b[cross] - a[cross])).clamp(0., 1.);
                let mut foot = crate::medial::mix(a, b, t);
                if (foot[cross] - tip[cross]).abs() < TOL {
                    foot[cross] = tip[cross];
                }
                ((foot[cross] - tip[cross]).abs() < 0.5 * width).then_some((j, foot))
            })
            .min_by(|(_, a), (_, b)| {
                (a[cross] - tip[cross])
                    .abs()
                    .total_cmp(&(b[cross] - tip[cross]).abs())
                    .then_with(|| {
                        (a[axis] - tip[axis])
                            .abs()
                            .total_cmp(&(b[axis] - tip[axis]).abs())
                    })
            })?;
        if (tip[axis] - foot[axis]).abs() < width || !core.contains(&geo::Line::new(tip, foot)) {
            return None;
        }
        walls::split_cap(ring, edge, foot, width, 0.4, core);
        let mut line = vec![tip];
        if (foot[cross] - tip[cross]).abs() > TOL {
            let mut bend = tip;
            bend[axis] = foot[axis] + (tip[axis] - foot[axis]).signum() * width * 0.5;
            if !core.contains(&geo::Line::new(bend, foot)) {
                return None;
            }
            line.push(bend);
        }
        line.push(foot);
        tracks.push(Track::uniform(line, width));
    }
    Some(tracks)
}

fn whole(
    area: &Region,
    bounds: Rect,
    arms: &Arms,
    beads: &Beads,
    fill: &Fill,
) -> Option<Vec<Track>> {
    let correction = fill.width - fill.pitch;
    let mut paths = Vec::new();
    let mut residual = if beads.step == 0. {
        area.clone()
    } else {
        // A pair consumes the full arm. Erode past a possible grid
        // mismatch so it cannot leave a long sliver in the junction.
        walls::inset(area, beads.step + if beads.count == 2 { TOL } else { 0. })
    };
    dimensions::clean_offset(&mut residual);
    let split = (1.7 * fill.nozzle / fill.width).clamp(1.01, 1.99) * fill.pitch;
    let (mut center, _) = walls::separate(&residual, 0.5 * split);
    dimensions::clean_offset(&mut center);
    if let Some(mut ring) = shell(&center, fill.pitch, correction) {
        if beads.count != 2 {
            paths = spokes(
                bounds,
                arms,
                &residual,
                &mut ring,
                beads.middle + correction,
            )?;
        }
        paths.push(ring);
    } else {
        for poly in &residual {
            paths.extend(
                skeleton(
                    poly,
                    0.25 * fill.nozzle,
                    split * 1.5,
                    (0.85 * fill.nozzle + correction).max(fill.height),
                    -correction,
                    fill.pitch * 0.5,
                )
                .ok()?,
            );
        }
        if paths.is_empty() && beads.count != 2 {
            return None;
        }
    }
    if beads.count != 1 {
        paths.push(shell(area, beads.step, correction)?);
    }
    Some(paths)
}

fn strip(rect: Rect, beads: &Beads, fill: &Fill, tracks: &mut Vec<Track>) -> Option<()> {
    let correction = fill.width - fill.pitch;
    let r = 0.5 * rect.width().min(rect.height());
    let m = rect.center();
    if rect.width().max(rect.height()) < 2. * r + fill.pitch {
        return None;
    }
    if beads.count != 2 {
        let ends = if rect.width() > rect.height() {
            vec![[rect.min().x + r, m.y], [rect.max().x - r, m.y]]
        } else {
            vec![[m.x, rect.min().y + r], [m.x, rect.max().y - r]]
        };
        tracks.push(Track::uniform(ends, beads.middle + correction));
    }
    if beads.count != 1 {
        tracks.push(shell(
            &MultiPolygon(vec![rect.to_polygon()]),
            beads.step,
            correction,
        )?);
    }
    Some(())
}

fn divided(
    area: &Region,
    bounds: Rect,
    arms: &Arms,
    beads: &Beads,
    cut: Rect,
    overlap: f64,
    fill: &Fill,
) -> Option<(Vec<Track>, Region)> {
    let (lo, hi) = (bounds.min(), bounds.max());
    let (a, b) = (cut.min(), cut.max());
    let (x, y) = (arms.center.x, arms.center.y);
    let r = 0.5 * arms.span;
    if !(a.x < x - r && b.x > x + r && b.y > y + r && a.y >= lo.y && a.y <= y) {
        return None;
    }
    // The junction must leave a straight run beyond both end turns.
    let minimum = arms.span + fill.pitch;
    if a.x - lo.x < minimum || hi.x - b.x < minimum || hi.y - b.y < minimum {
        return None;
    }
    let mut tracks = Vec::new();
    for rect in [
        Rect::new(lo, (a.x, y + r).into()),
        Rect::new((b.x, lo.y), (hi.x, y + r)),
        Rect::new((x - r, b.y), (x + r, hi.y)),
    ] {
        strip(rect, beads, fill, &mut tracks)?;
    }
    // The last detected row can leave one open bead across the base.
    let gap = a.y - lo.y;
    if gap >= 0.25 * fill.nozzle {
        let base = Beads::new(gap, fill)?;
        if base.count != 1 {
            return None;
        }
        strip(Rect::new((a.x, lo.y), (b.x, a.y)), &base, fill, &mut tracks)?;
    }
    let d = 0.5 * fill.pitch;
    let mask = Rect::new((a.x - d, a.y - d), (b.x + d, b.y + d)).to_polygon();
    let mut regular = walls::inset(area, -overlap).intersection(&mask);
    dimensions::clean_offset(&mut regular);
    Some((tracks, regular))
}

pub(super) fn plan(
    area: &Region,
    bounds: Rect,
    overlap: f64,
    fill: &Fill,
) -> Option<(Vec<Track>, Region)> {
    let arms = Arms::measure(area, bounds, 4. * fill.pitch - 2. * overlap)?;
    let beads = Beads::new(arms.span, fill)?;
    if arms.tips == [true, true, false, true]
        && let Some(cut) = junction(area, bounds, overlap, fill.pitch)
        && let Some(pair) = divided(area, bounds, &arms, &beads, cut, overlap, fill)
    {
        return Some(pair);
    }
    Some((
        whole(area, bounds, &arms, &beads, fill)?,
        MultiPolygon(vec![]),
    ))
}

// If the scan runs diagonally across both arms there is no horizontal
// end cap in its frame. Solve the thin island in its own coordinates.
pub(super) fn oblique(poly: &Polygon, overlap: f64, fill: &Fill) -> Option<Vec<Track>> {
    let side = poly
        .exterior()
        .lines()
        .map(|l| l.end - l.start)
        .max_by(|a, b| a.x.hypot(a.y).total_cmp(&b.x.hypot(b.y)))?;
    let angle = side.y.atan2(side.x);
    let aligned = poly.rotate_around_point(-angle.to_degrees(), geo::Point::new(0., 0.));
    let bounds = aligned.bounding_rect()?;
    let area = MultiPolygon(vec![aligned]);
    let arms = Arms::measure(&area, bounds, 4. * fill.pitch - 2. * overlap)?;
    let beads = Beads::new(arms.span, fill)?;
    let mut tracks = whole(&area, bounds, &arms, &beads, fill)?;
    let (sin, cos) = angle.sin_cos();
    for p in tracks.iter_mut().flat_map(|t| &mut t.points) {
        let [x, y] = *p;
        *p = [x * cos - y * sin, y * cos + x * sin];
    }
    Some(tracks)
}
