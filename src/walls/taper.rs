//! Beading along a straight medial branch between two end caps. Both sides
//! of a tapered rib use a common coordinate along the angle bisector.
pub(super) mod classic;
mod fork;
mod solid;
use super::{Point2, Sequence, Track, WallSettings, length};
use geo::{Contains, Coord, IsConvex, Orient, Polygon, orient::Direction};
pub(crate) use solid::tapered_solid;

fn dot(a: Coord, b: Coord) -> f64 {
    a.x * b.x + a.y * b.y
}

struct Rib {
    origin: Coord,
    axis: Coord,
    sides: [Coord; 2],
    caps: [Coord; 2],
    span: f64,
    radius: f64,
    slope: f64,
    profile: Vec<(f64, f64)>,
}

// Measure the shortest chord to the opposite flank from each sample
// on a symmetric rib. Both sides have the same distance at a given
// axial position. Corners retain the separate cap treatment.
pub(crate) fn flank_width(poly: &Polygon) -> Option<impl Fn(Coord, Coord) -> Option<f64>> {
    let rib = Rib::new(poly)?;
    if rib
        .caps
        .iter()
        .any(|&v| super::grid::cross(v, rib.axis).abs() > 1e-4)
    {
        return None;
    }
    let cos = (1. - rib.slope * rib.slope).sqrt();
    Some(move |point, normal| {
        if dot(normal, rib.axis).abs() > 0.5 {
            return None;
        }
        let v = point - rib.origin;
        let chord = 2. * super::grid::cross(rib.axis, v).abs() * cos;
        // Beyond the narrow cap the infinite supporting line is no
        // longer the opposite edge. Keep the general corner estimate.
        (dot(v, rib.axis) + rib.radius >= chord * rib.slope).then_some(chord)
    })
}

impl Rib {
    fn wide_first(&self) -> bool {
        // The leftmost end of each cap determines the direction of
        // the half-edge used when inserting the transition nodes.
        let cap = self.caps[1];
        cap.y < 0. || (cap.y == 0. && cap.x > 0.)
    }

    fn reversed(&self, opts: WallSettings) -> bool {
        // Only tied transition ends also reverse the pair traversal.
        opts.wall_transition_length == 0. && self.wide_first()
    }

    fn new(poly: &Polygon) -> Option<Self> {
        Self::with_aspect(poly, 2.)
    }

    fn with_aspect(poly: &Polygon, aspect: f64) -> Option<Self> {
        let ring = poly.exterior();
        if ring.0.len() != 5 || !poly.interiors().is_empty() || !ring.is_strictly_convex() {
            return None;
        }
        let edge = |i: usize| ring.0[i + 1] - ring.0[i];
        let len = |i| {
            let v = edge(i);
            v.x.hypot(v.y)
        };
        let i = usize::from(len(1) > len(0));
        if len(i).min(len(i + 2)) < aspect * len((i + 1) % 4).max(len((i + 3) % 4)) {
            return None;
        }
        Self::from_flanks([0, 1, 2, 3].map(|j| ring.0[(i + j) % 4]))
    }

    // Opposite edges 0 and 2 are the flanks. A clipped pocket already
    // identifies these, even if extending them makes the cap longer.
    fn from_flanks(points: [Coord; 4]) -> Option<Self> {
        let normal = |i: usize| {
            let v = points[(i + 1) % 4] - points[i];
            Coord { x: v.y, y: -v.x } / v.x.hypot(v.y)
        };
        let mut ends = [1, 3];
        let sides = [normal(0), normal(2)];
        let sum = sides[0] + sides[1];
        let slope = sum.x.hypot(sum.y) * 0.5;
        if slope < 1e-5 {
            return None;
        }
        let axis = sum * (-0.5 / slope);
        // Intersect the bisector of the long edges with the bisector of
        // each side/cap pair. Each endpoint touches three boundaries.
        if dot(axis, normal(ends[0])) > 0. {
            ends.reverse();
        }
        let caps = ends.map(normal);
        if dot(axis, caps[0]) > -0.95 || dot(axis, caps[1]) < 0.95 {
            return None;
        }
        let a = points[0];
        let diff = sides[0] - sides[1];
        let p = a + diff * (dot(a - points[2], sides[1]) / dot(diff, diff));
        let radius = dot(a - p, sides[0]);
        let [lo, hi] =
            ends.map(|k| (dot(points[k] - p, normal(k)) - radius) / (slope + dot(axis, normal(k))));
        let origin = p + axis * lo;
        let span = hi - lo;
        let radius = radius + slope * lo;
        if !(span > 0. && radius > 0.) {
            return None;
        }
        Some(Self {
            origin,
            axis,
            sides,
            caps,
            span,
            radius,
            slope,
            profile: Vec::new(),
        })
    }

    // Foot compensation protects narrow sections. The two flanks of
    // a symmetric taper still share their original bisector, but the
    // radius no longer grows at a constant rate. Project each matched
    // pair of corrected samples back onto its original medial spoke.
    fn compensated(source: &Polygon, poly: &Polygon, opts: WallSettings) -> Option<Self> {
        const EPS: f64 = 1e-4;
        let mut rib = Self::new(source)?;
        let ring = poly.exterior();
        if !poly.interiors().is_empty()
            || !(7..=65).contains(&ring.0.len())
            || rib
                .caps
                .iter()
                .any(|&v| super::grid::cross(v, rib.axis).abs() > EPS)
        {
            return None;
        }
        let cos = (1. - rib.slope * rib.slope).sqrt();
        let mut flanks = [Vec::new(), Vec::new()];
        let mut cap = 0_f64;
        for &p in &ring.0[..ring.0.len() - 1] {
            let v = p - rib.origin;
            let y = super::grid::cross(rib.axis, v);
            let r = y.abs() / cos;
            let x = dot(rib.axis, v) + r * rib.slope;
            // The narrow corners move along the bisector of the cap and
            // each flank. A point between them is farther from the flank
            // than from the original cap, even on an indented cap.
            let from_cap = dot(rib.axis, v) + rib.radius;
            let from_side = rib.radius + x * rib.slope - r;
            if x < 0. && from_side > from_cap + EPS {
                cap = cap.max(from_cap);
                continue;
            }
            flanks[usize::from(y > 0.)].push((x, r));
        }
        let [mut left, mut right] = flanks;
        if left.len() < 2 || left.len() != right.len() {
            return None;
        }
        left.sort_by(|a, b| a.0.total_cmp(&b.0));
        right.sort_by(|a, b| a.0.total_cmp(&b.0));
        for ((x, r), (u, s)) in left.into_iter().zip(right) {
            if (x - u).abs() > EPS || (r - s).abs() > EPS {
                return None;
            }
            rib.profile.push(((x + u) * 0.5, (r + s) * 0.5));
        }
        // Simplify the compensated boundary before placing transitions.
        // On a symmetric taper the flanks share stations. Retain the
        // approach to both caps and coalesce short links between them.
        let mut last = 0;
        for i in 1..rib.profile.len() - 1 {
            let at = |i: usize| {
                let (x, r) = rib.profile[i];
                rib.center(x) + rib.sides[0] * r
            };
            let (a, b, c) = (at(last), at(i), at(i + 1));
            let norm = |v: Coord| v.x.hypot(v.y);
            if norm(b - a) < opts.wall_maximum_resolution
                && norm(c - b) <= 2. * opts.wall_maximum_resolution
                && super::grid::cross(b - a, c - a).abs()
                    <= opts.wall_maximum_deviation * norm(c - a)
            {
                continue;
            }
            last += 1;
            rib.profile[last] = rib.profile[i];
        }
        rib.profile[last + 1] = *rib.profile.last()?;
        rib.profile.truncate(last + 2);
        // A normal ray crossing a sloped flank can slightly overestimate
        // the local thickness at the protected width. Flatten reversals
        // below a micron from the wide end so no radius is increased.
        let mut limit = f64::INFINITY;
        for (_, radius) in rib.profile.iter_mut().rev() {
            if *radius > limit + 0.001 {
                return None;
            }
            limit = limit.min(*radius);
            *radius = limit;
        }
        // A uniform inset at the broad end preserves its three-way
        // junction. At the narrow end the corner inset may be smaller.
        let (x, r) = *rib.profile.first()?;
        let (u, s) = *rib.profile.last()?;
        let inset = rib.radius + u * rib.slope - s;
        let end = rib.span + rib.radius + rib.span * rib.slope;
        let corner = x - r * rib.slope + rib.radius;
        if corner < -EPS
            || (corner - (rib.radius + x * rib.slope - r)).abs() > EPS
            || corner > inset + EPS
            || (u - s * rib.slope + inset - end).abs() > EPS
            || cap > inset + EPS
            || inset <= 0.
            || rib.profile.windows(2).any(|p| {
                let [(x, r), (u, s)] = [p[0], p[1]];
                u - x <= EPS || s - r > (u - x) * rib.slope + EPS
            })
        {
            return None;
        }
        if corner > EPS {
            cap = cap.max(corner);
        }
        if cap > 0. {
            // At the first three-way contact the distance to the cap
            // equals the interpolated distance to the two flanks.
            let distance = |x: f64, r: f64| x + rib.radius - cap - r;
            let segment = rib
                .profile
                .windows(2)
                .find(|p| distance(p[1].0, p[1].1) >= 0.)?;
            let [(a, ra), (b, rb)] = [segment[0], segment[1]];
            let shift = a - distance(a, ra) * (b - a) / (b - a - (rb - ra));
            if shift < a || shift >= rib.span {
                return None;
            }
            rib.origin = rib.center(shift);
            rib.radius += shift * rib.slope;
            rib.span -= shift;
            for (x, _) in &mut rib.profile {
                *x -= shift;
            }
        }
        Some(rib)
    }

