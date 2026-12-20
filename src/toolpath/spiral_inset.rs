//! Spiral Inset connects nested offsets, independently of the perimeter generator.
//! Keep widths on vertices until the order (and thus the direction of ramps) is known.
use super::{
    EPS, INVALID, LIMIT, Order, Paths, Point2, Region, Role, Track, WallSettings, length, mix,
    walls,
};
use geo::{
    Area, BoundingRect, Centroid, Contains, Line, LineString, MultiPolygon, Point, Polygon, Rect,
};

mod radial;
mod rim;

pub(super) struct Solid<'a> {
    pub nozzle: f64,
    pub bores: &'a super::corners::Bores<'a>,
    pub overlap: f64,
}

type Stroke = Vec<(Point2, f64)>;

struct Ring {
    outline: Polygon,
    widths: Vec<f64>,
    area: f64,
    entry: Option<usize>,
}

impl Ring {
    fn new(track: Track) -> Self {
        let outline = Polygon::new(LineString::from(track.points), vec![]);
        let area = outline.signed_area();
        Self {
            outline,
            widths: track.widths,
            area,
            entry: None,
        }
    }
    fn at(&self, i: usize) -> Point2 {
        self.outline.exterior().0[i % self.widths.len()].into()
    }
    fn turn(&self, i: usize) -> (f64, f64) {
        let [a, b, c] = [
            self.at(i + self.widths.len() - 1),
            self.at(i),
            self.at(i + 1),
        ];
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let (u, v) = (c[0] - b[0], c[1] - b[1]);
        ((x * v - y * u), x * u + y * v)
    }
    // Prefer a convex right angle, then the widest corner short of a straight line.
    fn corner(&self) -> usize {
        let (mut right, mut wide) = (None, (1., 0));
        let mut tolerance = 0.08716;
        for i in 0..self.widths.len() {
            let (cross, dot) = self.turn(i);
            if cross * self.area <= 0. {
                continue;
            }
            let cos = -dot / cross.hypot(dot);
            if cos.abs() < tolerance {
                tolerance = cos.abs();
                right = Some(i);
            }
            if cos > -0.99985 && cos < wide.0 {
                wide = (cos, i);
            }
        }
        right.unwrap_or(wide.1)
    }
    fn open(&self, start: usize, gap: f64) -> Stroke {
        let (cross, dot) = self.turn(start);
        let turn = cross.abs().atan2(dot).to_degrees();
        let mut cut = if turn > 45. && turn < 120. {
            gap * cross.hypot(dot) / cross.abs()
        } else {
            gap
        };
        let n = self.widths.len();
        let mut points: Stroke = (start..=start + n)
            .map(|i| (self.at(i), self.widths[i % n]))
            .collect();
        while points.len() > 1 {
            let (b, v) = points.pop().unwrap();
            let &(a, w) = points.last().unwrap();
            let len = length(a, b);
            if len > cut + EPS {
                let t = 1. - cut / len;
                points.push((mix(a, b, t), w + t * (v - w)));
                break;
            }
            cut -= len;
            if cut <= EPS {
                break;
            }
        }
        points
    }
}

// Order by actual containment. A hole grows with each offset, so insertion
// order alone would print its rings in the opposite order to the exterior.
fn nested(rings: &[Ring]) -> Vec<usize> {
    let n = rings.len();
    let mut order: Vec<_> = (0..n).collect();
    order.sort_by(|&a, &b| rings[b].area.abs().total_cmp(&rings[a].area.abs()));
    let mut children = vec![Vec::new(); n + 1];
    for (i, &id) in order.iter().enumerate() {
        let p = Point::from(rings[id].at(0));
        let parent = order[..i]
            .iter()
            .rev()
            .copied()
            .find(|&j| rings[j].outline.contains(&p))
            .unwrap_or(n);
        children[parent].push(id);
    }
    let mut stack = children.pop().unwrap();
    stack.reverse();
    order.clear();
    while let Some(id) = stack.pop() {
        order.push(id);
        stack.extend(children[id].iter().rev());
    }
    order
}

#[derive(Default)]
struct Laps {
    rings: Vec<Ring>,
    open: Vec<Stroke>,
    points: usize,
}

// Full rings use two opposing beads. The centre either splits between
// the last pair or gets its own extrusion.
fn beads(
    span: f64,
    pitch: f64,
    width: f64,
    nozzle: f64,
    limit: usize,
) -> Result<(usize, Option<f64>), String> {
    let add = (0.85 * nozzle / width).clamp(0.01, 0.99);
    let split = (2. * add - 1.).clamp(0.01, 0.99);
    let pairs = (span / (2. * pitch)).floor() as usize;
    if pairs > limit / 4 {
        return Err(LIMIT.into());
    }
    let residual = span / pitch - 2. * pairs as f64;
    let core = (residual >= add && residual < 1. + split).then_some(residual * pitch);
    Ok((pairs + usize::from(residual >= 1. + split), core))
}

