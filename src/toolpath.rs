//! Geometry between slice contours and the shared preview/export move list.
use crate::{
    job::{Infill, Move, Process, Role},
    medial::skeleton,
    medial::{Track, length, mix},
    slice::Point2,
    surface::{GapTarget, Order, Pattern, Surface},
    walls::{self, Sequence, WallSettings},
};
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, Contains, Intersects, IsConvex, LineString,
    MultiPolygon, Polygon,
};
use std::{borrow::Cow, rc::Rc};

// Orca selects supporting lines with fill_surface, before the final
// join_close_ends pass in fill_surface_extrusion. Those short connectors
// can otherwise win the vote on small painted bridge regions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SparsePass {
    Print,
    ChainAnchor,
    Forecast,
}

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
pub(crate) mod local_fill;
mod narrow;
pub(crate) mod octree;
pub(crate) mod origins;
mod periodic;
mod plane;
mod seam_moves;
pub(crate) mod seams;
mod shells;
pub(crate) mod smoothing;
mod spiral_inset;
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
    pub hollow: bool,
    pub placement: Option<walls::grid::Placement>,
    counterbores: Option<counterbore::Plan>,
    pub material: Region,
    pub before_foot: Option<Region>,
}

struct ClippedFace {
    overlap: f64,
    area: Region,
    closed: std::cell::OnceCell<Option<Region>>,
}

pub(crate) struct Section {
    hollow: bool,
    physical: Option<Rc<Section>>,
    closing_radius: f64,
    plan: (f64, u8, Option<f64>),
    spans: Vec<counterbore::Span>,
    pub rings: Vec<Vec<Point2>>,
    material: Region,
    before_foot: Option<Region>,
    pitch: f64,
    overlap_pitch: f64,
    pub reduced: bool,
    frame_layout: walls::frame::Layout,
    fill_bores: std::collections::BTreeMap<usize, geo::LineString>,
    ledge: bool,
    layout: Option<islands::Layout>,
    paired: std::cell::OnceCell<Vec<bool>>,
    nominal_tangent: Option<(usize, Point2)>,
    guide: std::cell::OnceCell<Rc<detour::Guide>>,
    // Share the interior sparse area only when unpartitioned. Exposed
    // ends can use a different overlap even on the same section.
    sparse_area: std::cell::OnceCell<Region>,
    clipped_face: std::cell::OnceCell<Box<ClippedFace>>,
    // One contracted region per source polygon. Rotations and cubic
    // phase change the rows but leave their clipping contours intact.
    sparse_contours: std::cell::OnceCell<Vec<anchors::Contour>>,
    walls: Vec<Vec<Track>>,
    raster_fill: Option<Box<Region>>,
    split_taper: bool,
    clipped_forks: Vec<(usize, Track)>,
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
    options: Option<&WallSettings>,
) -> Option<Vec<Track>> {
    let mut basis = None;
    let rect = if let Some(rect) = walls::box_bounds(poly.exterior()) {
        rect
    } else {
        // Fit the two long sides together. A few microns of STL rounding
        // on a short cap must not rotate the entire strip away from its axis.
        let mut outer = Cow::Borrowed(poly.exterior());
        if (6..=16).contains(&outer.0.len()) {
            crate::dimensions::clean_ring(outer.to_mut());
        }
        let &[a, b, c, d, _] = outer.0.as_slice() else {
            return None;
        };
        let norm = walls::frame::norm;
        let (a, b, c, d) = if norm(b - a) >= norm(d - a) {
            (a, b, c, d)
        } else {
            (a, d, c, b)
        };
        let x = ((b - a) + (c - d)) * 0.5;
        let y = ((d - a) + (c - b)) * 0.5;
        let w = norm(x);
        if w < EPS || !poly.interiors().is_empty() {
            return None;
        }
        let u = x / w;
        let mut v = geo::Coord { x: -u.y, y: u.x };
        let h = y.x * v.x + y.y * v.y;
        v = v * h.signum();
        let h = h.abs();
        let origin = (a + b + c + d) * 0.25 - (x + v * h) * 0.5;
        if h < EPS
            || [a, b, c, d]
                .into_iter()
                .zip([origin, origin + x, origin + x + v * h, origin + v * h])
                .any(|(actual, fit)| norm(actual - fit) > 1e-5)
        {
            return None;
        }
        basis = Some((origin, u, v));
        geo::Rect::new((0., 0.), (w, h))
    };
    let lo = rect.min();
    let hi = rect.max();
    let span = rect.width().min(rect.height());
    // For non-linear patterns Orca tests whether a one-pitch erosion
    // leaves a core. On a rectangular strip or uniform frame this is
    // exactly a two-pitch width test, independent of direction.
    if span < pitch * 0.5 || raster_angle.is_none() && span > 2. * pitch {
        return None;
    }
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
        if along - chord_trim >= 4. || across < 5. * pitch && along >= 5. * pitch {
            return None;
        }
    }
    // A single centre bead can absorb less excess than a pair.
    let mut count = (span / pitch).round().max(1.) as usize;
    // FillConcentricInternal uses the nozzle-dependent Arachne split
    // threshold. The open line stops one radius before each square cap.
    // Arms cut from a larger raster still have a connected end.
    let single = options.filter(|opts| {
        span > pitch
            && span < (1.7 * opts.nozzle / width).clamp(1.01, 1.99) * pitch
            && rect.width().max(rect.height()) > span + pitch
    });
    if single.is_some() {
        count = 1;
    }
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
    let loops = count / 2;
    for i in 0..loops {
        // Preserve the outer pitch and absorb the residual at the core.
        let spacing = if count == 2 * (i + 1) {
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
    if count % 2 == 1 {
        let spacing = span - 2. * step * loops as f64;
        let inset = if short_rows || single.is_some() {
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
            let mut line = Track::uniform(vec![a, b], width + spacing - pitch);
            if let Some(opts) = single {
                walls::clip_fill_end(&mut line, opts.nozzle * opts.seam_gap / 100.);
                if line.widths.is_empty() {
                    return Some(Vec::new());
                }
            }
            tracks.push(line);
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

    pub(crate) fn interior(&self) -> &Region {
        &self.fill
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
    pub fn wall_count(&self) -> u8 {
        self.plan.1
    }

    pub fn single_top_wall(&self) -> bool {
        self.options.only_one_wall_top
    }

    pub fn below_threshold(&self, surface: Surface, outer: bool) -> bool {
        let area = surface.min_sparse_area;
        area > 0.
            && !self.fill.0.is_empty()
            && self
                .fill
                .iter()
                .all(|p| p.unsigned_area() <= area || self.pointed_fill(p))
            && self
                .measured_fill(&self.fill, surface, outer)
                .iter()
                .all(|p| p.unsigned_area() <= area)
    }

    // Keep islands separate when only some of a material's regions
    // are small enough to require solid fill.
    fn small_fill(&self, sparse: &Region, surface: Surface, outer: bool) -> Region {
        let limit = surface.min_sparse_area;
        if !sparse
            .iter()
            .any(|poly| poly.unsigned_area() <= limit || self.pointed_fill(poly))
        {
            return Region::empty();
        }
        let mut expanded = self.measured_fill(sparse, surface, outer).into_owned();
        expanded.0.retain(|poly| poly.unsigned_area() <= limit);
        // A clipped tip only affects the measurement. Once promoted,
        // keep the entire original pocket for the medial solid solver.
        if !expanded.0.is_empty() && self.has_pointed_fill(sparse) {
            return MultiPolygon(
                sparse
                    .iter()
                    .filter(|p| expanded.intersects(*p))
                    .cloned()
                    .collect(),
            );
        }
        expanded
    }

    fn pointed_fill(&self, poly: &Polygon) -> bool {
        self.options.generator == walls::Generator::Arachne && narrow::tapered_axis(poly).is_some()
    }

    fn has_pointed_fill(&self, region: &Region) -> bool {
        // Partial shell masks and tied transitions have their own
        // clipping contours. Only open complete, independent pockets.
        self.raster_fill.is_none()
            && region.iter().any(|poly| self.pointed_fill(poly))
            && (std::ptr::eq(region, &self.fill) || region == &self.fill)
    }

    // LayerRegion measures each island on the post-overlap surface.
    // The overlap is different on an exposed first or last layer even
    // when the user requests no solid shells there.
    fn measured_fill<'a>(
        &'a self,
        region: &'a Region,
        surface: Surface,
        outer: bool,
    ) -> Cow<'a, Region> {
        let overlap = if outer {
            surface.face_overlap
        } else {
            surface.overlap
        };
        self.open_fill(region, overlap)
    }

    fn open_fill<'a>(&'a self, region: &'a Region, overlap: f64) -> Cow<'a, Region> {
        if !self.has_pointed_fill(region) {
            return self.expand(region, overlap, None);
        }
        // PerimeterGenerator opens the infill before adding overlap.
        // Direct expansion would extend an acute tip beyond the first
        // position that can actually hold a bead.
        let solid_pitch = self.pitch + self.plan.2.unwrap_or(self.plan.0) - self.plan.0;
        let inset = 0.3 * solid_pitch;
        let distance = self.overlap_pitch * overlap / 100.;
        let mut opened = Region::empty();
        let mut rest = Region::empty();
        for poly in region {
            if self.pointed_fill(poly) {
                let mut core = walls::inset(&Region::from(poly.clone()), inset);
                if let [pocket] = core.0.as_mut_slice() {
                    pocket.exterior_mut(crate::dimensions::clean_ring);
                    pocket.exterior_mut(crate::dimensions::bevel_sharp);
                    opened.0.extend(walls::inset(&core, -(inset + distance)).0);
                    continue;
                }
            }
            rest.0.push(poly.clone());
        }
        if !rest.0.is_empty() {
            opened.0.extend(walls::inset(&rest, -distance).0);
        }
        Cow::Owned(opened.intersection(&self.material))
    }

    pub fn textured(&self) -> bool {
        self.options.fuzzy.enabled()
    }

    pub fn only_walls(&self) -> bool {
        self.fill.0.is_empty() && self.spans.is_empty() && self.gaps.is_empty()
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
                .fill_bores
                .values()
                .map(CoordsIter::coords_count)
                .sum::<usize>()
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

    // Opposite faces of a prism can share a tapered pocket or a
    // split pair. Store only the full face for one overlap. Partial
    // masks and locally modified areas need their own clipping grid.
    fn full_clipped_face(&self, overlap: f64) -> Option<&Region> {
        let face = self.clipped_face.get_or_init(|| {
            Box::new(ClippedFace {
                overlap,
                area: self.open_fill(&self.fill, overlap).into_owned(),
                closed: Default::default(),
            })
        });
        (face.overlap == overlap).then_some(&face.area)
    }

    fn face_radius(&self) -> f64 {
        let solid_pitch = self.pitch + (self.plan.2.unwrap_or(self.plan.0) - self.plan.0);
        0.55 * 0.65 * 1.05 * solid_pitch
    }

    // LayerRegion closes neighboring surface patches before clipping
    // rectilinear strokes. Only join a full face inside a convex body:
    // a partial mask may have another fill role occupying the neck.
    fn closed_pockets(&self, area: &Region) -> Option<Cow<'_, Region>> {
        let close = || {
            let [body] = self.material.0.as_slice() else {
                return None;
            };
            if !body.interiors().is_empty() || !body.exterior().is_convex() {
                return None;
            }
            let radius = self.face_radius();
            // Remove tangent points before each offset. Otherwise a
            // nearly collinear edge can bevel the neck on the way back.
            let mut clean = area.clone();
            crate::dimensions::clean_offset(&mut clean);
            let mut grown = walls::inset(&clean, -radius);
            if grown.0.len() != 1 {
                return None;
            }
            crate::dimensions::clean_offset(&mut grown);
            let mut closed = walls::inset(&grown, radius);
            crate::dimensions::clean_offset(&mut closed);
            discard_roundoff(&mut closed);
            (closed.0.len() == 1).then_some(closed)
        };
        if let Some(face) = self.clipped_face.get()
            && std::ptr::eq(area, &face.area)
        {
            face.closed.get_or_init(close).as_ref().map(Cow::Borrowed)
        } else {
            close().map(Cow::Owned)
        }
    }

    // Grow only into the perimeter band. Preserve boundaries between
    // adjacent sparse and solid regions, and clip to the original material.
    fn expand<'a>(
        &'a self,
        region: &'a Region,
        overlap: f64,
        extra: Option<&extra::Extra>,
    ) -> Cow<'a, Region> {
        let raster = self
            .raster_fill
            .as_deref()
            .filter(|_| extra.is_none() && std::ptr::eq(region, &self.fill));
        if overlap <= 0. || region.0.is_empty() {
            return Cow::Borrowed(raster.unwrap_or(region));
        }
        let distance = self.overlap_pitch * overlap / 100.;
        // Arachne truncates the overlap on its integer grid. At a
        // point contact even a fraction of a grid unit can make two
        // adjacent free-end spans appear to form a continuous line.
        let distance = if self.split_taper && raster.is_some() {
            (distance * 1e6).floor() * 1e-6
        } else {
            distance
        };
        if std::ptr::eq(region, &self.fill)
            && let Some(rect) = expanded_box(region, &self.material, distance)
        {
            return Cow::Owned(rect);
        }
        let mut grown = if self.options.generator == walls::Generator::Arachne
            && std::ptr::eq(region, &self.fill)
            && let [poly] = region.0.as_slice()
            && let Some(expanded) = walls::expand_triangle(
                poly,
                self.pitch + self.plan.2.unwrap_or(self.plan.0) - self.plan.0,
                distance,
            ) {
            MultiPolygon(vec![expanded])
        } else {
            walls::inset(raster.unwrap_or(region), -distance)
        }
        .intersection(&self.material);
        if !std::ptr::eq(region, &self.fill) {
            // Across a stepped hole the local density mask can share a
            // rounded edge with the original fill at different Boolean
            // precisions. Ignore sub-micron ribbons along that edge.
            let padded;
            let cut = if !self.spans.is_empty() {
                padded = walls::inset(region, -2. * EPS);
                &padded
            } else {
                region
            };
            grown = grown.difference(&self.fill.difference(cut));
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
            hollow: false,
            placement: None,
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
            hollow,
            placement,
            counterbores,
            material,
            before_foot,
        } = geometry;
        let wall_area = counterbores.as_ref().map_or(&material, |plan| &plan.walls);
        let walls::Plan {
            raster_fill,
            split_taper,
            clipped_forks,
            mut walls,
            gaps,
            fill,
            junction,
            reduced,
            frame_layout,
            fill_bores,
        } = walls::plan(
            wall_area,
            before_foot.as_ref().filter(|_| counterbores.is_none()),
            walls::Spacing {
                width,
                wall: pitch,
                solid: pitch + (solid_width.unwrap_or(width) - width),
            },
            loops,
            options,
            placement,
            hollow,
        )?;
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
            hollow,
            closing_radius: placement.map_or(0., |grid| grid.closing_radius),
            plan: (width, loops, solid_width),
            nominal_tangent,
            paired: Default::default(),
            spans: counterbores.map_or_else(Vec::new, |plan| plan.spans),
            rings,
            overlap_pitch: pitch + (reference - width),
            options,
            gaps,
            reduced,
            frame_layout,
            fill_bores,
            pitch,
            ledge: false,
            layout: islands::Layout::new(&material),
            guide: Default::default(),
            sparse_area: Default::default(),
            clipped_face: Default::default(),
            sparse_contours: Default::default(),
            material,
            before_foot,
            raster_fill,
            split_taper,
            clipped_forks,
            walls,
            fill,
            junction,
        })
    }
}