    // At a protected tip the cap corners themselves still shrink.
    // When the next sample sees the opposite flank, its offset is
    // zero. The short approach to that sample can be too steep for
    // a central bead. Find the first circle tangent to both slopes.
    fn first_contact(&self, minimum: f64, angle: f64) -> Option<f64> {
        let &(x, r) = self.profile.first()?;
        let &(u, s) = self.profile.last()?;
        let amount = self.radius + self.slope * u - s;
        let cos = (1. - self.slope * self.slope).sqrt();
        let half = r * cos;
        let cap = x - r * self.slope;
        let length = (u - s * self.slope + amount - cap) / cos;
        let step = length / (length / 0.5).ceil();
        let y = half + step * self.slope;
        // ElephantFootCompensation rejects short paths around a corner.
        // The chord to the opposite side must be much shorter than the
        // distance around the cap for the first sample to be protected.
        let chord = 2. * y * cos;
        let arc = 2. * (half + step - y * self.slope);
        if chord >= minimum || arc <= std::f64::consts::PI * (0.6 * chord).max(0.5 * amount) {
            return None;
        }
        // Three smoothing passes with strength 0.3. On a short cap
        // the 0.4 mm band reaches into the other protected flank.
        let reach = ((0.4 - 2. * half) / step).clamp(0., 1.);
        let offset = amount * (0.85 - 0.15 * reach).powi(3);
        let run = step * cos - offset;
        let rise = y - half + offset * (1. - self.slope) / cos;
        let length = run.hypot(rise);
        if run <= 0. || rise <= length * (0.5 * angle.to_radians()).sin() {
            return None;
        }
        let contact = cap + step * cos + y * (self.slope + rise / length) / (cos + run / length);
        (contact > 0. && contact < self.profile.get(1)?.0).then_some(contact)
    }

    fn radius_at(&self, x: f64, margin: f64) -> f64 {
        let i = self.profile.partition_point(|p| p.0 < x);
        if i > 0 && i < self.profile.len() {
            let (a, r) = self.profile[i - 1];
            let (b, s) = self.profile[i];
            r + (x - a) * (s - r) / (b - a) - margin
        } else {
            // Preserve rounding for arc fitting on uncorrected ribs.
            self.radius - margin + x * self.slope
        }
    }

    fn at_radius(&self, radius: f64) -> f64 {
        let i = self.profile.partition_point(|p| p.1 < radius);
        if i > 0 && i < self.profile.len() {
            let (a, r) = self.profile[i - 1];
            let (b, s) = self.profile[i];
            a + (radius - r) * (b - a) / (s - r)
        } else if i > 0 {
            let (x, r) = self.profile[i - 1];
            x + (radius - r) / self.slope
        } else {
            (radius - self.radius) / self.slope
        }
    }

    fn stations(&self, start: f64, end: f64) -> impl Iterator<Item = f64> + '_ {
        self.profile
            .iter()
            .map(|p| p.0)
            .filter(move |&x| x > start && x < end)
    }

    fn center(&self, x: f64) -> Coord {
        self.origin + self.axis * x
    }

    // A constant-width corner joins a side to the offset cap. For a
    // widening pair the approach has a different slope from the short
    // segment at the cap. Preserve that segment on the outgoing side.
    // On the incoming side intersect the approach with the cap if the
    // displacement stays within the configured simplification tolerance.
    fn corner(
        &self,
        x: f64,
        index: usize,
        d: f64,
        gradient: f64,
        opts: WallSettings,
    ) -> (Coord, bool) {
        let side = self.sides[index];
        let cap = self.caps[usize::from(x == self.span)];
        let foot = self.center(x) + side * d;
        let corner = self.center(x) + (side + cap) * (d / (1. + dot(side, cap)));
        if gradient == 0. {
            return (corner, false);
        }
        let outgoing = cap.x * side.y > cap.y * side.x;
        let dir = self.axis + side * (self.slope * gradient);
        let hit = foot + dir * (dot(corner - foot, cap) / dot(dir, cap));
        let short = length(foot.into(), corner.into());
        let area = super::grid::cross(hit - foot, corner - foot).abs();
        // Both endpoints of the removed link must be within reach
        // of the replacement, even on a sloped approach.
        if outgoing
            || short >= opts.wall_maximum_resolution
            || area > short * opts.wall_maximum_deviation
            || length(corner.into(), hit.into()) > opts.wall_maximum_resolution
            || length(foot.into(), hit.into()) > opts.wall_maximum_resolution
        {
            (corner, true)
        } else {
            (hit, false)
        }
    }

    fn append_corner(
        &self,
        points: &mut Vec<(Point2, f64)>,
        index: usize,
        (x, d, width): (f64, f64, f64),
        gradient: f64,
        opts: WallSettings,
        simplify: bool,
    ) {
        let foot = (self.center(x) + self.sides[index] * d).into();
        // Keep the side contact for the directional shortcut test.
        // On a long approach, extend the slope to the cap instead.
        let nearby = simplify
            && x == self.span
            && points
                .last()
                .is_some_and(|p| length(p.0, foot) <= 2. * opts.wall_maximum_resolution);
        let (corner, keep) = self.corner(x, index, d, if nearby { 0. } else { gradient }, opts);
        if nearby || (keep && x == self.span) {
            points.push((foot, width));
        }
        points.push((corner.into(), width));
        if keep && x == 0. {
            points.push((foot, width));
        }
    }
}

