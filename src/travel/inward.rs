//! Optional material-side offset for a retraction wipe. This is evaluated
//! only when the travel planner actually requests a pull.
use crate::{
    coverage::{self, dot, sub},
    job::{Move, Role},
    medial::{length, mix},
    slice::Point2,
    travel::WallWipe,
};
use geo::{Closest, ClosestPoint, Intersects, Line, Point};
use rstar::{PointDistance, RTree, primitives::GeomWithData};

pub(super) struct Support {
    inner: RTree<GeomWithData<Line, usize>>,
    nozzle: f64,
    settings: std::collections::BTreeMap<usize, WallWipe>,
}

fn shift(p: Point2, v: Point2, d: f64) -> Point2 {
    std::array::from_fn(|i| p[i] + d * v[i])
}

fn normal(a: Point2, b: Point2, sign: f64) -> Option<Point2> {
    let d = length(a, b);
    (d > 1e-7).then(|| [sign * (a[1] - b[1]) / d, sign * (b[0] - a[0]) / d])
}

fn join(p: Point2, a: Point2, b: Point2, offset: f64) -> Option<Point2> {
    let divisor = 1. + a[0] * b[0] + a[1] * b[1];
    // Long miters near cusps can flip through the opposite wall.
    (divisor >= 0.5).then(|| std::array::from_fn(|i| p[i] + offset * (a[i] + b[i]) / divisor))
}

impl Support {
    pub(super) fn for_layer(
        moves: &[Move],
        nozzle: f64,
        options: impl Fn(&Move) -> WallWipe,
    ) -> Option<Self> {
        let settings: std::collections::BTreeMap<_, _> = moves
            .iter()
            .enumerate()
            .filter(|(_, m)| m.seam && m.role == Role::OuterWall)
            .filter_map(|(i, m)| {
                let w = options(m);
                w.inward.map(|_| (i, w))
            })
            .collect();
        if settings.is_empty() {
            return None;
        }
        let inner = RTree::bulk_load(
            moves
                .iter()
                .enumerate()
                .filter(|(_, m)| m.role == Role::InnerWall)
                .map(|(i, m)| GeomWithData::new(Line::new(m.from, m.to), i))
                .collect(),
        );
        (inner.size() > 0).then_some(Self {
            inner,
            nozzle,
            settings,
        })
    }