pub(crate) struct Band {
    pub extra_solid: bool,
    pub shells: Option<Rc<local_fill::Zones>>,
    pub local_insert: Option<Rc<Region>>,
    pub index: usize,
    pub top: f64,
    pub thickness: f64,
    pub section: Rc<Section>,
}

pub(crate) fn wall_loops(
    walls: u8,
    settings: WallSettings,
    p: Process,
    index: usize,
    n: usize,
    raft: usize,
) -> u8 {
    if index == 0 && raft == 0 && settings.only_one_wall_first_layer && p.bottom > 0
        || index + 1 == n && settings.only_one_wall_top && p.top > 0
    {
        1
    } else {
        walls + u8::from(settings.alternate_extra_wall && (index + raft) % 2 == 1 && p.density > 0)
    }
}

impl Band {
    pub(crate) fn partition(&self, material: Region) -> Result<Band, String> {
        self.wall_partition(material, self.section.plan.1, self.section.options, None)
    }

    fn wall_partition(
        &self,
        material: Region,
        loops: u8,
        options: WallSettings,
        transition: Option<counterbore::Transition<'_>>,
    ) -> Result<Band, String> {
        let section = if transition.is_none()
            && material == self.section.material
            && loops == self.section.plan.1
            && options == self.section.options
        {
            Rc::clone(&self.section)
        } else {
            let s = &self.section;
            let (width, _, solid) = s.plan;
            let count = if material.0.is_empty() { 0 } else { loops };
            let mut geometry = Geometry {
                hollow: s.hollow,
                placement: None,
                material,
                before_foot: None,
                counterbores: None,
            };
            if let Some(step) = transition {
                step.apply(&mut geometry, options, width, self.thickness);
            }
            let mut section =
                Section::new(vec![], width, s.pitch, count, options, solid, geometry)?;
            section.physical = Some(Rc::clone(s));
            Rc::new(section)
        };
        Ok(Self {
            section,
            index: self.index,
            top: self.top,
            thickness: self.thickness,
            shells: self.shells.clone(),
            local_insert: self.local_insert.clone(),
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
    single_wall: bool,
}

impl WallMasks<'_> {
    fn open_start(
        &self,
        path: &Track,
        band: &Band,
        depth: usize,
        detect: bool,
    ) -> Option<seams::Start> {
        if band.section.options.generator != walls::Generator::Arachne {
            return None;
        }
        let mut clipped = band.index > 0 && detect;
        if clipped && let Some(limits) = self.limits {
            // Prefer solid material when only one end is supported.
            match limits.supported_ends(path) {
                (true, false) => return Some(seams::Start::vertex(path, 0)),
                (false, true) => return Some(seams::Start::vertex(path, path.widths.len())),
                (false, false) => clipped = false,
                (true, true) => (),
            }
        }
        if band.section.frame_layout == walls::frame::Layout::Split
            && depth + 1 == band.section.walls.len()
        {
            // The open center lines follow the sweep. The overhang
            // clipping pass traverses the supported sides in reverse.
            return Some(seams::Start::vertex(
                path,
                if clipped { path.widths.len() } else { 0 },
            ));
        }
        if self.single_wall && depth == 0 {
            seams::rib_start(path, band, clipped)
        } else {
            None
        }
    }
}

pub(crate) struct Paths {
    pub local_fill: local_fill::LocalFill,
    pub fuzzy_paint: Option<Rc<crate::fuzzy::Selection>>,
    pub resonance: bool,
    pub wall_cuts: crate::bridge::WallCuts,
    pub vase: bool,
    pub belt: bool,
    pub seams: seams::Plan,
    pub frames: origins::Frames,
    pub adaptive: adaptive::Fields,
    pub lightning: Vec<geo::MultiLineString>,
    pub octrees: octree::Forest,
    pub smoothing: smoothing::Smoothing,
    pub combination: combine::Stage,
    pub rotations: crate::rotation::Schedule,
    pub supported_bottom: bool,
    pub tour: islands::Tour,
    pub routes: anchors::Cache,
    pub span_cache: anchors::SpanCache,
    pub solid_density: f64,
    pub raft_layers: usize,
    pub raft_lift: f64,
    pub last: Point2,
    pub nominal: f64,
    pub layer_height: f64,
    pub sparse_pitch: f64,
    pub first_width_override: bool,
    pub surface: Surface,
    /// A shared slice plane affects roof support even outside the active region.
    pub contour_plane: bool,
    pub clearance: internal::Clearance,
    pub sparse_below: Option<internal::Below>,
    pub second: Vec<(Role, Region, f64)>,
    pub remaining: usize,
    pub moves: Vec<Move>,
}
struct PendingAnchor {
    ring: Track,
    rate: Option<u16>,
}

#[derive(Clone, Copy)]
enum Solid<'a> {
    Face(Role),
    ClippedFace(Role),
    Interior {
        depth: combine::Depth,
        fill_start: usize,
        next_seam: Option<&'a Band>,
    },
}

#[derive(Clone, Copy)]
enum RasterLayout<'a> {
    Sparse(&'a Band),
    Centered,
    FittedBore,
    SplitFrame,
    PartitionedBridge,
    ClippedTaper { shared_grid: bool },
    SolidSupport,
}

enum BridgePass {
    // Measured on the physical span before clipping to parameter modifiers.
    First(f64),
    // The direction of a second layer is inherited from the first.
    Repeat(f64),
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
            local_rate: self.local_fill.rate_id(role),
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
                    let planned = if role == Role::Gap {
                        t.closed().then(|| seams::project(t, self.last))
                    } else if !t.closed() {
                        masks.open_start(t, current, depth, self.surface.external.detect_walls)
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
            let track = pending.swap_remove(i);
            // An untextured open wall always starts at an endpoint.
            // Read the original segments in print order without cloning
            // the points or detaching the widths when walking backwards.
            if !track.closed() && masks.texture.is_none() {
                let reverse = seam.point != track.points[0];
                debug_assert!(!reverse || Some(&seam.point) == track.points.last());
                self.push(seam.point, Role::Travel)?;
                let n = track.widths.len();
                for k in 0..n {
                    let i = if reverse { n - 1 - k } else { k };
                    let before = self.moves.len();
                    self.push(track.points[i + usize::from(!reverse)], role)?;
                    if let Some(m) = self.moves.get_mut(before) {
                        m.width = track.widths[i];
                    }
                }
                continue;
            }
            // Clipper's width on a coincident tip can change the flow
            // steps without changing the boundary. Keep the seam on the
            // designed track and project it onto the new subdivision.
            let pinned = role != Role::Gap && self.seams.pinned(depth, track);
            let (mut path, seam) = if current.index > 0
                && role == Role::InnerWall
                && self.surface.external.detect_walls
                && let Some((_, variant)) = section
                    .clipped_forks
                    .iter()
                    .find(|(level, t)| *level == depth && t.points[0] == track.points[0])
            {
                (variant.clone(), seams::project(variant, seam.point))
            } else {
                (track.clone(), seam)
            };
            let mut start = if !pinned && role == Role::OuterWall && depth == 0 {
                self.seams.insert(current, &mut path, seam)
            } else {
                seam.insert(&mut path)
            };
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
                // On an inclined belt the initial Z drop would drive the
                // nozzle back into the previous layer, including local seams.
                let slope = index > 0
                    && !self.belt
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
                material_right =
                    role != Role::Gap && (opts.clockwise ^ alternate ^ masks.paired_hole);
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
                        &mut path,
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
        let texture = self.wall_texture(current, changed)?;
        let has_texture = texture.is_some();
        let limits = if has_texture { below } else { changed }
            .filter(|_| self.surface.external.detect_walls)
            .map(|lower| {
                crate::bridge::WallSupport::new(
                    lower,
                    self.surface,
                    s.options.nozzle,
                    s.options.inner_width.unwrap_or(self.nominal),
                    current.thickness,
                    s.options.generator == walls::Generator::Arachne,
                    self.wall_cuts,
                )
            });
        let mut unsupported = Vec::new();
        let mut anchored = Vec::new();
        // A wall starts near the preceding wall of its own island, including
        // in nearest-seam mode. Keep holes together across wall depths.
        // Classic traverses the offset hierarchy from children to parent.
        // Reversing the traversal also swaps the order of bore and contour.
        // Arachne instead follows the dependency order of its extrusion lines.
        let holes_first = match s.options.generator {
            walls::Generator::Classic => match s.options.sequence {
                Sequence::InnerOuter => true,
                Sequence::OuterInner => false,
                Sequence::InnerOuterInner => current.index + self.raft_layers == 0,
            },
            walls::Generator::Arachne => order.len() == 1,
        };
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
                let side = t.is_hole() != holes_first;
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
            && texture.as_ref().is_some_and(|t| t.has_hole_texture())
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
        // The last two variable-width loops of a filled frame share a
        // medial branch. Finish that pair before the external boundaries,
        // starting the latter with the bore adjacent to the current loop.
        let split = s.frame_layout == walls::frame::Layout::Split;
        if split {
            // The common middle bead depends on both contours. When
            // printing outside in, finish the bore before the forks.
            passes.sort_by_key(|&((rank, side, pass), _)| {
                let middle = order[pass] + 1 == order.len();
                (
                    rank,
                    middle == (s.options.sequence == Sequence::OuterInner),
                    side,
                    pass,
                )
            });
        } else if s.frame_layout == walls::frame::Layout::Pair
            && order.len() == 2
            && s.options.sequence == Sequence::InnerOuter
        {
            passes.sort_by_key(|&((rank, side, pass), _)| (rank, pass, side ^ (pass == 1)));
        } else {
            passes.sort_by_key(|&(key, _)| key);
        }
        for island in passes.chunk_by(|a, b| a.0.0 == b.0.0) {
            let pair = island.len() == 2 && s.paired_island(island[0].1);
            for group in
                island.chunk_by(|a, b| a.0 == b.0 && !(split && order[a.0.2] + 1 == order.len()))
            {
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
                        single_wall: island.len() == 1,
                        reverse_holes: side != holes_first && steep_holes.contains(&rank),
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
            if matches!(self.wall_cuts, crate::bridge::WallCuts::Bands(Some(_))) {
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
        let role = match solid {
            Solid::Face(role) | Solid::ClippedFace(role) => role,
            Solid::Interior { .. } => Role::Solid,
        };
        if !self.combination.collecting()
            && !region.0.is_empty()
            && let Some(mut parts) = self.local_fill.partition(
                current,
                region,
                Process::default(),
                self.surface,
                role,
            )?
        {
            let original = self.surface;
            // Expanding the halves separately leaves tabs at both ends of a
            // modifier cut. Even a small tab shifts the bounding box used to
            // center the entire spiral. Clip the expanded physical face once
            // for all neighboring patterns sharing that boundary.
            // Likewise, wall overlap must not shorten the dense raster
            // on either side of an internal material boundary.
            let mut clipped = false;
            if parts.len() > 1
                && extra.is_none()
                && matches!(role, Role::Top | Role::Bottom)
                && region == &current.section.fill
                && (parts.iter().any(|p| p.material != parts[0].material)
                    || parts.iter().any(|part| {
                        matches!(
                            if role == Role::Top {
                                part.surface.top.pattern
                            } else {
                                part.surface.bottom.pattern
                            },
                            Pattern::Plane(_)
                        )
                    }))
            {
                let expanded = current.section.expand(region, original.face_overlap, None);
                if let Some(split) = self.local_fill.partition(
                    current,
                    &expanded,
                    Process::default(),
                    original,
                    role,
                )? {
                    parts = split;
                    clipped = true;
                }
            }
            for part in parts {
                self.local_fill.start(role, &part)?;
                self.surface = part.surface;
                let angle = part.process.angle;
                let local_solid = match solid {
                    Solid::Face(_) if clipped => Solid::ClippedFace(role),
                    Solid::Interior { depth, .. } => Solid::Interior {
                        depth,
                        fill_start: self.moves.len(),
                        next_seam: None,
                    },
                    _ => solid,
                };
                // A whole-face override should use the same boundary cache
                // and layout as the corresponding process setting.
                let area = if &part.area == region {
                    region
                } else {
                    &part.area
                };
                self.solid_pass(current, area, local_solid, angle, part.template, extra)?;
                self.local_fill.end();
            }
            self.surface = original;
            Ok(())
        } else {
            self.solid_pass(
                current,
                region,
                solid,
                base_angle,
                self.rotations.solid.get(current.index).copied(),
                extra,
            )
        }
    }

    fn solid_track(&mut self, track: Track, role: Role) -> Result<(), String> {
        self.push(track.points[0], Role::Travel)?;
        let first = self.moves.len();
        for (&point, w) in track.points[1..].iter().zip(track.widths) {
            self.nominal = w;
            self.push(point, role)?;
        }
        if let Some(m) = self.moves.get_mut(first) {
            m.starts_path = true;
        }
        Ok(())
    }

    fn solid_pass(
        &mut self,
        current: &Band,
        region: &Region,
        solid: Solid<'_>,
        base_angle: f64,
        template: Option<f64>,
        extra: Option<&extra::Extra>,
    ) -> Result<(), String> {
        let (role, depth) = match solid {
            Solid::Face(role) | Solid::ClippedFace(role) => (role, combine::Depth::single(current)),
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
        let angle = fixed.or(template).unwrap_or(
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
        let expanded = matches!(solid, Solid::ClippedFace(_));
        let partial_top = !expanded && role == Role::Top && !s.ledge && region != &s.fill;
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
        let mut split_frame = false;
        let mut final_tip = Vec::new();
        let bores = corners::Bores::new(current);
        if density == 100.
            && role == Role::Solid
            && surface.detect_narrow
            && !matches!(pattern, Pattern::Concentric | Pattern::SpiralInset)
        {
            let mut keep = None;
            let raster_angle = (!matches!(pattern, Pattern::Plane(_))).then_some(angle);
            for (i, polygon) in region.iter().enumerate() {
                let gap = s.options.nozzle * s.options.seam_gap / 100.;
                let mut routed = false;
                let raster = raster_angle.is_some();
                let fitted = bores
                    .corner_dot(polygon, width, pitch)
                    .or_else(|| corners::split(&bores, polygon, width, pitch, depth.height, raster))
                    .or_else(|| {
                        let mut tracks = if polygon.interiors().is_empty() {
                            narrow::open_frame(
                                polygon,
                                pitch,
                                width,
                                depth.height,
                                s.options.nozzle,
                            )
                            .or_else(|| {
                                narrow_tracks(
                                    polygon,
                                    pitch,
                                    width,
                                    depth.height,
                                    raster_angle,
                                    0.,
                                    Some(&s.options),
                                )
                            })
                            .or_else(|| {
                                narrow::uniform_elbow(
                                    polygon,
                                    pitch,
                                    width,
                                    depth.height,
                                    &s.options,
                                )
                            })?
                        } else {
                            narrow::frame(
                                polygon,
                                pitch,
                                width,
                                depth.height,
                                s.options.nozzle,
                                raster,
                            )?
                        };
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
                    .or_else(|| {
                        if pattern == Pattern::MonotonicLine {
                            return None;
                        }
                        let mut tracks = walls::tapered_solid(
                            polygon,
                            pitch,
                            width,
                            s.options.nozzle,
                            raster_angle,
                            s.overlap_pitch * overlap / 100.,
                            s.options.generator == walls::Generator::Arachne
                                && s.options.wall_transition_length == 0.,
                        )?;
                        let mut last = self.last;
                        for track in &mut tracks {
                            if track.closed() {
                                seams::cut_nearest(track, last);
                                walls::trim_end(track, gap);
                            }
                            last = *track.points.last()?;
                        }
                        routed = true;
                        Some(tracks)
                    })
                    .or_else(|| narrow::single_strip(polygon, pitch, width, s.options, self.last))
                    .or_else(|| {
                        if extra.is_some() || !std::ptr::eq(region, &s.fill) || region.0.len() != 1
                        {
                            return None;
                        }
                        let distance = s.overlap_pitch * overlap / 100.;
                        let angle = raster_angle?;
                        let (tracks, rest) = if polygon.interiors().is_empty()
                            && !polygon.exterior().is_convex()
                        {
                            narrow::split(polygon, angle, distance, pitch, width, depth.height, s)?
                        } else {
                            let mut result = narrow::frame_rows::split(
                                polygon,
                                angle,
                                distance,
                                pitch,
                                width,
                                s.options.nozzle,
                                (s.options.generator == walls::Generator::Arachne)
                                    .then_some(&bores),
                            )?;
                            if polygon.interiors().is_empty() {
                                for cap in [&mut result.before, &mut result.after] {
                                    cap.retain_mut(|track| {
                                        walls::clip_fill_end(track, gap);
                                        !track.widths.is_empty()
                                    });
                                }
                                final_tip = result.after;
                            } else {
                                let mut last = self.last;
                                for track in &mut result.before {
                                    if track.closed() {
                                        seams::cut_nearest(track, last);
                                        walls::trim_end(track, gap);
                                    }
                                    last = *track.points.last()?;
                                }
                            }
                            routed = true;
                            split_frame = true;
                            (result.before, result.regular)
                        };
                        partial = Some(rest.intersection(&s.material));
                        Some(tracks)
                    });
                if let Some(mut tracks) = fitted {
                    // For a final center line in a contoured roof, the
                    // two short edges define the medial endpoints. The
                    // configured minimum is a pitch, before rounding.
                    if self.contour_plane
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
                        self.solid_track(track, role)?;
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
            let face =
                matches!(role, Role::Bottom | Role::Top) && density == 100. && extra.is_none();
            let whole = face && std::ptr::eq(&*regular, &s.fill);
            let indented = whole && s.raster_fill.is_some();
            // Both triangular and shouldered tips can admit an oblique
            // row in the overlap alone. Require a crossing of the inner
            // contour, using the opened pocket to position the grid.
            let taper = whole
                && s.options.generator == walls::Generator::Arachne
                && matches!(s.fill.0.as_slice(), [poly] if walls::is_tapered_triangle(poly)
                    || s.has_pointed_fill(&regular));
            let clipped = face && s.split_taper;
            let mut area = if expanded {
                Cow::Borrowed(region)
            } else if let Some(split) = partial {
                Cow::Owned(split)
            } else if whole && (taper || clipped || indented && s.fill.0.len() == 1) {
                s.full_clipped_face(overlap)
                    .map_or_else(|| s.open_fill(&regular, overlap), Cow::Borrowed)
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
            } else if pattern == Pattern::SpiralInset {
                self.spiral_inset(
                    &area,
                    pitch,
                    pitch * 100. / density,
                    role,
                    (density > 99.99).then_some(spiral_inset::Solid {
                        nozzle: s.options.nozzle,
                        bores: &bores,
                        overlap: s.overlap_pitch * overlap / 100.,
                    }),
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
                if clipped
                    && whole
                    && area.0.len() == 2
                    && let Some(closed) = s.closed_pockets(&area)
                {
                    area = closed;
                }
                let mut layout = if split_frame {
                    RasterLayout::SplitFrame
                } else if (taper || indented || clipped && whole) && area.0.len() == 1 {
                    RasterLayout::ClippedTaper { shared_grid: false }
                } else if clipped && area.0.len() == 2 {
                    RasterLayout::ClippedTaper {
                        shared_grid: !whole && walls::inset(&area, -s.face_radius()).0.len() == 1,
                    }
                } else {
                    RasterLayout::Centered
                };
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
        for tip in final_tip {
            self.solid_track(tip, role)?;
            self.nominal = width;
        }
        let fill_gaps = match surface.gap_target {
            GapTarget::Nowhere => false,
            GapTarget::TopBottom => role != Role::Solid,
            GapTarget::Everywhere => true,
        };
        // Preserve intentionally open space on textured surfaces.
        if density == 100. && fill_gaps && s.options.gap_fill {
            let mut gaps = region.difference(&solid_footprint(&self.moves[start..], role));
            if expanded {
                gaps = gaps.intersection(&s.fill);
            }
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
                self.bridge_lines(
                    current,
                    path,
                    Role::Bridge,
                    BridgePass::First(contacts.angle(island)),
                    extra,
                )?;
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
        pass: BridgePass,
        extra: Option<&extra::Extra>,
    ) -> Result<(), String> {
        let s = &current.section;
        let old = self.nominal;
        let saved = self.surface;
        let internal = role == Role::InternalBridge;
        // Anchor once against the physical walls. Expanding every modifier
        // separately would double-print the overlap along interior cuts.
        let mut area = if extra.is_none()
            && !std::ptr::eq(region, &s.fill)
            && let Some(strips) = s.expanded_strips(region, self.surface.overlap)
        {
            Cow::Owned(strips)
        } else {
            s.expand(region, self.surface.overlap, extra)
        };
        // Expansion can jump a narrow unbridged strip and leave a
        // disconnected sliver in the wall overlap. Only print islands
        // that cover part of the original bridge.
        if internal && s.physical.is_some() && area.0.len() > 1 {
            internal::retain_covered(area.to_mut(), region);
        }
        // A connected sweep can follow the inner perimeter between
        // the two spans of the first and last split rows. A partial
        // bridge may also have an opening inherited from below.
        let framed = internal
            && s.physical.is_some()
            && extra.is_none()
            && area.0.len() == 1
            && area.0[0].interiors().len() == 1;
        let fitted = framed
            && (current.fit_bridge_bores(&mut area, saved.overlap)
                || region != &s.fill
                || s.options.generator == walls::Generator::Classic);
        let parts = self
            .local_fill
            .partition(current, &area, Process::default(), saved, role)?;
        let layout = if parts.as_ref().is_some_and(|p| p.len() > 1) {
            RasterLayout::PartitionedBridge
        } else if fitted && saved.bridge.density == 100. && parts.is_none() {
            RasterLayout::FittedBore
        } else {
            RasterLayout::Centered
        };
        let first_repeat = self.second.len();
        let mut emit = |local: Option<&local_fill::Part>| -> Result<(), String> {
            let (part, surface) = local.map_or((&*area, saved), |p| (&p.area, p.surface));
            let settings = surface.bridge;
            let (density, offset, second) = if internal {
                (settings.density, settings.angle, settings.second)
            } else {
                let ext = surface.external;
                (ext.density, ext.angle, ext.second)
            };
            let angle = match pass {
                BridgePass::Repeat(angle) => angle,
                BridgePass::First(_) if !settings.relative && offset > 0. => offset,
                BridgePass::First(auto) => auto + offset,
            };
            let bead = surface.bridge_bead(
                internal,
                s.options.nozzle,
                surface.internal_width.unwrap_or(old),
                current.thickness,
            );
            self.surface = surface;
            self.nominal = bead.width;
            let fallback = if let Some(part) = local {
                part.fallback
            } else if internal {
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
                    .or_else(|| {
                        local.map_or_else(
                            || self.rotations.solid.get(current.index).copied(),
                            |part| part.template,
                        )
                    })
                    .unwrap_or(
                        base + self
                            .surface
                            .contour
                            .rotation(current.index + self.raft_layers),
                    )
            });
            if let Some(local) = local {
                self.local_fill.start(role, local)?;
            }
            let result = self.raster_rows(
                part,
                direction,
                bead.spacing * 100. / density,
                role,
                None,
                layout,
            );
            self.local_fill.end();
            self.nominal = old;
            self.surface = saved;
            result?;
            if second && matches!(pass, BridgePass::First(_)) {
                let mask = if part == &*area {
                    region.clone()
                } else {
                    region.intersection(part)
                };
                if !mask.0.is_empty() {
                    self.second
                        .push((role, mask, if internal { angle + 90. } else { angle }));
                }
            }
            Ok(())
        };
        if let Some(parts) = parts {
            for part in parts {
                emit(Some(&part))?;
            }
            // Speed and flow partitions do not split the physical span.
            // Reclip a shared second pass on its own layer. Intersecting
            // each coincident edge again can leave sub-micron solid islands.
            if let Some(&(_, _, angle)) = self.second.get(first_repeat)
                && self.second[first_repeat..]
                    .iter()
                    .all(|(_, _, a)| *a == angle)
            {
                self.second.truncate(first_repeat);
                self.second.push((role, region.clone(), angle));
            }
        } else {
            emit(None)?;
        }
        Ok(())
    }

    fn internal_bridge(
        &mut self,
        current: &Band,
        region: &Region,
        auto_angle: Option<f64>,
        extra: Option<&extra::Extra>,
    ) -> Result<(), String> {
        let mut fill = |mask: &Region, angle: f64| {
            self.bridge_lines(
                current,
                mask,
                Role::InternalBridge,
                BridgePass::First(angle),
                extra,
            )
        };
        if let Some(angle) = auto_angle {
            fill(region, angle)?;
        } else {
            for poly in region {
                let bounds = poly.bounding_rect().ok_or(INVALID)?;
                let angle = if current.local_insert.is_some()
                    && let Some(edge) = poly
                        .exterior()
                        .lines()
                        .max_by(|a, b| a.dx().hypot(a.dy()).total_cmp(&b.dx().hypot(b.dy())))
                {
                    edge.dy().atan2(edge.dx()).to_degrees().rem_euclid(180.)
                } else if bounds.width() < bounds.height() {
                    0.
                } else {
                    90.
                };
                fill(&MultiPolygon(vec![poly.clone()]), angle)?;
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
    ) -> Result<(Region, Option<PendingAnchor>), String> {
        let Some(parts) = self.local_fill.partition(
            current,
            region,
            Process::default(),
            self.surface,
            Role::Solid,
        )?
        else {
            return self.anchor_pass(current, region, selection, chain, None);
        };
        if let [part] = parts.as_slice() {
            return self.anchor_pass(current, region, selection, chain, Some(part));
        }
        // Each solid profile supports its own bridge ends. Do not join rings
        // with different bead widths or speeds into a single deferred path.
        let mut cores = Vec::with_capacity(parts.len());
        for part in &parts {
            let (core, _) = self.anchor_pass(current, &part.area, selection, false, Some(part))?;
            cores.push(core);
        }
        Ok((geo::algorithm::bool_ops::unary_union(&cores), None))
    }

    fn anchor_pass(
        &mut self,
        current: &Band,
        region: &Region,
        selection: Option<&Region>,
        chain: bool,
        profile: Option<&local_fill::Part>,
    ) -> Result<(Region, Option<PendingAnchor>), String> {
        let mut pending = None;
        let old = self.nominal;
        // The support ring is a solid path even when emitted after
        // the sparse rows. Keep its profile with the deferred track.
        let mut rate = None;
        let mut width = self.surface.internal_width.unwrap_or(old);
        if let Some(part) = profile {
            width = part.surface.internal_width.unwrap_or(old);
            self.local_fill.start(Role::Solid, part)?;
            rate = Some(self.local_fill.rate_id(Role::Solid));
        }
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
                    // This loop bounds the sparse opening. Traverse it as a
                    // hole, independent of the polygon kernel's winding.
                    if polygon.signed_area() > 0. {
                        points.reverse();
                    }
                    pending = Some(PendingAnchor {
                        ring: Track::uniform(points, self.nominal),
                        rate,
                    });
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
        self.local_fill.end();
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

    fn layer_pass<'a>(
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
            || self.local_fill.has_texture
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
        // A density cut can turn a closed bore into two open edges.
        // Recover the innermost wall's tangencies before that cut so
        // both sides use the same corner when checking bridge clearance.
        let mut fitted;
        let fill = if !s.spans.is_empty()
            && s.options.generator == walls::Generator::Arachne
            && self.local_fill.local_density(current.index)
            && fill.iter().any(|poly| !poly.interiors().is_empty())
        {
            let bores = corners::Bores::sparse(current);
            fitted = fill.clone();
            let mut changed = false;
            for poly in &mut fitted {
                changed |= bores.fit(poly, 0., 0.);
            }
            if changed { &fitted } else { fill }
        } else {
            fill
        };
        let (shell_process, local_sparse) =
            self.local_fill.split_solids(current, fill, p, surface)?;
        let measure = self
            .local_fill
            .measure_locally(current.index, surface.min_sparse_area);
        let mut shell_surface = surface;
        shell_surface.contour.enabled = self.contour_plane;
        if measure {
            shell_surface.min_sparse_area = 0.;
        }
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
            shell_process,
            shell_surface,
            self.nominal,
        );
        let split_density = local_sparse.is_some();
        if !full {
            if let Some(sparse) = local_sparse {
                core = Some(match core {
                    Some(shell) => shell.intersection(&sparse),
                    None => sparse,
                });
            }
            if measure && !self.local_fill.early_measurement(p) {
                let sparse = core.as_ref().unwrap_or(fill);
                let promoted = self
                    .local_fill
                    .small_islands(current, sparse, p, surface, n)?;
                if !promoted.0.is_empty() {
                    core = Some(sparse.difference(&promoted));
                }
            }
            if let Some(insert) = current.local_insert.as_deref() {
                core = Some(core.as_ref().unwrap_or(fill).difference(insert));
            }
        }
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
        let source = internal::SupportRows::new(
            p,
            self.sparse_pitch,
            current
                .index
                .checked_sub(1)
                .is_some_and(|i| self.local_fill.redirects_rows(i)),
            || {
                full && matches!(
                    &unsupported,
                    Some(internal::Below::Selected { plan, uncombined: Some(_) }) if plan == fill
                )
            },
        );
        let shared_angle = self.clearance.painted_angle;
        if let Some(angle) = shared_angle {
            bridge_angle = Some(angle);
        }
        let mut anchor_pockets = |plan: &mut Region, sparse: &Region, rows: &[Move]| {
            if shared_angle.is_none()
                && let Some(angle) = &mut bridge_angle
            {
                internal::anchor_pockets(plan, sparse, rows, angle, surface, current, source);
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
        } else if source.forecast()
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
        let mut iron = local_fill::IronPlan::new(self, current, n)?;
        if let Some(region) = solid {
            let fill_start = self.moves.len();
            // Partition the solid mask. A single-layer membrane gets the
            // bottom treatment, and neither face is printed again as core.
            let mut inside = Cow::Borrowed(region);
            for (role, count, adjacent) in
                [(Role::Bottom, p.bottom, below), (Role::Top, p.top, above)]
            {
                if !current.face_enabled(role, count)
                    || inside.0.is_empty()
                    || adjacent.is_some_and(|b| Rc::ptr_eq(b, s))
                {
                    continue;
                }
                let exposed = if let Some(neighbor) = adjacent {
                    let mut visible = inside.difference(neighbor.outline());
                    // A small overhanging crack on the terminal face is
                    // printed as top skin, rather than a separate bridge.
                    if role == Role::Bottom
                        && above.is_none()
                        && current.face_enabled(Role::Top, p.top)
                        && !visible.0.is_empty()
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
                let limit = current.face_limit(role);
                let exposed = if let Some(active) = &limit {
                    Cow::Owned(exposed.intersection(active))
                } else {
                    exposed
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
                            let mut rest = inside.difference(&claim);
                            discard_roundoff(&mut rest);
                            inside = Cow::Owned(rest);
                        }
                        continue;
                    }
                }
                self.solid_region(current, &exposed, Solid::Face(role), base, extra.as_ref())?;
                if role != Role::Top || surface.top.density > 0. {
                    iron.record(role, &exposed);
                }
                inside = Cow::Owned(if adjacent.is_none() && limit.is_none() {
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
                    self.bridge_lines(
                        current,
                        &overlap,
                        role,
                        BridgePass::Repeat(angle),
                        extra.as_ref(),
                    )?;
                    let mut rest = inside.difference(&mask);
                    discard_roundoff(&mut rest);
                    crate::dimensions::clean_offset(&mut rest);
                    inside = Cow::Owned(rest);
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
                        // A narrow closed strip around a bridge cannot carry
                        // a separate solid line. Avoid tiny crosswise strokes
                        // between the bridge and the neighboring perimeter.
                        if s.physical.is_some() && surface.detect_narrow {
                            let radius = 0.5 * s.options.min_feature_size * s.options.nozzle / 100.;
                            if radius > 0. {
                                rest.0.retain(|piece| {
                                    piece.interiors().is_empty()
                                        || !walls::inset(&MultiPolygon(vec![piece.clone()]), radius)
                                            .0
                                            .is_empty()
                                });
                            }
                        }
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
            if let combine::Stage::Collect { solid, .. } = &mut self.combination {
                *solid = inside.into_owned();
            } else if !inside.0.is_empty() {
                // Evaluate the next seam from each possible exit only when
                // the current solid is the last operation on this layer.
                let next_seam = if full
                    && fill_start < self.moves.len()
                    && deferred.is_empty()
                    && !s.options.infill_first
                    && !iron.active()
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
                    iron.record(Role::Solid, &part);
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
            let upper_surface = self.surface;
            self.surface.overlap = sparse_overlap;
            let surface = self.surface;
            let mut pending = None;
            let anchored = if let Some(next) = next_layer
                && let Some(target) = internal::roof(next, neighbors, n, p, surface).or_else(|| {
                    if self.clearance.painted_roof.is_empty()
                        || self
                            .local_fill
                            .measure_locally(next.index, upper_surface.min_sparse_area)
                    {
                        return None;
                    }
                    self.clearance
                        .small_roof(next, n, p, upper_surface)
                        .map(Cow::Owned)
                }) {
                let mut plan = if self.clearance.painted_roof.is_empty() {
                    internal::select(
                        s,
                        region,
                        &expanded,
                        &target,
                        next,
                        surface,
                        &self.clearance,
                    )
                } else {
                    // Test disconnected colors independently. Expansion into
                    // a neighboring color's walls would add a false landing
                    // loop on the sparse layer and bridge a supported rim.
                    // Measure clearance against the actual innermost wall.
                    // A square hole would lose the four fillets where the
                    // round bridge bead still fits across a narrow frame.
                    let mut pocket = Cow::Borrowed(expanded.as_ref());
                    current.fit_bridge_bores(&mut pocket, surface.overlap);
                    let mut selected = Region::empty();
                    for section in &self.clearance.painted_roof {
                        if !section.fill.intersects(target.as_ref()) {
                            continue;
                        }
                        let patch = section.fill.intersection(target.as_ref());
                        let mask = internal::select(
                            s,
                            region,
                            &pocket,
                            &patch,
                            next,
                            surface,
                            &self.clearance,
                        );
                        if !mask.0.is_empty() {
                            selected.0.extend(mask.intersection(&section.fill).0);
                        }
                    }
                    selected
                };
                // Across a stepped bore the upper roof reaches past the
                // sparse rim. Keep that landing on the solid shoulder
                // and anchor only the edges that touch a lower perimeter.
                let stepped = !s.spans.is_empty() && split_density;
                let patch = next.local_insert.is_some() || next.split_shells();
                let partial_insert = patch
                    && !plan.0.is_empty()
                    && *region == s.fill
                    && next.section.fill == s.fill
                    && *target != s.fill;
                let hollow_insert = partial_insert
                    && p.density == 0
                    && !self.local_fill.local_density(current.index);
                if hollow_insert {
                    // With no underlying grid the bridge must stay on the
                    // selected patch, including the edge facing the void.
                    plan = plan.intersection(target.as_ref());
                } else if partial_insert {
                    self.land_insert(current, p, &target, &expanded, &mut plan, None)?;
                }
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
                let partial_anchor = next.extra_solid
                    || patch
                    || sloped_roof
                    || stepped
                    || !self.clearance.painted_roof.is_empty();
                if !partial_anchor && plan != *region {
                    plan = plan.intersection(region);
                    if *region == s.fill
                        && next.section.fill == s.fill
                        && let Some(supported) = self.land_step(current, &plan, p)
                    {
                        plan = supported;
                    }
                }
                let result = if let Some(landing) = &self.clearance.painted_landing {
                    // A second material below the landing may not have
                    // selected the bridge itself. Support only the outer
                    // perimeter reached by the common scan.
                    let mask = landing.intersection(expanded.as_ref());
                    if mask.0.is_empty() {
                        None
                    } else {
                        Some(self.anchor(current, &expanded, Some(&mask), false)?.0)
                    }
                } else if plan.0.is_empty() {
                    None
                } else if hollow_insert {
                    // A void has no rows to support the free edge. Close
                    // the landing loop around the whole bridge footprint.
                    let width = surface.internal_width.unwrap_or(self.nominal);
                    let patch = walls::inset(&plan, -width).intersection(expanded.as_ref());
                    let (inside, _) = self.anchor(current, &patch, None, false)?;
                    Some(expanded.difference(&patch.difference(&inside)))
                } else if partial_anchor && (plan != *region || *region != s.fill) {
                    let selection = current.bridge_anchor(
                        next,
                        &plan,
                        region,
                        surface,
                        extra.as_ref(),
                        p.bottom > 0
                            && (self.clearance.painted_roof.is_empty()
                                || !next
                                    .section
                                    .fill
                                    .difference(s.support_outline())
                                    .0
                                    .is_empty()),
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
                let sample = p.pattern.sample_strokes()
                    || internal::SupportRows::new(
                        p,
                        self.sparse_pitch,
                        self.local_fill.redirects_rows(current.index),
                        || {
                            let [roof] = plan.0.as_slice() else {
                                return false;
                            };
                            // A rotated roof still needs the supporting rows
                            // before the anchor loop clips their ends.
                            roof.interiors().is_empty()
                                && walls::rectangular_ring(roof.exterior()).is_some()
                                && plan == s.fill
                                && *region == s.fill
                                && next.section.fill == s.fill
                        },
                    )
                    .forecast();
                let needs_rows =
                    (sample || p.pattern.zag() || !matches!(self.combination, combine::Stage::Off))
                        && p.pattern != Infill::Concentric
                        && plan
                            .iter()
                            .flat_map(|area| area.interiors())
                            .any(|hole| walls::box_bounds(hole).is_some());
                let needs_angle = sample
                    && !p.pattern.turning()
                    && surface.bridge.fixed_angle().is_none()
                    && self.clearance.painted_landing.is_none();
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
                        self.local_pass(
                            current,
                            forecast,
                            if sample || p.pattern.zag() {
                                &expanded
                            } else {
                                result.as_ref().unwrap_or(&expanded)
                            },
                            combine::Depth::single(current),
                            SparsePass::Forecast,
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
            if iron.solid() && anchored.is_some() && !self.combination.collecting() {
                // A bridge anchor is solid infill even when its centre
                // remains sparse. Iron the printed rim only.
                iron.record(Role::Solid, &expanded.difference(sparse));
            }
            if let combine::Stage::Collect { sparse: mask, .. } = &mut self.combination {
                *mask = sparse.clone();
                self.surface.overlap = upper_surface.overlap;
                return Ok(());
            }
            let start = self.moves.len();
            for (part, depth) in self.combination.split(current, Role::Sparse, sparse) {
                self.local_pass(
                    current,
                    p,
                    &part,
                    depth,
                    if pending.is_some() {
                        SparsePass::ChainAnchor
                    } else {
                        SparsePass::Print
                    },
                )?;
            }
            if let Some(anchor) = pending {
                if let Some(rate) = anchor.rate {
                    self.local_fill.resume(Role::Solid, rate);
                }
                self.chain_anchor(start, anchor.ring, s.options)?;
                self.local_fill.end();
            }
            self.surface.overlap = upper_surface.overlap;
        }
        if s.options.infill_first {
            self.emit_extra(extra.as_ref())?;
            deferred = self.perimeters(current, previous)?;
        }
        self.overhang_loops(current, deferred, previous)?;
        iron.emit(self, current, fill, above, p.angle, rotation)
    }

    fn sparse_pass(
        &mut self,
        current: &Band,
        p: Process,
        sparse: &Region,
        depth: combine::Depth,
        pass: SparsePass,
        layout: local_fill::Layout,
    ) -> Result<(), String> {
        let surface = self.surface;
        let sparse_angle = layout.template;
        let start = self.moves.len();
        let group = (current.index + self.raft_layers) / depth.count;
        let rotation = surface.contour.rotation(group);
        let nominal = self.nominal;
        // An explicit first-layer width governs the extrusion. Orca still
        // lays out the grid using the fill region's normal sparse pitch.
        if current.index != 0 || !self.first_width_override {
            self.nominal = surface.sparse_width.unwrap_or(nominal);
        }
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
        let stitch = pass != SparsePass::Forecast;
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
            pattern if pattern.zag() => {
                self.zag_rows(current, sparse, p, direction, bead, &layout.zones)?
            }
            Infill::Line => self.line_fill(current, sparse, direction, spacing, bead, stitch)?,
            Infill::Lightning => self.lightning_pass(current, sparse, bead, spacing)?,
            pattern if pattern.octree() => self.cubic_sections(current, sparse, bead, group)?,
            pattern if pattern.periodic_surface() || pattern.honeycomb() => {
                self.periodic(current, sparse, p, direction, stitch, depth.count)?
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
                self.multiline(sparse, &bands, current, layout.partitioned)?;
            }
            Infill::Rectilinear | Infill::Aligned => {
                // A fixed raster and its support ring need the same endpoint
                // order for equivalent angles such as 0 and 180 degrees.
                self.raster_rows(
                    sparse,
                    if pass == SparsePass::ChainAnchor {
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
            pattern => self.crossed_rows(sparse, pattern, direction, spacing, stitch, current)?,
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
            // The concentric ironing fill erodes by 1.5 pitches and
            // expands back by half a pitch. This removes unprintable
            // centres and splits narrow necks before the next lap.
            let next = if role == Role::Ironing {
                let inner = walls::inset(&current, 1.5 * spacing);
                let mut next = walls::inset(&inner, -0.5 * spacing);
                crate::dimensions::clean_offset(&mut next);
                next
            } else {
                walls::inset(&current, spacing)
            };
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
        let mut origin = self.frames.center();
        for (index, ring) in rings.into_iter().enumerate() {
            self.nominal = if index == core_index {
                core.unwrap_or(original)
            } else {
                original
            };
            let n = ring.0.len() - 1;
            // Ironing loops are ordered before the travel to the first
            // stroke. A centred rectangle starts at its lower right.
            let start = (0..n)
                .min_by(|&a, &b| {
                    let p = ring.0[a];
                    let q = ring.0[b];
                    if role == Role::Ironing {
                        let delta = length(origin, p.into()) - length(origin, q.into());
                        if delta.abs() < EPS {
                            return p.y.total_cmp(&q.y).then_with(|| q.x.total_cmp(&p.x));
                        }
                        return delta.total_cmp(&0.);
                    }
                    length(self.last, p.into()).total_cmp(&length(self.last, q.into()))
                })
                .ok_or(INVALID)?;
            origin = ring.0[start].into();
            self.push(origin, Role::Travel)?;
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
            if role == Role::Ironing
                && (!polygon.interiors().is_empty()
                    || walls::box_bounds(polygon.exterior()).is_none())
            {
                // Ironing uses a fixed half-step phase and a three-pitch
                // turn limit. Clip each row against both sides of holes.
                let origin = [
                    center[0] - sin * spacing * 0.5,
                    center[1] + cos * spacing * 0.5,
                ];
                let grid = anchors::Grid::model(origin, angle, spacing, spacing);
                self.face_rows(polygon, &grid, role, true)?;
                continue;
            }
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
            if matches!(layout, RasterLayout::ClippedTaper { shared_grid: true }) {
                for part in region {
                    for p in &part.exterior().0 {
                        let y = p.y * cos - p.x * sin;
                        low = low.min(y);
                        high = high.max(y);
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
            // FillRectilinear offsets the first full row by half a scaled
            // epsilon. At a shared cut it selects a single boundary row.
            let phase = if fixed_bridge && matches!(layout, RasterLayout::PartitionedBridge) {
                0.00005
            } else {
                0.
            };
            let origin = center[1] * cos - center[0] * sin
                + if fixed_bridge {
                    spacing * 0.5 + phase
                } else {
                    0.
                };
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
            let contour_rows = self.contour_plane
                && role == Role::Top
                && dense
                && sin.abs().min(cos.abs()) < EPS
                && polygon.interiors().is_empty()
                && walls::box_bounds(polygon.exterior()).is_some();
            // In a pointed pocket the first and last strokes have
            // different lengths. Anchor the first at half the capped
            // pitch just as in the full-density rectilinear scan.
            let tapered_rows = if dense && matches!(role, Role::Top | Role::Bottom) {
                narrow::tapered_rows(polygon, bead_pitch, sin, cos)
            } else {
                None
            };
            let clipped = matches!(layout, RasterLayout::ClippedTaper { .. });
            let cap_rows = contour_rows || tapered_rows.is_some() || clipped;
            let pitch = if cap_rows {
                pitch.min(spacing * 1.2)
            } else {
                pitch
            };
            let margin = if cap_rows {
                pitch * 0.5 + 0.00005
            } else if shared || fixed_bridge {
                origin + first * pitch - low
            } else {
                ((high - low) - pitch * (rows - 1) as f64) * 0.5
            };
            if dense && !role.is_bridge() {
                self.nominal = original_width + (pitch - spacing).clamp(0., spacing * 0.2);
            }
            if concave || clipped || matches!(layout, RasterLayout::SplitFrame) {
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
                if clipped || self.moves.len() != start {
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
            let normal_trim = self.vase && fixed_sweep && pattern == Pattern::MonotonicLine
                || tapered_rows.is_some_and(|taper| taper.flat_tip);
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
            // Keep a connected monotonic face in scan order even if
            // the wall seam is nearer to the final row. At a bore,
            // finish both strips before the first full row beyond it.
            // The broad cap is the only end where both strokes of a
            // tapered two-row face can share a short, straight turn.
            let cap_turn = tapered_rows.filter(|_| rows == 2 && pattern == Pattern::Monotonic);
            let fixed_sweep = fixed_sweep || caps.is_some() || cap_turn.is_some();
            let mut columns = 0;
            let mut reverse_spans = false;
            let start_high =
                !fixed_sweep && -self.last[0] * sin + self.last[1] * cos > (high + low) * 0.5;
            for step in 0..rows {
                let row = if start_high { rows - 1 - step } else { step };
                let scan = low + margin + row as f64 * pitch;
                if tapered_rows.is_some_and(|taper| (scan - 0.5 * (low + high)).abs() > taper.reach)
                {
                    continue;
                }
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
                let cap = caps
                    .as_ref()
                    .filter(|_| hits.len() == 4)
                    .and_then(|b| b.route(scan, pitch));
                let spans = if cap.is_some() { 1 } else { hits.len() / 2 };
                if (normal_trim || caps.is_some()) && columns != spans {
                    // Finish each split strip before continuing with
                    // full-width rows on the far side of the opening.
                    for strip in strips.drain(..) {
                        for (j, (a, b)) in strip.into_iter().enumerate() {
                            self.span(a, b, role, if j == 0 { None } else { turn })?;
                        }
                    }
                    pending = 0;
                    columns = spans;
                    reverse_spans = columns > 1
                        && length(self.last, restore(hits[0], scan))
                            > length(self.last, restore(*hits.last().unwrap(), scan));
                }
                if let Some(mut route) = cap {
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
                            let (entry, exit) = if cap_turn.is_some_and(|taper| taper.wide_at_end) {
                                (a, b)
                            } else {
                                (b, a)
                            };
                            self.push(entry, Role::Travel)?;
                            self.push(exit, role)?;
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
    fn clipped_faces_recheck_overlap_and_local_grid_edits() {
        let mut section =
            Section::test_section(vec![square(0., 10.)], 0.4, 0.36, 1, WallSettings::default())
                .unwrap();
        let pair = |gap| {
            MultiPolygon(vec![
                geo::Rect::new((1., 1.), (4., 4.)).to_polygon(),
                geo::Rect::new((4. + gap, 1.), (8., 4.)).to_polygon(),
            ])
        };
        section.fill = pair(0.35);
        let area = section.full_clipped_face(25.).unwrap();
        assert_eq!(area.0.len(), 2);
        let joined = section.closed_pockets(area).unwrap();
        assert_eq!(joined.0.len(), 1);
        assert!(section.full_clipped_face(15.).is_none());
        assert!(section.closed_pockets(&pair(1.)).is_none());
        let top = section.full_clipped_face(25.).unwrap();
        assert!(std::ptr::eq(area, top));
        assert!(std::ptr::eq(
            &*joined,
            &*section.closed_pockets(top).unwrap()
        ));
    }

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
            shells: None,
            local_insert: None,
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
                internal::SupportRows::Known,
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

    fn test_paths() -> Paths {
        Paths {
            contour_plane: false,
            local_fill: Default::default(),
            fuzzy_paint: None,
            resonance: false,
            wall_cuts: crate::bridge::WallCuts::Bands(None),
            vase: false,
            belt: false,
            seams: Default::default(),
            adaptive: Default::default(),
            lightning: Default::default(),
            octrees: Default::default(),
            frames: origins::Frames::single(geo::Rect::new((0., 0.), (0., 0.)), 0.01),
            smoothing: Default::default(),
            combination: Default::default(),
            rotations: Default::default(),
            supported_bottom: false,
            tour: Default::default(),
            routes: Default::default(),
            span_cache: Default::default(),
            solid_density: 100.,
            raft_layers: 0,
            raft_lift: 0.,
            last: [0., 0.],
            nominal: 0.4,
            layer_height: 0.2,
            first_width_override: false,
            sparse_pitch: crate::job::bead_pitch(0.4, 0.2),
            surface: Surface::default(),
            clearance: Default::default(),
            sparse_below: None,
            second: Vec::new(),
            remaining: 1000,
            moves: vec![],
        }
    }

    #[test]
    fn sparse_rows_extend_across_a_split_inset_but_stop_at_a_bore() {
        let grid = anchors::Grid::model([0., 0.], 0., 2., 0.4);
        let neck = Polygon::new(
            vec![
                (0., -0.5),
                (2., -0.5),
                (2., -0.1),
                (3., -0.1),
                (3., -0.5),
                (5., -0.5),
                (5., 0.5),
                (3., 0.5),
                (3., 0.1),
                (2., 0.1),
                (2., 0.5),
                (0., 0.5),
            ]
            .into(),
            vec![],
        );
        let bore = Polygon::new(
            geo::Rect::new((0., -0.4), (5., 0.4))
                .to_polygon()
                .into_inner()
                .0,
            vec![
                geo::Rect::new((2., -0.1), (3., 0.1))
                    .to_polygon()
                    .into_inner()
                    .0,
            ],
        );
        for limit in [0., f64::INFINITY] {
            for (poly, expected) in [
                (&neck, &[(0.02, 4.98)][..]),
                (&bore, &[(0.02, 1.98), (3.02, 4.98)][..]),
            ] {
                let mut out = test_paths();
                out.sparse_rows(poly, &grid, limit, None).unwrap();
                let mut spans: Vec<_> = out
                    .moves
                    .iter()
                    .filter(|m| m.extrude)
                    .map(|m| (m.from[0].min(m.to[0]), m.from[0].max(m.to[0])))
                    .collect();
                spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                assert_eq!(spans.len(), expected.len(), "{limit} {spans:?}");
                for ((a, b), (lo, hi)) in spans.iter().zip(expected) {
                    assert!(
                        (a - lo).abs() < 1e-5 && (b - hi).abs() < 1e-5,
                        "{limit} {spans:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn indented_face_reuses_only_the_complete_mask_at_the_same_overlap() {
        let options = WallSettings {
            generator: walls::Generator::Arachne,
            wall_transition_length: 0.,
            ..WallSettings::default()
        };
        let outline = vec![
            [9.86, 0.],
            [10.14, 0.],
            [11.175, 20.],
            [8.825, 20.],
            [9.86, 0.],
        ];
        let section = Rc::new(
            Section::test_section(
                vec![outline],
                0.4,
                crate::job::bead_pitch(0.4, 0.2),
                2,
                options,
            )
            .unwrap(),
        );
        assert!(section.raster_fill.is_some());
        let bottom = Band {
            section: section.clone(),
            ..band(0, 20.)
        };
        let top = Band {
            section: section.clone(),
            ..band(9, 20.)
        };
        let mut out = test_paths();
        // A separate mask is not interchangeable with the whole face.
        let partial = section
            .fill
            .intersection(&geo::Rect::new((0., 17.), (20., 20.)).to_polygon());
        assert!(!partial.0.is_empty() && partial != section.fill);
        out.solid_region(&bottom, &partial, Solid::Face(Role::Bottom), 0., None)
            .unwrap();
        assert!(section.clipped_face.get().is_none());
        out.solid_region(&bottom, &section.fill, Solid::Face(Role::Bottom), 0., None)
            .unwrap();
        let face = section.clipped_face.get().unwrap();
        assert_eq!(
            face.area,
            *section.expand(&section.fill, out.surface.face_overlap, None)
        );
        out.solid_region(&top, &section.fill, Solid::Face(Role::Top), 0., None)
            .unwrap();
        assert!(out.moves.iter().any(|m| m.extrude && m.role == Role::Top));
        assert!(std::ptr::eq(
            &face.area,
            section.full_clipped_face(out.surface.face_overlap).unwrap()
        ));
        assert!(section.full_clipped_face(out.surface.overlap).is_none());
        assert_ne!(
            face.area,
            *section.expand(&section.fill, out.surface.overlap, None)
        );
    }

    #[test]
    fn step_only_solidifies_exposed_material() {
        let mut out = test_paths();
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
