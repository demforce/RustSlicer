//! Grouped sparse lines. Construct the lattice in its local frame, then
//! offset the whole set of centerlines so adjacent passes follow the bends.
use super::{
    Hit, Infill, Link, Paths, Point2, Region, Role, close_gaps, connect, length, sweeps, walls,
};
use crate::toolpath::{LIMIT, periodic::HatchTie};
use geo::{
    Area, BooleanOps, Buffer, Coord, Euclidean, Length, Line, LineString, MultiLineString, Polygon,
    Simplify,
    algorithm::buffer::{BufferStyle, LineCap, LineJoin},
};
use rstar::PointDistance;
use rstar::{RTree, primitives::GeomWithData};
use std::f64::consts::{FRAC_1_SQRT_2, SQRT_2};

pub(in crate::toolpath) struct Bands {
    pub pattern: Infill,
    pub angle: f64,
    pub spacing: f64,
    pub bead: f64,
    pub group: usize,
    pub z: f64,
    pub count: u8,
}

// Two orthogonal axes in model coordinates. A reflection interchanges
// the two turns of the grid without changing the lattice origin.
struct Frame {
    center: Point2,
    x: Point2,
    y: Point2,
    min: Point2,
    max: Point2,
}

impl Frame {
    fn new(poly: &Polygon, center: Point2, angle: f64, transpose: bool) -> Self {
        let (s, c) = angle.to_radians().sin_cos();
        let (mut x, mut y) = ([c, s], [-s, c]);
        if transpose {
            std::mem::swap(&mut x, &mut y);
        }
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for p in poly.exterior().coords() {
            for (i, u) in [x, y].into_iter().enumerate() {
                let t = (p.x - center[0]) * u[0] + (p.y - center[1]) * u[1];
                min[i] = min[i].min(t);
                max[i] = max[i].max(t);
            }
        }
        Self {
            center,
            x,
            y,
            min,
            max,
        }
    }
    fn at(&self, x: f64, y: f64) -> Coord {
        Coord {
            x: self.center[0] + self.x[0] * x + self.y[0] * y,
            y: self.center[1] + self.x[1] * x + self.y[1] * y,
        }
    }
}

// One side of a cubic cell is bounded by the layer plane and five
// inclined or horizontal faces. Evaluate the envelope only where its
// active face can change. This also handles a vanishing central flat.
fn cubic_cell(period: f64, h: f64, w: f64, phase: f64) -> Vec<Point2> {
    let s = 3_f64.sqrt();
    let floor = (phase - w * 0.5).clamp(0., h - w) + w;
    let top = h.min(floor + h - 2. * w);
    let faces = [
        (s, phase),
        (1. / s, h - (h - phase) / 3. - w / s),
        (0., top),
        (-1. / s, h + (h + phase) / 3. - w / s),
        (-s, phase + s * period),
        (0., floor),
    ];
    let mut xs = vec![0., period];
    for (i, (a, b)) in faces.iter().copied().enumerate() {
        for &(c, d) in &faces[..i] {
            if a != c {
                let x = (d - b) / (a - c);
                if x > 0. && x < period {
                    xs.push(x);
                }
            }
        }
    }
    xs.sort_unstable_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    let line: LineString = xs
        .into_iter()
        .map(|x| {
            let y = faces[..5]
                .iter()
                .map(|(a, b)| a * x + b)
                .fold(top, f64::min);
            [x, y.max(floor)]
        })
        .collect();
    line.simplify(1e-6).0.into_iter().map(Into::into).collect()
}

