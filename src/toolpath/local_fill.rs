//! Slice parameter modifiers on the object's actual planes. Each path
//! family receives only the options that affect its geometry or rate.
mod ironing;
pub(super) use ironing::IronPlan;
mod perimeters;
mod shells;
mod solids;
pub(crate) use shells::Zones;
mod texture;

use super::{Band, Paths, Process, Region, Role, Surface, combine};
use crate::{
    job::Infill,
    mesh::{InfillVolume, LayerRange, Mesh},
    profile::Deposition,
    slice::{Planes, Point2},
    slicing::{Slicing, SlicingMode},
    surface::DensityMode,
};
use geo::{BooleanOps, Intersects};
use std::collections::BTreeMap;

pub(crate) type Masks = std::rc::Rc<BTreeMap<usize, Vec<(usize, Region)>>>;
#[derive(Default)]
pub(crate) struct LocalFill {
    walls: perimeters::State,
    pub has_seam_moves: bool,
    pub(super) has_texture: bool,
    pub(crate) masks: Masks,
    options: Vec<BTreeMap<String, String>>,
    rotation: f64,
    directions: crate::rotation::Directions,
    templates: BTreeMap<String, Vec<f64>>,
    sparse: Vec<f64>,
    solid: Vec<f64>,
    has_solid: bool,
    has_minimum: bool,
    shell_options: BTreeMap<usize, shells::Changes>,
    shell_ranges: bool,
    insertions: BTreeMap<usize, crate::solid_layers::SolidLayers>,
    has_ironing: bool,
    has_bridge: bool,
    fan_threshold: Option<u8>,
    resonance: bool,
    max_flow: f64,
    base: Option<(usize, Deposition)>,
    other_ratios: bool,
    active: Option<(Role, u16)>,
    pub rates: Vec<Deposition>,
    pub reduced_layers: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Rate {
    speed: f64,
    flow: f64,
}

// Applied during extrusion, after Orca's group_fills has chosen a
// region. None of these settings changes the scan geometry on its own.
#[derive(Clone, Copy, PartialEq)]
struct Flow {
    print: f64,
    first: f64,
    compensate: bool,
    wipe: crate::travel::Wipe,
}

impl Flow {
    fn from_profile(rates: &Deposition) -> Self {
        Self {
            print: rates.flow,
            first: rates.first_flow,
            compensate: rates.small_area.enabled,
            wipe: rates.wipe,
        }
    }
}

fn index(role: Role) -> usize {
    match role {
        Role::Sparse => 3,
        Role::Solid => 4,
        Role::Top => 5,
        Role::Bottom => 6,
        _ => unreachable!("Only model infill has a local rate"),
    }
}

// Sparse options must never subdivide a solid face or vice versa.
fn applies(key: &str, role: Role) -> bool {
    if key.ends_with("_filament_id") {
        return role
            .material_index(false)
            .is_some_and(|i| LayerRange::MATERIAL_OPTIONS[i] == key);
    }
    if InfillVolume::shell_key(key)
        || LayerRange::HOLE_OPTIONS.contains(&key)
        || LayerRange::PAINT_OPTIONS.contains(&key)
    {
        return false;
    }
    match key {
        "extra_solid_infills"
        | "minimum_sparse_infill_area"
        | "infill_combination"
        | "infill_combination_max_layer_height" => return false,
        k if k.starts_with("zaa_") => {
            return matches!(
                role,
                Role::Top | Role::Bottom | Role::Solid | Role::Sparse | Role::Ironing
            );
        }
        "align_infill_direction_to_model" => return true,
        "center_of_surface_pattern" => return role != Role::Ironing,
        "solid_infill_rotate_template" => return role != Role::Sparse,
        _ => {}
    }
    if InfillVolume::shared_flow(key) || InfillVolume::wipe_speed(key) {
        return true;
    }
    if key == "small_area_infill_flow_compensation" {
        return matches!(role, Role::Solid | Role::Top | Role::Bottom);
    }
    if InfillVolume::bridge_key(key) {
        return match key {
            "bridge_speed" | "bridge_flow" | "bridge_line_width" | "relative_bridge_angle" => {
                matches!(role, Role::Bridge | Role::InternalBridge)
            }
            "bridge_density" | "bridge_angle" => role == Role::Bridge,
            "internal_bridge_angle" | "internal_bridge_speed" | "internal_bridge_flow" => {
                role == Role::InternalBridge
            }
            _ => false,
        };
    }
    if matches!(role, Role::Bridge | Role::InternalBridge) || InfillVolume::wall_key(key) {
        return false;
    }
    if key.starts_with("filament_ironing_") {
        return role == Role::Ironing;
    }
    if role == Role::Ironing {
        return key.starts_with("ironing_")
            || matches!(key, "top_layer_direction" | "solid_infill_direction");
    }
    if key.starts_with("ironing_") {
        return false;
    }
    if key == "solid_infill_direction" {
        return role != Role::Sparse;
    }
    let target = if key.starts_with("top_") {
        Role::Top
    } else if key.starts_with("bottom_") {
        Role::Bottom
    } else if key.starts_with("internal_solid_") {
        Role::Solid
    } else {
        Role::Sparse
    };
    target == role
}

#[derive(PartialEq)]
enum Selection {
    Paths,
    Measure,
    Combination,
}

pub(super) struct Part {
    pub(super) template: Option<f64>,
    pub(super) fallback: Option<f64>,
    pub(super) rate: Rate,
    pub(super) material: u8,
    filament: crate::surface::IroningValues,
    flow: Flow,
    order: usize,
    pub(super) process: Process,
    pub surface: Surface,
    pub area: Region,
}

// PrintApply creates the children of each modifier in reverse parent
// order. A fully covered parent can change identity without moving in
// the vector, so its slot is not a reliable indication of precedence.
fn parents<T>(parts: &[T], order: impl Fn(&T) -> usize) -> Vec<usize> {
    let mut ids: Vec<_> = (0..parts.len()).collect();
    ids.sort_unstable_by_key(|&i| std::cmp::Reverse(order(&parts[i])));
    ids
}

impl LocalFill {
    pub fn new(
        mesh: &Mesh,
        planes: &Planes,
        position: Point2,
        p: Process,
        motion: &crate::profile::Motion,
        rotations: &crate::rotation::Schedule,
    ) -> Result<Self, String> {
        let mut plan = Self {
            shell_ranges: mesh
                .layer_ranges()
                .iter()
                .any(|r| r.options.keys().any(|k| InfillVolume::shell_key(k))),
            rotation: mesh.instance_z,
            max_flow: motion.max_flow,
            resonance: motion.rates.resonance,
            fan_threshold: (motion.cooling.enabled && motion.cooling.bridges)
                .then_some(motion.cooling.threshold),
            ..Self::default()
        };
        if mesh.infill_volumes().is_empty() {
            return Ok(plan);
        }
        plan.sparse.clone_from(&rotations.sparse);
        plan.solid.clone_from(&rotations.solid);
        let mut budget = 2_000_000;
        let slicing = Slicing {
            mode: SlicingMode::Regular,
            closing_radius: Some(0.),
            resolution: motion.dimensions.slicing.resolution,
        };
        // The shared perimeter pass takes its settings from the densest
        // compatible region. Include density-only masks in that decision
        // when modifiers can change reinforcement or counterbore bridging.
        let local_bridges = mesh.infill_volumes().iter().any(|v| {
            v.options.contains_key("counterbore_hole_bridging")
                || v.options.contains_key("extra_perimeters_on_overhangs")
                || v.options.keys().any(|k| k.starts_with("zaa_"))
        });
        for (index, volume) in mesh.infill_volumes().iter().enumerate() {
            // Evaluate each distinct expression once, indexed by object layer
            // even for a modifier starting partway through the model.
            for key in [
                "sparse_infill_rotate_template",
                "solid_infill_rotate_template",
            ] {
                if let Some(text) = volume.options.get(key)
                    && !plan.templates.contains_key(text)
                {
                    if (plan.templates.len() + 1).saturating_mul(planes.len()) > 4_000_000 {
                        return Err("Troppe sequenze locali per il numero di strati.".into());
                    }
                    let template = text.parse::<crate::rotation::Template>()?;
                    plan.templates
                        .insert(text.clone(), template.angles(planes, p)?);
                }
            }
            plan.has_seam_moves |= volume.options.contains_key("wipe_before_external_loop")
                || volume.options.contains_key("wipe_on_loops");
            plan.has_texture |= volume.options.keys().any(|k| k.starts_with("fuzzy_skin"));
            plan.has_bridge |= volume
                .options
                .keys()
                .any(|k| applies(k, Role::Bridge) || applies(k, Role::InternalBridge));
            plan.has_ironing |= volume.options.keys().any(|k| k.starts_with("ironing_"));
            plan.register_shells(index, volume)?;
            plan.has_minimum |= volume.options.contains_key("minimum_sparse_infill_area");
            if let Some(value) = volume.options.get("extra_solid_infills") {
                plan.insertions.insert(index, value.parse()?);
            }
            plan.has_solid |= volume
                .options
                .get("sparse_infill_density")
                .is_some_and(|v| v.trim_end_matches('%').parse::<u8>() == Ok(100));
            if let Some(settings) = volume.wall_settings(local_bridges)? {
                plan.walls.settings.insert(index, settings);
            }
            plan.options.push(volume.options.clone());
            planes.visit_mask(&volume.faces, position, &mut budget, 0, |i, layer| {
                let geometry = slicing.material(&layer.contours)?;
                if !geometry.0.is_empty() {
                    std::rc::Rc::get_mut(&mut plan.masks)
                        .unwrap()
                        .entry(i)
                        .or_default()
                        .push((index, geometry));
                }
                Ok(())
            })?;
        }
        Ok(plan)
    }

