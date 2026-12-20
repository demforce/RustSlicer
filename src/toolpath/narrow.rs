//! Route a run of short strokes at the end of a solid region as nested
//! beads, leaving the wider part of the same island on its normal raster.
use super::{Move, Point2, Region, Role, Track, length, narrow_tracks, seams, walls};
use geo::{
    Area, BooleanOps, BoundingRect, Contains, Coord, IsConvex, Line, MapCoords, MultiPolygon,
    Polygon, Rect,
    line_intersection::{LineIntersection, line_intersection},
};

mod elbow;
pub(super) mod frame_rows;
mod rows;
mod slender;
pub(super) use slender::uniform_elbow;

const TOL: f64 = 1e-5;

// Clipping two projected boundaries can leave a zero-area spike where
// they coincide. Only collapse turns that stay within the coordinate
// tolerance of the longer adjacent edge. Keep the source polygon intact.
fn projection(ring: &geo::LineString) -> geo::LineString {
    use walls::frame::norm;
    let mut pts = ring.0[..ring.0.len() - 1].to_vec();
    while pts.len() > 3 {
        let n = pts.len();
        let Some(i) = (0..n).find(|&i| {
            let u = pts[(i + n - 1) % n] - pts[i];
            let v = pts[(i + 1) % n] - pts[i];
            (u.x * v.y - u.y * v.x).abs() <= TOL * norm(u).max(norm(v))
        }) else {
            break;
        };
        pts.remove(i);
    }
    pts.push(pts[0]);
    geo::LineString(pts)
}

// Consecutive offsets may bevel an inside corner over a fraction of the
// pitch. Reconstruct the intersection only if both straight runs remain
// and every point of the cut is confined to that small corner.
fn square_turns(ring: &geo::LineString, sides: usize, pitch: f64) -> Option<geo::LineString> {
    use walls::frame::norm;
    if !(sides + 1..=4 * sides + 1).contains(&ring.0.len()) {
        return None;
    }
    let mut ring = projection(ring);
    let trim = pitch * 0.15;
    while ring.0.len() > sides + 1 {
        let n = ring.0.len() - 1;
        let start = ring.lines().position(|l| norm(l.end - l.start) > trim)?;
        ring.0.pop();
        ring.0.rotate_left(start);
        ring.0.push(ring.0[0]);
        let pts = &ring.0;
        let first = ring.lines().position(|l| norm(l.end - l.start) <= trim)?;
        let last = (first + 1..n)
            .find(|&j| norm(pts[j + 1] - pts[j]) > trim)
            .unwrap_or(n);
        let a = pts[first] - pts[first - 1];
        let b = pts[(last + 1) % n] - pts[last];
        if (a.x * b.x + a.y * b.y).abs() > TOL * norm(a) * norm(b) {
            return None;
        }
        let d = pts[last] - pts[first];
        let corner = pts[first] + a * ((d.x * b.y - d.y * b.x) / (a.x * b.y - a.y * b.x));
        if pts[first..=last].iter().any(|&p| norm(p - corner) > trim) {
            return None;
        }
        ring.0.splice(first..=last, [corner]);
        if last == n {
            ring.0[0] = corner;
        }
    }
    (ring.0.len() == sides + 1).then_some(ring)
}

fn frame_section(poly: &Polygon, pitch: f64) -> Option<([walls::frame::Corner; 4], f64)> {
    if let Some(frame) = walls::frame::rectangle(poly) {
        return Some(frame);
    }
    // Ignore only sub-tolerance specks produced by polygon clipping.
    let mut holes = poly
        .interiors()
        .iter()
        .filter(|h| h.0.iter().any(|&p| walls::frame::norm(p - h.0[0]) > TOL));
    let hole = holes.next()?;
    if holes.next().is_some() {
        return None;
    }
    let outer = square_turns(poly.exterior(), 4, pitch)?;
    let inner = square_turns(hole, 4, pitch)?;
    walls::frame::rectangle(&Polygon::new(outer, vec![inner]))
}

struct Bend {
    mid: f64,
    reach: f64,
    apex: f64,
    flat: f64,
    peak: f64,
}

impl Bend {
    fn new(span: f64, pitch: f64, width: f64, nozzle: f64) -> Self {
        use std::f64::consts::SQRT_2;
        let correction = width - pitch;
        let reach = span + pitch * 0.25;
        let apex = (SQRT_2 * reach - (reach - span)) / (1. + SQRT_2);
        let flat = 0.85 * nozzle + correction;
        Self {
            mid: span * 0.5,
            reach,
            apex,
            flat,
            peak: flat.max(2. * apex + correction),
        }
    }

