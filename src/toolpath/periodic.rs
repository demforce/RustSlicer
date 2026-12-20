//! Periodic infill clipped to each connected sparse region. The local XY frame
//! is common to all layers. Z is the physical print height, including raft.
use super::{Band, Infill, LIMIT, Paths, Process, Region, anchors, plane, walls};
use crate::surface::DensityMode;
use geo::{BooleanOps, BoundingRect, Coord, MapCoords, MapCoordsInPlace, MultiLineString, Polygon};

mod crosshatch;
pub(super) use crosshatch::HatchTie;
mod field;
mod honeycomb;
mod tpms;

#[derive(Clone, Copy)]
struct Slice {
    pattern: Infill,
    optimized: bool,
    direction: f64,
    bead: f64,
    count: u8,
    density: f64,
    height: f64,
    z: f64,
}

impl Paths {
    pub(super) fn periodic(
        &mut self,
        layer: &Band,
        region: &Region,
        process: Process,
        direction: f64,
        stitch: bool,
        layers: usize,
    ) -> Result<(), String> {
        let bead = self.sparse_pitch;
        let slice = Slice {
            pattern: process.pattern,
            direction,
            optimized: self.surface.gyroid_optimized
                && self.surface.adaptive.mode == DensityMode::Disabled,
            bead,
            count: self.surface.multiline,
            density: f64::from(process.density) * 0.01,
            height: layer.thickness,
            z: layer.top + self.raft_lift,
        };
        let rotation = match slice.pattern {
            Infill::Honeycomb => -direction - 90.,
            Infill::Honeycomb3D | Infill::CrossHatch => direction,
            _ => direction - 45.,
        };
        let (sin, cos) = rotation.to_radians().sin_cos();
        // Flat cells rotate about the center of the first hexagon.
        let shift = if slice.pattern == Infill::Honeycomb {
            let pivot = slice.pivot();
            pivot - point(cos * pivot.x - sin * pivot.y, sin * pivot.x + cos * pivot.y)
        } else {
            point(0., 0.)
        };
        let contours = layer.sparse_contours(region, bead, self.surface.overlap);
        for (source, inner) in region.iter().zip(contours.iter()) {
            let bounds = self.frames.sparse_bounds(layer, source);
            let origin = bounds.center() + shift;
            for mask in &inner.mask {
                let settings = self.surface.adaptive;
                let groups = if settings.mode == DensityMode::SteppedShells
                    && let Some(field) = self.adaptive.get(slice.pattern, settings.mode)
                {
                    let budget = self.remaining.saturating_mul(8).max(2048);
                    let mut groups = anchors::Groups::default();
                    for (slice, parts) in
                        field::shells(field, settings, slice, mask, origin, budget)?
                    {
                        for part in &parts {
                            groups.append(self.periodic_region(
                                slice,
                                part,
                                origin,
                                (sin, cos),
                                layers,
                                bounds,
                            )?);
                        }
                    }
                    groups
                } else {
                    self.periodic_region(slice, mask, origin, (sin, cos), layers, bounds)?
                };
                if stitch {
                    groups.emit(self, inner.boundary.as_ref().unwrap_or(source))?;
                } else {
                    groups.emit_anchors(self)?;
                }
            }
        }
        Ok(())
    }

