//! Internal bridges around sparse openings. Work in a frame where each
//! bridge strand runs along Y. The gap between its two anchored ends
//! belongs to sparse infill, not to the dense shell.
use super::{Band, EPS, Move, Point2, Region, Role, Surface};
use crate::{bridge::Bead, dimensions::clean_offset, job::Infill, medial::mix, walls::inset};
use geo::{
    BooleanOps, Buffer, Contains, Coord, Line, LineString, MultiLineString, MultiPolygon, Polygon,
    Rect,
    algorithm::buffer::{BufferStyle, LineJoin},
};
use rstar::{AABB, RTree};

// Crossed patterns have more than one direction. Sample the outline
// every 2 mm, voting for the normal of the nearest actual line below.
// Clip off perimeter turns before they can dominate the vote.
fn normal<'a>(
    plan: impl Iterator<Item = &'a Polygon>,
    lower: &[Move],
    fill: &Region,
    spacing: f64,
    pitch: f64,
    overlap: f64,
    pattern: Infill,
) -> Option<f64> {
    let rows: MultiLineString = lower
        .iter()
        .filter(|m| m.role == Role::Sparse && m.extrude)
        .map(|m| LineString::from(vec![m.from, m.to]))
        .collect();
    if rows.0.is_empty() {
        return None;
    }
    let strokes = if !pattern.sample_strokes() {
        // The lower supporting loop and half of the adjacent sparse bead
        // are already present when we examine printed paths.
        let strokes = inset(fill, spacing.max(1.5 * pitch - overlap + 0.0001)).clip(&rows, false);
        // Orca chooses the angle before reserving room for the support
        // loop. Continue the strokes over that loop for the vote only.
        let extended: MultiLineString = strokes
            .iter()
            .flat_map(|l| l.lines())
            .filter_map(|row| {
                let n = row.dx().hypot(row.dy());
                if n < EPS {
                    return None;
                }
                let (a, b) = (row.start.into(), row.end.into());
                Some(LineString::from(vec![
                    mix(a, b, -pitch / n),
                    mix(b, a, -pitch / n),
                ]))
            })
            .collect();
        inset(fill, spacing - overlap).clip(&extended, false)
    } else {
        // Periodic infill is clipped against the same expanded area as
        // the sparse pass. Keep the interior chord vote for spirals.
        let margin = if !matches!(pattern, Infill::Plane(_)) {
            spacing - overlap
        } else {
            spacing
        };
        inset(fill, margin).clip(&rows, false)
    };
    let tree = RTree::bulk_load(
        strokes
            .iter()
            .flat_map(|l| l.lines())
            .collect::<Vec<Line>>(),
    );
    let mut angles = Vec::new();
    for poly in plan {
        // Use the candidate before its outer expansion was clipped to
        // the fill region. The interior edges are already expanded.
        let mut outer = inset(
            &MultiPolygon(vec![Polygon::new(poly.exterior().clone(), vec![])]),
            -spacing - overlap,
        );
        clean_offset(&mut outer);
        for (i, ring) in outer
            .iter()
            .map(|p| p.exterior())
            .chain(poly.interiors())
            .enumerate()
        {
            let n = ring.0.len() - 1;
            // Sample the open contour from the rightmost vertex,
            // omitting the implicit closing edge.
            let first = (0..n).max_by(|&a, &b| {
                ring.0[a].x.total_cmp(&ring.0[b].x).then_with(|| {
                    let y = ring.0[a].y.total_cmp(&ring.0[b].y);
                    if i == 0 { y } else { y.reverse() }
                })
            })?;
            let mut distance = 0.;
            for k in first..first + n - 1 {
                let edge = Line::new(ring.0[k % n], ring.0[k % n + 1]);
                let len = edge.dx().hypot(edge.dy());
                distance += len;
                if distance <= 2. {
                    continue;
                }
                distance = 0.;
                let n = (len / 2.).ceil() as usize;
                for j in 0..n {
                    let p = mix(edge.start.into(), edge.end.into(), j as f64 / n as f64);
                    let row = tree.nearest_neighbor(&p.into())?;
                    let angle = row.dy().atan2(row.dx()).to_degrees();
                    angles.push(angle.rem_euclid(180.));
                }
            }
        }
    }
    dominant_normal(angles)
}

// Score a 36-degree window around each actual direction. Binning first
// biases the vote on curves and can swap two nearly equal majorities.
fn dominant_normal(mut angles: Vec<f64>) -> Option<f64> {
    angles.sort_unstable_by(f64::total_cmp);
    let n = angles.len();
    let mut prefix = Vec::with_capacity(n + 1);
    prefix.push(0.);
    for &a in &angles {
        prefix.push(prefix.last().unwrap() + a);
    }
    let mut best = 0;
    let mut result = None;
    for &a in &angles {
        let start = angles.partition_point(|&b| b < a - 18.);
        let end = angles.partition_point(|&b| b <= a + 18.);
        let mut hits = end - start;
        let mut sum = prefix[end] - prefix[start];
        if a < 18. {
            let at = angles.partition_point(|&b| b < a + 162.);
            hits += n - at;
            sum += prefix[n] - prefix[at] - 180. * (n - at) as f64;
        }
        if hits > best {
            best = hits;
            result = Some(((90. + sum / hits as f64) * 10000.).round() / 10000.);
        }
    }
    result
}

