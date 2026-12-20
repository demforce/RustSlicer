//! Build the plate flange, sparse base and alternating raft interfaces before
//! the first model layer. Coordinates and layer heights are in millimeters.
use super::{
    Band, Layer, Paths, Region, Role, Settings, Support, bead_pitch, combine, finish, grid, walls,
};
use crate::{
    bridge::Mask,
    job::PrintLayer,
    medial::{length, mix},
    profile::Motion,
};
use geo::{
    BooleanOps, BoundingRect, Buffer, Line,
    algorithm::buffer::{BufferStyle, LineJoin},
};

pub(crate) struct Raft {
    pub count: usize,
    first: f64,
    height: f64,
    gap: f64,
}

impl Raft {
    pub fn new(s: Settings, nozzle: f64, motion: &Motion) -> Result<Self, String> {
        let opt = motion.support;
        let count = usize::from(opt.raft_layers);
        let first = motion.first_height.unwrap_or(s.height);
        let height = s.height.max(0.75 * nozzle);
        let gap = if opt.top_gap == 0. {
            0.
        } else if opt.independent_height {
            opt.raft_gap
        } else {
            (opt.raft_gap / s.height + super::EPS).round() * s.height
        };
        let raft = Self {
            count,
            first,
            height,
            gap,
        };
        if count > 0 {
            let width = opt.width.unwrap_or(s.width);
            if (count > 1 && height > width + super::EPS)
                || ((count == 1 || motion.first_width.is_none()) && first > width)
            {
                return Err("Larghezza del supporto inferiore allo spessore del raft.".into());
            }
            if raft.lift() >= s.volume.z {
                return Err("Il raft supera l'altezza disponibile.".into());
            }
        }
        Ok(raft)
    }

    pub fn lift(&self) -> f64 {
        if self.count == 0 {
            0.
        } else {
            self.first + (self.count - 1) as f64 * self.height + self.gap
        }
    }

    pub fn generate(
        &self,
        paths: &mut Paths,
        model: &Band,
        support: Option<&Layer>,
        s: Settings,
        motion: &Motion,
    ) -> Result<Vec<PrintLayer>, String> {
        let opt = motion.support;
        let width = opt.width.unwrap_or(s.width);
        // Keep the grid aligned across the raft even when the extrusion
        // height changes between the first print layer and the interfaces.
        let pitch = bead_pitch(width, s.height);
        let clearance = 0.5 * (width - bead_pitch(width, self.height.max(self.first))) + 0.001;
        let bed = motion.bed.printable(s.volume, clearance);
        let material = &model.section.material;
        let mut contact = if opt.raft_expansion > 0. {
            walls::inset(material, -opt.raft_expansion)
        } else {
            material.clone()
        };
        if !opt.snug && !opt.tree.enabled {
            let center = material
                .bounding_rect()
                .ok_or("Impronta del raft vuota.")?
                .center();
            contact = walls::inset(
                &grid(&contact, center.into(), pitch + opt.spacing, opt.angle)?,
                -pitch * 0.5,
            );
        }
        let mut base = contact.clone();
        let columns = support.map(|l| &l.footprint).filter(|r| !r.0.is_empty());
        if let Some(area) = columns {
            combine(&mut base, area);
        }
        let flange = expand(&base, opt.first_expansion.max(0.5)).intersection(&bed);
        let middle = expand(&contact, 0.5).intersection(&bed);
        let base = expand(&base, 0.5).intersection(&bed);
        let contact = contact.intersection(&bed);
        // With synchronized layers the first column pass above the raft
        // also fills the depth of the contact layer outside its footprint.
        // Keep a separate pass when there is no gap or the gap is too deep.
        let overlap = columns.is_some()
            && self.count > 1
            && !opt.independent_height
            && self.gap > super::EPS
            && self.height + s.height <= 1.5 * width + super::EPS;
        let mut layers = Vec::with_capacity(self.count);
        let base_count = self.count / 2;
        paths.nominal = width;
        for i in 0..self.count {
            let thickness = if i == 0 { self.first } else { self.height };
            let z = self.first + i as f64 * self.height;
            let mask = motion.bed.mask(z - thickness, z);
            if i == 0 && self.count > 1 {
                paths.nominal = motion.first_width.unwrap_or(width);
                let angle = opt.angle + if base_count > 1 { 90. } else { 0. };
                let first_pitch = bead_pitch(paths.nominal, thickness);
                let flange = motion.bed.clip(&flange, mask, clearance);
                let rim = walls::inset(&flange, paths.nominal * 0.5);
                paths.support_rings(&rim, Role::Support)?;
                paths.raster(
                    &walls::inset(&rim, first_pitch),
                    angle,
                    first_pitch * 100. / opt.first_density,
                    Role::Support,
                    Some(first_pitch),
                )?;
                paths.nominal = width;
            } else if i < base_count {
                paths.raft_base(&motion.bed.clip(&base, mask, clearance), pitch, opt)?;
            } else {
                let top = i + 1 == self.count;
                let area = if top { &contact } else { &middle };
                let clipped = motion.bed.clip(area, mask, clearance);
                let area = clipped.as_ref();
                if let Some(columns) = columns
                    && !(top && overlap)
                {
                    paths.raft_base(
                        &motion.bed.clip(&columns.difference(area), mask, clearance),
                        pitch,
                        opt,
                    )?;
                }
                let angle = if self.count == 1 {
                    135.
                } else {
                    opt.angle
                        + if (self.count - i).is_multiple_of(2) {
                            45.
                        } else {
                            135.
                        }
                };
                paths.raft_interface(area, angle, pitch, opt, top)?;
                if top && opt.ironing {
                    let spacing = opt.iron_spacing.max(0.05);
                    if opt.iron_concentric {
                        paths.concentric(area, spacing, Role::SupportIroning)?;
                    } else {
                        let angle = opt.angle + 90. * (self.count % 2) as f64;
                        paths.solid_support(area, angle, spacing, Role::SupportIroning)?;
                    }
                }
            }
            if i > 0 && opt.small_threshold > 0. {
                finish::mark_short_paths(&mut paths.moves, opt.small_threshold);
            }
            layers.push(PrintLayer::from_paths(z, thickness, paths)?);
        }

        // A gap separates the object from the raft, never the columns from
        // their base. Continue them through the gap on support-only layers.
        if let Some(columns) = columns
            && self.gap > super::EPS
        {
            let count = (self.gap / s.height - super::EPS).ceil().max(1.) as usize;
            if count + self.count > crate::slice::MAX_LAYERS {
                return Err("Troppi strati sotto il modello.".into());
            }
            let thickness = self.gap / count as f64;
            for step in 1..=count {
                let z = self.lift() - self.gap + step as f64 * thickness;
                let mask = motion.bed.mask(z - thickness, z);
                let free = motion.bed.clip(columns, mask, clearance);
                paths.raft_base(&free, bead_pitch(width, thickness), opt)?;
                if step == 1 && overlap {
                    paths.span_contact_layer(&contact, self.height)?;
                }
                if opt.small_threshold > 0. {
                    finish::mark_short_paths(&mut paths.moves, opt.small_threshold);
                }
                layers.push(PrintLayer::from_paths(z, thickness, paths)?);
            }
        }
        paths.nominal = s.width;
        Ok(layers)
    }
}

