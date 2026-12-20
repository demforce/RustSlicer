//! Space-filling paths, generated in line-spacing units. Keep the lattice
//! phase independent of clipping, including when a layer splits into islands.
use super::{Band, LIMIT, Order, Paths, Region, Role, anchors, walls};
use crate::surface::Plane;
use geo::{
    BooleanOps, Coord, Euclidean, Length, LineString, MultiLineString, Polygon, Rect, Simplify,
};
use rstar::{RTree, primitives::GeomWithData};
use std::f64::consts::{SQRT_2, TAU};

#[derive(Clone, Copy)]
pub(super) struct Fill {
    pub curve: Plane,
    pub role: Role,
    pub angle: f64,
    pub bead: f64,
    pub density: f64,
}

struct Curve {
    points: Vec<Coord>,
    budget: usize,
    bounds: Rect,
}

fn xy(x: f64, y: f64) -> Coord {
    Coord { x, y }
}

impl Curve {
    fn push(&mut self, p: Coord) -> Result<(), String> {
        if self.points.len() >= self.budget {
            return Err(LIMIT.into());
        }
        self.points.push(p);
        Ok(())
    }

    // Subtrees outside the padded clipping box can be represented by
    // their endpoints. Preserve both ends so the next quadrant still
    // starts with its actual unit step (also used for corner smoothing).
    fn hilbert(&mut self, at: Coord, x: Coord, y: Coord, size: f64) -> Result<(), String> {
        if size == 1. {
            return self.push(at);
        }
        let opposite = at + (x + y) * (size - 1.);
        let lo = self.bounds.min();
        let hi = self.bounds.max();
        if at.x.max(opposite.x) < lo.x
            || at.y.max(opposite.y) < lo.y
            || at.x.min(opposite.x) > hi.x
            || at.y.min(opposite.y) > hi.y
        {
            self.push(at)?;
            return self.push(at + x * (size - 1.));
        }
        let n = size * 0.5;
        self.hilbert(at, y, x, n)?;
        self.hilbert(at + y * n, x, y, n)?;
        self.hilbert(at + (x + y) * n, x, y, n)?;
        self.hilbert(at + x * (size - 1.) + y * (n - 1.), -y, -x, n)
    }

    fn generate(&mut self, pattern: Plane, resolution: f64) -> Result<(), String> {
        let hi = self.bounds.max();
        let lo = self.bounds.min();
        let radius = lo.x.abs().max(hi.x.abs()).hypot(lo.y.abs().max(hi.y.abs()));
        let mut x = xy(1., 0.);
        let mut y = xy(0., 1.);
        match pattern {
            Plane::Hilbert => {
                let mut side = 2.;
                while side <= hi.x.max(hi.y) {
                    side *= 2.;
                    std::mem::swap(&mut x, &mut y);
                }
                self.hilbert(xy(0., 0.), x, y, side)?;
            }
            Plane::Archimedean => {
                self.push(xy(0., 0.))?;
                self.push(x)?;
                let mut theta = 0.;
                let mut r = 1.;
                while r < radius {
                    // Bound the deviation of each chord in physical units.
                    theta += 2. * (1. - (resolution / r).clamp(1e-12, 0.25)).acos();
                    r = 1. + theta / TAU;
                    self.push(xy(theta.cos(), theta.sin()) * r)?;
                }
            }
            Plane::Octagram => {
                self.push(xy(0., 0.))?;
                let mut k = 0.;
                while k * SQRT_2 < radius {
                    k += 1.;
                    let r = k * SQRT_2;
                    for turn in 0..4 {
                        self.push(x * r)?;
                        self.push(x * (r + k) + y * k)?;
                        self.push((x + y) * k)?;
                        // Step out by one ring on the final leg.
                        self.push(x * k + y * (r + k + if turn == 3 { SQRT_2 } else { 0. }))?;
                        (x, y) = (y, -x);
                    }
                }
            }
        }
        Ok(())
    }
}