    // A pattern, mode and density can come from three different masks.
    // Collect potential fields without doing boolean operations a second time.
    pub fn requirements(
        &self,
        profiles: impl Iterator<Item = (Process, Surface)>,
        nozzle: f64,
    ) -> Result<(std::collections::BTreeSet<DensityMode>, bool), String> {
        let mut modes = std::collections::BTreeSet::new();
        let mut lightning = false;
        let mut periodic = false;
        let mut sparse = false;
        for (p, s) in profiles {
            let active = (1..100).contains(&p.density);
            sparse |= active;
            if active || !self.masks.is_empty() {
                lightning |= p.pattern == Infill::Lightning;
                periodic |= p.pattern.supports_adaptive_density();
                if p.pattern.supports_adaptive_density() || !self.masks.is_empty() {
                    modes.insert(s.adaptive.mode);
                }
            }
        }
        let mut p = Process::default();
        let mut s = Surface::default();
        for options in &self.options {
            for key in [
                "sparse_infill_pattern",
                "adaptive_infill_mode",
                "sparse_infill_density",
            ] {
                if let Some(value) = options.get(key) {
                    crate::options::set_infill(&mut p, &mut s, nozzle, key, value)?;
                    match key {
                        "adaptive_infill_mode" => {
                            modes.insert(s.adaptive.mode);
                        }
                        "sparse_infill_density" => sparse |= (1..100).contains(&p.density),
                        _ => {
                            lightning |= p.pattern == Infill::Lightning;
                            periodic |= p.pattern.supports_adaptive_density();
                        }
                    }
                }
            }
        }
        modes.remove(&DensityMode::Disabled);
        if !periodic || !sparse {
            modes.clear();
        }
        Ok((modes, lightning && sparse))
    }