impl Bands {
    fn lines(
        &self,
        source: &Polygon,
        origin: Point2,
        surface: &crate::surface::Surface,
        mut budget: usize,
    ) -> Result<MultiLineString, String> {
        let n = f64::from(self.count);
        let w = self.bead * n;
        let step = self.spacing * n;
        let max_row = budget;
        let mut lines = Vec::new();
        let mut add = |line: LineString| -> Result<(), String> {
            budget = budget.checked_sub(line.0.len()).ok_or(LIMIT)?;
            lines.push(line);
            Ok(())
        };
        if matches!(
            self.pattern,
            Infill::Rectilinear | Infill::Aligned | Infill::QuarterCubic
        ) || self.pattern.lateral()
        {
            let (period, passes) = sweeps(self.pattern, self.z, step, w, surface);
            for (rotation, shift) in passes {
                let f = Frame::new(source, origin, self.angle + rotation, false);
                let first = ((f.min[1] + self.bead + 0.0001 + shift) / period).ceil() as i64;
                let last = ((f.max[1] - self.bead - 0.0001 + shift) / period).floor() as i64;
                for k in first..=last {
                    let y = k as f64 * period - shift;
                    add(LineString(vec![
                        f.at(f.min[0] - w, y),
                        f.at(f.max[0] + w, y),
                    ]))?;
                }
            }
            return Ok(MultiLineString(lines));
        }

        let grid = self.pattern == Infill::Grid;
        let angle = if grid {
            135.
        } else {
            180. + 120. * (self.group % 3) as f64
        };
        let f = Frame::new(
            source,
            origin,
            self.angle + angle,
            grid && self.group % 2 == 1,
        );
        let s = 3_f64.sqrt();
        let p = 2. * step * if grid { SQRT_2 } else { s };
        let h = if grid { p * 0.5 } else { p * s * 0.5 };
        let d = self.z * FRAC_1_SQRT_2;
        let phase = (-3. * d).rem_euclid(h);
        let half = 0.5 * w;
        let (offset, motif, other) = match self.pattern {
            Infill::Grid => (
                0.,
                vec![
                    [half, half],
                    [h - half, h - half],
                    [h + half, h - half],
                    [p - half, half],
                ],
                None,
            ),
            Infill::Triangles => {
                let q = w / s;
                (
                    0.,
                    vec![
                        [q, w],
                        [p * 0.5 - q, h - w],
                        [p * 0.5 + q, h - w],
                        [p - q, w],
                    ],
                    None,
                )
            }
            Infill::Stars => {
                let cell = vec![
                    [p * 0.25 - w, h],
                    [p * 0.25 + half, h - s * half],
                    [p * 0.5 - half / s, h * 0.5 + half],
                    [p * 0.5 + half / s, h * 0.5 + half],
                    [p * 0.75 - half, h - s * half],
                    [p * 0.75 + w, h],
                ];
                (h / 6., cell.clone(), Some(cell))
            }
            Infill::Cubic => (
                (-2. * d).rem_euclid(2. * h) - phase,
                cubic_cell(p, h, w, phase),
                Some(cubic_cell(p, h, w, h - phase)),
            ),
            _ => unreachable!(),
        };
        let left = ((f.min[0] - w) / p).floor() as i64 - 1;
        let right = ((f.max[0] + w) / p).ceil() as i64;
        let first = ((f.min[1] - w - offset) / h).floor() as i64;
        let last = ((f.max[1] + w - offset) / h).floor() as i64;
        if (right - left + 1) as usize > max_row / motif.len() {
            return Err(LIMIT.into());
        }
        for k in first..=last {
            let y = offset + k as f64 * h;
            let odd = k % 2 != 0;
            if self.pattern == Infill::Triangles {
                add(LineString(vec![
                    f.at(f.min[0] - w, y),
                    f.at(f.max[0] + w, y),
                ]))?;
            }
            let shift = if odd && other.is_some() { p * 0.5 } else { 0. };
            for (idx, cell) in std::iter::once(&motif).chain(&other).enumerate() {
                let flip = idx == 1 || odd && other.is_none();
                let mut row = vec![];
                for j in left..=right {
                    let x = j as f64 * p + shift;
                    for &[u, v] in cell {
                        row.push(f.at(x + u, y + if flip { h - v } else { v }));
                    }
                }
                add(LineString(row).simplify(1e-6))?;
            }
        }
        Ok(MultiLineString(lines))
    }
}