    fn append(&self, path: &mut Track, c: &walls::frame::Corner) {
        let Self {
            mid,
            reach,
            apex,
            flat,
            peak,
        } = *self;
        path.ramp(c.at(reach, mid).into(), flat, flat);
        path.ramp(c.at(apex, apex).into(), flat, peak);
        // The outgoing chord is short. Use its mean flow if both
        // endpoints are within one 0.05 mm width step of that mean.
        let exit = c.at(mid, reach).into();
        if peak - flat <= 0.1 {
            let average = 0.5 * (flat + peak);
            path.ramp(exit, average, average);
        } else {
            path.ramp(exit, peak, flat);
        }
    }
}

// A modifier can leave three sides of the frame. Fit all eight vertices
// against the two bends, including the square caps on the free ends.
pub(super) fn open_frame(
    poly: &Polygon,
    pitch: f64,
    width: f64,
    height: f64,
    nozzle: f64,
) -> Option<Vec<Track>> {
    use walls::frame::{Corner, norm};
    if !poly.interiors().is_empty() {
        return None;
    }
    let cleaned;
    let pts = if poly.exterior().0.len() == 9 {
        &poly.exterior().0
    } else {
        cleaned = square_turns(poly.exterior(), 8, pitch)?;
        &cleaned.0
    };
    for i in 0..8 {
        let p = |j: usize| pts[(i + j) % 8];
        let span = norm(p(2) - p(3));
        if !(0.5 * pitch..(1.5 * pitch).min(0.85 * nozzle)).contains(&span) || span < 0.25 * nozzle
        {
            continue;
        }
        let bend = Bend::new(span, pitch, width, nozzle);
        let base = p(1) - p(0);
        let arm = p(7) - p(0);
        let (left, right) = (norm(arm), norm(p(2) - p(1)));
        if bend.flat < height
            || norm(base) <= 2. * bend.reach
            || left.min(right) <= bend.reach + bend.mid
        {
            continue;
        }
        let v = base / norm(base);
        let u = Coord { x: -v.y, y: v.x };
        let u = if arm.x * u.x + arm.y * u.y < 0. {
            -u
        } else {
            u
        };
        let a = Corner { origin: p(0), u, v };
        let b = Corner {
            origin: p(1),
            u: -v,
            v: u,
        };
        let expected = [
            b.at(0., right),
            b.at(span, right),
            b.at(span, span),
            a.at(span, span),
            a.at(left, span),
            a.at(left, 0.),
        ];
        if expected
            .iter()
            .enumerate()
            .any(|(j, &pt)| norm(p(j + 2) - pt) > TOL)
        {
            continue;
        }
        let mut path = Track::uniform(vec![a.at(left - bend.mid, bend.mid).into()], bend.flat);
        bend.append(&mut path, &a);
        bend.append(&mut path, &b);
        path.ramp(
            b.at(bend.mid, right - bend.mid).into(),
            bend.flat,
            bend.flat,
        );
        return Some(vec![path]);
    }
    None
}

pub(super) fn frame(
    poly: &Polygon,
    pitch: f64,
    width: f64,
    height: f64,
    nozzle: f64,
    raster: bool,
) -> Option<Vec<Track>> {
    let (corners, span) = frame_section(poly, pitch)?;
    if span < 0.5 * pitch || span > if raster { 4. * pitch } else { 2. * pitch } {
        return None;
    }
    let count = (span / pitch).round().max(1.) as usize;
    let step = span / count as f64;
    let correction = width - pitch;
    // FillConcentric uses the same 85% nozzle minimum for both wall
    // generators. At a tight corner the disk touching both outer sides
    // and the inner corner is wider than on either straight run.
    if count == 1 && span < 0.85 * nozzle && span >= 0.25 * nozzle {
        let bend = Bend::new(span, pitch, width, nozzle);
        if bend.flat < height
            || corners.iter().enumerate().any(|(i, c)| {
                walls::frame::norm(c.origin - corners[(i + 1) % 4].origin) <= 2. * bend.reach
            })
        {
            return None;
        }
        let mut path = Track::uniform(vec![corners[0].at(bend.mid, bend.reach).into()], bend.flat);
        for i in 1..=4 {
            bend.append(&mut path, &corners[i % 4]);
        }
        return Some(vec![path]);
    }
    if step + correction < height {
        return None;
    }
    let mut tracks = Vec::with_capacity(count);
    for i in 0..count {
        let inset = step * (i as f64 + 0.5);
        let mut points = corners
            .each_ref()
            .map(|c| c.at(inset, inset).into())
            .to_vec();
        points.push(points[0]);
        tracks.push(Track::uniform(points, step + correction));
    }
    Some(tracks)
}

