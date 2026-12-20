//! Contacts of the medial axis of a single-bead junction. All values here
//! are in integer grid units, including the lengths used by simplification.
use super::{GRID, Track, WallSettings, fits_area_tolerance, norm};
use crate::walls::grid::{
    V, cap, cap_pitch, cross, dot, miters, normal, projected_pitch, projections, rounded, sweep,
    truncated,
};
fn circumcenter(a: V, b: V, c: V) -> V {
    // For a right triangle the center is exactly on the hypotenuse.
    // Avoid drifting across a half-grid tie in the general formula.
    if dot(a - b, c - b) == 0. {
        return (a + c) * 0.5;
    }
    let (u, v) = (b - a, c - a);
    a + normal(u * dot(v, v) - v * dot(u, u)) / (2. * cross(u, v))
}

// A circle event on a grid tie can fall on either side of the
// midpoint in floating point. Follow the clockwise site order of the
// Voronoi sweep and accumulate the two signs separately, as in Boost
// Polygon's three-point circle predicate. Only needed at half units.
fn circle_event([a, b, c]: [V; 3], center: V) -> (V, f64) {
    let (u, v) = (a - b, b - c);
    let (s, t) = (a + b, b + c);
    let det = cross(u, v);
    let inv = 0.5 / det;
    let coordinate = |terms: [f64; 4], exact: f64, radius: f64| {
        let (mut positive, mut negative) = (0., 0.);
        let (mut pos_error, mut neg_error) = (2., 2.);
        for value in terms {
            if value >= 0. {
                positive += value;
                pos_error += 1.;
            } else {
                negative -= value;
                neg_error += 1.;
            }
        }
        let diff = positive - negative;
        // Beyond 64 ULP the predicate recomputes the numerator
        // exactly. At a half-grid tie it is twice the center times
        // the determinant, even if the two large sums nearly cancel.
        let numerator = if positive * pos_error + negative * neg_error > 63. * diff.abs() {
            (2. * exact).round() * det
        } else {
            diff
        };
        (numerator * inv, (positive - (negative + radius)) * inv)
    };
    let radius = (dot(u, u) * dot(v, v) * dot(a - c, a - c)).sqrt();
    let (x, right) = coordinate(
        [
            u.x * s.x * v.y,
            u.y * s.y * v.y,
            -v.x * t.x * u.y,
            -v.y * t.y * u.y,
        ],
        center.x,
        radius,
    );
    let (y, _) = coordinate(
        [
            v.x * t.x * u.x,
            v.y * t.y * u.x,
            -u.x * s.x * v.x,
            -u.y * s.y * v.x,
        ],
        center.y,
        0.,
    );
    (V { x, y }, right)
}

fn sweep_center(mut sites: [V; 3], mut q: [V; 4], center: V) -> V {
    // Start immediately above the positive X ray. The three sites
    // of a circle event are visited in decreasing angular order.
    let first = |points: &[V]| {
        (0..points.len()).find(|&j| {
            points[j].y >= center.y && points[(j + points.len() - 1) % points.len()].y < center.y
        })
    };
    let r2 = |p: V| dot(p - center, p - center);
    if q.iter().all(|&p| r2(p) == r2(q[0]))
        && let Some(i) = first(&q)
    {
        q.rotate_left(i);
        let [a, b, c, d] = q;
        // With four co-circular sites two arcs compete to disappear.
        // Compare the rightmost circle point, then Y. Retain the
        // surviving arc for the last event at this vertex.
        let (upper, ux) = circle_event([c, b, a], center);
        let (lower, lx) = circle_event([d, c, b], center);
        let remove_upper = (ux, upper.y, a.x) <= (lx, lower.y, d.x);
        return circle_event([d, if remove_upper { c } else { b }, a], center).0;
    }
    if let Some(i) = first(&sites) {
        sites.rotate_left(i);
    }
    sites.reverse();
    circle_event(sites, center).0
}