    pub fn select(
        &mut self,
        key: usize,
        base: &Deposition,
        directions: crate::rotation::Directions,
        other_ratios: bool,
        loops: u8,
    ) {
        self.directions = directions;
        self.walls.loops = loops;
        if self.base.as_ref().is_none_or(|(id, _)| *id != key) {
            self.base = Some((key, base.clone()));
        }
        self.other_ratios = other_ratios;
    }

    pub(super) fn local_density(&self, layer: usize) -> bool {
        self.masks.get(&layer).is_some_and(|masks| {
            masks
                .iter()
                .any(|(id, _)| self.options[*id].contains_key("sparse_infill_density"))
        })
    }

    pub(super) fn redirects_rows(&self, layer: usize) -> bool {
        self.masks.get(&layer).is_some_and(|masks| {
            masks.iter().any(|(id, _)| {
                let opts = &self.options[*id];
                opts.contains_key("sparse_infill_rotate_template")
                    || opts.contains_key("infill_direction")
                    || self.rotation != 0. && opts.contains_key("align_infill_direction_to_model")
            })
        })
    }

    pub(super) fn rate_id(&self, role: Role) -> u16 {
        if matches!(
            role,
            Role::OuterWall | Role::InnerWall | Role::Overhang | Role::Gap
        ) {
            return self.walls.rate;
        }
        if let Some((target, id)) = self.active
            && target == role
        {
            return id;
        }
        if matches!(role, Role::Bridge | Role::InternalBridge) {
            return self.walls.rate;
        }
        0
    }

