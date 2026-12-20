//! Integer-grid geometry shared by wall contacts and seam candidates.
use geo::Coord;

pub(crate) type V = Coord<f64>;
pub(crate) type Quad = [V; 4];
pub(crate) const GRID: f64 = 1_000_000.;

/// Placement of a model in the slicer's local integer coordinate system.
/// The volume transform retains the fractional part of the center after
/// the instance position is snapped to the grid.
#[derive(Clone, Copy)]
pub(crate) struct Placement {
    center: V,
    shift: V,
    pub residual: V,
    pub closing_radius: f64,
}

impl Placement {
    pub fn new(mesh: &crate::mesh::Mesh, offset: [f64; 2]) -> Self {
        let center = mesh.xy_bounds([0., 0.]).center();
        Self {
            center,
            shift: offset.into(),
            closing_radius: 0.,
            residual: center * GRID - rounded(center * GRID),
        }
    }

    pub fn origin(self) -> V {
        self.center + self.shift
    }

    // Center the sliced volume on the integer bounding box. The
    // conversion of the origin to f32 can move it by a grid unit.
    // Keep this translation separate from the fractional correction
    // above: rounding an exact half depends on the sign of the point.
    pub fn volume_shift(self) -> V {
        let shift =
            |base: f64, residual: f64| -((base - f64::from(base as f32)) * GRID + residual).floor();
        V {
            x: shift(self.center.x, self.residual.x),
            y: shift(self.center.y, self.residual.y),
        }
    }

    pub fn close_junction<const N: usize>(self, local: [V; N]) -> [V; N] {
        use super::frame::{TOL, norm};
        // Reproduce the two rounded offsets of the isolated junction.
        // Keep the original contacts if the operation would do
        // more than move a vertex by a few grid units.
        if self.closing_radius > 0. {
            let radius = (self.closing_radius * GRID).round();
            let closed = inset(inset(local, -radius), radius);
            if local
                .iter()
                .zip(closed)
                .all(|(&v, q)| norm(v - q) <= TOL * GRID)
            {
                return closed;
            }
        }
        local
    }

    pub fn local(self, point: V) -> V {
        self.local_with_offset(point, self.residual)
    }

    fn local_with_offset(self, point: V, offset: V) -> V {
        // TriangleMeshSlicer transforms the centered vertices at f32
        // precision, then rounds the interpolated intersections in f64.
        let scale = |v: f64, base: f64, correction: f64| {
            let local = (v as f32 - base as f32) * GRID as f32;
            (f64::from(local + correction as f32) + 0.5).floor()
        };
        let v = point - self.shift;
        V {
            x: scale(v.x, self.center.x, offset.x),
            y: scale(v.y, self.center.y, offset.y),
        }
    }
}

pub(crate) fn dot(a: V, b: V) -> f64 {
    a.x * b.x + a.y * b.y
}

pub(crate) fn cross(a: V, b: V) -> f64 {
    a.x * b.y - a.y * b.x
}

pub(crate) fn norm(a: V) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) fn rounded(a: V) -> V {
    V {
        x: a.x.round(),
        y: a.y.round(),
    }
}

pub(crate) fn truncated(a: V) -> V {
    V {
        x: a.x.trunc(),
        y: a.y.trunc(),
    }
}

// Displacement for a unit offset of both adjacent supporting lines.
pub(crate) fn miters<const N: usize>(p: [V; N]) -> [V; N] {
    let normals: [V; N] = std::array::from_fn(|i| {
        let v = p[(i + 1) % N] - p[i];
        V { x: -v.y, y: v.x } / norm(v)
    });
    std::array::from_fn(|i| {
        let (a, b) = (normals[(i + N - 1) % N], normals[i]);
        (a + b) / (1. + dot(a, b))
    })
}

pub(crate) fn inset<const N: usize>(p: [V; N], distance: f64) -> [V; N] {
    let v = miters(p);
    std::array::from_fn(|i| rounded(p[i] + v[i] * distance))
}

pub(crate) fn cap<const N: usize>(p: &[V; N], v: &[V; N], i: usize) -> V {
    let j = (i + 1) % N;
    let t = cross(p[j] - p[i], v[j]) / cross(v[i], v[j]);
    rounded(p[i] + v[i] * t)
}

// WallToolPaths opens and closes the outline on the integer grid.
pub(crate) fn outline<const N: usize>(p: [V; N], delta: f64, deviation: f64) -> [V; N] {
    let eps = (deviation * GRID / 2.).floor() - 1.;
    [delta, eps, -2. * eps, eps].into_iter().fold(p, inset)
}

pub(crate) fn normal(v: V) -> V {
    V { x: -v.y, y: v.x }
}

// Endpoint/line intersections at the root of a straight spoke.
pub(crate) fn projections<const N: usize>(p: &[V; N], i: usize) -> [V; 2] {
    let (a, b) = (p[(i + N - 1) % N], p[(i + 2) % N]);
    let unit = |v| normal(v) / norm(v);
    let n = unit(p[i] - a);
    let t = unit(b - p[(i + 1) % N]);
    let denom = dot(n, t) - 1.;
    let left = a + n * (dot(b - a, t) / denom);
    let right = b + t * (dot(a - b, n) / denom);
    [left, right]
}

// Slice in the volume's integer coordinates before taking the wall
// offsets. The sign of a local coordinate affects truncated projections.
pub(crate) fn placed_outline<const N: usize>(
    points: [V; N],
    inset: f64,
    deviation: f64,
    placement: Option<Placement>,
) -> [V; N] {
    use super::frame::TOL;
    let p = placement
        .and_then(|grid| {
            // The slicing transform includes the volume translation
            // before rounding to the grid. At large coordinates a float
            // can skip a whole grid unit when the shift is applied later.
            let offset = grid.residual + grid.volume_shift();
            let local = points.map(|v| grid.local_with_offset(v, offset));
            // A mesh very far from the origin may lose detail when
            // cast to f32. Only use the local grid if it still agrees
            // with the geometry checked above.
            let origin = points[0] * GRID - local[0];
            if points
                .iter()
                .zip(local)
                .any(|(&v, q)| norm(v * GRID - origin - q) > TOL * GRID)
            {
                return None;
            }
            Some(grid.close_junction(local))
        })
        .unwrap_or_else(|| points.map(|v| rounded(v * GRID)));
    outline(p, inset * GRID, deviation)
}

pub(crate) fn sweep(a: V, b: V) -> std::cmp::Ordering {
    a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y))
}

// A cap has three incident segments. In makeRib each cell writes
// the radius, so the final segment in sweep order determines it.
// The perpendicular foot is truncated before its distance is taken.
pub(crate) fn cap_pitch<const N: usize>(p: &[V; N], i: usize, tip: V) -> u64 {
    let segment = |j: usize| {
        let (a, b) = (p[j], p[(j + 1) % N]);
        if sweep(a, b).is_gt() { (b, a) } else { (a, b) }
    };
    let (a, b) = [(i + N - 1) % N, i, (i + 1) % N]
        .map(segment)
        .into_iter()
        .max_by(|&(a, b), &(c, d)| sweep(a, c).then_with(|| cross(b - a, d - c).total_cmp(&0.)))
        .unwrap();
    projected_pitch(tip, a, b)
}

pub(crate) fn projection(tip: V, a: V, b: V) -> V {
    let edge = b - a;
    a + edge * (dot(tip - a, edge) / dot(edge, edge))
}

pub(crate) fn projected_pitch(tip: V, a: V, b: V) -> u64 {
    let foot = truncated(projection(tip, a, b));
    2 * norm(tip - foot) as u64
}