struct Frame {
    sin: f64,
    cos: f64,
}

impl Frame {
    fn project(&self, p: Point2) -> Point2 {
        [
            p[0] * self.sin - p[1] * self.cos,
            p[0] * self.cos + p[1] * self.sin,
        ]
    }

    fn restore(&self, x: f64, y: f64) -> Coord {
        Coord {
            x: x * self.sin + y * self.cos,
            y: y * self.sin - x * self.cos,
        }
    }
}

fn height(edge: &Line, x: f64) -> Option<f64> {
    let a = edge.start;
    let b = edge.end;
    ((a.x <= x) != (b.x <= x)).then(|| a.y + (b.y - a.y) * ((x - a.x) / (b.x - a.x)))
}

// Connect successive samples with slanted edges. When the anchor jumps
// to a distant cell, make the change at the midpoint between scans.
#[derive(Default)]
struct Strip {
    low: Vec<Point2>,
    high: Vec<Point2>,
}

impl Strip {
    fn push(&mut self, x: f64, lo: f64, hi: f64, step: f64) {
        for (points, y) in [(&mut self.low, lo), (&mut self.high, hi)] {
            if let Some(&[prev, z]) = points.last() {
                if (y - z).hypot(step) >= 6. * step {
                    points.push([prev + 0.5 * step, z]);
                    points.push([x - 0.5 * step, y]);
                }
            } else {
                points.push([x - 0.5 * step, y]);
            }
            points.push([x, y]);
        }
    }

    fn finish(&mut self, frame: &Frame, step: f64, output: &mut Vec<Polygon>) {
        if self.low.is_empty() {
            return;
        }
        for points in [&mut self.low, &mut self.high] {
            let [x, y] = *points.last().unwrap();
            points.push([x + 0.5 * step, y]);
        }
        let ring = self
            .low
            .drain(..)
            .chain(self.high.drain(..).rev())
            .map(|[x, y]| frame.restore(x, y))
            .collect();
        output.push(Polygon::new(ring, vec![]));
    }
}

fn residual(rect: Rect, origin: f64, frame: &Frame, tree: &RTree<Line>, bead: &Bead) -> Region {
    let edges = rect
        .to_polygon()
        .exterior()
        .lines()
        .map(|edge| {
            Line::new(
                frame.project(edge.start.into()),
                frame.project(edge.end.into()),
            )
        })
        .collect::<Vec<_>>();
    let min = edges
        .iter()
        .map(|l| l.start.x)
        .fold(f64::INFINITY, f64::min);
    let max = edges
        .iter()
        .map(|l| l.start.x)
        .fold(f64::NEG_INFINITY, f64::max);
    let step = bead.spacing;
    let a = ((min - origin) / step - 0.5).ceil() as i64;
    let b = ((max - origin) / step - 0.5).ceil() as i64;
    let mut strip = Strip::default();
    let mut parts = vec![];
    for i in a..b {
        let x = origin + (i as f64 + 0.5) * step;
        let mut cuts = edges.iter().filter_map(|line| height(line, x));
        let (Some(a), Some(b)) = (cuts.next(), cuts.next()) else {
            continue;
        };
        let (start, end) = (a.min(b), a.max(b));
        let bounds = AABB::from_corners(geo::Point::new(x, start), geo::Point::new(x, end));
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for line in tree.locate_in_envelope_intersecting(&bounds) {
            if let Some(y) = height(line, x)
                && start < y
                && y < end
            {
                low = low.min(y + bead.width);
                high = high.max(y - bead.width);
            }
        }
        if high > low + EPS {
            strip.push(x, low, high, step);
        } else {
            strip.finish(frame, step, &mut parts);
        }
    }
    strip.finish(frame, step, &mut parts);
    if parts.is_empty() {
        return Region::empty();
    }
    let mut gap = MultiPolygon(parts);
    clean_offset(&mut gap);
    // Opening the bridge closes pinholes in its complement. The final
    // closing suppresses sparse slivers less than two pitches across.
    for d in [-0.75 * step, 1.75 * step, -step] {
        if d < 0. {
            for poly in &mut gap.0 {
                poly.exterior_mut(crate::dimensions::bevel_sharp);
            }
        }
        let limit = 2. * (1.0_f64 / 3.).asin();
        gap = gap.buffer_with_style(BufferStyle::new(-d).line_join(LineJoin::Miter(limit)));
        clean_offset(&mut gap);
    }
    gap
}

