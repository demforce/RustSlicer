//! Print incompatible perimeter profiles as separate closed regions. Their
//! common physical outline still supports the layers above the interface.
use super::{Band, Deposition, LayerRange, LocalFill, Paths, Process, Region, Role};
use crate::{
    job::Move,
    surface::Counterbore,
    toolpath::counterbore::Transition,
    toolpath::{discard_roundoff, internal::Below, shells, wall_loops},
    travel::PrintOrder,
    walls::WallSettings,
};
use geo::{BooleanOps, Intersects};
use std::{collections::BTreeMap, rc::Rc};

#[derive(Default)]
pub(super) struct State {
    pub settings: BTreeMap<usize, LayerRange>,
    pub loops: u8,
    pub rate: u16,
    previous: Vec<Previous>,
}

#[derive(Clone, PartialEq)]
struct Profile {
    density: u8,
    loops: u8,
    settings: WallSettings,
    rates: Deposition,
}

struct Part {
    order: usize,
    profile: Profile,
    area: Region,
}

struct Previous {
    profile: Profile,
    band: Band,
    below: Option<Below>,
    second: Vec<(Role, Region, f64)>,
}

impl Profile {
    // Layer::is_perimeter_compatible omits these fields and the flow ratios. They apply
    // when an entire region is modified, or another option separates it,
    // but do not by themselves create a new pair of internal walls.
    fn compatible(&self, other: &Self) -> bool {
        self.loops == other.loops
            && self.rates.materials[..2] == other.rates.materials[..2]
            && self.rates.surface.external.detect_walls == other.rates.surface.external.detect_walls
            && self.rates.surface.overlap == other.rates.surface.overlap
            && self.rates.surface.face_overlap == other.rates.surface.face_overlap
            && self.settings
                == WallSettings {
                    wipe_before_external_loop: self.settings.wipe_before_external_loop,
                    wipe_on_loops: self.settings.wipe_on_loops,
                    wipe_inward: self.settings.wipe_inward,
                    wipe_inward_distance: self.settings.wipe_inward_distance,
                    seam_gap: self.settings.seam_gap,
                    alternate_extra_wall: self.settings.alternate_extra_wall,
                    precise_outer_wall: self.settings.precise_outer_wall,
                    reverse_inner_only: self.settings.reverse_inner_only,
                    small_perimeter_threshold: self.settings.small_perimeter_threshold,
                    ..other.settings
                }
            && self.rates.speed[..3] == other.rates.speed[..3]
            && self.rates.small_perimeter_speed == other.rates.small_perimeter_speed
            && self.rates.small_support_speed == other.rates.small_support_speed
    }

    fn apply(&mut self, range: &LayerRange) -> Result<(), String> {
        self.loops = range.walls.unwrap_or(self.loops);
        range.apply(&mut self.settings)?;
        let mut process = Process {
            density: self.density,
            ..Default::default()
        };
        self.rates
            .apply_range(range, &mut process, self.settings.nozzle)?;
        self.density = process.density;
        self.rates.wall_wipe = crate::travel::WallWipe::new(
            &self.settings,
            range.walls.or(self.rates.wall_wipe.loops),
        );
        self.settings.small_perimeter_threshold = self.rates.threshold;
        self.settings.gap_fill = self.rates.gap_fill;
        self.settings.scarf.speed = self.rates.scarf.speed;
        self.settings.scarf.flow = self.rates.scarf.flow;
        self.settings.validate()
    }
}

