//! Two-dimensional hexagon ribs and horizontal sections of an
//! octahedral lattice. All coordinates here are in the pattern frame.
use super::{LIMIT, Slice, point};
use geo::{Coord, LineString, MultiLineString, Rect};
use std::f64::consts::SQRT_2;

fn snap(x: f64, step: f64) -> f64 {
    step * (x / step).floor()
}

impl Slice {
    pub(super) fn pivot(self) -> Coord {
        let d = self.bead * f64::from(self.count) / self.density;
        point(d, 2. * d / 3_f64.sqrt())
    }

    pub(super) fn hexagons(self, bounds: Rect, budget: usize) -> Result<MultiLineString, String> {
        let Coord { x: d, y: side } = self.pivot();
        let pitch = 3. * side;
        let lo = point(snap(bounds.min().x, 2. * d), snap(bounds.min().y, pitch));
        let span = bounds.max() - lo;
        let cols = (span.x / (2. * d)).floor() as usize + 1;
        let rows = (span.y / pitch).floor() as usize + 1;
        if cols.saturating_mul(rows) > budget / 10 {
            return Err(LIMIT.into());
        }
        let dx = 0.5 * self.bead * f64::from(self.count);
        let dy = dx / 3_f64.sqrt();
        let mut lines = Vec::with_capacity(cols);
        // Trace the two halves of each column in opposite directions.
        // Mirroring about the center leaves a full bundle between ribs.
        for col in 0..cols {
            let center = lo.x + (2 * col + 1) as f64 * d;
            let mut line = Vec::with_capacity(8 * rows + 2);
            for sign in [-1., 1.] {
                let near = center + sign * dx;
                let far = center + sign * (d - dx);
                line.push(point(near, lo.y + dy));
                for j in 0..rows {
                    let y = lo.y + j as f64 * pitch;
                    line.extend([
                        point(far, y + 0.5 * side - dy),
                        point(far, y + 1.5 * side + dy),
                        point(near, y + 2. * side - dy),
                        point(near, y + pitch + dy),
                    ]);
                }
                if sign < 0. {
                    line.reverse();
                }
            }
            lines.push(LineString(line));
        }
        Ok(MultiLineString(lines))
    }

    pub(super) fn octahedra(
        self,
        bounds: Rect,
        layers: usize,
        tops: bool,
        mut budget: usize,
    ) -> Result<MultiLineString, String> {
        // At high densities synchronize each half-cycle to one layer.
        let spacing = self.bead * f64::from(self.count) / self.density;
        let mut size = (SQRT_2 + 1.) * 0.5 * spacing;
        let mut scale = SQRT_2;
        if self.density > 0.42 || 2. * size / (scale * self.height) + 0.05 < 2. {
            size = 1.1 * spacing;
            scale = size / self.height;
        }
        let phase = (self.z * scale + 0.5 * self.height) / size;
        let vertical = phase.floor() as i64 % 2 == 1;
        let axes = |p: Coord| if vertical { point(p.y, p.x) } else { p };
        let orientation = if vertical { 1. } else { -1. };
        // The flats shrink as the layer approaches the square faces.
        let amplitude = (phase.fract() - 0.5) * size * 0.5 * orientation;
        let inset = amplitude.abs();
        let low = axes(bounds.min()) - point(5., 5.) * self.bead;
        let origin = point(snap(low.x, 2. * size), snap(low.y, 2. * size));
        let span = axes(bounds.max()) + point(5., 5.) * self.bead - origin;
        let cols = (span.x / size).ceil() as usize;
        let rows = (span.y / size).ceil() as usize;
        let mut lines = Vec::new();
        for row in 0..rows {
            let base = row as f64 * size;
            for copy in 0..self.count {
                budget = budget.checked_sub(2 * cols + 2).ok_or(LIMIT)?;
                let across = (f64::from(copy) - 0.5 * f64::from(self.count - 1)) * self.bead;
                let miter = (SQRT_2 - 1.) * across;
                let at = |x, y| axes(origin + point(x, base + across + y));
                let mut pts = vec![at(0., miter)];
                for col in 0..cols {
                    let offset = if (row + col) % 2 == 0 {
                        -amplitude
                    } else {
                        amplitude
                    };
                    let reach = inset - offset.signum() * miter;
                    pts.extend([
                        at(col as f64 * size + reach, offset),
                        at((col + 1) as f64 * size - reach, offset),
                    ]);
                }
                pts.push(at(cols as f64 * size, miter));
                lines.push(LineString(pts));
            }
        }
        let step = self.height * layers as f64 * scale / size;
        let prev = phase - step * f64::from(self.count);
        if tops && (phase.floor() - prev.floor()).rem_euclid(2.) > 0. {
            let depth = ((phase.fract() / step).floor() as usize + 1).min(self.count as usize);
            let mut along = inset - (SQRT_2 - 1.) * 0.5 * f64::from(self.count) * self.bead;
            if self.count == 1 {
                along = inset;
            }
            let mut across = inset + 0.5 * f64::from(self.count + 1) * self.bead;
            let transpose = depth.is_multiple_of(2);
            if transpose {
                std::mem::swap(&mut along, &mut across);
            }
            let intervals = ((size - 2. * across) * SQRT_2 / self.bead).floor() as usize;
            if intervals > 0 {
                for col in 0..cols {
                    for row in 0..rows {
                        if ((col + row) % 2 == 0) != vertical {
                            continue;
                        }
                        budget = budget.checked_sub(2 * (intervals + 1)).ok_or(LIMIT)?;
                        let start = origin + point(col as f64, row as f64) * size;
                        let mut pts = Vec::with_capacity(2 * (intervals + 1));
                        for i in 0..=intervals {
                            let t = across + (size - 2. * across) * i as f64 / intervals as f64;
                            let ends = if (i + col + row) % 2 == 0 {
                                [along, size - along]
                            } else {
                                [size - along, along]
                            };
                            pts.extend(ends.map(|x| {
                                axes(start + if transpose { point(t, x) } else { point(x, t) })
                            }));
                        }
                        lines.push(LineString(pts));
                    }
                }
            }
        }
        Ok(MultiLineString(lines))
    }
}
