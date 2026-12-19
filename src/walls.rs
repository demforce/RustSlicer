//! Width-aware wall planning and placement of starts on closed loops.
pub(crate) mod frame;
mod taper;
mod tee;

use crate::{
    medial::{Track, length, mix, skeleton},
    slice::Point2,
};
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, Contains, IsConvex, MultiPolygon,
    algorithm::buffer::{BufferStyle, LineJoin},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Generator {
    Classic,
    Arachne,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seam {
    Nearest,
    Aligned,
    AlignedBack,
    Back,
    Random,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sequence {
    InnerOuter,
    OuterInner,
    InnerOuterInner,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallSettings {
    pub generator: Generator,
    pub fuzzy: crate::fuzzy::Fuzzy,
    pub scarf: crate::scarf::Scarf,
    pub small_perimeter_threshold: f64,
    pub nozzle: f64,
    pub outer_width: Option<f64>,
    pub inner_width: Option<f64>,
    pub precise_outer_wall: bool,
    pub infill_first: bool,
    pub alternate_extra_wall: bool,
    pub only_one_wall_first_layer: bool,
    pub only_one_wall_top: bool,
    pub min_width_top_surface: crate::scarf::Amount,
    pub detect_thin_wall: bool,
    pub min_feature_size: f64,
    pub min_bead_width: f64,
    pub initial_layer_min_bead_width: f64,
    pub min_length_factor: f64,
    pub wall_maximum_resolution: f64,
    pub wall_maximum_deviation: f64,
    pub wall_distribution_count: u8,
    pub wall_transition_filter_deviation: f64,
    pub wall_transition_angle: f64,
    pub wall_transition_length: f64,
    pub gap_fill: bool,
    pub filter_out_gap_fill: f64,
    pub gap_fill_flow_ratio: f64,
    pub seam: Seam,
    /// Percent of the nozzle diameter.
    pub seam_gap: f64,
    pub wipe_before_external_loop: bool,
    pub wipe_on_loops: bool,
    pub wipe_inward: bool,
    pub wipe_inward_distance: crate::scarf::Amount,
    pub staggered_inner_seams: bool,
    pub sequence: Sequence,
    pub clockwise: bool,
    pub overhang_reverse: bool,
    pub reverse_inner_only: bool,
    pub reverse_threshold: crate::scarf::Amount,
    pub unsupported_last: bool,
}
impl Default for WallSettings {
    fn default() -> Self {
        Self {
            generator: Generator::Arachne,
            fuzzy: Default::default(),
            scarf: crate::scarf::Scarf::default(),
            small_perimeter_threshold: 0.,
            nozzle: 0.4,
            outer_width: None,
            inner_width: None,
            precise_outer_wall: true,
            infill_first: false,
            alternate_extra_wall: false,
            only_one_wall_first_layer: false,
            only_one_wall_top: false,
            min_width_top_surface: crate::scarf::Amount {
                value: 300.,
                percent: true,
            },
            detect_thin_wall: false,
            min_feature_size: 25.,
            min_bead_width: 85.,
            initial_layer_min_bead_width: 85.,
            min_length_factor: 0.5,
            wall_maximum_resolution: 0.5,
            wall_maximum_deviation: 0.025,
            wall_distribution_count: 1,
            wall_transition_filter_deviation: 25.,
            wall_transition_angle: 10.,
            wall_transition_length: 100.,
            gap_fill: true,
            filter_out_gap_fill: 0.,
            gap_fill_flow_ratio: 1.,
            seam: Seam::Aligned,
            seam_gap: 10.,
            wipe_before_external_loop: false,
            wipe_on_loops: false,
            wipe_inward: false,
            wipe_inward_distance: crate::scarf::Amount {
                value: 50.,
                percent: true,
            },
            staggered_inner_seams: false,
            sequence: Sequence::InnerOuter,
            clockwise: false,
            overhang_reverse: false,
            reverse_inner_only: false,
            reverse_threshold: crate::scarf::Amount {
                value: 50.,
                percent: true,
            },
            unsupported_last: false,
        }
    }
}
impl WallSettings {
    /// Largest single nozzle in the OrcaSlicer 2.5.4 vendor catalogs.
    pub const MAX_NOZZLE: f64 = 8.;

    /// Orca's MAX_LINE_WIDTH_MULTIPLIER applies to non-bridge roles.
    /// Use the same bounds for the editor and slice validation.
    pub fn line_width_range(nozzle: f64) -> std::ops::RangeInclusive<f64> {
        0.15..=5. * nozzle
    }

    pub fn classic() -> Self {
        Self {
            generator: Generator::Classic,
            seam_gap: 0.,
            sequence: Sequence::OuterInner,
            ..Self::default()
        }
    }
    pub(crate) fn validate(&self) -> Result<(), String> {
        if !(0.0..=1e6).contains(&self.min_width_top_surface.value) {
            return Err("Soglia di larghezza per le superfici superiori non valida.".into());
        }
        self.fuzzy.validate()?;
        self.scarf.validate()?;
        let limit = if self.wipe_inward_distance.percent {
            100.
        } else {
            2.
        };
        if !(0.0..=limit).contains(&self.wipe_inward_distance.value) {
            return Err("Distanza di pulizia verso l'interno non valida.".into());
        }
        let max_threshold = if self.reverse_threshold.percent {
            1000.
        } else {
            20.
        };
        if !(0.0..=max_threshold).contains(&self.reverse_threshold.value)
            || !(0.0..=1e6).contains(&self.small_perimeter_threshold)
            || !(0.1..=Self::MAX_NOZZLE).contains(&self.nozzle)
            || !(0.0..=100.).contains(&self.min_feature_size)
            || ![self.min_bead_width, self.initial_layer_min_bead_width]
                .iter()
                .all(|v| (1.0..=150.).contains(v))
            || !(0.0..=25.).contains(&self.min_length_factor)
            || !(0.005..=0.5).contains(&self.wall_maximum_resolution)
            || !(0.005..=0.05).contains(&self.wall_maximum_deviation)
            || !(1..=10).contains(&self.wall_distribution_count)
            || !(0.0..=100.).contains(&self.wall_transition_filter_deviation)
            || !(1.0..=59.).contains(&self.wall_transition_angle)
            || !(0.0..=500.).contains(&self.wall_transition_length)
            || !(0.0..=1e6).contains(&self.filter_out_gap_fill)
            || !(0.01..=3.).contains(&self.gap_fill_flow_ratio)
            || !(0.0..=100.).contains(&self.seam_gap)
        {
            return Err("Parametri ugello, pareti o giunzioni non validi.".into());
        }
        Ok(())
    }
}

type Region = MultiPolygon<f64>;
pub(crate) fn inset(region: &Region, d: f64) -> Region {
    region.buffer_with_style(BufferStyle::new(-d).line_join(LineJoin::Miter(0.5)))
}
pub(crate) fn box_bounds(r: &geo::LineString) -> Option<geo::Rect> {
    if r.0.len() == 5
        && r.lines()
            .all(|l| l.start.x == l.end.x || l.start.y == l.end.y)
    {
        r.bounding_rect()
    } else {
        None
    }
}

// For an axis-aligned box or rectangular frame the narrowest span is
// available analytically. Avoid repeated offset/union probes in those cases.
// A non-uniform frame below the threshold still needs the polygon algorithm.
fn spans(region: &Region) -> Option<(f64, f64)> {
    let [poly] = region.0.as_slice() else {
        return None;
    };
    let outer = box_bounds(poly.exterior())?;
    match poly.interiors() {
        [] => {
            let span = outer.width().min(outer.height());
            Some((span, span))
        }
        [hole] => {
            let h = box_bounds(hole)?;
            let gaps = [
                h.min().x - outer.min().x,
                h.min().y - outer.min().y,
                outer.max().x - h.max().x,
                outer.max().y - h.max().y,
            ];
            Some((
                gaps.iter().copied().fold(f64::INFINITY, f64::min),
                gaps.iter().copied().fold(0., f64::max),
            ))
        }
        _ => None,
    }
}

// Opening leaves the part of a cross-section wide enough for a pair of walls.
// Re-intersection keeps expanded miters from growing outside the original.
pub(crate) fn separate(region: &Region, r: f64) -> (Region, Region) {
    if let Some((min, max)) = spans(region) {
        if min > 2. * r + 1e-6 {
            return (region.clone(), MultiPolygon(vec![]));
        }
        if max < 2. * r - 1e-6 {
            return (MultiPolygon(vec![]), region.clone());
        }
    }
    let inside = inset(region, r);
    if inside.0.is_empty() {
        return (inside, region.clone());
    }
    // A long miter can grow back into the single-bead part of a taper.
    // Preserve right angles but limit the reach of sharper corners.
    let wide = inside
        .buffer_with_style(BufferStyle::new(r).line_join(LineJoin::Miter(80_f64.to_radians())));
    let loss = region.difference(&wide);
    if loss.unsigned_area() < 1e-5 {
        return (region.clone(), MultiPolygon(vec![]));
    }
    // Boolean clipping can leave nearly coincident vertices at the ends
    // of facets. A miter on the next inset magnifies them into spurs.
    let mut clipped = wide.intersection(region);
    crate::dimensions::clean_offset(&mut clipped);
    (clipped, loss)
}

// Replace the short closing edge of a pair of facing walls with two
// tapered approaches meeting the single bead. Never cut across a void.
pub(crate) fn split_cap(
    track: &mut Track,
    edge: usize,
    tip: Point2,
    width: f64,
    transition: f64,
    region: &Region,
) {
    let n = track.widths.len();
    if n < 4 || transition <= 0. {
        return;
    }
    let before = (edge + n - 1) % n;
    let after = (edge + 1) % n;
    let (a, b) = (track.points[edge], track.points[edge + 1]);
    let (p, q) = (track.points[before], track.points[after + 1]);
    if length(a, b) > width
        || length(a, tip).min(length(tip, b)) < length(a, b) * 0.25
        || width <= track.widths[edge]
        || length(p, a) < 1e-6
        || length(b, q) < 1e-6
    {
        return;
    }
    let left = mix(a, p, (transition / length(a, p)).min(1.));
    let right = mix(b, q, (transition / length(b, q)).min(1.));
    if length(left, right) < length(a, b)
        || !region.contains(&geo::Line::new(left, tip))
        || !region.contains(&geo::Line::new(tip, right))
    {
        return;
    }
    let (w, v) = (track.widths[before], track.widths[after]);
    let mut result = Track {
        points: vec![p],
        widths: vec![],
    };
    if length(p, left) > 1e-6 {
        result.ramp(left, w, w);
    }
    result.ramp(tip, w, width);
    result.ramp(right, width, v);
    if length(right, q) > 1e-6 {
        result.ramp(q, v, v);
    }
    for i in 3..n {
        let j = (before + i) % n;
        result.widths.push(track.widths[j]);
        result.points.push(track.points[j + 1]);
    }
    *track = result;
}

// A wide single bead meeting the middle of a long wall would otherwise
// overlap that wall by half its width. Bring the two approaches out to
// the rib and ramp up the deposited width on both sides of the junction.
fn join_side(
    wall: &mut Track,
    edge: usize,
    [foot, origin, next]: [Point2; 3],
    material: &Region,
    rib: f64,
    correction: f64,
    transition: f64,
) -> Option<Point2> {
    let width = wall.widths[edge];
    if rib <= width || transition <= 0. {
        return None;
    }
    let reach = (0.5 * (rib - correction)).min(transition);
    let offset = (width * 0.5 - correction).min(transition);
    let (a, b) = (wall.points[edge], wall.points[edge + 1]);
    let (left, right) = (length(a, foot), length(foot, b));
    if left.min(right) <= reach + 1e-5 || length(origin, foot) <= offset || offset <= 0. {
        return None;
    }
    let tip = mix(foot, origin, offset / length(foot, origin));
    let start = mix(foot, a, reach / left);
    let end = mix(foot, b, reach / right);
    if [start, end, next]
        .iter()
        .any(|&p| !material.contains(&geo::Line::new(p, tip)))
    {
        return None;
    }
    let mut patch = Track::uniform(vec![a, start], width);
    patch.ramp(tip, width, rib);
    patch.ramp(end, rib, width);
    patch.widths.push(width);
    wall.points
        .splice(edge + 1..edge + 1, patch.points.into_iter().skip(1));
    wall.widths.splice(edge..=edge, patch.widths);
    Some(tip)
}

// The opening cuts through a narrowing rib. Join its last medial point to
// the facing loop, provided the connecting segment stays inside material.
fn join_ribs(
    ribs: &mut [Track],
    loops: &mut [Track],
    material: &Region,
    reach: f64,
    transition: f64,
    correction: f64,
) {
    for rib in ribs {
        if rib.closed() {
            continue;
        }
        for end in [0, rib.points.len() - 1] {
            let origin = rib.points[end];
            let mut best = reach;
            let mut target = None;
            for (i, t) in loops.iter().enumerate() {
                for (j, edge) in t.points.windows(2).enumerate() {
                    let (a, b) = (edge[0], edge[1]);
                    let d = length(a, b);
                    if d < 1e-6 {
                        continue;
                    }
                    let pos = ((origin[0] - a[0]) * (b[0] - a[0])
                        + (origin[1] - a[1]) * (b[1] - a[1]))
                        / (d * d);
                    let pt = mix(a, b, pos.clamp(0., 1.));
                    let dist = length(pt, origin);
                    if dist < best && material.contains(&geo::Line::new(origin, pt)) {
                        best = dist;
                        target = Some((pt, i, j));
                    }
                }
            }
            if let Some((pt, i, j)) = target {
                let next = if end == 0 { 1 } else { end - 1 };
                if material.contains(&geo::Line::new(rib.points[next], pt)) {
                    // Continue a widening taper over the short extension
                    // that was lost when the narrow region was cut out.
                    let k = end.saturating_sub(1);
                    if transition > 0. && rib.widths.len() > 1 {
                        let other = if k == 0 { 1 } else { k - 1 };
                        let rise = (rib.widths[k] - rib.widths[other]).max(0.);
                        let slope = rise / length(origin, rib.points[next]).max(1e-6);
                        rib.widths[k] += (slope * best).min(0.05 - rise.min(0.05));
                    }
                    let width = rib.widths[k];
                    if let Some(tip) = join_side(
                        &mut loops[i],
                        j,
                        [pt, origin, rib.points[next]],
                        material,
                        width,
                        correction,
                        transition,
                    ) {
                        rib.points[end] = tip;
                    } else {
                        rib.points[end] = pt;
                        split_cap(&mut loops[i], j, pt, width, transition, material);
                    }
                }
            }
        }
    }
}

// Probe the opposing wall along the material normal. Where two walls can
// absorb a narrow residual, move each center by half its width correction.
fn fit_pair(
    track: &Track,
    width: f64,
    pitch: f64,
    min: f64,
    resolution: f64,
    angle: f64,
    region: &Region,
) -> Track {
    let mut fitted = Track {
        points: vec![track.points[0]],
        widths: vec![],
    };
    let threshold = angle.to_radians().cos();
    for edge in track.points.windows(2) {
        let (a, b) = (edge[0], edge[1]);
        let len = length(a, b);
        if len < 1e-6 {
            continue;
        }
        let normal = [(a[1] - b[1]) / len, (b[0] - a[0]) / len];
        let projection = |p: Point2| (p[0] - a[0]) * normal[1] - (p[1] - a[1]) * normal[0];
        let candidates: Vec<_> = track
            .points
            .windows(2)
            .filter_map(|other| {
                let (c, d) = (other[0], other[1]);
                let (x, y) = (projection(c), projection(d));
                (x >= 0. && y <= len && x - y > 1e-6 && x - y >= threshold * length(c, d))
                    .then_some((c, d, x, y))
            })
            .collect();
        let steps = if candidates.is_empty() {
            1
        } else {
            ((len / resolution).ceil() as usize).min(100_000)
        };
        if steps + fitted.points.len() > 1_000_000 {
            return track.clone();
        }
        let mut last_width = width;
        for i in 1..=steps {
            let at = len * i as f64 / steps as f64;
            let pt = if i == steps { b } else { mix(a, b, at / len) };
            let across = candidates
                .iter()
                .filter(|(_, _, x, y)| at <= *x && at >= *y)
                .map(|&(c, d, x, y)| {
                    let p = mix(c, d, (x - at) / (x - y));
                    (p[0] - pt[0]) * normal[0] + (p[1] - pt[1]) * normal[1]
                })
                .filter(|&distance| distance > 0. && distance < width + pitch)
                .min_by(f64::total_cmp);
            let mut w = across.map_or(width, |distance| ((width + distance) * 0.5).max(min));
            if i == steps {
                w = width;
            }
            let delta = 0.5 * (w - width);
            let adjusted = [pt[0] + normal[0] * delta, pt[1] + normal[1] * delta];
            fitted.ramp(adjusted, last_width, w);
            last_width = w;
        }
    }
    if fitted
        .points
        .windows(2)
        .all(|p| region.contains(&geo::Line::new(p[0], p[1])))
    {
        fitted
    } else {
        track.clone()
    }
}

// In a constant-thickness rectangular frame the straight medial line
// meets two 45 degree branches at each corner. The maximal disk touches
// the two outside faces and the inside corner. For effective thickness
// t, its radius r solves sqrt(2) * (t - r) = r.
fn frame_pair(
    region: &Region,
    inset: f64,
    nominal: f64,
    flat: f64,
    correction: f64,
) -> Option<[Track; 2]> {
    use std::f64::consts::{FRAC_1_SQRT_2, SQRT_2};
    let (min, max) = spans(region)?;
    let [hole] = region.0[0].interiors() else {
        return None;
    };
    if (max - min).abs() > 1e-6 {
        return None;
    }
    let t = min + 2. * (inset - correction);
    let branch = t * (SQRT_2 - 1.);
    let extra = branch * SQRT_2 - t * 0.5;
    let pitch = nominal - correction;
    // Once another nominal bead could fit at the peak the corner
    // returns to nominal width, leaving space for the branch.
    let peak = if flat + extra > nominal + 0.5 * pitch {
        nominal
    } else {
        flat + extra
    };
    let delta = (peak - flat) * 0.5;
    let radius = inset + flat * 0.5 - correction;
    let reach = t - radius;
    if reach - branch + delta <= 0. || radius + delta <= 0. {
        return None;
    }
    let build = |ring: &geo::LineString, bore: bool| {
        let mut path = Track {
            points: Vec::new(),
            widths: Vec::new(),
        };
        for i in 0..4 {
            let b = ring.0[i];
            let unit = |j| {
                let v: geo::Coord = ring.0[j] - b;
                v / v.x.hypot(v.y)
            };
            let (u, v) = (unit((i + 3) % 4), unit(i + 1));
            let offset = if bore { -0.5 * flat } else { 0.5 * flat };
            let point = |x, y| {
                let p: geo::Coord = b + u * (offset + x) + v * (offset + y);
                [p.x, p.y]
            };
            let d = if bore { radius } else { reach };
            let start = point(d, 0.);
            if i == 0 {
                path.points.push(start);
            } else {
                path.ramp(start, flat, flat);
            }
            if bore {
                let a = radius - (radius + delta) * FRAC_1_SQRT_2;
                path.ramp(point(a, a), flat, peak);
                path.ramp(point(0., d), peak, flat);
            } else {
                path.ramp(point(d - branch, delta), flat, peak);
                path.ramp(point(delta, delta), peak, peak);
                path.ramp(point(delta, d - branch), peak, peak);
                path.ramp(point(0., d), peak, flat);
            }
        }
        path.ramp(path.points[0], flat, flat);
        path
    };
    let paths = [build(region.0[0].exterior(), false), build(hole, true)];
    paths
        .iter()
        .flat_map(|t| t.points.windows(2))
        .all(|p| region.contains(&geo::Line::new(p[0], p[1])))
        .then_some(paths)
}

// Estimate half of a narrow component's thickness from the last nonempty
// inset. For broad components a single probe is sufficient.
fn half_thickness(region: &Region, limit: f64) -> Option<f64> {
    if let Some((_, max)) = spans(region) {
        return (max <= limit * 2.).then_some(max * 0.5);
    }
    if !inset(region, limit).0.is_empty() {
        return None;
    }
    let (mut lo, mut hi) = (0., limit);
    for _ in 0..22 {
        let d = 0.5 * (lo + hi);
        if inset(region, d).0.is_empty() {
            hi = d;
        } else {
            lo = d;
        }
    }
    Some(lo)
}

fn short_edges(p: &[Point2], limit: f64, tolerance: f64) -> Vec<usize> {
    let n = p.len() - 1;
    let mut kept = vec![0, 1];
    let mut pending = 0.;
    for i in 2..=n {
        let k = kept.len();
        let (a, b, c) = (p[kept[k - 2]], p[kept[k - 1]], p[i]);
        let ab = length(a, b);
        let bc = length(b, c);
        if ab < limit && bc <= 2. * limit && length(a, c) > ab.max(bc) && k + n - i > 3 {
            let error = pending + length(b, mix(a, c, ab / (ab + bc)));
            if error <= tolerance {
                kept[k - 1] = i;
                pending = error;
                continue;
            }
        }
        pending = 0.;
        kept.push(i);
    }
    kept
}

// Triangulating a twisted surface can create a shallow notch on each
// facet. Apply the outline reduction before the wall pass if it removes
// those notches completely. Do not bridge a slot or enter another island.
fn shallow_facets(track: &mut Track, region: &Region, opts: WallSettings) -> bool {
    let limit = opts.wall_maximum_resolution;
    let width = track.widths[0];
    let mut outline = geo::LineString::from(track.points.clone());
    crate::dimensions::clean_ring(&mut outline);
    let mut p: Vec<Point2> = outline.0.into_iter().map(Into::into).collect();
    let n = p.len() - 1;
    if n < 6 || p.windows(2).any(|w| length(w[0], w[1]) > 2. * limit) {
        return false;
    }
    // Start after an edge which cannot be removed, otherwise use the
    // left extremum to avoid making the cut depend on the offset routine.
    let first = (0..n)
        .min_by(|&a, &b| {
            let short = |i| length(p[(i + n - 1) % n], p[i]) < limit;
            short(a).cmp(&short(b)).then(p[a][0].total_cmp(&p[b][0]))
        })
        .unwrap();
    p[..n].rotate_left(first);
    p[n] = p[0];
    let kept = short_edges(&p, limit, opts.wall_maximum_deviation);
    if kept.len() == n + 1 || kept.len() <= 5 {
        return false;
    }
    let ring = geo::LineString::from_iter(kept.iter().map(|&i| p[i]));
    if !ring.is_convex() || !region.contains(&ring) {
        return false;
    }
    let mut candidate = Track::uniform(kept.into_iter().map(|i| p[i]).collect(), width);
    simplify_convex(&mut candidate, opts);
    if !region.contains(&geo::LineString::from(candidate.points.clone())) {
        return false;
    }
    *track = candidate;
    true
}

// In a solid convex section every chord stays in material. Arachne removes
// short incoming edges before simplifying the wall itself. The replacement
// chord may exceed the resolution, provided its deviation stays bounded.
fn simplify_convex(track: &mut Track, opts: WallSettings) {
    use geo::{Distance, Euclidean, Line, Point};
    let limit = opts.wall_maximum_resolution;
    let tolerance = opts.wall_maximum_deviation;
    let p = &mut track.points;
    let n = p.len() - 1;
    // Anchor the closed pass at an extremum, independently of the vertex
    // selected as the start of the buffer operation.
    let first = (0..n)
        .min_by(|&a, &b| {
            p[a][0]
                .total_cmp(&p[b][0])
                .then(p[a][1].total_cmp(&p[b][1]))
        })
        .unwrap();
    p[..n].rotate_left(first);
    p[n] = p[0];
    let kept = short_edges(p, limit, tolerance);
    // A second pass joins half edges across gentle turns. Check against
    // the original vertices, including removed ones, so errors from the
    // two passes cannot compound beyond the selected deviation.
    let count = kept.len() - 1;
    let mid = |i: usize| mix(p[kept[i]], p[kept[i + 1]], 0.5);
    let smooth = (0..count).all(|i| {
        let (a, b) = (kept[i], kept[i + 1]);
        if length(p[a], p[b]) > 2. * limit {
            return false;
        }
        let m = mid(i);
        let left = Line::new(mid((i + count - 1) % count), m);
        let right = Line::new(m, mid((i + 1) % count));
        p[a..b].iter().all(|&q| {
            let point = Point::from(q);
            Euclidean.distance(&point, &left) <= tolerance
                || Euclidean.distance(&point, &right) <= tolerance
        })
    });
    for i in 0..count {
        p[i] = if smooth {
            mix(p[kept[i]], p[kept[i + 1]], 0.5)
        } else {
            p[kept[i]]
        };
    }
    p[count] = p[0];
    p.truncate(count + 1);
    track.widths.truncate(count);
}

// Only combine short adjacent segments if both their path and bead width
// stay within tolerance and the chord does not cross a void.
fn simplify(track: &mut Track, opts: WallSettings, region: &impl Contains<geo::Line>) {
    let limit = opts.wall_maximum_resolution;
    let tolerance = opts.wall_maximum_deviation;
    let width_tolerance = tolerance.min(opts.wall_transition_filter_deviation * opts.nozzle / 100.);
    let mut dst = 0;
    for i in 0..track.widths.len() {
        let c = track.points[i + 1];
        if dst > 0 && (track.widths[dst - 1] - track.widths[i]).abs() <= width_tolerance {
            let (a, b) = (track.points[dst - 1], track.points[dst]);
            let (ab, bc, ac) = (length(a, b), length(b, c), length(a, c));
            if ac > ab.max(bc) && ac <= limit {
                let t = ab / (ab + bc);
                if length(b, mix(a, c, t)) <= tolerance && region.contains(&geo::Line::new(a, c)) {
                    track.widths[dst - 1] = track.widths[dst - 1] * t + track.widths[i] * (1. - t);
                    track.points[dst] = c;
                    continue;
                }
            }
        }
        track.widths[dst] = track.widths[i];
        dst += 1;
        track.points[dst] = c;
    }
    track.points.truncate(dst + 1);
    track.widths.truncate(dst);
}

// Tangent fillets for regular polygon holes and rectangular cutouts.
fn round_reentrant(
    track: &mut Track,
    width: f64,
    radius: f64,
    opts: WallSettings,
    tee: Option<&tee::Tee>,
) -> bool {
    let tolerance = opts.wall_maximum_deviation;
    let n = track.widths.len();
    if n < 3
        || !track.closed()
        || radius < 1e-5
        || track.widths.iter().any(|w| (w - width).abs() > 1e-6)
    {
        return false;
    }
    let p = &track.points;
    let hole = p
        .windows(2)
        .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
        .sum::<f64>()
        < 0.;
    let turn = |i: usize| {
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[i + 1]);
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        let dot = (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]);
        if cross >= 0. || (!hole && dot.abs() > -cross * 1e-4) {
            return 0.;
        }
        let angle = (-cross).atan2(dot);
        if (0.25..=2.1).contains(&angle) {
            angle
        } else {
            0.
        }
    };
    let tangent = |angle: f64| radius * (angle * 0.5).tan();
    let mut points = Vec::new();
    let mut copied = 0;
    for i in 0..n {
        let angle = turn(i);
        if angle == 0. {
            continue;
        }
        let prev = (i + n - 1) % n;
        let (a, b, c) = (p[prev], p[i], p[i + 1]);
        let (ab, bc) = (length(a, b), length(b, c));
        let reach = tangent(angle);
        if ab <= reach + tangent(turn(prev)) + 1e-5
            || bc <= reach + tangent(turn((i + 1) % n)) + 1e-5
        {
            continue;
        }
        points.extend_from_slice(&p[copied..i]);
        let start = mix(b, a, reach / ab);
        let end = mix(b, c, reach / bc);
        points.push(start);
        // Bound the sagitta (the gap between the arc and its chord).
        let step = 2. * (1. - tolerance / radius).clamp(0., 1.).acos();
        let steps = (angle / step).ceil() as usize;
        if steps > 1 {
            let center = [
                start[0] + radius * (b[1] - a[1]) / ab,
                start[1] - radius * (b[0] - a[0]) / ab,
            ];
            let base = (start[1] - center[1]).atan2(start[0] - center[0]);
            let add = |delta: f64| {
                let (s, c) = (base - delta).sin_cos();
                [center[0] + radius * c, center[1] + radius * s]
            };
            if let Some((shift, samples)) = tee.and_then(|tee| tee.samples(i, radius, opts)) {
                if shift > 0. {
                    *points.last_mut().unwrap() = mix(start, b, shift / reach);
                }
                points.extend(samples.into_iter().map(add));
            } else {
                for j in 1..steps {
                    points.push(add(angle * j as f64 / steps as f64));
                }
            }
        }
        points.push(end);
        copied = i + 1;
    }
    if copied != 0 {
        points.extend_from_slice(&p[copied..n]);
        points.push(points[0]);
        *track = Track::uniform(points, width);
    }
    copied != 0
}

// Consecutive short edges at a stepped aperture can leave too little
// straight length for independent tangent fillets. Round these corners
// together using the original hole for both the wall and the next core.
fn round_shoulder(
    region: &mut Region,
    material: &Region,
    remaining: &Region,
    radius: f64,
    tolerance: f64,
) -> bool {
    use geo::algorithm::orient::{Direction, Orient};
    let ([island], [part]) = (material.0.as_slice(), region.0.as_mut_slice()) else {
        return false;
    };
    let [hole] = island.interiors() else {
        return false;
    };
    if radius <= 0. || part.interiors().len() != 1 || hole.is_convex() {
        return false;
    }
    let original = geo::Polygon::new(hole.clone(), vec![]).orient(Direction::Default);
    let step = 2. * (1. - tolerance / radius).clamp(0., 1.).acos();
    let mut expanded =
        original.buffer_with_style(BufferStyle::new(radius).line_join(LineJoin::Round(step)));
    crate::dimensions::clean_offset(&mut expanded);
    let [p] = expanded.0.as_slice() else {
        return false;
    };
    if !p.interiors().is_empty()
        || !remaining.contains(p.exterior())
        || !geo::Polygon::new(part.exterior().clone(), vec![]).contains(p.exterior())
    {
        return false;
    }
    let mut line = p.exterior().clone();
    line.0.reverse();
    part.interiors_mut(|rings| rings[0] = line);
    true
}

// Successive passes around an opening share a fillet center. Offsets can
// leave collinear vertices at a notch, so measure the available tangent
// along the full side before deciding whether the deeper pass will fit.
fn fillet(
    track: &mut Track,
    core: Option<&mut geo::Polygon>,
    junction: &mut Option<Box<geo::Polygon>>,
    radius: f64,
    width: f64,
    pitch: f64,
    opts: WallSettings,
) {
    if track.is_hole() {
        round_reentrant(track, width, radius, opts, None);
        return;
    }
    if track.widths.len() <= 4 || track.widths.iter().any(|w| (*w - width).abs() > 1e-6) {
        return;
    }
    let mut ring = geo::LineString::from(track.points.clone());
    if ring.is_convex() {
        return;
    }
    crate::dimensions::clean_ring(&mut ring);
    let mut rounded = Track::uniform(ring.0.iter().map(|p| (*p).into()).collect(), width);
    let tee = tee::Tee::find(&rounded.points, radius);
    if !round_reentrant(&mut rounded, width, radius, opts, tee.as_ref()) {
        return;
    }
    *track = rounded;
    // Carry the fillet into an intact core only. A collapsed neck or
    // recovered rib may have already reserved part of the fill mask.
    let Some(core) = core else { return };
    let offset = |r| {
        inset(
            &MultiPolygon(vec![geo::Polygon::new(r, vec![])]),
            pitch * 0.5,
        )
    };
    let uniform = tee.map(|_| Track::uniform(ring.0.iter().map(|p| (*p).into()).collect(), width));
    if offset(ring).xor(core).unsigned_area() < 1e-5 {
        // Keep the nominal shell symmetric for surface and bridge masks.
        // The medial samples at the infill radius determine the ends of
        // short strokes where two concentric fills meet the same raster.
        let mut fitted = if let Some(mut uniform) = uniform {
            let mut outline = core.exterior().clone();
            crate::dimensions::clean_ring(&mut outline);
            let mut contour =
                Track::uniform(outline.0.iter().map(|p| (*p).into()).collect(), width);
            let reach = radius + 0.5 * pitch;
            if let Some(turns) = tee::Tee::find(&contour.points, reach)
                && round_reentrant(&mut contour, width, reach, opts, Some(&turns))
            {
                *junction = Some(Box::new(geo::Polygon::new(contour.points.into(), vec![])));
            }
            round_reentrant(&mut uniform, width, radius, opts, None);
            offset(geo::LineString::from(uniform.points))
        } else {
            offset(geo::LineString::from(track.points.clone()))
        };
        if topology(&fitted) == (1, 0) {
            crate::dimensions::clean_offset(&mut fitted);
            *core = fitted.0.pop().unwrap();
        }
    }
}

// Remove tangent stubs left by expanding holes. Repeated offsets
// can otherwise turn them into spurious single-bead gaps.
fn clean_holes(region: &mut Region) {
    for shape in &mut region.0 {
        shape.interiors_mut(|rings| rings.iter_mut().for_each(crate::dimensions::clean_ring));
    }
}

pub(crate) struct Plan {
    pub walls: Vec<Vec<Track>>,
    pub gaps: Vec<Track>,
    pub fill: Region,
    pub junction: Option<Box<geo::Polygon>>,
    pub reduced: bool,
}
fn topology(r: &Region) -> (usize, usize) {
    (r.0.len(), r.iter().map(|p| p.interiors().len()).sum())
}

fn merge_depths(target: &mut Vec<Vec<Track>>, source: Vec<Vec<Track>>) {
    for (depth, mut tracks) in source.into_iter().enumerate() {
        if let Some(level) = target.get_mut(depth) {
            level.append(&mut tracks);
        } else {
            target.push(tracks);
        }
    }
}

// Classic may shrink the outer line of a short narrow island by
// half the 22% overlap allowance (PerimeterGenerator::process_classic).
const SHORT_OVERLAP: f64 = 0.22;
pub(crate) fn short_width(width: f64, pitch: f64) -> f64 {
    width - 0.5 * SHORT_OVERLAP * pitch
}

pub(crate) fn plan(
    material: &Region,
    width: f64,
    pitch: f64,
    loops: u8,
    opts: WallSettings,
) -> Result<Plan, String> {
    let adaptive = opts.generator == Generator::Arachne;
    let nominal = width;
    let correction = width - pitch;
    let inner = opts.inner_width.unwrap_or(nominal);
    let height = correction / (1. - std::f64::consts::FRAC_PI_4);
    let minimum = opts.min_feature_size * opts.nozzle / 100.;
    let bead_floor = opts.min_bead_width * opts.nozzle / 100.;
    let mut walls = Vec::new();
    let mut gaps = Vec::new();
    let mut reduced = false;
    let mut junction = None;
    let mut remaining = material.clone();
    // Solve independent thin frames and tapers before the general offset pass.
    // A one-wall taper can leave a small pocket at its broad end.
    let mut pockets = Vec::new();
    let mut solved = Vec::new();
    if adaptive {
        remaining.0.retain(|poly| {
            if let Some(track) = frame::single(poly, width, correction, opts) {
                reduced |= loops > 1;
                merge_depths(&mut solved, vec![vec![track]]);
                return false;
            }
            let Some((paths, pocket)) = taper::plan(poly, width, correction, loops, opts) else {
                return true;
            };
            reduced |= paths.len() < usize::from(loops);
            pockets.extend(pocket);
            merge_depths(&mut solved, paths);
            false
        });
        if remaining.0.is_empty() && !solved.is_empty() {
            return Ok(Plan {
                walls: solved,
                gaps,
                fill: MultiPolygon(pockets),
                junction,
                reduced,
            });
        }
    }
    let mut wall_inset = 0.;
    for depth in 0..loops {
        let width = if depth == 0 {
            opts.outer_width.unwrap_or(nominal)
        } else {
            inner
        };
        let pitch = width - correction;
        let precise =
            depth == 0 && opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
        // Classic uses the mean width for the first pair. Arachne
        // adjusts the outer inset by half the width/spacing difference.
        let extra_spacing = if !precise {
            0.
        } else if adaptive {
            correction * 0.5
        } else {
            correction
        };
        let mut tracks = Vec::new();
        // The medial diameter is measured on the original outline. Orca
        // places bead centers on an inset outline and uses pitch there.
        let inset_loss = if precise && adaptive { correction } else { 0. };
        let boundary = if adaptive {
            let split = (2. * bead_floor / width - 1.).clamp(0.01, 0.99);
            ((1. + split) * pitch + correction + inset_loss).max(width)
        } else {
            width
        };
        let wide = if adaptive || opts.detect_thin_wall && depth == 0 {
            let (wide, thin) = separate(&remaining, boundary / 2.);
            for poly in &thin {
                let mut paths = skeleton(
                    poly,
                    minimum,
                    boundary * 1.5,
                    if adaptive && depth > 0 {
                        (pitch * (bead_floor / width).clamp(0.01, 0.99) + correction).max(height)
                    } else {
                        (bead_floor + correction).max(height)
                    },
                    inset_loss,
                    0.,
                )?;
                if adaptive {
                    paths.retain(|t| t.keep_open_wall(opts.min_length_factor, correction));
                    crate::medial::remove_covered_spurs(&mut paths);
                }
                if paths.is_empty() && poly.unsigned_area() > 1e-4 {
                    reduced = true;
                }
                tracks.extend(paths);
            }
            wide
        } else {
            remaining.clone()
        };
        let rib_count = tracks.len();
        let single = wide.0.len() == 1;
        let mut rounded_hole = false;
        let mut next = Vec::new();
        for poly in wide.0 {
            let region = MultiPolygon(vec![poly]);
            // Reserve room for the remaining pairs. Distribute any deviation
            // over the innermost N pairs, preserving outside dimensions.
            let mut line_width = width;
            if !adaptive && depth == 0 && !opts.detect_thin_wall {
                let narrow = width + (1. - SHORT_OVERLAP) * pitch;
                if region.unsigned_area() < 10. * narrow
                    && inset(&region, 0.5 * narrow).0.is_empty()
                {
                    line_width = short_width(width, pitch).max(height);
                }
            }
            let mut consumed = false;
            let count = loops - depth;
            // The requested wall count is an upper bound. On a parallel
            // strip, add the next centre line only when its available
            // pitch reaches the Arachne middle-bead threshold.
            let middle = (inner - correction) * (bead_floor / inner).clamp(0.01, 0.99);
            if adaptive
                && count > 1
                && let Some((lo, hi)) = spans(&region)
                && (hi - lo).abs() < 1e-6
                && hi < 2. * pitch + correction + inset_loss + middle
            {
                line_width = (0.5 * (hi + correction - inset_loss)).max(height);
                consumed = true;
            } else if adaptive && count <= opts.wall_distribution_count {
                let target = width
                    + (inner - correction) * f64::from(count - 1)
                    + if count > 1 { extra_spacing } else { 0. };
                // Keep a full pitch of solid fill between the last two
                // perimeters of a uniform frame. The first precise offset
                // has already been consumed at inner depths.
                // The one-pair limit uses the same 0.01 mm transition
                // to a central fill pocket as a taper at constant width.
                let pocket = count == 1
                    && depth == 0
                    && region.0[0].interiors().is_empty()
                    && spans(&region)
                        .is_some_and(|(span, _)| span >= 2. * pitch + inner - 0.01 + inset_loss);
                let reserve = count == 1
                    && depth > 0
                    && !region.0[0].interiors().is_empty()
                    && spans(&region)
                        .is_some_and(|(lo, hi)| hi - lo < 1e-5 && lo > width + 2. * pitch + 1e-6);
                // On an elbow a full pitch left behind the last wall
                // is usable by a continuous medial infill line.
                let elbow = count == 1
                    && depth > 0
                    && region.0[0].interiors().is_empty()
                    && !region.0[0].exterior().is_convex();
                let limit = if elbow {
                    width * 0.5 + pitch
                } else {
                    target + pitch * 0.5
                };
                if !pocket
                    && !reserve
                    && let Some(radius) = half_thickness(&region, limit)
                {
                    let allowance = if count == 1 {
                        (correction - inset_loss) * 0.5
                    } else {
                        0.
                    };
                    let proposed = width + (radius + allowance - target) / f64::from(count);
                    if count == 1 || proposed >= bead_floor.max(height) {
                        line_width = proposed.max(height);
                        consumed = count == 1;
                    }
                }
            }
            if consumed
                && depth > 0
                && rib_count == 0
                && opts.precise_outer_wall
                && opts.sequence == Sequence::InnerOuter
                && opts.wall_distribution_count == 1
                && let Some(pair) = frame_pair(&region, wall_inset, width, line_width, correction)
            {
                tracks.extend(pair);
                continue;
            }
            let offset = if consumed {
                line_width * 0.5 + (correction - inset_loss) * 0.25
            } else {
                line_width * 0.5
            };
            let mut wall = inset(&region, offset);
            rounded_hole = single
                && adaptive
                && !consumed
                && rib_count == 0
                && round_shoulder(
                    &mut wall,
                    material,
                    &remaining,
                    wall_inset + offset,
                    opts.wall_maximum_deviation,
                );
            if !adaptive || rib_count > 0 {
                // Miter tangent stubs can split a rib landing edge or
                // introduce extra Classic seam candidates and moves.
                crate::dimensions::clean_offset(&mut wall);
            } else if !consumed {
                clean_holes(&mut wall);
            }
            if topology(&wall) != topology(&region) {
                // A collapsed neck can leave two printable islands.
                // Keep both and warn, failing only on a lost outer wall.
                if depth == 0 && !adaptive && !opts.detect_thin_wall && wall.0.is_empty() {
                    return Err(
                        "Una parete è troppo sottile per la larghezza di estrusione selezionata."
                            .into(),
                    );
                }
                reduced = true;
            }
            let start = tracks.len();
            for shape in &wall {
                for ring in std::iter::once(shape.exterior()).chain(shape.interiors()) {
                    tracks.push(Track::uniform(
                        ring.0.iter().map(|c| [c.x, c.y]).collect(),
                        line_width,
                    ));
                }
            }
            if !consumed {
                let distance = if depth + 1 == loops {
                    0.5 * (width + pitch)
                } else {
                    line_width - correction + extra_spacing
                };
                let mut core = inset(&region, distance);
                clean_holes(&mut core);
                if rounded_hole {
                    round_shoulder(
                        &mut core,
                        material,
                        &wall,
                        wall_inset + distance,
                        opts.wall_maximum_deviation,
                    );
                }
                let pair = adaptive
                    && depth + 1 == loops
                    && tracks.len() == start + 1
                    && tracks[start].points.len() < 512;
                if pair
                    && let (filled, slivers) = separate(&core, 0.5 * pitch)
                    && !slivers.0.is_empty()
                {
                    let fitted = fit_pair(
                        &tracks[start],
                        width,
                        pitch,
                        bead_floor.max(height),
                        opts.wall_maximum_resolution,
                        opts.wall_transition_angle,
                        &region,
                    );
                    let widened = fitted.widths.iter().any(|w| *w > width + 1e-4);
                    tracks[start] = fitted;
                    if widened {
                        next.extend(filled.0);
                        continue;
                    }
                }
                next.extend(core.0);
            }
        }
        if rib_count > 0 && tracks.len() > rib_count {
            let (ribs, regular) = tracks.split_at_mut(rib_count);
            join_ribs(
                ribs,
                regular,
                &remaining,
                width * 0.5 + opts.wall_transition_length * opts.nozzle / 100.,
                if adaptive {
                    opts.wall_transition_length * opts.nozzle / 100.
                } else {
                    0.
                },
                correction,
            );
        }
        if adaptive {
            let single_core = depth + 1 == loops
                && tracks.len() == 1
                && matches!(next.as_slice(), [p] if p.interiors().is_empty());
            for track in &mut tracks {
                if rib_count == 0
                    && track.closed()
                    && track.widths.len() > 4
                    && track.widths.iter().all(|w| *w == track.widths[0])
                    && let [polygon] = &remaining.0[..]
                    && polygon.interiors().is_empty()
                {
                    if polygon.exterior().is_convex() {
                        simplify_convex(track, opts);
                        continue;
                    }
                    if shallow_facets(track, &remaining, opts) {
                        continue;
                    }
                }
                simplify(track, opts, &remaining);
                if rib_count == 0 && track.closed() && !(rounded_hole && track.is_hole()) {
                    let radius = wall_inset + 0.5 * width - correction;
                    let core = single_core.then(|| &mut next[0]);
                    fillet(track, core, &mut junction, radius, width, pitch, opts);
                }
            }
        }
        if tracks.is_empty() {
            if depth == 0 {
                return Err("Una parete è troppo sottile per la larghezza selezionata.".into());
            }
            reduced = true;
            break;
        }
        walls.push(tracks);
        wall_inset += pitch + extra_spacing;
        remaining = MultiPolygon(next);
        if remaining.0.is_empty() {
            reduced |= depth + 1 < loops;
            break;
        }
    }
    merge_depths(&mut walls, solved);
    // Classic on hollow parts has no gap pass. A strip half a pitch
    // wide can still take a solid line after overlap with both walls.
    let radius = if !adaptive && !opts.gap_fill {
        0.25
    } else {
        0.5
    };
    let (mut fill, slivers) = separate(&remaining, radius * pitch);
    fill.0.extend(pockets);
    if !slivers.0.is_empty() || fill.0.len() != 1 {
        junction = None;
    }
    if opts.gap_fill {
        for poly in &slivers {
            if !adaptive
                && fill.0.is_empty()
                && let Some(slot) = classic_slot(poly, width, height, correction, loops, opts)
            {
                gaps.extend(slot);
                continue;
            }
            gaps.extend(skeleton(
                poly,
                0.17 * width,
                1.5 * width,
                height,
                0.,
                if adaptive {
                    0.
                } else {
                    opts.filter_out_gap_fill
                },
            )?);
        }
        // Perimeter slivers under Arachne are single beads. Surface gaps
        // and Classic perimeter gaps use the separate absolute cutoff.
        if adaptive {
            gaps.retain(|t| t.keep_open_wall(opts.min_length_factor, correction));
        }
    }
    Ok(Plan {
        walls,
        gaps,
        fill,
        junction,
        reduced,
    })
}

fn rectangle(points: &[Point2]) -> bool {
    if points.len() != 5 {
        return false;
    }
    let edge = |i: usize| {
        let (a, b) = (points[i], points[i + 1]);
        [b[0] - a[0], b[1] - a[1]]
    };
    for i in 0..4 {
        let (a, b) = (edge(i), edge((i + 1) % 4));
        let product = a[0].hypot(a[1]) * b[0].hypot(b[1]);
        if product < 1e-8 || (a[0] * b[0] + a[1] * b[1]).abs() > 1e-5 * product {
            return false;
        }
    }
    true
}

// ExPolygon::medial_axis extends free ends up to the gap boundary
// before applying the length filter. For an isolated rectangular slot
// the two intersections are simply the midpoints of the short sides.
fn classic_slot(
    poly: &geo::Polygon,
    width: f64,
    height: f64,
    correction: f64,
    loops: u8,
    opts: WallSettings,
) -> Option<Vec<Track>> {
    if !poly.interiors().is_empty() || poly.exterior().0.len() != 5 {
        return None;
    }
    let points = poly
        .exterior()
        .0
        .iter()
        .map(|p| [p.x, p.y])
        .collect::<Vec<_>>();
    if !rectangle(&points) {
        return None;
    }
    let i = usize::from(length(points[0], points[1]) > length(points[1], points[2]));
    // The last offset is half a width plus half a pitch. With a
    // precise first wall the gap instead starts a full width in.
    let trim = if loops == 1 && opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter {
        correction * 0.5
    } else {
        0.
    };
    let spacing = length(points[i], points[i + 1]) - 2. * trim;
    let a = mix(points[i], points[i + 1], 0.5);
    let b = mix(points[i + 2], points[i + 3], 0.5);
    if spacing < 0.17 * width || spacing > 1.5 * width {
        return None;
    }
    let span = length(a, b);
    let line = (span - 2. * trim >= opts.filter_out_gap_fill.max(2. * spacing)).then(|| {
        Track::uniform(
            vec![mix(a, b, trim / span), mix(b, a, trim / span)],
            (spacing + correction).max(height),
        )
    });
    Some(line.into_iter().collect())
}

// On a rectangular prism all four exposed corners tie. Classic starts
// at the right extremum after the scanline cut. Arachne usually starts
// at the rear corner when it lies on the right half of the part.
pub(crate) fn rectangular_start(points: &[Point2], generator: Generator) -> Option<usize> {
    if !rectangle(points) {
        return None;
    }
    let extremum = |axis: usize| {
        (0..4)
            .max_by(|&i, &j| {
                points[i][axis]
                    .total_cmp(&points[j][axis])
                    .then(points[i][1 - axis].total_cmp(&points[j][1 - axis]))
            })
            .unwrap()
    };
    let rear = extremum(1);
    if generator == Generator::Arachne && points[rear][0] >= points[(rear + 2) % 4][0] - 1e-6 {
        return Some(rear);
    }
    Some(extremum(0))
}

// Return a vertex index, preferring reentrant corners that conceal a seam.
// Aligned modes deliberately ignore entry travel so identical layers agree.
pub(crate) fn seam(
    track: &Track,
    entry: Point2,
    center: Option<Point2>,
    layer: usize,
    opts: WallSettings,
) -> usize {
    let n = track.widths.len();
    let points = &track.points;
    if !track.closed() {
        return if length(entry, points[n]) < length(entry, points[0]) {
            n
        } else {
            0
        };
    }
    if opts.seam == Seam::Aligned
        && center.is_none()
        && n == 4
        && !track.is_hole()
        && let Some(i) = rectangular_start(points, opts.generator)
    {
        return i;
    }
    if opts.seam == Seam::Random {
        let mut x = (layer as u64 + 1).wrapping_mul(0x9E3779B97F4A7C15)
            ^ points[0][0].to_bits()
            ^ points[0][1].to_bits().rotate_left(21);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        return (x ^ (x >> 27)) as usize % n;
    }
    let score = |i: usize| {
        let (a, b, c) = (points[(i + n - 1) % n], points[i], points[i + 1]);
        let turn = ((b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]))
            / (length(a, b) * length(b, c)).max(1e-12);
        let hidden = if turn < -0.15 { 1. } else { 0. };
        match opts.seam {
            Seam::Nearest => -length(entry, b),
            Seam::Back => b[1],
            Seam::AlignedBack => b[1] + hidden * 2.,
            Seam::Aligned => {
                hidden * 5000. + turn.abs() * 1500. + center.map_or(b[1], |p| -length(p, b))
            }
            Seam::Random => unreachable!(),
        }
    };
    (0..n)
        .max_by(|&i, &j| {
            score(i)
                .total_cmp(&score(j))
                .then(points[i][0].total_cmp(&points[j][0]))
        })
        .unwrap()
}

