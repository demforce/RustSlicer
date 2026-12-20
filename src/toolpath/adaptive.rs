//! Volumetric density for triply periodic minimal surfaces. A grid belongs
//! to the model, so holes, ledges and roof heights affect the whole field.
use super::{Band, LIMIT, Paths, Region};
use crate::surface::DensityMode;
use geo::{BoundingRect, Coord, Rect};
use std::collections::VecDeque;

mod lattice;
mod lobes;
pub(super) use lattice::{Lattice, Levels};

type Point = [f64; 3];
const MAX: usize = 1 << 20;
const EMPTY: u32 = u32::MAX;

#[derive(Clone)]
struct Grid {
    size: [usize; 3],
    stride: [usize; 3],
    origin: Point,
    cell: f64,
    axis: Option<usize>,
    owner: Vec<u32>,
    depth: Vec<f32>,
}

pub(crate) struct Field {
    grid: Grid,
    bodies: Vec<Vec<lobes::Lobe>>,
    sections: Vec<usize>,
}

// Both shell algorithms sample the same distance transform. The
// gradient and interior density are applied later, per region.
fn grid_mode(mode: DensityMode) -> DensityMode {
    match mode {
        DensityMode::SteppedShells => DensityMode::SmoothBlend,
        other => other,
    }
}

#[derive(Default)]
pub(crate) struct Fields(std::collections::BTreeMap<DensityMode, Field>);

impl Fields {
    pub(super) fn get(&self, pattern: crate::job::Infill, mode: DensityMode) -> Option<&Field> {
        if !pattern.supports_adaptive_density() || mode == DensityMode::Disabled {
            return None;
        }
        self.0.get(&grid_mode(mode))
    }
}

impl Paths {
    pub(crate) fn prepare_density(
        &mut self,
        layers: &VecDeque<Band>,
        nominal: f64,
        modes: &std::collections::BTreeSet<DensityMode>,
        multiple_regions: bool,
    ) -> Result<(), String> {
        let mut modes: std::collections::BTreeSet<_> =
            modes.iter().copied().map(grid_mode).collect();
        let Some(last) = modes.pop_last() else {
            return Ok(());
        };
        // Layer::make_slices merges multiple regions with ClipperSafetyOffset.
        // On grid-aligned faces, omitting 10 scaled units drops an entire row.
        // Cache identical sections, and rasterize only once for every mode.
        let mut expanded = std::collections::HashMap::new();
        if multiple_regions {
            for b in layers {
                expanded
                    .entry(std::rc::Rc::as_ptr(&b.section))
                    .or_insert_with(|| crate::walls::inset(&b.section.material, -0.00001));
            }
        }
        let material = |i: usize| {
            let section = &layers[i].section;
            expanded
                .get(&std::rc::Rc::as_ptr(section))
                .unwrap_or(&section.material)
        };
        let center = Coord::from(self.frames.center());
        let Some(bounds) = (0..layers.len())
            .filter_map(|i| material(i).bounding_rect())
            .reduce(|a, b| {
                Rect::new(
                    [a.min().x.min(b.min().x), a.min().y.min(b.min().y)],
                    [a.max().x.max(b.max().x), a.max().y.max(b.max().y)],
                )
            })
        else {
            return Ok(());
        };
        let lo = bounds.min() - center;
        let extent = [bounds.width(), bounds.height(), layers.back().unwrap().top];
        let mut grid = Grid::new([lo.x, lo.y, self.raft_lift], extent, None);
        // As in plan_layers, a grid point on a layer top is sensitive
        // to which side of that top repeated Z addition reaches.
        let mut top = layers[0].top;
        let mut band = 0;
        for k in 2..grid.size[2] - 1 {
            let z = (k - 1) as f64 * grid.cell;
            while band < layers.len() && top + self.raft_lift < z + self.raft_lift {
                band += 1;
                if let Some(b) = layers.get(band) {
                    if (b.thickness - nominal).abs() < 1e-10 {
                        top += nominal;
                    } else {
                        top = b.top;
                    }
                }
            }
            if band < layers.len() {
                grid.raster(k, material(band), center);
            }
        }
        if !grid.depth.iter().any(|d| d.is_infinite()) {
            return Ok(());
        }
        drop(expanded);
        for mode in modes {
            self.adaptive
                .0
                .insert(mode, Field::build(grid.clone(), mode)?);
        }
        self.adaptive.0.insert(last, Field::build(grid, last)?);
        Ok(())
    }
}

