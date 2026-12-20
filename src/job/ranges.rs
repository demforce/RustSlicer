//! Resolve object-relative ranges once. The section currently received and
//! the layer being emitted can be many layers apart.
use super::{Infill, Mesh, Paths, Process, Settings, WallSettings, bead_pitch};
use crate::{
    mesh::LayerRange,
    profile::{Deposition, Motion},
    slice::Planes,
    toolpath::octree::Forest,
};

pub(super) struct Fill {
    pub process: Process,
    pub extra_solid: crate::solid_layers::SolidLayers,
    pub rates: Deposition,
    pub directions: crate::rotation::Directions,
    pub tree: Option<usize>,
    region: Option<usize>,
    pub key: usize,
}

impl Fill {
    pub fn sparse(&self) -> bool {
        (1..100).contains(&self.process.density)
    }
}

pub(super) struct Ranges<'a> {
    pub profiles: Vec<Fill>,
    regions: &'a [LayerRange],
    by_layer: Vec<u16>,
    pub trees: Vec<usize>,
}

impl<'a> Ranges<'a> {
    pub fn new(
        mesh: &'a Mesh,
        planes: &Planes,
        enabled: bool,
        p: Process,
        motion: &Motion,
        walls: &WallSettings,
    ) -> Result<Self, String> {
        let nozzle = walls.nozzle;
        let rates = Deposition::new(motion, walls);
        let regions = if enabled { mesh.layer_ranges() } else { &[] };
        let mut plan = Self {
            profiles: Vec::new(),
            regions,
            by_layer: Vec::new(),
            trees: Vec::new(),
        };
        let base = || Fill {
            extra_solid: motion.extra_solid.clone(),
            process: p,
            rates: rates.clone(),
            directions: Default::default(),
            tree: None,
            region: None,
            key: 0,
        };
        if regions.is_empty() {
            plan.profiles.push(base());
        } else {
            let mut default_id = None;
            plan.by_layer.reserve(planes.len());
            let mut first = 0;
            for (i, (z, h)) in planes.range_samples().enumerate() {
                // Both series are sorted. Expired and empty ranges cannot
                // become active again, including nested or overlapping ones.
                while first < regions.len() && (regions[first].end <= z || regions[first].empty()) {
                    first += 1;
                }
                let active = regions.get(first).filter(|r| r.start <= z);
                let id = if let Some(range) = active {
                    if plan.profiles.last().is_none_or(|f| f.region != Some(first)) {
                        let mut fill = base();
                        if let Some(value) = range.options.get("extra_solid_infills") {
                            fill.extra_solid = value.parse()?;
                        }
                        fill.rates.apply_range(range, &mut fill.process, nozzle)?;
                        let mut local = *walls;
                        range.apply(&mut local)?;
                        fill.rates.wall_wipe = crate::travel::WallWipe::new(&local, range.walls);
                        if fill.rates.surface.bridge.speed.value == 0. && motion.max_flow == 0. {
                            return Err("Per i ponti interni automatici dell’intervallo Z serve una portata massima positiva.".into());
                        }
                        // An explicit copy of a profile value does not split a
                        // combined infill group or invalidate the section.
                        if fill.extra_solid != motion.extra_solid
                            || fill.process != p
                            || fill.rates != rates
                            || range.walls.is_some()
                            || range
                                .options
                                .keys()
                                .any(|k| LayerRange::WALL_OPTIONS.contains(&k.as_str()))
                        {
                            fill.key = first + 1;
                        }
                        fill.region = Some(first);
                        plan.profiles.push(fill);
                    }
                    plan.profiles.len() - 1
                } else {
                    *default_id.get_or_insert_with(|| {
                        plan.profiles.push(base());
                        plan.profiles.len() - 1
                    })
                };
                // At most MAX_RANGES (4096) active ranges and one base profile.
                plan.by_layer.push(id as u16);
                if active.is_none() {
                    continue;
                }
                let fill = &plan.profiles[id];
                let s = fill.rates.surface;
                let locked = fill.process.pattern == Infill::LockedZag;
                if [
                    s.sparse_width,
                    s.internal_width,
                    s.top_width,
                    locked.then(|| s.zag.skin.line_width(nozzle)),
                    locked.then(|| s.zag.skeleton.line_width(nozzle)),
                ]
                .into_iter()
                .flatten()
                .any(|w| !WallSettings::line_width_range(nozzle).contains(&w) || w + 1e-6 < h)
                {
                    return Err(format!(
                        "Strato {}: larghezza di riempimento incompatibile con lo strato o l’ugello.",
                        i + 1
                    ));
                }
            }
        }
        let mut keys = std::collections::BTreeMap::new();
        for (i, fill) in plan.profiles.iter_mut().enumerate() {
            fill.directions = crate::rotation::Directions::new(fill.process, fill.rates.surface);
            crate::rotation::Schedule::default().align(
                &mut fill.process,
                &mut fill.rates.surface,
                mesh.instance_z,
            );
            let p = fill.process;
            if p.pattern.octree() && fill.sparse() {
                // Regions with the same cubic spacing can share a tree.
                let spacing = fill.rates.surface.sparse_width.unwrap_or(1.125 * nozzle)
                    * f64::from(fill.rates.surface.multiline)
                    / f64::from(p.density);
                let key = (
                    p.pattern == Infill::SupportCubic,
                    spacing.to_bits(),
                    fill.rates.surface.separated_infills,
                );
                fill.tree = Some(*keys.entry(key).or_insert_with(|| {
                    plan.trees.push(i);
                    plan.trees.len() - 1
                }));
            }
        }
        Ok(plan)
    }