    // Keep the owning region's flow and the effective surface on the
    // moves even when the path planner defers or reorders a stroke.
    pub(super) fn start(&mut self, role: Role, part: &Part) -> Result<(), String> {
        let mut profile = self.base.as_ref().unwrap().1.clone();
        if let Some(i) = role.material_index(false) {
            profile.materials[i] = part.material;
        }
        profile.surface.contour = part.surface.contour;
        profile.wipe = part.flow.wipe;
        profile.flow = part.flow.print;
        profile.first_flow = part.flow.first;
        profile.small_area.enabled = part.flow.compensate;
        if matches!(role, Role::Bridge | Role::InternalBridge | Role::Ironing) {
            profile.surface = part.surface;
        } else {
            let i = index(role);
            profile.speed[i] = part.rate.speed;
            profile.ratios[i] = part.rate.flow;
            if profile.small_area.enabled && role.is_solid() {
                profile.surface.internal = part.surface.internal;
                profile.surface.top.pattern = part.surface.top.pattern;
                profile.surface.bottom.pattern = part.surface.bottom.pattern;
            }
        }
        let id = self.profile_id(&profile)?;
        self.resume(role, id);
        Ok(())
    }

    pub(super) fn resume(&mut self, role: Role, id: u16) {
        self.active = Some((role, id));
    }

    pub(super) fn end(&mut self) {
        self.active = None;
    }

    pub(super) fn partition(
        &self,
        band: &Band,
        area: &Region,
        p: Process,
        s: Surface,
        role: Role,
    ) -> Result<Option<Vec<Part>>, String> {
        self.partition_for(band, area, p, s, role, Selection::Paths)
    }

    // Combination is decided before grouping paths. Its settings must
    // not split a normal pass (including an incomplete group).
    pub(super) fn combination_parts(
        &self,
        band: &Band,
        area: &Region,
        p: Process,
        s: Surface,
        role: Role,
    ) -> Result<Option<Vec<Part>>, String> {
        self.partition_for(band, area, p, s, role, Selection::Combination)
    }