// A terminal arm has one continuous span per row. Stop at a branch,
// since independent arms cannot be replaced by a single set of loops.
fn chord(poly: &Polygon, y: f64, stem: Rect, dir: f64, offset: f64) -> Option<f64> {
    let points = &poly.exterior().0;
    let n = points.len() - 1;
    let mut hits = poly.exterior().lines().enumerate().filter_map(|(i, line)| {
        let (a, b) = (line.start, line.end);
        if (a.y <= y) == (b.y <= y) {
            return None;
        }
        let x = a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y);
        // A probe grazing a fillet can see a much longer chord on the
        // polygonal approximation. Recover the tangent circle from the
        // first sloping segment and the miter used to inset the wall.
        let (h, v, next) = if (a.y - b.y) * dir > 0. {
            (a, b, points[(i + n - 1) % n])
        } else {
            (b, a, points[(i + 2) % n])
        };
        if offset <= 0. || (next.y - h.y).abs() > TOL || (h.x - v.x).abs() < TOL {
            return Some(x);
        }
        let side = (h.x - v.x).signum();
        let edge = if side > 0. {
            stem.max().x
        } else {
            stem.min().x
        };
        let slope = (v.y - h.y).abs().atan2((v.x - h.x).abs());
        let radius = (h.x - edge) * side + offset * (0.5 * slope).tan();
        let center = Coord {
            x: edge + side * radius,
            y: h.y - dir * radius,
        };
        if radius <= offset
            || (next.x - h.x) * side <= 0.
            || ((v.x - center.x).hypot(v.y - center.y) - radius).abs() > 0.025
            || (y - center.y).abs() >= radius
        {
            return Some(x);
        }
        Some(center.x - side * (radius * radius - (y - center.y).powi(2)).sqrt())
    });
    let span = (hits.next()? - hits.next()?).abs();
    hits.next().is_none().then_some(span)
}

struct Fill {
    pitch: f64,
    width: f64,
    height: f64,
    nozzle: f64,
}

// Recover the single-bead strips left on either side of a narrow arm.
fn junction(
    area: &Region,
    bounds: Rect,
    tip_mask: Polygon,
    dir: f64,
    mut excess: Region,
    beads: &mut [Track],
    fill: &Fill,
) -> Option<[Option<Track>; 2]> {
    let Fill {
        pitch,
        width,
        height,
        nozzle,
    } = *fill;
    let cut = if dir < 0. {
        bounds.min().y
    } else {
        bounds.max().y
    };
    let mut shoulders = [None, None];
    let mut fillets = [false; 2];
    for line in area.0.iter().flat_map(|p| p.exterior().lines()) {
        let (u, v) = (line.start, line.end);
        let gap = (cut - u.y) * dir;
        if (u.y - v.y).abs() > TOL || !(0.0..pitch).contains(&gap) {
            continue;
        }
        let (l, r) = (u.x.min(v.x), u.x.max(v.x));
        if r - l <= pitch {
            continue;
        }
        let (side, near, end) = if l >= bounds.max().x - TOL {
            (1, l, r)
        } else if r <= bounds.min().x + TOL {
            (0, r, l)
        } else {
            continue;
        };
        let far = end + (near - end).signum() * gap * 0.5;
        let strip = Rect::new((l, u.y), (r, cut)).to_polygon();
        if strip.difference(area).unsigned_area() > TOL * strip.unsigned_area() {
            continue;
        }
        let y = 0.5 * (cut + u.y);
        // A second island or a notch can put an unrelated ledge at
        // the same height. Require a clear connection back to the arm.
        if !area.contains(&Line::new((bounds.center().x, y), (far, y))) {
            continue;
        }
        if fillets[side] {
            return None;
        }
        fillets[side] = true;
        // Internal concentric fill has its own minimum feature and
        // bead thresholds. Convert the medial pitch back to line width.
        if gap >= 0.25 * nozzle {
            let w = gap.max(nozzle * 0.85) + width - pitch;
            if w < height {
                return None;
            }
            shoulders[side] = Some(Track::uniform(vec![[near, y], [far, y]], w));
            let ledge = Rect::new((bounds.center().x, u.y), (end, cut));
            excess = excess.difference(&ledge.to_polygon());
        }
    }
    // Reject branches and steps beyond the small fillets where each
    // straight shoulder meets the arm.
    let allowance = if fillets == [true, true] { 2. } else { 1. };
    if excess.unsigned_area() > allowance * pitch * pitch {
        return None;
    }
    if shoulders.iter().any(Option::is_some) {
        let tip = area.intersection(&tip_mask);
        // Follow the reentrant fillet at the root of each loop.
        // Never extend a loop into a recovered side bead.
        let left = shoulders[0]
            .as_ref()
            .map_or(bounds.min().x, |t| t.points[0][0]);
        let right = shoulders[1]
            .as_ref()
            .map_or(bounds.max().x, |t| t.points[0][0]);
        for bead in beads.iter_mut() {
            if !bead.closed() {
                continue;
            }
            let inset = bead.points[0][0] - bounds.min().x;
            let mut core = walls::inset(&tip, inset);
            crate::dimensions::clean_offset(&mut core);
            if let [ring] = core.0.as_slice()
                && ring.interiors().is_empty()
                && let Some(b) = ring.bounding_rect()
                && b.min().x > left - TOL
                && b.max().x < right + TOL
            {
                *bead = Track::uniform(
                    ring.exterior().0.iter().copied().map(Into::into).collect(),
                    bead.widths[0],
                );
            }
        }
    }
    Some(shoulders)
}