// A slightly skewed square produces two Voronoi vertices, one on
// each side of the Delaunay diagonal. The short connecting edge is
// collapsed from the last incident site reached by the X sweep.
fn disk(p: &[V; 12]) -> (V, u64) {
    let q = [2, 5, 8, 11].map(|i| p[i]);
    let center = circumcenter(q[0], q[1], q[2]);
    let start = usize::from(norm(q[3] - center) < norm(q[0] - center));
    let i = if sweep(q[start], q[start + 2]).is_gt() {
        start
    } else {
        start + 2
    };
    let triangle = [q[i], q[(i + 1) % 4], q[(i + 2) % 4]];
    let raw = circumcenter(triangle[0], triangle[1], triangle[2]);
    let half = |n: f64| (n.fract().abs() - 0.5).abs() < 1e-6;
    let o = if half(raw.x) && half(raw.y) {
        rounded(sweep_center(triangle, q, raw))
    } else {
        rounded(raw)
    };
    let site = triangle.into_iter().max_by(|a, b| sweep(*a, *b)).unwrap();
    (o, 2 * norm(site - o) as u64)
}

// A small skew between the long sides splits the shoulder into a
// point/segment arc between two projections. Its first contact from
// the cap is the point site. The opposite side remains a segment.
// The last cell in the sweep collapses the arc in its own direction.
fn shoulder<const N: usize>(p: &[V; N], i: usize, tip: V) -> (V, bool) {
    let [left, right] = projections(p, i);
    let a = p[(i + N - 1) % N];
    let b = p[i + 2];
    let first_left = norm(left - tip) <= norm(right - tip);
    let (point, side, end) = if first_left {
        (a, b, p[i + 1])
    } else {
        (b, a, p[i])
    };
    let segment_start = if sweep(side, end).is_lt() { side } else { end };
    (
        rounded(if sweep(point, segment_start).is_lt() {
            right
        } else {
            left
        }),
        first_left,
    )
}

// Truncate each distance separately, including the direct shortcut.
// Its length can differ by one unit from the sum of two collinear legs.
fn lengths(a: V, b: V, c: V) -> [u64; 3] {
    [norm(a - b), norm(b - c), norm(a - c)].map(|x| x as u64)
}

pub(super) struct Contacts {
    pub peak: u64,
    pub legs: [Leg; 4],
    center: V,
    floor: u64,
}

pub(super) struct Leg {
    pitch: u64,
    lengths: [u64; 3],
    tip: V,
    root: V,
    first_left: bool,
}

impl Leg {
    fn new<const N: usize>(p: &[V; N], i: usize, tip: V, center: V, floor: u64) -> Self {
        let (root, first_left) = shoulder(p, i, tip);
        Self {
            pitch: cap_pitch(p, i, tip).max(floor),
            tip,
            root,
            first_left,
            lengths: lengths(tip, root, center),
        }
    }

    pub fn direct(&self, peak: u64) -> bool {
        fits_area_tolerance(self.lengths, [self.pitch, self.pitch, peak])
    }

    // SkeletalTrapezoidation::discretize adds the angle sample only
    // when sweeping from the shoulder towards the junction. Intersect
    // the perpendicular bisector with that angle on the integer grid.
    fn approach(
        &self,
        [a, b]: [V; 2],
        center: V,
        floor: u64,
        peak: u64,
        angle: Option<f64>,
    ) -> Option<(f64, f64)> {
        let regular = || (self.lengths[1] as f64 / GRID, self.pitch as f64 / GRID);
        if let Some(angle) = angle
            && sweep(a, b).is_lt()
        {
            let (advance, mark) = angle_mark(a, b, angle);
            if advance >= 5000. && advance < self.lengths[1] as f64 {
                let marked = (2 * norm(mark - b) as u64).max(floor);
                let first = lengths(self.tip, self.root, mark);
                if !fits_area_tolerance(first, [self.pitch, self.pitch, marked]) {
                    return Some(regular());
                }
                let last = lengths(self.tip, mark, center);
                return (!fits_area_tolerance(last, [self.pitch, marked, peak]))
                    .then_some((last[1] as f64 / GRID, marked as f64 / GRID));
            }
        }
        (!self.direct(peak)).then(regular)
    }
}

impl Contacts {
    pub fn new(p: &[V; 12], floor: u64) -> Self {
        let (center, peak) = disk(p);
        let miters = miters(*p);
        let legs = std::array::from_fn(|arm| {
            let i = arm * 3;
            let tip = cap(p, &miters, i);
            Leg::new(p, i, tip, center, floor)
        });
        Self {
            peak: peak.max(floor),
            legs,
            center,
            floor,
        }
    }

