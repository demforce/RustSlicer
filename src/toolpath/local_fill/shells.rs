//! Region-specific shell depth and top growth. Keep the physical outline
//! shared, so the boundary of a modifier cannot create an exposed face.
use super::{Band, LayerRange, LocalFill, Process, Region, Role, Surface};
use crate::{
    mesh::InfillVolume,
    surface::{Order, VerticalShell},
};
use geo::{BooleanOps, CoordsIter, Intersects};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
pub(in crate::toolpath) struct Settings {
    top: usize,
    bottom: usize,
    roof: f64,
    floor: f64,
    vertical: VerticalShell,
    growth: f64,
    margin: f64,
    direction: Order,
}

impl Settings {
    fn new(p: Process, s: Surface) -> Self {
        Self {
            top: p.top,
            bottom: p.bottom,
            roof: s.top.thickness,
            floor: s.bottom.thickness,
            vertical: s.vertical_shell,
            growth: s.top_expansion,
            margin: s.expansion_margin,
            direction: s.expansion_direction,
        }
    }

    pub(in crate::toolpath) fn apply(self, mut p: Process, mut s: Surface) -> (Process, Surface) {
        p.top = self.top;
        p.bottom = self.bottom;
        s.top.thickness = self.roof;
        s.bottom.thickness = self.floor;
        s.vertical_shell = self.vertical;
        s.top_expansion = self.growth;
        s.expansion_margin = self.margin;
        s.expansion_direction = self.direction;
        (p, s)
    }

    fn enabled(self, role: Role) -> bool {
        if role == Role::Top {
            self.top > 0
        } else {
            self.bottom > 0
        }
    }
}

// Parse the local settings once per modifier. The same modifier can
// inherit different base values on different layers and from different
// parent volumes, so store only fields explicitly present in the file.
pub(super) struct Changes {
    top: Option<usize>,
    bottom: Option<usize>,
    roof: Option<f64>,
    floor: Option<f64>,
    vertical: Option<VerticalShell>,
    growth: Option<f64>,
    margin: Option<f64>,
    direction: Option<Order>,
}

impl Changes {
    fn overlay(&self, parent: Settings) -> Settings {
        Settings {
            top: self.top.unwrap_or(parent.top),
            bottom: self.bottom.unwrap_or(parent.bottom),
            roof: self.roof.unwrap_or(parent.roof),
            floor: self.floor.unwrap_or(parent.floor),
            vertical: self.vertical.unwrap_or(parent.vertical),
            growth: self.growth.unwrap_or(parent.growth),
            margin: self.margin.unwrap_or(parent.margin),
            direction: self.direction.unwrap_or(parent.direction),
        }
    }
}

pub(crate) struct Zones {
    // An empty area list means a single setting for the whole layer.
    settings: Settings,
    pub(in crate::toolpath) parts: Vec<(Settings, Region)>,
}

impl Zones {
    pub(crate) fn retained_points(&self) -> usize {
        self.parts.iter().map(|(_, area)| area.coords_count()).sum()
    }
}

impl Band {
    pub(in crate::toolpath) fn shell_profile(&self, p: Process, s: Surface) -> (Process, Surface) {
        match &self.shells {
            Some(z) if z.parts.is_empty() => z.settings.apply(p, s),
            _ => (p, s),
        }
    }

    pub(in crate::toolpath) fn split_shells(&self) -> bool {
        self.shells.as_ref().is_some_and(|z| !z.parts.is_empty())
    }

    pub(in crate::toolpath) fn face_enabled(&self, role: Role, count: usize) -> bool {
        match &self.shells {
            None => count > 0,
            Some(z) if z.parts.is_empty() => z.settings.enabled(role),
            Some(z) => z.parts.iter().any(|(setting, _)| setting.enabled(role)),
        }
    }

    // Only clip on transitions between zero and a positive layer count.
    // Different positive depths share one continuous outer skin.
    pub(in crate::toolpath) fn face_limit(&self, role: Role) -> Option<Region> {
        let zones = self.shells.as_ref()?;
        if zones.parts.iter().all(|(setting, _)| setting.enabled(role)) {
            return None;
        }
        zones
            .parts
            .iter()
            .filter(|(setting, _)| setting.enabled(role))
            .map(|(_, area)| area.clone())
            .reduce(|a, b| a.union(&b))
    }
}