// A dot with diameter d has the area of a circular stroke of radius
// d/8. Retain alternating vertices if the removed triangle is shallow.
fn dot(center: geo::Coord, diameter: f64, correction: f64) -> Track {
    let radius = diameter / 8.;
    if radius * 0.5 <= 0.025 {
        return super::corners::maximum_bead(center, diameter, correction);
    }
    let points = (0..6)
        .map(|i| {
            let (sin, cos) = (i as f64 * std::f64::consts::FRAC_PI_3).sin_cos();
            [center.x + radius * cos, center.y + radius * sin]
        })
        .collect();
    Track::uniform(points, diameter + correction)
}

impl Laps {
    fn add(&mut self, track: Track, limit: usize) -> Result<(), String> {
        self.points += track.points.len();
        if self.points > limit {
            return Err(LIMIT.into());
        }
        if track.closed() && track.widths.len() >= 3 {
            self.rings.push(Ring::new(track));
        } else if let Some(&last) = track.widths.last() {
            self.open.push(
                track
                    .points
                    .into_iter()
                    .zip(track.widths.into_iter().chain([last]))
                    .collect(),
            );
        }
        Ok(())
    }

    // Opposite sides of a rectangle share a single bead count. The last
    // pair absorbs the remainder, unless the medial axis takes an odd bead.
    fn rectangle(
        &mut self,
        rect: Rect,
        pitch: f64,
        width: f64,
        nozzle: f64,
        limit: usize,
    ) -> Result<(), String> {
        let span = rect.width().min(rect.height());
        let (count, core) = beads(span, pitch, width, nozzle, limit)?;
        let correction = width - pitch;
        for i in 0..count {
            let offset = i as f64 * pitch;
            let spacing = if i + 1 == count && core.is_none() {
                span * 0.5 - offset
            } else {
                pitch
            };
            let inset = offset + spacing * 0.5;
            let (x, y) = (rect.min().x + inset, rect.min().y + inset);
            let (u, v) = (rect.max().x - inset, rect.max().y - inset);
            self.add(
                Track::uniform(
                    vec![[u, y], [x, y], [x, v], [u, v], [u, y]],
                    spacing + correction,
                ),
                limit,
            )?;
        }
        if let Some(spacing) = core {
            let c = rect.center();
            let dx = (rect.width() - span) * 0.5;
            let dy = (rect.height() - span) * 0.5;

            let points = if dx + dy < EPS {
                // Approximate a dot with an open hexagon of the same volume.
                let r = spacing / 8.;
                (0..6)
                    .map(|i| {
                        let a = i as f64 * std::f64::consts::FRAC_PI_3;
                        [c.x + r * a.cos(), c.y + r * a.sin()]
                    })
                    .collect()
            } else {
                vec![[c.x + dx, c.y + dy], [c.x - dx, c.y - dy]]
            };
            self.add(Track::uniform(points, spacing + correction), limit)?;
        }
        Ok(())
    }

    // A single closed lap fits around the maximum of a clipped
    // corner. Start on its taper so the half-pitch cut leaves a full
    // right angle and the two ends lie on the same side of the pocket.
    fn corner_lap(
        &mut self,
        poly: &Polygon,
        pitch: f64,
        width: f64,
        opts: &Solid,
        limit: usize,
    ) -> Result<bool, String> {
        let Some(pocket) = opts.bores.pocket(poly) else {
            return Ok(false);
        };
        let spacing = pocket.radius + 0.5 * pitch;
        if spacing < 0.85 * opts.nozzle - (width - pitch) || spacing > 1.35 * pitch {
            return Ok(false);
        }
        // The first offset used nominal pitch. Move the centerline
        // by the difference in bead radii to preserve the outer edge.
        let vertices = &poly.exterior().0;
        let at = |i: usize| vertices[(pocket.corner + 5 - i) % 5];
        let mut adjusted = [at(0); 5];
        let offset = 0.5 * (spacing - pitch);
        for (i, point) in adjusted.iter_mut().enumerate() {
            let prev = at((i + 4) % 5) - at(i);
            let next = at((i + 1) % 5) - at(i);
            let a = prev.x.hypot(prev.y);
            let b = next.x.hypot(next.y);
            if a.min(b) <= 2. * offset.abs() + EPS {
                return Ok(false);
            }
            // The component of u + v normal to either edge is sin(angle).
            // Preserve obtuse shoulders and reject a collapsed edge.
            let (u, v) = (prev / a, next / b);
            let sine = (u.x * v.y - u.y * v.x).abs();
            if sine < EPS {
                return Ok(false);
            }
            let shift = (u + v) * (offset / sine);
            if shift.x.hypot(shift.y) >= a.min(b) * 0.5 {
                return Ok(false);
            }
            *point = at(i) + shift;
        }
        let [corner, start, first, last, end] = adjusted;
        let arm = first - start;
        let entry = start + arm * (0.25 * spacing / arm.x.hypot(arm.y)).min(0.5);
        let points = [entry, first, last, end, corner, start, entry];
        self.add(
            Track::uniform(points.map(Into::into).to_vec(), spacing + width - pitch),
            limit,
        )?;
        self.rings.last_mut().unwrap().entry = Some(0);
        Ok(true)
    }

