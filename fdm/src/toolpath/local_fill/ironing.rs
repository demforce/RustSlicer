//! Collect the printed faces once. Clip ironing to the modifier only after
//! insetting the physical outline, so touching regions share a clean edge.
use super::{Band, Part, Paths, Process, Region, Role};
use crate::{surface::Ironing, toolpath::Section, walls};
use geo::BooleanOps;
use std::rc::Rc;

pub(in crate::toolpath) struct IronPlan {
    parts: Option<Vec<Part>>,
    last: bool,
    need_top: bool,
    need_solid: bool,
    top: Region,
    solid: Region,
}

impl IronPlan {
    pub(in crate::toolpath) fn new(
        paths: &Paths,
        current: &Band,
        n: usize,
    ) -> Result<Self, String> {
        let local = &paths.local_fill;
        let surface = paths.surface;
        let parts = if local.has_ironing || surface.ironing != Ironing::Off {
            local.partition(
                current,
                current.section.body(),
                Process::default(),
                surface,
                Role::Ironing,
            )?
        } else {
            None
        };
        let last = current.index + 1 == n;
        let any = |mode: Ironing| {
            parts.as_ref().map_or(surface.ironing == mode, |v| {
                v.iter().any(|p| p.surface.ironing == mode)
            })
        };
        Ok(Self {
            need_top: any(Ironing::Top) || last && any(Ironing::Topmost),
            need_solid: any(Ironing::Solid),
            parts,
            last,
            top: Region::empty(),
            solid: Region::empty(),
        })
    }

    pub(in crate::toolpath) fn active(&self) -> bool {
        self.need_top || self.need_solid
    }
    pub(in crate::toolpath) fn solid(&self) -> bool {
        self.need_solid
    }
    pub(in crate::toolpath) fn record(&mut self, role: Role, area: &Region) {
        if self.need_top && role == Role::Top {
            self.top = self.top.union(area);
        }
        if self.need_solid {
            self.solid = self.solid.union(area);
        }
    }

    pub(in crate::toolpath) fn emit(
        self,
        paths: &mut Paths,
        current: &Band,
        fill: &Region,
        above: Option<&Rc<Section>>,
        base: f64,
        rotation: f64,
    ) -> Result<(), String> {
        if !self.active() {
            return Ok(());
        }
        let s = &current.section;
        let original = paths.surface;
        let mut pass = |part: Option<&Part>| -> Result<(), String> {
            let surface = part.map_or(original, |p| p.surface);
            let clip = part.map(|p| &p.area);
            let iron = match surface.ironing {
                Ironing::Solid => &self.solid,
                Ironing::Top => &self.top,
                Ironing::Topmost if self.last => &self.top,
                _ => return Ok(()),
            };
            if iron.0.is_empty() {
                return Ok(());
            }
            let margin = if surface.inset == 0. {
                s.options.nozzle * 0.5
            } else {
                surface.inset
            };
            let mut region = if let Some(body) = &s.physical {
                walls::inset(body.body(), margin).intersection(s.body())
            } else {
                walls::inset(s.body(), margin)
            };
            if surface.contour.enabled
                && surface.ironing == Ironing::Top
                && let Some(upper) = above
            {
                region = region.difference(upper.outline());
            } else if iron != fill && !fill.difference(iron).0.is_empty() {
                region = region.intersection(iron);
            }
            if let Some(area) = clip
                && area != s.body()
            {
                region = region.intersection(area);
            }
            if region.0.is_empty() {
                return Ok(());
            }
            let solid_angle = if let Some(part) = part {
                part.template.unwrap_or(part.process.angle + rotation)
            } else {
                surface
                    .top_angle
                    .or_else(|| paths.rotations.solid.get(current.index).copied())
                    .unwrap_or(surface.solid_angle.unwrap_or(base) + rotation)
            };
            let angle = surface.angle + if surface.fixed { 0. } else { solid_angle };
            let h = surface.ironing_height(paths.layer_height, s.options.nozzle);
            let old = paths.nominal;
            let saved = paths.surface;
            if let Some(part) = part {
                paths.local_fill.start(Role::Ironing, part)?;
            }
            paths.surface = surface;
            paths.nominal = s.options.nozzle + h * (1. - std::f64::consts::FRAC_PI_4);
            let result = if surface.concentric {
                paths.concentric(&region, surface.spacing, Role::Ironing)
            } else {
                paths.raster(&region, angle, surface.spacing, Role::Ironing, None)
            };
            paths.nominal = old;
            paths.surface = saved;
            paths.local_fill.end();
            result
        };
        if let Some(parts) = self.parts {
            for part in parts {
                pass(Some(&part))?;
            }
            Ok(())
        } else {
            pass(None)
        }
    }
}