pub(in crate::toolpath) fn outlines(
    lines: MultiLineString,
    count: u8,
    bead: f64,
    budget: usize,
) -> Result<MultiLineString, String> {
    let mut paths = Vec::new();
    let mut points = 0;
    for i in (1..count).rev().step_by(2) {
        let delta = 0.5 * f64::from(i) * bead;
        let style = BufferStyle::new(delta)
            .line_join(LineJoin::Miter(2. * (1_f64 / 3.).asin()))
            .line_cap(LineCap::Round(0.126));
        for poly in lines.buffer_with_style(style) {
            let (outer, holes) = poly.into_inner();
            for ring in std::iter::once(outer).chain(holes) {
                points += ring.0.len();
                if points > budget {
                    return Err(LIMIT.into());
                }
                paths.push(ring);
            }
        }
    }
    if count % 2 == 1 {
        paths.extend(lines.0);
    }
    Ok(MultiLineString(paths))
}

pub(in crate::toolpath) enum Strokes {
    KeepShort,
    Support,
    InteriorTips,
    Rows,
    Plane { density: f64 },
    Periodic(Infill, Option<HatchTie>),
}

// Anchors are local to a shell. Only after every shell has been
// anchored can a short stitch cross a change in density.
#[derive(Default)]
pub(in crate::toolpath) struct Groups {
    hits: Vec<Hit>,
    links: Vec<Link>,
    paths: Vec<LineString>,
    max_gap: f64,
}

impl Groups {
    pub(in crate::toolpath) fn append(&mut self, mut other: Self) {
        for link in &mut other.links {
            if let Some(i) = &mut link.to {
                *i += self.hits.len();
            }
        }
        self.max_gap = other.max_gap;
        self.hits.extend(other.hits);
        self.paths.extend(other.paths);
        self.links.extend(other.links);
    }

    pub(in crate::toolpath) fn emit_anchors(self, paths: &mut Paths) -> Result<(), String> {
        paths.emit_rows(&self.hits, &self.links, Role::Sparse, &self.paths)
    }

    pub(in crate::toolpath) fn emit(
        self,
        paths: &mut Paths,
        source: &Polygon,
    ) -> Result<(), String> {
        self.emit_role(paths, source, Role::Sparse)
    }

    pub(in crate::toolpath) fn emit_role(
        mut self,
        paths: &mut Paths,
        source: &Polygon,
        role: Role,
    ) -> Result<(), String> {
        close_gaps(
            source,
            &self.hits,
            &mut self.links,
            self.max_gap,
            &self.paths,
            None,
        )?;
        paths.emit_rows(&self.hits, &self.links, role, &self.paths)
    }
}

// A grouped outline may run exactly along the inset at a modifier
// boundary. Orca's open-path intersection drops coincident edges. Match
// both offsets on the section grid without eroding the clipping region.
fn clip_interior(mask: &Polygon, outlines: &MultiLineString) -> MultiLineString {
    use i_overlay::{core::fill_rule::FillRule, float::clip::FloatClip, string::clip::ClipRule};
    let snap = |line: &LineString| -> Vec<Point2> {
        line.coords()
            .map(|p| [p.x, p.y].map(|v| (v * 1e6).round() / 1e6))
            .collect()
    };
    let paths = outlines.iter().map(snap).collect::<Vec<_>>();
    let rings = std::iter::once(mask.exterior())
        .chain(mask.interiors())
        .map(snap)
        .collect::<Vec<_>>();
    let rule = ClipRule {
        invert: false,
        boundary_included: false,
    };
    MultiLineString(
        paths
            .clip_by(&rings, FillRule::EvenOdd, rule)
            .into_iter()
            .map(LineString::from)
            .collect(),
    )
}

