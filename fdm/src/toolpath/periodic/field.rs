//! Trace directed zero contours of a periodic field on a 0.4 mm grid.
//! Store just the exits of each cell. Only edges that cross zero need
//! sampling at the finer 4 µm resolution.
use super::{Infill, LIMIT, Slice, point};
use crate::{
    surface::Adaptive,
    toolpath::adaptive::{Field as Density, Lattice, Levels},
};
use geo::{
    BooleanOps, BoundingRect, Coord, LineString, MultiLineString, MultiPolygon, Polygon, Rect,
};
use std::f32::consts::TAU;

const PIXEL: f64 = 0.004;
const STEP: usize = 100;
const CELL: f64 = PIXEL * STEP as f64;

struct Field {
    gyroid: bool,
    frequency: f32,
    z: (f32, f32),
    origin: Coord,
    size: [usize; 2],
}

impl Field {
    fn new(slice: Slice, bounds: Rect) -> Self {
        let gyroid = slice.pattern == Infill::Gyroid;
        let width = slice.bead * f64::from(slice.count);
        let (period, speed, pad) = if gyroid {
            let density = 2.44 * slice.density / f64::from(slice.count);
            let bias = (density.max(0.1) * (1. + slice.height / width))
                .sqrt()
                .recip()
                .clamp(1., 2.);
            (TAU * slice.bead as f32 / density as f32, bias, width + CELL)
        } else {
            (
                (4.18 * width / slice.density.min(0.9)) as f32,
                1.,
                width + slice.bead,
            )
        };
        let frequency = TAU / period;
        let align = |v: f64| {
            if gyroid {
                ((v - pad) / CELL).floor() * CELL
            } else {
                v - pad
            }
        };
        let origin = point(align(bounds.min().x), align(bounds.min().y));
        let size = bounds.max() + point(pad, pad) - origin;
        Self {
            gyroid,
            frequency,
            z: (frequency * speed as f32 * slice.z as f32).sin_cos(),
            origin,
            size: [(size.x / PIXEL) as usize, (size.y / PIXEL) as usize],
        }
    }
}

trait Samples {
    type Phase: Copy;
    fn size(&self) -> [usize; 2];
    fn phase(&self, axis: usize, pixel: usize) -> Self::Phase;
    fn value(&self, x: Self::Phase, y: Self::Phase) -> f32;

    // Traverse the crossing from its nonpositive to its positive end.
    // The returned coordinate is the outside edge of the positive pixel.
    fn crossing(&self, x: usize, y: usize, side: usize, step: usize) -> Coord {
        let axis = 1 - side % 2;
        let forward = side < 2;
        let fixed = [x + usize::from(side == 2), y + usize::from(side == 1)][1 - axis];
        let fixed = (fixed - 1) * step;
        let other = self.phase(1 - axis, fixed);
        let base = [x, y][axis] * step;
        let mut lo = base.saturating_sub(step);
        let mut hi = base.min(self.size()[axis]);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let sample = self.phase(axis, mid);
            let f = if axis == 0 {
                self.value(sample, other)
            } else {
                self.value(other, sample)
            };
            if (f < 0.) == forward {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        if axis == 0 {
            point(lo as f64, fixed as f64)
        } else {
            point(fixed as f64, lo as f64)
        }
    }
}

impl Samples for Field {
    type Phase = (f32, f32);
    fn size(&self) -> [usize; 2] {
        self.size
    }
    fn phase(&self, axis: usize, pixel: usize) -> (f32, f32) {
        let base = if axis == 0 {
            self.origin.x
        } else {
            self.origin.y
        };
        ((base + pixel as f64 * PIXEL) as f32 * self.frequency).sin_cos()
    }