    pub(super) fn targets(
        &self,
        wall: &[Move],
        start: usize,
        tip: Point2,
        remaining: f64,
    ) -> Option<Vec<Point2>> {
        let first = wall.first()?;
        if !first.seam
            || first.role != Role::OuterWall
            || first.scarf.is_some()
            || wall.len() < 3
            || wall.iter().any(|m| m.role != Role::OuterWall)
        {
            return None;
        }
        let opts = self.settings.get(&start)?;
        let seam = first.from;
        let last = wall.last()?;
        let sign = if first.material_right { -1. } else { 1. };
        let incoming = normal(last.to, seam, sign).or_else(|| normal(last.from, seam, sign))?;
        let outgoing = normal(seam, first.to, sign)?;
        let reach = self.nozzle.max(first.width);
        let point = Point::from(last.to);
        let mut available = None;
        // An inner line from a nearby island across air must not justify an
        // offset. Require a neighbour on the solid side of the seam.
        let inner_first = opts.inner_first;
        for edge in self.inner.nearest_neighbor_iter(&point) {
            if edge.distance_2(&point) > reach * reach * 2.25 {
                break;
            }
            if inner_first && edge.data >= start {
                continue;
            }
            if let Closest::SinglePoint(q) = edge.geom().closest_point(&point) {
                let v = [q.x() - seam[0], q.y() - seam[1]];
                if (incoming[0] + outgoing[0]) * v[0] + (incoming[1] + outgoing[1]) * v[1] > 1e-6 {
                    available = Some(q.0.into());
                    break;
                }
            }
        }
        let neighbour: Point2 = available?;
        let spacing = length(last.to, neighbour);
        let offset = opts
            .inward?
            .resolve(first.width)
            .min(first.width * if inner_first { 1. } else { 0.5 })
            .min(spacing);
        if offset < 1e-6 {
            return None;
        }
        let printed = RTree::bulk_load(wall.iter().map(|m| Line::new(m.from, m.to)).collect());
        let local = Local {
            wall,
            printed,
            inner: &self.inner,
            start,
            tip,
            reach,
            sign,
            offset,
            remaining,
        };
        let direction = sub(neighbour, last.to).map(|v| v / spacing);
        // The loop exit may have consumed part of the connector. Even
        // a short wipe can then reach the translated point and fail the
        // clearance check. Try the clipped corner offset in that case.
        if remaining < offset
            && let Some(path) = local.follow(Stroke::Translate(direction))
        {
            return Some(path);
        }
        if let Some(path) = local.follow(Stroke::Offset(incoming)) {
            return Some(path);
        }
        // A seam cut across a corner may have its nearest inner line on
        // the incoming branch. Look along the outgoing wall to identify
        // the adjacent branch, then translate from the actual seam.
        let forward = local.support_direction(false).unwrap_or(direction);
        if let Some(path) = local.follow(Stroke::Translate(forward)) {
            return Some(path);
        }
        if length(last.to, seam) < 1e-6 {
            return None;
        }
        let direct = shift(last.to, incoming, offset);
        // Try the incoming branch in reverse only when the translated
        // connector also improves contact with the neighbouring wall.
        if let Some(reverse) = local.support_direction(true)
            && let Some(path) = local.follow(Stroke::Reverse(reverse))
            && local.distance_to_inner(path[0]) <= local.distance_to_inner(direct) + 0.1 * offset
        {
            return Some(path);
        }
        // Neither branch can accommodate the requested distance. Leave
        // the bead locally, using only the verified portion of the wipe.
        // The loop exit may already have moved farther into the part
        // than the requested shift. Never turn back toward the hot edge.
        let connector = sub(direct, tip);
        if dot(connector, incoming) < 0.5 * length(tip, direct) {
            return None;
        }
        local.follow(Stroke::Direct(direct))
    }
}

enum Stroke {
    Offset(Point2),
    Translate(Point2),
    Reverse(Point2),
    Direct(Point2),
}

struct Local<'a> {
    wall: &'a [Move],
    printed: RTree<Line>,
    inner: &'a RTree<GeomWithData<Line, usize>>,
    start: usize,
    tip: Point2,
    reach: f64,
    sign: f64,
    offset: f64,
    remaining: f64,
}