impl Paths {
    pub(in crate::toolpath) fn multiline(
        &mut self,
        region: &Region,
        bands: &Bands,
        layer: &crate::toolpath::Band,
        partitioned: bool,
    ) -> Result<(), String> {
        let contours = layer.sparse_contours(region, bands.bead, self.surface.overlap);
        for (source, contour) in region.iter().zip(contours.iter()) {
            let inner = &contour.mask;
            if bands.pattern == Infill::Concentric {
                self.concentric_groups(inner, bands, layer.section.options.nozzle)?;
                continue;
            }
            let budget = self.remaining.saturating_mul(8).max(2048);
            let mut lines = bands.lines(
                source,
                self.frames.sparse_center(layer, source),
                &self.surface,
                budget,
            )?;
            if self.smoothing.enabled() && bands.pattern.supports_smoothing(bands.count) {
                self.smoothing.rows(&mut lines, budget)?;
                // Round complete legs first, then discard unreachable bends
                // before offsetting. The margin keeps the caps of clipped
                // centerlines outside the final half-bead inset.
                let margin = 0.5 * f64::from(bands.count) * bands.bead;
                let expanded = walls::inset(&geo::MultiPolygon(vec![source.clone()]), -margin);
                lines = MultiLineString(rejoin(expanded.clip(&lines, false)));
                if lines.iter().map(|line| line.0.len()).sum::<usize>() > budget {
                    return Err(LIMIT.into());
                }
            }
            let outlines = outlines(lines, bands.count, bands.bead, budget)?;
            let masks = if inner.0.is_empty() {
                std::slice::from_ref(source)
            } else {
                &inner.0
            };
            for mask in masks {
                let mut strokes = if bands.count > 1 && partitioned {
                    clip_interior(mask, &outlines)
                } else {
                    mask.clip(&outlines, false)
                };
                if bands.pattern.lateral() {
                    // Inclined families can coincide near a junction. Keep
                    // one copy, comparing centers after clipping at holes.
                    let mut centers = RTree::<Point2>::new();
                    strokes.0.retain(|line| {
                        let p = (line.0[0] + line.0[line.0.len() - 1]) * 0.5;
                        let p = p.into();
                        if centers
                            .nearest_neighbor(&p)
                            .is_some_and(|q| q.distance_2(&p) < (0.75 * bands.bead).powi(2))
                        {
                            return false;
                        }
                        centers.insert(p);
                        true
                    });
                }
                self.link_groups(
                    contour.boundary.as_ref().unwrap_or(source),
                    mask,
                    strokes,
                    bands.count,
                    bands.bead,
                    if bands.pattern.lateral() {
                        Strokes::KeepShort
                    } else {
                        Strokes::Rows
                    },
                )?;
            }
        }
        Ok(())
    }

    pub(in crate::toolpath) fn link_groups(
        &mut self,
        source: &Polygon,
        mask: &Polygon,
        strokes: MultiLineString,
        count: u8,
        bead: f64,
        kind: Strokes,
    ) -> Result<(), String> {
        self.group_links(mask, strokes, count, bead, kind)?
            .emit(self, source)
    }