impl Fill {
    fn lines(
        self,
        mask: &Polygon,
        origin: Coord,
        axes: [Coord; 2],
        resolution: f64,
        count: u8,
        budget: usize,
    ) -> Result<MultiLineString, String> {
        let unit = self.bead * f64::from(count) * 100. / self.density;
        if !unit.is_finite() || unit <= 0. {
            return Err(LIMIT.into());
        }
        let [x, y] = axes;
        let mut min = xy(f64::INFINITY, f64::INFINITY);
        let mut max = -min;
        for &p in &mask.exterior().0 {
            let a = (p - origin) / unit;
            let u = x.x * a.x + x.y * a.y;
            let v = y.x * a.x + y.y * a.y;
            min = xy(min.x.min(u), min.y.min(v));
            max = xy(max.x.max(u), max.y.max(v));
        }
        let pad = xy(3., 3.);
        let mut curve = Curve {
            points: vec![],
            budget,
            bounds: Rect::new(min - pad, max + pad),
        };
        curve.generate(self.curve, resolution / unit)?;
        for p in &mut curve.points {
            *p = origin + (x * p.x + y * p.y) * unit;
        }
        Ok(MultiLineString(vec![LineString(curve.points)]))
    }
}

/// Parametric span inside a rectangle. An empty span has enter >= leave.
pub(super) fn box_interval(edge: geo::Line, bounds: Rect) -> (f64, f64) {
    let lo = bounds.min();
    let hi = bounds.max();

    let a = edge.start;
    let b = edge.end;
    let mut enter: f64 = 0.;
    let mut leave: f64 = 1.;
    for (u, v, min, max) in [(a.x, b.x, lo.x, hi.x), (a.y, b.y, lo.y, hi.y)] {
        if u.max(v) < min || u.min(v) > max {
            return (0., 0.);
        }
        if u < min {
            enter = enter.max((min - u) / (v - u));
        }
        if u > max {
            enter = enter.max((max - u) / (v - u));
        }
        if v < min {
            leave = leave.min((min - u) / (v - u));
        }
        if v > max {
            leave = leave.min((max - u) / (v - u));
        }
    }
    (enter, leave)
}

// A hole-free rectangular mask needs only four interval tests per
// segment. Keep source order so forced spirals need no spatial index.
pub(super) fn clip_box(line: &LineString, bounds: Rect) -> MultiLineString {
    let mut result = vec![];
    let mut row = vec![];
    for edge in line.lines() {
        let a = edge.start;
        let b = edge.end;
        let (enter, leave) = box_interval(edge, bounds);
        if enter < leave {
            if row.is_empty() {
                row.push(a + (b - a) * enter);
            }
            row.push(if leave == 1. { b } else { a + (b - a) * leave });
        }
        if leave < 1. && !row.is_empty() {
            result.push(LineString(std::mem::take(&mut row)));
        }
    }
    if !row.is_empty() {
        result.push(LineString(row));
    }
    MultiLineString(result)
}

// Clipping may reorder or reverse fragments. The radius oscillates on an
// octagram, so recover traversal order from the original edges themselves.
fn ordered(source: &LineString, rows: &mut [LineString]) {
    let index = RTree::bulk_load(
        source
            .lines()
            .enumerate()
            .map(|(i, e)| GeomWithData::new(e, i))
            .collect(),
    );
    let key = |path: &LineString| {
        let a = path.0[0];
        let b = path.0[1];
        let point = (a + b) * 0.5;
        let edge = index.nearest_neighbor(&point.into()).unwrap();
        let v = edge.geom().end - edge.geom().start;
        let delta = point - edge.geom().start;
        let forward = (b.x - a.x) * v.x + (b.y - a.y) * v.y > 0.;
        (edge.data, delta.x * v.x + delta.y * v.y, forward)
    };
    for row in rows.iter_mut() {
        if !key(row).2 {
            row.0.reverse();
        }
    }
    rows.sort_by_cached_key(|row| {
        let (i, d, _) = key(row);
        (i, d.max(0.).to_bits())
    });
}

