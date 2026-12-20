//! Decide which parts of an internal surface become dense. Insertions
//! also participate in the bridge forecast on the preceding layer.
use super::{Band, LocalFill, Process, Region, Role, Surface};
use geo::{Area, BooleanOps, CoordsIter, Intersects};
use std::rc::Rc;

impl LocalFill {
    pub(crate) fn prepare_inserts(&self, band: &mut Band) -> Result<(), String> {
        if self.insertions.is_empty() || band.section.fill.0.is_empty() {
            return Ok(());
        }
        let Some(masks) = self.masks.get(&band.index) else {
            return Ok(());
        };
        let fill = &band.section.fill;
        // Keep only deviations from the process or height range. A later
        // volume can switch a periodic layer off as well as turn one on.
        let mut changed = Region::empty();
        let mut budget = 2_000_000usize;
        for (id, mask) in masks {
            let Some(sequence) = self.insertions.get(id) else {
                continue;
            };
            let on = sequence.contains(band.index + 1);
            if on == band.extra_solid && changed.0.is_empty() || !fill.intersects(mask) {
                continue;
            }
            // Combine the original masks first. Subtracting a mask
            // already clipped against the same rotated fill a second
            // time can leave a zero-width spur at a shared corner.
            changed = if on == band.extra_solid {
                changed.difference(mask)
            } else if changed.0.is_empty() {
                mask.clone()
            } else {
                changed.union(mask)
            };
            budget = budget
                .checked_sub(changed.coords_count())
                .ok_or("Troppi contorni negli strati pieni aggiuntivi.")?;
        }
        if changed.0.is_empty() {
            return Ok(());
        }
        let rest = fill.difference(&changed);
        if rest.0.is_empty() {
            band.extra_solid = !band.extra_solid;
        } else {
            let part = fill.intersection(&changed);
            if !part.0.is_empty() {
                band.local_insert = Some(Rc::new(if band.extra_solid { rest } else { part }));
                band.extra_solid = false;
            }
        }
        Ok(())
    }

    pub(crate) fn measure_locally(&self, layer: usize, base: f64) -> bool {
        (self.has_minimum || base > 0.) && self.masks.contains_key(&layer)
    }

    pub(crate) fn early_measurement(&self, p: Process) -> bool {
        p.top == 0
            && p.bottom == 0
            && self.walls.settings.is_empty()
            && self.shell_options.is_empty()
    }

    // Without face shells the final internal area is known one layer
    // ahead. The first promoted layer may need support from below.
    pub(crate) fn prepare_minimum(
        &self,
        band: &mut Band,
        p: Process,
        s: Surface,
        n: usize,
    ) -> Result<(), String> {
        if band.extra_solid {
            return Ok(());
        }
        let fill = &band.section.fill;
        let small = self.small_islands(band, fill, p, s, n)?;
        if small.0.is_empty() {
            return Ok(());
        }
        let selected = if let Some(extra) = band.local_insert.as_deref() {
            small.union(extra)
        } else {
            small
        };
        if fill.difference(&selected).0.is_empty() {
            band.extra_solid = true;
            band.local_insert = None;
        } else {
            band.local_insert = Some(Rc::new(fill.intersection(&selected)));
        }
        Ok(())
    }

    pub(in crate::toolpath) fn small_islands(
        &self,
        current: &Band,
        sparse: &Region,
        p: Process,
        s: Surface,
        n: usize,
    ) -> Result<Region, String> {
        if sparse.0.is_empty() {
            return Ok(Region::empty());
        }
        // Measure the actual expanded fill surface before clipping
        // the selected islands back to the unexpanded core.
        let outer = current.index == 0 || current.index + 1 == n;
        let expanded = current.section.measured_fill(sparse, s, outer);
        let sparse = expanded.as_ref();
        let mut promoted = Region::empty();
        let mut collect = |area: &Region, density: u8, limit: f64| {
            if density > 0 && limit > 0. {
                promoted.0.extend(
                    area.iter()
                        .filter(|poly| poly.unsigned_area() <= limit)
                        .cloned(),
                );
            }
        };
        if let Some(parts) = self.partition_for(
            current,
            sparse,
            p,
            s,
            Role::Sparse,
            super::Selection::Measure,
        )? {
            for part in parts {
                collect(
                    &part.area,
                    part.process.density,
                    part.surface.min_sparse_area,
                );
            }
        } else {
            collect(sparse, p.density, s.min_sparse_area);
        }
        Ok(promoted)
    }
}