    fn periodic_region(
        &mut self,
        slice: Slice,
        mask: &Polygon,
        origin: Coord,
        (sin, cos): (f64, f64),
        layers: usize,
        model: geo::Rect,
    ) -> Result<anchors::Groups, String> {
        let bead = slice.bead;
        // Flat columns turn back at the snapped edge of the
        // rotated bounding box. Keep that edge outside concavities.
        let envelope;
        let ring = if slice.pattern == Infill::Honeycomb {
            let Some(rect) = mask.bounding_rect() else {
                return Ok(Default::default());
            };
            envelope = rect.to_polygon();
            envelope.exterior()
        } else {
            mask.exterior()
        };
        let Some(bounds) = ring
            .map_coords(|p| {
                let d = p - origin;
                Coord {
                    x: cos * d.x + sin * d.y,
                    y: cos * d.y - sin * d.x,
                }
            })
            .bounding_rect()
        else {
            return Ok(Default::default());
        };
        let budget = self.remaining.saturating_mul(8).max(2048);
        let mut lines = if let Some(field) =
            self.adaptive.get(slice.pattern, self.surface.adaptive.mode)
            && self.surface.adaptive.mode != DensityMode::SteppedShells
        {
            field::graded(field, self.surface.adaptive, slice, bounds, budget)?
        } else {
            match slice.pattern {
                Infill::CrossHatch => slice.crosshatch(bounds, budget)?,
                Infill::Honeycomb => slice.hexagons(bounds, budget)?,
                Infill::Honeycomb3D => {
                    slice.octahedra(bounds, layers, self.surface.infill_complete_top, budget)?
                }
                Infill::Gyroid if !slice.optimized => slice.gyroid(bounds, budget)?,
                Infill::SchwarzD => slice.diamond(bounds, budget)?,
                _ => field::contours(slice, bounds, budget)?,
            }
        };
        if (slice.pattern.honeycomb() || slice.pattern == Infill::CrossHatch)
            && self.smoothing.enabled()
        {
            self.smoothing.rows(&mut lines, budget)?;
        }
        if slice.count > 1 && slice.pattern != Infill::Honeycomb3D {
            let spacing = if slice.pattern == Infill::CrossHatch {
                (bead * 1e6).round() * 1e-6
            } else {
                bead
            };
            lines = anchors::outlines(lines, slice.count, spacing, budget)?;
        }
        lines.map_coords_in_place(|p| {
            origin
                + Coord {
                    x: cos * p.x - sin * p.y,
                    y: sin * p.x + cos * p.y,
                }
        });
        let mut clipped = if mask.interiors().is_empty()
            && let Some(rect) = walls::box_bounds(mask.exterior())
        {
            MultiLineString(
                lines
                    .iter()
                    .flat_map(|line| plane::clip_box(line, rect).0)
                    .collect(),
            )
        } else {
            mask.clip(&lines, false)
        };
        if slice.pattern == Infill::CrossHatch && slice.count > 1 {
            // A scanline clip encounters the uppermost strokes first.
            // Preserve that order for ties between adjacent copies.
            clipped.0.sort_by_cached_key(|line| {
                line.coords()
                    .map(|p| {
                        let d = *p - origin;
                        ((sin * d.x - cos * d.y) * 1e6).round() as i64
                    })
                    .min()
            });
        }
        let kind = match slice.pattern {
            Infill::Honeycomb => anchors::Strokes::KeepShort,
            Infill::CrossHatch
                if slice.count == 1
                    && !self.smoothing.enabled()
                    && sin.abs() < 1e-10
                    && cos > 0. =>
            {
                let anchor = self
                    .surface
                    .anchor
                    .resolve(bead)
                    .min(self.surface.anchor_max.resolve(bead));
                let tie = slice.hatch_tie(mask, origin, anchor, model);
                anchors::Strokes::Periodic(slice.pattern, tie)
            }
            pattern => anchors::Strokes::Periodic(pattern, None),
        };
        self.group_links(mask, clipped, slice.count, bead, kind)
    }
}

fn point(x: f64, y: f64) -> Coord {
    Coord { x, y }
}

impl Paths {
    // One fixed lattice per object. Support paths never take the model's
    // multiline, smoothing, adaptive-density or sparse-overlap settings.
    pub(super) fn support_hexagons(
        &mut self,
        area: &Region,
        center: Coord,
        direction: f64,
        bead: f64,
        spacing: f64,
    ) -> Result<(), String> {
        let slice = Slice {
            pattern: Infill::Honeycomb,
            optimized: false,
            direction,
            bead,
            count: 1,
            density: bead / spacing,
            height: 0.,
            z: 0.,
        };
        let (sin, cos) = (-direction - 90.).to_radians().sin_cos();
        let rotate = |p: Coord| point(cos * p.x - sin * p.y, sin * p.x + cos * p.y);
        let pivot = slice.pivot();
        let origin = center + pivot - rotate(pivot);
        for poly in area {
            let Some(rect) = poly.bounding_rect() else {
                continue;
            };
            let Some(bounds) = rect
                .to_polygon()
                .map_coords(|p| {
                    let p = p - origin;
                    point(cos * p.x + sin * p.y, cos * p.y - sin * p.x)
                })
                .bounding_rect()
            else {
                continue;
            };
            let mut cells = slice.hexagons(bounds, self.remaining.saturating_mul(8).max(2048))?;
            cells.map_coords_in_place(|p| origin + rotate(p));
            let clipped = poly.clip(&cells, false);
            self.group_links(poly, clipped, 1, bead, anchors::Strokes::Support)?
                .emit_role(self, poly, crate::job::Role::Support)?;
        }
        Ok(())
    }
}