#[derive(Clone, Copy)]
struct Band {
    start: f64,
    end: f64,
}

// A band that runs past a three-way junction is dissolved into the
// neighboring bead count. The transition fraction is measured from
// the wider end, as in Arachne's getTransitionAnchorPos.
fn band(mid: f64, fraction: f64, length: f64, span: f64) -> Band {
    let start = mid - length * (1. - fraction);
    let end = mid + length * fraction;
    if start <= 0. {
        Band { start: 0., end: 0. }
    } else if end >= span {
        Band {
            start: span,
            end: span,
        }
    } else {
        Band { start, end }
    }
}

// A transition from n to n+1 beads ends at a node with n+1 beads.
// The next transition starts with that same count. Arachne inserts
// nodes in axial order, so crossing those two endpoints still leaves
// a short interval at the shared count. If nodes with different counts
// would cross, the single increasing sequence used by Pass cannot fit.
fn order_transitions(bands: &mut [Band]) -> Option<()> {
    for i in 1..bands.len() {
        let (left, right) = bands.split_at_mut(i);
        let (a, b) = (&mut left[i - 1], &mut right[0]);
        if a.end > b.start {
            if a.start >= b.start || a.end >= b.end {
                return None;
            }
            std::mem::swap(&mut a.end, &mut b.start);
        }
    }
    Some(())
}

// Fraction of excess thickness assigned to a bead and to all the
// preceding beads on its side. Arachne keeps the outer pair nominal
// once a third bead fits, and weights the inner ones parabolically.
#[derive(Clone, Copy, Default)]
struct Share {
    here: f64,
    before: f64,
}

fn share(depth: usize, count: usize, distribution: i32) -> Share {
    if depth == 0 {
        return Share {
            here: if count <= 2 { 1. / count as f64 } else { 0. },
            before: 0.,
        };
    }
    let inside = count - 2;
    let index = depth - 1;
    let middle = (inside - 1) as f64 * 0.5;
    let radius = f64::from(distribution.saturating_sub(1).max(1));
    let weight = |i: usize| (1. - ((i as f64 - middle) / radius).powi(2)).max(0.);
    if weight(index) == 0. {
        return Share::default();
    }
    let total = (0..inside).map(weight).sum::<f64>();
    Share {
        here: weight(index) / total,
        before: (0..index).map(weight).sum::<f64>() / total,
    }
}

// Each pass starts as a single center line and can split into a pair.
// The first band splits this line. Successive bands create more beads
// towards the center and can change this pair's width and position.
struct Pass<'a> {
    rib: &'a Rib,
    depth: usize,
    bands: &'a [Band],
    distribution: i32,
    margin: f64,
    shift: f64,
    correction: f64,
    pitch: f64,
    minimum: f64,
}

// A short link between two long edges may be replaced by their
// intersection if neither endpoint moves beyond the resolution limit.
// Measure the deviation perpendicular to the link, even when the
// intersection is outside the segment.
fn replace_link(points: [Point2; 4], limit: f64, tolerance: f64) -> Option<Point2> {
    let [p, a, b, q] = points.map(Coord::from);
    let cross = super::grid::cross;
    let (u, v) = (a - p, q - b);
    let det = cross(u, v);
    if det == 0. {
        return None;
    }
    let hit = a + u * (cross(b - a, v) / det);
    let point: Point2 = hit.into();
    (length(point, a.into()) <= limit
        && length(point, b.into()) <= limit
        && cross(hit - a, b - a).abs() <= tolerance * length(a.into(), b.into()))
    .then_some(point)
}

// Simplify medial junctions before ramping their widths. Shortcuts
// are directional: the resolution limit applies to the incoming edge.
// Sum the signed area skipped by consecutive shortcuts, measured from
// the last retained point to avoid cancellation far from the origin.
fn simplify_junctions(points: &mut Vec<(Point2, f64)>, start: usize, opts: WallSettings) {
    if points.len() < start + 3 {
        return;
    }
    let limit = opts.wall_maximum_resolution;
    let tolerance = opts.wall_maximum_deviation;
    let mut dst = start + 1;
    let mut skipped = 0.;
    let area = |a: Point2, b: Point2, c: Point2| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    for i in start + 1..points.len() - 1 {
        let (a, b, c) = (points[dst - 1].0, points[i].0, points[i + 1].0);
        let twice = area(a, b, c);
        skipped += twice;
        let chord = length(a, c);
        let incoming = length(a, b);
        let outgoing = length(b, c);
        let collinear = twice.abs().max(skipped.abs()) <= 1e-6 * chord;
        if incoming < 0.005 || collinear {
            continue;
        }
        if incoming < limit && skipped.abs() <= tolerance * chord {
            if outgoing <= 2. * limit {
                continue;
            }
            if dst >= start + 2
                && let Some(hit) = replace_link([points[dst - 2].0, a, b, c], limit, tolerance)
            {
                points[dst - 1] = (hit, points[i].1);
                skipped = 0.;
                continue;
            }
        }
        points[dst] = points[i];
        dst += 1;
        skipped = 0.;
    }
    points[dst] = *points.last().unwrap();
    points.truncate(dst + 1);
}

