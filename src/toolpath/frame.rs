//! Rows on a rectangular face, including diagonal infill and ironing.
use super::{EPS, Paths, Role, supports};
use crate::slice::Point2;

pub(super) struct Rows {
    pub center: Point2,
    pub step: f64,
    pub bead: f64,
    pub limit: f64,
    pub count: usize,
}

// Trace both ends of a slanted row against a rectangle inset perpendicular
// to the walls. A fixed retreat along the extrusion direction would leave
// the turn too close to a wall when the crossing angle is shallow.
impl Paths {
    pub(super) fn box_rows(
        &mut self,
        rect: geo::Rect,
        role: Role,
        angle: f64,
        rows: Rows,
    ) -> Result<bool, String> {
        let Rows {
            center,
            step: pitch,
            bead,
            limit,
            count,
        } = rows;
        // An ironing sweep is monotonic. Rotating it by 180 degrees
        // changes its starting edge even though the lines stay parallel.
        let angle = if role == Role::Ironing {
            angle
        } else {
            angle.rem_euclid(180.)
        };
        let (sin, cos) = angle.to_radians().sin_cos();
        let ux = [cos, sin];
        let uy = [-sin, cos];
        let lo: Point2 = rect.min().into();
        let hi: Point2 = rect.max().into();
        if rect.width().min(rect.height()) <= bead + EPS {
            return Ok(false);
        }
        let mid: Point2 = rect.center().into();
        // A modifier clips the face, but the ironing grid still starts
        // half a pitch from the object's origin (Fill.cpp, make_ironing).
        let iron = role == Role::Ironing;
        let mid_grid = if iron { center } else { mid };
        let origin = if role == Role::Sparse {
            center
        } else if iron || count % 2 == 0 {
            [
                mid_grid[0] + uy[0] * pitch * 0.5,
                mid_grid[1] + uy[1] * pitch * 0.5,
            ]
        } else {
            mid
        };
        let dy = (mid[0] - origin[0]) * uy[0] + (mid[1] - origin[1]) * uy[1];
        let reach =
            ((rect.width() - bead) * uy[0].abs() + (rect.height() - bead) * uy[1].abs()) * 0.5;
        let first = ((dy - reach + if iron { -EPS } else { EPS }) / pitch).ceil() as i64;
        let last = ((dy + reach - EPS) / pitch).floor() as i64;
        if first >= last {
            return Ok(false);
        }
        let inset =
            geo::Rect::new(lo.map(|x| x + bead * 0.5), hi.map(|x| x - bead * 0.5)).to_polygon();
        let mut previous = None;
        let mut loose = Vec::new();
        for row in first..=last {
            let at = |axis: usize| origin[axis] + row as f64 * pitch * uy[axis];
            let endpoints = |margin: f64| {
                let mut start = f64::NEG_INFINITY;
                let mut end = f64::INFINITY;
                for k in 0..2 {
                    if ux[k].abs() < 1e-14 {
                        continue;
                    }
                    let a = (lo[k] + margin - at(k)) / ux[k];
                    let b = (hi[k] - margin - at(k)) / ux[k];
                    start = start.max(a.min(b));
                    end = end.min(a.max(b));
                }
                let point = |t: f64| [at(0) + ux[0] * t, at(1) + ux[1] * t];
                if (row - first) % 2 == 0 {
                    (point(end), point(start))
                } else {
                    (point(start), point(end))
                }
            };
            let (entry, exit) = endpoints(0.5 * bead);
            let (free_start, free_end) = endpoints(0.05 * bead);
            if role == Role::Sparse && limit == 0. {
                if loose.len() >= self.remaining {
                    return Err(super::LIMIT.into());
                }
                loose.extend([free_start, free_end]);
                continue;
            }
            if let Some((from, free)) = previous {
                if let Some(via) = supports::link(&inset, from, entry, limit) {
                    self.push(from, role)?;
                    for v in via {
                        self.push(v, role)?;
                    }
                    self.push(entry, role)?;
                } else {
                    self.push(free, role)?;
                    self.push(free_start, Role::Travel)?;
                }
            } else {
                self.push(free_start, Role::Travel)?;
            }
            previous = Some((exit, free_end));
            if row == last {
                self.push(free_end, role)?;
            }
        }
        if !loose.is_empty() {
            for entry in self.routes.rows(self.last, &loose) {
                self.push(loose[entry], Role::Travel)?;
                self.push(loose[entry ^ 1], role)?;
            }
        }
        Ok(true)
    }
}
