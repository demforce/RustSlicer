//! Refine a grid standing on its corner. Only occupied cells are stored.
//! Cells have three perpendicular midplanes. Their intersections with a
//! horizontal slice are chords in three families separated by 120 degrees.
use super::{LIMIT, Point, Triangle, cross, sub};
use geo::{Coord, LineString, MultiLineString};
use std::f64::consts::{FRAC_1_SQRT_2, SQRT_2};

const ROOT3: f64 = 1.7320508075688772;

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// Columns of the rotation into model space. Use the same rounded tilt
// as the mesh transform in the reference, even on large objects.
fn axes() -> Triangle {
    let (s, c) = 215.264_f64.to_radians().sin_cos();
    let a = FRAC_1_SQRT_2;
    [
        [ROOT3 * 0.5 * c, 0.5 * c, -s],
        [0.5 * a * (1. - ROOT3 * s), -0.5 * a * (ROOT3 + s), -c * a],
        [-0.5 * a * (1. + ROOT3 * s), 0.5 * a * (ROOT3 - s), -c * a],
    ]
}

fn local(p: Point) -> Point {
    axes().map(|u| dot(p, u))
}

fn world(p: Point) -> Point {
    let [x, y, z] = axes();
    std::array::from_fn(|i| dot([x[i], y[i], z[i]], p))
}

// Separating axes for a triangle and axis-aligned cubes. Precompute the
// triangle's intervals once and reuse them throughout the descent.
struct Projection {
    axis: Point,
    min: f64,
    max: f64,
    reach: f64,
}

fn projections([a, b, c]: Triangle) -> [Projection; 13] {
    let basis = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let edges = [sub(b, a), sub(c, b), sub(a, c)];
    std::array::from_fn(|i| {
        let axis = match i {
            0..=2 => basis[i],
            3 => cross(edges[0], edges[1]),
            _ => cross(edges[(i - 4) / 3], basis[(i - 4) % 3]),
        };
        let [x, y, z] = [a, b, c].map(|p| dot(axis, p));
        Projection {
            axis,
            min: x.min(y).min(z),
            max: x.max(y).max(z),
            reach: axis.into_iter().map(f64::abs).sum(),
        }
    })
}

struct Cell {
    center: Point,
    children: [u32; 8],
}

impl Cell {
    fn new(center: Point) -> Self {
        Self {
            center,
            children: [0; 8],
        }
    }
}

pub(super) struct Tree {
    cells: Vec<Cell>,
    edge: f64,
    depth: usize,
}

impl Tree {
    pub(super) fn new(bounds: impl Iterator<Item = Point>, min_edge: f64) -> Self {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in bounds.map(local) {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        let center = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5);
        let span = sub(hi, lo).into_iter().fold(0., f64::max);
        // Keep a first split even on a small object at very low density.
        let mut edge = 2. * min_edge;
        let mut depth = 1;
        while edge <= span + 0.0001 {
            edge *= 2.;
            depth += 1;
        }
        Self {
            cells: vec![Cell::new(center)],
            edge,
            depth,
        }
    }

    pub(super) fn insert(
        &mut self,
        triangle: Triangle,
        remaining: &mut usize,
    ) -> Result<(), String> {
        self.descend(
            &projections(triangle.map(local)),
            0,
            self.depth,
            self.edge,
            remaining,
        )
    }

    fn descend(
        &mut self,
        face: &[Projection; 13],
        id: usize,
        depth: usize,
        edge: f64,
        remaining: &mut usize,
    ) -> Result<(), String> {
        let center = self.cells[id].center;
        let half = 0.25 * edge;
        for i in 0..8 {
            let child = self.cells[id].children[i] as usize;
            if child != 0 && depth == 1 {
                continue;
            }
            let p =
                std::array::from_fn(|k| center[k] + if i & (1 << k) == 0 { -half } else { half });
            if face.iter().any(|f| {
                let t = dot(p, f.axis);
                let r = (half + 0.0001) * f.reach;
                t + r < f.min || t - r > f.max
            }) {
                continue;
            }
            let next = if child == 0 {
                *remaining = remaining
                    .checked_sub(1)
                    .ok_or("Octree del riempimento troppo complesso.")?;
                let idx = self.cells.len();
                self.cells.push(Cell::new(p));
                self.cells[id].children[i] = idx as u32;
                idx
            } else {
                child
            };
            if depth > 1 {
                self.descend(face, next, depth - 1, edge * 0.5, remaining)?;
            }
        }
        Ok(())
    }

    pub(super) fn finish(&mut self) {
        for cell in &mut self.cells {
            cell.center = world(cell.center);
        }
    }

    pub(super) fn rows(&self, z: f64, budget: usize) -> Result<MultiLineString, String> {
        let mut lines = vec![];
        // The dyadic address identifies the plane in one family. Traversing
        // children from high to low along the stroke lets us merge pieces
        // across cell boundaries without searching for matching endpoints.
        for (axis, dx, dy) in [(2, 1., 0.), (0, -0.5, ROOT3 * 0.5), (1, -0.5, -ROOT3 * 0.5)] {
            let mut family = Family {
                z,
                axis,
                vector: Coord { x: dx, y: dy },
                open: vec![None; (2 << self.depth) - 1],
                done: &mut lines,
                budget,
            };
            family.visit(&self.cells, 0, 0, self.edge)?;
            family
                .done
                .extend(family.open.into_iter().flatten().map(segment));
        }
        if lines.len() > budget {
            return Err(LIMIT.into());
        }
        Ok(MultiLineString(lines))
    }
}

fn segment([a, b]: [Coord; 2]) -> LineString {
    LineString(vec![a, b])
}

struct Family<'a> {
    z: f64,
    axis: usize,
    vector: Coord,
    open: Vec<Option<[Coord; 2]>>,
    done: &'a mut Vec<LineString>,
    budget: usize,
}

impl Family<'_> {
    fn visit(&mut self, cells: &[Cell], id: usize, plane: usize, edge: f64) -> Result<(), String> {
        let cell = &cells[id];
        let [x, y, z] = cell.center;
        let dz = self.z - z;
        if dz.abs() > edge * ROOT3 * 0.5 {
            return Ok(());
        }
        let span = edge - ROOT3 * dz.abs();
        if span > 0. {
            let u = self.vector;
            let mid = Coord { x, y } + Coord { x: u.y, y: -u.x } * (dz * FRAC_1_SQRT_2);
            let d = u * (span / SQRT_2);
            let mut line = [mid + d, mid - d];
            if let Some(last) = self.open[plane] {
                let delta = last[1] - line[0];
                if delta.x.abs().max(delta.y.abs()) <= 0.001 {
                    line[0] = last[0];
                } else {
                    if self.done.len() >= self.budget {
                        return Err(LIMIT.into());
                    }
                    self.done.push(segment(last));
                }
            }
            self.open[plane] = Some(line);
        }
        let fixed = 1 << self.axis;
        let rising = 1 << ((self.axis + 2) % 3);
        let falling = 1 << ((self.axis + 1) % 3);
        for half in 0..2 {
            for bits in [rising, rising | falling, 0, falling] {
                let next = cell.children[bits | (half * fixed)];
                if next != 0 {
                    self.visit(cells, next as usize, plane * 2 + 1 + half, edge * 0.5)?;
                }
            }
        }
        Ok(())
    }
}