    pub fn approach(&self, p: &[V; 12], arm: usize, angle: f64) -> Option<(f64, f64)> {
        let i = arm * 3;
        self.legs[arm].approach(
            [p[(i + 11) % 12], p[i + 2]],
            self.center,
            self.floor,
            self.peak,
            Some(angle),
        )
    }
}

// The stem cap is equidistant from three oriented lines. Solve for
// (x, y, radius) together, grouping like signs before subtracting to
// preserve the half-grid ties that determine the shortcut length.
fn stem_tip(p: &[V; 8]) -> V {
    let segments = [(p[7], p[0]), (p[0], p[1]), (p[1], p[2])];
    let dirs = segments.map(|(a, b)| b - a);
    let areas = segments.map(|(a, b)| cross(a, b));
    let lengths = dirs.map(norm);
    let mut positive = V::default();
    let mut negative = V::default();
    let mut det = 0.;
    for i in 0..3 {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        det += cross(dirs[i], dirs[j]) * lengths[k];
        for v in [
            dirs[i] * areas[j] * lengths[k],
            dirs[j] * (-areas[i]) * lengths[k],
        ] {
            positive.x += v.x.max(0.);
            positive.y += v.y.max(0.);
            negative.x += v.x.min(0.);
            negative.y += v.y.min(0.);
        }
    }
    rounded((positive + negative) / det)
}

pub(super) struct Tee {
    pub peak: f64,
    pub contact: Option<(f64, f64)>,
    pub exit: Option<[u64; 2]>,
}

// When the stem shoulder moves to the intersection, its pitch is
// inherited by the end of the bar. The final incident segment in
// sweep order supplies the shoulder radius on each arm.
fn exit_pitches(p: &[V; 8], leg: &Leg, floor: u64) -> [u64; 2] {
    // At the bar shoulder the center lies on the normal to its
    // short side. The opposite long side can be slightly skewed.
    let side = normal(p[3] - p[2]) / norm(p[3] - p[2]);
    let back = normal(p[5] - p[4]) / norm(p[5] - p[4]);
    let bar = rounded(p[2] + side * (dot(p[2] - p[4], back) / (1. - dot(side, back))));
    let root = leg.root;
    let [start, end] = if sweep(p[7], p[2]).is_lt() {
        [
            projected_pitch(bar, p[2], p[3]),
            // If the right shoulder is reached first, its point
            // cell survives the collapse of the short contact arc.
            if leg.first_left {
                projected_pitch(root, p[2], p[1])
            } else {
                2 * norm(root - p[2]) as u64
            },
        ]
    } else {
        [
            2 * norm(bar - p[2]) as u64,
            projected_pitch(root, p[7], p[0]),
        ]
    };
    [start.max(floor), end.max(floor)]
}

// The two shoulders can differ in height by a few grid units. On
// their bisector the disk touches the back line when
// sqrt(t^2 + half^2) = h + k*t. Rationalize for nearly parallel sides.
pub(super) fn tee(p: &[V; 8], floor: u64, angle: Option<f64>, outgoing: bool) -> Tee {
    let (a, b) = (p[7], p[2]);
    let mid = (a + b) * 0.5;
    let n = normal(p[5] - p[4]) / norm(p[5] - p[4]);
    let u = normal(b - a) / norm(b - a);
    let h = dot(mid - p[4], n);
    let k = dot(u, n);
    let half = norm(a - b) * 0.5;
    let t = (h * h - half * half) / ((h * h - (1. - k * k) * half * half).sqrt() - h * k);
    let center = rounded(mid + u * t);
    let far = if sweep(a, b).is_gt() { a } else { b };
    let peak = if sweep(far, p[4]).is_gt() || sweep(far, p[5]).is_gt() {
        2 * norm(center - far) as u64
    } else {
        projected_pitch(center, p[4], p[5])
    };
    let leg = Leg::new(p, 0, stem_tip(p), center, floor);
    let contact = leg.approach([a, b], center, floor, peak.max(floor), angle);
    Tee {
        peak: peak as f64 / GRID,
        contact,
        exit: (outgoing && contact.is_some()).then(|| exit_pitches(p, &leg, floor)),
    }
}