// Approximate square joins with a bevel across the outer part of an offset.
fn expand(area: &Region, d: f64) -> Region {
    let bevel = d * (2. - std::f64::consts::SQRT_2);
    walls::inset(area, bevel - d)
        .buffer_with_style(BufferStyle::new(bevel).line_join(LineJoin::Bevel))
}

impl Paths {
    fn span_contact_layer(&mut self, area: &Region, depth: f64) -> Result<(), String> {
        let mask = Mask::new(&area.buffer(0.5 * self.nominal));
        let mut cuts = Vec::new();
        for m in std::mem::take(&mut self.moves) {
            if !m.extrude {
                self.moves.push(m);
                continue;
            }
            cuts.clear();
            cuts.extend([0., 1.]);
            mask.cuts(Line::new(m.from, m.to), &mut cuts);
            cuts.sort_unstable_by(f64::total_cmp);
            cuts.retain(|t| (0.0..=1.).contains(t));
            let distance = length(m.from, m.to);
            cuts.dedup_by(|a, b| (*a - *b).abs() * distance < super::EPS);
            *cuts.last_mut().unwrap() = 1.;
            self.charge(cuts.len() - 2)?;
            let mut from = m.from;
            for pair in cuts.windows(2) {
                let to = if pair[1] == 1. {
                    m.to
                } else {
                    mix(m.from, m.to, pair[1])
                };
                let extra_height = if mask.contains(mix(from, to, 0.5)) {
                    0.
                } else {
                    depth as f32
                };
                self.moves.push(crate::job::Move {
                    from,
                    to,
                    extra_height,
                    ..m
                });
                from = to;
            }
        }
        Ok(())
    }

    fn raft_base(&mut self, area: &Region, pitch: f64, opt: Support) -> Result<(), String> {
        let region = walls::inset(area, 0.5 * pitch);
        if opt.base == crate::support::BasePattern::Honeycomb {
            return self.support_hexagons(
                &region,
                self.frames.center().into(),
                opt.angle,
                pitch,
                pitch + opt.spacing,
            );
        }
        self.raster(
            &region,
            opt.angle,
            pitch + opt.spacing,
            Role::Support,
            Some(pitch),
        )
    }
    fn raft_interface(
        &mut self,
        area: &Region,
        angle: f64,
        pitch: f64,
        opt: Support,
        top: bool,
    ) -> Result<(), String> {
        let role = Role::SupportInterface;
        let gap = if opt.ironing {
            0.
        } else {
            opt.interface_spacing
        };
        if top && opt.interface == super::Interface::SpiralInset {
            self.spiral_inset(area, pitch, pitch + gap, role, None)
        } else if top
            && (opt.interface == super::Interface::Concentric
                || opt.interface == super::Interface::Auto && opt.top_gap == 0.)
        {
            self.concentric(area, pitch + gap, role)
        } else if gap == 0. {
            self.solid_support(area, angle, pitch, role)
        } else {
            self.raster(
                &walls::inset(area, 0.5 * pitch),
                angle,
                pitch + gap,
                role,
                Some(pitch),
            )
        }
    }
}