impl Field {
    fn build(mut grid: Grid, mode: DensityMode) -> Result<Self, String> {
        let axis = match mode {
            DensityMode::NormalX => Some(0),
            DensityMode::NormalY => Some(1),
            DensityMode::NormalZ => Some(2),
            _ => None,
        };
        grid.axis = axis;
        for a in 0..3 {
            if Some(a) != axis {
                grid.transform(a);
            }
        }
        let radial = !matches!(mode, DensityMode::SmoothBlend | DensityMode::SteppedShells);
        let mut centers = vec![];
        let mut radii = vec![];
        let mut queue = Vec::new();
        let mut work = 100_000_000usize;
        for start in 0..grid.depth.len() {
            if grid.depth[start] == 0. || grid.owner[start] != EMPTY {
                continue;
            }
            let id = centers.len() as u32;
            grid.owner[start] = id;
            queue.clear();
            queue.push(start);
            let mut max = 0.0f32;
            let mut k = 0;
            while k < queue.len() {
                let i = queue[k];
                k += 1;
                max = max.max(grid.depth[i]);
                // Every occupied node has an exterior padding node.
                for (a, step) in grid.stride.iter().copied().enumerate() {
                    if Some(a) == axis {
                        continue;
                    }
                    for j in [i + step, i - step] {
                        if grid.owner[j] == EMPTY && grid.depth[j] > 0. {
                            grid.owner[j] = id;
                            queue.push(j);
                        }
                    }
                }
            }
            centers.push(if radial {
                grid.peaks(&queue, max, &mut work)?
            } else {
                vec![]
            });
            radii.push(f64::from(max).sqrt() - 0.5);
        }
        // Keep the original squared distances until all local maxima
        // have been found, including diagonally adjacent components.
        if !radial || mode == DensityMode::DistanceWarp {
            for (&id, d) in grid.owner.iter().zip(&mut grid.depth) {
                if id != EMPTY {
                    *d = ((f64::from(*d).sqrt() - 0.5) / radii[id as usize]) as f32;
                }
            }
        }
        let mut field = Field {
            grid,
            bodies: vec![],
            sections: vec![],
        };
        if radial {
            field.project(centers, mode == DensityMode::DistanceWarp, &mut work)?;
            field.grid.depth = Vec::new();
        } else {
            field.grid.owner = Vec::new();
        }
        Ok(field)
    }
}

impl Grid {
    fn new(lo: Point, extent: Point, axis: Option<usize>) -> Self {
        let mut cell = (extent.iter().product::<f64>() / MAX as f64)
            .cbrt()
            .max(0.5);
        let size = loop {
            let s = extent.map(|v| (v / cell - 1e-10).ceil() as usize + 3);
            if s.iter().fold(1usize, |n, &v| n.saturating_mul(v)) <= MAX {
                break s;
            }
            cell *= 1.1;
        };
        let n = size.iter().product();
        Self {
            size,
            stride: [1, size[0], size[0] * size[1]],
            origin: lo.map(|v| v - cell),
            cell,
            axis,
            owner: vec![EMPTY; n],
            depth: vec![0.; n],
        }
    }

    fn raster(&mut self, k: usize, shape: &Region, center: Coord) {
        let mut cuts = vec![vec![]; self.size[1]];
        let index = |v: f64, a: usize| {
            (((v - self.origin[a]) / self.cell - 1e-9).ceil() as usize).clamp(1, self.size[a] - 1)
        };
        for poly in shape {
            for edge in std::iter::once(poly.exterior())
                .chain(poly.interiors())
                .flat_map(|r| r.lines())
            {
                let (p, q) = (edge.start - center, edge.end - center);
                let from = index(p.y.min(q.y), 1);
                let to = index(p.y.max(q.y), 1);
                for (j, row) in cuts.iter_mut().enumerate().take(to).skip(from) {
                    let y = self.origin[1] + j as f64 * self.cell;
                    row.push(p.x + (y - p.y) * edge.dx() / edge.dy());
                }
            }
        }
        for (j, row) in cuts.iter_mut().enumerate() {
            let base = k * self.stride[2] + j * self.stride[1];
            row.sort_unstable_by(f64::total_cmp);
            for span in row.chunks_exact(2) {
                self.depth[base + index(span[0], 0)..base + index(span[1], 0)].fill(f32::INFINITY);
            }
        }
    }