fn angle_mark(a: V, b: V, angle: f64) -> (f64, V) {
    let span = norm(b - a).floor();
    let bound = (0.5 * (angle.to_radians() * 0.5).tan()) as f32;
    let advance = f64::from(span as f32 * bound).trunc();
    let mark = truncated((a + b) * 0.5) + truncated(normal(b - a) * advance / span);
    (advance, mark)
}

// Position along a spoke at which the one-bead path ends. Preserve the
// integer interpolation direction: truncating from the far vertex can
// shift a nearly equidistant tip comparison by a single grid unit.
struct Transition {
    center: V,
    peak: u64,
    threshold: u64,
    reach: u64,
    angle: f64,
}

impl Transition {
    fn endpoint(&self, p: &[V; 12], i: usize, tip: V, root: V) -> Option<V> {
        let (a, b) = (p[(i + 11) % 12], p[i + 2]);
        let marked = sweep(a, b).is_lt();
        let (node, local) = if marked {
            let (_, mark) = angle_mark(a, b, self.angle);
            (mark, norm(mark - b) as u64)
        } else if sweep(tip, root).is_gt() {
            (root, projected_pitch(root, a, p[i]) / 2)
        } else {
            (root, norm(root - a) as u64)
        };
        if local >= self.threshold || self.threshold >= self.peak {
            return None;
        }
        let length = norm(self.center - node) as u64;
        let middle = length.checked_mul(self.threshold - local)? / (self.peak - local);
        let advance = self.reach.checked_sub(middle + norm(root - node) as u64)?;
        let travel = norm(tip - root).floor();
        if advance as f64 >= travel {
            return None;
        }
        Some(if marked {
            tip + truncated((root - tip) * (travel - advance as f64) / travel)
        } else {
            root + truncated((tip - root) * advance as f64 / travel)
        })
    }
}

// PerimeterGenerator starts at the ring, then visits the closest
// remaining free tip from the end of each preceding open path.
pub(crate) fn spoke_order(
    p: [V; 12],
    arms: &[Track],
    origin: V,
    width: f64,
    height: f64,
    opts: WallSettings,
) -> Option<[usize; 4]> {
    let (center, diameter) = disk(&p);
    // WallToolPaths recovers extrusion width from the quantized spacing
    // before computing the split and the transition anchor.
    let pitch = (f64::from(crate::job::bead_pitch(width, height) as f32) * GRID).trunc();
    let outer = (pitch / GRID) as f32 + (height * (1. - std::f64::consts::FRAC_PI_4)) as f32;
    let floor = opts.min_bead_width * opts.nozzle / 100.;
    let split = (2. * floor / f64::from(outer) - 1.).clamp(0.01, 0.99);
    let threshold = ((1. + split) * pitch).trunc();
    let anchor = 1. - (threshold - pitch) as f32 / pitch as f32;
    let length = (opts.wall_transition_length * opts.nozzle * GRID / 100.).trunc();
    let transition = Transition {
        center,
        peak: diameter / 2,
        threshold: threshold as u64 / 2,
        reach: (anchor * length as f32) as u64,
        angle: opts.wall_transition_angle,
    };
    let v = miters(p);
    let mut tips = [center; 4];
    let mut ends = [center; 4];
    // Outline indices run counterclockwise from the lead cap. Tracks
    // were emitted clockwise in incoming/outgoing pairs.
    for (j, k) in [1, 3, 2, 0].into_iter().enumerate() {
        let i = j * 3;
        let tip = cap(&p, &v, i);
        let root = shoulder(&p, i, tip).0;
        let near = |point, q: V| norm(origin + q / GRID - V::from(point)) <= 0.0001;
        if !near(arms[k].points[0], tip) {
            return None;
        }
        tips[k] = tip;
        let end = arms[k].points[1];
        ends[k] = if near(end, root) {
            root
        } else {
            let point = transition.endpoint(&p, i, tip, root)?;
            if !near(end, point) {
                return None;
            }
            point
        };
    }
    let mut order = [1, 0, 2, 3];
    for j in 1..3 {
        let start = ends[order[j - 1]];
        let distance = |i: usize| norm(tips[order[i]] - start);
        let mut closest = j;
        for i in j + 1..4 {
            if distance(i) < distance(closest) {
                closest = i;
            }
        }
        order[j..=closest].rotate_right(1);
    }
    Some(order)
}
