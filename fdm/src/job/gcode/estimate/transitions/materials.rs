//! Offline material planning. Keep a multi-slot assignment separate from
//! the geometry job's single drive, flow model and G-code output.
mod change;
mod grouping;
mod mixing;
mod order;
mod priming;
mod prism;
use super::{Config, Details, Estimate, field, number};
use crate::{
    bed::Bed,
    job::{Job, Role},
    slice::Volume,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const FEATURES: [&str; 6] = crate::mesh::LayerRange::MATERIAL_OPTIONS;
const SELECTORS: [&str; 8] = [
    FEATURES[0],
    FEATURES[1],
    FEATURES[2],
    FEATURES[3],
    FEATURES[4],
    FEATURES[5],
    "support_filament",
    "support_interface_filament",
];

fn material_bed(profile: &Value, job: Option<&Job>) -> Result<(Bed, Volume), String> {
    let mut volume = job.map_or(
        Volume {
            x: 200.,
            y: 200.,
            z: 100.,
        },
        |j| j.build_volume,
    );
    let mut bed = Bed::default();
    if let Some(value) = profile.get("printable_area") {
        let belt = profile.get("belt_printer").map_or_else(
            || job.is_some_and(|j| j.motion.belt.enabled),
            crate::belt::enabled,
        );
        bed.set("printable_area", value, &mut volume, belt)?;
    } else if let Some(job) = job {
        bed = job.motion.bed.clone();
    }
    Ok((bed, volume))
}

struct Plan {
    config: Config,
    mixer: mixing::Mixer,
    options: Details,
    slots: [usize; 8],
    exclude: bool,
}

impl Plan {
    fn parse(profile: &Value) -> Result<Self, String> {
        let config = Config::parse(profile)?;
        let mixer = mixing::Mixer::parse(&config, profile)?;
        let mut options = Details::default();
        for key in SELECTORS.into_iter().chain([
            "filament_map_mode",
            "enable_filament_dynamic_map",
            "group_algo_with_time",
            "first_layer_print_sequence",
            "first_layer_sequence_choice",
            "other_layers_print_sequence",
            "other_layers_print_sequence_nums",
            "other_layers_sequence_choice",
            "toolchange_ordering",
            "toolchange_cyclic_order",
            "toolchange_cyclic_first_layer",
            "manual_filament_change",
            "support_fast_purge_mode",
            "support_object_skip_flush",
            "flush_into_infill",
            "flush_into_objects",
            "flush_into_support",
            "support_interface_not_for_body",
        ]) {
            if let Some(value) = profile.get(key) {
                field(key).unwrap().set(&mut options, value)?;
            }
        }
        let mut slots = [0; 8];
        for (i, key) in SELECTORS.iter().enumerate() {
            let slot = (number(&options, key) as usize).saturating_sub(1);
            if config
                .filaments
                .get(slot)
                .is_none_or(|f| f.settings.get("filament_is_mixed") == "1" && !mixer.contains(slot))
            {
                return Err(format!(
                    "{key}: il filamento {} non è uno slot fisico disponibile.",
                    slot + 1
                ));
            }
            slots[i] = slot;
        }
        Ok(Self {
            config,
            mixer,
            options,
            slots,
            exclude: false,
        })
    }

    fn enabled(&self, key: &str) -> bool {
        self.options.get(key) == "1"
    }

    fn assigned(&self, job: &Job, layer: usize, path: &Path, inner: bool) -> Result<usize, String> {
        if let Some(slot) = path.paint {
            return Ok(slot);
        }
        let Some(index) = path.role.material_index(inner) else {
            return Ok(match path.role {
                Role::Support => self.slots[6],
                Role::SupportInterface | Role::SupportIroning => self.slots[7],
                _ => self.slots[0],
            });
        };
        let movement = &job.layers[layer].moves[path.start];
        let id = job.deposition.get(layer, movement).materials[index];
        if id == 0 {
            return Ok(self.slots[index]);
        }
        let slot = usize::from(id - 1);
        if self.config.filaments.get(slot).is_none_or(|f| {
            f.settings.get("filament_is_mixed") == "1" && !self.mixer.contains(slot)
        }) {
            return Err(format!(
                "Strato {}: {} richiede il filamento {id}, assente o senza ricetta nel piano materiali.",
                layer + 1,
                SELECTORS[index]
            ));
        }
        Ok(slot)
    }

    fn auto_support(&self, role: Role) -> bool {
        match role {
            Role::Support => self.options.get("support_filament") == "0",
            Role::SupportInterface | Role::SupportIroning => {
                self.options.get("support_interface_filament") == "0"
            }
            _ => false,
        }
    }

    fn can_wipe(&self, slot: usize) -> bool {
        let f = &self.config.filaments[slot].settings;
        f.get("filament_soluble") != "1" && f.get("filament_is_support") != "1"
    }

    fn required_slots(
        &self,
        layer: &mut Layer,
        previous: usize,
        job: &Job,
        index: usize,
    ) -> Result<Vec<usize>, String> {
        // ToolOrdering.cpp collects perimeters and fills separately. A
        // collection that can be wiped in full does not force a tool change.
        let dedicated = self.enabled("flush_into_objects");
        let sparse = self.enabled("flush_into_infill");
        let mut required = [false; 2];
        let inner = layer.paths.iter().any(|p| p.role == Role::InnerWall);
        for p in &mut layer.paths {
            p.slot = self.assigned(job, index, p, inner)?;
            if p.bucket() == Some(Bucket::Model)
                && (p.paint.is_some()
                    || self.mixer.contains(p.slot)
                    || !(dedicated || (sparse && p.role == Role::Sparse))
                    || self.config.filaments[p.slot]
                        .settings
                        .get("filament_soluble")
                        == "1")
            {
                required[usize::from(p.fill())] = true;
            }
        }
        let mut ids = Vec::new();
        for p in &layer.paths {
            if self.auto_support(p.role)
                || (p.bucket() == Some(Bucket::Model) && !required[usize::from(p.fill())])
            {
                continue;
            }
            if !ids.contains(&p.slot) {
                ids.push(p.slot);
            }
        }
        if ids.is_empty() {
            ids.push(previous);
        }
        // A soluble or support-only slot cannot absorb the skipped paths.
        if !ids.iter().any(|&id| self.can_wipe(id))
            && let Some(p) = layer
                .paths
                .iter()
                .find(|p| p.bucket() == Some(Bucket::Model) && self.can_wipe(p.slot))
        {
            ids.push(p.slot);
        }
        Ok(ids)
    }

    fn allocate(
        &self,
        layer: &mut Layer,
        order: &[usize],
        from: usize,
        to: usize,
        needed: f64,
    ) -> (Vec<Value>, f64) {
        if needed <= 0. || !self.can_wipe(from) || !self.can_wipe(to) {
            return (Vec::new(), 0.);
        }
        let mut total = 0.;
        let mut assigned = Vec::new();
        let dedicated = self.enabled("flush_into_objects");
        let wall_slot = layer.wall_slot(self.slots[0]);
        let wall_first = order
            .iter()
            .position(|&i| i == wall_slot)
            .is_some_and(|wall| order[wall] != to && order[wall + 1..].contains(&to));
        let interface_fixed = !self.auto_support(Role::SupportInterface);
        let protect = self.enabled("support_interface_not_for_body")
            && interface_fixed
            && [from, to].contains(&self.slots[7]);
        // Never split a path or mark it twice. Automatic support is an
        // override for the whole body (or interface) of this instance.
        for bucket in [Bucket::Model, Bucket::Support, Bucket::Interface] {
            if total >= needed {
                break;
            }
            if bucket != Bucket::Model
                && (!self.enabled("flush_into_support") || (bucket == Bucket::Support && protect))
            {
                continue;
            }
            for p in &mut layer.paths {
                if p.paint.is_some()
                    || self.mixer.contains(p.slot)
                    || p.assigned.is_some()
                    || p.bucket() != Some(bucket)
                {
                    continue;
                }
                if bucket == Bucket::Model {
                    if !dedicated
                        && !(p.role == Role::Sparse
                            && self.enabled("flush_into_infill")
                            && (layer.infill_first || wall_first))
                    {
                        continue;
                    }
                    if self.config.filaments[p.slot]
                        .settings
                        .get("filament_soluble")
                        == "1"
                    {
                        continue;
                    }
                } else if !self.auto_support(p.role) {
                    continue;
                }
                p.assigned = Some(to);
                total += p.mm3;
                assigned.push(json!({"first_move":p.start,"role":p.role.label(),"mm3":p.mm3,"original":p.slot}));
                if bucket == Bucket::Model && total >= needed {
                    break;
                }
            }
        }
        (assigned, total)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Bucket {
    Model,
    Support,
    Interface,
}

struct Path {
    part: usize,
    paint: Option<usize>,
    start: usize,
    last: usize,
    slot: usize,
    assigned: Option<usize>,
    role: Role,
    mm3: f64,
}
impl Path {
    fn fill(&self) -> bool {
        self.role.is_solid() || matches!(self.role, Role::Sparse | Role::Ironing)
    }

    fn bucket(&self) -> Option<Bucket> {
        match self.role {
            Role::Support => Some(Bucket::Support),
            Role::SupportInterface => Some(Bucket::Interface),
            Role::Skirt
            | Role::Brim
            | Role::Travel
            | Role::Wipe
            | Role::SeamEntry
            | Role::SeamExit
            | Role::SupportIroning => None,
            _ => Some(Bucket::Model),
        }
    }
}

#[derive(Default)]
struct Layer {
    paths: Vec<Path>,
    infill_first: bool,
}

impl Layer {
    // When modifiers cover the entire contour, the first material comes
    // from the actual outer walls. Retain the base region on a split wall.
    fn wall_slot(&self, default: usize) -> usize {
        let mut walls = self
            .paths
            .iter()
            .filter(|p| p.role == Role::OuterWall && p.paint.is_none())
            .map(|p| p.slot);
        let first = walls.next().unwrap_or(default);
        if first != default && walls.any(|slot| slot == default) {
            default
        } else {
            first
        }
    }
}

impl Config {
    fn order_weights(&self, head: usize) -> Vec<Vec<f32>> {
        let fast = self.machine.get("prime_volume_mode") == "Fast";
        let use_matrix = self.machine.get("wipe_tower_type") == "type1"
            || (self.shared && self.machine.get("purge_in_prime_tower") == "1");
        let scale = self.purge.scale(head, fast);
        let prime = number(&self.machine, "prime_volume");
        let n = self.filaments.len();
        (0..n)
            .map(|i| {
                (0..n)
                    .map(|j| {
                        let v = if use_matrix {
                            self.purge.raw(head, i, j)
                        } else {
                            prime
                        };
                        // Keep each 20-slot solver sum finite even for very large profiles.
                        (v * scale).min(f32::MAX as f64 / 64.) as f32
                    })
                    .collect()
            })
            .collect()
    }
}

impl crate::profile::Motion {
    /// Bind one material plan before slicing so a modifier that explicitly
    /// repeats the chosen filament leaves no internal boundary. When a job
    /// must accept different plans later, keep its selectors unbound instead.
    pub fn bind_materials(&mut self, profile: &Value) -> Result<(), String> {
        let plan = Plan::parse(profile)?;
        self.details.region_materials = std::array::from_fn(|i| (plan.slots[i] + 1) as u8);
        Ok(())
    }
}

impl Estimate {
    /// Each layer lists distinct, zero-based T slots. Mixed slots require recipes.
    /// The caller supplies the initial adhesion order for the first layer.
    pub fn filament_order(profile: &Value, layers: &[Vec<usize>]) -> Result<Value, String> {
        let plan = Plan::parse(profile)?;
        plan.report(layers, &mut [], profile, None)
    }
}

impl Job {
    /// Calculate a separate material plan over actual sliced paths. Volumes
    /// are for the existing flow calibration; this does not reslice the part.
    pub fn material_plan(&self, profile: &Value) -> Result<Value, String> {
        let mut plan = Plan::parse(profile)?;
        plan.exclude = self
            .labels
            .first()
            .is_some_and(|labels| !labels.start.is_empty());
        let mut layers: Vec<Layer> = (0..self.layers.len()).map(|_| Layer::default()).collect();
        let area = self.motion.filament_area();
        let by_part = plan.mixer.per_part();
        let mut colors = BTreeMap::<usize, f64>::new();
        self.measure_paths(
            |_| {},
            |i, j, m, length| {
                let paths = &mut layers[i].paths;
                let mut add = |paint: Option<usize>, fraction: f64| {
                    if fraction <= 0. {
                        return;
                    }
                    let mm3 = length * area * fraction;
                    if let Some(id) = paint {
                        *colors.entry(id).or_default() += mm3;
                    }
                    if let Some(p) = paths.last_mut()
                        && !m.starts_path
                        && p.paint == paint
                        && p.role == m.role
                        && p.last + 1 == j
                        && self.layers[i].moves[p.last].local_rate == m.local_rate
                    {
                        p.mm3 += mm3;
                        p.last = j;
                    } else {
                        paths.push(Path {
                            part: if by_part { self.label_index(m.from) } else { 0 },
                            paint,
                            start: j,
                            last: j,
                            role: m.role,
                            slot: 0,
                            assigned: None,
                            mm3,
                        });
                    }
                };
                let spans = self.painted(i);
                let mut pos = 0.;
                for span in spans[spans.partition_point(|s| s.movement < j)..]
                    .iter()
                    .take_while(|s| s.movement == j)
                {
                    let [from, to] = span.range;
                    add(None, from - pos);
                    add(Some(usize::from(span.filament) - 1), to - from);
                    pos = to;
                }
                add(None, 1. - pos);
            },
        );
        for &id in colors.keys() {
            if plan.config.filaments.get(id).is_none_or(|f| {
                f.settings.get("filament_is_mixed") == "1" && !plan.mixer.contains(id)
            }) {
                return Err(format!(
                    "La pittura usa T{id}, assente o senza ricetta nel piano materiali."
                ));
            }
        }
        let mut used = Vec::with_capacity(layers.len());
        let mut previous = plan.slots[0];
        for (index, layer) in layers.iter_mut().enumerate() {
            layer.infill_first = layer
                .paths
                .iter()
                .find(|p| matches!(p.role, Role::InnerWall | Role::OuterWall | Role::Sparse))
                .is_some_and(|p| p.role == Role::Sparse);
            let mut ids = plan.required_slots(layer, previous, self, index)?;
            if used.is_empty() {
                let wall = layer.wall_slot(plan.slots[0]);
                ids.sort_unstable_by_key(|&id| (id != wall, id));
            }
            previous = *ids.last().unwrap();
            used.push(ids);
        }
        let mut result = plan.report(&used, &mut layers, profile, Some(self))?;
        if !colors.is_empty() {
            result["painted_mm3_by_slot"] = json!(colors);
        }
        Ok(result)
    }
}

impl Plan {
    fn report(
        &self,
        used: &[Vec<usize>],
        geometry: &mut [Layer],
        profile: &Value,
        job: Option<&Job>,
    ) -> Result<Value, String> {
        if used.is_empty() {
            return Err("Nessuno strato da pianificare.".into());
        }
        let c = &self.config;
        let schedule = self.mixer.schedule(used, geometry, job, profile)?;
        let used = schedule.as_ref().map_or(used, |s| &s.physical);
        let (mut orders, ignored) = c.ordered(&self.options, used, !geometry.is_empty())?;
        if let Some(s) = &schedule {
            for (layer, order) in s.layers.iter().zip(&mut orders) {
                layer.enforce(order);
            }
        }
        let grouping = self.grouping(
            profile,
            used,
            &orders,
            !geometry.is_empty(),
            schedule.is_some(),
        )?;
        let belt_job = job.filter(|j| j.motion.belt.enabled);
        let prism = belt_job.and_then(|j| prism::Prism::new(j, &orders, c));
        let sections = if belt_job.is_some() {
            vec![]
        } else {
            self.prime_sections(profile, job, &orders)?
        };
        let mut preview = change::Preview::new(self, profile, job, &orders)?;
        preview.prime(&sections)?;
        let mut loaded = BTreeMap::new();
        // The last priming section leaves the first model tool loaded.
        // Do not charge a second selection on layer zero.
        let first = orders[0][0];
        let initial = sections
            .first()
            .map_or_else(|| json!(first), |s| s["to"].clone());
        let mut active = if sections.is_empty() {
            None
        } else {
            loaded.insert(c.group(first), first);
            Some(first)
        };
        let mut layers = Vec::with_capacity(orders.len());
        let mut changes = 0;
        let mut diverted = 0.;
        let mut requested = 0.;
        let mut tower_total = 0.;
        let mut purge_total = 0.;
        let fast = c.machine.get("prime_volume_mode") == "Fast";
        let type1 = c.machine.get("wipe_tower_type") == "type1";
        let tower = belt_job.is_none() && c.machine.get("enable_prime_tower") == "1";
        let semm = c.shared && c.machine.get("purge_in_prime_tower") == "1";
        let mut model = 0.;
        for (i, order) in orders.iter().enumerate() {
            let capacity = prism
                .as_ref()
                .zip(belt_job)
                .map_or(0., |(p, j)| p.capacity(j, i));
            let mut free = capacity;
            let mut steps = Vec::new();
            for &to in order {
                if active == Some(to) {
                    continue;
                }
                let from = active.replace(to);
                let group = c.group(to);
                let resident = loaded.insert(group, to);
                let mut raw = 0.;
                if let Some(old) = resident
                    && old != to
                {
                    raw = c.purge.raw(group.0, old, to);
                }
                let dest = &c.filaments[to].settings;
                let scale = c.purge.scale(group.0, tower && type1 && fast);
                let demand = if let (Some(prism), Some(old)) = (&prism, from) {
                    prism.demand(c, old, to)
                } else {
                    raw * scale
                };
                let minimum = number(dest, "filament_minimal_purge_on_wipe_tower");
                let available = if prism.is_some() && from.is_some() {
                    demand
                } else if !tower || from.is_none() {
                    0.
                } else if type1 {
                    demand
                } else if semm {
                    (demand - minimum).max(0.)
                } else {
                    0.
                };
                let (paths, assigned) =
                    if let (Some(old), Some(layer)) = (from, geometry.get_mut(i)) {
                        self.allocate(layer, order, old, to, available)
                    } else {
                        (vec![], 0.)
                    };
                let credit = assigned.min(available);
                let remaining = (demand - credit).max(0.);
                let mut external = (remaining - 2.4 * number(dest, "grab_length")).max(0.);
                let normal_flush = external;
                let prime = if prism.is_some() {
                    let absorbed = remaining.min(free);
                    free -= absorbed;
                    external = remaining - absorbed;
                    absorbed
                } else if !tower || from.is_none() {
                    0.
                } else if type1 {
                    if external > 1e-6 {
                        external = external.max(100.);
                    }
                    let nozzle_change =
                        from.is_some_and(|p| c.group(p).0 == group.0 && c.group(p).1 != group.1);
                    if c.machine.get("prime_volume_mode") == "Saving" {
                        15.
                    } else if nozzle_change {
                        number(dest, "filament_prime_volume_nc")
                    } else {
                        number(dest, "filament_prime_volume")
                    }
                } else if semm {
                    external = 0.;
                    remaining.max(minimum)
                } else {
                    number(&c.machine, "prime_volume")
                };
                let layer = if from.is_none() { None } else { Some(i) };
                preview.push(
                    to,
                    layer,
                    if prism.is_some() || (tower && type1) {
                        external
                    } else {
                        normal_flush
                    },
                )?;
                requested += demand;
                diverted += credit;
                purge_total += external;
                tower_total += prime;
                changes += usize::from(from.is_some());
                // One Rust instance owns all model and support paths. The
                // firmware mask represents bit 0 as eight little-endian bytes.
                let label = if self.exclude && self.enabled("support_object_skip_flush") {
                    use base64::{Engine, engine::general_purpose::STANDARD};
                    Some(STANDARD.encode(1_u64.to_le_bytes()))
                } else {
                    None
                };
                steps.push(json!({"from":from,"to":to,"resident":resident,"requested_mm3":demand,
                    "redirectable_mm3":available,"credited_mm3":credit,"assigned_mm3":assigned,"paths":paths,
                    "tower_mm3":prime,"external_mm3":external,"object_mask":label,
                    "skip_change_script":from.is_none() && self.enabled("manual_filament_change")}));
            }
            let mut volumes = BTreeMap::<usize, f64>::new();
            if let Some(layer) = geometry.get(i) {
                let mut printable = order.iter().copied().filter(|&id| self.can_wipe(id));
                let first = printable.next().unwrap_or(order[0]);
                let last = printable.next_back().unwrap_or(first);
                for path in &layer.paths {
                    if let Some(parts) = schedule
                        .as_ref()
                        .and_then(|s| s.layers[i].portions(path.slot, path.part))
                    {
                        model += path.mm3;
                        for &(id, r) in parts {
                            *volumes.entry(id).or_default() += path.mm3 * r;
                        }
                        continue;
                    }
                    // Finish any unclaimed path whose preferred slot was
                    // omitted. Keep original IDs available in the credit log.
                    let fallback = if self.auto_support(path.role) {
                        first
                    } else if order.contains(&path.slot) {
                        path.slot
                    } else if path.fill() == layer.infill_first {
                        first
                    } else {
                        last
                    };
                    model += path.mm3;
                    *volumes
                        .entry(path.assigned.unwrap_or(fallback))
                        .or_default() += path.mm3;
                }
            }
            layers.push(
                json!({"layer":i,"order":order,"selections":steps,"model_mm3_by_slot":volumes}),
            );
            if prism.is_some() {
                layers[i]["prism_capacity_mm3"] = json!(capacity);
                layers[i]["prism_used_mm3"] = json!(capacity - free);
            }
        }
        if let Some(s) = &schedule {
            for (row, mix) in layers.iter_mut().zip(&s.layers) {
                row["mixtures"] = mix.report();
            }
        }
        let startup = json!({"initial_tool":initial,"has_single_extruder_multi_material_priming":!sections.is_empty(),
            "sections":sections,"total_changes":changes+sections.len().saturating_sub(1)});
        let mut report = json!({"change_scripts":preview.scripts,"travel_points_mm":preview.points,"startup":startup,"hardware":c.hardware.report,"layers":layers,"changes":changes,"requested_mm3":requested,"credited_mm3":diverted,
            "tower_mm3":tower_total,"external_mm3":purge_total,"model_mm3":model,
            "fast_purge_supported":self.enabled("support_fast_purge_mode"),
            "first_layer_sequence_choice":self.options.get("first_layer_sequence_choice"),
            "other_layers_sequence_choice":self.options.get("other_layers_sequence_choice"),
            "ignored_invalid_ranges":ignored});
        if let Some(prism) = prism {
            report["belt_purge_tower"] = prism.report(tower_total, purge_total);
        }
        if let Some(s) = schedule {
            report["mixing"] = s.info;
        }
        if let Some(grouping) = grouping {
            report["grouping"] = grouping;
        }
        Ok(report)
    }
}