    // Lower envelope of parabolas in each row. Applying this independently
    // along the active axes yields squared Euclidean distances in cells.
    fn transform(&mut self, axis: usize) {
        let stride = self.stride[axis];
        let n = self.size[axis];
        let mut sites: Vec<(f64, f64, f64)> = Vec::with_capacity(n);
        for block in self.depth.chunks_exact_mut(stride * n) {
            for line in 0..stride {
                sites.clear();
                for i in 0..n {
                    let v = f64::from(block[line + i * stride]);
                    if !v.is_finite() {
                        continue;
                    }
                    let x = i as f64;
                    let mut begin = f64::NEG_INFINITY;
                    while let Some(&(p, d, left)) = sites.last() {
                        let cross = ((v - d) / (x - p) + x + p) * 0.5;
                        if cross > left {
                            begin = cross;
                            break;
                        }
                        sites.pop();
                    }
                    sites.push((x, v, begin));
                }
                let mut next = 0;
                for i in 0..n {
                    let x = i as f64;
                    while next + 1 < sites.len() && x > sites[next + 1].2 {
                        next += 1;
                    }
                    let (p, d, _) = sites[next];
                    block[line + i * stride] = (d + (x - p).powi(2)) as f32;
                }
            }
        }
    }

    fn xyz(&self, i: usize) -> [usize; 3] {
        [
            i % self.size[0],
            i / self.size[0] % self.size[1],
            i / self.stride[2],
        ]
    }
    fn node(&self, p: [usize; 3]) -> usize {
        p[0] + p[1] * self.stride[1] + p[2] * self.stride[2]
    }
    fn position(&self, i: usize) -> Point {
        let p = self.xyz(i);
        std::array::from_fn(|a| self.origin[a] + self.cell * p[a] as f64)
    }
    fn local(&self, p: Point) -> Point {
        std::array::from_fn(|a| {
            ((p[a] - self.origin[a]) / self.cell).clamp(0., (self.size[a] - 1) as f64)
        })
    }
    fn depth_at(&self, p: Point) -> f64 {
        let q = self.local(p);
        let base: [usize; 3] = std::array::from_fn(|a| (q[a] as usize).min(self.size[a] - 2));
        let [x, y, z]: Point = std::array::from_fn(|a| q[a] - base[a] as f64);
        let i = self.node(base);
        let row = |i: usize| f64::from(self.depth[i]) * (1. - x) + f64::from(self.depth[i + 1]) * x;
        let plane = |i: usize| row(i) * (1. - y) + row(i + self.stride[1]) * y;
        plane(i) * (1. - z) + plane(i + self.stride[2]) * z
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_coarsens_to_fit_and_preserves_a_padding_cell_on_each_face() {
        let grid = Grid::new([-120., -120., 0.], [240., 240., 300.], None);
        assert!(grid.cell > 0.5);
        assert!(grid.depth.len() <= MAX);
        assert_eq!(grid.position(grid.node([1, 1, 1])), [-120., -120., 0.]);
        let last = grid.position(grid.depth.len() - 1);
        assert!(last[0] > 120. && last[1] > 120. && last[2] > 300.);
    }

    #[test]
    fn depth_transform_ignores_only_the_selected_axis() {
        // A 7×7×3 cell slab has a radius of two cells in 3D and
        // four cells when considering only its XY sections.
        for axis in [None, Some(0), Some(1), Some(2)] {
            let mut grid = Grid::new([0.; 3], [3.5, 3.5, 1.5], axis);
            for z in 2..5 {
                for y in 1..8 {
                    for x in 1..8 {
                        let i = grid.node([x, y, z]);
                        grid.depth[i] = f32::INFINITY;
                    }
                }
            }
            for a in 0..3 {
                if axis != Some(a) {
                    grid.transform(a);
                }
            }
            assert_eq!(
                grid.depth[grid.node([4, 4, 3])],
                if axis == Some(2) { 16. } else { 4. }
            );
            assert_eq!(grid.depth[grid.node([4, 4, 1])], 0.);
        }
    }
}
