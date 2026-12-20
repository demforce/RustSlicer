use super::{GrayImage, Input, MultiPolygon, Value, Volume, json};
use geo::{Coord, LinesIter};

pub(super) struct Screen {
    size: [usize; 2],
    pitch: [f64; 2],
    portrait: bool,
    mirror: [bool; 2],
    gamma: f64,
}

impl Screen {
    pub fn new(p: &Input<'_>, v: Volume) -> Result<Self, String> {
        let mut size = [
            p.integer("display_pixels_x", 2560, 100, 32768)?,
            p.integer("display_pixels_y", 1440, 100, 32768)?,
        ];
        if size[0] * size[1] > 64_000_000 {
            return Err("Schermo SLA oltre 64 milioni di pixel.".into());
        }
        let portrait = match p.text("display_orientation", "portrait")? {
            "portrait" => true,
            "landscape" => false,
            _ => return Err("display_orientation richiede portrait o landscape.".into()),
        };
        let mut span = [v.x, v.y];
        if portrait {
            size.swap(0, 1);
            span.swap(0, 1);
        }
        Ok(Self {
            size,
            portrait,
            pitch: std::array::from_fn(|i| span[i] / size[i] as f64),
            mirror: [
                p.flag("display_mirror_x", true)?,
                p.flag("display_mirror_y", false)?,
            ],
            gamma: p.number("gamma_correction", 1., 0., 1.)?,
        })
    }
    pub fn report(&self) -> Value {
        json!({"size_px":self.size,"pixel_mm":self.pitch,"portrait":self.portrait,"mirror":self.mirror,"gamma":self.gamma})
    }
    fn pixel(&self, p: Coord) -> [f64; 2] {
        // RasterBase::Trafo reverses X in portrait and Y for top-left origin.
        let mut x = p.x / self.pitch[0];
        let mut y = p.y / self.pitch[1];
        if self.portrait {
            std::mem::swap(&mut x, &mut y);
        }
        if self.portrait != self.mirror[0] {
            x = self.size[0] as f64 - x;
        }
        if !self.mirror[1] {
            y = self.size[1] as f64 - y;
        }
        [x, y]
    }
    /// Accumulate signed trapezoid areas on the same 1/256-pixel lattice
    /// as AGG. Only edge cells need integration. A prefix sum fills spans.
    pub fn draw(&self, region: &MultiPolygon) -> Result<GrayImage, String> {
        let [w, h] = self.size;
        let mut rows = vec![Vec::new(); h];
        let mut budget = 8_000_000usize;
        for line in region.lines_iter() {
            let fixed = |p| self.pixel(p).map(|v| (v * UNIT as f64).round() as i64);
            let [x, y] = fixed(line.start);
            let [u, v] = fixed(line.end);
            if y == v {
                continue;
            }
            let work = (x.abs_diff(u) + y.abs_diff(v)) / UNIT as u64 + 3;
            budget = budget
                .checked_sub(work as usize)
                .ok_or("Maschera SLA troppo complessa.")?;
            for (row, lo, hi, a, b) in fragments(y, x, v, u) {
                if let Some(bucket) = rows.get_mut(row as usize) {
                    bucket.push((a, lo, b, hi));
                }
            }
        }
        let gamma: [u8; 256] = std::array::from_fn(|i| {
            if self.gamma == 0. {
                u8::from(i >= 128) * 255
            } else {
                ((i as f64 / 255.).powf(self.gamma) * 255.).round() as u8
            }
        });
        let mut mask = GrayImage::new(w as u32, h as u32);
        let mut cells = vec![(0i64, 0i64); w];
        for (row, out) in rows.iter().zip(mask.as_mut().chunks_mut(w)) {
            if row.is_empty() {
                continue;
            }
            cells.fill((0, 0));
            let mut winding = 0;
            for &(x, y, u, v) in row {
                for (col, left, right, a, b) in fragments(x, y, u, v) {
                    let dy = b - a;
                    if col < 0 {
                        winding += dy;
                    } else if let Some((height, area)) = cells.get_mut(col as usize) {
                        *height += dy;
                        *area += (left + right - 2 * col * UNIT) * dy;
                    }
                }
            }
            for (value, &(height, area)) in out.iter_mut().zip(&cells) {
                winding += height;
                let coverage = (winding + (-area).div_euclid(2 * UNIT))
                    .unsigned_abs()
                    .min(255);
                *value = gamma[coverage as usize];
            }
        }
        Ok(mask)
    }
}

const UNIT: i64 = 256;

/// Split a directed segment at grid boundaries along one axis. Interpolate
/// each intersection from the original endpoints to avoid cumulative drift.
fn fragments(x: i64, y: i64, u: i64, v: i64) -> impl Iterator<Item = (i64, i64, i64, i64, i64)> {
    let start = x.min(u).div_euclid(UNIT);
    let end = (x.max(u) - 1).div_euclid(UNIT).max(start);
    (start..=end).map(move |cell| {
        let clip = |t: i64| t.clamp(cell * UNIT, (cell + 1) * UNIT);
        let at = |t: i64| {
            let distance = (t - x).abs();
            let rise = i128::from(distance) * i128::from(v - y);
            y + rise.div_euclid(i128::from((u - x).abs())) as i64
        };
        let (a, b) = (clip(x), clip(u));
        if x == u {
            (cell, x, u, y, v)
        } else {
            (cell, a, b, at(a), at(b))
        }
    })
}
