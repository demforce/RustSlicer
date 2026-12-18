//! Beading along a straight medial branch between two end caps. Both sides
//! of a tapered rib use a common coordinate along the angle bisector.
use super::{Point2, Sequence, Track, WallSettings, length};
use geo::{Contains, Coord, IsConvex, Orient, Polygon, orient::Direction};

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
}

impl Rib {
    fn new(poly: &Polygon, max_angle: f64) -> Option<Self> {
        let ring = poly.exterior();
        if ring.0.len() != 5 || !poly.interiors().is_empty() || !ring.is_strictly_convex() {
            return None;
        }
        let edge = |i: usize| ring.0[i + 1] - ring.0[i];
        let len = |i| {
            let v = edge(i);
            v.x.hypot(v.y)
        };
        let normal = |i| {
            let v = edge(i);
            Coord { x: v.y, y: -v.x } / len(i)
        };
        let i = usize::from(len(1) > len(0));
        let j = i + 2;
        let mut ends = [(i + 1) % 4, (j + 1) % 4];
        if len(i).min(len(j)) < 2. * len(ends[0]).max(len(ends[1])) {
            return None;
        }
        let sides = [normal(i), normal(j)];
        let sum = sides[0] + sides[1];
        let slope = sum.x.hypot(sum.y) * 0.5;
        if slope < 1e-5 || slope > (max_angle.to_radians() * 0.5).sin() {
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
        let a = ring.0[i];
        let diff = sides[0] - sides[1];
        let p = a + diff * (dot(a - ring.0[j], sides[1]) / dot(diff, diff));
        let radius = dot(a - p, sides[0]);
        let [lo, hi] =
            ends.map(|k| (dot(ring.0[k] - p, normal(k)) - radius) / (slope + dot(axis, normal(k))));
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
        })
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
        variable: bool,
        opts: WallSettings,
    ) -> (Coord, bool) {
        let side = self.sides[index];
        let cap = self.caps[usize::from(x == self.span)];
        let foot = self.center(x) + side * d;
        let corner = self.center(x) + (side + cap) * (d / (1. + dot(side, cap)));
        if !variable {
            return (corner, false);
        }
        let outgoing = cap.x * side.y > cap.y * side.x;
        let dir = self.axis + side * (self.slope * 0.5);
        let hit = foot + dir * (dot(corner - foot, cap) / dot(dir, cap));
        let short = length(foot.into(), corner.into());
        let error = length(corner.into(), hit.into());
        if outgoing || short > opts.wall_maximum_resolution || error > opts.wall_maximum_deviation {
            (corner, true)
        } else {
            (hit, false)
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

// A pass consists of an optional single center line followed by a
// closed pair. Each pair takes the available space until the next
// wall starts, at which point its two lines return to nominal width.
struct Pass<'a> {
    rib: &'a Rib,
    split: Band,
    next: Band,
    margin: f64,
    shift: f64,
    correction: f64,
    pitch: f64,
    minimum: f64,
}

impl Pass<'_> {
    fn available(&self, x: f64) -> f64 {
        2. * (self.rib.radius - self.margin + self.rib.slope * x)
    }

    fn single_width(&self, x: f64) -> f64 {
        self.available(x).max(self.minimum) + self.correction
    }

    fn side(&self, index: usize, opts: WallSettings) -> Vec<(Point2, f64)> {
        let rib = self.rib;
        let mut points = Vec::with_capacity(6);
        if self.split.start > 0. {
            points.push((
                rib.center(self.split.start).into(),
                self.single_width(self.split.start),
            ));
        }
        let mut append = |x, variable| {
            let available = self.available(x);
            let bead = if variable {
                0.5 * available
            } else {
                self.pitch
            };
            let d = 0.5 * (available - bead) + self.shift;
            let w = bead + self.correction;
            let foot = rib.center(x) + rib.sides[index] * d;
            if x == 0. || x == rib.span {
                let (corner, keep) = rib.corner(x, index, d, variable, opts);
                if keep && x > 0. {
                    points.push((foot.into(), w));
                }
                points.push((corner.into(), w));
                if keep && x == 0. {
                    points.push((foot.into(), w));
                }
            } else {
                points.push((foot.into(), w));
            }
        };
        if self.next.start > 0. {
            append(self.split.end, true);
            append(self.next.start, true);
        }
        if self.next.end < rib.span {
            append(self.next.end, false);
            append(rib.span, false);
        }
        points
    }

    fn paths(&self, begin: f64, opts: WallSettings) -> Option<Vec<Track>> {
        let mut tracks = Vec::new();
        if begin < self.split.start {
            let mut line = Track {
                points: vec![self.rib.center(begin).into()],
                widths: vec![],
            };
            line.ramp(
                self.rib.center(self.split.start).into(),
                self.single_width(begin),
                self.single_width(self.split.start),
            );
            if line.keep_open_wall(opts.min_length_factor, self.correction) {
                tracks.push(line);
            }
        }
        if self.split.end < self.rib.span {
            let mut points = self.side(0, opts);
            points.extend(self.side(1, opts).into_iter().rev());
            let mut path = Track {
                points: vec![points[0].0],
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
            tracks.push(path);
        }
        Some(tracks)
    }
}

// The limit on the number of walls introduces a zero-width bead at
// the edge of the infill. Follow it from the center to the cap instead
// of offsetting the full taper, which would cut through the wider pair.
fn pocket(pass: &Pass, opts: WallSettings) -> Option<Polygon> {
    let rib = pass.rib;
    let distance = |x| pass.available(x) * 0.5 + pass.shift - pass.pitch;
    let x = pass.next.end;
    if pass.next.start <= 0. || x >= rib.span || distance(x) <= 0. {
        return None;
    }
    let side = |i: usize| rib.center(x) + rib.sides[i] * distance(x);
    let corner = |i| rib.corner(rib.span, i, distance(rib.span), false, opts).0;
    let points = vec![
        rib.center(pass.next.start),
        side(0),
        corner(0),
        corner(1),
        side(1),
    ];
    let poly = Polygon::new(points.into(), vec![]);
    poly.exterior()
        .is_strictly_convex()
        .then(|| poly.orient(Direction::Default))
}

pub(super) fn plan(
    poly: &Polygon,
    width: f64,
    correction: f64,
    loops: u8,
    opts: WallSettings,
) -> Option<(Vec<Vec<Track>>, Option<Polygon>)> {
    let rib = Rib::new(poly, opts.wall_transition_angle)?;
    let outer = opts.outer_width.unwrap_or(width);
    let inner = opts.inner_width.unwrap_or(width);
    let precise = opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
    let inset = if precise {
        correction
    } else {
        0.5 * correction
    };
    let height = correction / (1. - std::f64::consts::FRAC_PI_4);
    let min_bead = opts.min_bead_width * opts.nozzle / 100.;
    let min_feature = opts.min_feature_size * opts.nozzle / 100.;
    let ramp = opts.wall_transition_length * opts.nozzle / 100.;
    let split = (2. * min_bead / outer - 1.).clamp(0.01, 0.99);
    let add = (min_bead / inner).clamp(0.01, 0.99);
    let thickness = |x: f64| 2. * (rib.radius - inset + rib.slope * x);
    let at = |t: f64| (t - thickness(0.)) / (2. * rib.slope);
    let pitch = outer - correction;
    let step = inner - correction;
    // Leave wider parts, overlapping transitions and clipped caps to
    // the general polygon planner.
    let max_t = 2. * pitch + step * (2. + add);
    let limit = 2. * pitch + step - 0.01;
    let has_pocket = loops == 1 && thickness(rib.span) >= limit;
    if thickness(0.) <= 0. || thickness(rib.span) >= max_t || ramp < 1e-5 {
        return None;
    }
    let transition = |t, f| band(at(t), f, ramp, rib.span);
    let end = Band {
        start: rib.span,
        end: rib.span,
    };
    let second = transition((1. + split) * pitch, split);
    let third = if has_pocket {
        transition(limit, add)
    } else if loops > 1 {
        transition(2. * pitch + add * step, add)
    } else {
        end
    };
    let fourth = if loops > 1 {
        transition(2. * pitch + (1. + split) * step, split)
    } else {
        end
    };
    if second.start >= rib.span || second.end > third.start || third.end > fourth.start {
        return None;
    }
    // Arachne uses a 0.01 mm transition from zero beads to one.
    let tip = (at(min_feature) + 0.005).max(0.);
    if tip > second.start {
        return None;
    }
    let outer = Pass {
        rib: &rib,
        split: second,
        next: third,
        margin: inset,
        shift: inset - 0.5 * correction,
        correction,
        pitch,
        minimum: min_bead,
    };
    let inner = Pass {
        rib: &rib,
        split: fourth,
        next: end,
        margin: inset + pitch,
        shift: 0.,
        correction,
        pitch: step,
        minimum: 0.,
    };
    let fill = if has_pocket {
        Some(pocket(&outer, opts)?)
    } else {
        None
    };
    let mut walls = Vec::new();
    for (pass, begin) in [(outer, tip), (inner, third.end)]
        .into_iter()
        .take(usize::from(loops))
    {
        if begin >= rib.span {
            break;
        }
        let mut tracks = pass.paths(begin, opts)?;
        if tracks.is_empty() {
            break;
        }
        // Convexity ensures the whole segment is inside when the two
        // endpoints are inside. Reject degenerate process combinations.
        for track in &mut tracks {
            if track.widths.iter().any(|&w| w < height)
                || track
                    .points
                    .iter()
                    .any(|&p| !poly.contains(&geo::Point::from(p)))
            {
                return None;
            }
            super::simplify(track, opts, poly);
        }
        walls.push(tracks);
    }
    (!walls.is_empty()).then_some((walls, fill))
}