    // MultiMaterialSegmentation collects the maximum depth across printing
    // regions before projecting painted faces. A modifier does not clip the
    // projected face to its own footprint, even if it ends below the roof.
    pub fn paint_depths(
        &self,
        mesh: &Mesh,
        position: crate::slice::Point2,
        masks: &crate::toolpath::local_fill::Masks,
        process: Process,
        color: &mut super::color::Settings,
    ) {
        use geo::{BoundingRect, Intersects};
        if self.regions.is_empty() && masks.is_empty() {
            return;
        }
        let bounds = mesh.xy_bounds(position);
        for (dir, (shell, setting, base)) in [
            ("top_shell_layers", &mut color.top, process.top),
            ("bottom_shell_layers", &mut color.bottom, process.bottom),
        ]
        .into_iter()
        .enumerate()
        {
            let paint = LayerRange::PAINT_OPTIONS[dir];
            let resolve = |n: u32, layers: u32| if n == 0 { layers } else { n };
            let mut deepest = resolve(*setting, base as u32);
            // Keep the unresolved count so that a child with explicit zero
            // can fall back to its own shell, or to the height range's shell.
            let parents: Vec<_> = self
                .profiles
                .iter()
                .map(|fill| {
                    let layers = if dir == 0 {
                        fill.process.top
                    } else {
                        fill.process.bottom
                    } as u32;
                    let n = fill
                        .region
                        .and_then(|id| self.regions[id].options.get(paint))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(*setting);
                    deepest = deepest.max(resolve(n, layers));
                    (n, layers)
                })
                .collect();
            let overrides: Vec<_> = mesh
                .infill_volumes()
                .iter()
                .map(|v| {
                    let get = |key: &str| v.options.get(key).and_then(|s| s.parse::<u32>().ok());
                    (get(paint), get(shell))
                })
                .collect();
            if overrides.iter().any(|pair| *pair != (None, None)) {
                for (&layer, parts) in masks.iter() {
                    let (n, layers) = parents[self.id(layer)];
                    for (id, shape) in parts {
                        let (depth, count) = overrides[*id];
                        let candidate = resolve(depth.unwrap_or(n), count.unwrap_or(layers));
                        if candidate > deepest
                            && shape.bounding_rect().is_some_and(|r| r.intersects(&bounds))
                        {
                            deepest = candidate;
                        }
                    }
                }
            }
            if deepest > resolve(*setting, base as u32) {
                *setting = deepest;
            }
        }
    }

    pub fn finish(
        self,
        base: usize,
        motion: &Motion,
        walls: &WallSettings,
        volumes: Vec<Deposition>,
    ) -> Schedule {
        let profiles = if self.by_layer.is_empty() {
            Vec::new()
        } else {
            self.profiles.into_iter().map(|f| f.rates).collect()
        };
        Schedule {
            volumes,
            base,
            profiles,
            by_layer: self.by_layer,
            default: Deposition::new(motion, walls),
        }
    }

    fn id(&self, i: usize) -> usize {
        self.by_layer.get(i).copied().unwrap_or_default() as usize
    }
    pub fn get(&self, i: usize) -> &Fill {
        &self.profiles[self.id(i)]
    }
    pub fn region(&self, i: usize) -> Option<&LayerRange> {
        self.get(i).region.map(|id| &self.regions[id])
    }
}

/// Keep only the selected forest in Paths, sharing the job's cell budget.
#[derive(Default)]
pub(super) struct Trees {
    stored: Vec<Forest>,
    current: Option<usize>,
}

impl Trees {
    pub fn store(&mut self, paths: &mut Paths) {
        self.stored.push(std::mem::take(&mut paths.octrees));
    }
    pub fn select(&mut self, paths: &mut Paths, fill: &Fill) {
        if let Some(index) = fill.tree
            && self.current != Some(index)
        {
            if let Some(last) = self.current {
                self.stored[last] = std::mem::take(&mut paths.octrees);
            }
            paths.octrees = std::mem::take(&mut self.stored[index]);
            self.current = Some(index);
        }
    }
}

impl Fill {
    pub fn apply(&self, paths: &mut Paths, s: Settings, resolution: f64) {
        if paths.surface.smooth_factor != self.rates.surface.smooth_factor {
            paths.smoothing = crate::toolpath::smoothing::Smoothing::new(
                self.rates.surface.smooth_factor,
                resolution,
            );
        }
        paths.surface = self.rates.surface;
        paths.frames.separate(paths.surface.separated_infills);
        paths.sparse_pitch =
            bead_pitch(self.rates.surface.sparse_width.unwrap_or(s.width), s.height);
    }
}

/// Reuse the planning indices after raft layers have been prepended.
/// Skirt, brim and support paths always use the general process.
#[derive(Debug)]
pub(super) struct Schedule {
    volumes: Vec<Deposition>,
    base: usize,
    profiles: Vec<Deposition>,
    by_layer: Vec<u16>,
    default: Deposition,
}

impl Schedule {
    pub fn has_volumes(&self) -> bool {
        !self.volumes.is_empty()
    }

    pub fn get(&self, layer: usize, movement: &super::Move) -> &Deposition {
        if movement.local_rate != 0 {
            return &self.volumes[usize::from(movement.local_rate) - 1];
        }
        let role = movement.role;
        use super::Role;
        if !matches!(
            role,
            Role::Skirt
                | Role::Brim
                | Role::Support
                | Role::SupportInterface
                | Role::SupportIroning
        ) && let Some(id) = layer
            .checked_sub(self.base)
            .and_then(|i| self.by_layer.get(i))
        {
            return &self.profiles[usize::from(*id)];
        }
        &self.default
    }

    pub fn auto_bridge(&self) -> bool {
        self.default.surface.bridge.speed.value == 0.
            || self
                .profiles
                .iter()
                .chain(&self.volumes)
                .any(|p| p.surface.bridge.speed.value == 0.)
    }
}