    fn adaptive(
        &mut self,
        region: &Region,
        pitch: f64,
        width: f64,
        nozzle: f64,
        limit: usize,
    ) -> Result<(), String> {
        let settings = WallSettings {
            generator: walls::Generator::Arachne,
            nozzle,
            ..Default::default()
        };
        // Wall planning measures the outer bead from its physical edge.
        let mut material = walls::inset(region, -width * 0.5);
        while let Some(rect) = material.bounding_rect() {
            let loops = (rect.width().min(rect.height()) / (2. * pitch) + 1.).clamp(1., 64.) as u8;
            let plan = walls::plan(
                &material,
                None,
                walls::Spacing {
                    width,
                    wall: pitch,
                    solid: pitch,
                },
                loops,
                settings,
                None,
                false,
            )?;
            for mut track in plan.walls.into_iter().flatten().chain(plan.gaps) {
                if track.closed() {
                    track.reverse();
                }
                self.add(track, limit)?;
            }
            if loops < 64 || plan.fill.unsigned_area() >= material.unsigned_area() {
                break;
            }
            material = plan.fill;
        }
        Ok(())
    }

    fn constant(
        &mut self,
        mut region: Region,
        step: f64,
        pitch: f64,
        width: f64,
        limit: usize,
    ) -> Result<(), String> {
        while !region.0.is_empty() {
            for poly in &region {
                for ring in std::iter::once(poly.exterior()).chain(poly.interiors()) {
                    let mut points: Vec<Point2> = ring.0.iter().map(|p| (*p).into()).collect();
                    if let Some(rect) = walls::box_bounds(ring) {
                        let c = rect.max();
                        let start = ring.0.iter().position(|&p| p == c).unwrap();
                        points.pop();
                        points.rotate_left(start);
                        points.push(c.into());
                    }
                    self.add(Track::uniform(points, width), limit)?;
                }
            }
            let inner = walls::inset(&region, step + pitch * 0.5);
            let mut next = walls::inset(&inner, -pitch * 0.5);
            crate::dimensions::clean_offset(&mut next);
            if next.unsigned_area() >= region.unsigned_area() {
                return Err(INVALID.into());
            }
            region = next;
        }
        Ok(())
    }
}

fn nearest(path: &Stroke, p: Point2) -> (f64, bool) {
    let a = length(path[0].0, p);
    let b = length(path.last().unwrap().0, p);
    (a.min(b), b < a)
}

impl Laps {
    fn join(self, area: &Region, step: f64, constant: bool, outward: bool) -> Vec<Stroke> {
        use geo::IsConvex;
        let convex = matches!(area.0.as_slice(), [p] if p.interiors().is_empty() && p.exterior().is_convex());
        let rings = &self.rings;
        let mut spirals = Vec::new();
        let mut path = Stroke::new();
        let mut previous: Option<&Ring> = None;
        let finish = |path: &mut Stroke, ring: &Ring| {
            let &(end, width) = path.last().unwrap();
            if constant
                && let Some(center) = ring.outline.centroid()
                && length(end, center.into()) <= 2. * step
                && ring.outline.contains(&center)
                && area.contains(&Line::new(end, center.into()))
                && !walls::inset(&MultiPolygon(vec![ring.outline.clone()]), step * 0.5)
                    .0
                    .is_empty()
            {
                path.push((center.into(), width));
            }
            std::mem::take(path)
        };
        for (i, id) in nested(rings).into_iter().enumerate() {
            let ring = &rings[id];
            let mut start = None;
            if let Some(last) = previous {
                let end = path.last().unwrap().0;
                let next = (0..ring.widths.len())
                    .min_by(|&a, &b| length(end, ring.at(a)).total_cmp(&length(end, ring.at(b))))
                    .unwrap();
                let p = ring.at(next);
                if length(end, p) <= 4. * step
                    && last.outline.contains(&Point::from(p))
                    && (convex || area.contains(&Line::new(end, p)))
                {
                    start = Some(next);
                } else {
                    spirals.push(finish(&mut path, last));
                    previous = None;
                }
            }
            let lap = ring.open(
                start.or(ring.entry).unwrap_or_else(|| ring.corner()),
                if i + 1 == rings.len() {
                    step * 0.5
                } else {
                    step
                },
            );
            if lap.len() > 1 {
                path.extend(lap);
                previous = Some(ring);
            }
        }
        if let Some(last) = previous {
            spirals.push(finish(&mut path, last));
        }
        if spirals.is_empty() {
            return self.open;
        }
        // Medial strokes always need a travel. Print them beside the centre
        // of the closest spiral, even when several islands share a surface.
        let mut groups = vec![vec![]; spirals.len()];
        for stroke in self.open {
            let dist = |i: usize| nearest(&stroke, spirals[i].last().unwrap().0).0;
            let idx = (0..spirals.len())
                .min_by(|&a, &b| dist(a).total_cmp(&dist(b)))
                .unwrap();
            groups[idx].push(stroke);
        }
        let mut result = vec![];
        for (spiral, mut strokes) in spirals.into_iter().zip(groups) {
            let mut p = spiral.last().unwrap().0;
            result.push(spiral);
            while !strokes.is_empty() {
                let (i, (_, flip)) = strokes
                    .iter()
                    .map(|s| nearest(s, p))
                    .enumerate()
                    .min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0))
                    .unwrap();
                let mut stroke = strokes.swap_remove(i);
                if flip {
                    stroke.reverse();
                }
                p = stroke.last().unwrap().0;
                result.push(stroke);
            }
        }
        if outward {
            result.reverse();
            for s in &mut result {
                s.reverse();
            }
        }
        result
    }
}