impl Paths {
    pub(super) fn plane_fill(
        &mut self,
        layer: &Band,
        region: &Region,
        fill: Fill,
    ) -> Result<(), String> {
        let sparse = fill.role == Role::Sparse;
        let count = if sparse { self.surface.multiline } else { 1 };
        let contours = if sparse {
            layer.sparse_contours(region, fill.bead, self.surface.overlap)
        } else {
            std::borrow::Cow::Owned(
                region
                    .iter()
                    .map(|p| anchors::Contour {
                        mask: walls::inset(&geo::MultiPolygon(vec![p.clone()]), 0.5 * fill.bead),
                        boundary: None,
                    })
                    .collect(),
            )
        };
        let (s, c) = (fill.angle + 90.).to_radians().sin_cos();
        let x = xy(c, s);
        let y = xy(-s, c);
        for (source, inner) in region.iter().zip(contours.iter()) {
            for mask in &inner.mask {
                let origin = self
                    .frames
                    .origin(layer, mask, fill, self.surface.center, x, y);
                let budget = self.remaining.saturating_mul(8).max(2048);
                let mut lines =
                    fill.lines(mask, origin, [x, y], self.frames.resolution, count, budget)?;
                if sparse && fill.curve != Plane::Archimedean {
                    self.smoothing.rows(&mut lines, budget)?;
                }
                let lines = anchors::outlines(lines, count, fill.bead, budget)?;
                let rect = if count == 1 && mask.interiors().is_empty() {
                    walls::box_bounds(mask.exterior())
                } else {
                    None
                };
                let clipped = match rect {
                    Some(bounds) => clip_box(&lines.0[0], bounds),
                    None => mask.clip(&lines, false),
                };
                if sparse {
                    self.link_groups(
                        inner.boundary.as_ref().unwrap_or(source),
                        mask,
                        clipped,
                        count,
                        fill.bead,
                        anchors::Strokes::Plane {
                            density: fill.density,
                        },
                    )?;
                } else {
                    let rows = if rect.is_some() {
                        clipped.0
                    } else {
                        anchors::rejoin(clipped)
                    };
                    let rows = rows
                        .into_iter()
                        .map(|r| r.simplify(0.000002))
                        .filter(|r| r.0.len() > 1)
                        .collect();
                    self.plane_surface(rows, rect.is_none().then_some(&lines.0[0]), fill, origin)?;
                }
            }
        }
        Ok(())
    }

    fn plane_surface(
        &mut self,
        mut rows: Vec<LineString>,
        source: Option<&LineString>,
        fill: Fill,
        origin: Coord,
    ) -> Result<(), String> {
        let order = match fill.role {
            _ if fill.curve == Plane::Hilbert => Order::Default,
            Role::Top => self.surface.top.order,
            Role::Bottom => self.surface.bottom.order,
            _ => Order::Default,
        };
        let emit = |this: &mut Self, row: LineString| -> Result<(), String> {
            for (i, p) in row.0.into_iter().enumerate() {
                this.push(p.into(), if i == 0 { Role::Travel } else { fill.role })?;
            }
            Ok(())
        };
        if order != Order::Default {
            if let Some(source) = source {
                ordered(source, &mut rows);
            }
            if order == Order::Inward {
                rows.reverse();
                for row in &mut rows {
                    row.0.reverse();
                }
            }
            for row in rows {
                emit(self, row)?;
            }
            return Ok(());
        }
        let mut last = None;
        if fill.curve == Plane::Archimedean
            && fill.role == Role::Top
            && self.surface.calibration_order
            && let Some((i, _)) = rows
                .iter()
                .enumerate()
                .max_by(|a, b| Euclidean.length(a.1).total_cmp(&Euclidean.length(b.1)))
        {
            let mut row = rows.remove(i);
            let d = |p: Coord| (p.x - origin.x).hypot(p.y - origin.y);
            if d(row.0[0]) > d(*row.0.last().unwrap()) {
                row.0.reverse();
            }
            last = Some(row);
        }
        let tip = |i: usize, row: &LineString, reverse: bool| {
            GeomWithData::new(
                <[f64; 2]>::from(if reverse {
                    *row.0.last().unwrap()
                } else {
                    row.0[0]
                }),
                (i, reverse),
            )
        };
        let mut free = RTree::bulk_load(
            rows.iter()
                .enumerate()
                .flat_map(|(i, row)| [tip(i, row, false), tip(i, row, true)])
                .collect(),
        );
        while let Some(start) = free.pop_nearest_neighbor(&self.last) {
            let (i, reverse) = start.data;
            let mut row = std::mem::replace(&mut rows[i], LineString(vec![]));
            free.remove(&tip(i, &row, !reverse));
            if reverse {
                row.0.reverse();
            }
            emit(self, row)?;
        }
        if let Some(row) = last {
            emit(self, row)?;
        }
        Ok(())
    }
}
