//! Cross Hatch changes axis by folding straight runs toward the next
//! family of lines. All lengths, including the Z cycle, use the same grid.
use super::{LIMIT, Slice, point, walls};
use geo::{BoundingRect, Coord, LineString, MultiLineString, Polygon, Rect};

struct Phase {
    pitch: f64,
    vertical: bool,
    fold: f64,
}

// Two antipodal tips can be equally far apart along the perimeter.
// Estimate which direction the integer clipping sweep favors without
// moving either deposited point off its wall.
#[derive(Clone, Copy, Default)]
pub(in crate::toolpath) struct HatchTie {
    shift: [f64; 2],
    advance: [f64; 2],
    pub(in crate::toolpath) tight_rows: Option<f64>,
}

impl HatchTie {
    pub(in crate::toolpath) fn shifted(self) -> bool {
        self.shift[1] > 0.
    }

    pub(in crate::toolpath) fn side(
        self,
        axis: usize,
        delta: f64,
        exit: [f64; 2],
    ) -> Option<usize> {
        let along = if exit[0].abs().min(exit[1].abs()) < 1e-6 {
            0.
        } else {
            self.advance[axis].copysign(exit[0] * exit[1])
        };
        let step = along - self.shift[axis];
        (step != 0.).then_some(usize::from(delta * step > 0.))
    }
}

impl Slice {
    fn hatch_phase(self) -> Phase {
        // The reference truncates twice to whole nanometers before
        // computing Z cycles. A pitch error accumulates up the part.
        let density = self.density as f32;
        let spacing = f64::from(self.bead as f32);
        let nominal = (spacing * 1e6 / f64::from(density / f32::from(self.count))).floor();
        let pitch = (1.08 * nominal).floor() * 1e-6;
        let straight = if density < 0.3 {
            (1. - f64::from((-5. * density).exp())).max(0.2)
        } else {
            1.
        };
        let period = straight + 0.4;
        let z = self.z / pitch + 0.5 * straight + 0.4;
        let mut vertical = z.rem_euclid(2. * period) < period;
        let t = (z.rem_euclid(period) - straight) / 0.4;
        // Approach from one axis and leave on the other. The extra tenth
        // keeps adjacent strokes in contact through the change of direction.
        let fold = if t < 0. {
            0.
        } else {
            if t >= 0.5 {
                vertical = !vertical;
            }
            pitch * 0.5 * (0.1 + t.min(1. - t))
        };
        Phase {
            pitch,
            vertical,
            fold,
        }
    }