impl Pass<'_> {
    fn available(&self, x: f64) -> f64 {
        2. * self.rib.radius_at(x, self.margin)
    }

    fn single_width(&self, x: f64) -> f64 {
        let fraction = share(self.depth, 2 * self.depth + 1, self.distribution).here;
        (self.pitch + (self.available(x) - self.pitch) * fraction).max(self.minimum)
            + self.correction
    }

    fn contact(&self, x: f64, extra: usize, portion: Share) -> (f64, f64) {
        let available = self.available(x);
        let excess = available - extra as f64 * self.pitch;
        let bead = self.pitch + portion.here * excess;
        let d = 0.5 * (available - bead) + self.shift - portion.before * excess;
        let w = bead + self.correction;
        (d, w)
    }

    // With zero transition length both ends of a band sit on the
    // same medial node. In reverse order, towards the wide cap we see
    // the higher bead count first. Keep both contacts: their offsets
    // and widths differ even though their axial coordinates coincide.
    fn reversed_pair(
        &self,
        begin: f64,
        opts: WallSettings,
        contacts: &fork::Contacts,
        clip: &mut Option<(usize, f64)>,
    ) -> Vec<(Point2, f64)> {
        let rib = self.rib;
        let contact = |x, extra| {
            if extra == 1 {
                return (x, 0., self.single_width(x));
            }
            let portion = if extra > self.bands.len() {
                Share::default() // infill boundary
            } else {
                share(self.depth, 2 * self.depth + extra, self.distribution)
            };
            let (d, w) = self.contact(x, extra, portion);
            (x, d, w)
        };
        let initial = self.bands.partition_point(|b| b.start == 0.);
        // At a split snapped to the cap, only its two side contacts
        // and their corners remain. Close across the feet, bypassing
        // the odd center bead on the approach.
        if contacts.snapped_split == Some(self.depth) && initial == 0 {
            let (_, offset, width) = contact(rib.span, 2);
            let foot = |i: usize| (rib.center(rib.span) + rib.sides[i] * offset).into();
            let corner = |i| rib.corner(rib.span, i, offset, 0., opts).0.into();
            return [foot(0), corner(0), corner(1), foot(1)]
                .map(|p| (p, width))
                .to_vec();
        }
        // A shared middle bead or a missing medial contact leaves
        // the pair attached only at the fork itself.
        let at_fork = initial == 0
            && begin > 0.
            && (contacts.detached.contains(&self.depth)
                || share(self.depth, 2 * self.depth + 1, self.distribution).here < 1.);
        let tip = if at_fork { self.bands[0].start } else { begin };
        // A surviving infill marker closes the pair at the center.
        // Otherwise stitch the two side contacts across the fork. The
        // small triangle collapses to a retrace if either corner can
        // be simplified away.
        let split = at_fork.then(|| contact(tip, 2));
        let feet = split.and_then(|(_, offset, width)| {
            // The perpendicular distance from one foot to the opposite
            // spoke is the base of the triangle times the flank slope.
            let span = offset * super::grid::norm(rib.sides[0] - rib.sides[1]);
            let simplify = offset < opts.wall_maximum_resolution
                && span * rib.slope <= opts.wall_maximum_deviation;
            (contacts.infill_marker != Some(self.depth) && span < self.pitch - 1e-6 && !simplify)
                .then(|| {
                    rib.sides
                        .map(|side| ((rib.center(tip) + side * offset).into(), width))
                })
        });
        let mut nodes = vec![contact(tip, initial + 1)];
        let mut extra = initial + 1 + usize::from(at_fork);
        for band in &self.bands[extra - 1..] {
            let x = band.start;
            if x == rib.span {
                break;
            }
            let next = contact(x, extra + 1);
            let current = contact(x, extra);
            // Other pairs still pass through the lower-count contact.
            let snapped = extra % 2 == 1 && contacts.snapped_split == Some(self.depth + extra / 2);
            extra += 1;
            if !snapped && next != current {
                nodes.push(next);
            }
            nodes.push(current);
            if next == current {
                break;
            }
        }
        nodes.push(contact(rib.span, extra));

        let mut points: Vec<(Point2, f64)> = Vec::with_capacity(2 * nodes.len() + 4);
        if let Some([first, _]) = feet {
            points.push(first);
        }
        for index in 0..2 {
            let start = points.len();
            let mut closing_foot = None;
            for (i, &(x, d, w)) in nodes.iter().enumerate() {
                let foot = rib.center(x) + rib.sides[index] * d;
                if d == 0. || (x != 0. && x != rib.span) {
                    points.push((foot.into(), w));
                    continue;
                }
                // The neighboring junction can belong to a different
                // bead count. Extend the actual approach to the cap.
                let (other, offset, _) = nodes[if i == 0 { 1 } else { i - 1 }];
                let gradient = (offset - d) / ((other - x) * rib.slope);
                let gradient = if (gradient - 1.).abs() < 1e-8 {
                    0.
                } else {
                    gradient
                };
                let before = points.len();
                rib.append_corner(&mut points, index, (x, d, w), gradient, opts, true);
                if x == rib.span && points.len() == before + 2 {
                    closing_foot = Some(points[before].0);
                }
            }
            // Simplify clockwise, before subdividing the widths. A
            // shortcut can be valid on only one side of the same rib.
            let forward = rib.axis.x * rib.sides[index].y > rib.axis.y * rib.sides[index].x;
            if !forward {
                points[start..].reverse();
            }
            simplify_junctions(&mut points, start, opts);
            // ExtrusionLine moves the first point of a closed loop
            // without copying the final width. A coincident point
            // changes the outgoing width without emitting another move.
            if forward
                && contacts.wide_start
                && let Some(foot) = closing_foot
            {
                let last = points.len() - 1;
                let (point, incoming) = points[last - 1];
                if point != foot && incoming != points[last].1 {
                    points.insert(last, (point, points[last].1));
                }
            }
            // On a clipped loop the incoming branch keeps the width
            // of the split bead at a coincident tip. The outgoing
            // branch still starts with the wider center line.
            if forward
                && contacts.clip_incoming
                && feet.is_none()
                && let Some((_, _, split_width)) = split
            {
                let tip_index = if index == 0 { start } else { points.len() - 1 };
                *clip = Some((tip_index, split_width));
            }
            // The output follows the input ring, starting on side zero.
            if forward != (index == 0) {
                points[start..].reverse();
            }
        }
        if let Some([_, last]) = feet {
            points.push(last);
        }
        points
    }

    fn side(
        &self,
        index: usize,
        opts: WallSettings,
        simplify: bool,
        tip: Option<Coord>,
    ) -> Vec<(Point2, f64)> {
        let rib = self.rib;
        let mut points = Vec::with_capacity(6);
        let split = self.bands[0];
        if split.start > 0. && opts.wall_transition_length > 0. {
            points.push((
                rib.center(split.start).into(),
                self.single_width(split.start),
            ));
            // A compensated flank can bend inside the split. At each
            // medial sample interpolate both the position and the width
            // of the one- and two-bead layouts at the local thickness.
            if self.depth == 0 && split.end > split.start {
                let pair = share(0, 2, self.distribution);
                for x in rib.stations(split.start, split.end) {
                    let ratio = (x - split.start) / (split.end - split.start);
                    let (distance, width) = self.contact(x, 2, pair);
                    let single = self.single_width(x);
                    let point = rib.center(x) + rib.sides[index] * (ratio * distance);
                    points.push((point.into(), single + (width - single) * ratio));
                }
            }
        }
        let mut append = |x, extra: usize, portion: Share| {
            let (d, w) = self.contact(x, extra, portion);
            if x == 0.
                && let Some(tip) = tip
            {
                // Both sides meet at the inset apex. A two-bead end
                // leaves half the medial radius between apex and tip.
                points.push((((tip + rib.origin) * 0.5).into(), w));
                points.push(((rib.origin + rib.sides[index] * d).into(), w));
            } else if x == 0. || x == rib.span {
                let gradient = if portion.here > 0. {
                    1. - portion.here - 2. * portion.before
                } else {
                    0.
                };
                rib.append_corner(&mut points, index, (x, d, w), gradient, opts, simplify);
            } else {
                let foot = rib.center(x) + rib.sides[index] * d;
                points.push((foot.into(), w));
            }
        };
        for (i, pair) in self.bands.windows(2).enumerate() {
            let start = pair[0].end;
            let end = pair[1].start;
            if end <= start {
                continue;
            }
            let extra = i + 2;
            let portion = share(self.depth, 2 * self.depth + extra, self.distribution);
            append(start, extra, portion);
            for x in rib.stations(start, if portion.here == 0. { rib.span } else { end }) {
                append(x, extra, portion);
            }
            if portion.here == 0. {
                append(rib.span, extra, portion);
                return points;
            }
            append(end, extra, portion);
        }
        // Beyond the final transition the unclaimed space is infill.
        let end = self.bands.last().unwrap().end;
        if end < rib.span {
            append(end, 0, Share::default());
            append(rib.span, 0, Share::default());
        }
        points
    }

    fn pair(&self, opts: WallSettings, simplify: bool) -> Vec<(Point2, f64)> {
        // Simplify a fork clockwise from the split, independent of
        // the input ring's starting edge. Keep the two cap corners.
        let side = self.rib.sides[0];
        let axis = self.rib.axis;
        let first = usize::from(simplify && axis.x * side.y < axis.y * side.x);
        let mut left = self.side(first, opts, simplify, None);
        let mut right = self.side(1 - first, opts, simplify, None);
        right.reverse();
        if simplify {
            simplify_junctions(&mut left, 0, opts);
            simplify_junctions(&mut right, 0, opts);
        }
        left.extend(right);
        // When the left flank runs towards decreasing X the closing
        // segment inherits the single bead width at its right endpoint.
        if opts.wall_transition_length == 0.
            && simplify
            && axis.x < self.rib.slope
            && let Some(&(last, _)) = left.last()
        {
            left.push((last, self.single_width(self.bands[0].start)));
        }
        left
    }

    fn paths(
        &self,
        begin: f64,
        opts: WallSettings,
        contacts: &fork::Contacts,
        clipped: &mut Option<Track>,
    ) -> Option<Vec<Track>> {
        let mut tracks = Vec::new();
        let reversed = self.rib.reversed(opts);
        // In reverse order the tip is part of the closed pair. A lone
        // inner line survives only if it reaches both caps. With no
        // split at all the outer line can start at the feature cutoff.
        if begin < self.bands[0].start
            && !contacts.missing_centers.contains(&self.depth)
            && (!reversed
                || ((begin == 0. || self.depth == 0) && self.bands[0].start == self.rib.span))
        {
            let mut line = Track {
                points: vec![self.rib.center(begin).into()],
                widths: vec![],
            };
            let end = self.bands[0].start;
            let mut last = begin;
            for x in self.rib.stations(begin, end).chain([end]) {
                line.ramp(
                    self.rib.center(x).into(),
                    self.single_width(last),
                    self.single_width(x),
                );
                last = x;
            }
            if line.keep_open_wall(opts.min_length_factor, self.correction) {
                tracks.push(line);
            }
        }
        if self.bands[0].end < self.rib.span {
            let mut clip = None;
            let mut points = if reversed {
                self.reversed_pair(begin, opts, contacts, &mut clip)
            } else {
                self.pair(opts, self.bands[0].start > 0.)
            };
            let closed_pair = |points: &[(Point2, f64)]| {
                let mut path = Track {
                    points: vec![points.first()?.0],
                    widths: vec![],
                };
                for (&(a, w), &(b, v)) in points.iter().zip(points.iter().cycle().skip(1)) {
                    if length(a, b) > 1e-6 {
                        path.ramp(b, w, v);
                    }
                }
                if !path.closed() || path.widths.len() < 3 {
                    return None;
                }
                if path.is_hole() {
                    path.reverse();
                }
                Some(path)
            };
            let path = closed_pair(&points)?;
            if let Some((i, width)) = clip {
                points[i].1 = width;
                *clipped = closed_pair(&points).filter(|alt| alt.widths != path.widths);
            }
            tracks.push(path);
        }
        Some(tracks)
    }
}