impl Local<'_> {
    fn distance_to_inner(&self, p: Point2) -> f64 {
        let point = Point::from(p);
        self.inner
            .nearest_neighbor(&point)
            .map_or(f64::INFINITY, |edge| edge.distance_2(&point).sqrt())
    }

    fn support_direction(&self, reverse: bool) -> Option<Point2> {
        let mut distance = 2. * self.reach;
        let mut sample = None;
        for i in 0..self.wall.len() {
            let (a, b) = self.edge(i, reverse);
            let len = length(a, b);
            if distance <= len {
                let p = mix(a, b, distance / len);
                let n = normal(a, b, if reverse { -self.sign } else { self.sign })?;
                sample = Some((p, n));
                break;
            }
            distance -= len;
        }
        let (p, n) = sample?;
        let source = self.wall.last()?.to;
        let probe = Point::from(p);
        let contact = self.inner.nearest_neighbor(&probe)?;
        let Closest::SinglePoint(q) = contact.geom().closest_point(&probe) else {
            return None;
        };
        let delta = sub(q.0.into(), p);
        let d = length(p, q.0.into());
        if d < 1e-6 || d > self.reach * 1.5 || dot(delta, n) < 0.5 * d {
            return None;
        }
        let direction = delta.map(|v| v / d);
        let mut best = None;
        let mut score = f64::INFINITY;
        for edge in self
            .inner
            .locate_within_distance(source.into(), (1.5 * self.reach).powi(2))
        {
            let Closest::SinglePoint(q) = edge.geom().closest_point(&Point::from(source)) else {
                continue;
            };
            let v = sub(q.0.into(), source);
            let distance = length(source, q.0.into());
            let alignment = dot(v, direction) / distance;
            if alignment >= 0.5 && distance / alignment < score && distance >= self.offset - 1e-7 {
                score = distance / alignment;
                best = Some(v.map(|x| x / distance));
            }
        }
        best
    }

    fn edge(&self, i: usize, reverse: bool) -> (Point2, Point2) {
        if reverse {
            let m = &self.wall[self.wall.len() - 1 - i];
            (m.to, m.from)
        } else {
            let m = &self.wall[i];
            (m.from, m.to)
        }
    }

    fn follow(&self, stroke: Stroke) -> Option<Vec<Point2>> {
        let offset = self.offset;
        let mut remaining = self.remaining;
        let mut from = self.tip;
        let mut path = Vec::new();
        let reverse = matches!(stroke, Stroke::Reverse(_));
        let direct = matches!(stroke, Stroke::Direct(_));
        let gap_end = self.wall.last()?.to;
        let gap = length(gap_end, self.wall[0].from) > 1e-6;
        let mut previous = match stroke {
            Stroke::Offset(incoming) => incoming,
            _ => [0., 0.],
        };
        for i in 0..self.wall.len() {
            let (a, b) = self.edge(i, reverse);
            let tangent = sub(b, a).map(|v| v / length(a, b));
            let next = normal(a, b, self.sign)?;
            let mut corner = match stroke {
                Stroke::Offset(_) => join(a, previous, next, offset)?,
                Stroke::Translate(v) | Stroke::Reverse(v) => shift(a, v, offset),
                Stroke::Direct(p) => p,
            };
            previous = next;
            if i == 0 && !direct && gap {
                if dot(sub(corner, gap_end), tangent) < -1e-5 {
                    return None;
                }
                let advance = dot(sub(self.tip, corner), tangent);
                if advance > 1e-5 {
                    if !matches!(stroke, Stroke::Offset(_)) {
                        return None;
                    }
                    corner = shift(corner, tangent, advance);
                }
            }
            let d = length(from, corner);
            if d < 1e-7 {
                if i == 0 {
                    return None;
                }
                continue;
            }
            let end = if d > remaining {
                mix(from, corner, remaining / d)
            } else {
                corner
            };
            if !self.valid_leg(from, end, i == 0) {
                return None;
            }
            path.push(end);
            remaining -= d;
            if direct || remaining <= 1e-7 {
                return Some(path);
            }
            from = end;
        }
        None
    }

    fn valid_leg(&self, from: Point2, end: Point2, connector: bool) -> bool {
        let segment = Line::new(mix(from, end, 1e-5), end);
        if self
            .printed
            .locate_in_envelope_intersecting(&rstar::RTreeObject::envelope(&segment))
            .any(|edge| edge.intersects(&segment))
        {
            return false;
        }
        let bounds = coverage::bounds(from, end, self.reach);
        let previous = self
            .inner
            .locate_in_envelope_intersecting(&bounds)
            .filter(|edge| edge.data < self.start)
            .map(|edge| edge.geom());
        let current = self.printed.locate_in_envelope_intersecting(&bounds);
        if !coverage::covered(from, end, self.reach, current.chain(previous)) {
            return false;
        }
        let samples = if connector {
            1
        } else {
            (length(from, end) / (self.reach * 0.5)).ceil() as usize
        };
        for k in 1..=samples {
            let p = Point::from(mix(from, end, k as f64 / samples as f64));
            let Some(nearest) = self.printed.nearest_neighbor(&p) else {
                return false;
            };
            let a: Point2 = nearest.start.into();
            let Some(n) = normal(a, nearest.end.into(), self.sign) else {
                return false;
            };
            if dot(sub(p.0.into(), a), n) < -1e-5
                || (!connector && nearest.distance_2(&p) < (0.75 * self.offset).powi(2))
            {
                return false;
            }
        }
        true
    }
}