pub(super) fn split(
    poly: &Polygon,
    angle: f64,
    overlap: f64,
    pitch: f64,
    width: f64,
    height: f64,
    section: &super::Section,
) -> Option<(Vec<Track>, Region)> {
    if !poly.interiors().is_empty() || poly.exterior().is_convex() {
        return None;
    }
    let fill = Fill {
        pitch,
        width,
        height,
        nozzle: section.options.nozzle,
    };
    let (sin, cos) = angle.to_radians().sin_cos();
    let rotate = |p: Coord| Coord {
        x: p.x * cos + p.y * sin,
        y: p.y * cos - p.x * sin,
    };
    let mut local = poly.map_coords(rotate);
    let restore = |p: Coord| Coord {
        x: p.x * cos - p.y * sin,
        y: p.y * cos + p.x * sin,
    };
    local.exterior_mut(crate::dimensions::clean_ring);
    let bounds = local.bounding_rect()?;
    let (lo, hi) = (bounds.min(), bounds.max());
    let clearance = pitch - 2. * overlap;
    let mut ends = vec![];
    for line in local.exterior().lines() {
        let (a, b) = (line.start, line.end);
        if (a.y - b.y).abs() > TOL || (a.x - b.x).abs() - clearance >= 4. {
            continue;
        }
        if (a.y - lo.y).abs() < TOL || (a.y - hi.y).abs() < TOL {
            ends.push((a, b));
        }
    }
    // Multiple branches at the same end need independent masks.
    if ends.is_empty() {
        let tracks = elbow::diagonal(poly, angle, overlap, &fill)
            .or_else(|| slender::oblique(poly, overlap, &fill))?;
        return Some((tracks, MultiPolygon(vec![])));
    }
    if ends.len() > 2 || ends.len() == 2 && (ends[0].0.y - ends[1].0.y).abs() < TOL {
        return None;
    }
    let mut area = MultiPolygon(vec![local]);
    if let Some((mut tracks, rest)) = slender::plan(&area, bounds, overlap, &fill) {
        for point in tracks.iter_mut().flat_map(|t| &mut t.points) {
            *point = restore((*point).into()).into();
        }
        return Some((tracks, rest.map_coords(restore)));
    }
    let paired = section.junction.as_deref().filter(|_| ends.len() == 2);
    if let Some(junction) = paired {
        area = MultiPolygon(vec![junction.map_coords(rotate)]);
    }
    // Drop collinear offset vertices before looking for the tangent
    // transition from the horizontal edge into the fillet.
    let mut inner = walls::inset(&area, 0.5 * clearance);
    crate::dimensions::clean_offset(&mut inner);
    let [scan] = inner.0.as_slice() else {
        return None;
    };
    let mut expanded = walls::inset(&area, -overlap);
    let mut tracks = Vec::new();
    let original = paired.map(|_| expanded.clone());
    let mut cuts = 0;
    for (a, b) in ends {
        let high = (a.y - hi.y).abs() < TOL;
        let dir = if high { -1. } else { 1. };
        // Detection probes run from the high end of the fill frame,
        // starting at the boundary of the overlap, on the nominal pitch.
        let top = hi.y + overlap;
        let first = if high {
            1.
        } else {
            ((top - lo.y + overlap) / pitch - 0.5).floor()
        };
        let stem = Rect::new(
            (a.x.min(b.x) + clearance * 0.5, a.y),
            (a.x.max(b.x) - clearance * 0.5, b.y),
        );
        let offset = if section.options.generator == walls::Generator::Arachne {
            (section.overlap_pitch + clearance) * 0.5
        } else {
            0.
        };
        let mut rows = 0;
        let cut = loop {
            let at = top - (first - dir * f64::from(rows)) * pitch;
            if at <= lo.y - overlap || at >= top {
                return None;
            }
            let span = chord(scan, at, stem, dir, offset)?;
            if span >= 4. {
                // Leave two short strokes with a preceding long run to
                // finish the turn. The opposite end starts on short rows.
                break at - dir * pitch * if high { 0.5 } else { 2.5 };
            }
            rows += 1;
        };
        if rows < 6 || (cut - a.y).abs() < 4. * pitch {
            continue;
        }
        let bounds = Rect::new(a, (b.x, cut).into());
        let arm = bounds.to_polygon();
        if arm.difference(&area).unsigned_area() > TOL * arm.unsigned_area() {
            continue;
        }
        let Some(mut beads) = narrow_tracks(&arm, pitch, width, height, Some(0.), clearance, None)
        else {
            continue;
        };
        // The narrow region ends at the grid cut. The regular raster
        // overlaps it by half a pitch, even where a side strip survives.
        let mask = |y| {
            Rect::new(
                (lo.x - overlap - 1., a.y - dir * (overlap + 1.)),
                (hi.x + overlap + 1., y),
            )
            .to_polygon()
        };
        let boundary = cut - dir * 0.5 * pitch;
        let tail = mask(boundary);
        let excess = area.intersection(&tail).difference(&arm);
        let Some(shoulders) = junction(&area, bounds, mask(cut), dir, excess, &mut beads, &fill)
        else {
            continue;
        };
        beads.extend(shoulders.into_iter().flatten());
        for point in beads.iter_mut().flat_map(|t| &mut t.points) {
            *point = restore((*point).into()).into();
        }
        tracks.append(&mut beads);
        cuts += 1;
        area = area.difference(&tail);
        expanded = expanded.difference(&tail);
    }
    if cuts == 2
        && let Some(original) = original
        && let Some(rebuilt) = rows::restore(scan, &original, &expanded, pitch)
    {
        expanded = rebuilt;
    }
    crate::dimensions::clean_offset(&mut expanded);
    (!tracks.is_empty()).then(|| (tracks, expanded.map_coords(restore)))
}

