//! Single-extruder settings for the offline simulator. Keep unimplemented
//! profile keys intact on disk, but never execute macros from imported files.
use crate::{
    job::{Process, Role, Settings},
    options::set_option,
    surface::{
        BridgeFilter, Center, Counterbore, GapTarget, Ironing, Order, Pattern, Plane, Surface,
        VerticalShell,
    },
    travel::{PrintOrder, Retraction},
    walls::WallSettings,
};
use serde_json::{Map, Value};
mod assignments;
mod conflicts;
pub use conflicts::ConflictChoice;
pub(crate) mod details;
pub mod heads;
pub mod integrations;
mod legacy;
mod limits;
pub mod presets;
pub mod resin;
pub use details::Details;
pub use presets::{PresetLibrary, Tool};

pub const CATALOG: &str = include_str!("orca_options.tsv");

#[derive(Debug, Clone)]
pub struct Motion {
    pub belt: crate::belt::Belt,
    /// Initial STL geometry rotation in degrees. Applied by the importer only.
    pub preferred_orientation: f64,
    pub bed: crate::bed::Bed,
    pub probing: crate::bed::Probing,
    pub material: crate::material::Material,
    pub rates: crate::rates::Rates,
    pub cooling: crate::cooling::Cooling,
    pub temperature: crate::temperature::Temperature,
    pub small_area: crate::flow::SmallArea,
    pub pressure: crate::flow::Pressure,
    pub dynamics: crate::dynamics::Dynamics,
    pub vase: crate::vase::Vase,
    pub export: crate::job::gcode::Export,
    pub gcode: crate::job::gcode::Gcode,
    pub layer_changes: crate::job::gcode::LayerChanges,
    pub dimensions: crate::dimensions::Dimensions,
    pub adhesion: crate::adhesion::Adhesion,
    pub support: crate::support::Support,
    pub surface: Surface,
    pub extra_solid: crate::solid_layers::SolidLayers,
    pub rotations: crate::rotation::Templates,
    pub details: Details,
    pub color: crate::job::color::Settings,
    pub filament_vendor: std::sync::Arc<str>,
    pub filament_diameter: f64,
    pub max_flow: f64,
    pub volumetric: crate::rates::Volumetric,
    pub small_perimeter_speed: crate::scarf::Amount,
    pub heights: crate::slice::LayerHeights,
    pub first_height: Option<f64>,
    pub first_width: Option<f64>,
    pub print_order: PrintOrder,
    pub avoid_crossing: bool,
    pub max_detour: crate::scarf::Amount,
    pub retraction: Retraction,
    pub initial_travel: crate::scarf::Amount,
    pub travel_z: f64,
    pub travel: f64,
    pub first_speed: Option<f64>,
    pub first_infill: Option<f64>,
    pub first_flow: f64,
    pub flow: f64,
    pub other_ratios: bool,
    pub filament_flow: f64,
    // Outer, inner, gap, sparse, internal solid, top, bottom
    pub speed: [f64; 7],
    pub ratios: [f64; 7],
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            preferred_orientation: 0.,
            bed: Default::default(),
            probing: Default::default(),
            material: Default::default(),
            rates: Default::default(),
            cooling: Default::default(),
            temperature: Default::default(),
            small_area: Default::default(),
            belt: Default::default(),
            pressure: Default::default(),
            dynamics: Default::default(),
            vase: Default::default(),
            export: Default::default(),
            gcode: Default::default(),
            layer_changes: Default::default(),
            dimensions: Default::default(),
            adhesion: Default::default(),
            support: Default::default(),
            surface: Surface::default(),
            extra_solid: Default::default(),
            rotations: Default::default(),
            details: Details::default(),
            color: Default::default(),
            filament_vendor: "(Undefined)".into(),
            filament_diameter: 1.75,
            max_flow: 0.,
            volumetric: Default::default(),
            small_perimeter_speed: crate::scarf::Amount {
                value: 50.,
                percent: true,
            },
            heights: Default::default(),
            first_height: None,
            first_width: None,
            print_order: PrintOrder::Default,
            avoid_crossing: false,
            max_detour: crate::scarf::Amount {
                value: 0.,
                percent: false,
            },
            retraction: Retraction::default(),
            initial_travel: crate::scarf::Amount {
                value: 100.,
                percent: true,
            },
            travel_z: 10.,
            travel: 60.,
            first_speed: None,
            first_infill: None,
            first_flow: 1.,
            flow: 1.,
            other_ratios: false,
            filament_flow: 1.,
            speed: [20.; 7],
            ratios: [1.; 7],
        }
    }
}
impl Motion {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.filament_vendor.chars().any(char::is_control) {
            return Err("Carattere di controllo in filament_vendor.".into());
        }
        self.belt.validate()?;
        self.retraction.validate()?;
        self.cooling.validate()?;
        self.temperature.validate()?;
        self.probing.validate()?;
        self.rates.validate()?;
        if self.volumetric.coefficients.iter().any(|c| !c.is_finite()) {
            return Err("Coefficiente di portata non finito.".into());
        }
        if self.surface.bridge.speed.value == 0. && self.max_flow == 0. {
            return Err("Imposta una portata massima positiva per la velocità automatica dei ponti interni.".into());
        }
        self.material.validate()?;
        self.dynamics.validate()?;
        if self.layer_changes.resets_e() && !self.gcode.relative {
            return Err("G92 E0 al cambio strato richiede l’estrusione relativa.".into());
        }
        self.pressure.validate()?;
        self.vase.validate()?;
        if self.vase.enabled
            && (self.support.enabled
                || self.support.raft_layers > 0
                || self.support.enforce_layers > 0)
        {
            return Err("Modalità vaso incompatibile con supporti o raft.".into());
        }
        if !self.max_detour.value.is_finite() || self.max_detour.value < 0. {
            return Err("Deviazione massima non valida.".into());
        }
        if !(0.0..=5.0).contains(&self.gcode.exclude_tolerance) {
            return Err("exclude_object_tolerance deve essere compreso tra 0 e 5 mm.".into());
        }
        if !(-360.0..=360.0).contains(&self.preferred_orientation) {
            return Err("preferred_orientation deve essere compreso tra -360 e 360 gradi.".into());
        }
        if !self.gcode.extruder_offset.iter().all(|v| v.abs() <= 1000.) {
            return Err("extruder_offset fuori intervallo.".into());
        }
        self.dimensions.validate()?;
        self.adhesion.validate()?;
        self.heights.validate()?;
        self.color.validate()?;
        self.surface.validate()?;
        self.support.validate()?;
        if self.travel_z != 0. && !(0.01..=5000.).contains(&self.travel_z)
            || self.initial_travel.value < 1.
            || !self.gcode.z_offset.is_finite()
            || !(0.5..=crate::material::MAX_FEED_DIAMETER).contains(&self.filament_diameter)
            || !(0.0..=1000.).contains(&self.max_flow)
            || !(0.0..=5000.).contains(&self.small_perimeter_speed.value)
            || self
                .speed
                .iter()
                .copied()
                .chain([self.travel, self.initial_travel.resolve(self.travel)])
                .chain(self.first_speed)
                .chain(self.first_infill)
                .any(|s| !(0.01..=5000.).contains(&s))
            || self
                .ratios
                .iter()
                .copied()
                .chain([self.flow, self.first_flow, self.filament_flow])
                .any(|f| !(0.01..=5.).contains(&f))
        {
            return Err("Diametro, velocità o flusso non validi.".into());
        }
        Ok(())
    }
    pub(crate) fn rate(
        &self,
        movement: &crate::job::Move,
        layer: usize,
        height: f64,
        area: f64,
        scarf_speed: Option<crate::scarf::Amount>,
    ) -> (f64, f64) {
        let first = layer == 0;
        let ramp = |speed: f64| {
            let count = self.cooling.ramp_layers;
            let index = layer.saturating_sub(self.support.raft_layers as usize);
            if !self.cooling.enabled
                || index == 0
                || index >= count
                || (movement.role == Role::Skirt && self.adhesion.speed > 0.)
            {
                return speed;
            }
            let start = if matches!(
                movement.role,
                Role::InnerWall | Role::OuterWall | Role::Overhang
            ) {
                self.first_speed.unwrap_or(30.)
            } else {
                self.first_infill.unwrap_or(60.)
            };
            speed.min(start + (speed - start) * index as f64 / count as f64)
        };
        let index = match movement.role {
            Role::Brim
            | Role::Skirt
            | Role::Support
            | Role::SupportInterface
            | Role::SupportIroning
            | Role::Bridge
            | Role::Overhang
            | Role::InternalBridge
            | Role::Ironing => {
                let bridge = self.surface.bridge;
                let (ratio, mut speed) = match movement.role {
                    Role::Brim => (self.adhesion.flow, self.first_speed.unwrap_or(30.)),
                    Role::Skirt => (
                        1.,
                        if self.adhesion.speed > 0. {
                            self.adhesion.speed
                        } else if first {
                            self.first_infill.unwrap_or(60.)
                        } else {
                            self.support.speed
                        },
                    ),
                    Role::SupportIroning => (1., self.surface.speed),
                    Role::Support | Role::SupportInterface => {
                        let (ratio, speed) = if movement.role == Role::Support {
                            (self.support.flow, self.support.speed)
                        } else {
                            (self.support.interface_flow, self.support.interface_speed)
                        };
                        let speed = if movement.small_perimeter {
                            let small = self.support.small_speed;
                            if small.value == 0. {
                                0.5 * speed
                            } else {
                                small.resolve(speed)
                            }
                        } else {
                            speed
                        };
                        (
                            if self.other_ratios {
                                ratio * if first { self.first_flow } else { 1. }
                            } else {
                                1.
                            },
                            if first {
                                self.first_speed.unwrap_or(speed)
                            } else {
                                speed
                            },
                        )
                    }
                    Role::InternalBridge => (bridge.flow, bridge.speed.resolve(bridge.base_speed)),
                    Role::Ironing => (self.surface.flow / 100., self.surface.speed),
                    Role::Overhang if self.other_ratios => {
                        (self.surface.external.wall_flow, bridge.base_speed)
                    }
                    _ => (1., bridge.base_speed),
                };
                let flow = area * self.flow * self.filament_flow * ratio;
                if speed == 0. && movement.role == Role::InternalBridge {
                    speed = self.volumetric.limit(height, movement.width, self.max_flow) / flow;
                }
                speed = ramp(speed);
                if self.max_flow > 0. {
                    speed = speed.min(self.max_flow / flow);
                }
                return (flow / self.filament_area(), movement.limit_speed(speed));
            }
            Role::OuterWall | Role::SeamEntry | Role::SeamExit => 0,
            Role::InnerWall => 1,
            Role::Gap => 2,
            Role::Sparse => 3,
            Role::Solid => 4,
            Role::Top => 5,
            Role::Bottom => 6,
            Role::Travel | Role::Wipe => return (0., self.travel),
        };
        let mut speed = self.speed[index];
        // Small loop speed is an explicit override in Orca. It takes
        // precedence over the scarf cap but still respects flow limits.
        if movement.small_perimeter {
            speed = if self.small_perimeter_speed.value == 0. {
                self.speed[0] * 0.5
            } else {
                self.small_perimeter_speed.resolve(self.speed[0])
            };
        } else if let Some(cap) = scarf_speed {
            speed = speed.min(cap.resolve(speed));
        }
        let mut local_limit = f64::INFINITY;
        if movement.curled_speed == 0 && movement.bridge_edge && self.surface.external.slowdown {
            local_limit = self.surface.bridge.base_speed;
        }
        if movement.curled_speed == 0 && movement.overhang > 0 && self.surface.external.slowdown {
            let cap = self.surface.external.speeds[usize::from(movement.overhang - 1)]
                .resolve(self.speed[0]);
            if cap > 0. {
                local_limit = local_limit.min(cap);
            }
        }
        let ratio = if self.other_ratios || index >= 5 {
            self.ratios[index]
        } else {
            1.
        };
        if !self.rates.resonance || movement.role != Role::OuterWall {
            speed = speed.min(local_limit);
        }
        let mut flow = area * self.flow * self.filament_flow * ratio;
        if first {
            speed = if index >= 3 {
                self.first_infill.or(self.first_speed)
            } else {
                self.first_speed
            }
            .unwrap_or(speed);
            if self.other_ratios {
                flow *= self.first_flow;
            }
        }

        speed = ramp(speed);
        if self.max_flow > 0. {
            speed = speed.min(self.max_flow / flow);
        }
        if self.rates.resonance && movement.role == Role::OuterWall {
            if movement.partial_support && !first {
                let reference = if self.max_flow > 0. {
                    self.speed[0].min(self.max_flow / flow)
                } else {
                    self.speed[0]
                };
                local_limit = local_limit.min(reference);
            }
            speed = self.rates.outer(speed);
            if !first {
                speed = speed.min(local_limit);
            }
        }
        (flow / self.filament_area(), movement.limit_speed(speed))
    }
}

impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Profile")
            .field("keys", &self.0.keys().collect::<Vec<_>>())
            .finish()
    }
}
#[derive(Default, Clone)]
// Selection notices belong to the resolution step. The exported JSON
// already records the actual process ID and the printer's preference.
pub struct Profile(Map<String, Value>, Option<String>);
impl Profile {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let values = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text))
            .map_err(|e| e.to_string())?;
        Ok(Self::canonical(values))
    }
    fn canonical(mut values: Map<String, Value>) -> Self {
        legacy::migrate(&mut values);
        Self(values, None)
    }
    /// Analyse this material draft against an existing single-tool job
    /// without applying the draft to its geometry or export settings.
    pub fn material_plan(&self, job: &crate::job::Job) -> Result<Value, String> {
        job.material_plan(&Value::Object(self.0.clone()))
    }
    pub fn json(&self) -> String {
        serde_json::to_string_pretty(&self.0).unwrap()
    }
    pub fn value(&self, key: &str) -> Option<String> {
        self.0.get(key).map(|v| v.to_string())
    }
    /// Temporary notice from resolving implicit defaults. Never persisted in project JSON.
    pub fn selection_warning(&self) -> Option<&str> {
        self.1.as_deref()
    }
    fn invalidate_selection(&mut self, key: &str) {
        if matches!(
            key,
            "printer_settings_id"
                | "print_settings_id"
                | "default_print_profile"
                | "filament_settings_id"
                | "filament_ids"
                | "default_filament_profile"
        ) {
            self.1 = None;
        }
    }
    pub fn edit(&mut self, key: &str, json: &str) -> Result<(), String> {
        if json.trim().is_empty() {
            self.0.remove(legacy::current(key));
        } else {
            let v =
                serde_json::from_str(json).map_err(|e| format!("Valore JSON non valido: {e}"))?;
            if let Some((key, v)) = legacy::entry(key, v) {
                self.0.insert(key.to_owned(), v);
            }
        }
        self.invalidate_selection(key);
        Ok(())
    }
    pub fn put(&mut self, key: &str, v: &str) {
        if let Some((key, value)) = legacy::entry(key, Value::String(v.to_owned())) {
            self.invalidate_selection(key);
            self.0.insert(key.to_owned(), value);
        }
    }
    pub fn apply(
        &self,
        settings: &mut Settings,
        process: &mut Process,
        options: &mut WallSettings,
    ) -> Result<(Motion, Vec<String>), String> {
        let heads = self
            .0
            .keys()
            .any(|k| heads::supports(k))
            .then(|| self.head_plan(settings.volume))
            .transpose()?;
        let (projected, tool) = if let Some(h) = heads.as_ref().filter(|h| h.enabled) {
            (Some(self.project_primary(h.primary)?), None)
        } else if let Some((profile, tool)) = self.project_tool()? {
            (Some(profile), Some(tool))
        } else {
            (None, None)
        };
        let source = projected.as_ref().unwrap_or(self);
        let selected = source.select_variants()?;
        selected
            .as_ref()
            .unwrap_or(source)
            .apply_selected(settings, process, options, heads, tool)
    }

    fn apply_selected(
        &self,
        settings: &mut Settings,
        process: &mut Process,
        options: &mut WallSettings,
        heads: Option<heads::Plan>,
        tool: Option<Tool>,
    ) -> Result<(Motion, Vec<String>), String> {
        let (mut s, mut p, mut w) = (*settings, *process, *options);
        let mut motion = Motion::default();
        motion.details.tool = tool;
        let (mut mode, mut shared, mut nozzle) = ("shared", String::new(), String::new());
        let mut inactive = Vec::new();
        // Resolve the nozzle before interpreting percentages.
        let mut keys: Vec<_> = self.0.keys().collect();
        keys.sort_by_key(|k| match k.as_str() {
            "belt_printer" | "nozzle_diameter" | "support_type" | "thumbnails_format" => 0,
            "retraction_distances_when_cut" => 2,
            name if name.starts_with("filament_ironing_")
                || (name.starts_with("filament_") && Retraction::supports(name)) =>
            {
                2
            }
            _ => 1,
        });
        for key in keys {
            if integrations::supports(key)
                || heads::supports(key)
                || motion.dynamics.apply(key, &self.0[key])?
            {
                continue;
            }
            if resin::supports(key) || !supported(key) {
                inactive.push(key.clone());
                continue;
            }
            let mut value = &self.0[key];
            if crate::job::gcode::Export::supports(key) {
                motion.export.set(key, value)?;
                continue;
            }
            if matches!(key.as_str(), "pause_layers" | "custom_gcode_layers") {
                motion.layer_changes.schedule(key, value)?;
                continue;
            }
            if matches!(
                key.as_str(),
                "machine_pause_gcode"
                    | "template_custom_gcode"
                    | "before_layer_change_gcode"
                    | "layer_change_gcode"
            ) || crate::job::gcode::LayerChanges::is_role_key(key)
                || crate::job::gcode::LayerChanges::is_job_key(key)
            {
                // Some vendors wrap scalar machine and layer scripts in
                // a one-element array. Never concatenate multiple scripts.
                if (crate::job::gcode::LayerChanges::is_job_key(key)
                    || matches!(
                        key.as_str(),
                        "layer_change_gcode"
                            | "before_layer_change_gcode"
                            | "filament_change_extrusion_role_gcode"
                    ))
                    && let Some(array) = value.as_array()
                {
                    let [single] = array.as_slice() else {
                        if key == "filament_change_extrusion_role_gcode" {
                            return Err(format!("{key}: serve un solo estrusore."));
                        }
                        inactive.push(key.clone());
                        continue;
                    };
                    value = single;
                }
                // A script with unsupported syntax stays inactive as a whole.
                if !value
                    .as_str()
                    .is_some_and(|s| motion.layer_changes.set(key, s))
                {
                    inactive.push(key.clone());
                }
                continue;
            }
            if tool.is_some() && matches!(key.as_str(), "physical_extruder_map" | "filament_map") {
                continue;
            }
            if key == "physical_extruder_map" && heads.as_ref().is_some_and(|h| h.enabled) {
                // Already validated as logical-to-physical slots in the head plan.
                continue;
            }
            if let Some(item) = details::field(key) {
                item.set(&mut motion.details, value)?;
                continue;
            }
            if presets::supports(key) {
                continue;
            }
            if key == "head_wrap_detect_zone" {
                motion.bed.set_head_zone(value)?;
                continue;
            }
            if key == "extruder_printable_area" {
                // Clip only after the physical bed has been resolved.
                continue;
            }
            if matches!(
                key.as_str(),
                "printable_area" | "bed_exclude_area" | "wrapping_exclude_area"
            ) {
                motion
                    .bed
                    .set(key, value, &mut s.volume, motion.belt.enabled)?;
                continue;
            }
            if key == "small_area_infill_flow_compensation_model" {
                let text = match value {
                    Value::String(s) => s.clone(),
                    Value::Array(rows) => rows
                        .iter()
                        .map(|v| v.as_str().ok_or("Coppia lunghezza e fattore non valida."))
                        .collect::<Result<Vec<_>, _>>()?
                        .join("\n"),
                    _ => return Err(format!("Formato non valido per {key}")),
                };
                motion.small_area.model = text.parse()?;
                continue;
            }
            if let Some(array) = value.as_array() {
                if array.len() != 1 {
                    return Err(format!("{key}: serve un solo estrusore."));
                }
                value = &array[0];
            }
            let scalar = value.to_string();
            let v = value.as_str().unwrap_or(&scalar);
            // PrintConfig::handle_legacy. Preserve the spelling in the draft.
            let v = match (key.as_str(), v) {
                (
                    "sparse_infill_pattern"
                    | "top_surface_pattern"
                    | "bottom_surface_pattern"
                    | "internal_solid_infill_pattern"
                    | "ironing_pattern"
                    | "support_ironing_pattern",
                    "zig-zag",
                ) => "rectilinear",
                ("wall_direction", "auto") => "ccw",
                ("draft_shield", "limited") => "disabled",
                _ => v,
            };
            if Retraction::supports(key) {
                motion.retraction.set(key, v)?;
                continue;
            }
            let parse = || {
                v.parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| format!("{key}: valore non valido"))
            };
            if (key.starts_with("filament_ironing_")
                || key.starts_with("small_perimeter_")
                || key.starts_with("small_support_perimeter_")
                || key.starts_with("overhang_")
                || matches!(
                    key.as_str(),
                    "filament_adaptive_volumetric_speed"
                        | "internal_bridge_speed"
                        | "support_speed"
                        | "support_interface_speed"
                        | "enable_overhang_speed"
                        | "slowdown_for_curled_perimeters"
                ))
                && (v == "nil" || v == "null")
            {
                continue;
            }
            let invalid = || format!("Valore non valido per {key}: {v}");
            if crate::bed::Probing::KEYS.contains(&key.as_str()) {
                motion.probing.set(key, v)?;
                continue;
            }
            if crate::temperature::Temperature::supports(key) {
                motion.temperature.set(key, v)?;
                continue;
            }
            if crate::cooling::Cooling::KEYS.contains(&key.as_str()) {
                motion.cooling.set(key, v)?;
                continue;
            }
            let count = || {
                v.parse::<i32>()
                    .ok()
                    .and_then(|n| n.try_into().ok())
                    .ok_or_else(invalid)
            };
            match key.as_str() {
                "top_color_penetration_layers" => motion.color.top = count()?,
                "bottom_color_penetration_layers" => motion.color.bottom = count()?,
                "interlocking_beam_width" => motion.color.beam_width = parse()?,
                "interlocking_orientation" => motion.color.orientation = parse()?,
                "interlocking_beam_layer_count" => motion.color.layers = count()?,
                "interlocking_depth" => motion.color.cells = count()?,
                "interlocking_boundary_avoidance" => motion.color.avoid = count()?,
                "mmu_segmented_region_max_width" => motion.color.width = parse()?,
                "mmu_segmented_region_interlocking_depth" => motion.color.depth = parse()?,
                "belt_purge_tower_width" => motion.belt.purge_width = parse()?,
                "leading_brim_length" => motion.belt.leading_brim = parse()?,
                "extra_brim_width" => motion.belt.extra_brim = parse()?,
                "belt_support_floor_offset" => motion.belt.support_offset = parse()?,
                "brim_type" if motion.belt.enabled && v == "painted" => {
                    motion.adhesion.brim = crate::adhesion::Brim::Outer
                }
                "brim_type" if motion.belt.enabled && v == "leading_edge_only" => {
                    motion.adhesion.brim = crate::adhesion::Brim::Leading
                }
                "belt_slice_rotation" => {
                    use crate::belt::Axis;
                    motion.belt.axis = match v {
                        "none" => Axis::None,
                        "x" => Axis::X,
                        "y" => Axis::Y,
                        "z" => Axis::Z,
                        _ => return Err(invalid()),
                    }
                }
                "belt_slice_rotation_angle" => motion.belt.angle = parse()?,
                "belt_frame_tilt_angle" => motion.belt.tilt = parse()?,
                "gcode_remap_x" | "gcode_remap_y" | "gcode_remap_z" => {
                    let index = match key.as_str() {
                        "gcode_remap_x" => 0,
                        "gcode_remap_y" => 1,
                        _ => 2,
                    };
                    motion.belt.remap[index] = crate::belt::Remap::parse(v).ok_or_else(invalid)?;
                }
                "pressure_advance" => motion.pressure.value = parse()?,
                "adaptive_pressure_advance_bridges" => motion.pressure.bridges = parse()?,
                "adaptive_pressure_advance_model" => motion.pressure.model = v.parse()?,
                "enable_arc_fitting" => {
                    use crate::job::gcode::ArcFitting;
                    motion.gcode.arcs = match v.to_ascii_lowercase().as_str() {
                        "disabled" | "false" | "0" => ArcFitting::Disabled,
                        "enabled" | "true" | "1" => ArcFitting::Enabled,
                        "sparse_infill" => ArcFitting::Sparse,
                        _ => return Err(invalid()),
                    };
                    if motion.gcode.arcs == ArcFitting::Enabled
                        && !self.0.contains_key("resolution")
                    {
                        motion.dimensions.slicing.resolution = 0.01;
                    }
                }
                "preferred_orientation" => motion.preferred_orientation = parse()?,
                "extruder_offset" => {
                    let (x, y) = v.split_once('x').ok_or_else(invalid)?;
                    motion.gcode.extruder_offset = [
                        x.trim().parse().map_err(|_| invalid())?,
                        y.trim().parse().map_err(|_| invalid())?,
                    ];
                }
                "extruder_printable_height" => {
                    if !matches!(v, "nil" | "null") {
                        motion.bed.set_extruder_height(parse()?)?;
                    }
                }
                "exclude_object_tolerance" => motion.gcode.exclude_tolerance = parse()?,
                "z_offset" => motion.gcode.z_offset = parse()?,
                "spiral_starting_flow_ratio" => motion.vase.start = parse()?,
                "spiral_finishing_flow_ratio" => motion.vase.finish = parse()?,
                "spiral_mode_max_xy_smoothing" => {
                    motion.vase.distance = crate::scarf::Amount {
                        value: v
                            .strip_suffix('%')
                            .unwrap_or(v)
                            .parse()
                            .map_err(|_| invalid())?,
                        percent: v.ends_with('%'),
                    }
                }
                "filament_adaptive_volumetric_speed"
                | "small_area_infill_flow_compensation"
                | "enable_pressure_advance"
                | "adaptive_pressure_advance"
                | "adaptive_pressure_advance_overhangs"
                | "spiral_mode"
                | "spiral_mode_smooth"
                | "reduce_crossing_wall"
                | "high_precision_gcode"
                | "use_relative_e_distances"
                | "gcode_label_objects"
                | "exclude_object"
                | "gcode_add_line_number"
                | "gcode_comments"
                | "make_overhang_printable"
                | "hole_to_polyhole"
                | "belt_printer"
                | "enable_belt_purge_tower"
                | "belt_purge_tower_object"
                | "belt_printer_infinite_y"
                | "belt_frame_tilt_decouple"
                | "interlocking_beam"
                | "interface_shells"
                | "hole_to_polyhole_twisted" => {
                    let flag = match v {
                        "0" | "false" => false,
                        "1" | "true" => true,
                        _ => return Err(invalid()),
                    };
                    match key.as_str() {
                        "belt_printer" => motion.belt.enabled = flag,
                        "enable_belt_purge_tower" => motion.belt.purge = flag,
                        "belt_purge_tower_object" => motion.belt.purge_object = flag,
                        "belt_printer_infinite_y" => motion.belt.infinite_y = flag,
                        "belt_frame_tilt_decouple" => motion.belt.decouple = flag,
                        "interlocking_beam" => motion.color.beams = flag,
                        "interface_shells" => motion.color.shells = flag,
                        "filament_adaptive_volumetric_speed" => motion.volumetric.adaptive = flag,
                        "small_area_infill_flow_compensation" => motion.small_area.enabled = flag,
                        "enable_pressure_advance" => motion.pressure.enabled = flag,
                        "adaptive_pressure_advance" => motion.pressure.adaptive = flag,
                        "adaptive_pressure_advance_overhangs" => motion.pressure.within = flag,
                        "spiral_mode" => motion.vase.enabled = flag,
                        "spiral_mode_smooth" => motion.vase.smooth = flag,
                        "reduce_crossing_wall" => motion.avoid_crossing = flag,
                        "high_precision_gcode" => motion.gcode.high_precision = Some(flag),
                        "use_relative_e_distances" => motion.gcode.relative = flag,
                        "gcode_label_objects" => motion.gcode.label_objects = flag,
                        "exclude_object" => motion.gcode.exclude_object = flag,
                        "gcode_add_line_number" => motion.gcode.line_numbers = flag,
                        "gcode_comments" => motion.gcode.comments = flag,
                        "make_overhang_printable" => motion.dimensions.overhang.enabled = flag,
                        "hole_to_polyhole" => motion.dimensions.polyholes.enabled = flag,
                        _ => motion.dimensions.polyholes.twist = flag,
                    }
                }
                "hole_to_polyhole_max_edges" => {
                    motion.dimensions.polyholes.max_edges = v.parse().map_err(|_| invalid())?
                }
                "slicing_mode" => {
                    use crate::slicing::SlicingMode;
                    motion.dimensions.slicing.mode = match v {
                        "regular" => SlicingMode::Regular,
                        "even_odd" => SlicingMode::EvenOdd,
                        "close_holes" => SlicingMode::CloseHoles,
                        _ => return Err(invalid()),
                    };
                }
                "slice_closing_radius" => motion.dimensions.slicing.closing_radius = Some(parse()?),
                "make_overhang_printable_angle" => motion.dimensions.overhang.angle = parse()?,
                "make_overhang_printable_hole_size" => {
                    motion.dimensions.overhang.hole_area = parse()?
                }
                "resolution" => motion.dimensions.slicing.resolution = parse()?,
                "xy_contour_compensation" => motion.dimensions.contour = parse()?,
                "xy_hole_compensation" => motion.dimensions.hole = parse()?,
                "elefant_foot_compensation" => motion.dimensions.foot = parse()?,
                "elefant_foot_compensation_layers" => {
                    motion.dimensions.layers = v.parse().map_err(|_| invalid())?
                }
                "elefant_foot_layers_density" => {
                    motion.dimensions.density = v
                        .strip_suffix('%')
                        .unwrap_or(v)
                        .parse()
                        .map_err(|_| invalid())?
                }
                "brim_use_efc_outline" => {
                    motion.dimensions.follow_brim = match v {
                        "0" | "false" => false,
                        "1" | "true" => true,
                        _ => return Err(invalid()),
                    }
                }
                "brim_type"
                | "brim_width"
                | "brim_object_gap"
                | "brim_flow_ratio"
                | "brim_ears_max_angle"
                | "brim_ears_detection_length"
                | "brim_ears_outer_only"
                | "skirt_loops"
                | "skirt_height"
                | "skirt_distance"
                | "skirt_start_angle"
                | "min_skirt_length"
                | "skirt_speed"
                | "single_loop_draft_shield"
                | "draft_shield"
                | "skirt_type" => motion.adhesion.set(key, v)?,
                "build_plate_tilt_x"
                | "build_plate_tilt_y"
                | "small_support_perimeter_threshold"
                | "small_support_perimeter_speed"
                | "bridge_no_support"
                | "max_bridge_length"
                | "enforce_support_layers"
                | "enable_support"
                | "raft_layers"
                | "raft_expansion"
                | "raft_contact_distance"
                | "independent_support_layer_height"
                | "raft_first_layer_density"
                | "raft_first_layer_expansion" => motion.support.set(key, v)?,
                name if (name.starts_with("support_") || name.starts_with("tree_support_"))
                    && name != "support_line_width" =>
                {
                    motion.support.set(key, v)?
                }
                "dont_filter_internal_bridges" => {
                    motion.surface.bridge.filter = match v {
                        "disabled" => BridgeFilter::Standard,
                        "limited" => BridgeFilter::Limited,
                        "nofilter" => BridgeFilter::None,
                        _ => return Err(invalid()),
                    };
                }
                "enable_extra_bridge_layer" => {
                    (motion.surface.external.second, motion.surface.bridge.second) = match v {
                        "disabled" => (false, false),
                        "external_bridge_only" => (true, false),
                        "internal_bridge_only" => (false, true),
                        "apply_to_all" => (true, true),
                        _ => return Err(invalid()),
                    };
                }
                "bridge_speed" => motion.surface.bridge.base_speed = parse()?,
                "counterbore_hole_bridging" => {
                    motion.surface.external.counterbore = match v {
                        "none" => Counterbore::None,
                        "partiallybridge" => Counterbore::Partial,
                        "sacrificiallayer" => Counterbore::Sacrificial,
                        _ => return Err(invalid()),
                    }
                }
                "bridge_angle" => motion.surface.external.angle = parse()?,
                "bridge_density" => {
                    motion.surface.external.density = v
                        .strip_suffix('%')
                        .unwrap_or(v)
                        .parse()
                        .map_err(|_| invalid())?
                }
                "bridge_flow" => motion.surface.external.flow = parse()?,
                "overhang_flow_ratio" => motion.surface.external.wall_flow = parse()?,
                "overhang_1_4_speed" | "overhang_2_4_speed" | "overhang_3_4_speed"
                | "overhang_4_4_speed" => {
                    let i = match key.as_str() {
                        "overhang_1_4_speed" => 0,
                        "overhang_2_4_speed" => 1,
                        "overhang_3_4_speed" => 2,
                        _ => 3,
                    };
                    motion.surface.external.speeds[i] = crate::scarf::Amount {
                        value: v
                            .strip_suffix('%')
                            .unwrap_or(v)
                            .parse()
                            .map_err(|_| invalid())?,
                        percent: v.ends_with('%'),
                    };
                }
                "internal_bridge_speed"
                | "skin_infill_line_width"
                | "skeleton_infill_line_width"
                | "infill_anchor"
                | "infill_anchor_max"
                | "infill_combination_max_layer_height"
                | "hole_to_polyhole_threshold" => {
                    let amount = crate::scarf::Amount {
                        value: v
                            .strip_suffix('%')
                            .unwrap_or(v)
                            .parse()
                            .map_err(|_| invalid())?,
                        percent: v.ends_with('%'),
                    };
                    if key == "skin_infill_line_width" {
                        motion.surface.zag.skin.width = amount;
                    } else if key == "skeleton_infill_line_width" {
                        motion.surface.zag.skeleton.width = amount;
                    } else if key == "hole_to_polyhole_threshold" {
                        motion.dimensions.polyholes.threshold = amount;
                    } else if key == "infill_combination_max_layer_height" {
                        motion.surface.combine_height = amount;
                    } else if key == "infill_anchor" {
                        motion.surface.anchor = amount;
                    } else if key == "infill_anchor_max" {
                        motion.surface.anchor_max = amount;
                    } else {
                        motion.surface.bridge.speed = amount;
                    }
                }
                "lateral_lattice_angle_1" => motion.surface.lateral_lattice_angles[0] = parse()?,
                "lateral_lattice_angle_2" => motion.surface.lateral_lattice_angles[1] = parse()?,
                "infill_shift_step" => motion.surface.zag.shift = parse()?,
                "skin_infill_depth" => motion.surface.zag.skin_depth = parse()?,
                "infill_lock_depth" => motion.surface.zag.lock_depth = parse()?,
                "skin_infill_density" | "skeleton_infill_density" => {
                    let density = v
                        .strip_suffix('%')
                        .unwrap_or(v)
                        .parse()
                        .map_err(|_| invalid())?;
                    if key == "skin_infill_density" {
                        motion.surface.zag.skin.density = density;
                    } else {
                        motion.surface.zag.skeleton.density = density;
                    }
                }
                "adaptive_infill_mode" => {
                    use crate::surface::DensityMode::*;
                    motion.surface.adaptive.mode = match v {
                        "disabled" => Disabled,
                        "distance_warp" => DistanceWarp,
                        "smooth_blend" => SmoothBlend,
                        "stepped_shells" => SteppedShells,
                        "lobes" => Lobes,
                        "normal_z" => NormalZ,
                        "normal_y" => NormalY,
                        "normal_x" => NormalX,
                        _ => return Err(invalid()),
                    };
                }
                "adaptive_infill_gradient" => {
                    use crate::surface::Gradient::*;
                    motion.surface.adaptive.gradient = match v {
                        "linear" => Linear,
                        "quadratic" => Quadratic,
                        "exponential" => Exponential,
                        _ => return Err(invalid()),
                    };
                }
                "adaptive_infill_interior_density" => {
                    motion.surface.adaptive.interior = v
                        .strip_suffix('%')
                        .unwrap_or(v)
                        .parse()
                        .map_err(|_| invalid())?;
                }
                "lightning_overhang_angle" => motion.surface.lightning.overhang = parse()?,
                "lightning_prune_angle" => motion.surface.lightning.prune = parse()?,
                "lightning_straightening_angle" => {
                    motion.surface.lightning.straightening = parse()?
                }
                "infill_overhang_angle" => motion.surface.infill_overhang_angle = parse()?,
                "internal_bridge_angle" => motion.surface.bridge.angle = parse()?,
                "internal_bridge_density" => {
                    motion.surface.bridge.density = v
                        .strip_suffix('%')
                        .unwrap_or(v)
                        .parse()
                        .map_err(|_| invalid())?
                }
                "internal_bridge_flow" => motion.surface.bridge.flow = parse()?,
                "min_resonance_avoidance_speed" => motion.rates.min = parse()?,
                "max_resonance_avoidance_speed" => motion.rates.max = parse()?,
                "max_volumetric_extrusion_rate_slope" => motion.rates.slope = parse()?,
                "max_volumetric_extrusion_rate_slope_segment_length" => {
                    motion.rates.segment = parse()?
                }
                "zaa_min_z" => motion.surface.contour.minimum = parse()?,
                "zaa_minimize_perimeter_height" => motion.surface.contour.wall_angle = parse()?,
                "zaa_enabled"
                | "zaa_dont_alternate_fill_direction"
                | "resonance_avoidance"
                | "extrusion_rate_smoothing_external_perimeter_only"
                | "thick_bridges"
                | "detect_overhang_wall"
                | "extra_perimeters_on_overhangs"
                | "enable_overhang_speed"
                | "slowdown_for_curled_perimeters"
                | "set_other_flow_ratios"
                | "thick_internal_bridges"
                | "relative_bridge_angle"
                | "calib_flowrate_topinfill_special_order"
                | "symmetric_infill_y_axis"
                | "infill_complete_top"
                | "gyroid_optimized"
                | "align_infill_direction_to_model"
                | "separated_infills"
                | "infill_combination"
                | "detect_narrow_internal_solid_infill" => {
                    let flag = match v {
                        "true" | "1" => true,
                        "false" | "0" => false,
                        _ => return Err(invalid()),
                    };
                    match key.as_str() {
                        "calib_flowrate_topinfill_special_order" => {
                            motion.surface.calibration_order = flag
                        }
                        "symmetric_infill_y_axis" => motion.surface.zag.mirror = flag,
                        "infill_complete_top" => motion.surface.infill_complete_top = flag,
                        "gyroid_optimized" => motion.surface.gyroid_optimized = flag,
                        "align_infill_direction_to_model" => motion.surface.align_to_model = flag,
                        "separated_infills" => motion.surface.separated_infills = flag,
                        "infill_combination" => motion.surface.combine = flag,
                        "detect_narrow_internal_solid_infill" => {
                            motion.surface.detect_narrow = flag
                        }
                        "thick_internal_bridges" => motion.surface.bridge.thick = flag,
                        "zaa_enabled" => motion.surface.contour.enabled = flag,
                        "zaa_dont_alternate_fill_direction" => {
                            motion.surface.contour.fixed_direction = flag
                        }
                        "resonance_avoidance" => motion.rates.resonance = flag,
                        "extrusion_rate_smoothing_external_perimeter_only" => {
                            motion.rates.external_only = flag
                        }
                        "thick_bridges" => motion.surface.external.thick = flag,
                        "detect_overhang_wall" => motion.surface.external.detect_walls = flag,
                        "extra_perimeters_on_overhangs" => {
                            motion.surface.external.extra_perimeters = flag
                        }
                        "enable_overhang_speed" => motion.surface.external.slowdown = flag,
                        "slowdown_for_curled_perimeters" => motion.surface.external.curled = flag,
                        "set_other_flow_ratios" => motion.other_ratios = flag,
                        _ => motion.surface.bridge.relative = flag,
                    }
                }
                "small_perimeter_threshold" => w.small_perimeter_threshold = parse()?,
                "small_perimeter_speed" => {
                    motion.small_perimeter_speed = crate::scarf::Amount {
                        value: v.trim_end_matches('%').parse().map_err(|_| invalid())?,
                        percent: v.ends_with('%'),
                    }
                }
                "top_surface_pattern"
                | "bottom_surface_pattern"
                | "internal_solid_infill_pattern" => {
                    let pattern = match v {
                        "rectilinear" => Pattern::Rectilinear,
                        "alignedrectilinear" => Pattern::Aligned,
                        "monotonic" => Pattern::Monotonic,
                        "monotonicline" => Pattern::MonotonicLine,
                        "concentric" => Pattern::Concentric,
                        _ => Pattern::Plane(Plane::parse(v).ok_or_else(invalid)?),
                    };
                    match key.as_str() {
                        "top_surface_pattern" => motion.surface.top.pattern = pattern,
                        "bottom_surface_pattern" => motion.surface.bottom.pattern = pattern,
                        _ => motion.surface.internal = pattern,
                    }
                }
                "center_of_surface_pattern" => {
                    motion.surface.center = match v {
                        "each_surface" => Center::Surface,
                        "each_model" => Center::Model,
                        "each_assembly" => Center::Assembly,
                        _ => return Err(invalid()),
                    };
                }
                "top_surface_fill_order" | "bottom_surface_fill_order" => {
                    let order = match v {
                        "default" => Order::Default,
                        "inward" => Order::Inward,
                        "outward" => Order::Outward,
                        _ => return Err(invalid()),
                    };
                    if key == "top_surface_fill_order" {
                        motion.surface.top.order = order;
                    } else {
                        motion.surface.bottom.order = order;
                    }
                }
                "top_surface_density"
                | "bottom_surface_density"
                | "infill_wall_overlap"
                | "top_bottom_infill_wall_overlap" => {
                    let value = v
                        .strip_suffix('%')
                        .unwrap_or(v)
                        .parse()
                        .map_err(|_| invalid())?;
                    match key.as_str() {
                        "top_surface_density" => motion.surface.top.density = value,
                        "bottom_surface_density" => motion.surface.bottom.density = value,
                        "infill_wall_overlap" => motion.surface.overlap = value,
                        _ => motion.surface.face_overlap = value,
                    }
                }
                "top_surface_expansion" => motion.surface.top_expansion = parse()?,
                "top_surface_expansion_margin" => motion.surface.expansion_margin = parse()?,
                "top_surface_expansion_direction" => {
                    motion.surface.expansion_direction = match v {
                        "inward_and_outward" => Order::Default,
                        "inward" => Order::Inward,
                        "outward" => Order::Outward,
                        _ => return Err(invalid()),
                    };
                }
                "ensure_vertical_shell_thickness" => {
                    motion.surface.vertical_shell = match v {
                        "none" => VerticalShell::None,
                        "ensure_critical_only" => VerticalShell::Critical,
                        "ensure_moderate" | "0" => VerticalShell::Moderate,
                        "ensure_all" | "1" => VerticalShell::All,
                        _ => return Err(invalid()),
                    };
                }
                "top_shell_thickness" => motion.surface.top.thickness = parse()?,
                "bottom_shell_thickness" => motion.surface.bottom.thickness = parse()?,
                "sparse_infill_smooth_factor" => {
                    motion.surface.smooth_factor = v
                        .strip_suffix('%')
                        .unwrap_or(v)
                        .parse()
                        .map_err(|_| invalid())?
                }
                "fill_multiline" => motion.surface.multiline = v.parse().map_err(|_| invalid())?,
                "minimum_sparse_infill_area" => motion.surface.min_sparse_area = parse()?,
                "top_surface_speed" => motion.speed[5] = parse()?,
                "top_solid_infill_flow_ratio" => motion.ratios[5] = parse()?,
                "bottom_solid_infill_flow_ratio" => motion.ratios[6] = parse()?,
                "bottom_layer_direction" => {
                    let a = parse()?;
                    motion.surface.bottom_angle = (a >= 0.).then_some(a);
                }
                "gap_fill_target" => {
                    motion.surface.gap_target = match v {
                        "nowhere" => GapTarget::Nowhere,
                        "topbottom" => GapTarget::TopBottom,
                        "everywhere" => GapTarget::Everywhere,
                        _ => return Err(invalid()),
                    }
                }
                "extra_solid_infills" => {
                    motion.extra_solid = v.parse().map_err(|e: String| format!("{key}: {e}"))?
                }
                "sparse_infill_rotate_template" => {
                    motion.rotations.sparse =
                        v.parse().map_err(|e: String| format!("{key}: {e}"))?
                }
                "solid_infill_rotate_template" => {
                    motion.rotations.solid = v.parse().map_err(|e: String| format!("{key}: {e}"))?
                }
                "solid_infill_direction" => motion.surface.solid_angle = Some(parse()?),
                "top_layer_direction" => {
                    let a = parse()?;
                    motion.surface.top_angle = (a >= 0.).then_some(a);
                }
                "ironing_type" => {
                    motion.surface.ironing = match v {
                        "no ironing" => Ironing::Off,
                        "top" => Ironing::Top,
                        "topmost" => Ironing::Topmost,
                        "solid" => Ironing::Solid,
                        _ => return Err(invalid()),
                    }
                }
                "ironing_pattern" => {
                    motion.surface.concentric = match v {
                        "rectilinear" => false,
                        "concentric" => true,
                        _ => return Err(invalid()),
                    }
                }
                "ironing_flow" | "filament_ironing_flow" => {
                    motion.surface.flow = v.trim_end_matches('%').parse().map_err(|_| invalid())?
                }
                "ironing_speed" | "filament_ironing_speed" => motion.surface.speed = parse()?,
                "ironing_spacing" | "filament_ironing_spacing" => motion.surface.spacing = parse()?,
                "ironing_inset" | "filament_ironing_inset" => motion.surface.inset = parse()?,
                "ironing_angle" => motion.surface.angle = parse()?.max(0.),
                "ironing_angle_fixed" => {
                    motion.surface.fixed = match v {
                        "0" | "false" => false,
                        "1" | "true" => true,
                        _ => return Err(invalid()),
                    }
                }
                "precise_z_height" => {
                    motion.heights.precise = Some(match v {
                        "1" | "true" => true,
                        "0" | "false" => false,
                        _ => return Err(invalid()),
                    })
                }
                "bed_exclude_volume_mode" => mode = value.as_str().ok_or_else(invalid)?,
                "bed_exclude_volumes" => shared = value.as_str().ok_or_else(invalid)?.to_owned(),
                "extruder_bed_exclude_volumes" => {
                    nozzle = value.as_str().ok_or_else(invalid)?.to_owned()
                }
                "printable_height" => {
                    let height = parse()?;
                    if !(0.0..=214_700.).contains(&height) {
                        return Err(invalid());
                    }
                    s.volume.z = if height == 0. { 214_700. } else { height };
                }
                "min_layer_height" => motion.heights.min = parse()?,
                "max_layer_height" => motion.heights.max = parse()?,
                "initial_layer_print_height" => motion.first_height = Some(parse()?),
                "initial_layer_line_width"
                | "line_width"
                | "outer_wall_line_width"
                | "sparse_infill_line_width"
                | "bridge_line_width"
                | "support_line_width"
                | "internal_solid_infill_line_width"
                | "top_surface_line_width"
                | "inner_wall_line_width" => {
                    let width = if let Some(percent) = v.strip_suffix('%') {
                        percent
                            .parse::<f64>()
                            .map_err(|_| format!("{key}: percentuale non valida"))?
                            * w.nozzle
                            / 100.
                    } else {
                        parse()?
                    };
                    let override_width = (width != 0.).then_some(width);
                    match key.as_str() {
                        "line_width" => s.width = override_width.unwrap_or(w.nozzle),
                        "support_line_width" => motion.support.width = override_width,
                        "bridge_line_width" => {
                            motion.surface.bridge.width = override_width;
                            motion.surface.bridge.inherit_width = width == 0.;
                        }
                        "sparse_infill_line_width" => motion.surface.sparse_width = override_width,
                        "internal_solid_infill_line_width" => {
                            motion.surface.internal_width = override_width
                        }
                        "top_surface_line_width" => motion.surface.top_width = override_width,
                        "outer_wall_line_width" => w.outer_width = override_width,
                        "inner_wall_line_width" => w.inner_width = override_width,
                        _ => motion.first_width = override_width,
                    }
                }
                "filament_shrink" | "filament_shrinkage_compensation_z" => {
                    let retained = v
                        .strip_suffix('%')
                        .unwrap_or(v)
                        .parse()
                        .map_err(|_| invalid())?;
                    if key == "filament_shrink" {
                        motion.material.xy = retained;
                    } else {
                        motion.material.z = retained;
                    }
                }
                "filament_vendor" => {
                    motion.filament_vendor = value.as_str().ok_or_else(invalid)?.into();
                }
                "filament_density" => motion.material.density = parse()?,
                "filament_cost" => motion.material.price = parse()?,
                "pellet_flow_coefficient" => motion.material.coefficient = parse()?,
                "pellet_modded_printer" => {
                    motion.material.pellets = match v {
                        "0" | "false" => false,
                        "1" | "true" => true,
                        _ => return Err(invalid()),
                    }
                }
                "filament_diameter" => motion.filament_diameter = parse()?,
                "filament_max_volumetric_speed" => {
                    motion.max_flow = parse()?;
                    motion.details.has_max_flow = true;
                }
                "volumetric_speed_coefficients" => motion
                    .volumetric
                    .load(value.as_str().ok_or_else(invalid)?)?,
                "initial_layer_travel_speed" | "travel_speed_z" if matches!(v, "nil" | "null") => {}
                "initial_layer_travel_speed" | "max_travel_detour_distance" => {
                    let amount = crate::scarf::Amount {
                        value: v
                            .strip_suffix('%')
                            .unwrap_or(v)
                            .parse()
                            .map_err(|_| invalid())?,
                        percent: v.ends_with('%'),
                    };
                    if key == "max_travel_detour_distance" {
                        motion.max_detour = amount;
                    } else {
                        motion.initial_travel = amount;
                    }
                }
                "print_order" => {
                    motion.print_order = match v {
                        "default" => PrintOrder::Default,
                        "snake" => PrintOrder::Snake,
                        "best_of" => PrintOrder::BestOf,
                        "as_obj_list" => PrintOrder::ObjectList,
                        _ => return Err(invalid()),
                    }
                }
                "travel_speed" => motion.travel = parse()?,
                "travel_speed_z" => motion.travel_z = parse()?,
                "initial_layer_speed" => motion.first_speed = Some(parse()?),
                "initial_layer_infill_speed" => motion.first_infill = Some(parse()?),
                "first_layer_flow_ratio" => motion.first_flow = parse()?,
                "filament_flow_ratio" => motion.filament_flow = parse()?,
                "print_flow_ratio" => motion.flow = parse()?,
                "outer_wall_speed" => motion.speed[0] = parse()?,
                "inner_wall_speed" => motion.speed[1] = parse()?,
                "gap_infill_speed" if parse()? == 0. => w.gap_fill = false,
                "gap_infill_speed" => motion.speed[2] = parse()?,
                "sparse_infill_speed" => motion.speed[3] = parse()?,
                "internal_solid_infill_speed" => motion.speed[4] = parse()?,
                "outer_wall_flow_ratio" => motion.ratios[0] = parse()?,
                "inner_wall_flow_ratio" => motion.ratios[1] = parse()?,
                "sparse_infill_flow_ratio" => motion.ratios[3] = parse()?,
                "internal_solid_infill_flow_ratio" => motion.ratios[4] = parse()?,
                _ => set_option(&mut s, &mut p, &mut w, key, v)?,
            }
        }
        if let Some(value) = self.0.get("extruder_printable_area") {
            motion.bed.set_reach(value, s.volume)?;
        }
        // A zero bridge speed requests autospeed. Supply Orca's default
        // only for these profiles, preserving unrestricted legacy jobs.
        if motion.surface.bridge.speed.value == 0.
            && !self.0.contains_key("filament_max_volumetric_speed")
        {
            motion.max_flow = 2.;
        }
        if let Some(plan) = heads {
            plan.configure(&mut motion, s.volume)?;
        }
        motion.bed.configure(mode, &shared, &nozzle, s.volume.z)?;
        if let Some(tool) = tool {
            motion.bed.translate_collisions(tool.translation);
        }
        // Validate standalone reset commands even inside scripts that the
        // simulator must otherwise keep inactive.
        if self.has_reset_conflict() {
            return Err(if motion.gcode.relative {
                "Usa G92 E0 con G ed E maiuscole al cambio strato."
            } else {
                "G92 E0 al cambio strato richiede l’estrusione relativa."
            }
            .into());
        }
        self.check_presets(&mut motion, w.nozzle, s.height, &mut inactive)?;
        crate::job::validate_config(s, p, w, &motion)?;
        (*settings, *process, *options) = (s, p, w);
        Ok((motion, inactive))
    }
}