impl LocalFill {
    fn wall_parts(&self, band: &Band, density: u8) -> Result<Vec<(Part, Counterbore)>, String> {
        if self.walls.settings.is_empty() {
            return Ok(Vec::new());
        }
        let Some(masks) = self.masks.get(&band.index) else {
            return Ok(Vec::new());
        };
        let body = band.section.body();
        let mut parts = Vec::<Part>::new();
        let mut next_order = 0;
        for (index, mask) in masks {
            let Some(range) = self.walls.settings.get(index) else {
                continue;
            };
            if !body.intersects(mask) {
                continue;
            }
            if parts.is_empty() {
                let (_, rates) = self
                    .base
                    .as_ref()
                    .ok_or("Profilo delle pareti locali non inizializzato.")?;
                parts.push(Part {
                    order: 0,
                    profile: Profile {
                        density,
                        loops: self.walls.loops,
                        settings: band.section.options,
                        rates: rates.clone(),
                    },
                    area: body.clone(),
                });
            }
            // Only visit regions that existed before this modifier. A later
            // volume inherits all fields it does not explicitly override.
            for j in super::parents(&parts, |part| part.order) {
                let parent = &mut parts[j];
                if !parent.area.intersects(mask) {
                    continue;
                }
                let mut profile = parent.profile.clone();
                profile.apply(range)?;
                if profile == parent.profile {
                    continue;
                }
                let mut area = parent.area.intersection(mask);
                discard_roundoff(&mut area);
                if area.0.is_empty() {
                    continue;
                }
                let mut outside = parent.area.difference(mask);
                discard_roundoff(&mut outside);
                next_order += 1;
                if outside.0.is_empty() {
                    parent.profile = profile;
                    parent.order = next_order;
                } else {
                    parent.area = outside;
                    if parts.len() >= 256 {
                        return Err("Troppe regioni di pareti sovrapposte.".into());
                    }
                    parts.push(Part {
                        profile,
                        area,
                        order: next_order,
                    });
                }
            }
        }
        // A reset or two adjacent volumes with the same options must not
        // leave a pair of walls along a now invisible boundary.
        // Layer::make_perimeters prefers the highest sparse density.
        // Ties belong to the first compatible region in creation order.
        // A later modifier that finishes covering the base occupies slot
        // zero in the partition but must not take over an earlier wall.
        parts.sort_by_key(|part| part.order);
        let mut merged = Vec::<(Part, Counterbore)>::new();
        for part in parts {
            if let Some((other, _)) = merged
                .iter_mut()
                .find(|(p, _)| p.profile.compatible(&part.profile))
            {
                if part.profile.density > other.profile.density {
                    other.profile = part.profile;
                }
                other.area = other.area.union(&part.area);
            } else {
                // Layer::make_perimeters gives recovered fill outside the
                // section to the first region, even if a denser sibling
                // later supplies the perimeter configuration.
                let first = part.profile.rates.surface.external.counterbore;
                merged.push((part, first));
            }
        }
        if let [(only, first)] = merged.as_mut_slice() {
            if only.profile.loops == self.walls.loops
                && *first == only.profile.rates.surface.external.counterbore
                && only.profile.settings == band.section.options
                && self
                    .base
                    .as_ref()
                    .is_some_and(|(_, r)| r == &only.profile.rates)
            {
                return Ok(Vec::new());
            }
            only.area = body.clone();
        }
        Ok(merged)
    }

    pub(super) fn profile_id(&mut self, rates: &Deposition) -> Result<u16, String> {
        if self.base.as_ref().is_some_and(|(_, base)| rates == base) {
            return Ok(0);
        }
        if let Some(i) = self.rates.iter().position(|r| r == rates) {
            return Ok((i + 1) as u16);
        }
        if self.rates.len() >= 4096 {
            return Err("Troppe combinazioni di velocità e flusso locali.".into());
        }
        self.rates.push(rates.clone());
        Ok(self.rates.len() as u16)
    }
}