    pub(in crate::toolpath) fn group_links(
        &mut self,
        mask: &Polygon,
        strokes: MultiLineString,
        count: u8,
        bead: f64,
        kind: Strokes,
    ) -> Result<Groups, String> {
        let edges = RTree::bulk_load(
            std::iter::once(mask.exterior())
                .chain(mask.interiors())
                .enumerate()
                .flat_map(|(r, ring)| {
                    ring.lines()
                        .enumerate()
                        .map(move |(i, line)| GeomWithData::new(line, (r, i)))
                })
                .collect(),
        );
        let mut hits = vec![];
        let mut paths = vec![];
        let mut points = 0;
        let budget = self.remaining.saturating_mul(2);
        for path in rejoin(strokes) {
            let path = path.simplify(0.000002);
            let dist = Euclidean.length(&path);
            if dist < 0.001
                || matches!(kind, Strokes::Rows | Strokes::Periodic(..)) && dist < 0.8 * bead
            {
                continue;
            }
            points += path.0.len();
            if points > budget {
                return Err(LIMIT.into());
            }
            let ends = [path.0[0], *path.0.last().unwrap()];
            let boundary = ends.map(|p| {
                edges
                    .nearest_neighbor(&p.into())
                    .filter(|e| e.distance_2(&p.into()) < 1e-8)
            });
            // Complete loops in a sampled field can connect to nearby
            // strokes. Both ends are internal and never get wall hooks.
            if !matches!(kind, Strokes::Periodic(..) | Strokes::InteriorTips)
                && (ends[0] == ends[1] || boundary.iter().all(Option::is_none))
            {
                let role = if matches!(kind, Strokes::Support) {
                    Role::Support
                } else {
                    Role::Sparse
                };
                for (i, p) in path.0.into_iter().enumerate() {
                    self.push(p.into(), if i == 0 { Role::Travel } else { role })?;
                }
                continue;
            }
            for (p, e) in ends.into_iter().zip(boundary) {
                let (ring, index, fraction) = if let Some(edge) = e
                    && ends[0] != ends[1]
                {
                    let start = edge.geom().start.into();
                    let t =
                        length(start, p.into()) / length(start, edge.geom().end.into()).max(1e-10);
                    (edge.data.0, edge.data.1, t)
                } else {
                    (super::INTERIOR, 0, 0.)
                };
                hits.push(Hit {
                    point: p.into(),
                    ring,
                    edge: index,
                    fraction,
                    row: 0,
                    along: 0.,
                });
            }
            paths.push(path);
        }
        let (limit, anchor) = match kind {
            Strokes::Plane { density } if density > 50. => (0., 0.),
            // Support FillParams use their own defaults, independent of the model.
            Strokes::Support => (1000., 1000.),
            _ => {
                let max = self.surface.anchor_max.resolve(bead);
                (max, self.surface.anchor.resolve(bead).min(max))
            }
        };
        let copies = Copies {
            hatch_tie: match kind {
                Strokes::Periodic(_, tie) => tie,
                _ => None,
            },
            scan_order: count == 1 && matches!(kind, Strokes::Periodic(Infill::CrossHatch, _)),
            paths: &paths,
            width: if count == 1 {
                0.
            } else {
                f64::from(count) * bead
            },
        };

        let links = connect(
            mask,
            &hits,
            limit,
            anchor,
            bead,
            Some(copies),
            super::ReturnOrder {
                clip_order: copies.scan_order,
                grid: None,
            },
        );
        // Cross Hatch copies are already on a nanometer grid. An
        // allowance here can turn separated ends into a double-width join.
        let max_gap = match kind {
            Strokes::Periodic(Infill::CrossHatch, _) => 2. * bead,
            _ => super::stitch_limit(bead),
        };
        Ok(Groups {
            hits,
            links,
            max_gap,
            paths,
        })
    }

    fn concentric_groups(
        &mut self,
        boundary: &Region,
        bands: &Bands,
        nozzle: f64,
    ) -> Result<(), String> {
        let n = f64::from(bands.count);
        let radius = n * bands.bead * 0.5;
        let mut current = if bands.count == 1 {
            boundary.clone()
        } else {
            walls::inset(boundary, (n - 1.) * bands.bead * 0.5)
        };
        while !current.0.is_empty() {
            let smoothed;
            let centerlines = if self.smoothing.enabled() {
                crate::dimensions::clean_offset(&mut current);
                smoothed = self.smoothing.rings(
                    &current,
                    0.5 * n * bands.spacing,
                    self.remaining.saturating_mul(2),
                )?;
                &smoothed
            } else {
                &current
            };
            for j in 0..bands.count {
                let delta = (f64::from(j) + 0.5) * bands.bead - radius;
                let mut outlines = walls::inset(centerlines, delta);
                // An outward miter can reach across a sharp recess.
                if delta < 0. {
                    outlines = outlines.intersection(boundary);
                }
                crate::dimensions::clean_offset(&mut outlines);
                for poly in outlines {
                    for ring in std::iter::once(poly.exterior()).chain(poly.interiors()) {
                        if ring.0.len() < 4 {
                            continue;
                        }
                        let count = ring.0.len() - 1;
                        let start = (0..count)
                            .min_by(|&a, &b| {
                                length(self.last, ring.0[a].into())
                                    .total_cmp(&length(self.last, ring.0[b].into()))
                            })
                            .ok_or(crate::slicing::INVALID)?;
                        let mut path: Vec<_> = (0..=count)
                            .map(|k| ring.0[(k + start) % count].into())
                            .collect();
                        super::super::trim(&mut path, nozzle * 0.1);
                        for (i, p) in path.into_iter().enumerate() {
                            self.push(p, if i == 0 { Role::Travel } else { Role::Sparse })?;
                        }
                    }
                }
            }
            let next = walls::inset(&walls::inset(&current, n * bands.spacing + radius), -radius);
            if next.unsigned_area() >= current.unsigned_area() {
                return Err(crate::slicing::INVALID.into());
            }
            current = next;
        }
        Ok(())
    }
}

