//! Conservative sample culling for a bounded set of seam probes.
use super::{COUNT, DRAWS, Point, Surface, Triangle, dot, sub};

// The draw stream is shared by every job. Quantize its two barycentric
// coordinates to a 32 by 32 tile. Comparing squared values avoids a
// runtime square root for samples rejected before projection.
const fn coordinate(squared: f64) -> u8 {
    let mut lo = 0;
    let mut bit = 16;
    while bit > 0 {
        let n = lo + bit;
        if squared * 1024. >= (n * n) as f64 {
            lo = n;
        }
        bit /= 2;
    }
    lo as u8
}

pub(super) const BINS: usize = 1024;
static CELLS: [(u16, u8, u8); COUNT] = {
    let mut cells = [(0, 0, 0); COUNT];
    let mut i = 0;
    while i < COUNT {
        let [pick, u, v] = DRAWS[i];
        cells[i] = (
            (pick * BINS as f64) as u16,
            coordinate(u * (1. - v) * (1. - v)),
            coordinate(u * v * v),
        );
        i += 1;
    }
    cells
};

// A point on a triangle has three barycentric coordinates. Each one
// is the signed distance from the opposite edge divided by the altitude.
// Project the disk cut out by a probe sphere onto the three edge normals.
#[derive(Clone, Copy)]
struct Tile([u32; 32]);

fn bin(t: f64) -> u32 {
    ((t * 32.) as u32).min(31)
}

impl Tile {
    const FULL: Self = Self([u32::MAX; 32]);

    fn new(face: Triangle, normal: Point, probes: &[Point], radius: f64) -> Self {
        let surface = Surface::new(face, normal);
        let altitude: Point =
            std::array::from_fn(|i| dot(sub(face[(i + 2) % 3], face[i]), surface.inward[i]));
        let margin =
            1e-7 + 128. * f64::EPSILON * face.iter().flatten().map(|x| x.abs()).fold(0., f64::max);
        // Do not clip slivers whose normal no longer describes the
        // full triangle accurately at the current coordinate scale.
        if altitude.iter().any(|&a| !a.is_finite() || a <= margin)
            || face
                .iter()
                .any(|&p| dot(sub(p, face[0]), normal).abs() > margin * 0.5)
        {
            return Self::FULL;
        }
        let mut rows = [0; 32];
        let sq = (radius + margin).powi(2);
        for &p in probes {
            let h = dot(sub(p, face[0]), normal);
            let disk = sq - h * h;
            if disk < 0. {
                continue;
            }
            let r = disk.sqrt() + margin;
            let d: Point = std::array::from_fn(|i| dot(sub(p, face[i]), surface.inward[i]));
            if d.iter().any(|&a| a < -r) {
                continue;
            }
            // The edge opposite C constrains y, followed by the
            // edges opposite A (weight 1-x-y) and B (weight x).
            let [(y0, y1), (z0, z1), (x0, x1)] = std::array::from_fn(|i| {
                (bin((d[i] - r) / altitude[i]), bin((d[i] + r) / altitude[i]))
            });
            // The three unrounded weights sum to 32. Rounding them
            // down can lose at most two whole units.
            for y in y0..=y1 {
                let lo = x0.max(30u32.saturating_sub(y + z1));
                let hi = x1.min(32u32.saturating_sub(y + z0));
                rows[y as usize] |= (u32::MAX << lo) & (u32::MAX >> (31 - hi));
            }
        }
        Self(rows)
    }
}

pub(super) struct Coverage {
    tiles: Vec<Tile>,
    index: [u16; BINS],
}

impl Coverage {
    pub(super) fn new(
        faces: &[Triangle],
        planes: &[(Point, bool)],
        probes: &[Point],
        radius: f64,
        hints: &[usize; BINS],
        areas: &[f32],
    ) -> Self {
        let mut tiles: Vec<_> = faces
            .iter()
            .zip(planes)
            .map(|(&face, &(normal, _))| Tile::new(face, normal, probes, radius))
            .collect();
        let total = f64::from(*areas.last().unwrap());
        // A draw on the boundary of an area bin can belong to
        // either face. Merge all tiles intersecting that bin.
        let index = std::array::from_fn(|i| {
            let id = hints[i];
            let end = (i + 1) as f64 * total / BINS as f64;
            let mut k = id;
            let mut tile = tiles[k];
            while k + 1 < faces.len() && f64::from(areas[k]) <= end {
                k += 1;
                for (row, other) in tile.0.iter_mut().zip(tiles[k].0) {
                    *row |= other;
                }
            }
            if k == id {
                id as u16
            } else {
                tiles.push(tile);
                (tiles.len() - 1) as u16
            }
        });
        Self { tiles, index }
    }

    pub(super) fn contains(&self, i: usize) -> bool {
        let (bin, x, y) = CELLS[i];
        self.tiles[self.index[bin as usize] as usize].0[y as usize] & (1 << x) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::super::{along, cross, unit};
    use super::*;

    #[test]
    fn quantized_cells_match_every_runtime_projection() {
        for (&[pick, u, v], &(area, x, y)) in DRAWS.iter().zip(&CELLS) {
            assert_eq!(area as usize, (pick * BINS as f64) as usize);
            assert_eq!(u32::from(x), bin(u.sqrt() * (1. - v)));
            assert_eq!(u32::from(y), bin(u.sqrt() * v));
        }
    }

    #[test]
    fn tilted_faces_keep_samples_at_the_edge_of_a_probe_sphere() {
        for face in [
            [[1., 2., 3.], [7., 9., 4.], [-13., 4., 8.]],
            [
                [1e5, 1e5, 0.],
                [1e5 + 40., 1e5 + 3., 1.],
                [1e5 + 20., 1e5 + 1.501, 0.5],
            ],
        ] {
            let [a, b, c] = face;
            let (ab, ac) = (sub(b, a), sub(c, a));
            let normal = unit(cross(ab, ac));
            for i in (0..COUNT).step_by(113) {
                let [_, u, v] = DRAWS[i];
                let p = along(along(a, ab, u.sqrt() * (1. - v)), ac, u.sqrt() * v);
                let (_, x, y) = CELLS[i];
                for direction in [normal, unit(ab), unit(ac)] {
                    let tile = Tile::new(face, normal, &[along(p, direction, 0.25)], 0.25);
                    assert_ne!(tile.0[y as usize] & (1 << x), 0);
                }
            }
        }
    }
}