    pub(super) fn hatch_tie(
        self,
        mask: &Polygon,
        origin: Coord,
        anchor: f64,
        bounds: Rect,
    ) -> Option<HatchTie> {
        let [ring] = mask.interiors() else {
            return None;
        };
        let outer = walls::box_bounds(mask.exterior())?;
        let bore = ring.bounding_rect()?;
        for rect in [outer, bore] {
            let shift = rect.center() - origin;
            if shift.x.abs().max(shift.y.abs()) > 1e-6 {
                return None;
            }
        }
        // Cross Hatch rounds a cycle's vertices before it tiles the
        // plane. Compute the rise and run in integer nanometers.
        let Phase {
            pitch,
            vertical,
            fold,
        } = self.hatch_phase();
        // A straight pass just beyond the bore can run alongside one
        // return. Pair the full rows on the outside first when there is
        // room for a pair above and below. A closer pass would overlap
        // the return (the same 0.8 pitch exclusion as open_ends).
        let inner = bore.height() * 0.5;
        let next = ((inner / pitch).floor() + 1.) * pitch;
        let tight_rows = (!vertical
            && fold == 0.
            && inner > pitch
            && next + pitch < outer.height() * 0.5
            && (0.8 * self.bead..1.5 * self.bead).contains(&(next - inner)))
        .then_some(origin.y);
        let clearance = 0.5 * (outer.width() - bore.width()).max(outer.height() - bore.height());
        // The reference slices centered vertices in scaled f32 coordinates.
        // At a half-integer, floor(x + 0.5) on opposite sides leaves the
        // contour displaced half a grid cell from the infill origin. Use
        // the original model span here, before offsets or polygon cleanup.
        let half = bounds.width() * 0.5e6;
        let scaled = f64::from(half as f32);
        let shifted = scaled.fract() == 0.5 && (bounds.height() * 0.5e6) as f32 == half as f32;
        // Approximate the difference between reflected clipping columns
        // in nanometers. A half-cell residual adds a column in X. In Y
        // allow a second row when the f32 conversion rounded outward.
        let shift = if shifted {
            if scaled > half { [2., 2.] } else { [2., 1.] }
        } else if clearance >= anchor {
            // With room for the entire hook prefer the longer free edge.
            return Some(HatchTie {
                tight_rows,
                ..Default::default()
            });
        } else {
            [1., 0.]
        };
        let pitch = (pitch * 1e6).round();
        let offset = fold * 1e6;
        let lo = (0.5 * pitch - offset).round();
        let hi = (0.5 * pitch + offset).round();
        let step = pitch + lo - hi;
        let fold = offset.round();
        // Project both grid columns onto the folded line. In the
        // transposed family exchange plateau width and sloping run.
        let project = |extent: f64, columns: f64, swap: bool| {
            let (start, run, rise) = if swap {
                (-fold, 2. * fold, step)
            } else {
                (hi, step, 2. * fold)
            };
            let x = ((extent * 0.5e6).round() + 2. - start).rem_euclid(pitch);
            if run > 0. && x <= run {
                (x * rise / run).floor() - ((x - columns) * rise / run).floor()
            } else {
                0.
            }
        };
        let advance = [
            project(outer.height(), shift[1], !vertical),
            project(outer.width(), shift[0], vertical),
        ];
        Some(HatchTie {
            advance,
            shift,
            tight_rows,
        })
    }

    pub(super) fn crosshatch(self, bounds: Rect, budget: usize) -> Result<MultiLineString, String> {
        let Phase {
            pitch,
            vertical,
            fold,
        } = self.hatch_phase();
        let grid = 4. * pitch;
        let snap = |x: f64| grid * (x / grid).floor();
        let origin = point(snap(bounds.min().x), snap(bounds.min().y));
        let span = bounds.max() - origin;
        let (length, width) = if vertical {
            (span.y, span.x)
        } else {
            (span.x, span.y)
        };
        let at = |u, v| origin + if vertical { point(v, u) } else { point(u, v) };
        if fold == 0. {
            let count = (width / pitch).floor() as usize + 1;
            if count > budget / 2 {
                return Err(LIMIT.into());
            }
            return Ok(MultiLineString(
                (0..count)
                    .map(|i| {
                        // Horizontal clip edges are visited from top to bottom.
                        let row = if vertical { i } else { count - 1 - i };
                        let v = pitch * row as f64;
                        LineString(vec![at(0., v), at(length, v)])
                    })
                    .collect(),
            ));
        }

        // Stagger the plateaus of neighboring lines by half a wavelength.
        // Leave two cycles of headroom for clipping and offset copies.
        let wavelength = 2. * pitch;
        let cycles = (length / wavelength).floor() as usize + 2;
        let rows = (width / wavelength).floor() as usize + 2;
        if cycles.saturating_mul(rows) > budget / 8 {
            return Err(LIMIT.into());
        }
        let mut lines = Vec::with_capacity(2 * rows);
        for parity in [0., 1.] {
            for j in 0..rows {
                let v = (2. * j as f64 + parity) * pitch;
                let mut row = Vec::with_capacity(4 * cycles);
                for i in 0..2 * cycles {
                    let u = (i as f64 + 0.5 - parity) * pitch;
                    let level = if i % 2 == 0 { v + fold } else { v - fold };
                    row.extend([at(u - fold, level), at(u + fold, level)]);
                }
                lines.push(LineString(row));
            }
        }
        Ok(MultiLineString(lines))
    }
}
