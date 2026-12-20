//! Branching support for internal roofs. Project from the top down,
//! retaining only the active trees and the printable lines of past layers.
use super::{Band, LIMIT, Paths, Process, Region, Surface, anchors, combine, plane, walls};
use geo::{BooleanOps, BoundingRect, Coord, MapCoords, MultiLineString, MultiPolygon};
use std::collections::VecDeque;

mod field;
mod trees;
const SCALE: f64 = 1e6;

fn hash(p: Coord) -> u64 {
    ((89 * 31 + p.x as i64) * 31 + p.y as i64) as i32 as u64
}
fn norm(p: Coord) -> f64 {
    p.x.hypot(p.y)
}
fn snap(p: Coord) -> Coord {
    Coord {
        x: p.x.round(),
        y: p.y.round(),
    }
}

fn quantize(area: &mut Region, offset: f64) {
    for poly in area {
        let quantize = |ring: &mut geo::LineString| {
            if ring.0.len() < 4 {
                return;
            }
            let n = ring.0.len() - 1;
            let shift: Vec<_> = ring
                .lines()
                .map(|l| {
                    let v = l.end - l.start;
                    if v.x == 0. || v.y == 0. {
                        Coord { x: v.y, y: -v.x } * (offset / SCALE / norm(v).max(1e-12))
                    } else {
                        Coord { x: 0., y: 0. }
                    }
                })
                .collect();
            for i in 0..n {
                ring.0[i] = ring.0[i] + shift[i] + shift[(i + n - 1) % n];
            }
            ring.0[n] = ring.0[0];
        };
        poly.exterior_mut(quantize);
        poly.interiors_mut(|rings| rings.iter_mut().for_each(quantize));
    }
}
impl Paths {
    pub(crate) fn prepare_lightning(
        &mut self,
        layers: &VecDeque<Band>,
        profile: impl Fn(usize, &mut super::local_fill::LocalFill) -> (Process, Surface),
        height: f64,
        above: usize,
        below: usize,
    ) -> Result<(), String> {
        let surface = self.surface;
        // Orca builds a single forest, using the first region's radius
        // and all sparse/void masks. A change of pattern is not a roof.
        let (first, base) = profile(0, &mut self.local_fill);
        let width = base.sparse_width.unwrap_or(self.nominal);
        let radius = ((width * SCALE).round() * 100. * f64::from(base.multiline)
            / f64::from(first.density))
        .floor();
        let angle = base.lightning;
        let distance = |angle: f64| (height / 1e-6 * angle.to_radians().tan()).floor();
        let margin = distance(angle.overhang);
        let center = Coord::from(self.frames.center());
        let mut forest = trees::Forest::default();
        let mut upper = MultiPolygon(vec![]);
        let mut previous = MultiPolygon(vec![]);
        let mut boundary = None;
        let mut budget = self.remaining.saturating_mul(2);
        for i in (0..layers.len()).rev() {
            let (p, surface) = profile(i, &mut self.local_fill);
            self.surface = surface;
            let width = surface.sparse_width.unwrap_or(self.nominal);
            let layer = &layers[i];
            let ledge =
                if layer.section.options.only_one_wall_top && p.top > 0 && i + 1 < layers.len() {
                    layer.ledge(
                        i.checked_sub(1).map(|k| &layers[k]),
                        &layers[i + 1],
                        self.nominal,
                        surface,
                    )?
                } else {
                    None
                };
            self.combination = combine::Stage::Lightning(MultiPolygon(vec![]));
            let neighbors =
                layers.range(i.saturating_sub(below)..(i + above + 1).min(layers.len()));
            self.model(
                ledge.as_ref().unwrap_or(layer),
                neighbors,
                layers.len(),
                p,
                &[],
            )?;
            let combine::Stage::Lightning(mut area) = std::mem::take(&mut self.combination) else {
                unreachable!()
            };
            // In the planning copy only, give internal bridges an extra
            // 3 mm to land on branches in the layer below.
            if !area.0.is_empty()
                && let Some(roof) = super::internal::roof(
                    layer,
                    layers.range(i + 1..(i + above + 1).min(layers.len())),
                    layers.len(),
                    p,
                    surface,
                )
            {
                area = area.difference(&walls::inset(&roof, -3.));
            }
            if area.0.is_empty() {
                forest = trees::Forest::default();
                previous = MultiPolygon(vec![]);
                boundary = None;
                upper = area;
                self.lightning.push(MultiLineString(vec![]));
                continue;
            };
            // The forest is shared, but each fill surface contributes its
            // own outline. Keep the edges between two touching regions as
            // possible attachment points, even when both use Lightning.
            if let Some(parts) =
                self.local_fill
                    .partition(layer, &area, p, surface, super::Role::Sparse)?
                && parts.len() > 1
            {
                area = MultiPolygon(parts.into_iter().flat_map(|part| part.area.0).collect());
            }
            let pitch = layer.section.pitch + width - self.nominal;
            // Keep the fitted boundaries, edge index and quantized mask
            // while a body continues with exactly the same sparse section.
            let changed = i + 1 == layers.len()
                || !std::rc::Rc::ptr_eq(&layer.section, &layers[i + 1].section)
                || previous != area;
            let mut tips = vec![];
            if changed {
                previous = area.clone();
                let local = |v: Coord| snap((v - center) * SCALE);
                // The integer wall offsets and overlap are rounded separately
                // upstream. Approximate the accumulated truncation on straight
                // axis-aligned edges before hashing the first column of samples.
                let offset = if area.iter().any(|a| !a.interiors().is_empty())
                    && walls::inset(&area, 2. * pitch).0.is_empty()
                {
                    1.
                } else {
                    2.
                };
                if area.iter().any(|a| !a.interiors().is_empty()) {
                    let fixed = layer.sparse_contours(&area, pitch, surface.overlap);
                    for (poly, item) in area.iter_mut().zip(fixed.iter()) {
                        if let Some(b) = &item.boundary {
                            *poly = b.clone();
                        }
                    }
                }
                quantize(&mut area, offset);
                let mut roof = walls::inset(&area, margin / SCALE);
                if !upper.0.is_empty() {
                    roof = roof.difference(&upper);
                }
                tips = field::tips(&roof.map_coords(local), radius)?;
                let mask = area.map_coords(local);
                boundary = Some(trees::Boundary::new(mask));
                upper = area;
            }
            forest.grow(boundary.as_ref().unwrap(), tips, radius, margin, changed)?;
            let lines = forest.polylines((pitch * SCALE * 0.5).floor(), &mut budget)?;
            self.lightning
                .push(lines.map_coords(|v| v / SCALE + center));
            forest.prune(distance(angle.prune));
            forest.straighten(distance(angle.straightening));
        }
        self.surface = surface;
        self.lightning.reverse();
        Ok(())
    }