// When the two zero-width markers swap order at a zero-length
// transition, the infill contour pinches at the medial node. Open
// each side by 30% of the solid pitch before wall overlap is added.
// A square join cuts the expanded tip one offset before the inset apex.
fn split_pockets(
    pass: &Pass,
    opts: WallSettings,
    solid_pitch: f64,
    raster: &mut Option<(usize, Polygon)>,
) -> Option<Vec<Polygon>> {
    let rib = pass.rib;
    let x = pass.bands[1].end;
    let distance = |x| pass.available(x) * 0.5 + pass.shift - pass.pitch;
    let far = distance(rib.span);
    if far <= 0.5 * pass.pitch {
        return Some(Vec::new());
    }
    let half = distance(x);
    if x <= 0. || x >= rib.span || half <= 0. {
        return None;
    }
    let foot = |x, i: usize| rib.center(x) + rib.sides[i] * distance(x);
    let corner = |i| rib.corner(rib.span, i, far, 0., opts).0;
    let mut pockets = Vec::new();
    let mut add = |tip: f64, end: f64, mut cap: Vec<Coord>| -> Option<()> {
        let start = rib.center(tip);
        let edge = |i| foot(end, i) - start;
        let v = edge(0);
        let span = dot(v, rib.axis);
        if span <= 0. {
            return None;
        }
        let sine = (v.x * rib.axis.y - v.y * rib.axis.x).abs() / v.x.hypot(v.y);
        let cut = 0.3 * solid_pitch * (1. / sine - 1.) / span;
        if cut >= 1. {
            return Some(());
        }
        // Orca's outward offset keeps a miter up to three times
        // the opening radius. Restore that intersection for raster
        // clipping but keep the flat edge for the solid bead solver.
        if sine >= 1. / 3. {
            let mut outline = cap.clone();
            outline.push(start);
            let pointed = Polygon::new(outline.into(), vec![]);
            *raster = Some((pockets.len(), pointed.orient(Direction::Default)));
        }
        cap.push(start + edge(1) * cut);
        cap.push(start + edge(0) * cut);
        let poly = Polygon::new(cap.into(), vec![]);
        if !poly.exterior().is_strictly_convex() {
            return None;
        }
        pockets.push(poly.orient(Direction::Default));
        Some(())
    };
    // With a precise single perimeter the marker is displaced
    // from the axis. Extrapolate each flank back to its virtual tip.
    let apex = |start, end| start - pass.shift * (end - start) / (distance(end) - pass.shift);
    let tip = if pass.bands[0].start == 0. {
        apex(0., x)
    } else {
        (x - half / rib.slope).max(0.)
    };
    let wide = apex(x, rib.span);
    let approach = foot(rib.span, 0) - rib.center(wide);
    let sine =
        (approach.x * rib.axis.y - approach.y * rib.axis.x).abs() / approach.x.hypot(approach.y);
    let radius = (rib.span - wide + far) * sine / (1. + sine);
    if radius <= 0.5 * pass.pitch && half <= 0.5 * pass.pitch {
        return Some(Vec::new());
    }
    add(tip, x, vec![foot(x, 0), rib.center(x), foot(x, 1)])?;
    add(
        wide,
        rib.span,
        vec![foot(rib.span, 0), corner(0), corner(1), foot(rib.span, 1)],
    )?;
    Some(pockets)
}

// Opening a pinched contour leaves a short flat edge at the tip.
// At the other end the two flanks meet either at one vertex or at
// the two shoulders of the end cap. Reconstruct the supporting lines
// to recover the medial axis for both the skin and the internal solid.
struct ClippedPocket {
    rib: Rib,
    solid_peak: Option<(Coord, f64)>,
    pointed: bool,
    cap_slope: f64,
    half: f64,
}

impl ClippedPocket {
    // Concentric solids use their own default tolerances. Test each
    // shoulder in traversal order: only one incoming edge may be short.
    // Keep the original rib for the opening check and continuous strokes.
    fn simplified_peak(
        [a, b, c, d, e, f]: [Coord; 6],
        lower: Coord,
        upper: Coord,
    ) -> Option<(Coord, f64)> {
        let opts = WallSettings::default();
        let norm = |v: Coord| v.x.hypot(v.y);
        let can_skip = |p: Coord, q: Coord, r: Coord| {
            let v = q - p;
            let w = r - p;
            norm(v) < opts.wall_maximum_resolution
                && norm(r - q) <= 2. * opts.wall_maximum_resolution
                && (v.x * w.y - v.y * w.x).abs() <= opts.wall_maximum_deviation * norm(w)
        };
        let skip_b = can_skip(a, b, c);
        let skip_e = can_skip(d, e, f);
        if !skip_b && !skip_e {
            return None;
        }
        // The chord changes both the bisector and the distance to the cap.
        let rib = Rib::from_flanks([
            a,
            if skip_b { c } else { lower },
            if skip_e { d } else { upper },
            f,
        ])?;
        Some((rib.center(rib.span), rib.radius + rib.span * rib.slope))
    }