// A pair of widening walls can leave a pointed pocket.
// On a symmetric pentagon the medial axis runs between the two circles
// tangent to the sides and to the shoulders or end cap, respectively.
pub(super) fn tapered_axis(poly: &Polygon) -> Option<(Line, f64, f64, Coord)> {
    let ring = poly.exterior();
    if ring.0.len() != 6 || !poly.interiors().is_empty() || !ring.is_strictly_convex() {
        return None;
    }
    let norm = |v: Coord| v.x.hypot(v.y);
    let dot = |a: Coord, b: Coord| a.x * b.x + a.y * b.y;
    for i in 0..5 {
        let [tip, a, b, c, d] = [0, 1, 2, 3, 4].map(|j| ring.0[(i + j) % 5]);
        let span = (b + c) * 0.5 - tip;
        let length = norm(span);
        if length <= TOL {
            continue;
        }
        let axis = span / length;
        let normal = Coord {
            x: -axis.y,
            y: axis.x,
        };
        if dot(axis, b - c).abs() > TOL
            || dot(axis, a - d).abs() > TOL
            || dot(normal, (a + d) * 0.5 - tip).abs() > TOL
        {
            continue;
        }
        let along = dot(axis, a - tip);
        let half = 0.5 * norm(a - d);
        let slope = (0.5 * norm(b - c) - half) / norm(b - a);
        let shoulder = half / norm(a - tip);
        if along <= 0.
            || along >= length
            || !(0.0..5_f64.to_radians().sin()).contains(&slope)
            || shoulder <= slope
        {
            continue;
        }
        // Distance to the side grows linearly along the axis.
        let intercept = half * (1. - slope * slope).sqrt() - along * slope;
        let start = intercept / (shoulder - slope);
        let end = (length - intercept) / (1. + slope);
        if start < along || end - start <= TOL {
            continue;
        }
        let line = Line::new(tip + axis * start, tip + axis * end);
        let spacing = 2. * (intercept + start * slope);
        return Some((line, spacing, slope, tip));
    }
    None
}

