//! Phase-locked zigzags. Allocate row numbers on a square enclosing
//! every orientation of the body before intersecting individual islands.
use super::{Band, Grid, Hit, Infill, Paths, contour_arcs, walls};
use crate::{job::Process, toolpath::Region};
use geo::{BooleanOps, Coord, MultiPolygon, Rect};
use std::f64::consts::FRAC_1_SQRT_2;

#[derive(Clone, Copy)]
pub(super) struct Phase {
    pub mirror: bool,
    pub locked: bool,
    pub rows: i64,
}

struct Scan {
    bounds: Rect,
    bead: f64,
    mirror: bool,
    limit: f64,
    locked: bool,
}

impl Scan {
    fn fill(
        &mut self,
        paths: &mut Paths,
        region: &Region,
        angle: f64,
        density: f64,
        shift: f64,
    ) -> Result<(), String> {
        if density == 0. || region.0.is_empty() {
            return Ok(());
        }
        let angle = if self.mirror { -angle } else { angle };
        let (sin, cos) = angle.to_radians().sin_cos();
        let half = self.bounds.width().max(self.bounds.height()) * FRAC_1_SQRT_2;
        let across = Coord { x: -sin, y: cos };
        for poly in region {
            let bead = self.bead;
            let solid = density == 100.;
            if solid {
                // In a solid subregion, fit complete intervals to the
                // projected span and retain the new pitch for the skin.
                let mut low = f64::INFINITY;
                let mut high = f64::NEG_INFINITY;
                for v in poly.exterior().coords() {
                    let x = v.x * across.x + v.y * across.y;
                    low = low.min(x);
                    high = high.max(x);
                }
                let span = high - low;
                let count = (span / bead).floor();
                if count > 0. {
                    self.bead = (span / count).min(bead * 1.2);
                }
            }
            let pitch = self.bead * 100. / density;
            if !pitch.is_finite() {
                return Err("Densità a zig zag troppo bassa.".into());
            }
            // Reduce the shift by pairs of rows. An odd shift changes
            // which end of each disconnected stroke begins a return.
            let steps = (shift / pitch).trunc() as i64;
            let flip = steps % 2 != 0;
            let edge = if solid {
                -half
            } else {
                -(half / pitch).ceil() * pitch
            };
            let mut offset = edge + shift - (steps - i64::from(flip)) as f64 * pitch;
            if solid {
                offset += (pitch + 0.0001) * 0.5;
            }
            let n = ((half - edge) / pitch).ceil() as i64 + i64::from(flip);
            let origin = self.bounds.center() + across * offset;
            let grid = Grid::model(origin.into(), angle, pitch, bead);
            paths.span_rows(
                poly,
                &grid,
                self.limit,
                super::Rows::Zag(Phase {
                    mirror: self.mirror,
                    rows: n,
                    locked: self.locked,
                }),
            )?;
        }
        Ok(())
    }
}

impl Paths {
    pub(in crate::toolpath) fn zag_rows(
        &mut self,
        layer: &Band,
        region: &Region,
        p: Process,
        angle: f64,
        bead: f64,
    ) -> Result<(), String> {
        let zag = self.surface.zag;
        let index = layer.index + self.raft_layers;
        let shift = if p.pattern == Infill::ZigZag {
            0.
        } else {
            zag.shift * (index / 2) as f64 * if index.is_multiple_of(2) { -1. } else { 1. }
        };
        let nominal = self.nominal;
        let contours = region
            .iter()
            .any(|poly| !poly.interiors().is_empty())
            .then(|| layer.sparse_contours(region, bead, self.surface.overlap));
        for (i, poly) in region.iter().enumerate() {
            let poly = contours
                .as_ref()
                .and_then(|c| c[i].boundary.as_ref())
                .unwrap_or(poly);
            let mut scan = Scan {
                bounds: self.frames.sparse_bounds(layer, poly),
                mirror: zag.mirror,
                locked: p.pattern == Infill::LockedZag,
                limit: if self.surface.anchor_max.resolve(bead) < 0.05 {
                    0.
                } else if p.density > 80 {
                    3. * bead
                } else {
                    f64::INFINITY
                },
                bead,
            };
            let island = MultiPolygon(vec![poly.clone()]);
            if p.pattern != Infill::LockedZag {
                scan.fill(self, &island, angle, f64::from(p.density), shift)?;
                continue;
            }
            // The unexpanded core defines the skin's inside edge. Only
            // the perpendicular core extends into the overlap band.
            let core = walls::inset(&island, zag.skin_depth);
            let skin = island.difference(&core);
            let extended = if zag.lock_depth == 0. || core.0.is_empty() {
                core
            } else {
                walls::inset(&core, -zag.lock_depth).intersection(&island)
            };
            let nozzle = layer.section.options.nozzle;
            self.nominal = zag.skeleton.line_width(nozzle);
            scan.fill(self, &extended, angle + 90., zag.skeleton.density, 0.)?;
            self.nominal = zag.skin.line_width(nozzle);
            scan.fill(self, &skin, angle, zag.skin.density, shift)?;
        }
        self.nominal = nominal;
        Ok(())
    }
}

// The deep inset supplies turn points. A tangency there does not split a
// printed line unless the shallower, material-side inset also has a gap.
pub(super) fn prepare(poly: &geo::Polygon, hits: &mut Vec<Hit>, outer: &[Hit]) -> Vec<bool> {
    let mut clipped = turns(poly, hits);
    if outer.is_empty() {
        return clipped;
    }
    let mut end = 0;
    let mut prev = None;
    for start in (0..hits.len()).step_by(2) {
        let h = &hits[start];
        let index = outer.partition_point(|p| p.row < h.row || p.row == h.row && p.along > h.along);
        let same = prev == Some(index) && index % 2 != 0 && outer[index - 1].row == h.row;
        if same {
            hits.swap(end - 1, start + 1);
            clipped.swap(end - 1, start + 1);
        } else {
            hits.swap(end, start);
            hits.swap(end + 1, start + 1);
            clipped.swap(end, start);
            clipped.swap(end + 1, start + 1);
            end += 2;
        }
        prev = Some(index);
    }
    hits.truncate(end);
    clipped.truncate(end);
    clipped
}

// Where the next span on this row can be reached along an inner ring,
// leave the two tips at the turn even when hooks are disabled. An
// isolated pair of crossings on that ring has no preferred side.
fn turns(poly: &geo::Polygon, hits: &[Hit]) -> Vec<bool> {
    let mut clipped = vec![false; hits.len()];
    let mut counts = vec![0; 1 + poly.interiors().len()];
    for h in hits {
        counts[h.ring] += 1;
    }
    for arc in contour_arcs(poly, hits) {
        let (i, j) = (arc.a, arc.b);
        if hits[i].row == hits[j].row
            && i.abs_diff(j) == 1
            && i / 2 != j / 2
            && counts[hits[i].ring] > 2
        {
            clipped[i] = true;
            clipped[j] = true;
        }
    }
    clipped
}
