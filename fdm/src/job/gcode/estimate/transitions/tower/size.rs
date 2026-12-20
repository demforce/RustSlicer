//! WipeTowerEstimate.cpp and WipeTower::estimate_tower_blocks_depth.
//! The bounding box is in tower coordinates and excludes the brim.
use super::{Config, Input, number};
use crate::bed::tower::{brim_width, min_depth, rib_side};
use std::f64::consts::FRAC_PI_4;

pub(super) struct Size {
    pub width: f64,
    pub depth: f64,
    pub brim: f64,
    pub body_width: f64,
}

impl Config {
    pub(super) fn size(
        &self,
        input: &Input,
        slots: &[usize],
        volume: Option<f64>,
        height: f64,
    ) -> Result<Size, String> {
        let v = |key| number(&self.machine, key);
        let nozzle = input.heads[0].diameter;
        let h = input.height.min(input.first);
        let dual = input.heads.len() == 2;
        let type1 = self.machine.get("wipe_tower_type") == "type1";
        let rib = self.machine.get("wipe_tower_wall_type") == "rib";
        let width = v("prime_tower_width");
        let minimum = min_depth(height);
        let idle = if type1
            && self.machine.get("timelapse_type") == "0"
            && self.machine.get("enable_wrapping_detection") == "1"
        {
            10.
        } else {
            minimum
        };
        let count = slots.len();
        let pw = 1.25 * nozzle;
        let (body_width, body_depth) = if count < 2 {
            (if rib { idle } else { width }, idle)
        } else if type1 {
            let spacing = v("prime_tower_infill_gap") / 100.;
            let changes = dual
                && slots
                    .iter()
                    .any(|&i| self.filaments[i].head != self.filaments[slots[0]].head);
            let area = |w: f64| h * (w - h * (1. - FRAC_PI_4));
            let nc = match nozzle {
                0.2 => 0.5,
                0.4 => 1.,
                0.6 => 1.2,
                0.8 => 1.4,
                _ => 2. * pw,
            };
            // Each category gets a block. Only if the entire layer fits in
            // one category can we deduct its smallest (initial) prime.
            let first = self.filaments[slots[0]]
                .settings
                .get("filament_adhesiveness_category");
            let mut same = true;
            let mut longest = 0.;
            let mut ram = 0.;
            let mut volumes = Vec::new();
            for &i in slots {
                let f = &self.filaments[i];
                let length = number(&f.settings, "filament_change_length");
                if changes && length > longest {
                    ram = length * f.area;
                    longest = length;
                }
                same &= f.settings.get("filament_adhesiveness_category") == first;
                volumes.push(if self.machine.get("prime_volume_mode") == "Saving" {
                    15.
                } else {
                    number(&f.settings, "filament_prime_volume")
                });
            }
            let stack = |w: f64| -> Result<f64, String> {
                if w <= 2. * pw || area(pw) <= 0. || (ram > 0. && w <= nc + pw) {
                    return Err("Ugello, altezza e larghezza non compatibili con la torre.".into());
                }
                let mut min = f64::INFINITY;
                let mut depth = pw;
                for &vol in &volumes {
                    let rows = (vol / area(pw) / (w - 2. * pw)).ceil();
                    min = min.min(rows);
                    depth += rows * spacing * pw;
                }
                if same {
                    depth -= min * spacing * pw;
                }
                if ram > 0. {
                    depth += (ram / area(nc) / (w - nc - pw)).ceil() * (nc + (spacing - 1.) * pw);
                }
                Ok(depth)
            };
            let depth = stack(width)?;
            if rib {
                let square = ((depth * width).sqrt() / pw).ceil() * pw;
                (square, stack(square)?)
            } else {
                (width, depth.max(minimum + pw))
            }
        } else {
            // The first pass deliberately ignores extra flow. Pitch and
            // line length scale inversely. SEMM rectangular volumes already
            // incorporate spacing, while rib towers still scale the square.
            let mut purge = v("prime_volume") * (if dual { count } else { count - 1 }) as f64;
            if dual {
                let length = self
                    .filaments
                    .iter()
                    .map(|f| number(&f.settings, "filament_change_length"))
                    .fold(0., f64::max);
                let area = self.filaments.iter().map(|f| f.area).fold(0., f64::max);
                purge += length * area * (count / 2) as f64;
            }
            let purge = volume.unwrap_or(purge);
            let spacing = v("wipe_tower_extra_spacing") / 100.;
            if rib {
                let side = if purge > 1e-6 {
                    (purge / h * spacing).sqrt()
                } else {
                    idle
                };
                (side, side)
            } else {
                (
                    width,
                    minimum.max(purge / (h * width) * if volume.is_some() { 1. } else { spacing }),
                )
            }
        };
        let (width, depth) = if rib {
            let side = rib_side(
                body_width,
                body_depth,
                minimum,
                v("wipe_tower_rib_width"),
                v("wipe_tower_extra_rib_length"),
            );
            (side, side)
        } else {
            (body_width, body_depth)
        };
        let brim = brim_width(
            v("prime_tower_brim_width"),
            height,
            nozzle,
            input.first,
            type1,
        );
        Ok(Size {
            width,
            depth,
            brim,
            body_width,
        })
    }
}