impl Paths {
    pub fn layer<'a>(
        &mut self,
        current: &Band,
        neighbors: impl Iterator<Item = &'a Band> + Clone,
        n: usize,
        p: Process,
        order: PrintOrder,
        lower_moves: &[Move],
    ) -> Result<(), String> {
        let parts = self.local_fill.wall_parts(current, p.density)?;
        let mut previous = std::mem::take(&mut self.local_fill.walls.previous);
        if parts.is_empty() {
            return self.layer_pass(current, neighbors, n, p, order, lower_moves);
        }
        let mut planned = Vec::with_capacity(parts.len());
        let split = parts.len() > 1;
        let lower = neighbors.clone().find(|b| b.index + 1 == current.index);
        for (Part { profile, area, .. }, first) in parts {
            let mut options = profile.settings;
            let loops = wall_loops(
                profile.loops,
                options,
                p,
                current.index,
                n,
                self.raft_layers,
            );
            if current.index == 0 && self.first_width_override {
                options.outer_width = None;
                options.inner_width = None;
            }
            let valid = WallSettings::line_width_range(options.nozzle);
            if [options.outer_width, options.inner_width]
                .into_iter()
                .flatten()
                .any(|w| !valid.contains(&w) || w < current.thickness)
            {
                return Err(format!(
                    "Larghezza delle pareti locali incompatibile allo strato {}.",
                    current.index + 1
                ));
            }
            let prior = previous
                .iter()
                .position(|v| v.band.index + 1 == current.index && v.profile == profile)
                .map(|j| previous.swap_remove(j));
            let cached = prior.as_ref().map(|v| &v.band.section).filter(|s| {
                s.spans.is_empty()
                    && s.wall_count() == loops
                    && s.options == options
                    && s.body() == &area
                    && s.physical
                        .as_ref()
                        .is_some_and(|body| Rc::ptr_eq(body, &current.section))
            });
            let band = if let Some(section) = cached {
                Band {
                    section: Rc::clone(section),
                    shells: current.shells.clone(),
                    local_insert: current.local_insert.clone(),
                    ..*current
                }
            } else {
                // Rebuild the interrupted wall and its bridge rows together.
                // The lower support is the physical part, never a modifier.
                let transition = lower
                    .filter(|b| {
                        !current.section.spans.is_empty()
                            || profile.rates.surface.external.counterbore != Counterbore::None
                                && b.section.body() != current.section.body()
                                && area.0.iter().any(|p| !p.interiors().is_empty())
                    })
                    .map(|b| Transition {
                        lower: &b.section,
                        surface: profile.rates.surface,
                        first,
                    });
                current.wall_partition(area, loops, options, transition)?
            };
            planned.push((profile, band, prior));
        }

        if !current.section.reduced && planned.iter().any(|(_, band, _)| band.section.reduced) {
            self.local_fill.reduced_layers += 1;
        }

        // Orca gathers the lower layer's sparse pockets before applying
        // round bridge clearance. Expanding one pocket at a time loses
        // bridges over narrow rings separated from a core by a thin wall.
        if split
            && p.top > 0
            && current.index >= p.bottom
            && current.index + p.top < n
            && (1..100).contains(&p.density)
            && !self.local_fill.masks[&current.index]
                .iter()
                .any(|(id, _)| self.local_fill.options[*id].contains_key("sparse_infill_density"))
        {
            let pockets = planned
                .iter()
                .filter_map(|(profile, band, _)| {
                    let mut surface = self.surface;
                    surface.contour.enabled = self.contour_plane;
                    surface.overlap = profile.rates.surface.overlap;
                    surface.face_overlap = profile.rates.surface.face_overlap;
                    let s = &band.section;
                    if s.fill.0.is_empty() {
                        return None;
                    }
                    let masks = shells::plan(
                        band,
                        neighbors.clone(),
                        &s.fill,
                        n,
                        p,
                        surface,
                        self.nominal,
                    );
                    let sparse = masks.core.as_ref().unwrap_or(&s.fill);
                    if masks.full || sparse.0.is_empty() {
                        return None;
                    }
                    Some(s.expand(sparse, surface.overlap, None).into_owned())
                })
                .collect::<Vec<_>>();
            if pockets.len() > 1 {
                self.clearance.shared = Some(geo::algorithm::bool_ops::unary_union(&pockets));
            }
        }
        let mut next = Vec::with_capacity(planned.len());
        let original = self.surface;
        let cuts = self.wall_cuts;
        let resonance = self.resonance;
        for (profile, band, prior) in planned {
            // Use each wall profile when classifying unsupported segments.
            // Bridge fill independently partitions its own expanded area.
            self.surface.external = profile.rates.surface.external;
            self.surface.bridge = profile.rates.surface.bridge;
            self.wall_cuts = crate::bridge::WallCuts::for_rates(
                self.vase,
                self.local_fill.fan_threshold,
                &profile.rates,
            );
            self.resonance = self.local_fill.resonance && self.surface.external.slowdown;
            self.surface.overlap = profile.rates.surface.overlap;
            self.surface.face_overlap = profile.rates.surface.face_overlap;
            let options = band.section.options;
            let loops = band.section.wall_count();
            if split {
                (self.sparse_below, self.second) =
                    prior.map(|v| (v.below, v.second)).unwrap_or_default();
            }
            self.local_fill.walls.rate = self.local_fill.profile_id(&profile.rates)?;
            // Ledges depend on adjacent physical sections. Recompute them
            // after the split and never cache a ledge as a regular section.
            let ledge = if options.only_one_wall_top
                && p.top > 0
                && let Some(upper) = neighbors.clone().find(|b| b.index == current.index + 1)
            {
                band.ledge(lower, upper, self.nominal, self.surface)?
            } else {
                None
            };
            let effective = ledge.as_ref().unwrap_or(&band);
            // On a repeated section the roof can use the next region's
            // actual opening, including an alternating extra perimeter.
            // When the physical section or modifiers change, keep the full
            // neighbor so an interface never becomes a fictitious air gap.
            let mut projected = None;
            if p.top > 0
                && let Some(upper) = neighbors.clone().find(|b| b.index == current.index + 1)
                && Rc::ptr_eq(&upper.section, &current.section)
                && self.local_fill.masks.get(&upper.index)
                    == self.local_fill.masks.get(&current.index)
            {
                let count = wall_loops(
                    profile.loops,
                    profile.settings,
                    p,
                    upper.index,
                    n,
                    self.raft_layers,
                );
                // A counterbore seat replaces the pilot opening for
                // exactly one layer, even on identical physical slices.
                projected = Some(
                    if count == loops
                        && options == profile.settings
                        && band.section.spans.is_empty()
                    {
                        Band {
                            section: Rc::clone(&band.section),
                            shells: upper.shells.clone(),
                            local_insert: upper.local_insert.clone(),
                            ..*upper
                        }
                    } else {
                        upper.wall_partition(
                            band.section.body().clone(),
                            count,
                            profile.settings,
                            None,
                        )?
                    },
                );
            }
            let window = neighbors.clone().map(|other| {
                if other.index == current.index {
                    effective
                } else if other.index == current.index + 1 {
                    projected.as_ref().unwrap_or(other)
                } else {
                    other
                }
            });
            self.layer_pass(
                effective,
                window,
                n,
                Process { walls: loops, ..p },
                order,
                lower_moves,
            )?;
            self.local_fill.walls.rate = 0;
            let (below, second) = if split {
                (self.sparse_below.take(), std::mem::take(&mut self.second))
            } else {
                Default::default()
            };
            next.push(Previous {
                profile,
                band,
                below,
                second,
            });
        }
        self.wall_cuts = cuts;
        self.resonance = resonance;
        self.surface = original;
        self.clearance.shared = None;
        self.local_fill.walls.previous = next;
        Ok(())
    }
}