    fn partition_for(
        &self,
        band: &Band,
        area: &Region,
        p: Process,
        s: Surface,
        role: Role,
        selection: Selection,
    ) -> Result<Option<Vec<Part>>, String> {
        let affects = |key: &str| {
            applies(key, role)
                || match selection {
                    Selection::Paths => false,
                    Selection::Measure => key == "minimum_sparse_infill_area",
                    Selection::Combination => matches!(
                        key,
                        "infill_combination"
                            | "infill_combination_max_layer_height"
                            | "sparse_infill_density"
                            | "internal_solid_infill_line_width"
                    ),
                }
        };
        let grouping = selection == Selection::Combination;
        let masks = match self.masks.get(&band.index) {
            Some(masks) => masks.as_slice(),
            None if grouping => &[],
            None => return Ok(None),
        };
        let nozzle = band.section.options.nozzle;
        let (_, base) = self
            .base
            .as_ref()
            .ok_or("Profilo del modificatore non inizializzato.")?;
        let bridge = matches!(role, Role::Bridge | Role::InternalBridge);
        if bridge && !self.has_bridge {
            return Ok(None);
        }
        let initial_flow = Flow::from_profile(base);
        let initial = if bridge {
            // Bridge rates (including percentage speeds) are stored in the
            // surface itself. No additional infill multiplier is needed.
            Rate {
                speed: 0.,
                flow: 1.,
            }
        } else if role == Role::Ironing {
            Rate {
                speed: s.speed,
                flow: s.flow,
            }
        } else {
            let i = index(role);
            Rate {
                speed: base.speed[i],
                flow: base.ratios[i],
            }
        };
        let initial_template = if role == Role::Sparse {
            &self.sparse
        } else {
            &self.solid
        };
        let original = |area| {
            let a = self.directions;
            let mut process = p;
            let mut surface = s;
            let filament = if role == Role::Ironing {
                base.ironing_process.exchange(&mut surface)
            } else {
                Default::default()
            };
            process.angle = a.sparse;
            surface.solid_angle = a.solid;
            surface.top_angle = a.top;
            surface.bottom_angle = a.bottom;
            surface.angle = a.iron;
            surface.external.angle = a.external;
            surface.bridge.angle = a.internal;
            Part {
                rate: initial,
                material: role.material_index(false).map_or(0, |i| base.materials[i]),
                filament,
                flow: initial_flow,
                order: 0,
                process,
                surface,
                area,
                template: initial_template.get(band.index).copied(),
                fallback: None,
            }
        };
        let mut parts = Vec::<Part>::new();
        let mut next_order = 0;
        // Like PrintApply, each new volume may intersect both the original
        // parent and earlier modifiers. Inherit all non-overridden options.
        for (id, mask) in masks {
            let opts = &self.options[*id];
            if !opts.keys().any(|k| affects(k)) || !area.intersects(mask) {
                continue;
            }
            if parts.is_empty() {
                parts.push(original(area.clone()));
            }

            for index in parents(&parts, |part| part.order) {
                let parent = &mut parts[index];
                let (mut process, mut surface) = (parent.process, parent.surface);
                let mut template = parent.template;
                let mut rate = parent.rate;
                let mut material = parent.material;
                let mut filament = parent.filament;
                let mut flow = parent.flow;
                for (key, value) in opts {
                    if !affects(key) {
                        continue;
                    }
                    if key.ends_with("_filament_id") {
                        let id = LayerRange::material(key, value)?;
                        if id != 0 {
                            material = id;
                        }
                        continue;
                    }
                    if key.starts_with("filament_ironing_") {
                        filament.set(key, value)?;
                        continue;
                    }
                    if value == "nil" {
                        continue;
                    }
                    if key.ends_with("_rotate_template") {
                        template = self.templates[value].get(band.index).copied();
                    } else if InfillVolume::wipe_speed(key) {
                        let mut rates = base.clone();
                        rates.wipe = flow.wipe;
                        rates.set(key, value)?;
                        flow.wipe = rates.wipe;
                    } else if InfillVolume::shared_flow(key)
                        || key == "small_area_infill_flow_compensation"
                    {
                        let mut rates = base.clone();
                        rates.set(key, value)?;
                        match key.as_str() {
                            "print_flow_ratio" => flow.print = rates.flow,
                            "first_layer_flow_ratio" => flow.first = rates.first_flow,
                            _ => flow.compensate = rates.small_area.enabled,
                        }
                    } else if (bridge || role == Role::Ironing)
                        && LayerRange::MOTION_OPTIONS.contains(&key.as_str())
                    {
                        let mut rates = base.clone();
                        rates.surface = surface;
                        rates.set(key, value)?;
                        surface = rates.surface;
                    } else if LayerRange::MOTION_OPTIONS.contains(&key.as_str()) {
                        let v = value
                            .parse::<f64>()
                            .map_err(|_| format!("Valore locale non valido per {key}"))?;
                        if key.ends_with("_speed") {
                            rate.speed = v;
                        } else if self.other_ratios || matches!(role, Role::Top | Role::Bottom) {
                            rate.flow = v;
                        }
                    } else if LayerRange::SURFACE_OPTIONS.contains(&key.as_str()) {
                        surface.set_face(key, value)?;
                    } else {
                        crate::options::set_infill(&mut process, &mut surface, nozzle, key, value)?;
                    }
                }
                if bridge {
                    surface.bridge.validate(nozzle)?;
                    if role == Role::InternalBridge
                        && surface.bridge.speed.value == 0.
                        && self.max_flow == 0.
                    {
                        return Err("Per i ponti interni automatici del volume serve una portata massima positiva.".into());
                    }
                }
                if template == parent.template
                    && process == parent.process
                    && surface == parent.surface
                    && material == parent.material
                    && filament == parent.filament
                    && rate == parent.rate
                    && flow == parent.flow
                {
                    continue;
                }
                let mut inside = parent.area.intersection(mask);
                if role == Role::Solid {
                    super::discard_roundoff(&mut inside);
                }
                if inside.0.is_empty() {
                    continue;
                }
                surface.validate()?;
                let width = match role {
                    Role::Sparse => surface.sparse_width,
                    Role::Top => surface.top_width,
                    Role::Solid => surface.internal_width,
                    _ => None,
                };
                if width.is_some_and(|w| {
                    !crate::walls::WallSettings::line_width_range(nozzle).contains(&w)
                        || w + 1e-6 < band.thickness
                }) {
                    return Err(format!(
                        "Strato {}: larghezza di riempimento locale non valida.",
                        band.index + 1
                    ));
                }
                next_order += 1;
                let child = Part {
                    material,
                    filament,
                    template,
                    fallback: None,
                    rate,
                    flow,
                    order: next_order,
                    process,
                    surface,
                    area: inside,
                };
                let mut outside = parent.area.difference(mask);
                if role == Role::Solid {
                    super::discard_roundoff(&mut outside);
                }
                if outside.0.is_empty() {
                    // A fully covered bridge needs no Boolean clipping.
                    // Preserve anchor coordinates at sub-micron precision.
                    if bridge {
                        parent.material = child.material;
                        parent.template = child.template;
                        parent.surface = child.surface;
                        parent.flow = child.flow;
                        parent.order = child.order;
                    } else {
                        *parent = child;
                    }
                } else {
                    parent.area = outside;
                    if parts.len() >= 256 {
                        return Err("Troppe regioni di riempimento sovrapposte.".into());
                    }
                    parts.push(child);
                }
            }
        }
        if parts.is_empty() {
            if !grouping {
                return Ok(None);
            }
            parts.push(original(area.clone()));
        }
        // Resolve pattern-specific options only after all overlays. A later
        // volume can switch to a pattern that uses an earlier override.
        if role == Role::Sparse {
            for part in &mut parts {
                let pattern = part.process.pattern;
                let surface = &mut part.surface;
                if !pattern.supports_smoothing(surface.multiline) {
                    surface.smooth_factor = s.smooth_factor;
                }
                if pattern != Infill::Honeycomb3D {
                    surface.infill_complete_top = s.infill_complete_top;
                }
                if pattern != Infill::LockedZag {
                    surface.zag.skin = s.zag.skin;
                    surface.zag.skeleton = s.zag.skeleton;
                    surface.zag.skin_depth = s.zag.skin_depth;
                    surface.zag.lock_depth = s.zag.lock_depth;
                } else if [surface.zag.skin, surface.zag.skeleton].iter().any(|rows| {
                    let w = rows.line_width(nozzle);
                    !crate::walls::WallSettings::line_width_range(nozzle).contains(&w)
                        || w + 1e-6 < band.thickness
                }) {
                    return Err(format!(
                        "Strato {}: larghezza locale di Locked Zag incompatibile con lo strato o l’ugello.",
                        band.index + 1
                    ));
                }
            }
        }
        let mut reference = original(Region::empty());
        for part in parts.iter_mut().chain(std::iter::once(&mut reference)) {
            // Resolve rotation on the layer printing the group. A varying
            // angle must not break vertical continuity.
            if grouping {
                part.template = None;
            }
            part.resolve(role, self.rotation);
        }
        let unchanged = |part: &Part| {
            part.surface.contour == reference.surface.contour
                && part.same_layout(&reference)
                && part.rate == initial
                && part.flow == initial_flow
        };
        if !grouping && parts.iter().all(unchanged) {
            return Ok(None);
        }
        // Restore continuity across touching regions with the same effective
        // profile, including a later modifier resetting an earlier one.
        let mut merged = Vec::<Part>::new();
        for part in parts {
            if let Some(other) = merged.iter_mut().find(|other| {
                other.same_layout(&part)
                    && other.rate.speed == part.rate.speed
                    // Fill.cpp includes the role multiplier in the grouping
                    // key only for sparse infill. Solids use the owner's.
                    && (role != Role::Sparse || other.rate.flow == part.rate.flow)
            }) {
                // Flow-only modifiers share the paths of the earliest
                // compatible region, independent of clipping order.
                if part.order < other.order {
                    other.surface.contour = part.surface.contour;
                    other.flow = part.flow;
                    other.rate = part.rate;
                    other.order = part.order;
                }
                other.area = other.area.union(&part.area);
            } else {
                merged.push(part);
            }
        }
        if let [only] = merged.as_mut_slice() {
            if !grouping && unchanged(only) {
                return Ok(None);
            }
            only.area = area.clone();
        }
        Ok(Some(merged))
    }