#[derive(Clone, Copy)]
pub(super) struct TaperedRows {
    pub reach: f64,
    pub wide_at_end: bool,
    pub flat_tip: bool,
}

// Surface overlap leaves extra collinear vertices at the shoulders.
// For rows parallel to the axis, a stroke must cross the inner offset.
// Its furthest corner is on the cap, where the inset radius grows by
// (1 + sin(angle)) / cos(angle) when projected to the cap.
pub(super) fn tapered_rows(poly: &Polygon, pitch: f64, sin: f64, cos: f64) -> Option<TaperedRows> {
    if !poly.interiors().is_empty() || !(5..=16).contains(&poly.exterior().0.len()) {
        return None;
    }
    let mut simple = poly.clone();
    simple.exterior_mut(crate::dimensions::clean_ring);
    if let &[a, b, c, d, _] = simple.exterior().0.as_slice() {
        // Use the slanted sides to compute reach for both flat and clipped tips.
        let along = |p: Coord| p.x * cos + p.y * sin;
        let across = |p: Coord| p.y * cos - p.x * sin;
        for [a, b, c, d] in [[a, b, c, d], [b, c, d, a]] {
            let ab = (across(a) - across(b)).abs();
            let cd = (across(c) - across(d)).abs();
            let neck = ab.min(cd);
            let half = 0.5 * ab.max(cd);
            let span = (along(a) - along(c)).abs();
            if (along(a) - along(b)).abs() < TOL
                && (along(c) - along(d)).abs() < TOL
                && (across(a) + across(b) - across(c) - across(d)).abs() < TOL
                && half > 0.5 * neck + TOL
                && span > 2. * half
            {
                let tan = (half - 0.5 * neck) / span;
                return Some(TaperedRows {
                    reach: half - 0.5 * pitch * (tan + tan.hypot(1.)),
                    flat_tip: true,
                    wide_at_end: (ab > cd) == (along(a) > along(c)),
                });
            }
        }
        return None;
    }
    let (line, spacing, slope, _) = tapered_axis(&simple)?;
    if (line.dy() * cos - line.dx() * sin).abs() > TOL {
        return None;
    }
    let radius = 0.5 * spacing + slope * line.dx().hypot(line.dy());
    Some(TaperedRows {
        reach: (radius - 0.5 * pitch) * (1. + slope) / (1. - slope * slope).sqrt(),
        flat_tip: false,
        wide_at_end: line.dx() * cos + line.dy() * sin > 0.,
    })
}

// A round bridge clearance can trim the ends of a long, otherwise
// straight strip. Fit one bead along its longest side. Check
// the full centerline because the trimmed ends may be concave.
pub(super) fn single_strip(
    poly: &Polygon,
    pitch: f64,
    width: f64,
    options: walls::WallSettings,
    last: Point2,
) -> Option<Vec<Track>> {
    if let Some(track) = walls::triangular_solid(poly, pitch, width, options.nozzle) {
        return Some(vec![track]);
    }
    let ring = poly.exterior();
    if !poly.interiors().is_empty() || ring.0.len() <= 5 {
        return None;
    }
    if let Some((line, spacing, slope, tip)) = tapered_axis(poly) {
        let mut tracks = walls::solid_strip(line, tip, spacing, slope, pitch, width, options)?;
        for ring in tracks.iter_mut().filter(|track| track.closed()) {
            seams::cut_nearest(ring, last);
        }
        // Convexity ensures the entire sweep stays inside the pocket.
        if tracks
            .iter()
            .flat_map(|t| &t.points)
            .all(|&p| poly.contains(&geo::Point::from(p)))
        {
            return Some(tracks);
        }
    }
    let side = ring.lines().max_by(|a, b| {
        let length = |e: &Line| e.dx().hypot(e.dy());
        length(a).total_cmp(&length(b))
    })?;
    let len = side.dx().hypot(side.dy());
    if len < 4. * pitch {
        return None;
    }
    let axis = side.delta() / len;
    let normal = Coord {
        x: -axis.y,
        y: axis.x,
    };
    let project = |dir: Coord| {
        ring.0.iter().fold((0_f64, 0_f64), |(lo, hi), &p| {
            let d = p - side.start;
            let v = d.x * dir.x + d.y * dir.y;
            (lo.min(v), hi.max(v))
        })
    };
    let (a, b) = project(normal);
    let span = b - a;
    if span < 0.5 * pitch || span > pitch {
        return None;
    }
    let spacing = span.max(options.nozzle * options.min_bead_width / 100.);
    let (lo, hi) = project(axis);
    let mid = side.start + normal * (0.5 * (a + b));
    let ends = [
        mid + axis * (lo + spacing / 2.),
        mid + axis * (hi - spacing / 2.),
    ];
    if !poly.contains(&Line::new(ends[0], ends[1])) {
        return None;
    }
    Some(vec![Track::uniform(
        ends.map(Into::into).to_vec(),
        width + spacing - pitch,
    )])
}