impl Paths {
    pub(super) fn spiral_inset(
        &mut self,
        area: &Region,
        pitch: f64,
        step: f64,
        role: Role,
        solid: Option<Solid>,
    ) -> Result<(), String> {
        let width = self.nominal;
        let outward = match role {
            Role::Top => self.surface.top.order,
            Role::Bottom => self.surface.bottom.order,
            _ => Order::Default,
        } != Order::Inward;
        // The fill boundary is already expanded by the configured wall overlap.
        let mut centers = walls::inset(area, 0.5 * pitch);
        crate::dimensions::clean_offset(&mut centers);
        for poly in centers {
            let mut laps = Laps::default();
            if let Some(ref options) = solid {
                let diameter = options.nozzle;
                if poly.interiors().is_empty()
                    && let Some(rect) = walls::box_bounds(poly.exterior())
                {
                    let half = pitch * 0.5;
                    laps.rectangle(
                        Rect::new(
                            (rect.min().x - half, rect.min().y - half),
                            (rect.max().x + half, rect.max().y + half),
                        ),
                        pitch,
                        width,
                        diameter,
                        self.remaining,
                    )?;
                } else if !laps.corner_lap(&poly, pitch, width, options, self.remaining)?
                    && !laps.rim(&poly, pitch, width, options, self.remaining)?
                    && !laps.radial(&poly, pitch, width, diameter, self.remaining)?
                {
                    laps.adaptive(
                        &MultiPolygon(vec![poly]),
                        pitch,
                        width,
                        diameter,
                        self.remaining,
                    )?;
                }
            } else {
                laps.constant(MultiPolygon(vec![poly]), step, pitch, width, self.remaining)?;
            }
            for mut stroke in laps.join(area, step, solid.is_none(), outward) {
                // Support extrusion paths are reversible. Enter at the closer end.
                if role == Role::SupportInterface && nearest(&stroke, self.last).1 {
                    stroke.reverse();
                }
                let track = if solid.is_some() {
                    let Some(track) = walls::solid_track(&stroke) else {
                        continue;
                    };
                    track
                } else {
                    Track::uniform(stroke.into_iter().map(|(p, _)| p).collect(), width)
                };
                self.push(track.points[0], Role::Travel)?;
                let first = self.moves.len();
                for (i, &w) in track.widths.iter().enumerate() {
                    let to = track.points[i + 1];
                    // A straight run into the new lap does not need a stop
                    // at the split vertex unless the flow changes there.
                    if track.widths.get(i + 1) == Some(&w) {
                        let next = track.points[i + 2];
                        let a = self.last;
                        let cross =
                            (to[0] - a[0]) * (next[1] - a[1]) - (to[1] - a[1]) * (next[0] - a[0]);
                        if cross.abs() <= super::EXPORT_STEP * length(a, next)
                            && length(a, next) > length(a, to).max(length(to, next))
                        {
                            continue;
                        }
                    }
                    self.nominal = w;
                    self.push(to, role)?;
                }
                self.nominal = width;
                if let Some(m) = self.moves.get_mut(first) {
                    m.starts_path = true;
                }
            }
        }
        Ok(())
    }
}
