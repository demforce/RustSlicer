//! Geometry between slice contours and the shared preview/export move list.
use crate::{
    job::{Infill, Move, Process, Role},
    medial::skeleton,
    medial::{Track, length, mix},
    slice::Point2,
    surface::{GapTarget, Ironing, Order, Pattern, Surface},
    walls::{self, Sequence, WallSettings},
};
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, Contains, Intersects, IsConvex, LineString,
    MultiPolygon, Polygon,
};
use std::{borrow::Cow, rc::Rc};

pub(crate) mod adaptive;
pub(crate) mod adhesion;
mod anchors;
pub(crate) mod combine;
mod corners;
mod counterbore;
pub(crate) mod curl;
mod detour;
pub(crate) use detour::WipeRoutes;
mod extra;
mod frame;
pub(crate) mod internal;
mod islands;
mod lightning;
mod narrow;
pub(crate) mod octree;
pub(crate) mod origins;
mod periodic;
mod plane;
mod seam_moves;
pub(crate) mod seams;
mod shells;
pub(crate) mod smoothing;
pub(crate) mod supports;
mod tops;
mod twister;
pub(crate) mod vase;

type Region = MultiPolygon<f64>;
use crate::slicing::INVALID;
pub(crate) const LIMIT: &str = "Troppi movimenti per questa versione.";
const EPS: f64 = 1e-6;
const EXPORT_STEP: f64 = 0.001;

// Successive boolean operations quantize the same boundary against
// different bounds. Drop sub-micron strips before wall overlap can
// inflate them into short solid strokes.
fn discard_roundoff(region: &mut Region) {
    region.0.retain(|piece| {
        piece
            .bounding_rect()
            .is_some_and(|bounds| piece.unsigned_area() > EPS * bounds.width().max(bounds.height()))
    });
}

// A variable-width solid can leave unfilled slivers alongside a taper,
// or cover the entire gap with a single wide bead. Buffer each group of
// equal widths once, keeping the common uniform raster on a single pass.
fn solid_footprint(moves: &[Move], role: Role) -> Region {
    let mut groups = std::collections::BTreeMap::<u64, Vec<LineString>>::new();
    for m in moves.iter().filter(|m| m.role == role) {
        groups
            .entry(m.width.to_bits())
            .or_default()
            .push(LineString::from(vec![m.from, m.to]));
    }
    let mut buffers = groups
        .into_iter()
        .map(|(bits, lines)| geo::MultiLineString(lines).buffer(f64::from_bits(bits) * 0.5));
    if buffers.len() <= 1 {
        return buffers.next().unwrap_or_else(|| MultiPolygon(vec![]));
    }
    geo::algorithm::bool_ops::unary_union(&buffers.collect::<Vec<_>>())
}

pub(crate) struct Geometry {
    counterbores: Option<counterbore::Plan>,
    pub material: Region,
    pub before_foot: Option<Region>,
}

pub(crate) struct Section {
    physical: Option<Rc<Section>>,
    plan: (f64, u8, Option<f64>),
    spans: Vec<counterbore::Span>,
    pub rings: Vec<Vec<Point2>>,
    material: Region,
    before_foot: Option<Region>,
    pitch: f64,
    overlap_pitch: f64,
    pub reduced: bool,
    ledge: bool,
    layout: Option<islands::Layout>,
    paired: std::cell::OnceCell<Vec<bool>>,
    nominal_tangent: Option<(usize, Point2)>,
    guide: std::cell::OnceCell<Rc<detour::Guide>>,
    // Share the interior sparse area only when unpartitioned. Exposed
    // ends can use a different overlap even on the same section.
    sparse_area: std::cell::OnceCell<Region>,
    // One contracted region per source polygon. Rotations and cubic
    // phase change the rows but leave their clipping contours intact.
    sparse_contours: std::cell::OnceCell<Vec<anchors::Contour>>,
    walls: Vec<Vec<Track>>,
    gaps: Vec<Track>,
    options: WallSettings,
    fill: Region,
    junction: Option<Box<Polygon>>,
}

// Offset a rectangular fill boundary directly, clamping each edge to
// the corresponding wall. Nonrectangular and multi-island cases fall
// back to polygon clipping below.
fn expanded_box(fill: &Region, material: &Region, d: f64) -> Option<Region> {
    let ([inner], [outer]) = (fill.0.as_slice(), material.0.as_slice()) else {
        return None;
    };
    let adjust = |r: &LineString, boundary: &LineString, d: f64| {
        let inset = walls::box_bounds(r)?;
        let wall = walls::box_bounds(boundary)?;
        let mut result = r.clone();
        let delta = |x: f64, min: f64, lo: f64, hi: f64| {
            if x == min {
                if d > 0. {
                    (x - d).max(lo)
                } else {
                    (x - d).min(lo)
                }
            } else if d > 0. {
                (x + d).min(hi)
            } else {
                (x + d).max(hi)
            }
        };
        for p in &mut result.0 {
            p.x = delta(p.x, inset.min().x, wall.min().x, wall.max().x);
            p.y = delta(p.y, inset.min().y, wall.min().y, wall.max().y);
        }
        Some(result)
    };
    let exterior = adjust(inner.exterior(), outer.exterior(), d)?;
    let holes = match (inner.interiors(), outer.interiors()) {
        ([], []) => vec![],
        ([a], [b]) => vec![adjust(a, b, -d)?],
        _ => return None,
    };
    Some(MultiPolygon(vec![Polygon::new(exterior, holes)]))
}

// Detect entire narrow, parallel-sided islands before expanding into the
// walls. Concentric tracks replace a succession of very short raster turns.
// The arm detector can also supply just the rectangular part of a mixed shape.
fn narrow_tracks(
    poly: &Polygon,
    pitch: f64,
    width: f64,
    height: f64,
    raster_angle: Option<f64>,
    chord_trim: f64,
) -> Option<Vec<Track>> {
    let mut basis = None;
    let rect = if let Some(rect) = walls::box_bounds(poly.exterior()) {
        rect
    } else {
        // An oblique rectangular strip left behind a bridge has the same
        // width budget as an axis-aligned one. Fit it in its own frame.
        let mut outer = Cow::Borrowed(poly.exterior());
        if (6..=16).contains(&outer.0.len()) {
            crate::dimensions::clean_ring(outer.to_mut());
        }
        let &[a, b, c, d, _] = outer.0.as_slice() else {
            return None;
        };
        let x = b - a;
        let y = d - a;
        let (w, h) = (x.x.hypot(x.y), y.x.hypot(y.y));
        if !poly.interiors().is_empty()
            || w.min(h) < EPS
            || (x.x * y.x + x.y * y.y).abs() > 1e-5 * w.min(h)
            || length((b + y).into(), c.into()) > 1e-5
        {
            return None;
        }
        basis = Some((a, x / w, y / h));
        geo::Rect::new((0., 0.), (w, h))
    };
    let lo = rect.min();
    let hi = rect.max();
    let span = match poly.interiors() {
        [] => rect.width().min(rect.height()),
        [hole] => {
            let inner = walls::box_bounds(hole)?;
            let gap = inner.min().x - lo.x;
            if [
                inner.min().y - lo.y,
                hi.x - inner.max().x,
                hi.y - inner.max().y,
            ]
            .iter()
            .any(|side| (side - gap).abs() > 1e-5)
            {
                return None;
            }
            gap
        }
        _ => return None,
    };
    // For non-linear patterns Orca tests whether a one-pitch erosion
    // leaves a core. On a rectangular strip or uniform frame this is
    // exactly a two-pitch width test, independent of direction.
    if span < pitch * 0.5 || raster_angle.is_none() && span > 2. * pitch {
        return None;
    }
    let frame = !poly.interiors().is_empty();
    let short_rows = span > 4. * pitch;
    if short_rows {
        let angle = raster_angle?;
        // A succession of at least five short parallel strokes can vibrate
        // even on strips wide enough to survive a two-pitch opening.
        let local = basis.map_or(angle.to_radians(), |(_, x, _)| {
            angle.to_radians() - x.y.atan2(x.x)
        });
        let (sin, cos) = local.sin_cos();
        // Longest possible chord and total span perpendicular to the rows.
        let along = (rect.width() / cos.abs()).min(rect.height() / sin.abs());
        let across = rect.width() * sin.abs() + rect.height() * cos.abs();
        // A compact island with room for fewer than five passes
        // still needs fitted loops when all its strokes are short.
        if frame || along - chord_trim >= 4. || across < 5. * pitch && along >= 5. * pitch {
            return None;
        }
    }
    // A single centre bead can absorb less excess than a pair.
    let mut count = (span / pitch).round().max(1.) as usize;
    if short_rows && count == 5 && rect.width().max(rect.height()) < 5. * pitch {
        // There is no useful central line. Distribute its width between
        // the two inner branches, preserving the outer pitch.
        count = 4;
    } else if short_rows && count % 2 == 1 {
        let residual = span / pitch - count as f64;
        if residual < -0.25 {
            count -= 1;
        } else if residual > 0.35 {
            count += 1;
        }
    }
    let step = if short_rows {
        pitch
    } else {
        span / count as f64
    };
    let mut tracks = Vec::new();
    let loops = if frame { count } else { count / 2 };
    for i in 0..loops {
        // Preserve the outer pitch and absorb the residual at the core.
        let spacing = if !frame && count == 2 * (i + 1) {
            (span - 2. * i as f64 * step) * 0.5
        } else {
            step
        };
        let inset = step * i as f64 + spacing * 0.5;
        let (x, y) = (lo.x + inset, lo.y + inset);
        let (u, v) = (hi.x - inset, hi.y - inset);
        tracks.push(Track::uniform(
            vec![[x, y], [u, y], [u, v], [x, v], [x, y]],
            width + spacing - pitch,
        ));
    }
    if !frame && count % 2 == 1 {
        let spacing = span - 2. * step * loops as f64;
        let inset = if short_rows {
            span * 0.5
        } else {
            step * loops as f64
        };
        let (a, b) = if rect.width() >= rect.height() {
            (
                [lo.x + inset, rect.center().y],
                [hi.x - inset, rect.center().y],
            )
        } else {
            (
                [rect.center().x, lo.y + inset],
                [rect.center().x, hi.y - inset],
            )
        };
        if length(a, b) > EPS {
            tracks.push(Track::uniform(vec![a, b], width + spacing - pitch));
        }
    }
    if tracks.is_empty() || tracks.iter().any(|t| t.widths[0] + EPS < height) {
        return None;
    }
    if let Some((origin, x, y)) = basis {
        for p in tracks.iter_mut().flat_map(|t| &mut t.points) {
            *p = (origin + x * p[0] + y * p[1]).into();
        }
    }
    if short_rows {
        tracks.reverse();
    }
    Some(tracks)
}

impl Section {
    // Arachne reverses a hole that shares its island with just one
    // external outline. Count all tracks (including open ribs and inner
    // walls) before travel ordering or deferral of unsupported sections.
    fn paired_island(&self, path: &Track) -> bool {
        if self.options.generator != walls::Generator::Arachne {
            return false;
        }
        let island = |t: &Track| {
            self.layout
                .as_ref()
                .map_or(0, |layout| layout.island(&self.material, t.points[0]))
        };
        let paired = self.paired.get_or_init(|| {
            let mut counts = vec![(0usize, false, false); self.material.0.len().max(1)];
            for (depth, paths) in self.walls.iter().enumerate() {
                for t in paths {
                    let (total, outline, hole) = &mut counts[island(t)];
                    *total += 1;
                    if depth == 0 && t.closed() {
                        let bore = t.is_hole();
                        *outline |= !bore;
                        *hole |= bore;
                    }
                }
            }
            counts.into_iter().map(|n| n == (2, true, true)).collect()
        });
        paired[island(path)]
    }

    fn reverse_at_seam(&self, path: &Track, hole: bool) -> bool {
        self.options.clockwise ^ (hole && self.paired_island(path))
    }

    fn bridge_reach(&self, nominal: f64) -> f64 {
        let shell = 0.5 * self.options.outer_width.unwrap_or(nominal)
            + self.pitch * self.walls.len() as f64;
        shell * std::f64::consts::SQRT_2
    }

    pub(crate) fn body(&self) -> &Region {
        &self.material
    }
    fn support_outline(&self) -> &Region {
        self.physical.as_deref().unwrap_or(self).outline()
    }
    fn outline(&self) -> &Region {
        self.before_foot.as_ref().unwrap_or(&self.material)
    }
    // A concealed travel must stay inside the section and its two
    // neighbours along its full length. Endpoint tests miss through holes.
    pub fn mark_internal(&self, moves: &mut [Move], below: &Self, above: &Self) {
        for m in moves.iter_mut().filter(|m| !m.extrude) {
            let line = geo::Line::new(m.from, m.to);
            m.internal_travel = self.material.contains(&line)
                && [below, above]
                    .iter()
                    .all(|other| std::ptr::eq(self, *other) || other.material.contains(&line));
        }
    }
    pub fn retained_points(&self) -> usize {
        use geo::CoordsIter;
        self.rings.iter().map(Vec::len).sum::<usize>()
            + self.material.coords_count()
            + self
                .before_foot
                .as_ref()
                .map_or(0, CoordsIter::coords_count)
            + self.fill.coords_count()
            + self
                .spans
                .iter()
                .map(|s| s.area.coords_count())
                .sum::<usize>()
            + self.junction.as_deref().map_or(0, CoordsIter::coords_count)
            + self
                .walls
                .iter()
                .flatten()
                .chain(&self.gaps)
                .map(|t| t.points.len())
                .sum::<usize>()
    }