pub fn supported(key: &str) -> bool {
    resin::supports(key)
        || crate::job::gcode::Export::supports(key)
        || matches!(
            key,
            "belt_purge_tower_width"
                | "leading_brim_length"
                | "extra_brim_width"
                | "belt_support_floor_offset"
                | "belt_slice_rotation"
                | "belt_slice_rotation_angle"
                | "belt_frame_tilt_angle"
                | "gcode_remap_x"
                | "gcode_remap_y"
                | "gcode_remap_z"
                | "machine_pause_gcode"
                | "template_custom_gcode"
                | "pause_layers"
                | "custom_gcode_layers"
        )
        || presets::supports(key)
        || integrations::supports(key)
        || matches!(
            key,
            "top_color_penetration_layers"
                | "bottom_color_penetration_layers"
                | "belt_printer"
                | "enable_belt_purge_tower"
                | "belt_purge_tower_object"
                | "belt_printer_infinite_y"
                | "belt_frame_tilt_decouple"
                | "interlocking_beam"
                | "interface_shells"
                | "interlocking_beam_width"
                | "interlocking_orientation"
                | "interlocking_beam_layer_count"
                | "interlocking_depth"
                | "interlocking_boundary_avoidance"
                | "mmu_segmented_region_max_width"
                | "mmu_segmented_region_interlocking_depth"
        )
        || heads::supports(key)
        || Details::supports(key)
        || matches!(key, "head_wrap_detect_zone" | "wrapping_exclude_area")
        || crate::job::gcode::LayerChanges::is_job_key(key)
        || crate::job::gcode::LayerChanges::is_role_key(key)
        || Retraction::supports(key)
        || crate::cooling::Cooling::KEYS.contains(&key)
        || crate::temperature::Temperature::supports(key)
        || crate::bed::Probing::KEYS.contains(&key)
        || crate::dynamics::Dynamics::supports(key)
        || matches!(
            key,
            "before_layer_change_gcode"
                | "layer_change_gcode"
                | "bed_exclude_volumes"
                | "bed_exclude_volume_mode"
                | "extruder_bed_exclude_volumes"
                | "printable_height"
                | "printable_area"
                | "extruder_printable_area"
                | "extruder_printable_height"
                | "extruder_offset"
                | "preferred_orientation"
                | "bed_exclude_area"
                | "hole_to_polyhole"
                | "hole_to_polyhole_twisted"
                | "hole_to_polyhole_threshold"
                | "hole_to_polyhole_max_edges"
                | "spiral_mode"
                | "spiral_mode_smooth"
                | "spiral_mode_max_xy_smoothing"
                | "spiral_starting_flow_ratio"
                | "spiral_finishing_flow_ratio"
                | "exclude_object_tolerance"
                | "z_offset"
                | "high_precision_gcode"
                | "use_relative_e_distances"
                | "gcode_label_objects"
                | "exclude_object"
                | "gcode_add_line_number"
                | "gcode_comments"
                | "slicing_mode"
                | "slice_closing_radius"
                | "enable_arc_fitting"
                | "small_area_infill_flow_compensation"
                | "small_area_infill_flow_compensation_model"
                | "enable_pressure_advance"
                | "pressure_advance"
                | "adaptive_pressure_advance"
                | "adaptive_pressure_advance_model"
                | "adaptive_pressure_advance_overhangs"
                | "adaptive_pressure_advance_bridges"
                | "resolution"
                | "make_overhang_printable"
                | "make_overhang_printable_angle"
                | "make_overhang_printable_hole_size"
                | "xy_contour_compensation"
                | "xy_hole_compensation"
                | "elefant_foot_compensation"
                | "elefant_foot_compensation_layers"
                | "elefant_foot_layers_density"
                | "brim_use_efc_outline"
                | "brim_type"
                | "brim_width"
                | "brim_object_gap"
                | "brim_flow_ratio"
                | "brim_ears_max_angle"
                | "brim_ears_detection_length"
                | "brim_ears_outer_only"
                | "skirt_loops"
                | "skirt_height"
                | "skirt_distance"
                | "skirt_start_angle"
                | "min_skirt_length"
                | "skirt_speed"
                | "single_loop_draft_shield"
                | "draft_shield"
                | "skirt_type"
                | "support_line_width"
                | "enable_support"
                | "max_bridge_length"
                | "tree_support_branch_angle"
                | "tree_support_branch_angle_organic"
                | "tree_support_angle_slow"
                | "tree_support_branch_distance"
                | "tree_support_branch_distance_organic"
                | "tree_support_branch_diameter"
                | "tree_support_branch_diameter_organic"
                | "tree_support_branch_diameter_angle"
                | "tree_support_brim_width"
                | "tree_support_auto_brim"
                | "tree_support_wall_count"
                | "tree_support_with_infill"
                | "tree_support_tip_diameter"
                | "tree_support_top_rate"
                | "support_interface_loop_pattern"
                | "support_ironing"
                | "support_ironing_pattern"
                | "support_ironing_flow"
                | "support_ironing_spacing"
                | "small_support_perimeter_speed"
                | "small_support_perimeter_threshold"
                | "support_type"
                | "support_style"
                | "support_on_build_plate_only"
                | "bridge_no_support"
                | "support_critical_regions_only"
                | "support_remove_small_overhang"
                | "enforce_support_layers"
                | "build_plate_tilt_x"
                | "build_plate_tilt_y"
                | "support_threshold_angle"
                | "support_threshold_overlap"
                | "support_expansion"
                | "support_object_xy_distance"
                | "support_object_first_layer_gap"
                | "support_top_z_distance"
                | "support_bottom_z_distance"
                | "support_interface_top_layers"
                | "support_interface_bottom_layers"
                | "support_angle"
                | "support_base_pattern"
                | "support_interface_pattern"
                | "support_base_pattern_spacing"
                | "support_interface_spacing"
                | "support_bottom_interface_spacing"
                | "raft_layers"
                | "raft_expansion"
                | "raft_contact_distance"
                | "independent_support_layer_height"
                | "raft_first_layer_density"
                | "raft_first_layer_expansion"
                | "support_speed"
                | "support_interface_speed"
                | "support_flow_ratio"
                | "support_interface_flow_ratio"
                | "gap_fill_target"
                | "top_surface_pattern"
                | "bottom_surface_pattern"
                | "internal_solid_infill_pattern"
                | "center_of_surface_pattern"
                | "calib_flowrate_topinfill_special_order"
                | "top_surface_fill_order"
                | "bottom_surface_fill_order"
                | "top_surface_density"
                | "bottom_surface_density"
                | "infill_wall_overlap"
                | "top_bottom_infill_wall_overlap"
                | "ensure_vertical_shell_thickness"
                | "top_shell_thickness"
                | "bottom_shell_thickness"
                | "minimum_sparse_infill_area"
                | "top_surface_speed"
                | "top_solid_infill_flow_ratio"
                | "bottom_solid_infill_flow_ratio"
                | "bottom_layer_direction"
                | "sparse_infill_line_width"
                | "internal_solid_infill_line_width"
                | "top_surface_line_width"
                | "infill_anchor"
                | "infill_anchor_max"
                | "align_infill_direction_to_model"
                | "separated_infills"
                | "gyroid_optimized"
                | "sparse_infill_smooth_factor"
                | "fill_multiline"
                | "infill_combination"
                | "infill_combination_max_layer_height"
                | "enable_extra_bridge_layer"
                | "counterbore_hole_bridging"
                | "bridge_angle"
                | "bridge_density"
                | "bridge_flow"
                | "thick_bridges"
                | "unsupported_wall_last"
                | "overhang_reverse"
                | "overhang_reverse_internal_only"
                | "overhang_reverse_threshold"
                | "detect_overhang_wall"
                | "extra_perimeters_on_overhangs"
                | "overhang_flow_ratio"
                | "enable_overhang_speed"
                | "slowdown_for_curled_perimeters"
                | "overhang_1_4_speed"
                | "overhang_2_4_speed"
                | "overhang_3_4_speed"
                | "overhang_4_4_speed"
                | "set_other_flow_ratios"
                | "bridge_speed"
                | "internal_bridge_speed"
                | "dont_filter_internal_bridges"
                | "infill_complete_top"
                | "lateral_lattice_angle_1"
                | "lateral_lattice_angle_2"
                | "infill_shift_step"
                | "skin_infill_depth"
                | "infill_lock_depth"
                | "skin_infill_density"
                | "skeleton_infill_density"
                | "skin_infill_line_width"
                | "skeleton_infill_line_width"
                | "symmetric_infill_y_axis"
                | "adaptive_infill_mode"
                | "adaptive_infill_gradient"
                | "adaptive_infill_interior_density"
                | "lightning_overhang_angle"
                | "lightning_prune_angle"
                | "lightning_straightening_angle"
                | "infill_overhang_angle"
                | "internal_bridge_angle"
                | "internal_bridge_density"
                | "internal_bridge_flow"
                | "detect_narrow_internal_solid_infill"
                | "thick_internal_bridges"
                | "relative_bridge_angle"
                | "bridge_line_width"
                | "extra_solid_infills"
                | "sparse_infill_rotate_template"
                | "solid_infill_rotate_template"
                | "solid_infill_direction"
                | "top_layer_direction"
                | "ironing_type"
                | "ironing_pattern"
                | "ironing_flow"
                | "filament_ironing_flow"
                | "ironing_speed"
                | "filament_ironing_speed"
                | "ironing_spacing"
                | "filament_ironing_spacing"
                | "ironing_inset"
                | "filament_ironing_inset"
                | "ironing_angle"
                | "ironing_angle_fixed"
                | "bottom_shell_layers"
                | "detect_thin_wall"
                | "filament_shrink"
                | "filament_shrinkage_compensation_z"
                | "filament_cost"
                | "filament_vendor"
                | "filament_density"
                | "pellet_flow_coefficient"
                | "pellet_modded_printer"
                | "filament_diameter"
                | "filament_flow_ratio"
                | "resonance_avoidance"
                | "min_resonance_avoidance_speed"
                | "max_resonance_avoidance_speed"
                | "max_volumetric_extrusion_rate_slope"
                | "max_volumetric_extrusion_rate_slope_segment_length"
                | "extrusion_rate_smoothing_external_perimeter_only"
                | "zaa_enabled"
                | "zaa_min_z"
                | "zaa_minimize_perimeter_height"
                | "zaa_dont_alternate_fill_direction"
                | "filament_max_volumetric_speed"
                | "filament_adaptive_volumetric_speed"
                | "volumetric_speed_coefficients"
                | "filter_out_gap_fill"
                | "first_layer_flow_ratio"
                | "gap_fill_flow_ratio"
                | "gap_infill_speed"
                | "infill_direction"
                | "initial_layer_infill_speed"
                | "initial_layer_line_width"
                | "initial_layer_min_bead_width"
                | "precise_z_height"
                | "min_layer_height"
                | "max_layer_height"
                | "initial_layer_print_height"
                | "initial_layer_speed"
                | "inner_wall_flow_ratio"
                | "inner_wall_speed"
                | "inner_wall_line_width"
                | "outer_wall_line_width"
                | "alternate_extra_wall"
                | "only_one_wall_first_layer"
                | "only_one_wall_top"
                | "min_width_top_surface"
                | "top_surface_expansion"
                | "top_surface_expansion_margin"
                | "top_surface_expansion_direction"
                | "precise_outer_wall"
                | "is_infill_first"
                | "internal_solid_infill_flow_ratio"
                | "internal_solid_infill_speed"
                | "layer_height"
                | "line_width"
                | "min_bead_width"
                | "min_feature_size"
                | "min_length_factor"
                | "nozzle_diameter"
                | "outer_wall_flow_ratio"
                | "outer_wall_speed"
                | "print_flow_ratio"
                | "small_perimeter_threshold"
                | "small_perimeter_speed"
                | "seam_slope_type"
                | "seam_slope_inner_walls"
                | "seam_slope_conditional"
                | "seam_slope_entire_loop"
                | "seam_slope_min_length"
                | "seam_slope_steps"
                | "seam_slope_start_height"
                | "scarf_angle_threshold"
                | "scarf_overhang_threshold"
                | "scarf_joint_speed"
                | "scarf_joint_flow_ratio"
                | "wipe_before_external_loop"
                | "wipe_on_loops"
                | "wipe_inward"
                | "wipe_inward_distance"
                | "seam_gap"
                | "seam_position"
                | "sparse_infill_density"
                | "sparse_infill_flow_ratio"
                | "sparse_infill_pattern"
                | "sparse_infill_speed"
                | "staggered_inner_seams"
                | "top_shell_layers"
                | "initial_layer_travel_speed"
                | "reduce_crossing_wall"
                | "max_travel_detour_distance"
                | "print_order"
                | "travel_speed"
                | "travel_speed_z"
                | "wall_direction"
                | "fuzzy_skin"
                | "fuzzy_skin_first_layer"
                | "fuzzy_skin_layers_between_ripple_offset"
                | "fuzzy_skin_mode"
                | "fuzzy_skin_noise_type"
                | "fuzzy_skin_octaves"
                | "fuzzy_skin_persistence"
                | "fuzzy_skin_point_distance"
                | "fuzzy_skin_ripple_offset"
                | "fuzzy_skin_ripples_per_layer"
                | "fuzzy_skin_scale"
                | "fuzzy_skin_thickness"
                | "wall_generator"
                | "wall_loops"
                | "wall_maximum_deviation"
                | "wall_transition_filter_deviation"
                | "wall_distribution_count"
                | "wall_maximum_resolution"
                | "wall_sequence"
                | "wall_transition_angle"
                | "wall_transition_length"
                | "gap_fill"
        )
}
