//! Separate short diagonal strokes at the corners of rectangles and
//! along the sides of frames from the longer rows between them.
use super::super::{EXPORT_STEP, anchors, corners::Bores};
use super::{Region, TOL, Track, frame_section, walls};
use geo::{BooleanOps, BoundingRect, Coord, MapCoords, MultiPolygon, Polygon, Rect};

pub(in crate::toolpath) struct Split {
    pub before: Vec<Track>,
    pub regular: Region,
    pub after: Vec<Track>,
}

pub(in crate::toolpath) fn split(
    poly: &Polygon,
    angle: f64,
    overlap: f64,
    pitch: f64,
    width: f64,
    nozzle: f64,
    bores: Option<&Bores>,
) -> Option<Split> {
    let rectangle = poly.interiors().is_empty();
    let (corners, span) = if rectangle {
        let points: [Coord; 5] = poly.exterior().0.as_slice().try_into().ok()?;
        if !walls::rectangle(&points.map(Into::into)) {
            return None;
        }
        let span = walls::frame::norm(points[1] - points[0])
            .min(walls::frame::norm(points[2] - points[1]));
        (walls::frame::axes(&points), span)
    } else {
        frame_section(poly, pitch)?
    };
    let (sin, cos) = angle.to_radians().sin_cos();
    let u = corners[0].u;
    let along = (u.x * cos + u.y * sin).abs();
    if (along - std::f64::consts::FRAC_1_SQRT_2).abs() > TOL || span + 2. * overlap <= 4. * pitch {
        return None;
    }
    let rotate = |p: Coord| Coord {
        x: p.x * cos + p.y * sin,
        y: p.y * cos - p.x * sin,
    };
    let restore = |p: Coord| Coord {
        x: p.x * cos - p.y * sin,
        y: p.y * cos + p.x * sin,
    };
    let (area, bore) = match poly.interiors() {
        [] => (MultiPolygon(vec![poly.clone()]), None),
        [hole] => {
            let (hole, radius) = bores
                .and_then(|b| b.frame_hole(&corners, span))
                .unwrap_or_else(|| (hole.clone(), 0.));
            let limit = hole.map_coords(rotate).bounding_rect()?.min().y;
            (
                MultiPolygon(vec![Polygon::new(poly.exterior().clone(), vec![hole])]),
                Some((limit, radius)),
            )
        }
        _ => return None,
    };
    let expanded = walls::inset(&area, -overlap).map_coords(rotate);
    let b = expanded.bounding_rect()?;
    let count = b.height() / pitch;
    if !(8. ..=512.).contains(&count) || (!rectangle && count < 10.) {
        return None;
    }
    let inner = walls::inset(&expanded, 0.5 * pitch);
    let [scan] = inner.0.as_slice() else {
        return None;
    };
    if scan.interiors().len() != poly.interiors().len() {
        return None;
    };
    let top = b.max().y;
    let mut runs = Vec::new();
    let mut start = None;
    let mut tail = None;
    let mut end = 0;
    let mut long_rows = 0;
    let mut first_long = None;
    // Probe at the nominal pitch, from the high edge in the fill
    // coordinate system. Ignore strokes shorter than a single pitch.
    let mut hits = Vec::with_capacity(4);
    for i in 0..count.ceil() as usize {
        let y = top - i as f64 * pitch;
        hits.clear();
        hits.extend(
            scan.exterior()
                .lines()
                .chain(scan.interiors().iter().flat_map(|hole| hole.lines()))
                .filter_map(|line| {
                    let (a, b) = (line.start, line.end);
                    ((a.y <= y) != (b.y <= y)).then(|| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
                }),
        );
        hits.sort_by(f64::total_cmp);
        if let [a, b] = hits.as_slice() {
            if b - a > pitch {
                start.get_or_insert(i);
                end = i;
                if b - a < 4. {
                    tail.get_or_insert(i);
                } else {
                    long_rows += 1;
                    first_long.get_or_insert(i);
                    tail = None;
                }
            }
            continue;
        }
        if hits.is_empty() {
            continue;
        }
        tail = None;
        let [a, b, c, d] = hits.as_slice() else {
            continue;
        };
        if (b - a).max(d - c) >= 4. || (b - a).min(d - c) <= pitch {
            continue;
        }
        if let Some((_, end)) = runs.last_mut()
            && *end + 1 == i
        {
            *end = i;
        } else {
            runs.push((i, i));
        }
    }
    let band = |a: f64, bottom: f64| {
        Rect::new(
            (b.min().x - pitch, top - a * pitch),
            (b.max().x + pitch, top - bottom * pitch),
        )
        .to_polygon()
    };
    let mut tracks = Vec::new();
    let mut regular = expanded;
    // The vibration filter in Fill.cpp allows two intervening long
    // rows. On a uniform diagonal frame both sides are scanned at
    // once. Independent runs need separate masks and use the fallback.
    if let &[(a, b), (c, d)] = runs.as_slice()
        && c - b <= 3
    {
        runs = vec![(a, d)];
    }
    if let &[(first, last)] = runs.as_slice()
        && last - first >= 5
    {
        // Keep the first two strokes bordering a long row. After
        // six consecutive short strokes the remaining run is routed
        // as concentric fill. Never span across the end of the bore.
        let (limit, radius) = bore?;
        let first = first + 2;
        let limit = (top - limit) / pitch;
        let last = last.min((limit - 0.5).floor() as usize);
        if last <= first {
            return None;
        }
        let pocket =
            area.intersection(&band(first as f64 - 0.5, last as f64 + 0.5).map_coords(restore));
        if pocket.0.len() != 2 {
            return None;
        }
        regular = regular.difference(&band(first as f64, last as f64));
        for piece in pocket {
            let corner = corners
                .iter()
                .find(|c| {
                    radius > 0.
                        && piece
                            .exterior()
                            .0
                            .iter()
                            .any(|p| walls::frame::norm(*p - c.origin) < TOL)
                })
                .map(|c| (c, radius));
            tracks.extend(beads(piece, span, pitch, width, nozzle, corner)?);
        }
    } else if !runs.is_empty() {
        return None;
    }
    // A free end has no following long row to support it. Keep two
    // of its short strokes, then fill the clipped tip independently.
    let mut first = start?;
    // At the leading corner a run of six short strokes is removed
    // all the way back to its free end (Fill.cpp, propagate_line_node_remove).
    if rectangle && first_long? - first > 5 {
        first = first_long?;
    }
    let last = end.min(tail? + 1);
    // If the two ends are connected by at most two long strokes,
    // the vibration filter can combine them into one narrow region.
    if last <= first + 2 || rectangle && long_rows <= 2 {
        return None;
    }
    let mut after = Vec::new();
    for (a, b) in [(-1., first as f64 - 0.5), (last as f64 + 0.5, count + 1.)] {
        let mut cap = area.intersection(&band(a, b).map_coords(restore));
        crate::dimensions::clean_offset(&mut cap);
        cap_beads(&cap, pitch, width, nozzle, &mut tracks)?;
        // The probe runs opposite to the raster. On a solid rectangle
        // finish the first cap after the regular rows to avoid crossing
        // the whole island twice. Start each cap on the innermost bead.
        if rectangle {
            tracks.reverse();
            if a < 0. {
                after = std::mem::take(&mut tracks);
            }
        }
    }
    regular = regular.intersection(&band(first as f64 - 1., last as f64 + 1.));
    if regular.0.is_empty() {
        return None;
    }
    // Rounded G-code cannot represent consecutive sub-micron
    // segments in the medial axis. Keep the width of the next move.
    for track in tracks.iter_mut().chain(&mut after) {
        let mut index = 0;
        for i in 0..track.widths.len() {
            if super::length(track.points[index], track.points[i + 1]) < EXPORT_STEP {
                continue;
            }
            track.widths[index] = track.widths[i];
            index += 1;
            track.points[index] = track.points[i + 1];
        }
        if index == 0 {
            return None;
        }
        track.points.truncate(index + 1);
        track.widths.truncate(index);
    }
    Some(Split {
        before: tracks,
        regular: regular.map_coords(restore),
        after,
    })
}

// A clipped corner is a right triangle. All its offsets are similar
// triangles about the incenter. The final bead may be a small open loop.
fn cap_beads(
    cap: &Region,
    pitch: f64,
    width: f64,
    nozzle: f64,
    tracks: &mut Vec<Track>,
) -> Option<()> {
    let [poly] = cap.0.as_slice() else {
        return None;
    };
    let [p, q, r, _] = poly.exterior().0.as_slice() else {
        return None;
    };
    let norm = walls::frame::norm;
    let (u, v, w) = (norm(*q - *r), norm(*r - *p), norm(*p - *q));
    let center = (*p * u + *q * v + *r * w) / (u + v + w);
    let radius = 0.5 * (u + v + w) - u.max(v).max(w);
    if radius < 0.5 * pitch {
        return None;
    }
    let mut remaining = radius;
    while remaining >= 0.5 * pitch {
        if 2. * remaining < pitch * (1. + (2. * 0.85 * nozzle / width - 1.).clamp(0.01, 0.99)) {
            tracks.push(walls::center_loop(
                center,
                2. * remaining,
                width - pitch,
                Default::default(),
                true,
            ));
            break;
        }
        let step = if 2. * remaining < pitch * (2. + (0.85 * nozzle / width).clamp(0.01, 0.99)) {
            remaining
        } else {
            pitch
        };
        let points = [p, q, r, p]
            .map(|x| (center + (*x - center) * ((remaining - 0.5 * step) / radius)).into());
        tracks.push(Track::uniform(points.to_vec(), width + step - pitch));
        remaining -= step;
    }
    Some(())
}

// Apply the 85% minimum bead from FillConcentricInternal to the
// innermost pair or the single line remaining between the outer loops.
fn beads(
    poly: Polygon,
    span: f64,
    pitch: f64,
    width: f64,
    nozzle: f64,
    fillet: Option<(&walls::frame::Corner, f64)>,
) -> Option<Vec<Track>> {
    let ratio = 0.85 * nozzle / width;
    let n = (span / pitch).floor() as usize;
    let threshold = if n.is_multiple_of(2) {
        ratio
    } else {
        2. * ratio - 1.
    };
    let n = n + usize::from(span / pitch - n as f64 >= threshold.clamp(0.01, 0.99));
    if !(4..=32).contains(&n) {
        return None;
    }
    let area = MultiPolygon(vec![poly]);
    let mut tracks = Vec::new();
    let correction = width - pitch;
    for i in 0..n / 2 {
        let inset = i as f64 * pitch;
        let spacing = if 2 * i + 2 == n {
            0.5 * span - inset
        } else {
            pitch
        };
        let shell = walls::inset(&area, inset + 0.5 * spacing);
        let [ring] = shell.0.as_slice() else {
            return None;
        };
        let points = ring.exterior().0.iter().map(|p| (*p).into()).collect();
        tracks.push(Track::uniform(points, spacing + correction));
    }
    if !n.is_multiple_of(2) {
        let inset = (n / 2) as f64 * pitch;
        let middle = span - 2. * inset;
        let rem = walls::inset(&area, inset);
        let [core] = rem.0.as_slice() else {
            return None;
        };
        if let Some((c, radius)) = fillet {
            let corner = walls::frame::Corner {
                origin: c.at(inset, inset),
                u: c.u,
                v: c.v,
            };
            if let Some(bend) =
                rounded_bend(&corner, radius + inset, core, middle, pitch, width, nozzle)
            {
                tracks.extend(bend);
                return Some(tracks);
            }
        }
        let mut paths = crate::medial::skeleton(
            core,
            0.25 * nozzle,
            4. * pitch,
            0.85 * nozzle + correction,
            -correction,
            0.5 * pitch,
        )
        .ok()?;
        if paths.is_empty() {
            return None;
        }
        crate::medial::remove_covered_spurs(&mut paths);
        if let Some(bend) = bend_loop(&rem, &paths, middle, pitch, width, nozzle) {
            paths = bend;
        }
        for w in paths.iter_mut().flat_map(|t| t.widths.iter_mut()) {
            *w = w.min(2. * width);
        }
        tracks.extend(paths);
    }
    Some(tracks)
}

// At a rounded bore a single line can widen into a pair at the
// bend. Cut both arms back by the sum of the two half pitches.
fn bend_loop(
    rem: &Region,
    paths: &[Track],
    middle: f64,
    pitch: f64,
    width: f64,
    nozzle: f64,
) -> Option<Vec<Track>> {
    use geo::{Buffer, LineString, MultiLineString};

    let correction = width - pitch;
    let peak = paths
        .iter()
        .flat_map(|t| t.widths.iter().copied())
        .fold(0., f64::max)
        - correction;
    let step = peak * 0.5;
    if step <= middle || step < 0.85 * nozzle || step + correction > 2. * width {
        return None;
    }
    let shell = walls::inset(rem, step * 0.5);
    let [ring] = shell.0.as_slice() else {
        return None;
    };
    let width = middle.max(0.85 * nozzle);
    let clearance = ring.buffer(0.5 * (step + width));
    let line = MultiLineString(
        paths
            .iter()
            .map(|p| LineString::from(p.points.clone()))
            .collect(),
    );
    let clipped = clearance.clip(&line, true);
    // Clipping can split an arm at a tangent even when no material
    // was removed there. Join exact degree-two contacts before
    // counting arms, keeping real gaps and branches separate.
    let arms = if clipped.0.len() > 2 {
        anchors::rejoin(clipped)
    } else {
        clipped.0
    };
    if arms.len() != 2 {
        return None;
    }
    let mut tracks = Vec::new();
    for arm in arms {
        let t = Track::uniform(
            arm.0.into_iter().map(Into::into).collect(),
            width + correction,
        );
        if t.length() < pitch {
            return None;
        }
        tracks.push(t);
    }
    tracks.push(Track::uniform(
        ring.exterior().0.iter().map(|p| (*p).into()).collect(),
        step + correction,
    ));
    Some(tracks)
}

// A single central bead can become a pair or a pair with a short
// middle bead in the elbow. Work from the four verified tangencies
// of the original bore, before polygon offsets discretize the arc.
fn rounded_bend(
    corner: &walls::frame::Corner,
    radius: f64,
    core: &Polygon,
    middle: f64,
    pitch: f64,
    width: f64,
    nozzle: f64,
) -> Option<Vec<Track>> {
    use std::f64::consts::{FRAC_PI_6, SQRT_2};
    let reach = radius + middle;
    // The disk touches both perpendicular sides and the fillet.
    let r = (SQRT_2 * reach - radius) / (1. + SQRT_2);
    let diameter = 2. * (r - pitch);
    let ratio = 0.85 * nozzle / width;
    let split = pitch * (1. + (2. * ratio - 1.).clamp(0.01, 0.99));
    // Both thresholds act on the centerline spacing. A narrow
    // middle bead may have less than one pitch on the straight.
    let minimum = pitch * ratio.clamp(0.01, 0.99);
    let triple = diameter >= minimum;
    if middle < minimum || middle >= split || r <= middle || diameter >= split {
        return None;
    }

    // Only use the analytic turn if both straight runs reach the
    // tangencies. A diagonal cut can shorten one or both arms.
    let half = 0.5 * middle;
    // The bisector stops half a bead from the diagonal clipping
    // line. Project that distance onto the axis of each arm.
    let end = |u: Coord, v: Coord| {
        let map = |p: Coord| {
            let d = p - corner.origin;
            (d.x * u.x + d.y * u.y, d.x * v.x + d.y * v.y)
        };
        core.exterior().lines().find_map(|line| {
            let (x, y) = map(line.start);
            let (a, b) = map(line.end);
            if (y < half) == (b < half) || (y - b).abs() < TOL {
                return None;
            }
            let run = x + (a - x) * (half - y) / (b - y)
                - half * walls::frame::norm(line.delta()) / (b - y).abs();
            (run > reach + pitch).then_some(run)
        })
    };
    let x = end(corner.u, corner.v)?;
    let y = end(corner.v, corner.u)?;
    let correction = width - pitch;
    let flat = middle + correction;
    let offset = 0.5 * if triple { pitch } else { r };
    let at = |x, y| corner.at(x, y).into();
    // FillConcentricInternal uses a 10 degree transition and a
    // 0.4 mm ramp, independently of the outer wall settings.
    let (sin, cos) = 5_f64.to_radians().sin_cos();
    let turn = reach - (radius + half) * sin;
    let side = reach - (radius + half) * cos;
    let (sin, cos) = FRAC_PI_6.sin_cos();
    let inner = radius + offset;
    let (near, far) = (reach - inner * cos, reach - inner * sin);
    let apex = reach - inner / SQRT_2;
    if !(offset < near && near < apex && apex < far && far < turn && r < turn) {
        return None;
    }
    if !triple {
        // The two beads divide the maximum diameter equally. Stop
        // each arm at tangency to the tip of the closed pair.
        let tip = reach - (inner * inner - (reach - offset).powi(2)).sqrt();
        let stop = tip + (middle * r).sqrt();
        if !(far < tip && tip < stop && stop < reach) {
            return None;
        }
        let points = [
            (tip, offset),
            (offset, offset),
            (offset, tip),
            (near, far),
            (apex, apex),
            (far, near),
            (tip, offset),
        ];
        return Some(vec![
            Track::uniform(vec![at(x, half), at(stop, half)], flat),
            Track::uniform(vec![at(half, y), at(half, stop)], flat),
            Track::uniform(points.map(|(x, y)| at(x, y)).to_vec(), r + correction),
        ]);
    }

    // A third bead takes the remaining diameter. Return both sides
    // of the fork to the nominal pitch before reaching the central dot.
    let a = at(turn, side);
    let b = at(side, turn);
    let mut ring = Track::uniform(vec![a], flat);
    let ramp = (turn - 0.4).max(r);
    ring.ramp(at(ramp, offset), flat, width);
    ring.ramp(at(offset, offset), width, width);
    ring.ramp(at(offset, ramp), width, width);
    ring.ramp(b, width, flat);
    ring.ramp(at(near, far), flat, width);
    ring.ramp(at(apex, apex), width, width);
    ring.ramp(at(far, near), width, width);
    ring.ramp(a, width, flat);
    Some(vec![
        Track::uniform(vec![at(x, half), at(reach, half), a], flat),
        Track::uniform(vec![at(half, y), at(half, reach), b], flat),
        ring,
        walls::center_loop(
            corner.at(r, r),
            diameter,
            correction,
            Default::default(),
            true,
        ),
    ])
}
