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

/// Straight rows normally have a known angle. A volume can redirect only
/// some of them, in which case the same vote as for curved infill is needed.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::toolpath) enum SupportRows {
    Known,
    Printed,
    Forecast,
    Crossed,
    Grid { angle: f64, pitch: f64, density: u8 },
    Spiral,
}

impl SupportRows {
    pub(in crate::toolpath) fn new(
        process: crate::job::Process,
        pitch: f64,
        redirected: bool,
        full_roof: impl FnOnce() -> bool,
    ) -> Self {
        match process.pattern {
            Infill::Rectilinear | Infill::Aligned if redirected => Self::Forecast,
            Infill::Rectilinear | Infill::Aligned => Self::Known,
            p if p.turning() => Self::Known,
            Infill::Plane(_) => Self::Spiral,
            p if crossed::supported(p) && full_roof() => {
                if p == Infill::Grid && !redirected {
                    Self::Grid {
                        angle: process.angle,
                        pitch,
                        density: process.density,
                    }
                } else {
                    Self::Crossed
                }
            }
            p if p.sample_strokes() => Self::Forecast,
            _ => Self::Printed,
        }
    }

    pub(in crate::toolpath) fn forecast(self) -> bool {
        matches!(
            self,
            Self::Forecast | Self::Spiral | Self::Crossed | Self::Grid { .. }
        )
    }
}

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
    source: SupportRows,
) -> Option<f64> {
    // A solid roof has no residual pocket. Clip each family of rows
    // independently, before the support loop trims the outer ends.
    if matches!(source, SupportRows::Crossed | SupportRows::Grid { .. }) {
        let mut expanded = inset(fill, -overlap);
        clean_offset(&mut expanded);
        if let Some(mut anchors) = Anchors::clip(&expanded, &Region::empty(), lower, spacing) {
            if let SupportRows::Grid {
                angle,
                pitch,
                density,
            } = source
            {
                anchors.diagonals(spacing, angle, pitch, density);
            }
            return anchors.normal();
        }
    }
    let rows: MultiLineString = lower
        .iter()
        .filter(|m| m.role == Role::Sparse && m.extrude)
        .map(|m| LineString::from(vec![m.from, m.to]))
        .collect();
    if rows.0.is_empty() {
        return None;
    }
    let strokes = if !source.forecast() {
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
        let margin = if source != SupportRows::Spiral {
            spacing - overlap
        } else {
            spacing
        };
        inset(fill, margin).clip(&rows, false)
    };
    stroke_normal(plan, &strokes, spacing + overlap)
}

fn stroke_normal<'a>(
    plan: impl Iterator<Item = &'a Polygon>,
    strokes: &MultiLineString,
    margin: f64,
) -> Option<f64> {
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
            -margin,
        );
        clean_offset(&mut outer);
        for (i, ring) in outer
            .iter()
            .map(|p| p.exterior())
            .chain(poly.interiors())
            .enumerate()
        {
            sample_ring(ring, i == 0, |p| {
                let row = tree.nearest_neighbor(&p.into())?;
                let angle = row.dy().atan2(row.dx()).to_degrees();
                angles.push(angle.rem_euclid(180.));
                Some(())
            })?;
        }
    }
    dominant_normal(angles)
}