    fn new(poly: &Polygon) -> Option<Self> {
        let ring = poly.exterior();
        if !poly.interiors().is_empty()
            || !(6..=7).contains(&ring.0.len())
            || !ring.is_strictly_convex()
        {
            return None;
        }
        let count = ring.0.len() - 1;
        let pointed = count == 5;
        let norm = |v: Coord| v.x.hypot(v.y);
        for i in 0..count {
            let at = |j| ring.0[(i + j) % count];
            let [a, b, c, d, e, f] = [0, 1, 2, count - 3, count - 2, count - 1].map(at);
            let start = (a + f) * 0.5;
            let cap = (c + d) * 0.5;
            let span = norm(cap - start);
            let half = 0.5 * norm(b - e);
            let neck = 0.5 * norm(a - f);
            if span < 2. * half || neck >= half || neck <= 1e-6 {
                continue;
            }
            let axis = (cap - start) / span;
            let center = (b + e) * 0.5;
            let along = dot(center - start, axis);
            if along <= 0.
                || along >= span
                || dot(b - e, axis).abs() > 1e-5
                || dot(a - f, axis).abs() > 1e-5
                || dot(c - d, axis).abs() > 1e-5
                || norm(center - start - axis * along) > 1e-5
            {
                continue;
            }
            let end_half = 0.5 * norm(c - d);
            let cap_slope = if pointed {
                (span - along) / half
            } else {
                (end_half - half) / (span - along)
            };
            if !(0. ..0.15).contains(&cap_slope) || (!pointed && cap_slope >= (half - neck) / along)
            {
                continue;
            }
            let lower = a + (b - a) * (span / along);
            let upper = f + (e - f) * (span / along);
            let rib = Rib::from_flanks([a, lower, upper, f])?;
            let solid_peak = if pointed {
                None
            } else {
                Self::simplified_peak([a, b, c, d, e, f], lower, upper)
            };
            return Some(Self {
                rib,
                solid_peak,
                pointed,
                cap_slope,
                half: half.max(end_half),
            });
        }
        None
    }
}

// The limit on the number of walls introduces a zero-width bead at
// the edge of the infill. Follow it from the center to the cap instead
// of offsetting the full taper, which would cut through the wider pair.
fn pocket(pass: &Pass, opts: WallSettings) -> Option<(Polygon, Option<Polygon>)> {
    let rib = pass.rib;
    let distance = |x| pass.available(x) * 0.5 + pass.shift - pass.pitch;
    let x = pass.bands[1].end;
    if pass.bands[1].start <= 0. || x >= rib.span || distance(x) <= 0. {
        return None;
    }
    let side = |i: usize| rib.center(x) + rib.sides[i] * distance(x);
    let corner = |i| rib.corner(rib.span, i, distance(rib.span), 0., opts).0;
    // Keep a convex span for the medial solid solver. For a tied
    // transition the axial marker indents the edge between the side
    // contacts and belongs only to the raster clipping contour.
    let mut points = Vec::with_capacity(5);
    if x > pass.bands[1].start {
        points.push(rib.center(pass.bands[1].start));
    }
    points.extend([side(0), corner(0), corner(1), side(1)]);
    let poly = Polygon::new(points.into(), vec![]);
    if !poly.exterior().is_strictly_convex() {
        return None;
    }
    let raster = (opts.wall_transition_length == 0.).then(|| {
        // Add the marker before orienting the ring. Reversing the
        // winding can move the closing edge to the start of the ring.
        let mut raster = poly.clone();
        raster.exterior_mut(|ring| ring.0.insert(ring.0.len() - 1, rib.center(x)));
        raster.orient(Direction::Default)
    });
    Some((poly.orient(Direction::Default), raster))
}

// Above the transition angle the medial branch is noncentral. Only
// the local maximum sets bead widths. Each pair follows an inset of
// the outline, even where the short end collapses into a point.
impl Rib {
    fn offset(&self, distance: f64, opts: WallSettings) -> Option<Polygon> {
        self.clipped_offset(distance, None, opts)
    }

    fn clipped_offset(
        &self,
        distance: f64,
        cap: Option<f64>,
        opts: WallSettings,
    ) -> Option<Polygon> {
        let near = self.radius - distance;
        let far = near + self.span * self.slope;
        if far <= 1e-6 {
            return None;
        }
        let mut points = vec![
            self.corner(self.span, 0, far, 0., opts).0,
            self.corner(self.span, 1, far, 0., opts).0,
        ];
        if let Some(x) = cap {
            let center = self.center(x);
            let half = (near + x * self.slope) / (1. - self.slope * self.slope);
            for side in [self.sides[1], self.sides[0]] {
                points.push(center + (side + self.axis * self.slope) * half);
            }
        } else if near > 1e-6 {
            points.push(self.corner(0., 1, near, 0., opts).0);
            points.push(self.corner(0., 0, near, 0., opts).0);
        } else {
            points.push(self.center(-near / self.slope));
        }
        let poly = Polygon::new(points.into(), vec![]);
        poly.exterior()
            .is_strictly_convex()
            .then(|| poly.orient(Direction::Default))
    }

    fn noncentral(
        &self,
        count: usize,
        pitches: [f64; 2],
        inset: f64,
        correction: f64,
        opts: WallSettings,
        limited: bool,
    ) -> Option<(Vec<Vec<Track>>, Vec<Polygon>)> {
        let [pitch, step] = pitches;
        let excess = if limited {
            0.
        } else {
            2. * (self.radius + self.span * self.slope - inset - pitch) - (count - 2) as f64 * step
        };
        let height = correction / (1. - std::f64::consts::FRAC_PI_4);
        let mut walls = Vec::new();
        let mut margin = inset;
        for depth in 0..count.div_ceil(2) {
            let bead = if depth == 0 {
                pitch
            } else {
                step + share(depth, count, opts.wall_distribution_count).here * excess
            };
            if bead + correction < height {
                return None;
            }
            let track = if depth * 2 + 1 == count {
                center_loop(self.center(self.span), bead, correction, opts, false)
            } else {
                let edge = if depth == 0 { 0.5 * correction } else { margin };
                let ring = self.offset(edge + 0.5 * bead, opts)?;
                Track::uniform(
                    ring.exterior().0.iter().copied().map(Into::into).collect(),
                    bead + correction,
                )
            };
            walls.push(vec![track]);
            margin += bead;
        }
        let fill = if limited {
            vec![self.offset(margin, opts)?]
        } else {
            Vec::new()
        };
        Some((walls, fill))
    }
}

// At an isolated maximum Orca uses six points on a circle of radius
// pitch / 8. The ideal circumference times pitch gives one round dot.
pub(crate) fn center_loop(
    center: Coord,
    bead: f64,
    correction: f64,
    opts: WallSettings,
    reverse: bool,
) -> Track {
    let mut points = Vec::with_capacity(6);
    for i in 0..6 {
        let (y, x) = (std::f64::consts::TAU * f64::from(i) / 6.).sin_cos();
        points.push((center + Coord { x, y } * (bead / 8.)).into());
    }
    // Stitching reverses the open solid before simplification, which
    // determines which junctions survive on the smallest dots.
    if reverse {
        points.reverse();
    }
    // The isolated line has six junctions and no closing extrusion.
    let mut track = Track::uniform(points, bead + correction);
    let bounds = Polygon::new(
        track.points.iter().copied().map(Coord::from).collect(),
        vec![],
    );
    super::simplify(&mut track, opts, &bounds);
    track
}

// After the last requested pair the residual may be an acute
// triangle. Its incenter is the only maximum of the medial graph.
struct Triangle {
    tip: Coord,
    cap: [Coord; 2],
    center: Coord,
    radius: f64,
    slope: f64,
}