    // A solid strip beside a bridge may overlap a wall only on the
    // edges that reach it. Offsetting the whole strip and subtracting
    // the bridge leaves two tabs that inflate the raster pitch.
    fn expanded_strips(&self, strips: &Region, overlap: f64) -> Option<Region> {
        let bounds = |p: &Polygon| {
            if !p.interiors().is_empty() {
                return None;
            }
            walls::box_bounds(p.exterior())
        };
        let ([fill], [model]) = (self.fill.0.as_slice(), self.material.0.as_slice()) else {
            return None;
        };
        let fill = bounds(fill)?;
        let model = bounds(model)?;
        let distance = self.overlap_pitch * overlap / 100.;
        let mut result = Vec::with_capacity(strips.0.len());
        for strip in strips {
            let rect = bounds(strip)?;
            let mut min = rect.min();
            let mut max = rect.max();
            if min.x <= fill.min().x + EPS {
                min.x = (min.x - distance).max(model.min().x);
            }
            if min.y <= fill.min().y + EPS {
                min.y = (min.y - distance).max(model.min().y);
            }
            if max.x >= fill.max().x - EPS {
                max.x = (max.x + distance).min(model.max().x);
            }
            if max.y >= fill.max().y - EPS {
                max.y = (max.y + distance).min(model.max().y);
            }
            result.push(geo::Rect::new(min, max).to_polygon());
        }
        Some(MultiPolygon(result))
    }

    // Grow only into the perimeter band. Preserve boundaries between
    // adjacent sparse and solid regions, and clip to the original material.
    fn expand<'a>(
        &self,
        region: &'a Region,
        overlap: f64,
        extra: Option<&extra::Extra>,
    ) -> Cow<'a, Region> {
        if overlap <= 0. || region.0.is_empty() {
            return Cow::Borrowed(region);
        }
        let distance = self.overlap_pitch * overlap / 100.;
        if std::ptr::eq(region, &self.fill)
            && let Some(rect) = expanded_box(region, &self.material, distance)
        {
            return Cow::Owned(rect);
        }
        let mut grown = walls::inset(region, -distance).intersection(&self.material);
        if !std::ptr::eq(region, &self.fill) {
            grown = grown.difference(&self.fill.difference(region));
        }
        // The extra paths occupy part of the overlap, too. Removing
        // just their share of self.fill leaves tabs at the strip ends.
        if let Some(plan) = extra {
            grown = grown.difference(&plan.claimed);
        }
        Cow::Owned(grown)
    }
    pub fn matches(&self, rings: &[Vec<Point2>], geometry: Option<&Geometry>) -> bool {
        // A stepped bore needs its normal wall plan again immediately
        // above the transition, even if the raw rings have not changed.
        if !self.spans.is_empty() {
            return false;
        }
        match geometry {
            Some(g) => g.material == self.material && g.before_foot == self.before_foot,
            None => self.rings == rings,
        }
    }

    pub fn geometry(
        material: Region,
        width: f64,
        pitch: f64,
        options: WallSettings,
        correction: crate::dimensions::Correction,
    ) -> Result<Geometry, String> {
        let external = options.outer_width.unwrap_or(width);
        let (material, before_foot) = correction.apply(material, 2. * external + pitch - width)?;
        Ok(Geometry {
            counterbores: None,
            material,
            before_foot,
        })
    }

    #[cfg(test)]
    pub fn test_section(
        rings: Vec<Vec<Point2>>,
        width: f64,
        pitch: f64,
        loops: u8,
        options: WallSettings,
    ) -> Result<Self, String> {
        let material = crate::slicing::Slicing::default().material(&rings)?;
        let geometry = Self::geometry(material, width, pitch, options, Default::default())?;
        Self::new(rings, width, pitch, loops, options, None, geometry)
    }

    pub fn new(
        rings: Vec<Vec<Point2>>,
        width: f64,
        pitch: f64,
        loops: u8,
        options: WallSettings,
        solid_width: Option<f64>,
        geometry: Geometry,
    ) -> Result<Self, String> {
        let Geometry {
            counterbores,
            material,
            before_foot,
        } = geometry;
        let wall_area = counterbores.as_ref().map_or(&material, |plan| &plan.walls);
        let walls::Plan {
            mut walls,
            gaps,
            fill,
            junction,
            reduced,
        } = walls::plan(wall_area, width, pitch, loops, options)?;
        // Arachne measures overlap against the innermost wall. Classic
        // places fill between that wall and the first solid line.
        let wall_width = if loops == 1 {
            options.outer_width
        } else {
            options.inner_width
        }
        .unwrap_or(width);
        let reference = match options.generator {
            walls::Generator::Arachne => wall_width,
            walls::Generator::Classic => 0.5 * (wall_width + solid_width.unwrap_or(width)),
        };
        let nominal_tangent = if !reduced && loops == 1 && counterbores.is_none() {
            corners::refine_tangent(&material, &mut walls, options, wall_width, width - pitch)
        } else {
            None
        };
        Ok(Self {
            physical: None,
            plan: (width, loops, solid_width),
            nominal_tangent,
            paired: Default::default(),
            spans: counterbores.map_or_else(Vec::new, |plan| plan.spans),
            rings,
            overlap_pitch: pitch + (reference - width),
            options,
            gaps,
            reduced,
            pitch,
            ledge: false,
            layout: islands::Layout::new(&material),
            guide: Default::default(),
            sparse_area: Default::default(),
            sparse_contours: Default::default(),
            material,
            before_foot,
            walls,
            fill,
            junction,
        })
    }
}

pub(crate) struct Band {
    pub extra_solid: bool,
    pub index: usize,
    pub top: f64,
    pub thickness: f64,
    pub section: Rc<Section>,
}

impl Band {
    pub(crate) fn partition(&self, material: Region) -> Result<Band, String> {
        let section = if material == self.section.material {
            Rc::clone(&self.section)
        } else {
            let s = &self.section;
            let (width, loops, solid) = s.plan;
            let count = if material.0.is_empty() { 0 } else { loops };
            let mut section = Section::new(
                vec![],
                width,
                s.pitch,
                count,
                s.options,
                solid,
                Geometry {
                    material,
                    before_foot: None,
                    counterbores: None,
                },
            )?;
            section.physical = Some(Rc::clone(s));
            Rc::new(section)
        };
        Ok(Self {
            section,
            index: self.index,
            top: self.top,
            thickness: self.thickness,
            extra_solid: self.extra_solid,
        })
    }
}

#[derive(Default)]
struct WallMasks<'a> {
    limits: Option<&'a crate::bridge::WallSupport>,
    texture: Option<&'a crate::fuzzy::Texture>,
    reverse_holes: bool,
    paired_hole: bool,
}

pub(crate) struct Paths {
    pub resonance: bool,
    pub fan_threshold: Option<u8>,
    pub vase: bool,
    pub seams: seams::Plan,
    pub frames: origins::Frames,
    pub adaptive: Option<adaptive::Field>,
    pub lightning: Vec<geo::MultiLineString>,
    pub octrees: octree::Forest,
    pub smoothing: smoothing::Smoothing,
    pub combination: combine::Stage,
    pub rotations: crate::rotation::Schedule,
    pub supported_bottom: bool,
    pub tour: islands::Tour,
    pub routes: anchors::Cache,
    pub solid_density: f64,
    pub raft_layers: usize,
    pub raft_lift: f64,
    pub last: Point2,
    pub nominal: f64,
    pub sparse_pitch: f64,
    pub surface: Surface,
    pub clearance: internal::Clearance,
    pub sparse_below: Option<internal::Below>,
    pub second: Vec<(Role, Region, f64)>,
    pub remaining: usize,
    pub moves: Vec<Move>,
}
enum Solid<'a> {
    Face(Role),
    Interior {
        depth: combine::Depth,
        fill_start: usize,
        next_seam: Option<&'a Band>,
    },
}

enum RasterLayout<'a> {
    Sparse(&'a Band),
    Centered,
    FittedBore,
    SolidSupport,
}

impl Paths {
    pub fn charge(&mut self, count: usize) -> Result<(), String> {
        self.remaining = self.remaining.checked_sub(count).ok_or(LIMIT)?;
        Ok(())
    }
    fn push(&mut self, to: Point2, role: Role) -> Result<(), String> {
        // Suppress submicron buffer fragments before calculating
        // extrusion for the next move at a support or sparse anchor.
        let min_step = if matches!(
            role,
            Role::Gap
                | Role::Sparse
                | Role::Support
                | Role::SupportInterface
                | Role::SupportIroning
        ) {
            EXPORT_STEP
        } else {
            EPS
        };
        if (to[0] - self.last[0]).abs() < min_step && (to[1] - self.last[1]).abs() < min_step {
            return Ok(());
        }
        self.charge(1)?;
        self.moves.push(Move {
            width: if role == Role::Travel {
                0.
            } else {
                self.nominal
            },
            seam: false,
            scarf: None,
            spiral: None,
            contour: [0.; 2],
            small_perimeter: false,
            extra_height: 0.,
            overhang: 0,
            bridge_edge: false,
            partial_support: false,
            curled_speed: 0,
            from: self.last,
            to,
            role,
            extrude: role != Role::Travel,
            internal_travel: false,
            filament: 0,
            starts_path: false,
            material_right: false,
        });
        self.last = to;
        Ok(())
    }

    fn tracks(
        &mut self,
        mut pending: Vec<&Track>,
        role: Role,
        current: &Band,
        depth: usize,
        below: Option<&Region>,
        masks: WallMasks,
    ) -> Result<(), String> {
        // The narrowest gap skeletons can contain entire branches below
        // XY export precision. Discard these before planning a travel.
        if role == Role::Gap {
            pending.retain(|t| {
                t.points[1..].iter().any(|p| {
                    (p[0] - t.points[0][0]).abs() >= EXPORT_STEP
                        || (p[1] - t.points[0][1]).abs() >= EXPORT_STEP
                })
            });
        }
        let index = current.index + self.raft_layers;
        let opts = current.section.options;
        let reverse = opts.overhang_reverse && index % 2 == 1 && role != Role::Gap;
        let unconditional =
            opts.reverse_threshold.value == 0. || !self.surface.external.detect_walls;
        let threshold_mask = if reverse && !unconditional {
            let width = if depth == 0 {
                opts.outer_width
            } else {
                opts.inner_width
            }
            .unwrap_or(self.nominal);
            let d = opts.reverse_threshold.resolve(width) - 0.5 * width;
            below
                .filter(|lower| !std::ptr::eq(*lower, &current.section.material))
                .map(|lower| {
                    if d.abs() < EPS {
                        Cow::Borrowed(lower)
                    } else {
                        Cow::Owned(lower.buffer(d))
                    }
                })
        } else {
            None
        };
        let section = &current.section;
        let center = section
            .layout
            .as_ref()
            .and_then(|layout| layout.seam_target);
        while !pending.is_empty() {
            let (i, seam, _) = pending
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let planned = if role == Role::Gap || !t.closed() {
                        None
                    } else if self.vase {
                        Some(seams::project(t, self.last))
                    } else {
                        self.seams.lookup(current, depth, t, self.last)
                    };
                    let start = planned.unwrap_or_else(|| {
                        let j = walls::seam(t, self.last, center, index, opts);
                        let start = seams::Start::vertex(t, j);
                        if depth > 0 && t.closed() && opts.staggered_inner_seams {
                            start.advance(t, t.widths[j])
                        } else {
                            start
                        }
                    });
                    (i, start, length(start.point, self.last))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .unwrap();
            let mut path = pending.swap_remove(i).clone();
            let pinned = role != Role::Gap && self.seams.pinned(depth, &path);
            let mut start = seam.insert(&mut path);
            let closed = path.closed();
            if closed
                && !pinned
                && opts.seam != walls::Seam::Random
                && let Some(limits) = masks.limits
            {
                start = limits.supported_seam(&path, start);
            }
            let mut material_right = false;
            let small = closed
                && role != Role::Gap
                && opts.small_perimeter_threshold > 0.
                && path.length() <= std::f64::consts::TAU * opts.small_perimeter_threshold;

            let reverse_stack = reverse
                && current.index > 0
                && (masks.reverse_holes
                    || masks
                        .texture
                        .is_some_and(|texture| texture.reverse_stack(&path)));
            if let Some(texture) = masks.texture {
                // Pick the seam on the designed contour, never on a random
                // indentation. Keep its nearest sample after resampling.
                let seam = path.points[start];
                texture.apply(&mut path, depth, self.remaining)?;
                if closed {
                    start = (0..path.widths.len())
                        .min_by(|&i, &j| {
                            length(path.points[i], seam).total_cmp(&length(path.points[j], seam))
                        })
                        .unwrap();
                }
            }
            if closed {
                path.points.pop();
                path.points.rotate_left(start);
                path.points.push(path.points[0]);
                path.widths.rotate_left(start);
                let gap = opts.nozzle * opts.seam_gap / 100.;
                let scarf = opts.scarf;
                let slope = index > 0
                    && scarf.applies(&path, role, opts.nozzle, below)
                    && scarf.span(&path) > 2. * gap + 1e-5;
                // Fully unsupported loops contain no normal outer-wall
                // segments, so Orca also reverses those in inner-only mode.
                let alternate = reverse
                    && (!opts.reverse_inner_only
                        || depth > 0
                        || role == Role::Overhang
                        || masks.limits.is_some_and(|support| support.floating(&path)))
                    && (unconditional
                        || reverse_stack
                        || threshold_mask.as_ref().is_some_and(|mask| {
                            !mask.contains(&LineString::from(path.points.clone()))
                        }));
                // Arachne prints a lone bore in the same direction as
                // its companion outline. The material side still flips
                // for inward wipes, regardless of winding or alternation.
                material_right = opts.clockwise ^ alternate ^ masks.paired_hole;
                if material_right {
                    path.reverse();
                }
                // On multi-wall bores, keep the aligned seam at the same
                // corner but restart on a straight tangent when possible.
                // A short fillet chord can send a wipe back over the gap.
                if !slope
                    && !pinned
                    && role == Role::OuterWall
                    && section.walls.len() > 1
                    && opts.seam == walls::Seam::Aligned
                    && path.widths.len() >= 3
                    && length(path.points[0], path.points[1]) < path.widths[0]
                    && path.is_hole() != material_right
                {
                    // The visible side can start several chords before
                    // the tangent. Stay within one bead of the chosen cut.
                    let mut walked = 0.;
                    for (i, pair) in path.points.windows(2).enumerate() {
                        let span = length(pair[0], pair[1]);
                        if span > 2. * path.widths[i] {
                            path.points.pop();
                            path.points.rotate_left(i);
                            path.points.push(path.points[0]);
                            path.widths.rotate_left(i);
                            break;
                        }
                        walked += span;
                        if walked > path.widths[0] {
                            break;
                        }
                    }
                }
                if slope {
                    let mut first = true;
                    scarf.segments(
                        &path,
                        current.thickness,
                        gap,
                        depth > 0,
                        |from, to, width, ramp| {
                            self.push(from, Role::Travel)?;
                            let before = self.moves.len();
                            self.push(to, role)?;
                            if let Some(m) = self.moves.get_mut(before) {
                                m.width = width;
                                m.scarf = ramp;
                                m.small_perimeter = small;
                                m.seam = first;
                                m.material_right = material_right;
                                first = false;
                            }
                            Ok(())
                        },
                    )?;
                    continue;
                }
                walls::trim_end(&mut path, gap);
            } else if start != 0 {
                path.reverse();
            }
            self.push(path.points[0], Role::Travel)?;
            // A travel shorter than EPS is elided. Close an untrimmed
            // loop on the actual start, even if the two computed seam
            // coordinates would round to different G-code positions.
            if path.closed() && self.last != path.points[0] {
                *path.points.last_mut().unwrap() = self.last;
            }
            for (i, (&to, &width)) in path.points[1..].iter().zip(&path.widths).enumerate() {
                let before = self.moves.len();
                self.push(to, role)?;
                if let Some(m) = self.moves.get_mut(before) {
                    m.width = width;
                    m.small_perimeter = small;
                    m.seam = closed && i == 0 && role != Role::Gap;
                    m.material_right = material_right;
                }
            }
        }
        Ok(())
    }