// A single continuous sweep can move as a unit. Keep its entry and exit
// fixed so that neither bridge anchoring nor raster direction changes.
#[derive(Clone, Copy)]
pub(super) struct Sweep {
    pub from: Point2,
    entry: Point2,
    pub end: Point2,
}

impl Sweep {
    pub fn new(moves: &[Move], role: Role) -> Option<Self> {
        let [travel, rows @ ..] = moves else {
            return None;
        };
        if travel.role != Role::Travel || !rows.iter().all(|m| m.role == role) {
            return None;
        }
        Some(Self {
            from: travel.from,
            entry: travel.to,
            end: rows.last()?.to,
        })
    }

    fn shorter(self, to_solid: f64, exit: Point2, after: f64) -> bool {
        let transfer = length(exit, self.entry);
        transfer > TOL && to_solid + transfer < length(self.from, self.entry) + after - TOL
    }

    pub fn raster_first(self, moves: &[Move]) -> bool {
        let Some(solid) = Self::new(moves, Role::Solid) else {
            return false;
        };
        let to_solid = length(self.from, solid.entry);
        to_solid > TOL && self.shorter(to_solid, solid.end, length(self.end, solid.entry))
    }

    // Orca chains entities before opening the loops for printing. For an
    // even rectangular sweep, reconstruct its nominal monotonic endpoints
    // independently of the supported side chosen by the raster planner.
    fn compatible_sweep(self, rows: &[Move], rings: &[Track], center: Point2) -> bool {
        if rows.len() < 3 || rows.len() % 4 != 3 {
            return false;
        }
        let first = &rows[0];
        let dx = first.to[0] - first.from[0];
        let dy = first.to[1] - first.from[1];
        let angle = if dy.abs() < TOL {
            0.
        } else {
            dy.atan2(dx).rem_euclid(std::f64::consts::PI)
        };
        let (sin, cos) = angle.sin_cos();
        let project = |[x, y]: Point2| [x * cos + y * sin, y * cos - x * sin];
        let [x, y] = project(self.entry);
        let [u, v] = project(self.end);
        if (x - u).abs() > TOL || (y - v).abs() < TOL {
            return false;
        }
        let hi = x.max(project(first.to)[0]);
        let at = |t: f64| [hi * cos - t * sin, hi * sin + t * cos];
        let (entry, exit) = (at(y.min(v)), at(y.max(v)));
        // When the supported pass already has the nominal orientation,
        // compare the actual routes directly. Otherwise require the
        // nominal order to agree before overriding the local choice.
        if length(self.entry, entry) <= TOL && length(self.end, exit) <= TOL {
            return true;
        }
        // Closed concentric lines are first cut at the vertex closest
        // to the model origin. Resolve corner ties in sweep order.
        let cut = |ring: &Track| {
            *ring
                .points
                .iter()
                .min_by(|&&a, &&b| {
                    let key = |p| (length(p, center) / TOL).round();
                    key(a)
                        .total_cmp(&key(b))
                        .then_with(|| b[0].total_cmp(&a[0]))
                        .then_with(|| b[1].total_cmp(&a[1]))
                })
                .unwrap()
        };
        let outer = cut(&rings[0]);
        let inner = cut(rings.last().unwrap());
        length(self.from, entry) + length(exit, outer)
            < length(self.from, outer) + length(inner, entry)
    }

