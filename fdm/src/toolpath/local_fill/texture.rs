//! Texture regions share their walls. Resolve overlapping settings against
//! the original material before any points are displaced by the noise.
use super::{Band, LocalFill, Paths, Region};
use crate::{
    fuzzy::{Fuzzy, Scope, Texture},
    toolpath::discard_roundoff,
};
use geo::{BooleanOps, Intersects};

impl LocalFill {
    fn texture_regions(&self, band: &Band) -> Result<Vec<(Fuzzy, Region)>, String> {
        let mut parts = Vec::new();
        if !self.has_texture {
            return Ok(parts);
        }
        let Some(masks) = self.masks.get(&band.index) else {
            return Ok(parts);
        };
        let body = band.section.body();
        for (index, mask) in masks {
            let options = &self.options[*index];
            if !options.keys().any(|k| k.starts_with("fuzzy_skin")) || !body.intersects(mask) {
                continue;
            }
            if parts.is_empty() {
                parts.push((band.section.options.fuzzy, body.clone()));
            }
            for i in 0..parts.len() {
                let (base, area) = &mut parts[i];
                if !area.intersects(mask) {
                    continue;
                }
                let mut effective = band.section.options;
                effective.fuzzy = *base;
                for (key, value) in options {
                    if key.starts_with("fuzzy_skin") {
                        crate::options::set_region_wall(&mut effective, key, value)?;
                    }
                }
                let cfg = effective.fuzzy;
                if cfg == *base {
                    continue;
                }
                let mut inside = area.intersection(mask);
                discard_roundoff(&mut inside);
                if inside.0.is_empty() {
                    continue;
                }
                let mut outside = area.difference(mask);
                discard_roundoff(&mut outside);
                if outside.0.is_empty() {
                    *base = cfg;
                } else {
                    if parts.len() >= 256 {
                        return Err("Troppe regioni di rugosità sovrapposte.".into());
                    }
                    parts[i].1 = outside;
                    parts.push((cfg, inside));
                }
            }
        }
        Ok(parts)
    }
}

impl Paths {
    pub(in crate::toolpath) fn wall_texture(
        &self,
        band: &Band,
        changed: Option<&Region>,
    ) -> Result<Option<Texture>, String> {
        let mut options = band.section.options;
        let regions = self.local_fill.texture_regions(band)?;
        let layer = band.index + self.raft_layers;
        // The support envelope is common to the compatible walls and uses
        // the greatest amplitude active on this layer (FuzzySkin.cpp).
        let active = |cfg: &Fuzzy| {
            cfg.enabled()
                && (layer > 0 || cfg.first_layer)
                && (cfg.scope != Scope::Painted || self.fuzzy_paint.is_some())
        };
        if !regions.is_empty() {
            let Some(max) = regions
                .iter()
                .map(|r| r.0)
                .filter(active)
                .max_by(|a, b| a.thickness.total_cmp(&b.thickness))
            else {
                return Ok(None);
            };
            options.fuzzy = max;
        } else if !active(&options.fuzzy) {
            return Ok(None);
        }
        let mut texture = Texture::new(
            options,
            layer,
            self.frames.center(),
            band.top - band.thickness * 0.5,
            band.thickness,
            options.outer_width.unwrap_or(self.nominal),
            changed,
        );
        if let Some(t) = &mut texture {
            t.paint = self.fuzzy_paint.clone();
            t.set_regions(regions);
        }
        Ok(texture)
    }
}