// The polygon holes left in a bridge over a ledge can be pockets of
// sparse infill or actual voids. Only extend into a pocket when its
// entire footprint belongs to the sparse core on this layer.
pub(in crate::toolpath) fn anchor_pockets(
    plan: &mut Region,
    core: &Region,
    lower: &[Move],
    angle: &mut f64,
    surface: Surface,
    current: &Band,
    pattern: Infill,
) {
    let areas: Vec<_> = plan
        .iter()
        .filter_map(|area| {
            let pockets: Vec<_> = area
                .interiors()
                .iter()
                .filter_map(crate::walls::box_bounds)
                .filter(|r| core.contains(&r.to_polygon()))
                .collect();
            (!pockets.is_empty()).then_some((area, pockets))
        })
        .collect();
    let sample = pattern.sample_strokes() && !pattern.turning();
    if areas.is_empty() && !sample {
        return;
    }
    let nozzle = current.section.options.nozzle;
    let mut round = surface;
    round.bridge.thick = true;
    let bead = round.bridge_bead(true, nozzle, nozzle, current.thickness);
    let overlap = surface.overlap * current.section.overlap_pitch / 100.;
    let bridge = surface.bridge;
    let fixed = bridge.fixed_angle();
    if !pattern.turning()
        && !matches!(pattern, Infill::Rectilinear | Infill::Aligned)
        && fixed.is_none()
        && let Some(normal) = normal(
            areas
                .iter()
                .map(|(area, _)| *area)
                .chain(plan.iter().filter(|_| areas.is_empty())),
            lower,
            &current.section.fill,
            bead.spacing,
            current.section.pitch,
            overlap,
            pattern,
        )
    {
        *angle = normal;
    }
    if areas.is_empty() {
        return;
    }
    let direction = fixed.unwrap_or(*angle + bridge.angle);
    let (sin, cos) = direction.to_radians().sin_cos();
    let frame = Frame { sin, cos };
    let tree = RTree::bulk_load(
        lower
            .iter()
            .filter(|m| m.role == Role::Sparse && m.extrude)
            .map(|m| Line::new(frame.project(m.from), frame.project(m.to)))
            .collect(),
    );
    if tree.size() == 0 {
        return;
    }
    let mut additions = vec![];
    let mut openings = vec![];
    for (area, pockets) in areas {
        let origin = area
            .exterior()
            .0
            .iter()
            .map(|&p| frame.project(p.into())[0])
            .fold(f64::INFINITY, f64::min)
            - (bead.spacing + overlap) * (sin.abs() + cos.abs());
        for rect in pockets {
            additions.push(rect.to_polygon());
            openings.extend(residual(rect, origin, &frame, &tree, &bead));
        }
    }
    let filled = plan.union(&MultiPolygon(additions));
    *plan = filled.difference(&core.intersection(&MultiPolygon(openings)));
    clean_offset(plan);
}

impl super::super::Paths {
    /// A step with one open edge has no enclosed pocket. The parallel rows
    /// that will support the bridge are known before printing its anchor.
    /// Land one round bead beyond the nearest row in the sparse remainder.
    pub(in crate::toolpath) fn land_step(
        &self,
        layer: &Band,
        plan: &Region,
        p: super::Process,
    ) -> Option<Region> {
        if p.density == 0
            || !matches!(p.pattern, Infill::Rectilinear | Infill::Aligned)
            || self.surface.multiline != 1
            || self.surface.bridge.angle != 0.
        {
            return None;
        }
        let ([body], [span]) = (layer.section.fill.0.as_slice(), plan.0.as_slice()) else {
            return None;
        };
        if !body.interiors().is_empty() || !span.interiors().is_empty() {
            return None;
        }
        let bounds = crate::walls::box_bounds(body.exterior())?;
        let patch = crate::walls::box_bounds(span.exterior())?;
        let angle = self
            .rotations
            .sparse
            .get(layer.index)
            .copied()
            .unwrap_or_else(|| {
                if p.pattern == Infill::Aligned {
                    p.angle
                } else {
                    p.angle + 90. * ((layer.index + self.raft_layers) % 2) as f64
                }
            });
        let (sin, cos) = angle.to_radians().sin_cos();
        if sin.abs().min(cos.abs()) > EPS {
            return None;
        }
        let axis = usize::from(sin.abs() < EPS);
        let mut start = Point2::from(patch.min());
        let mut end = Point2::from(patch.max());
        let lo = Point2::from(bounds.min());
        let hi = Point2::from(bounds.max());
        if (start[1 - axis] - lo[1 - axis]).abs() > EPS
            || (end[1 - axis] - hi[1 - axis]).abs() > EPS
        {
            return None;
        }
        let (edge, limit, sign) = match (
            (start[axis] - lo[axis]).abs() <= EPS,
            (end[axis] - hi[axis]).abs() <= EPS,
        ) {
            (true, false) => (&mut end[axis], hi[axis], 1.),
            (false, true) => (&mut start[axis], lo[axis], -1.),
            _ => return None,
        };
        let center = self.frames.sparse_center(layer, body)[axis];
        let spacing = self.sparse_pitch * 100. / f64::from(p.density);
        let row = center + sign * (((*edge - center) * sign + EPS) / spacing).ceil() * spacing;
        let mut round = self.surface;
        round.bridge.thick = true;
        let nozzle = layer.section.options.nozzle;
        let bead = round.bridge_bead(true, nozzle, nozzle, layer.thickness);
        *edge = if (limit - row) * sign < bead.width {
            limit
        } else {
            row + sign * bead.width
        };
        Some(MultiPolygon(vec![Rect::new(start, end).to_polygon()]))
    }
}
