//! Three-dimensional morphological opening of the cavity. A ball of radius
//! R intersects a slab at distance dz in a disk of radius sqrt(R²-dz²).
//! Intersect inward offsets to erode, then unite outward offsets to dilate.
//! Constant sections share one slab, including the full height of prisms.
use super::{Input, Mesh, Planes, Slicing, visit_layers};
use geo::{
    BooleanOps, Buffer, CoordsIter, MultiPolygon,
    algorithm::{
        buffer::{BufferStyle, LineJoin},
        orient::{Direction, Orient},
    },
};
use serde_json::{Value, json};

const EPS: f64 = 1e-6;
const LIMIT: &str = "Svuotamento SLA troppo complesso.";

struct Slab {
    low: f64,
    high: f64,
    shape: MultiPolygon,
}
#[derive(Default)]
struct Stack {
    slabs: Vec<Slab>,
    coords: usize,
}
impl Stack {
    fn push(&mut self, low: f64, high: f64, shape: MultiPolygon) -> Result<(), String> {
        if let Some(last) = self.slabs.last_mut()
            && last.shape == shape
            && (low - last.high).abs() < EPS
        {
            last.high = high;
            return Ok(());
        }
        self.coords += shape.coords_count();
        if self.coords > 2_000_000 {
            return Err(LIMIT.into());
        }
        self.slabs.push(Slab { low, high, shape });
        Ok(())
    }
    fn near(&self, z: f64, r: f64) -> &[Slab] {
        let first = self.slabs.partition_point(|s| s.high < z - r);
        let last = self.slabs.partition_point(|s| s.low <= z + r);
        &self.slabs[first..last]
    }
}

struct Geometry {
    thickness: f64,
    closing: f64,
    scale: f64,
    work: usize,
}
impl Geometry {
    fn take(&mut self, n: usize) -> Result<(), String> {
        self.work = self.work.checked_sub(n).ok_or(LIMIT)?;
        Ok(())
    }
    fn project(
        &mut self,
        stack: &Stack,
        z: f64,
        r: f64,
        inward: bool,
    ) -> Result<MultiPolygon, String> {
        let mut result: Option<MultiPolygon> = None;
        for slab in stack.near(z, r) {
            let dz = (slab.low - z).max(z - slab.high).max(0.);
            if dz >= r {
                continue;
            }
            if slab.shape.0.is_empty() {
                if inward {
                    return Ok(MultiPolygon::empty());
                }
                continue;
            }
            self.take(64 + slab.shape.coords_count())?;
            let radius = (r * r - dz * dz).sqrt();
            // Limit the sagitta of circular joins to a fraction of a voxel.
            let step = 2. * (1. - 0.02 / (self.scale * radius)).clamp(0., 1.).acos();
            let style = BufferStyle::new(if inward { -radius } else { radius })
                .line_join(LineJoin::Round(step));
            let offset = slab.shape.buffer_with_style(style);
            if inward && offset.0.is_empty() {
                return Ok(offset);
            }
            result = Some(if let Some(prev) = result {
                self.take(prev.coords_count() + offset.coords_count())?;
                if inward {
                    prev.intersection(&offset)
                } else {
                    prev.union(&offset)
                }
            } else {
                offset
            });
            if inward && result.as_ref().is_some_and(|s| s.0.is_empty()) {
                break;
            }
        }
        Ok(result.unwrap_or_else(MultiPolygon::empty))
    }

    fn erode(&mut self, source: &Stack, height: f64) -> Result<Stack, String> {
        let mut core = Stack::default();
        let r = self.thickness + self.closing;
        let mut cuts = vec![r, height - r];
        // At a flat ledge the footprint can change abruptly when the
        // erosion ball first reaches the ledge. Preserve those heights.
        for s in source.slabs.iter().skip(1) {
            cuts.extend(
                [s.low - r, s.low, s.low + r]
                    .into_iter()
                    .filter(|z| *z > r && *z < height - r),
            );
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < EPS);
        for pair in cuts.windows(2) {
            let (lo, hi) = (pair[0], pair[1]);
            let n = if source.near((lo + hi) / 2., r).len() == 1 {
                1
            } else {
                ((hi - lo) * self.scale).ceil() as usize
            };
            let step = (hi - lo) / n as f64;
            for k in 0..n {
                let low = lo + k as f64 * step;
                let shape = self.project(source, low + step / 2., r, true)?;
                if !shape.0.is_empty() {
                    core.push(low, low + step, shape)?
                }
            }
        }
        Ok(core)
    }
}