    fn overhang_loops(
        &mut self,
        current: &Band,
        loops: Vec<(usize, &Track)>,
        lower: Option<&Region>,
    ) -> Result<(), String> {
        let opts = current.section.options;
        let bead = self.surface.bridge_bead(
            false,
            opts.nozzle,
            opts.inner_width.unwrap_or(self.nominal),
            current.thickness,
        );
        for (depth, track) in loops {
            let start = self.moves.len();
            self.tracks(
                vec![track],
                Role::Overhang,
                current,
                depth,
                lower,
                WallMasks::default(),
            )?;
            for m in &mut self.moves[start..] {
                if m.extrude {
                    m.width = if opts.generator == walls::Generator::Arachne
                        && !self.surface.external.thick
                    {
                        m.width.max(bead.width)
                    } else {
                        bead.width
                    };
                }
            }
        }
        Ok(())
    }

    fn perimeters<'a>(
        &mut self,
        current: &'a Band,
        below: Option<&Region>,
    ) -> Result<Vec<(usize, &'a Track)>, String> {
        let s = &current.section;
        let start = self.moves.len();
        let mut order: Vec<_> = (0..s.walls.len()).collect();
        match s.options.sequence {
            Sequence::InnerOuter => order.reverse(),
            // The first layer prints inside out. Subsequent sandwich
            // layers leave the immediate neighbour until after the outer
            // wall, so the next wipe cannot assume it has been deposited.
            Sequence::InnerOuterInner if current.index + self.raft_layers == 0 => order.reverse(),
            Sequence::InnerOuterInner if order.len() >= 3 => {
                order.reverse();
                let n = order.len();
                order.swap(n - 1, n - 2);
            }
            _ => {}
        }
        let changed =
            below.filter(|lower| !std::ptr::eq(*lower, &s.material) && **lower != s.material);
        // Texture can make otherwise identical outlines overhang.
        let limits = if s.options.fuzzy.enabled() {
            below
        } else {
            changed
        }
        .filter(|_| self.surface.external.detect_walls)
        .map(|lower| {
            crate::bridge::WallSupport::new(
                lower,
                self.surface,
                s.options.nozzle,
                s.options.inner_width.unwrap_or(self.nominal),
                current.thickness,
                s.options.generator == walls::Generator::Arachne,
                self.fan_threshold,
            )
        });
        let texture = crate::fuzzy::Texture::new(
            s.options,
            current.index + self.raft_layers,
            self.frames.center(),
            current.top - current.thickness * 0.5,
            current.thickness,
            s.options.outer_width.unwrap_or(self.nominal),
            changed,
        );
        let mut unsupported = Vec::new();
        let mut anchored = Vec::new();
        // A wall starts near the preceding wall of its own island, including
        // in nearest-seam mode. Keep holes together across wall depths.
        let mut passes = Vec::new();
        for (pass, &depth) in order.iter().enumerate() {
            for t in &s.walls[depth] {
                if s.options.unsupported_last
                    && let Some(limits) = &limits
                {
                    if limits.floating(t) {
                        unsupported.push((depth, t));
                        continue;
                    }
                    anchored.push(t);
                }
                let rank = s
                    .layout
                    .as_ref()
                    .map_or(0, |layout| self.tour.rank(layout, &s.material, t.points[0]));
                // Single walls print the hole first. With multiple walls,
                // finish the outside stack before starting the bore.
                let side = t.is_hole() != (order.len() == 1);
                passes.push(((rank, side, pass), t));
            }
        }
        // An inner pass may print before the textured bore that triggers
        // reversal. Probe hole-only textures on the same sampling grid
        // without retaining a second layer of dense tracks.
        let mut steep_holes = std::collections::BTreeSet::new();
        if s.options.overhang_reverse
            && (current.index + self.raft_layers) % 2 == 1
            && self.surface.external.detect_walls
            && s.options.reverse_threshold.value > 0.
            && s.options.fuzzy.scope == crate::fuzzy::Scope::Hole
            && let (Some(texture), Some(lower)) = (&texture, below)
        {
            let width = s.options.outer_width.unwrap_or(self.nominal);
            let d = s.options.reverse_threshold.resolve(width) - 0.5 * width;
            let limit = if d.abs() < EPS {
                Cow::Borrowed(lower)
            } else {
                Cow::Owned(lower.buffer(d))
            };
            for &((rank, _, pass), wall) in &passes {
                if order[pass] == 0 && wall.is_hole() && !steep_holes.contains(&rank) {
                    let mut probe = wall.clone();
                    texture.apply(&mut probe, 0, self.remaining)?;
                    if !limit.contains(&LineString::from(probe.points)) {
                        steep_holes.insert(rank);
                    }
                }
            }
        }
        passes.sort_by_key(|&(key, _)| key);
        for island in passes.chunk_by(|a, b| a.0.0 == b.0.0) {
            let pair = island.len() == 2 && s.paired_island(island[0].1);
            for group in island.chunk_by(|a, b| a.0 == b.0) {
                let ((rank, side, pass), _) = group[0];
                let depth = order[pass];
                let role = if depth == 0 {
                    Role::OuterWall
                } else {
                    Role::InnerWall
                };
                self.tracks(
                    group.iter().map(|&(_, t)| t).collect(),
                    role,
                    current,
                    depth,
                    below,
                    WallMasks {
                        limits: limits.as_ref(),
                        texture: texture.as_ref(),
                        paired_hole: pair && group[0].1.is_hole(),
                        reverse_holes: side != (order.len() == 1) && steep_holes.contains(&rank),
                    },
                )?;
            }
        }
        if let Some(limits) = limits {
            let walls = self.moves.split_off(start);
            self.remaining += walls.len();
            for m in walls {
                limits.split(m, |segment| {
                    self.charge(1)?;
                    self.moves.push(segment);
                    Ok(())
                })?;
            }
            if self.fan_threshold.is_some() {
                // Both ends of a wall segment constrain its speed. A
                // nominal or narrower bead reaches zero overlap at the
                // half-nozzle offset where the overhang role begins.
                let walls = &mut self.moves[start..];
                for i in 0..walls.len() {
                    let m = &walls[i];
                    if matches!(m.role, Role::InnerWall | Role::OuterWall)
                        && m.width <= s.options.nozzle + EPS
                        && ((i > 0 && walls[i - 1].role == Role::Overhang)
                            || walls
                                .get(i + 1)
                                .is_some_and(|next| next.role == Role::Overhang))
                    {
                        walls[i].bridge_edge = true;
                    }
                }
            }
        }
        if self.resonance
            && let Some(lower) = below
        {
            let mask = crate::bridge::Mask::new(lower);
            for m in &mut self.moves[start..] {
                if m.role == Role::OuterWall {
                    m.partial_support = mask.partial_support(m);
                }
            }
        }
        if !unsupported.is_empty() {
            unsupported.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
            let leaning = crate::bridge::attached(anchored, &mut unsupported, 1.5 * s.pitch);
            self.overhang_loops(current, leaning, below)?;
        }
        self.tracks(
            s.gaps.iter().collect(),
            Role::Gap,
            current,
            0,
            None,
            WallMasks::default(),
        )?;
        Ok(unsupported)
    }

    fn solid_region(
        &mut self,
        current: &Band,
        region: &Region,
        solid: Solid<'_>,
        base_angle: f64,
        extra: Option<&extra::Extra>,
    ) -> Result<(), String> {
        let (role, depth) = match solid {
            Solid::Face(role) => (role, combine::Depth::single(current)),
            Solid::Interior { depth, .. } => (Role::Solid, depth),
        };
        if self.combination.collecting() || region.0.is_empty() {
            return Ok(());
        }
        let s = &current.section;
        let surface = self.surface;
        let (pattern, density, fixed, override_width) = match role {
            Role::Top => (
                surface.top.pattern,
                surface.top.density,
                surface.top_angle,
                surface.top_width,
            ),
            Role::Bottom => (
                surface.bottom.pattern,
                surface.bottom.density,
                surface.bottom_angle,
                None,
            ),
            _ => (
                surface.internal,
                self.solid_density,
                None,
                surface.internal_width,
            ),
        };
        if density == 0. {
            return Ok(());
        }
        let angle = fixed
            .or_else(|| self.rotations.solid.get(current.index).copied())
            .unwrap_or(
                base_angle
                    + if matches!(pattern, Pattern::Aligned | Pattern::Plane(_)) {
                        0.
                    } else {
                        surface
                            .contour
                            .rotation((current.index + self.raft_layers) / depth.count)
                    },
            );
        let nominal = self.nominal;
        let width = override_width.unwrap_or(nominal);
        let pitch = crate::job::bead_pitch(width, depth.height);
        let partial_top = role == Role::Top && !s.ledge && region != &s.fill;
        let overlap = if partial_top
            || role == Role::Solid
            || role == Role::Bottom && current.index > 0
            || self.vase && role == Role::Top
        {
            surface.overlap
        } else {
            surface.face_overlap
        };
        let start = self.moves.len();
        let bridge = match solid {
            Solid::Interior {
                fill_start,
                next_seam,
                ..
            } if matches!(self.combination, combine::Stage::Off)
                && matches!(&region.0[..], [p] if p.interiors().is_empty()) =>
            {
                narrow::Sweep::new(&self.moves[fill_start..start], Role::Bridge)
                    .map(|sweep| (fill_start, sweep, next_seam))
            }
            _ => None,
        };
        let mut rings_first = false;
        let mut regular = Cow::Borrowed(region);
        let mut partial = None;
        let bores = corners::Bores::new(current);
        if density == 100.
            && role == Role::Solid
            && surface.detect_narrow
            && pattern != Pattern::Concentric
        {
            let mut keep = None;
            let raster_angle = (!matches!(pattern, Pattern::Plane(_))).then_some(angle);
            for (i, polygon) in region.iter().enumerate() {
                let gap = s.options.nozzle * s.options.seam_gap / 100.;
                let mut routed = false;
                let fitted = corners::split(&bores, polygon, width, pitch, depth.height)
                    .or_else(|| {
                        let mut tracks =
                            narrow_tracks(polygon, pitch, width, depth.height, raster_angle, 0.)?;
                        if let Some((index, sweep, next)) = bridge
                            && tracks.iter().all(Track::closed)
                        {
                            routed = true;
                            rings_first = sweep.rings_first(
                                &mut tracks,
                                gap,
                                &self.moves[index + 1..start],
                                self.frames.center(),
                                |from| self.seams.single_entry(next?, from),
                            );
                            if rings_first {
                                self.last = sweep.from;
                            }
                        } else if let [axis, rings @ ..] = tracks.as_mut_slice()
                            && !axis.closed()
                            && !rings.is_empty()
                            && rings.iter().all(Track::closed)
                        {
                            narrow::route_rings(rings, *axis.points.last().unwrap(), gap);
                            routed = true;
                        }
                        Some(tracks)
                    })
                    .or_else(|| narrow::single_strip(polygon, pitch, width, s.options))
                    .or_else(|| {
                        if extra.is_some() || !std::ptr::eq(region, &s.fill) || region.0.len() != 1
                        {
                            return None;
                        }
                        let (tracks, rest) = narrow::split(
                            polygon,
                            raster_angle?,
                            s.overlap_pitch * overlap / 100.,
                            pitch,
                            width,
                            depth.height,
                            s,
                        )?;
                        partial = Some(rest.intersection(&s.material));
                        Some(tracks)
                    });
                if let Some(mut tracks) = fitted {
                    // For a final center line in a contoured roof, the
                    // two short edges define the medial endpoints. The
                    // configured minimum is a pitch, before rounding.
                    if surface.contour.enabled
                        && let [track] = tracks.as_mut_slice()
                        && let [a, b] = track.points.as_mut_slice()
                        && track.widths[0] <= width
                    {
                        let span = track.widths[0] - (width - pitch);
                        let trim = 0.5 * span / length(*a, *b);
                        if trim < 0.5 {
                            (*a, *b) = (mix(*a, *b, trim), mix(*b, *a, trim));
                            let floor = s.options.min_bead_width * s.options.nozzle / 100.;
                            track.widths[0] = span.max(floor) + width - pitch;
                        }
                    }
                    for mut track in tracks {
                        if !routed {
                            walls::trim_end(&mut track, gap);
                        }
                        self.push(track.points[0], Role::Travel)?;
                        let first = self.moves.len();
                        for (&point, w) in track.points[1..].iter().zip(track.widths) {
                            self.nominal = w;
                            self.push(point, role)?;
                        }
                        if let Some(m) = self.moves.get_mut(first) {
                            m.starts_path = true;
                        }
                    }
                    keep.get_or_insert_with(|| region.0[..i].to_vec());
                } else if let Some(others) = &mut keep {
                    others.push(polygon.clone());
                }
            }
            if let Some(others) = keep {
                regular = Cow::Owned(MultiPolygon(others));
            }
        }
        self.nominal = width;
        if !regular.0.is_empty() || partial.is_some() {
            let mut area = if let Some(split) = partial {
                Cow::Owned(split)
            } else if (role == Role::Solid || partial_top)
                && extra.is_none()
                && !std::ptr::eq(&*regular, &s.fill)
                && let Some(strips) = s.expanded_strips(&regular, overlap)
            {
                Cow::Owned(strips)
            } else {
                s.expand(&regular, overlap, extra)
            };
            if s.ledge
                && role == Role::Top
                && pattern == Pattern::MonotonicLine
                && density == 100.
                && (angle / 90. - (angle / 90.).round()).abs() < EPS
            {
                tops::clear_parallel_edges(area.to_mut(), angle, pitch);
            }
            if let Pattern::Plane(curve) = pattern {
                self.plane_fill(
                    current,
                    &area,
                    plane::Fill {
                        curve,
                        role,
                        density,
                        bead: pitch,
                        angle,
                    },
                )?;
            } else if pattern == Pattern::Concentric {
                self.concentric_fill(
                    &area,
                    pitch * 100. / density,
                    role,
                    (density == 100. && s.options.generator == walls::Generator::Arachne)
                        .then_some(depth.height.max(0.85 * s.options.nozzle)),
                )?;
            } else {
                let mut layout = RasterLayout::Centered;
                // Match unpartitioned face rasters to the last perimeter.
                // Keep openings made by other fill roles unchanged.
                if s.options.generator == walls::Generator::Arachne
                    && extra.is_none()
                    && std::ptr::eq(&*regular, &s.fill)
                    && area.iter().any(|poly| !poly.interiors().is_empty())
                {
                    let single = area.0.len() == 1;
                    for poly in &mut area.to_mut().0 {
                        if bores.fit(poly, overlap, 0.)
                            && single
                            && pattern == Pattern::Monotonic
                            && density == 100.
                        {
                            layout = RasterLayout::FittedBore;
                        }
                    }
                }
                self.raster_rows(&area, angle, pitch * 100. / density, role, None, layout)?;
            }
        }
        let fill_gaps = match surface.gap_target {
            GapTarget::Nowhere => false,
            GapTarget::TopBottom => role != Role::Solid,
            GapTarget::Everywhere => true,
        };
        // Preserve intentionally open space on textured surfaces.
        if density == 100. && fill_gaps && s.options.gap_fill {
            let gaps = region.difference(&solid_footprint(&self.moves[start..], role));
            for poly in &gaps {
                if poly.unsigned_area() < width.powi(2) * 0.1 {
                    continue;
                }
                let paths = skeleton(
                    poly,
                    width * 0.17,
                    width * 1.5,
                    depth.height,
                    0.,
                    s.options.filter_out_gap_fill,
                )?;
                self.tracks(
                    paths.iter().collect(),
                    Role::Gap,
                    current,
                    0,
                    None,
                    WallMasks::default(),
                )?;
            }
        }
        depth.mark(&mut self.moves[start..], current.thickness);
        if let Some((index, sweep, _)) = bridge
            && (rings_first || sweep.raster_first(&self.moves[start..]))
        {
            // Keep the solid footprint and depth calculation isolated from
            // the bridge. Only the initial travels change their origins.
            if !rings_first {
                self.moves[start].from = sweep.from;
            }
            self.moves[index].from = self.last;
            self.moves[index..].rotate_left(start - index);
            self.last = sweep.end;
        }
        self.nominal = nominal;
        Ok(())
    }

    // Grow the unsupported underside into the adjoining material to
    // anchor its ends. Return the exact mask claimed before wall overlap,
    // so solid and sparse fill cannot print the same band a second time.
    fn external_bottom(
        &mut self,
        current: &Band,
        exposed: &Region,
        lower: &Region,
        solid: &Region,
        base_angle: f64,
        extra: Option<&extra::Extra>,
    ) -> Result<Region, String> {
        let s = &current.section;
        let available = extra.map_or(&s.fill, |plan| &plan.fill);
        let contacts = (!self.supported_bottom).then(|| crate::bridge::Contacts::new(lower));
        let ext = self.surface.external;
        let nominal = self.nominal;
        let reach = s.bridge_reach(nominal);
        let mut claimed = MultiPolygon(vec![]);
        for island in exposed {
            let mut span = MultiPolygon(vec![island.clone()]);
            // A sub-micron reversal from the shell difference can turn
            // into a full anchor-length spike under a mitered offset.
            crate::dimensions::clean_offset(&mut span);
            // The roof of an enclosed recess grows into its backing
            // by distance. A miter reaches too far into square corners
            // and replaces the solid beads that belong there.
            let enclosed = lower.iter().any(|part| !part.interiors().is_empty())
                && available.iter().any(|part| {
                    part.contains(island) && !part.exterior().intersects(island.exterior())
                });
            let expand = |distance| {
                if enclosed {
                    span.buffer(distance)
                } else {
                    walls::inset(&span, -distance)
                }
            };
            let mut mask = expand(reach).intersection(solid);
            if !std::ptr::eq(solid, available) {
                let sparse_anchor = expand(s.pitch).intersection(available);
                mask = mask.union(&sparse_anchor);
            }
            // Expansion across a gap must not claim an unrelated island.
            mask.0.retain(|component| component.intersects(island));
            if !claimed.0.is_empty() {
                mask = mask.difference(&claimed);
            }
            if mask.0.is_empty() {
                continue;
            }
            crate::dimensions::clean_offset(&mut mask);
            if let Some(contacts) = &contacts {
                // Keep sub-micron slivers along slanted cuts from
                // splitting the wall overlap into disconnected lines.
                let padded;
                let path = if mask
                    .iter()
                    .any(|p| walls::box_bounds(p.exterior()).is_none())
                {
                    padded = walls::inset(&mask, -2. * EPS);
                    &padded
                } else {
                    &mask
                };
                let angle = if ext.angle > 0. && !self.surface.bridge.relative {
                    ext.angle
                } else {
                    contacts.angle(island) + ext.angle
                };
                self.bridge_lines(current, path, Role::Bridge, angle, ext.second, extra)?;
            } else {
                self.solid_region(current, &mask, Solid::Face(Role::Bottom), base_angle, extra)?;
            }
            claimed = if claimed.0.is_empty() {
                mask
            } else {
                claimed.union(&mask)
            };
        }
        // Round-off can leave sub-micron ribbons joining the two pillars
        // along a slanted bridge. Include them in the exclusion mask.
        Ok(walls::inset(&claimed, -2. * EPS))
    }

    fn bridge_lines(
        &mut self,
        current: &Band,
        region: &Region,
        role: Role,
        angle: f64,
        repeat: bool,
        extra: Option<&extra::Extra>,
    ) -> Result<(), String> {
        let s = &current.section;
        let old = self.nominal;
        let internal = role == Role::InternalBridge;
        let bead = self.surface.bridge_bead(
            internal,
            s.options.nozzle,
            self.surface.internal_width.unwrap_or(old),
            current.thickness,
        );
        self.nominal = bead.width;
        let density = if internal {
            self.surface.bridge.density
        } else {
            self.surface.external.density
        };
        let area = if extra.is_none()
            && !std::ptr::eq(region, &s.fill)
            && let Some(strips) = s.expanded_strips(region, self.surface.overlap)
        {
            Cow::Owned(strips)
        } else {
            s.expand(region, self.surface.overlap, extra)
        };
        let fallback = if internal {
            self.rotations.internal_fallback
        } else {
            self.rotations.external_fallback
        };
        let direction = fallback.map_or(angle, |base| {
            let bottom = if internal {
                None
            } else {
                self.surface.bottom_angle
            };
            bottom
                .or_else(|| self.rotations.solid.get(current.index).copied())
                .unwrap_or(
                    base + self
                        .surface
                        .contour
                        .rotation(current.index + self.raft_layers),
                )
        });
        self.raster(&area, direction, bead.spacing * 100. / density, role, None)?;
        if repeat {
            // The second internal pass crosses the previous strands.
            // External bridges retain their direction between the supports.
            self.second.push((
                role,
                region.clone(),
                if internal { angle + 90. } else { angle },
            ));
        }
        self.nominal = old;
        Ok(())
    }

    fn internal_bridge(
        &mut self,
        current: &Band,
        region: &Region,
        auto_angle: Option<f64>,
        extra: Option<&extra::Extra>,
    ) -> Result<(), String> {
        let settings = self.surface.bridge;
        let mut fill = |mask: &Region, angle: f64| {
            self.bridge_lines(
                current,
                mask,
                Role::InternalBridge,
                angle,
                settings.second,
                extra,
            )
        };
        if let Some(angle) = settings.fixed_angle() {
            fill(region, angle)?;
        } else if let Some(angle) = auto_angle {
            fill(region, angle + settings.angle)?;
        } else {
            for poly in region {
                let bounds = poly.bounding_rect().ok_or(INVALID)?;
                let angle = if bounds.width() < bounds.height() {
                    0.
                } else {
                    90.
                };
                fill(&MultiPolygon(vec![poly.clone()]), angle + settings.angle)?;
            }
        }
        Ok(())
    }

    // One dense inset around the sparse core supports the ends of the
    // bridge lines. Remove its band from the following sparse fill.
    fn anchor(
        &mut self,
        current: &Band,
        region: &Region,
        selection: Option<&Region>,
        chain: bool,
    ) -> Result<(Region, Option<Track>), String> {
        let mut pending = None;
        let old = self.nominal;
        let width = self.surface.internal_width.unwrap_or(old);
        let pitch = current.section.pitch + width - old;
        let options = current.section.options;
        // The sparse raster overlaps the perimeter. Center the supporting
        // bead in the remaining band, honoring the minimum printable width.
        let overlap = (current.section.overlap_pitch * self.surface.overlap / 100.).min(pitch);
        let band = pitch - overlap;
        let correction = width - pitch;
        let straight = band.max(options.min_bead_width * options.nozzle / 100.);
        let ring = walls::inset(region, pitch - band * 0.5);
        for polygon in &ring {
            for path in std::iter::once(polygon.exterior()).chain(polygon.interiors()) {
                let mut points = Vec::<Point2>::new();
                self.nominal = straight + correction;
                // Round rectangular corners without cutting across a hole.
                if polygon.interiors().is_empty() && walls::box_bounds(path).is_some() && band > EPS
                {
                    let mut extra_area = 0.;
                    for i in 0..4 {
                        let corner = path.0[i].into();
                        let tangent =
                            |p| mix(corner, p, (0.5 * band / length(corner, p)).min(0.25));
                        let a = tangent(path.0[(i + 3) % 4].into());
                        let b = tangent(path.0[i + 1].into());
                        // Offset a 45-degree bevel on both boundaries of
                        // the band. Its bisector meets the centre track at
                        // tan²(π/8) times the tangent distance on each axis.
                        let inset = (std::f64::consts::SQRT_2 - 1.).powi(2);
                        let tip = mix(corner, mix(a, b, 0.5), 2. * inset);
                        points.extend([a, tip, b]);
                        // At the bevel bisector the two tangencies lie
                        // farther apart. Integrate the linear increase on
                        // both sides into the uniform bead of this ring.
                        let span = 2. * (length(a, b) - length(corner, tip));
                        extra_area +=
                            (span - straight).max(0.) * 0.5 * (length(a, tip) + length(tip, b));
                    }
                    points.push(points[0]);
                    let perimeter: f64 = points.windows(2).map(|p| length(p[0], p[1])).sum();
                    if perimeter > EPS {
                        self.nominal += extra_area / perimeter;
                    }
                } else {
                    points.extend(path.0.iter().copied().map(Point2::from));
                }
                // Clip the existing ring. Closing a new loop around an
                // internal ledge would print a wall across the sparse core.
                if let Some(mask) = selection {
                    let ring = geo::MultiLineString(vec![LineString::from(points)]);
                    for part in mask.clip(&ring, false) {
                        self.anchor_path(part.0.into_iter().map(Point2::from).collect(), options)?;
                    }
                } else if chain
                    && ring.0.len() == 1
                    && polygon.interiors().is_empty()
                    && walls::box_bounds(path).is_some()
                    && band > EPS
                {
                    pending = Some(Track::uniform(points, self.nominal));
                } else {
                    self.anchor_path(points, options)?;
                }
            }
        }
        self.nominal = old;
        let interior = walls::inset(region, pitch);
        let sparse = if let Some(mask) = selection {
            interior.union(&region.difference(mask))
        } else {
            interior
        };
        Ok((sparse, pending))
    }

    // Chain a single bridge support loop with a rectilinear sweep. Compare
    // both orders using the loop's canonical cut, then project its actual
    // start onto the closest edge, as for a non-perimeter extrusion loop.
    fn chain_anchor(
        &mut self,
        start: usize,
        mut ring: Track,
        options: WallSettings,
    ) -> Result<(), String> {
        let old = self.nominal;
        self.nominal = ring.widths[0];
        let stroke = &self.moves[start..];
        let last = self.last;
        let mut insert_before = false;
        if let [travel, rows @ ..] = stroke
            && travel.role == Role::Travel
            && !rows.is_empty()
        {
            let origin = travel.from;
            let entry = travel.to;
            // Use the rightmost vertex on the lowest scan line, independent
            // of the polygon kernel's arbitrary starting index.
            let cut = *ring
                .points
                .iter()
                .min_by(|a, b| a[1].total_cmp(&b[1]).then_with(|| b[0].total_cmp(&a[0])))
                .unwrap();
            let first = length(origin, cut) + length(cut, entry);
            let second = length(origin, entry) + length(last, cut);
            // Preserve the original ordering of disconnected strokes.
            insert_before = first <= second + EPS || rows.iter().any(|m| m.role != Role::Sparse);
            if insert_before {
                self.last = origin;
            }
        }
        seams::cut_nearest(&mut ring, self.last);
        let before = self.moves.len();
        self.emit_anchor(ring, options)?;
        if insert_before {
            self.moves[start].from = self.last;
            let count = self.moves.len() - before;
            self.moves[start..].rotate_right(count);
            self.last = last;
        }
        self.nominal = old;
        Ok(())
    }

    fn anchor_path(&mut self, points: Vec<Point2>, options: WallSettings) -> Result<(), String> {
        if points.len() < 2 {
            return Ok(());
        }
        let mut track = Track::uniform(points, self.nominal);
        if track.closed() {
            // Enter a uniform bridge anchor at the nearest vertex, before
            // trimming the seam. The polygon kernel's first point is arbitrary.
            let n = track.widths.len();
            let distance = |i| length(self.last, track.points[i]);
            let nearest = (0..n)
                .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
                .unwrap();
            track.points[..n].rotate_left(nearest);
            track.points[n] = track.points[0];
        }
        self.emit_anchor(track, options)
    }

    fn emit_anchor(&mut self, mut track: Track, options: WallSettings) -> Result<(), String> {
        walls::trim_end(&mut track, options.nozzle * options.seam_gap / 100.);
        self.push(track.points[0], Role::Travel)?;
        for point in &track.points[1..] {
            self.push(*point, Role::Solid)?;
        }
        Ok(())
    }

    pub fn layer<'a>(
        &mut self,
        current: &Band,
        neighbors: impl Iterator<Item = &'a Band> + Clone,
        n: usize,
        p: Process,
        order: crate::travel::PrintOrder,
        lower_moves: &[Move],
    ) -> Result<(), String> {
        let s = &current.section;
        let Some(layout) = &s.layout else {
            return self.model(current, neighbors, n, p, lower_moves);
        };
        let start = self.moves.len();
        let entry = self.last;
        let positioned = current.index > 0 || self.raft_layers > 0 || start > 0;
        self.tour.plan(layout, order, positioned.then_some(entry));
        self.model(current, neighbors, n, p, lower_moves)?;
        self.regroup(layout, &s.material, start, entry)
    }
    fn model<'a>(
        &mut self,
        current: &Band,
        neighbors: impl Iterator<Item = &'a Band> + Clone,
        n: usize,
        p: Process,
        lower_moves: &[Move],
    ) -> Result<(), String> {
        let s = &current.section;
        let mut unsupported = self.sparse_below.take();
        let second = std::mem::take(&mut self.second);
        let previous = if self.surface.external.detect_walls
            || s.options.fuzzy.enabled()
            || s.options.scarf.enabled() && s.options.scarf.conditional
        {
            neighbors
                .clone()
                .find(|b| b.index + 1 == current.index)
                .map(|b| b.section.support_outline())
        } else {
            None
        };
        let extra = self.extra_perimeters(current, previous, p.walls, current.index + 1 == n)?;
        let fill = extra.as_ref().map_or(&s.fill, |plan| &plan.fill);
        let mut deferred = if self.combination.collecting() {
            Vec::new()
        } else if fill.0.is_empty() || !s.options.infill_first {
            self.emit_extra(extra.as_ref())?;
            self.perimeters(current, previous)?
        } else {
            Vec::new()
        };
        if !self.combination.collecting() && !s.spans.is_empty() {
            self.counterbore_rows(current)?;
        }
        if fill.0.is_empty() {
            return self.overhang_loops(current, deferred, previous);
        }
        let surface = self.surface;
        let rotation = self
            .surface
            .contour
            .rotation(current.index + self.raft_layers);
        let base = surface.solid_angle.unwrap_or(p.angle);
        let next_layer = neighbors.clone().find(|b| b.index == current.index + 1);
        let at_top = neighbors.clone().find(|b| b.index + 1 == n);
        let shells::Masks {
            full,
            above,
            below,
            mut core,
            expanded_top,
            bottom_limit,
        } = shells::plan(
            current,
            neighbors.clone(),
            fill,
            n,
            p,
            surface,
            self.nominal,
        );
        // PerimeterGenerator applies the face overlap even when the first
        // or last shell has zero layers and sparse fill is exposed.
        let open_face = (current.index == 0 || current.index + 1 == n)
            && surface.face_overlap != surface.overlap;
        let sparse_overlap = if open_face {
            surface.face_overlap
        } else {
            surface.overlap
        };
        // Lightning is built on the sparse masks before bridge anchor
        // rings, combination and infill path generation.
        if let combine::Stage::Lightning(mask) = &mut self.combination {
            if !full {
                let region = core.as_ref().unwrap_or(fill);
                *mask = s
                    .expand(region, sparse_overlap, extra.as_ref())
                    .into_owned();
            }
            return Ok(());
        }
        let previous_angle = current
            .index
            .checked_sub(1)
            .and_then(|i| self.rotations.sparse.get(i))
            .copied();
        let mut bridge_angle = match p.pattern {
            _ if p.density == 0 => None,
            Infill::Concentric => None,
            pattern if pattern == Infill::Aligned || pattern.turning() => {
                Some(previous_angle.unwrap_or(p.angle) + 90.)
            }
            pattern if pattern.zag() || matches!(pattern, Infill::Line | Infill::Rectilinear) => {
                let base = previous_angle.map_or(
                    p.angle
                        + if surface.contour.fixed() {
                            90.
                        } else {
                            rotation
                        },
                    |a| a + 90.,
                );
                Some(if pattern.zag() && surface.zag.mirror {
                    -base
                } else {
                    base
                })
            }
            _ => Some(previous_angle.unwrap_or(p.angle)),
        };
        let mut anchor_pockets = |plan: &mut Region, sparse: &Region, rows: &[Move]| {
            if let Some(angle) = &mut bridge_angle {
                internal::anchor_pockets(plan, sparse, rows, angle, surface, current, p.pattern);
            }
        };
        if !full {
            if let Some(internal::Below::Selected { plan, uncombined }) = &mut unsupported
                && !plan.0.is_empty()
            {
                // A bridge can extend into the next sparse region to
                // catch an anchor. Reserve that part before rasterizing.
                let sparse = core.as_ref().unwrap_or(fill);
                anchor_pockets(plan, sparse, uncombined.as_deref().unwrap_or(lower_moves));
                core = Some(sparse.difference(plan));
            }
            for (_, mask, _) in &second {
                core = Some(core.as_ref().unwrap_or(fill).difference(mask));
            }
        } else if p.pattern.sample_strokes()
            && !p.pattern.turning()
            && let Some(internal::Below::Selected { plan, uncombined }) = &mut unsupported
            && !plan.0.is_empty()
        {
            anchor_pockets(
                plan,
                &MultiPolygon(vec![]),
                uncombined.as_deref().unwrap_or(lower_moves),
            );
        }
        let partial = core.as_ref().map(|inside| {
            let mut area = fill.difference(inside);
            discard_roundoff(&mut area);
            crate::dimensions::clean_offset(&mut area);
            if s.ledge {
                // A second boolean pass may leave a hairline at the
                // raised feature. Don't inflate it into a bridge.
                area.0.retain(|p| p.unsigned_area() > EPS);
            }
            area
        });
        let mut bridged = None;
        let solid = if full { Some(fill) } else { partial.as_ref() };
        let mut iron = MultiPolygon(vec![]);
        if let Some(region) = solid {
            let fill_start = self.moves.len();
            // Partition the solid mask. A single-layer membrane gets the
            // bottom treatment, and neither face is printed again as core.
            let mut inside = Cow::Borrowed(region);
            for (role, count, adjacent) in
                [(Role::Bottom, p.bottom, below), (Role::Top, p.top, above)]
            {
                if count == 0 || inside.0.is_empty() || adjacent.is_some_and(|b| Rc::ptr_eq(b, s)) {
                    continue;
                }
                let exposed = if let Some(neighbor) = adjacent {
                    let mut visible = inside.difference(neighbor.outline());
                    // A small overhanging crack on the terminal face is
                    // printed as top skin, rather than a separate bridge.
                    if role == Role::Bottom && above.is_none() && p.top > 0 && !visible.0.is_empty()
                    {
                        let span = s.material.difference(neighbor.outline());
                        let radius = 1.5 * s.options.outer_width.unwrap_or(self.nominal);
                        let large = walls::inset(&walls::inset(&span, radius), -radius);
                        visible.0.retain(|component| component.intersects(&large));
                    }
                    if role == Role::Top
                        && let Some(growth) = &expanded_top
                    {
                        visible = visible.union(&inside.intersection(growth));
                    }
                    Cow::Owned(visible)
                } else {
                    Cow::Borrowed(&*inside)
                };
                if exposed.0.is_empty() {
                    continue;
                }
                if role == Role::Bottom
                    && let Some(lower) = adjacent
                {
                    // A change of region can expose a floor over a different
                    // material. Reserve actual air gaps for bridge generation
                    // and fill the supported remainder after bridge anchors.
                    let support = lower.support_outline();
                    let gap = if lower.physical.is_some() {
                        Cow::Owned(exposed.difference(support))
                    } else {
                        Cow::Borrowed(exposed.as_ref())
                    };
                    if !gap.0.is_empty() {
                        let backing = bottom_limit.map(|border| region.difference(border));
                        let claim = self.external_bottom(
                            current,
                            &gap,
                            support,
                            backing.as_ref().unwrap_or(region),
                            base,
                            extra.as_ref(),
                        )?;
                        if let Some(sparse) = core.as_mut() {
                            *sparse = sparse.difference(&claim);
                        }
                        if lower.physical.is_some() {
                            let rest = exposed.difference(&claim);
                            if !rest.0.is_empty() {
                                self.solid_region(
                                    current,
                                    &rest,
                                    Solid::Face(role),
                                    base,
                                    extra.as_ref(),
                                )?;
                            }
                            inside = Cow::Owned(inside.difference(&claim.union(exposed.as_ref())));
                        } else {
                            inside = Cow::Owned(inside.difference(&claim));
                        }
                        continue;
                    }
                }
                self.solid_region(current, &exposed, Solid::Face(role), base, extra.as_ref())?;
                if surface.ironing != Ironing::Off
                    && (role != Role::Top || surface.top.density > 0.)
                    && (surface.ironing == Ironing::Solid
                        || role == Role::Top
                            && (surface.ironing == Ironing::Top || current.index + 1 == n))
                {
                    iron = iron.union(&*exposed);
                }
                inside = Cow::Owned(if adjacent.is_none() {
                    MultiPolygon(vec![])
                } else {
                    let mut rest = inside.difference(&*exposed);
                    discard_roundoff(&mut rest);
                    crate::dimensions::clean_offset(&mut rest);
                    if s.ledge {
                        rest.0.retain(|p| p.unsigned_area() > EPS);
                    }
                    rest
                });
            }
            // New exposed surfaces have priority. Clip a second pass to
            // the remaining material and never schedule a third pass.
            for (role, mask, angle) in second {
                let overlap = inside.intersection(&mask);
                if !overlap.0.is_empty() {
                    self.bridge_lines(current, &overlap, role, angle, false, extra.as_ref())?;
                    inside = Cow::Owned(inside.difference(&overlap));
                }
            }
            if !inside.0.is_empty()
                && let Some(lower) = unsupported
            {
                let lower = match lower {
                    internal::Below::Selected { plan, .. } => plan,
                    internal::Below::Sparse(sparse) => {
                        let section = below.ok_or(INVALID)?;
                        let expanded = section.expand(&sparse, surface.overlap, None);
                        let mut plan = internal::select(
                            section,
                            &sparse,
                            &expanded,
                            &inside,
                            current,
                            surface,
                            &self.clearance,
                        );
                        // Lower shells may also require space for an internal
                        // bridge. Keep any expansion out of the other fills.
                        if !plan.0.is_empty()
                            && let Some(sparse) = core.as_mut()
                        {
                            anchor_pockets(&mut plan, sparse, lower_moves);
                            let claim = plan.intersection(sparse);
                            if !claim.0.is_empty() {
                                *sparse = sparse.difference(&claim);
                                inside = Cow::Owned(inside.union(&claim));
                            }
                        }
                        plan
                    }
                };
                if lower == *inside {
                    if self.clearance.active() {
                        bridged = Some(inside.as_ref().clone());
                    }
                    self.internal_bridge(current, &inside, bridge_angle, extra.as_ref())?;
                    inside = Cow::Owned(MultiPolygon(vec![]));
                } else {
                    let bridge = inside.intersection(&lower);
                    if !bridge.0.is_empty() {
                        self.internal_bridge(current, &bridge, bridge_angle, extra.as_ref())?;
                        // Subtract the original mask to avoid snapping the
                        // intersection twice. A coincident edge can still
                        // leave a sub-micron strip. Discard it before wall
                        // overlap turns it into extra solid strokes.
                        let mut rest = inside.difference(&lower);
                        discard_roundoff(&mut rest);
                        crate::dimensions::clean_offset(&mut rest);
                        if surface.detect_narrow && expanded_top.is_some() {
                            // Avoid a second raster inside the clearance
                            // between a bridge and its adjoining top face.
                            let minimum = s.options.min_feature_size * s.options.nozzle / 100.;
                            rest.0.retain(|piece| {
                                piece
                                    .bounding_rect()
                                    .is_some_and(|b| b.width().min(b.height()) >= minimum)
                            });
                        }
                        inside = Cow::Owned(rest);
                        bridged = Some(bridge);
                    }
                }
            }
            if p.density == 100
                && let combine::Stage::Collect(mask) = &mut self.combination
            {
                *mask = inside.into_owned();
                return Ok(());
            }
            if !inside.0.is_empty() {
                // Evaluate the next seam from each possible exit only when
                // the current solid is the last operation on this layer.
                let next_seam = if full
                    && fill_start < self.moves.len()
                    && deferred.is_empty()
                    && !s.options.infill_first
                    && surface.ironing == Ironing::Off
                    && let Some(next) = next_layer
                    && next.section.outline() == s.outline()
                {
                    Some(next)
                } else {
                    None
                };
                for (part, depth) in self.combination.split(current, Role::Solid, &inside) {
                    self.solid_region(
                        current,
                        &part,
                        Solid::Interior {
                            depth,
                            fill_start,
                            next_seam,
                        },
                        base,
                        extra.as_ref(),
                    )?;
                    // A lower layer in a combined group may be empty
                    // here. Only iron the material actually deposited.
                    if surface.ironing == Ironing::Solid {
                        iron = iron.union(&*part);
                    }
                }
            }
        }
        if full {
            self.clearance.record(current, None, solid, bridged);
            if self.combination.collecting() {
                return Ok(());
            }
        } else {
            let region = core.as_ref().unwrap_or(fill);
            let expanded = if open_face {
                // Neither the expanded mask nor the contracted contours
                // may alias the interior cache, even with zero overlap.
                Cow::Owned(
                    s.expand(region, sparse_overlap, extra.as_ref())
                        .into_owned(),
                )
            } else if std::ptr::eq(region, &s.fill) && extra.is_none() && surface.overlap > 0. {
                Cow::Borrowed(
                    s.sparse_area
                        .get_or_init(|| s.expand(region, surface.overlap, None).into_owned()),
                )
            } else {
                s.expand(region, surface.overlap, extra.as_ref())
            };
            self.clearance
                .record(current, Some(&expanded), solid, bridged);
            let original_overlap = self.surface.overlap;
            self.surface.overlap = sparse_overlap;
            let surface = self.surface;
            let mut pending = None;
            let anchored = if let Some(next) = next_layer
                && let Some(target) = internal::roof(next, neighbors, n, p, surface)
            {
                let mut plan = internal::select(
                    s,
                    region,
                    &expanded,
                    &target,
                    next,
                    surface,
                    &self.clearance,
                );
                // Across a sloping shell, keep the full depth allowance
                // of a bridge entering an otherwise solid roof. The lower
                // sparse region ends before the bridge reaches the wall.
                let sloped_roof = !plan.0.is_empty()
                    && !Rc::ptr_eq(s, &next.section)
                    && below.is_some_and(|b| !Rc::ptr_eq(b, s) && b.outline() != s.outline())
                    && s.outline() != next.section.outline()
                    && (next.index + p.top >= n
                        || at_top
                            .is_some_and(|last| last.top - next.top + EPS < surface.top.thickness));
                if !next.extra_solid && !sloped_roof && plan != *region {
                    plan = plan.intersection(region);
                    if *region == s.fill
                        && next.section.fill == s.fill
                        && let Some(supported) = self.land_step(current, &plan, p)
                    {
                        plan = supported;
                    }
                }
                let result = if plan.0.is_empty() {
                    None
                } else if (next.extra_solid || sloped_roof)
                    && (plan != *region || *region != s.fill)
                {
                    let selection = current.bridge_anchor(
                        next,
                        &plan,
                        region,
                        surface,
                        extra.as_ref(),
                        p.bottom > 0,
                    );
                    if selection.0.is_empty() {
                        None
                    } else {
                        Some(self.anchor(current, &expanded, Some(&selection), false)?.0)
                    }
                } else if plan == *region {
                    let chain = matches!(p.pattern, Infill::Rectilinear | Infill::Aligned)
                        && surface.multiline == 1
                        && matches!(self.combination, combine::Stage::Off)
                        && s.layout.is_none();
                    let (interior, ring) = self.anchor(current, &expanded, None, chain)?;
                    pending = ring;
                    Some(interior)
                } else {
                    let selection = s.expand(&plan, surface.overlap, extra.as_ref());
                    Some(self.anchor(current, &expanded, Some(&selection), false)?.0)
                };
                // Orca plans bridges before the support loop and before
                // combining sparse layers. Inclined and curved strokes
                // must be sampled before clipping at the loop.
                let sample = p.pattern.sample_strokes();
                let needs_rows =
                    (sample || p.pattern.zag() || !matches!(self.combination, combine::Stage::Off))
                        && p.pattern != Infill::Concentric
                        && plan
                            .iter()
                            .flat_map(|area| area.interiors())
                            .any(|hole| walls::box_bounds(hole).is_some());
                let needs_angle =
                    sample && !p.pattern.turning() && surface.bridge.fixed_angle().is_none();
                let uncombined =
                    if p.density > 0 && !plan.0.is_empty() && (needs_angle || needs_rows) {
                        let start = self.moves.len();
                        let saved = (self.last, self.remaining);
                        // The reference bridge planner uses the base
                        // grid before applying a shift or splitting the skin.
                        let forecast = if p.pattern.zag() {
                            Process {
                                pattern: Infill::Rectilinear,
                                ..p
                            }
                        } else {
                            p
                        };
                        self.sparse_pass(
                            current,
                            forecast,
                            if sample || p.pattern.zag() {
                                &expanded
                            } else {
                                result.as_ref().unwrap_or(&expanded)
                            },
                            combine::Depth::single(current),
                            false,
                        )?;
                        (self.last, self.remaining) = saved;
                        Some(Rc::from(self.moves.split_off(start)))
                    } else {
                        None
                    };
                self.sparse_below = Some(internal::Below::Selected { plan, uncombined });
                result
            } else {
                self.sparse_below = Some(internal::Below::Sparse(region.clone()));
                None
            };
            let sparse = anchored.as_ref().unwrap_or(&expanded);
            if let combine::Stage::Collect(mask) = &mut self.combination {
                *mask = sparse.clone();
                self.surface.overlap = original_overlap;
                return Ok(());
            }
            let start = self.moves.len();
            if p.density > 0 {
                for (part, depth) in self.combination.split(current, Role::Sparse, sparse) {
                    self.sparse_pass(current, p, &part, depth, pending.is_some())?;
                }
            }
            if let Some(ring) = pending {
                self.chain_anchor(start, ring, s.options)?;
            }
            self.surface.overlap = original_overlap;
        }
        if s.options.infill_first {
            self.emit_extra(extra.as_ref())?;
            deferred = self.perimeters(current, previous)?;
        }
        self.overhang_loops(current, deferred, previous)?;
        if !iron.0.is_empty() {
            let solid_angle = surface
                .top_angle
                .or_else(|| self.rotations.solid.get(current.index).copied())
                .unwrap_or(base + rotation);
            let margin = if surface.inset == 0. {
                s.options.nozzle * 0.5
            } else {
                surface.inset
            };
            let trimmed = walls::inset(&s.material, margin);
            // A fully ironed face includes the wall band up to the
            // configured inset. Keep partial faces off sparse cores.
            let region = if surface.contour.enabled
                && surface.ironing == Ironing::Top
                && let Some(upper) = above
            {
                // Use the exposed face up to its inset, without the
                // anchoring strip beneath the next perimeter.
                trimmed.difference(upper.outline())
            } else if iron == *fill || fill.difference(&iron).0.is_empty() {
                trimmed
            } else {
                iron.intersection(&trimmed)
            };
            let old = self.nominal;
            let h = surface.ironing_height(current.thickness, s.options.nozzle);
            self.nominal = s.options.nozzle + h * (1. - std::f64::consts::FRAC_PI_4);
            let angle = surface.angle + if surface.fixed { 0. } else { solid_angle };
            if surface.concentric {
                self.concentric(&region, surface.spacing, Role::Ironing)?;
            } else {
                self.raster(&region, angle, surface.spacing, Role::Ironing, None)?;
            }
            self.nominal = old;
        }
        Ok(())
    }

    fn sparse_pass(
        &mut self,
        current: &Band,
        p: Process,
        sparse: &Region,
        depth: combine::Depth,
        chain: bool,
    ) -> Result<(), String> {
        let surface = self.surface;
        let sparse_angle = self.rotations.sparse.get(current.index).copied();
        let start = self.moves.len();
        let group = (current.index + self.raft_layers) / depth.count;
        let rotation = surface.contour.rotation(group);
        let nominal = self.nominal;
        self.nominal = surface.sparse_width.unwrap_or(nominal);
        // Preserve the object's nominal grid through precise-Z adjustments
        // and combined layers. Extrusion still uses actual bead height.
        let bead = self.sparse_pitch;
        let spacing = bead * 100. / f64::from(p.density);
        let direction = sparse_angle.unwrap_or(if p.pattern == Infill::Honeycomb {
            p.angle
                + if surface.contour.fixed() {
                    0.
                } else {
                    60. * (group % 3) as f64
                }
        } else if p.pattern.zag() || matches!(p.pattern, Infill::Rectilinear | Infill::Line) {
            p.angle + rotation
        } else {
            p.angle
        });
        match p.pattern {
            Infill::Plane(curve) => self.plane_fill(
                current,
                sparse,
                plane::Fill {
                    curve,
                    role: Role::Sparse,
                    density: f64::from(p.density),
                    bead,
                    angle: direction,
                },
            )?,
            pattern if pattern.zag() => self.zag_rows(current, sparse, p, direction, bead)?,
            Infill::Line => self.line_fill(current, sparse, direction, spacing, bead)?,
            Infill::Lightning => self.lightning_pass(current, sparse, bead, spacing)?,
            pattern if pattern.octree() => self.cubic_sections(current, sparse, bead, group)?,
            pattern if pattern.periodic_surface() || pattern.honeycomb() => {
                self.periodic(current, sparse, p, direction, bead, depth.count)?
            }
            pattern if surface.multiline > 1 || pattern == Infill::Concentric => {
                // Concentric rings use the variable-width flow conversion.
                // Keep their pitch fixed even across a combined layer.
                if pattern == Infill::Concentric && depth.count > 1 {
                    self.nominal = bead - crate::job::bead_pitch(0., depth.height);
                }
                let bands = anchors::Bands {
                    pattern,
                    angle: direction,
                    spacing,
                    bead,
                    group,
                    z: current.top + self.raft_lift,
                    count: surface.multiline,
                };
                self.multiline(sparse, &bands, current)?;
            }
            Infill::Rectilinear | Infill::Aligned => {
                // A fixed raster and its support ring need the same endpoint
                // order for equivalent angles such as 0 and 180 degrees.
                self.raster_rows(
                    sparse,
                    if chain {
                        direction.rem_euclid(180.)
                    } else {
                        direction
                    },
                    spacing,
                    Role::Sparse,
                    Some(bead),
                    RasterLayout::Sparse(current),
                )?;
            }
            pattern => self.crossed_rows(sparse, pattern, direction, spacing, bead, current)?,
        }
        depth.mark(&mut self.moves[start..], current.thickness);
        self.nominal = nominal;
        Ok(())
    }

    fn concentric(&mut self, region: &Region, spacing: f64, role: Role) -> Result<(), String> {
        self.concentric_fill(region, spacing, role, None)
    }

    fn concentric_fill(
        &mut self,
        region: &Region,
        spacing: f64,
        role: Role,
        minimum: Option<f64>,
    ) -> Result<(), String> {
        let order = match role {
            Role::Top => self.surface.top.order,
            Role::Bottom => self.surface.bottom.order,
            Role::Solid if minimum.is_some() => Order::Default,
            _ => Order::Inward,
        };
        let inset = if role == Role::SupportInterface {
            self.nominal
        } else {
            spacing
        };
        let mut current = walls::inset(region, inset * 0.5);
        let mut rings = Vec::new();
        let mut points = 0;
        while !current.0.is_empty() {
            for poly in &current {
                for ring in std::iter::once(poly.exterior()).chain(poly.interiors()) {
                    points += ring.0.len() - 1;
                    if points > self.remaining {
                        return Err(LIMIT.into());
                    }
                    rings.push(ring.clone());
                }
            }
            let next = walls::inset(&current, spacing);
            if next.unsigned_area() >= current.unsigned_area() {
                return Err(INVALID.into());
            }
            current = next;
        }
        // A square core has no printable medial segment. Let the final
        // pair absorb the residual instead of leaving a hole in the centre.
        let mut core = None;
        if let Some(minimum) = minimum
            && let [polygon] = region.0.as_slice()
            && polygon.interiors().is_empty()
            && let Some(rect) = walls::box_bounds(polygon.exterior())
            && (rect.width() - rect.height()).abs() < EPS
            && let Some(last) = rings.last_mut()
            && let Some(box_) = walls::box_bounds(last)
        {
            let final_pitch = (box_.width() + spacing) * 0.5;
            let width = self.nominal + final_pitch - spacing;
            if width >= minimum {
                let c = box_.center();
                let half = final_pitch * 0.5;
                *last = geo::Rect::new((c.x - half, c.y - half), (c.x + half, c.y + half))
                    .to_polygon()
                    .exterior()
                    .clone();
                core = Some(width);
            }
        }
        let nearest = |ring: &LineString| {
            ring.0
                .iter()
                .map(|p| length(self.last, (*p).into()))
                .fold(f64::INFINITY, f64::min)
        };
        let outward = order == Order::Outward
            || order == Order::Default
                && rings.len() > 1
                && (core.is_some() || nearest(rings.last().unwrap()) < nearest(&rings[0]));
        if outward {
            rings.reverse();
        }
        let original = self.nominal;
        let core_index = if outward {
            0
        } else {
            rings.len().saturating_sub(1)
        };
        for (index, ring) in rings.into_iter().enumerate() {
            self.nominal = if index == core_index {
                core.unwrap_or(original)
            } else {
                original
            };
            let n = ring.0.len() - 1;
            let start = (0..n)
                .min_by(|&a, &b| {
                    length(self.last, ring.0[a].into())
                        .total_cmp(&length(self.last, ring.0[b].into()))
                })
                .ok_or(INVALID)?;
            self.push(ring.0[start].into(), Role::Travel)?;
            for i in 1..=n {
                self.push(ring.0[(start + i) % n].into(), role)?;
            }
        }
        self.nominal = original;
        Ok(())
    }

    fn span(
        &mut self,
        mut a: Point2,
        mut b: Point2,
        role: Role,
        turn: Option<(&Polygon, f64, f64)>,
    ) -> Result<(), String> {
        let distance = |p: Point2| (p[0] - self.last[0]).powi(2) + (p[1] - self.last[1]).powi(2);
        if distance(b) < distance(a) {
            std::mem::swap(&mut a, &mut b);
        }
        if matches!(
            role,
            Role::Support | Role::SupportInterface | Role::SupportIroning
        ) {
            if let Some((poly, pitch, _)) = turn
                && self.moves.last().is_some_and(|m| m.role == role)
                && let Some(via) = supports::link(poly, self.last, a, 2.5 * pitch)
            {
                for point in via {
                    self.push(point, role)?;
                }
                self.push(a, role)?;
            } else {
                self.push(a, Role::Travel)?;
            }
            return self.push(b, role);
        }
        // Join neighboring monotonic rows only when the entire turn lies
        // inside the same polygon. Back both endpoints off the wall.
        if let Some((poly, pitch, bead_pitch)) = turn
            && let Some(prev) = self.moves.last_mut()
            && prev.role == role
            && length(self.last, a) <= pitch * 1.5
            && length(prev.from, prev.to) > pitch
            && length(a, b) > pitch
        {
            // On a slanted bridge the retreat is measured normal to the
            // wall. The connector length projects one row pitch onto it.
            let retreat = if role == Role::Bridge {
                let scale = (length(self.last, a) / pitch).clamp(1., 1.5);
                (0.5 * scale - 0.05) * bead_pitch
            } else {
                0.45 * bead_pitch
            };
            let back = |p: Point2, q: Point2| mix(p, q, (retreat / length(p, q)).min(0.5));
            let (u, v) = (back(prev.to, prev.from), back(a, b));
            // Both shortened endpoints lie on clipped interior spans.
            // A connector can leave the polygon only by touching a ring.
            let line = geo::Line::new(u, v);
            let safe = |r: &LineString| !r.intersects(&line);
            if (walls::box_bounds(poly.exterior()).is_some() || safe(poly.exterior()))
                && poly.interiors().iter().all(safe)
            {
                prev.to = u;
                self.last = u;
                self.push(v, role)?;
                return self.push(b, role);
            }
        }
        self.push(a, Role::Travel)?;
        self.push(b, role)
    }

    fn raster(
        &mut self,
        region: &Region,
        angle: f64,
        spacing: f64,
        role: Role,
        sparse_pitch: Option<f64>,
    ) -> Result<(), String> {
        self.raster_rows(
            region,
            angle,
            spacing,
            role,
            sparse_pitch,
            RasterLayout::Centered,
        )
    }

    fn raster_rows(
        &mut self,
        region: &Region,
        angle: f64,
        spacing: f64,
        role: Role,
        sparse_pitch: Option<f64>,
        layout: RasterLayout<'_>,
    ) -> Result<(), String> {
        let solid_support = matches!(layout, RasterLayout::SolidSupport);
        let (pattern, density) = match role {
            Role::Top => (self.surface.top.pattern, self.surface.top.density),
            Role::Bottom => (self.surface.bottom.pattern, self.surface.bottom.density),
            Role::Bridge => (Pattern::Monotonic, self.surface.external.density),
            Role::InternalBridge => (Pattern::Monotonic, self.surface.bridge.density),
            Role::Solid => (self.surface.internal, self.solid_density),
            _ => (Pattern::Rectilinear, 0.),
        };
        let dense = density == 100.;
        let bead_pitch = sparse_pitch.unwrap_or(spacing * density / 100.);
        let original_width = self.nominal;
        let (sin, cos) = angle.to_radians().sin_cos();
        let restore = |x: f64, y: f64| [x * cos - y * sin, x * sin + y * cos];
        let shared = role == Role::Sparse && sparse_pitch.is_some();
        // Single-direction model infill switches contour traversal on
        // at 0.05 mm. Crossed patterns use length-limited anchors.
        let max_anchor = if self.surface.anchor_max.resolve(bead_pitch) < 0.05 {
            0.
        } else if bead_pitch > spacing * 0.8 + EPS {
            3. * bead_pitch
        } else {
            f64::INFINITY
        };
        let contours = match layout {
            RasterLayout::Sparse(layer)
                if shared
                    && layer.section.options.generator == walls::Generator::Arachne
                    && region.iter().any(|poly| !poly.interiors().is_empty()) =>
            {
                Some(layer.sparse_contours(region, bead_pitch, self.surface.overlap))
            }
            _ => None,
        };
        for (index, polygon) in region.iter().enumerate() {
            let center = match layout {
                RasterLayout::Sparse(layer) => self.frames.sparse_center(layer, polygon),
                _ => self.frames.center(),
            };
            if shared
                && (!polygon.interiors().is_empty()
                    || walls::box_bounds(polygon.exterior()).is_none())
            {
                let grid = anchors::Grid::model(center, angle, spacing, bead_pitch);
                let contour = contours.as_ref().map(|all| &all[index]);
                self.sparse_rows(polygon, &grid, max_anchor, contour)?;
                continue;
            }
            let mut low = f64::INFINITY;
            let mut high = f64::NEG_INFINITY;
            let mut edges = Vec::new();
            for ring in std::iter::once(polygon.exterior()).chain(polygon.interiors()) {
                let rotate = |p: geo::Coord| [p.x * cos + p.y * sin, p.y * cos - p.x * sin];
                for pair in ring.0.windows(2) {
                    let [x, y] = rotate(pair[0]);
                    let [u, v] = rotate(pair[1]);
                    low = low.min(y);
                    high = high.max(y);
                    if y != v {
                        edges.push((x, y, u, v));
                    }
                }
            }
            let count = (high - low) / spacing;
            let support = matches!(
                role,
                Role::Support | Role::SupportInterface | Role::SupportIroning
            );
            // The phase is fixed across all layers of this body or
            // assembly, even on a partial fill. Clip rows at a half
            // bead from each edge so a partial cell can't cross a wall.
            // Full, unadjusted bridges share the object's reference
            // point too, with a half-period phase. A shrink correction moves
            // the clipping rectangle independently of that reference point.
            let solid_face = dense
                && matches!(
                    role,
                    Role::Top | Role::Bottom | Role::Solid | Role::InternalBridge
                );
            let concave =
                solid_face && polygon.interiors().is_empty() && !polygon.exterior().is_convex();
            let fixed_bridge = dense
                && polygon.interiors().is_empty()
                && (role == Role::Bridge
                    || role == Role::InternalBridge
                        && sin.abs().min(cos.abs()) < EPS
                        && (walls::box_bounds(polygon.exterior()).is_some() || concave));
            let origin =
                center[1] * cos - center[0] * sin + if fixed_bridge { spacing * 0.5 } else { 0. };
            let mut first = ((low + bead_pitch * 0.5 - origin - EPS) / spacing).ceil();
            let mut last = ((high - bead_pitch * 0.5 - origin + EPS) / spacing).floor();
            // The first and last lines must cross the inner contour. The
            // bounding box alone can admit another row at a slanted tip.
            if fixed_bridge
                && role == Role::Bridge
                && first < last
                && walls::box_bounds(polygon.exterior()).is_none()
            {
                let inner = walls::inset(&MultiPolygon(vec![polygon.clone()]), 0.5 * bead_pitch);
                let mut start = f64::INFINITY;
                let mut end = f64::NEG_INFINITY;
                for p in inner.iter().flat_map(|part| &part.exterior().0) {
                    let t = p.y * cos - p.x * sin;
                    start = start.min(t);
                    end = end.max(t);
                }
                if start < end {
                    first = ((start - origin - EPS) / spacing).ceil();
                    last = ((end - origin + EPS) / spacing).floor();
                }
            }
            // An external strip narrower than a grid cell still needs
            // a centerline when the fixed grid misses it entirely.
            let fixed_bridge = fixed_bridge && (role == Role::InternalBridge || first <= last);
            let rows = if shared || fixed_bridge {
                (last - first + 1.).max(0.)
            } else if solid_support {
                // Solid rows start half a pitch either side of the center.
                // At a tie keep only one of the two boundary rows.
                let pairs = 0.5 * (count + 1.);
                if (pairs - pairs.round()).abs() * spacing < EPS {
                    (2. * pairs.round() - 1.).max(1.)
                } else {
                    (2. * pairs.floor()).max(1.)
                }
            } else if support && sparse_pitch.is_some() {
                // Clip sparse support at the edge and keep a final anchoring
                // row if the remaining strip is wide enough for a bead.
                let pairs = (((high - low) * 0.5 - bead_pitch * 0.75) / spacing)
                    .floor()
                    .max(0.);
                if high - low > bead_pitch * 1.5 {
                    3. + 2. * pairs
                } else {
                    1.
                }
            } else if role.is_bridge() && density >= 100. {
                // With unadjusted full infill the origin lies halfway
                // between tracks. Keep symmetric pairs clear of the wall.
                let clearance = if walls::box_bounds(polygon.exterior()).is_some() {
                    bead_pitch * (sin.abs() + cos.abs())
                } else {
                    bead_pitch
                };
                let pairs = ((high - low - clearance + spacing) / (2. * spacing) + 1e-7).floor();
                (2. * pairs).max(1.)
            } else if dense {
                (count + 1e-7).floor().max(1.)
            } else if role.is_solid() || support || sparse_pitch.is_some() {
                // Textured faces and rectilinear infill use the nominal pitch, with one row
                // centered on the pattern origin and symmetric offsets.
                1. + 2. * ((high - low - bead_pitch) / (2. * spacing)).floor().max(0.)
            } else {
                count.round()
            } as usize;
            if rows == 0 {
                continue;
            }
            let pitch = if dense && !role.is_bridge()
                || (!role.is_solid() && !support && sparse_pitch.is_none())
            {
                (high - low) / rows as f64
            } else {
                spacing
            };
            // The first row on an axis-aligned contoured top starts
            // half a pitch from the edge even when pitch growth is
            // capped. Centering the unused space shifts Z on a slope.
            let contour_rows = self.surface.contour.enabled
                && role == Role::Top
                && dense
                && sin.abs().min(cos.abs()) < EPS
                && polygon.interiors().is_empty()
                && walls::box_bounds(polygon.exterior()).is_some();
            let pitch = if contour_rows {
                pitch.min(spacing * 1.2)
            } else {
                pitch
            };
            let margin = if contour_rows {
                pitch * 0.5 + 0.00005
            } else if shared || fixed_bridge {
                origin + first * pitch - low
            } else {
                ((high - low) - pitch * (rows - 1) as f64) * 0.5
            };
            if dense && !role.is_bridge() {
                self.nominal = original_width + (pitch - spacing).clamp(0., spacing * 0.2);
            }
            if concave {
                // Bias a boundary tie by half the 0.0001 mm grid epsilon
                // used by Orca's full-density rectilinear scan.
                let grid = anchors::Grid::model(
                    restore(0., low + margin + 0.00005),
                    angle,
                    pitch,
                    bead_pitch,
                );
                let start = self.moves.len();
                self.face_rows(polygon, &grid, role, pattern != Pattern::MonotonicLine)?;
                if self.moves.len() != start {
                    continue;
                }
                // A thin remnant alongside a bridge can disappear at
                // half-pitch inset. Retain the clipped center row below.
            }
            if ((shared || solid_face) && sin.abs().min(cos.abs()) > EPS || role == Role::Ironing)
                && polygon.interiors().is_empty()
                && let Some(rect) = walls::box_bounds(polygon.exterior())
            {
                let (step, bead, limit) = if role == Role::Ironing {
                    (spacing, spacing, 3. * spacing)
                } else if solid_face {
                    let limit = if pattern == Pattern::MonotonicLine {
                        0.
                    } else {
                        3. * pitch
                    };
                    (pitch, bead_pitch, limit)
                } else {
                    (pitch, bead_pitch, max_anchor)
                };
                if self.box_rows(
                    rect,
                    role,
                    angle,
                    frame::Rows {
                        center,
                        step,
                        bead,
                        limit,
                        count: rows,
                    },
                )? {
                    continue;
                }
            }
            let sparse_turn = shared && pitch <= max_anchor && sin.abs().min(cos.abs()) < EPS;
            let turn =
                (support || sparse_turn || role.is_solid() && pattern != Pattern::MonotonicLine)
                    .then_some((polygon, pitch, bead_pitch));
            let support_inset = 0.001_f64.min((high - low) * 0.25);
            // The first and last rows of a straight support strip can be
            // anchored along the free edge up to half a bead from the turn.
            let anchor = support
                && sparse_pitch.is_some()
                && rows >= 3
                // Within the scan inset an edge row is already anchored,
                // even when a grid cell was grown slightly for clipping.
                && margin.abs() > support_inset
                && sin.abs().min(cos.abs()) < EPS
                && polygon.interiors().is_empty()
                && walls::box_bounds(polygon.exterior()).is_some();
            let mut hits = Vec::new();
            // Sweep one continuous strip at a time instead of travelling across
            // every hole on every row. Return down the adjacent strip.
            let mut pending = 0;
            let mut strips: Vec<Vec<(Point2, Point2)>> = Vec::new();
            // A monotonic sweep starts at the positive end of the
            // first row in the fill frame, regardless of seam position.
            // Multiple islands need their nearby entry points when
            // regrouped with the walls, to avoid unnecessary retractions.
            let single_box = region.0.len() == 1
                && polygon.interiors().is_empty()
                && walls::box_bounds(polygon.exterior()).is_some();
            let fixed_sweep = (single_box && sparse_turn)
                || (self.vase || single_box)
                    && matches!(role, Role::Top | Role::Bottom | Role::Solid)
                    && matches!(pattern, Pattern::Monotonic | Pattern::MonotonicLine);
            let normal_trim = self.vase && fixed_sweep && pattern == Pattern::MonotonicLine;
            if normal_trim {
                // A free line ends just inside the boundary, measured
                // normal to the surface even on a near-tangent chord.
                let inset = walls::inset(&MultiPolygon(vec![polygon.clone()]), 0.05 * bead_pitch);
                let rotate = |p: geo::Coord| [p.x * cos + p.y * sin, p.y * cos - p.x * sin];
                edges.clear();
                for part in &inset {
                    for ring in std::iter::once(part.exterior()).chain(part.interiors()) {
                        for line in ring.lines() {
                            let [x, y] = rotate(line.start);
                            let [u, v] = rotate(line.end);
                            if y != v {
                                edges.push((x, y, u, v));
                            }
                        }
                    }
                }
            }
            let caps = if matches!(layout, RasterLayout::FittedBore) {
                corners::Caps::new(polygon, angle, bead_pitch)
            } else {
                None
            };
            let mut columns = 0;
            let mut reverse_spans = false;
            let start_high =
                !fixed_sweep && -self.last[0] * sin + self.last[1] * cos > (high + low) * 0.5;
            for step in 0..rows {
                let row = if start_high { rows - 1 - step } else { step };
                let scan = low + margin + row as f64 * pitch;
                let scan = if support {
                    // Keep the anchor at a slanted tip long enough to
                    // survive the support coordinates' micron rounding.
                    scan.clamp(low + support_inset, high - support_inset)
                } else {
                    scan
                };
                hits.clear();
                // Half-open intervals count a vertex once. Pair intersections by parity
                // to clip each extrusion to material, even through multiple holes.
                for &(x, y, u, v) in &edges {
                    if (y <= scan) != (v <= scan) {
                        hits.push(x + (u - x) * (scan - y) / (v - y));
                    }
                }
                if hits.len() % 2 != 0 {
                    return Err(INVALID.into());
                }
                hits.sort_unstable_by(f64::total_cmp);
                if hits.len() == 4
                    && let Some(mut route) = caps.as_ref().and_then(|b| b.route(scan, pitch))
                {
                    let mut a = restore(hits[0] + 0.05 * bead_pitch, scan);
                    let mut b = restore(hits[3] - 0.05 * bead_pitch, scan);
                    if length(self.last, b) < length(self.last, a) {
                        route.reverse();
                        std::mem::swap(&mut a, &mut b);
                    }
                    if length(self.last, a) <= length(self.last, route[0]) {
                        self.span(a, route[0], role, if step == 0 { None } else { turn })?;
                    } else {
                        self.push(a, Role::Travel)?;
                        self.push(route[0], role)?;
                    }
                    for &p in &route[1..] {
                        self.push(p, role)?;
                    }
                    self.push(b, role)?;
                    continue;
                }
                if normal_trim && columns != hits.len() / 2 {
                    // Finish each split strip before continuing with
                    // full-width rows on the far side of the opening.
                    for strip in strips.drain(..) {
                        for (a, b) in strip {
                            self.span(a, b, role, None)?;
                        }
                    }
                    pending = 0;
                    columns = hits.len() / 2;
                    reverse_spans = columns > 1
                        && length(self.last, restore(hits[0], scan))
                            > length(self.last, restore(*hits.last().unwrap(), scan));
                }
                for column in 0..hits.len() / 2 {
                    let k = if reverse_spans {
                        hits.len() - 2 * column - 2
                    } else {
                        2 * column
                    };
                    let pair = &hits[k..k + 2];
                    if (pair[0] - pair[1]).abs() < EPS {
                        continue;
                    }
                    let trim = if support || normal_trim {
                        0.
                    } else {
                        (bead_pitch * 0.05).min((pair[1] - pair[0]) * 0.25)
                    };
                    let a = restore(pair[0] + trim, scan);
                    let b = restore(pair[1] - trim, scan);
                    if contour_rows
                        && pattern == Pattern::Monotonic
                        && pair[1] - pair[0] > bead_pitch + EPS
                    {
                        // Consecutive short rows need room for two turns,
                        // even when a trimmed stroke is shorter than a pitch.
                        let inset = 0.5 * bead_pitch;
                        let entry = if step == 0 { trim } else { inset };
                        let exit = if step + 1 == rows { trim } else { inset };
                        let (u, v) = if step % 2 == 0 {
                            (pair[1] - entry, pair[0] + exit)
                        } else {
                            (pair[0] + entry, pair[1] - exit)
                        };
                        self.push(
                            restore(u, scan),
                            if step == 0 { Role::Travel } else { role },
                        )?;
                        self.push(restore(v, scan), role)?;
                        continue;
                    }
                    if column == 0 {
                        let shift = (pitch + margin.min(0.) - bead_pitch * 0.5).max(0.);
                        let anchor_tip = |p: Point2| {
                            restore(
                                p[0] * cos + p[1] * sin,
                                scan + if row == 0 { shift } else { -shift },
                            )
                        };
                        if fixed_sweep && step == 0 {
                            self.push(b, Role::Travel)?;
                            self.push(a, role)?;
                        } else if anchor && step == 0 {
                            let start = if length(self.last, a) < length(self.last, b) {
                                a
                            } else {
                                b
                            };
                            self.push(anchor_tip(start), Role::Travel)?;
                            self.push(start, role)?;
                            self.push(if start == a { b } else { a }, role)?;
                        } else {
                            self.span(a, b, role, if step == 0 { None } else { turn })?;
                        }
                        if anchor && step + 1 == rows {
                            self.push(anchor_tip(self.last), role)?;
                        }
                    } else {
                        pending += 1;
                        if pending > self.remaining {
                            return Err(LIMIT.into());
                        }
                        if strips.len() < column {
                            strips.resize_with(column, Vec::new);
                        }
                        strips[column - 1].push((a, b));
                    }
                }
            }
            for (i, mut strip) in strips.into_iter().enumerate() {
                if i % 2 == 0 && !matches!(pattern, Pattern::Monotonic | Pattern::MonotonicLine) {
                    strip.reverse();
                }
                for (j, (a, b)) in strip.into_iter().enumerate() {
                    self.span(a, b, role, if j == 0 { None } else { turn })?;
                }
            }
        }
        self.nominal = original_width;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gap_recovery_uses_the_union_of_actual_bead_widths() {
        let bead = |a, b, w, role| {
            let mut m = Move::transit(a, b, role);
            m.width = w;
            m.extrude = true;
            m
        };
        let paths = [
            bead([0., 0.], [2., 0.], 0.6, Role::Solid),
            bead([2., 0.], [3., 0.], 0.3, Role::Solid),
            bead([0., 1.], [3., 1.], 0.4, Role::Top),
        ];
        let cover = solid_footprint(&paths, Role::Solid);
        for (x, y, inside) in [
            (1., 0.28, true),
            (2., 0.05, true),
            (2.8, 0.12, true),
            (2.8, 0.18, false),
            (1., 1., false),
        ] {
            assert_eq!(cover.contains(&geo::Point::new(x, y)), inside);
        }
    }

    fn square(a: f64, b: f64) -> Vec<Point2> {
        vec![[a, a], [b, a], [b, b], [a, b], [a, a]]
    }
    fn band(i: usize, size: f64) -> Band {
        Band {
            extra_solid: false,
            index: i,
            top: 0.2 * (i + 1) as f64,
            thickness: 0.2,
            section: Rc::new(
                Section::test_section(
                    vec![square(0., size)],
                    0.4,
                    0.36,
                    1,
                    WallSettings::classic(),
                )
                .unwrap(),
            ),
        }
    }

    #[test]
    fn only_a_printed_crossing_can_anchor_a_sparse_pocket() {
        let current = band(7, 16.);
        let outer = geo::Rect::new((1., 1.), (15., 15.)).to_polygon();
        let pocket = geo::Rect::new((4., 4.), (12., 12.)).to_polygon();
        let core = MultiPolygon(vec![outer.clone()]);
        let ring = outer.difference(&pocket);
        let row = |x, start, end| {
            let mut m = Move::transit([x, start], [x, end], Role::Sparse);
            m.extrude = true;
            m
        };
        let anchor = |region: &Region, rows: &[Move]| {
            let mut plan = ring.clone();
            let mut angle = 0.;
            internal::anchor_pockets(
                &mut plan,
                region,
                rows,
                &mut angle,
                Surface::default(),
                &current,
                Infill::Rectilinear,
            );
            plan
        };
        let interrupted = [
            row(6., 2., 14.),
            row(10., 2., 7.),
            Move::transit([10., 7.], [10., 14.], Role::Travel),
        ];
        let partial = anchor(&core, &interrupted);
        assert!(
            partial.contains(&geo::Point::new(8., 10.)),
            "the unsupported span must be bridged"
        );
        assert!(
            !partial.contains(&geo::Point::new(8., 5.)),
            "keep sparse fill between two crossings"
        );
        let full = [row(6., 2., 14.), row(10., 14., 2.)];
        assert_eq!(anchor(&ring, &full), ring, "an actual bore must stay open");
        assert_eq!(anchor(&core, &[]), ring);
        let plan = anchor(&core, &full);
        let inner = plan.0[0].interiors()[0].bounding_rect().unwrap();
        assert!((inner.min().x - 6.4).abs() < EPS);
        assert!((inner.max().x - 9.6).abs() < EPS);
        // The pocket spans 18 samples at the round bridge pitch.
        assert!((inner.height() - 18. * 0.45).abs() < EPS);
    }

    #[test]
    fn rejects_overlaps_same_winding_and_crossings() {
        for rings in [
            vec![square(0., 10.), square(5., 15.)],
            vec![square(0., 10.), square(3., 7.)],
            vec![vec![[1., 1.], [9., 9.], [3., 9.], [9., 1.], [1., 1.]]],
        ] {
            assert!(Section::test_section(rings, 0.4, 0.36, 1, WallSettings::classic(),).is_err());
        }
    }

    #[test]
    fn nested_island_survives_and_inner_wall_collapse_is_reported() {
        let mut hole = square(3., 17.);
        hole.reverse();
        let s = Section::test_section(
            vec![square(7., 13.), hole, square(0., 20.)],
            0.4,
            0.36,
            6,
            WallSettings::classic(),
        )
        .unwrap();
        assert_eq!(s.walls[0].len(), 3);
        assert!(s.reduced);
    }

    #[test]
    fn step_only_solidifies_exposed_material() {
        let mut out = Paths {
            resonance: false,
            fan_threshold: None,
            vase: false,
            seams: Default::default(),
            adaptive: None,
            lightning: Default::default(),
            octrees: Default::default(),
            frames: origins::Frames::single(geo::Rect::new((0., 0.), (0., 0.)), 0.01),
            smoothing: Default::default(),
            combination: Default::default(),
            rotations: Default::default(),
            supported_bottom: false,
            tour: Default::default(),
            routes: Default::default(),
            solid_density: 100.,
            raft_layers: 0,
            raft_lift: 0.,
            last: [0., 0.],
            nominal: 0.4,
            sparse_pitch: crate::job::bead_pitch(0.4, 0.2),
            surface: Surface::default(),
            clearance: Default::default(),
            sparse_below: None,
            second: Vec::new(),
            remaining: 1000,
            moves: vec![],
        };
        let lower = band(2, 20.);
        let upper = band(3, 10.);
        let process = Process {
            density: 20,
            top: 1,
            bottom: 0,
            ..Process::default()
        };
        out.layer(
            &lower,
            [&lower, &upper].into_iter(),
            10,
            process,
            crate::travel::PrintOrder::Default,
            &[],
        )
        .unwrap();
        assert!(out.moves.iter().any(|m| m.role == Role::Top));
        assert!(out.moves.iter().any(|m| m.role == Role::Sparse));
        for m in out.moves {
            for [x, y] in [m.from, m.to] {
                match m.role {
                    Role::Top => assert!(x >= 10. - EPS || y >= 10. - EPS),
                    Role::Sparse => assert!(x <= 10. + EPS && y <= 10. + EPS),
                    _ => {}
                }
            }
        }
    }
}