// Boolean clipping can start a closed outline in the middle of a
// printable row. Restore degree-two junctions before filtering short
// strokes. Never infer a connection from proximity across a thin hole.
pub(in crate::toolpath) fn rejoin(mut strokes: MultiLineString) -> Vec<LineString> {
    use std::collections::HashMap;
    let key = |p: Coord| (p.x.to_bits(), p.y.to_bits());
    let mut at = HashMap::with_capacity(strokes.0.len() * 2);
    let mut next = vec![None; strokes.0.len() * 2];
    for (i, line) in strokes.0.iter().enumerate() {
        if line.0.len() < 2 {
            continue;
        }
        for (end, p) in [line.0[0], *line.0.last().unwrap()].into_iter().enumerate() {
            let id = 2 * i + end;
            let (first, second) = at.entry(key(p)).or_insert((None, None));
            if first.is_none() {
                *first = Some(id);
            } else if second.is_none() {
                *second = Some(id);
            } else {
                // Three or more incident segments, keep this junction open.
                *second = *first;
            }
        }
    }
    for &(a, b) in at.values() {
        if let (Some(a), Some(b)) = (a, b)
            && a != b
        {
            next[a] = Some(b);
            next[b] = Some(a);
        }
    }
    let mut result = vec![];
    // Start at an open end if available, then collect closed cells.
    for start in (0..next.len())
        .filter(|&i| next[i].is_none())
        .chain(0..next.len())
    {
        let mut points = vec![];
        let mut id = start;
        loop {
            let path = &mut strokes.0[id / 2].0;
            if path.is_empty() {
                break;
            }
            if id % 2 == 1 {
                path.reverse();
            }
            points.pop();
            points.append(path);
            let Some(other) = next[id ^ 1] else { break };
            id = other;
        }
        if points.len() > 1 {
            result.push(LineString(points));
        }
    }
    result
}

#[derive(Clone, Copy)]
pub(super) struct Copies<'a> {
    pub(super) scan_order: bool,
    pub(super) hatch_tie: Option<HatchTie>,
    width: f64,
    paths: &'a [LineString],
}

impl Copies<'_> {
    pub(super) fn cores(self, bead: f64) -> RTree<Line> {
        let mut edges = Vec::new();
        for row in self.paths {
            let mut points: Vec<_> = row.0.iter().copied().map(Into::into).collect();
            for _ in 0..2 {
                super::super::trim(&mut points, 1.7 * bead);
                points.reverse();
            }
            edges.extend(points.windows(2).map(|p| Line::new(p[0], p[1])));
        }
        RTree::bulk_load(edges)
    }

    pub(super) fn exit(self, id: usize) -> Point2 {
        let row = &self.paths[id / 2].0;
        if id.is_multiple_of(2) {
            (row[0] - row[1]).into()
        } else {
            (row[row.len() - 1] - row[row.len() - 2]).into()
        }
    }

    pub(super) fn same_group(self, distance: f64) -> bool {
        distance < self.width
    }

    // A tilted copy occupies more than a bead along the perimeter.
    pub(super) fn clearance(self, id: usize, other: Point2, bead: f64) -> f64 {
        let row = &self.paths[id / 2].0;
        let at = |i: usize| -> Point2 {
            row[if id.is_multiple_of(2) {
                i
            } else {
                row.len() - 1 - i
            }]
            .into()
        };
        let a = at(0);
        let mut b = at(1);
        for i in 2..row.len() {
            if length(a, b) >= 2. * self.width {
                break;
            }
            b = at(i);
        }
        let across = ((b[0] - a[0]) * (other[1] - a[1]) - (b[1] - a[1]) * (other[0] - a[0])).abs()
            / length(a, b).max(1e-9);
        if across > 0.0001 && across < self.width {
            0.5 * bead * (1. + length(a, other) / across)
        } else {
            0.5 * bead
        }
    }
}