fn sample_ring(
    ring: &LineString,
    exterior: bool,
    mut visit: impl FnMut(Point2) -> Option<()>,
) -> Option<()> {
    let n = ring.0.len() - 1;
    // Sample the open contour from the rightmost vertex,
    // omitting the implicit closing edge.
    let first = (0..n).max_by(|&a, &b| {
        ring.0[a].x.total_cmp(&ring.0[b].x).then_with(|| {
            let y = ring.0[a].y.total_cmp(&ring.0[b].y);
            if exterior { y } else { y.reverse() }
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
            visit(p)?;
        }
    }
    Some(())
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
        if step > 0. {
            for points in [&mut self.low, &mut self.high] {
                let [x, y] = *points.last().unwrap();
                points.push([x + 0.5 * step, y]);
            }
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

// A rotated pocket has the same two crossings per scan as an
// axis-aligned rectangle. Keep its actual corners in the bridge frame.
fn rectangle(ring: &LineString) -> Option<Polygon> {
    if let Some(bounds) = crate::walls::box_bounds(ring) {
        return Some(bounds.to_polygon());
    }
    let mut ring = ring.clone();
    crate::dimensions::clean_ring(&mut ring);
    crate::walls::rectangular_ring(&ring)?;
    Some(Polygon::new(ring, vec![]))
}

fn residual(rect: &Polygon, origin: f64, frame: &Frame, tree: &RTree<Line>, bead: &Bead) -> Region {
    let edges = rect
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
    source: SupportRows,
) {
    let areas: Vec<_> = plan
        .iter()
        .filter_map(|area| {
            let pockets: Vec<_> = area
                .interiors()
                .iter()
                .filter_map(rectangle)
                .filter(|r| core.contains(r))
                .collect();
            (!pockets.is_empty()).then_some((area, pockets))
        })
        .collect();
    let sample = source.forecast();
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
    if source != SupportRows::Known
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
            source,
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
        let reach = rectangle(area.exterior())
            .and_then(|poly| poly.exterior().lines().next())
            .map_or(sin.abs() + cos.abs(), |l| {
                let [x, y] = frame.project([l.dx(), l.dy()]);
                (x.abs() + y.abs()) / x.hypot(y)
            });
        let origin = area
            .exterior()
            .0
            .iter()
            .map(|&p| frame.project(p.into())[0])
            .fold(f64::INFINITY, f64::min)
            - (bead.spacing + overlap) * reach;
        for rect in pockets {
            openings.extend(residual(&rect, origin, &frame, &tree, &bead));
            additions.push(rect);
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

mod crossed;
use crossed::Anchors;

pub(crate) struct PaintedBridge {
    pub wings: Region,
    pub landing: Region,
    pub angle: f64,
}

fn sample_painted(pattern: Infill) -> bool {
    pattern.periodic_surface()
        || pattern.honeycomb()
        || pattern.zag()
        || crossed::supported(pattern)
        || pattern == Infill::Line
}

impl super::super::Paths {
    // PrintObject::bridge_over_infill scans across the physical layer.
    // The widened island can reach the sparse frame when both 0.3-spacing
    // anchor margins together span the remaining wall gap.
    pub(crate) fn land_painted(
        &mut self,
        layer: &Band,
        lower: &Band,
        lower_frame: Option<&Band>,
        island: &Band,
        frame: &Band,
        p: super::Process,
    ) -> Result<Option<PaintedBridge>, String> {
        let surface = self.surface;
        let s = &island.section;
        let f = &frame.section;
        let base = &lower.section;
        if p.walls != 1
            || p.density == 0
            || p.density == 100
            || !matches!(p.pattern, Infill::Rectilinear | Infill::Aligned)
                && !sample_painted(p.pattern)
            || surface.bridge.second
            || self.rotations.internal_fallback.is_some()
            || !matches!(self.combination, super::super::combine::Stage::Off)
            || [layer, island].iter().any(|b| {
                b.extra_solid
                    || b.shells.is_some()
                    || b.local_insert.is_some()
                    || self
                        .local_fill
                        .measure_locally(b.index, surface.min_sparse_area)
            })
            || !s.below_threshold(surface, false)
            || base.below_threshold(surface, false)
        {
            return Ok(None);
        }
        let ([center], [rim], [support], [body]) = (
            s.fill.0.as_slice(),
            f.fill.0.as_slice(),
            base.fill.0.as_slice(),
            layer.section.fill.0.as_slice(),
        ) else {
            return Ok(None);
        };
        let [hole] = rim.interiors() else {
            return Ok(None);
        };
        if [center, support, body].iter().any(|poly| {
            !poly.interiors().is_empty() || crate::walls::box_bounds(poly.exterior()).is_none()
        }) || crate::walls::box_bounds(hole).is_none()
            || crate::walls::box_bounds(rim.exterior()) != crate::walls::box_bounds(body.exterior())
            || !support.contains(center)
        {
            return Ok(None);
        }
        let overlap = surface.overlap;
        let source = s.expand(&s.fill, overlap, None);
        let mut round = surface;
        round.bridge.thick = true;
        let nozzle = s.options.nozzle;
        let spacing = round
            .bridge_bead(true, nozzle, nozzle, island.thickness)
            .spacing;
        let reach = 1.6 * spacing + f.overlap_pitch * overlap / 100.;
        if !inset(&source, -reach).contains(hole) {
            return Ok(None);
        }
        let expanded = base.expand(&base.fill, overlap, None);
        let plan = super::select(
            base,
            &base.fill,
            &expanded,
            &s.fill,
            island,
            surface,
            &self.clearance,
        );
        if !s.fill.difference(&plan).0.is_empty() {
            return Ok(None);
        }
        // The lower frame may consist entirely of walls or solid fill.
        // Clip the extension to the same 1.5-spacing reach used when
        // selecting a bridge over the actual sparse regions.
        let mut rows = expanded;
        let mut available = f.expand(&f.fill, overlap, None);
        if let Some(other) = lower_frame {
            let mut deep = inset(&rows, -1.5 * spacing);
            let section = &other.section;
            if !section.fill.0.is_empty() && !section.below_threshold(surface, false) {
                let pocket = section.expand(&section.fill, overlap, None);
                deep = deep.union(&inset(&pocket, -1.5 * spacing));
                rows.to_mut().0.extend(pocket.into_owned().0);
            }
            available = std::borrow::Cow::Owned(available.intersection(&deep));
        }
        // Only a lower row crossing the interior of the frame can stop
        // a scan beyond the island. Rows under the intervening walls
        // would otherwise cut diagonal bridge ends short.
        let anchors = inset(&available, spacing);
        let mut landed = source.as_ref().clone();
        let Some(angle) =
            self.land_insert(layer, p, &source, &rows, &mut landed, Some(&anchors))?
        else {
            return Ok(None);
        };
        let landed = landed.intersection(available.as_ref());
        let wings = f.fill.intersection(&landed);
        if wings.0.is_empty() {
            return Ok(None);
        }
        // Shorten the support stroke by half its width at both ends.
        // Leave the centerline just inside the clipping mask.
        let pitch = surface.internal_width.map_or(layer.section.pitch, |width| {
            crate::job::bead_pitch(width, layer.thickness)
        });
        let width = pitch - layer.section.overlap_pitch * overlap / 100.;
        let landing = inset(&wings, (0.5 * width - 2. * EPS).max(0.))
            .difference(&inset(&layer.section.fill, pitch));
        Ok(Some(PaintedBridge {
            wings,
            landing,
            angle,
        }))
    }

    /// Extend a partial insert across the open side of a straight sparse
    /// region. Sample the uncut lower paths before the landing loop consumes
    /// their ends. Use the actual rows, including their phase and local clips.
    pub(in crate::toolpath) fn land_insert(
        &mut self,
        layer: &Band,
        p: super::Process,
        target: &Region,
        expanded: &Region,
        plan: &mut Region,
        anchor_mask: Option<&Region>,
    ) -> Result<Option<f64>, String> {
        let sample = sample_painted(p.pattern) && anchor_mask.is_some();
        if !sample && !matches!(p.pattern, Infill::Rectilinear | Infill::Aligned)
            || p.density == 0
            || self.local_fill.redirects_rows(layer.index)
            || self.surface.bridge.angle != 0.
            || self.surface.multiline != 1
        {
            return Ok(None);
        }
        let mut target = target.clone();
        super::super::discard_roundoff(&mut target);
        clean_offset(&mut target);
        let ([body], [span]) = (layer.section.fill.0.as_slice(), target.0.as_slice()) else {
            return Ok(None);
        };
        let mut missed = target.difference(plan);
        super::super::discard_roundoff(&mut missed);
        if !body.interiors().is_empty()
            || !span.interiors().is_empty()
            || body.exterior().0.len() != 5
            || span.exterior().0.len() > 10
            || !missed.0.is_empty()
        {
            return Ok(None);
        }
        let start = self.moves.len();
        let saved = (self.last, self.remaining);
        // A zigzag skin is split and shifted after bridge selection.
        let forecast = if matches!(p.pattern, Infill::CrossZag | Infill::LockedZag) {
            super::Process {
                pattern: Infill::Rectilinear,
                ..p
            }
        } else {
            p
        };
        self.local_pass(
            layer,
            forecast,
            expanded,
            super::super::combine::Depth::single(layer),
            super::super::SparsePass::Forecast,
        )?;
        (self.last, self.remaining) = saved;
        let angle = self
            .rotations
            .sparse
            .get(layer.index)
            .copied()
            .unwrap_or_else(|| {
                if p.pattern == Infill::Aligned {
                    p.angle
                } else {
                    p.angle
                        + self
                            .surface
                            .contour
                            .rotation(layer.index + self.raft_layers)
                }
            })
            + 90.;
        let mut round = self.surface;
        round.bridge.thick = true;
        let nozzle = layer.section.options.nozzle;
        let bead = round.bridge_bead(true, nozzle, nozzle, layer.thickness);
        let step = bead.spacing;
        // Clip the lower rows to both materials. The angle of the full
        // bridge comes from these lines, before reserving any support.
        let anchors = if let Some(mask) = anchor_mask
            && crossed::supported(p.pattern)
        {
            Anchors::clip(&target, mask, &self.moves[start..], step)
        } else {
            None
        };
        let angle = if let Some(anchors) = &anchors {
            anchors.normal().unwrap_or(angle)
        } else if sample && let Some(mask) = anchor_mask {
            let mut vote = mask.clone();
            vote.0.extend(inset(&target, step).0);
            let rows: MultiLineString = self.moves[start..]
                .iter()
                .filter(|m| m.role == Role::Sparse && m.extrude)
                .map(|m| LineString::from(vec![m.from, m.to]))
                .collect();
            let strokes = vote.clip(&rows, false);
            stroke_normal(target.iter(), &strokes, step).unwrap_or(angle)
        } else {
            angle
        };
        let (sin, cos) = angle.to_radians().sin_cos();
        let frame = Frame { sin, cos };
        let project =
            |l: Line| Line::new(frame.project(l.start.into()), frame.project(l.end.into()));
        let tree = if let Some(anchors) = anchors {
            self.moves.truncate(start);
            RTree::bulk_load(anchors.frame.into_iter().map(project).collect())
        } else {
            RTree::bulk_load(
                self.moves
                    .drain(start..)
                    .filter(|m| m.role == Role::Sparse && m.extrude)
                    .map(|m| Line::new(frame.project(m.from), frame.project(m.to)))
                    .collect(),
            )
        };
        if tree.size() == 0 && !sample {
            return Ok(None);
        }
        let patch = layer.section.expand(&target, self.surface.overlap, None);
        let mut scan = inset(&patch, -step);
        super::super::discard_roundoff(&mut scan);
        clean_offset(&mut scan);
        let [poly] = scan.0.as_slice() else {
            return Ok(None);
        };
        let edges = poly.exterior().lines().map(project).collect::<Vec<_>>();
        let walls = body.exterior().lines().map(project).collect::<Vec<_>>();
        let min = edges
            .iter()
            .map(|l| l.start.x)
            .fold(f64::INFINITY, f64::min);
        let max = edges
            .iter()
            .map(|l| l.start.x)
            .fold(f64::NEG_INFINITY, f64::max);
        let count = ((max - min) / step).ceil() as usize;
        if count > 100_000 {
            return Ok(None);
        }
        let mut strips = Vec::<Strip>::new();
        let mut spans = Vec::<(f64, f64)>::new();
        let mut parts = vec![];
        let mut work = 2_000_000usize;
        let mut cuts = Vec::new();
        for i in 0..count {
            let x = min + (i as f64 + 0.5) * step;
            let Some(left) = work.checked_sub(edges.len()) else {
                return Ok(None);
            };
            work = left;
            cuts.clear();
            cuts.extend(edges.iter().filter_map(|edge| height(edge, x)));
            cuts.sort_unstable_by(f64::total_cmp);
            if !cuts.len().is_multiple_of(2) {
                return Ok(None);
            }
            // A scan across an open ledge can meet both arms. Join
            // only sub-row notches from wall overlap, then find the
            // sparse supports on both sides of each material span.
            spans.clear();
            for pair in cuts.chunks_exact(2) {
                if let Some((_, end)) = spans.last_mut()
                    && pair[0] - *end <= step
                {
                    *end = pair[1];
                } else {
                    spans.push((pair[0], pair[1]));
                }
            }
            let mut boundary = walls.iter().filter_map(|edge| height(edge, x));
            let (Some(u), Some(v)) = (boundary.next(), boundary.next()) else {
                continue;
            };
            if spans.len() != strips.len() {
                for strip in &mut strips {
                    strip.finish(&frame, step, &mut parts);
                }
                strips.resize_with(spans.len(), Strip::default);
            }
            for (strip, &(low, high)) in strips.iter_mut().zip(&spans) {
                let mut lo = u.min(v).min(low);
                let mut hi = u.max(v).max(high);
                let bounds = AABB::from_corners(geo::Point::new(x, lo), geo::Point::new(x, hi));
                for line in tree.locate_in_envelope_intersecting(&bounds) {
                    if work == 0 {
                        return Ok(None);
                    }
                    work -= 1;
                    if let Some(y) = height(line, x) {
                        if let Some(mask) = anchor_mask
                            && !mask.contains(&geo::Point(frame.restore(x, y)))
                        {
                            continue;
                        }
                        if y < low {
                            lo = lo.max(y);
                        } else if y > high {
                            hi = hi.min(y);
                        }
                    }
                }
                strip.push(x, lo - bead.width, hi + bead.width, step);
            }
        }
        // Orca closes a strip at the last sampled center if the scan
        // runs out of rows. Only an earlier break adds half a step.
        for strip in &mut strips {
            strip.finish(&frame, 0., &mut parts);
        }
        if !parts.is_empty() {
            let mut landing = if parts.len() == 1 {
                MultiPolygon(parts)
            } else {
                geo::algorithm::bool_ops::unary_union(&parts)
            };
            for d in [0.75 * step, -1.75 * step, step] {
                landing = inset(&landing, d);
                clean_offset(&mut landing);
            }
            *plan = plan.union(&landing.intersection(&layer.section.fill));
            clean_offset(plan);
        }
        Ok(Some(angle))
    }
}