    // Compare both routes with actual cuts and trimmed endpoints.
    pub fn rings_first(
        self,
        rings: &mut [Track],
        gap: f64,
        rows: &[Move],
        center: Point2,
        next: impl Fn(Point2) -> Option<Point2>,
    ) -> bool {
        // narrow_tracks may return the nested rectangles in either order.
        if rings[0].length() < rings.last().unwrap().length() {
            rings.reverse();
        }
        let next_after_bridge = next(self.end);
        let compare_return =
            next_after_bridge.is_some() && self.compatible_sweep(rows, rings, center);
        let mut before = rings.to_vec();
        let (to_rings, exit) = route_rings(&mut before, self.from, gap);
        let (after, end) = if compare_return && gap == 0. {
            direct_rings(rings, self.end)
        } else {
            route_rings(rings, self.end, gap)
        };
        if compare_return
            && let (Some(a), Some(b)) = (next(end), next_after_bridge)
            && length(self.from, self.entry) + after + length(end, a)
                < to_rings + length(exit, self.entry) + length(self.end, b) - TOL
        {
            return false;
        }
        if self.shorter(to_rings, exit, after) {
            rings.swap_with_slice(&mut before);
            true
        } else {
            false
        }
    }
}

// A closed loop leaves the nozzle at its cut. For nested rectangles
// without a gap a straight transfer to the innermost loop can visit
// every loop on the way. Keep cuts on the original segments, including
// the usual snap to nearby corners, and charge the actual travel.
fn direct_rings(paths: &mut [Track], from: Point2) -> (f64, Point2) {
    let end = seams::project(paths.last().unwrap(), from).point;
    let route = Line::new(from, end);
    let mut last = from;
    let mut cost = 0.;
    for path in paths {
        let target = path
            .points
            .windows(2)
            .find_map(|p| match line_intersection(route, Line::new(p[0], p[1])) {
                Some(LineIntersection::SinglePoint { intersection, .. }) => {
                    Some(intersection.into())
                }
                _ => None,
            })
            .unwrap_or(last);
        seams::cut_nearest(path, target);
        cost += length(last, path.points[0]);
        last = path.points[0];
    }
    (cost, last)
}

// Enter each non-perimeter loop at the projection of the previous exit,
// including the seam gap. A central open bead keeps its original direction.
pub(super) fn route_rings(paths: &mut [Track], mut last: Point2, gap: f64) -> (f64, Point2) {
    let mut cost = 0.;
    for ring in paths {
        seams::cut_nearest(ring, last);
        walls::trim_end(ring, gap);
        cost += length(last, ring.points[0]);
        last = *ring.points.last().unwrap();
    }
    (cost, last)
}

#[cfg(test)]
mod frame_tests {
    use super::*;
    use geo::{LineString, Rotate};

    #[test]
    fn only_a_uniform_border_can_be_routed_as_a_frame() {
        let fit = |points: Vec<(f64, f64)>| {
            let outer = Rect::new((0., 0.), (10., 6.)).to_polygon().into_inner().0;
            let poly =
                Polygon::new(outer, vec![LineString::from(points)]).rotate_around_centroid(31.);
            frame(&poly, 0.36, 0.4, 0.2, 0.4, true)
        };
        let mut inner = vec![(0.32, 0.32), (0.32, 5.68), (9.68, 5.68), (9.68, 0.32)];
        let paths = fit(inner.clone()).unwrap();
        assert_eq!(paths.len(), 1);
        assert!(paths[0].closed());
        assert!(fit(inner.iter().map(|(x, y)| (x + 0.02, *y)).collect()).is_none());
        inner.splice(2..2, [(4., 5.68), (4.1, 5.48), (4.2, 5.68)]);
        assert!(fit(inner).is_none());
    }

    #[test]
    fn open_frames_require_two_square_ends_and_a_uniform_inset() {
        let fit = |points: Vec<(f64, f64)>| {
            let poly = Polygon::new(LineString::from(points), vec![]).rotate_around_centroid(-18.);
            open_frame(&poly, 0.36, 0.4, 0.2, 0.4)
        };
        let mut u = vec![
            (0., 0.),
            (10., 0.),
            (10., 6.),
            (9.68, 6.),
            (9.68, 0.32),
            (0.32, 0.32),
            (0.32, 8.),
            (0., 8.),
        ];
        assert!(!fit(u.clone()).unwrap()[0].closed());
        u[3].1 = 5.8;
        assert!(fit(u.clone()).is_none());
        u[3] = (9.7, 6.);
        assert!(fit(u).is_none());
    }
}