impl LocalFill {
    pub(crate) fn shell_limits(
        &self,
        p: Process,
        s: Surface,
        profiles: impl Iterator<Item = (Process, Surface)>,
    ) -> (Process, Surface, bool) {
        let mut counts = p;
        let mut depth = s;
        let mut changed = false;
        let mut include = |other: Process, surface: Surface| {
            changed |= other.top != p.top || other.bottom != p.bottom;
            counts.top = counts.top.max(other.top);
            counts.bottom = counts.bottom.max(other.bottom);
            depth.top.thickness = depth.top.thickness.max(surface.top.thickness);
            depth.bottom.thickness = depth.bottom.thickness.max(surface.bottom.thickness);
        };
        for (process, surface) in profiles {
            include(process, surface);
        }
        // Counts and thicknesses may come from different overlapping
        // volumes. Take each maximum independently for the lookahead.
        let base = Settings::new(p, s);
        for changes in self.shell_options.values() {
            let (process, surface) = changes.overlay(base).apply(p, s);
            include(process, surface);
        }
        (counts, depth, changed)
    }

    pub(super) fn register_shells(
        &mut self,
        id: usize,
        volume: &InfillVolume,
    ) -> Result<(), String> {
        let mut settings = LayerRange::default();
        for (k, v) in &volume.options {
            if InfillVolume::shell_key(k) {
                settings.options.insert(k.clone(), v.clone());
            }
        }
        if settings.options.is_empty() {
            return Ok(());
        }
        let mut process = Process::default();
        let mut surface = Surface::default();
        // These keys are layer counts, absolute distances or enums.
        // None uses a percentage of the nozzle diameter.
        settings.apply_infill(
            &mut process,
            &mut surface,
            crate::walls::WallSettings::default().nozzle,
        )?;
        let has = |k: &str| settings.options.contains_key(k);
        self.shell_options.insert(
            id,
            Changes {
                top: has("top_shell_layers").then_some(process.top),
                bottom: has("bottom_shell_layers").then_some(process.bottom),
                roof: has("top_shell_thickness").then_some(surface.top.thickness),
                floor: has("bottom_shell_thickness").then_some(surface.bottom.thickness),
                vertical: has("ensure_vertical_shell_thickness").then_some(surface.vertical_shell),
                growth: has("top_surface_expansion").then_some(surface.top_expansion),
                margin: has("top_surface_expansion_margin").then_some(surface.expansion_margin),
                direction: has("top_surface_expansion_direction")
                    .then_some(surface.expansion_direction),
            },
        );
        Ok(())
    }

    pub(crate) fn prepare_shells(
        &self,
        band: &mut Band,
        p: Process,
        s: Surface,
    ) -> Result<(), String> {
        if self.shell_options.is_empty() && !self.shell_ranges {
            return Ok(());
        }
        let base = Settings::new(p, s);
        let mut parts: Vec<(Settings, Region)> = Vec::new();
        let body = band.section.body();
        let mut work = 2_000_000usize;
        for (id, mask) in self.masks.get(&band.index).into_iter().flatten() {
            let Some(changes) = self.shell_options.get(id) else {
                continue;
            };
            if parts.is_empty() && changes.overlay(base) == base || !body.intersects(mask) {
                continue;
            }
            if parts.is_empty() {
                parts.push((base, body.clone()));
            }
            let mut next = Vec::<(Settings, Region)>::new();
            for (old, area) in parts {
                let updated = changes.overlay(old);
                let mut add = |value, region: Region| -> Result<(), String> {
                    if region.0.is_empty() {
                        return Ok(());
                    }
                    work = work
                        .checked_sub(region.coords_count())
                        .ok_or("Troppi contorni nei gusci locali.")?;
                    if let Some((_, prior)) = next.iter_mut().find(|(k, _)| *k == value) {
                        *prior = prior.union(&region);
                    } else {
                        if next.len() >= 256 {
                            return Err("Troppe regioni per i gusci locali.".into());
                        }
                        next.push((value, region));
                    }
                    Ok(())
                };
                if old == updated || !area.intersects(mask) {
                    add(old, area)?;
                } else {
                    add(old, area.difference(mask))?;
                    add(updated, area.intersection(mask))?;
                }
            }
            parts = next;
        }
        let settings = if parts.len() == 1 {
            parts.pop().unwrap().0
        } else {
            base
        };
        if !parts.is_empty() || settings != base || self.shell_ranges {
            band.shells = Some(Rc::new(Zones { settings, parts }));
        }
        Ok(())
    }
}