    // Only the density affects the solid/sparse distinction. Transfer 100%
    // patches to the regular solid pass before wall overlap is applied.
    pub(super) fn split_solids(
        &self,
        band: &Band,
        fill: &Region,
        p: Process,
        s: Surface,
    ) -> Result<(Process, Option<Region>), String> {
        // Ordinary sparse-only modifiers need just one partition, after
        // applying the perimeter overlap and reserving internal bridges.
        if (1..100).contains(&p.density) && !self.has_solid {
            return Ok((p, None));
        }
        let Some(parts) = self.partition(band, fill, p, s, Role::Sparse)? else {
            return Ok((p, None));
        };
        let density = parts.iter().map(|part| part.process.density).min().unwrap();
        let process = Process { density, ..p };
        if density == 100 {
            return Ok((process, None));
        }
        if !parts.iter().any(|part| part.process.density == 100) {
            return Ok((process, None));
        }
        // Keep the sparse side of the partition. Subtracting the solid
        // polygons a second time can leave a hairline along a curved
        // wall that grows into a false bridge when overlap is applied.
        let sparse = parts
            .into_iter()
            .filter(|part| part.process.density < 100)
            .map(|part| part.area)
            .reduce(|a, b| a.union(&b));
        Ok((process, sparse))
    }
}

#[derive(Default)]
pub(super) struct Layout {
    pub partitioned: bool,
    pub template: Option<f64>,
    pub zones: Vec<(crate::surface::Zag, Region)>,
}

impl Part {
    // Defer placement until every overlay has contributed. A fixed face
    // direction masks the template even when it came from a parent.
    fn resolve(&mut self, role: Role, rotation: f64) {
        let s = &mut self.surface;
        if role == Role::Sparse {
            let pattern = self.process.pattern;
            if !pattern.supports_adaptive_density() || s.adaptive.mode == DensityMode::Disabled {
                s.adaptive = Default::default();
            }
            if pattern != Infill::Gyroid || s.adaptive.mode != DensityMode::Disabled {
                s.gyroid_optimized = false;
            }
            if pattern != Infill::Lightning {
                s.lightning = Default::default();
            }
            if matches!(pattern, Infill::Lightning | Infill::Concentric) {
                s.separated_infills = false;
            }
        }
        if role == Role::Ironing {
            // Resolve after all masks so nil exposes the inherited process.
            self.filament.exchange(s);
            self.rate = Rate {
                speed: s.speed,
                flow: s.flow,
            };
        }
        let mut placement = crate::rotation::Schedule::default();
        placement.align(&mut self.process, s, rotation);
        if s.align_to_model {
            self.template = self.template.map(|a| a + rotation);
        }
        s.align_to_model = false;
        self.fallback = match role {
            Role::InternalBridge => placement.internal_fallback,
            Role::Bridge => placement.external_fallback,
            _ => None,
        };
        let explicit = match role {
            Role::Top | Role::Ironing => s.top_angle,
            Role::Bottom | Role::Bridge => s.bottom_angle,
            _ => None,
        };
        self.template = explicit.or(self.template);
        // Keep only the effective direction in the grouping key. Different
        // expressions can resolve to the same angle on this particular layer.
        if role == Role::Sparse {
            if let Some(angle) = self.template {
                self.process.angle = angle;
            }
        } else {
            self.process.angle = self
                .template
                .or(s.solid_angle)
                .unwrap_or(self.process.angle);
        }
        s.solid_angle = None;
        s.top_angle = None;
        s.bottom_angle = None;
        if role != Role::Ironing {
            s.angle = 0.;
        }
        if role == Role::Ironing && s.fixed {
            self.template = None;
            self.process.angle = 0.;
        }
        if !matches!(role, Role::Bridge | Role::InternalBridge) {
            s.bridge.angle = 0.;
            s.external.angle = 0.;
        }
    }