fn triangular_pocket(poly: &Polygon) -> Option<Triangle> {
    let ring = poly.exterior();
    if ring.0.len() != 4 || !poly.interiors().is_empty() {
        return None;
    }
    for i in 0..3 {
        let [tip, a, b] = [0, 1, 2].map(|j| ring.0[(i + j) % 3]);
        let span = (a + b) * 0.5 - tip;
        let length = span.x.hypot(span.y);
        let half = (a.x - b.x).hypot(a.y - b.y) * 0.5;
        if length < 4. * half || half <= 1e-6 || dot(span, a - b).abs() > 1e-5 * length {
            continue;
        }
        let slope = half / length.hypot(half);
        if slope <= 5_f64.to_radians().sin() {
            return None;
        }
        let radius = length * slope / (1. + slope);
        let center = tip + span * (1. - radius / length);
        return Some(Triangle {
            tip,
            cap: [a, b],
            center,
            radius,
            slope,
        });
    }
    None
}

pub(crate) fn is_tapered_triangle(poly: &Polygon) -> bool {
    triangular_pocket(poly).is_some()
}

// Arachne opens the infill mask by half the minimum spacing (60% of
// the solid pitch) before adding overlap. For a sharp tip the square
// join truncates the expanded apex one offset beyond the inset tip.
pub(crate) fn expand_triangle(poly: &Polygon, pitch: f64, overlap: f64) -> Option<Polygon> {
    let Triangle {
        tip,
        cap,
        center,
        radius,
        slope,
    } = triangular_pocket(poly)?;
    let inset = 0.3 * pitch;
    if radius <= inset {
        return None;
    }
    let scale = 1. + overlap / radius;
    let [a, b] = cap.map(|p| center + (p - center) * scale);
    let apex = center + (tip - center) * scale;
    let fraction = (inset + overlap) * (1. - slope) / ((radius + overlap) * (1. + slope));
    Some(Polygon::new(
        vec![
            apex + (a - apex) * fraction,
            a,
            b,
            apex + (b - apex) * fraction,
        ]
        .into(),
        vec![],
    ))
}

pub(crate) fn triangular_solid(
    poly: &Polygon,
    pitch: f64,
    width: f64,
    nozzle: f64,
) -> Option<Track> {
    let Triangle {
        tip,
        cap: [a, b],
        center,
        radius,
        ..
    } = triangular_pocket(poly)?;
    let minimum = 0.85 * nozzle;
    let split = (2. * minimum / width - 1.).clamp(0.01, 0.99);
    let correction = width - pitch;
    if 2. * radius < minimum || 2. * radius >= pitch * (2. + (minimum / width).clamp(0.01, 0.99)) {
        return None;
    }
    if 2. * radius < pitch * (1. + split) {
        return Some(center_loop(
            center,
            2. * radius,
            correction,
            WallSettings::default(),
            true,
        ));
    }
    // At half the inradius the inset is a half-size copy.
    let points = [tip, a, b, tip].map(|p| ((p + center) * 0.5).into());
    Some(Track::uniform(points.to_vec(), radius + correction))
}

pub(super) struct Plan {
    pub raster_pocket: Option<(usize, Polygon)>,
    pub walls: Vec<Vec<Track>>,
    pub fill: Vec<Polygon>,
    pub clipped: Vec<(usize, Track)>,
}

pub(super) fn plan(
    poly: &Polygon,
    original: Option<&Polygon>,
    spacing: &super::Spacing,
    loops: u8,
    opts: WallSettings,
    placement: Option<super::grid::Placement>,
) -> Option<Plan> {
    let width = spacing.width;
    let correction = width - spacing.wall;
    let solid_pitch = spacing.solid;
    let rib = Rib::new(poly).or_else(|| Rib::compensated(original?, poly, opts))?;
    let outer = opts.outer_width.unwrap_or(width);
    let inner = opts.inner_width.unwrap_or(width);
    let precise = opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
    let inset = if precise {
        correction
    } else {
        0.5 * correction
    };
    let min_bead = opts.min_bead_width * opts.nozzle / 100.;
    let min_feature = opts.min_feature_size * opts.nozzle / 100.;
    let ramp = opts.wall_transition_length * opts.nozzle / 100.;
    let split = (2. * min_bead / outer - 1.).clamp(0.01, 0.99);
    let add = (min_bead / inner).clamp(0.01, 0.99);
    let base = 2. * (rib.radius - inset);
    let at = |t: f64| {
        if rib.profile.is_empty() {
            (t - base) / (2. * rib.slope)
        } else {
            rib.at_radius(t * 0.5 + inset)
        }
    };
    if !rib.profile.is_empty()
        && (ramp == 0. || rib.slope > (opts.wall_transition_angle.to_radians() * 0.5).sin())
    {
        return None;
    }
    let pitch = outer - correction;
    let step = if loops == 1 {
        pitch
    } else {
        inner - correction
    };
    if pitch <= 0. || (ramp > 0. && ramp < 1e-5) {
        return None;
    }
    if rib.slope > (opts.wall_transition_angle.to_radians() * 0.5).sin() {
        let inner_span = base + 2. * rib.slope * rib.span - 2. * pitch;
        let limit = 2 * usize::from(loops);
        if base <= 0. || limit < 4 || inner_span < step || step <= 0. {
            return None;
        }
        let limited = inner_span >= (limit - 1) as f64 * step - 0.01;
        let count = if limited {
            limit
        } else {
            let n = (inner_span / step).floor() as usize;
            let threshold = if n % 2 == 1 { split } else { add };
            (2 + n + usize::from(inner_span >= (n as f64 + threshold) * step)).min(limit)
        };
        let (walls, fill) =
            rib.noncentral(count, [pitch, step], inset, correction, opts, limited)?;
        return Some(Plan {
            raster_pocket: None,
            walls,
            fill,
            clipped: Vec::new(),
        });
    }
    let transition = |t, f| band(at(t), f, ramp, rib.span);
    // Measure the first printable bead on the compensated outline. Even
    // when the inset erases the entire narrow cap, the two long flanks
    // still give the same axis and the same thickness at every station.
    // OuterWallInset anchors the 0-to-1 transition at the feature/pitch
    // ratio. Without that strategy the distributed bead threshold applies.
    let first = if precise { min_feature / pitch } else { add };
    let mut begin = band(at(min_feature), first, 0.01, rib.span).end;
    let mut bands = Vec::new();
    for depth in 0..loops {
        let consumed = if depth == 0 {
            0.
        } else {
            2. * (pitch + f64::from(depth - 1) * step)
        };
        let spacing = if depth == 0 { pitch } else { step };
        bands.push(transition(consumed + (1. + split) * spacing, split));
        let next = if depth + 1 == loops {
            step - 0.01
        } else {
            add * step
        };
        bands.push(transition(consumed + 2. * spacing + next, add));
        if bands.last()?.end >= rib.span {
            break;
        }
    }
    order_transitions(&mut bands)?;
    let single = bands.first()?.start == rib.span;
    if let Some(contact) = rib.first_contact(outer + pitch, opts.wall_transition_angle)
        && contact < bands[0].start
    {
        begin = begin.max(contact);
    }
    if begin > bands[0].start || (single && begin == 0.) {
        return None;
    }
    let mut raster_pocket = None;
    let mut clipped = Vec::new();
    let check_centers = bands.len() >= 8 && opts.wall_distribution_count >= 4;
    let contacts = if !single && rib.profile.is_empty() && (ramp == 0. || check_centers) {
        fork::contacts(
            poly,
            2 * usize::from(loops),
            [pitch, step],
            correction,
            opts,
            placement,
            rib.wide_first(),
        )
    } else {
        fork::Contacts::default()
    };
    let mut walls = Vec::new();
    let mut fill = Vec::new();
    let mut margin = inset;
    for depth in 0..bands.len() / 2 {
        if begin >= rib.span {
            break;
        }
        let spacing = if depth == 0 { pitch } else { step };
        let pass = Pass {
            rib: &rib,
            depth,
            bands: &bands[2 * depth..],
            distribution: opts.wall_distribution_count,
            margin,
            shift: if depth == 0 {
                inset - 0.5 * correction
            } else {
                0.
            },
            correction,
            pitch: spacing,
            minimum: if depth == 0 { min_bead } else { 0. },
        };
        let mut variant = None;
        let mut tracks = pass.paths(begin, opts, &contacts, &mut variant)?;
        // Variable-width ramps can be narrower than the layer is
        // high. Their flow is positive as long as the pitch is positive.
        let printable = |track: &Track| track.widths.iter().all(|&w| w > correction);
        if let Some(track) = variant
            && printable(&track)
        {
            clipped.push((depth, track));
        }
        if tracks.is_empty() {
            break;
        }
        if pass.bands.len() == 2 && pass.bands[1].end < rib.span {
            if rib.reversed(opts) {
                fill = split_pockets(&pass, opts, solid_pitch, &mut raster_pocket)?;
            } else {
                let (span, raster) = pocket(&pass, opts)?;
                fill.push(span);
                raster_pocket = raster.map(|poly| (0, poly));
            }
        }
        begin = pass.bands[1].end;
        margin += spacing;
        // The corrected flanks can be concave. Check the entire path
        // there, while the two endpoints suffice on a convex rib.
        for track in &mut tracks {
            if !printable(track)
                || (!rib.profile.is_empty()
                    && !poly.contains(&geo::LineString::from(track.points.clone())))
                || track
                    .points
                    .iter()
                    .any(|&p| !poly.contains(&geo::Point::from(p)))
            {
                return None;
            }
            // Fork junctions have already been simplified before ramping.
            // Averaging adjacent flow steps here would undo that subdivision.
            if pass.bands[0].start == 0. {
                super::simplify(track, opts, poly);
            }
        }
        walls.push(tracks);
    }
    // An entirely sub-threshold tip (or one rejected by the open-line
    // length filter) must not be recovered again on the original outline.
    (single || !walls.is_empty()).then_some(Plan {
        raster_pocket,
        walls,
        fill,
        clipped,
    })
}