    fn value(&self, (sx, cx): (f32, f32), (sy, cy): (f32, f32)) -> f32 {
        let (sz, cz) = self.z;
        if self.gyroid {
            sx * cy + sy * cz + sz * cx
        } else {
            (cx * cx - sx * sx) * sy * cz
                + (cy * cy - sy * sy) * sz * cx
                + (cz * cz - sz * sz) * sx * cy
        }
    }
}
struct Raster<F> {
    origin: Coord,
    size: [usize; 2],
    pixel: f64,
    sample: F,
}
impl<F: Fn(f64, f64) -> f32> Samples for Raster<F> {
    type Phase = f64;
    fn size(&self) -> [usize; 2] {
        self.size
    }
    fn phase(&self, axis: usize, pixel: usize) -> f64 {
        (if axis == 0 {
            self.origin.x
        } else {
            self.origin.y
        }) + pixel as f64 * self.pixel
    }
    fn value(&self, x: f64, y: f64) -> f32 {
        (self.sample)(x, y)
    }
}

impl<F> Raster<F> {
    fn new(bounds: Rect, pad: f64, cell: f64, pixel: f64, sample: F) -> Self {
        let align = |v: f64| ((v - pad - cell) / cell).floor() * cell;
        let origin = point(align(bounds.min().x), align(bounds.min().y));
        let size = bounds.max() + point(pad + cell, pad + cell) - origin;
        Self {
            origin,
            size: [(size.x / pixel) as usize, (size.y / pixel) as usize],
            pixel,
            sample,
        }
    }
}

// Use projected distances in nanometers, as in the reference. Rounding
// before the projection can break ties between equally distant pixels
// and change the entire subdivision of a ring.
fn simplify(ring: &[Coord], origin: Coord) -> LineString {
    const NM: f64 = PIXEL * 1e6;
    let mut keep = vec![origin + ring[0] * PIXEL];
    let mut stack = vec![ring.len() - 1];
    let mut left = 0;
    while let Some(right) = stack.pop() {
        let start = ring[left];
        let axis = (ring[right] - start) * NM;
        let dot = |a: Coord, b: Coord| a.x * b.x + a.y * b.y;
        let length2 = dot(axis, axis);
        let mut largest = (0.04f64 * 1e6).powi(2);
        let mut at = left;
        for (i, &p) in ring[left + 1..right].iter().enumerate() {
            let v = (p - start) * NM;
            let along = dot(axis, v);
            let d = if along <= 0. {
                dot(v, v)
            } else if along >= length2 {
                dot(v - axis, v - axis)
            } else {
                let diff = axis * (along / length2) - v;
                dot(diff, diff)
            };
            if d > largest {
                largest = d;
                at = left + 1 + i;
            }
        }
        if at == left {
            keep.push(origin + ring[right] * PIXEL);
            left = right;
        } else {
            stack.extend([right, at]);
        }
    }
    LineString(keep)
}

pub(super) fn contours(
    slice: Slice,
    bounds: Rect,
    budget: usize,
) -> Result<MultiLineString, String> {
    let field = Field::new(slice, bounds);
    trace(&field, STEP, budget, |ring| simplify(ring, field.origin))
}

pub(super) fn graded(
    field: &Density,
    settings: Adaptive,
    slice: Slice,
    bounds: Rect,
    budget: usize,
) -> Result<MultiLineString, String> {
    // Match the single-precision spacing and pattern rotation used
    // by the reference scalar field. A changed sign at one raster
    // sample can change which vertices the simplifier retains.
    let angle =
        (f64::from(slice.direction.to_radians() as f32) - std::f64::consts::FRAC_PI_4) as f32;
    let (sin, cos) = angle.sin_cos();
    let width = f64::from(slice.bead as f32) * f64::from(slice.count);
    let lattice = Lattice::new(
        field,
        settings,
        slice.pattern,
        width,
        slice.density,
        slice.z - 0.5 * slice.height,
        (f64::from(sin), f64::from(cos)),
    );
    let pad = if slice.pattern == Infill::Gyroid {
        width
    } else {
        width + slice.bead
    };
    let raster = Raster::new(bounds, pad, CELL, PIXEL, |x, y| lattice.value(x, y));
    let mut lines = trace(&raster, STEP, budget, |ring| simplify(ring, raster.origin))?;
    let min = std::f64::consts::TAU * slice.bead;
    lines
        .0
        .retain(|line| line.lines().map(|l| l.dx().hypot(l.dy())).sum::<f64>() >= min);
    Ok(lines)
}

pub(super) fn shells(
    field: &Density,
    settings: Adaptive,
    slice: Slice,
    mask: &Polygon,
    origin: Coord,
    budget: usize,
) -> Result<Vec<(Slice, MultiPolygon)>, String> {
    let levels = Levels::new(
        settings.interior * 0.01 / slice.density,
        settings.gradient,
        1.5,
    );
    let z = slice.z - 0.5 * slice.height;
    let rect = mask.bounding_rect().unwrap();
    let bounds = Rect::new(rect.min() - origin, rect.max() - origin);
    let mut remaining = MultiPolygon(vec![mask.clone()]);
    let mut shells = vec![];
    for i in 0..=levels.count {
        if remaining.0.is_empty() {
            break;
        }
        let (region, inner) = if i == levels.count {
            (remaining, MultiPolygon(vec![]))
        } else {
            let raster = Raster::new(bounds, 0., 0.5, 0.05, |x, y| {
                levels.level(field, [x, y, z]) as f32 - (i as f32 + 0.5)
            });
            let rings = trace(&raster, 10, budget, |ring| {
                LineString(
                    ring.iter()
                        .map(|&v| origin + raster.origin + v * 0.05)
                        .collect(),
                )
            })?;
            let deeper = MultiPolygon(
                rings
                    .0
                    .into_iter()
                    .map(|ring| Polygon::new(ring, vec![]))
                    .collect(),
            );
            // Even-odd boolean operations restore holes in nested rings.
            let inner = remaining.intersection(&deeper);
            (remaining.difference(&inner), inner)
        };
        remaining = inner;
        let density = slice.density * levels.scale(i);
        let mut masks = super::walls::inset(&region, 0.5 * slice.bead);
        crate::dimensions::clean_offset(&mut masks);
        shells.push((Slice { density, ..slice }, masks));
    }
    Ok(shells)
}

fn trace(
    field: &impl Samples,
    step: usize,
    mut budget: usize,
    finish: impl Fn(&[Coord]) -> LineString,
) -> Result<MultiLineString, String> {
    let [nx, ny] = field.size().map(|s| s.div_ceil(step));
    let stride = nx + 1;
    let cells = stride.checked_mul(ny + 1).ok_or(LIMIT)?;
    if cells > budget.saturating_mul(4).max(65536) {
        return Err(LIMIT.into());
    }
    let xs: Vec<_> = (0..nx).map(|i| field.phase(0, i * step)).collect();
    let mut exits = vec![0u8; cells];
    let mut prev = vec![false; nx + 2];
    let mut row = prev.clone();
    for y in 0..=ny {
        if y == ny {
            row.fill(false);
        } else {
            let phase = field.phase(1, y * step);
            for (p, &x) in row[1..].iter_mut().zip(&xs) {
                *p = field.value(x, phase) > 0.;
            }
        }
        for x in 0..stride {
            // Ordered left, bottom, right, top, with a negative border.
            let (a, b, c, d) = (prev[x], row[x], row[x + 1], prev[x + 1]);
            exits[y * stride + x] = u8::from(!a && b)
                | (u8::from(!b && c) << 1)
                | (u8::from(!c && d) << 2)
                | (u8::from(!d && a) << 3);
        }
        std::mem::swap(&mut row, &mut prev);
    }
    let mut lines = Vec::new();
    for start in 0..cells {
        while exits[start] != 0 {
            let mut cell = start;
            let mut ring = Vec::new();
            let mut turn = 0;
            loop {
                budget = budget.checked_sub(1).ok_or(LIMIT)?;
                let choices = exits[cell];
                if choices == 0 {
                    return Err(crate::slicing::INVALID.into());
                }
                // Keep diagonally touching positive corners disconnected.
                let side = if choices.count_ones() == 1 {
                    choices.trailing_zeros() as usize
                } else if ring.is_empty() {
                    (choices & 6).trailing_zeros() as usize
                } else {
                    turn
                };
                exits[cell] &= !(1 << side);
                ring.push(field.crossing(cell % stride, cell / stride, side, step));
                turn = (side + 1) % 4;
                cell = match side {
                    0 => cell - 1,
                    1 => cell + stride,
                    2 => cell + 1,
                    _ => cell - stride,
                };
                if cell == start {
                    break;
                }
            }
            ring.push(ring[0]);
            let line = finish(&ring);
            if line.0.len() > 2 {
                lines.push(line);
            }
        }
    }
    Ok(MultiLineString(lines))
}