pub(super) struct Cavity {
    enabled: bool,
    geometry: Geometry,
    indices: Vec<Option<usize>>,
    shapes: Vec<MultiPolygon>,
}

impl Cavity {
    pub fn build(
        p: &Input<'_>,
        model: &Mesh,
        offset: [f64; 2],
        planes: &Planes,
        slicing: Slicing,
    ) -> Result<Self, String> {
        let mut cavity = Self {
            enabled: p.flag("hollowing_enable", false)?,
            geometry: Geometry {
                thickness: p.number("hollowing_min_thickness", 3., 1., 10.)?,
                closing: p.number("hollowing_closing_distance", 2., 0., 10.)?,
                scale: 3.5 + 4.5 * p.number("hollowing_quality", 0.5, 0., 1.)?,
                work: 80_000_000,
            },
            indices: vec![],
            shapes: vec![],
        };
        if !cavity.enabled {
            return Ok(cavity);
        }
        let g = &mut cavity.geometry;
        let height = model
            .triangles()
            .iter()
            .flatten()
            .map(|p| p[2])
            .fold(model.base(), f64::max)
            - model.base();
        let b = model.xy_bounds(offset);
        if height.min(b.width()).min(b.height()) <= 2. * (g.thickness + g.closing) + EPS {
            return Ok(cavity);
        }
        let grid = Planes::hollow(model, 1. / g.scale, height)?;
        let mut source = Stack::default();
        visit_layers(model, offset, &grid, slicing, |layer, _, cut| {
            let shape = if layer.contours.is_empty() {
                MultiPolygon::empty()
            } else {
                match cut {
                    Some(m) => m,
                    None => slicing.material(&layer.contours)?,
                }
            };
            source.push(layer.top - layer.thickness, layer.top, shape)
        })?;
        let core = g.erode(&source, height)?;
        if core.slabs.is_empty() {
            return Ok(cavity);
        }
        let mut stored = 0;
        let mut previous = None;
        for i in 0..planes.len() {
            let z = planes.mesh_z(i) - model.base();
            let nearby = core.near(z, g.closing);
            if z < g.thickness || z >= height - g.thickness || nearby.is_empty() {
                cavity.indices.push(None);
                continue;
            }
            // A ball wholly inside the vertical span of a uniform
            // footprint has the same projection at every exposure.
            let key = match nearby {
                [s] if z >= s.low && z < s.high => Some(s.low),
                _ => None,
            };
            if key.is_some() && key == previous {
                cavity.indices.push(Some(cavity.shapes.len() - 1));
                continue;
            }
            let void = if g.closing == 0. {
                nearby
                    .iter()
                    .find(|s| z >= s.low && z < s.high)
                    .map_or_else(MultiPolygon::empty, |s| s.shape.clone())
            } else {
                g.project(&core, z, g.closing, false)?
            };
            previous = None;
            if void.0.is_empty() {
                cavity.indices.push(None);
            } else {
                stored += void.coords_count();
                if stored > 2_000_000 {
                    return Err(LIMIT.into());
                }
                previous = key;
                cavity.indices.push(Some(cavity.shapes.len()));
                cavity.shapes.push(void);
            }
        }
        Ok(cavity)
    }
    pub fn index(&self, i: usize) -> Option<usize> {
        self.indices.get(i).copied().flatten()
    }
    pub fn section(&self, i: usize) -> Option<&MultiPolygon> {
        self.index(i).map(|id| &self.shapes[id])
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn report(&self, removed: f64) -> Value {
        let g = &self.geometry;
        json!({"enabled":self.enabled,"generated":removed>EPS,"thickness_mm":g.thickness,
            "closing_distance_mm":g.closing,"quality":(g.scale-3.5)/4.5,"samples_per_mm":g.scale})
    }
}
pub(super) fn subtract(region: &MultiPolygon, void: &MultiPolygon) -> MultiPolygon {
    region.difference(void).orient(Direction::Default)
}