    pub(super) fn lightning_pass(
        &mut self,
        layer: &Band,
        region: &Region,
        bead: f64,
        spacing: f64,
    ) -> Result<(), String> {
        // The bridge forecast uses the object layer number.
        // Final fills in Orca 2.5.4 include the raft in the index.
        let shift = if self.sparse_below.is_some() {
            self.raft_layers
        } else {
            0
        };
        let index = layer.index + shift;
        let Some(rows) = self.lightning.get(index) else {
            return Ok(());
        };
        if rows.0.is_empty() {
            return Ok(());
        }
        let count = self.surface.multiline;
        let contours = layer.sparse_contours(region, bead, self.surface.overlap);
        let cap = 0.5
            * if count > 1 {
                bead * f64::from(count)
            } else {
                spacing
            };
        let budget = self.remaining.saturating_mul(2).max(2048);
        for (source, inner) in region.iter().zip(contours.iter()) {
            for mask in &inner.mask {
                let bounds = mask.bounding_rect().unwrap();
                let rect =
                    mask.interiors().is_empty() && walls::box_bounds(mask.exterior()).is_some();
                let clip = |lines: &MultiLineString| {
                    if rect {
                        MultiLineString(
                            lines
                                .iter()
                                .flat_map(|l| plane::clip_box(l, bounds).0)
                                .collect(),
                        )
                    } else {
                        mask.clip(lines, false)
                    }
                };
                let mut lines = clip(&self.lightning[index]);
                if lines.0.is_empty() {
                    continue;
                }
                self.smoothing.capped_rows(&mut lines, budget, cap)?;
                if count > 1 || self.smoothing.enabled() {
                    lines = clip(&anchors::outlines(lines, count, bead, budget)?);
                }
                self.link_groups(
                    inner.boundary.as_ref().unwrap_or(source),
                    mask,
                    lines,
                    count,
                    bead,
                    anchors::Strokes::InteriorTips,
                )?;
            }
        }
        Ok(())
    }
}

// Support lightning has its own forest. It must not depend on the model's
// sparse pattern, multiline count, or any of the user-adjustable angles.
#[derive(Default)]
pub(super) struct Branches {
    forest: trees::Forest,
}

impl Branches {
    pub(super) fn project(
        &mut self,
        contour: &Region,
        roof: &Region,
        center: Coord,
        radius: f64,
        height: f64,
        budget: &mut usize,
    ) -> Result<MultiLineString, String> {
        let local = |v: Coord| snap((v - center) * SCALE);
        let radius = (radius * SCALE).floor().max(6.);
        let tips = field::tips(&roof.map_coords(local), radius)?;
        if tips.is_empty() && self.forest.is_empty() {
            return Ok(MultiLineString(vec![]));
        }
        let boundary = trees::Boundary::new(contour.map_coords(local));
        // Fixed 45 degree overhang, prune and straightening angles.
        let step = (height * SCALE).floor();
        self.forest.grow(&boundary, tips, radius, step, true)?;
        let lines = self.forest.polylines(0., budget)?;
        self.forest.prune(step);
        self.forest.straighten(step);
        Ok(lines.map_coords(|v| v / SCALE + center))
    }
}