    fn same_layout(&self, other: &Self) -> bool {
        self.process == other.process
            && self.material == other.material
            // ContourZ runs on the owner of the grouped fill. A local
            // slope or height setting alone must not cut the raster.
            && self.surface == Surface { contour: self.surface.contour, ..other.surface }
            && self.template == other.template
            && self.fallback == other.fallback
    }

    // Locked Zag constructs a common skin before applying separate row
    // densities and extrusion widths (Fill.cpp, group_fills).
    fn absorb_zones(&mut self, rest: &mut Vec<Part>) -> Layout {
        let mut layout = Layout::default();
        if self.process.pattern == Infill::LockedZag {
            let mut i = 0;
            while i < rest.len() {
                let other = &rest[i];
                let mut surface = other.surface;
                surface.zag.skin = self.surface.zag.skin;
                surface.zag.skeleton = self.surface.zag.skeleton;
                if self.process == other.process
                    && self.template == other.template
                    && self.material == other.material
                    && self.rate == other.rate
                    && self.surface == surface
                {
                    if layout.zones.is_empty() {
                        layout.zones.push((self.surface.zag, self.area.clone()));
                    }
                    let other = rest.remove(i);
                    if other.order < self.order {
                        self.flow = other.flow;
                        self.order = other.order;
                    }
                    self.area = self.area.union(&other.area);
                    layout.zones.push((other.surface.zag, other.area));
                } else {
                    i += 1;
                }
            }
        }
        layout
    }
}

impl Paths {
    pub(super) fn local_pass(
        &mut self,
        band: &Band,
        p: Process,
        area: &Region,
        depth: combine::Depth,
        pass: super::SparsePass,
    ) -> Result<(), String> {
        let saved = self.surface;
        if let Some(mut parts) = self
            .local_fill
            .partition(band, area, p, saved, Role::Sparse)?
        {
            let pitch = self.sparse_pitch;
            let mut first = true;
            parts.reverse();
            while let Some(mut part) = parts.pop() {
                let mut layout = part.absorb_zones(&mut parts);
                layout.template = part.template;
                layout.partitioned = !first || !parts.is_empty();
                first = false;
                if !(1..100).contains(&part.process.density) {
                    continue;
                }
                self.surface = part.surface;
                self.frames.separate(part.surface.separated_infills);
                self.smoothing.set_factor(part.surface.smooth_factor);
                self.local_fill.start(Role::Sparse, &part)?;
                self.sparse_pitch = if self.surface.sparse_width == saved.sparse_width {
                    pitch
                } else {
                    crate::job::bead_pitch(
                        self.surface.sparse_width.unwrap_or(self.nominal),
                        self.layer_height,
                    )
                };
                self.sparse_pass(
                    band,
                    part.process,
                    if layout.partitioned { &part.area } else { area },
                    depth,
                    pass,
                    layout,
                )?;
                self.local_fill.end();
            }
            self.sparse_pitch = pitch;
            self.surface = saved;
            self.frames.separate(saved.separated_infills);
            self.smoothing.set_factor(saved.smooth_factor);
        } else if (1..100).contains(&p.density) {
            let template = self.rotations.sparse.get(band.index).copied();
            self.sparse_pass(
                band,
                p,
                area,
                depth,
                pass,
                Layout {
                    template,
                    ..Default::default()
                },
            )?;
        }
        Ok(())
    }
}