pub(crate) fn trim_end(path: &mut Track, mut gap: f64) {
    if gap <= 0. || !path.closed() {
        return;
    }
    gap = gap.min(path.length() * 0.1);
    while gap > 0. {
        let n = path.widths.len();
        let (a, b) = (path.points[n - 1], path.points[n]);
        let d = length(a, b);
        if gap < d {
            path.points[n] = mix(a, b, 1. - gap / d);
            break;
        }
        path.points.pop();
        path.widths.pop();
        gap -= d;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{Distance, Euclidean, LineString, Point};

    #[test]
    fn convex_simplification_bounds_total_wall_deviation() {
        for (sides, resolution, deviation, expected) in [
            (128, 0.5, 0.025, 64),
            (128, 0.3, 0.025, 128),
            (128, 0.5, 0.005, 128),
            (64, 0.5, 0.025, 64),
            (32, 0.5, 0.025, 32),
        ] {
            let mut points: Vec<_> = (0..sides)
                .map(|i| {
                    let (s, c) =
                        (std::f64::consts::TAU * f64::from(i) / f64::from(sides)).sin_cos();
                    [7.8 * c, 7.8 * s]
                })
                .collect();
            points.push(points[0]);
            let mut track = Track::uniform(points.clone(), 0.4);
            simplify_convex(
                &mut track,
                WallSettings {
                    wall_maximum_resolution: resolution,
                    wall_maximum_deviation: deviation,
                    ..Default::default()
                },
            );
            assert!(track.closed());
            assert_eq!(track.widths, vec![0.4; expected]);
            assert_eq!(track.points.len(), expected + 1);
            let line = LineString::from(track.points);
            for p in points {
                assert!(Euclidean.distance(&Point::from(p), &line) <= deviation);
            }
        }
    }
}