// Solid infill groups adjacent segments within a 0.05 mm width range.
// VariableWidth averages entry and exit widths except in the final
// group, for which it uses the length-weighted entry widths alone.
pub(crate) fn solid_track(points: &[(Point2, f64)]) -> Option<Track> {
    const TOL: f64 = 0.05;
    let &(first, mut lo) = points.first()?;
    let mut hi = lo;
    let mut track = Track {
        points: vec![first],
        widths: Vec::new(),
    };
    let (mut run, mut entry, mut exit) = (0., 0., 0.);
    for pair in points.windows(2) {
        let [(a, w), (b, v)] = [pair[0], pair[1]];
        let len = length(a, b);
        if len < 1e-6 {
            continue;
        }
        // Test the unsplit segment first. On starting a new group
        // VariableWidth resets its range to the join's entry width.
        let reset = hi.max(v) - lo.min(v) > TOL;
        let n = if reset {
            ((w - v).abs() / TOL).ceil().max(1.) as usize
        } else {
            1
        };
        let step = len / n as f64;
        let mut from = w;
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let to = w + (v - w) * t;
            let new_group = if i == 1 {
                reset
            } else {
                hi.max(to) - lo.min(to) > TOL + 1e-9
            };
            if new_group {
                if run > 0. {
                    track
                        .widths
                        .resize(track.points.len() - 1, (entry + exit) / (2. * run));
                    (run, entry, exit) = (0., 0., 0.);
                }
                (lo, hi) = (from, from);
            }
            if !new_group || (i == 1 && n > 1) {
                lo = lo.min(from).min(to);
                hi = hi.max(from).max(to);
            }
            run += step;
            entry += step * from;
            exit += step * to;
            track
                .points
                .push(if i == n { b } else { super::mix(a, b, t) });
            from = to;
        }
    }
    if run <= 0. {
        return None;
    }
    track.widths.resize(track.points.len() - 1, entry / run);
    Some(track)
}

// The two long sides of a pointed pocket define the same kind of
// medial branch as a rib. Concentric solid infill has its own minimum
// bead and transition length, independent of the perimeter settings.
pub(crate) fn solid_strip(
    line: geo::Line,
    tip: Coord,
    spacing: f64,
    slope: f64,
    pitch: f64,
    width: f64,
    opts: WallSettings,
) -> Option<Vec<Track>> {
    let span = line.dx().hypot(line.dy());
    let minimum = 0.85 * opts.nozzle;
    let add = (minimum / width).clamp(0.01, 0.99);
    let fraction = (2. * minimum / width - 1.).clamp(0.01, 0.99);
    let maximum = spacing + 2. * slope * span;
    if spacing < minimum
        || spacing >= 2. * pitch
        || maximum >= (3. + fraction) * pitch
        || slope <= 0.
    {
        return None;
    }
    let axis = line.delta() / span;
    let side = Coord {
        x: -axis.y,
        y: axis.x,
    } * (1. - slope * slope).sqrt();
    let rib = Rib {
        origin: line.start,
        axis,
        sides: [side - axis * slope, -side - axis * slope],
        caps: [-axis, axis],
        span,
        radius: spacing * 0.5,
        profile: Vec::new(),
        slope,
    };
    let transition = |count: f64, threshold: f64| {
        let at = (pitch * (count + threshold) - spacing) / (2. * slope);
        band(at, threshold, solid::INTERNAL_TRANSITION, span)
    };
    let split = transition(1., fraction);
    let third = transition(2., add);
    if split.end > third.start {
        return None;
    }
    let pass = Pass {
        rib: &rib,
        depth: 0,
        bands: &[split, third],
        distribution: 1,
        margin: 0.,
        shift: 0.,
        correction: width - pitch,
        pitch,
        minimum,
    };
    let mut tracks = Vec::new();
    if split.end < span {
        let side = |i| pass.side(i, WallSettings::default(), false, Some(tip));
        let mut points = side(0);
        points.extend(side(1).into_iter().rev());
        tracks.push(solid_track(&points)?);
    }
    // Sweep by increasing X, then decreasing Y for vertical paths.
    let reverse = axis.x < -1e-5 || axis.x.abs() <= 1e-5 && axis.y > 0.;
    let mut center = |start: f64, end: f64, occupied: f64| -> Option<()> {
        let mut line = [start, end];
        if reverse {
            line.reverse();
        }
        let length = end - start;
        // WallToolPaths filters the open center line before seam clipping
        // and width averaging. Its length includes the chord back to the
        // start, and the narrowest junction is independent of traversal.
        let min_pitch = (pass.available(start) - occupied).max(minimum);
        if 2. * length + 1e-6 < 0.5 * min_pitch {
            return Some(());
        }
        if occupied > 0. {
            // Clip the center bead before subdividing the width ramp.
            let gap = opts.nozzle * opts.seam_gap / 100.;
            if gap >= length {
                return Some(());
            }
            line[1] += if reverse { gap } else { -gap };
        }
        let track = solid_track(&line.map(|x| {
            let w = (pass.available(x) - occupied).max(minimum) + pass.correction;
            (rib.center(x).into(), w)
        }))?;
        tracks.push(track);
        Some(())
    };
    center(0., split.start, 0.)?;
    center(third.end, span, 2. * pitch)?;
    // A recognized pocket can legitimately lose its only center bead
    // to the short-line filter. Do not retry it as ordinary raster.
    Some(tracks)
}
