pub mod plate;
use orca_rust_core::{
    adhesion::Adhesion,
    cooling::Cooling,
    dimensions::Dimensions,
    dynamics::Dynamics,
    flow::{Pressure, SmallArea},
    job::{Job, Process, Settings, gcode::Gcode},
    material::Material,
    mesh::{
        BrimPoint, FilamentMap, LayerHeightProfile, LayerRange, Mesh, Model, OrientMode,
        Orientation, PaintTarget, Pose, SeamBox, SeamMap, SeamPaint, SupportVolumeKind, Triangle,
    },
    profile::{Motion, Profile},
    rates::{Rates, Volumetric},
    slice::LayerHeights,
    support::Support,
    surface::Surface,
    temperature::Temperature,
    walls::WallSettings,
};
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Travel {
    pub avoid_crossing: bool,
    pub max_detour: orca_rust_core::scarf::Amount,
    pub order: orca_rust_core::travel::PrintOrder,
    pub retraction: orca_rust_core::travel::Retraction,
    pub first: orca_rust_core::scarf::Amount,
    pub xy: f64,
    pub z: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeRole {
    Support(SupportVolumeKind),
    Negative,
    Infill,
}

pub struct VolumeEdit {
    pub role: VolumeRole,
    pub faces: Vec<Triangle>,
    pub options: std::collections::BTreeMap<String, String>,
}

pub fn volume_meshes(mesh: &Mesh) -> impl Iterator<Item = (VolumeRole, &[Triangle])> {
    mesh.support_volumes()
        .map(|(k, f)| (VolumeRole::Support(k), f))
        .chain(mesh.negative_volumes().map(|f| (VolumeRole::Negative, f)))
        .chain(
            mesh.infill_volumes()
                .iter()
                .map(|v| (VolumeRole::Infill, v.faces.as_slice())),
        )
}

pub struct Session {
    default_volume: orca_rust_core::slice::Volume,
    settings: Settings,
    mesh: Option<Mesh>,
    placed: Option<Mesh>,
    pose: Pose,
    process: Process,
    walls: WallSettings,
    job: Option<Job>,
    motion: Motion,
}
impl Session {
    pub fn new(settings: Settings) -> Self {
        Self {
            default_volume: settings.volume,
            settings,
            process: Process::default(),
            walls: WallSettings::default(),
            mesh: None,
            placed: None,
            pose: Pose::default(),
            job: None,
            motion: Motion::default(),
        }
    }
    pub fn clear(&mut self) {
        self.mesh = None;
        self.placed = None;
        self.pose = Pose::default();
        self.job = None;
    }
    pub fn import(&mut self, data: &[u8]) -> Result<(), String> {
        self.import_file(data, std::path::Path::new(""))
    }
    pub fn import_file(&mut self, data: &[u8], path: &std::path::Path) -> Result<(), String> {
        self.clear();
        let mut model = Model::from_file_bytes(data, path)?;
        if model.position.is_none() {
            model.pose.object[2] = self.motion.preferred_orientation;
        }
        self.placed = model.mesh.oriented(model.pose)?;
        self.pose = model.pose;
        if let Some(position) = model.position {
            self.settings.position = position;
        }
        self.mesh = Some(model.mesh);
        Ok(())
    }
    pub fn save_3mf(&self, path: &std::path::Path) -> Result<(), String> {
        self.source_mesh()
            .ok_or("Apri prima un modello STL o 3MF.")?
            .save_3mf(path, self.pose, self.settings.position)
    }
    pub fn preferred_orientation(&self) -> f64 {
        self.motion.preferred_orientation
    }
    pub fn set_preferred_orientation(&mut self, angle: f64) {
        if (-360.0..=360.0).contains(&angle) {
            self.motion.preferred_orientation = angle;
        }
    }
    pub fn bed(&self) -> &orca_rust_core::bed::Bed {
        &self.motion.bed
    }
    pub fn arranged_position(&self) -> Option<[f64; 2]> {
        self.try_arranged_position().ok()
    }
    pub fn try_arranged_position(&self) -> Result<[f64; 2], String> {
        self.motion.try_arranged_position(
            self.mesh().ok_or("Apri prima un modello.")?,
            self.settings.volume,
        )
    }
    pub fn wrapping_active(&self) -> bool {
        self.motion.wrapping_enabled() && self.bed().wrapping_area().is_some()
    }
    pub fn centered_position(&self) -> Option<[f64; 2]> {
        Some(self.bed().centered(
            self.mesh()?,
            self.settings.volume,
            self.material().scale()[0],
        ))
    }
    pub fn settings(&self) -> Settings {
        self.settings
    }
    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
        self.job = None;
    }
    pub fn process(&self) -> Process {
        self.process
    }
    pub fn set_process(&mut self, process: Process) {
        self.job = None;
        self.process = process;
    }
    pub fn range_motion_value(&self, key: &str) -> Option<String> {
        self.motion.range_motion_value(&self.walls, key)
    }
    pub fn other_ratios(&self) -> bool {
        self.motion.other_ratios
    }
    pub fn set_other_ratios(&mut self, enabled: bool) {
        self.motion.other_ratios = enabled;
        self.job = None;
    }
    pub fn material(&self) -> Material {
        self.motion.material
    }
    pub fn profile_details(&self) -> &orca_rust_core::profile::Details {
        &self.motion.details
    }
    pub fn filament_vendor(&self) -> &str {
        &self.motion.filament_vendor
    }
    pub fn set_filament_vendor(&mut self, name: &str) {
        self.motion.filament_vendor = name.into();
        self.job = None;
    }
    pub fn filament_diameter(&self) -> f64 {
        self.motion.filament_diameter
    }
    pub fn set_material(&mut self, material: Material, diameter: f64) {
        self.motion.material = material;
        self.motion.filament_diameter = diameter;
        self.job = None;
    }
    pub fn dimensions(&self) -> Dimensions {
        self.motion.dimensions
    }
    pub fn set_dimensions(&mut self, values: Dimensions) {
        self.motion.dimensions = values;
        self.job = None;
    }
    pub fn travel(&self) -> Travel {
        Travel {
            avoid_crossing: self.motion.avoid_crossing,
            max_detour: self.motion.max_detour,
            order: self.motion.print_order,
            retraction: self.motion.retraction,
            first: self.motion.initial_travel,
            xy: self.motion.travel,
            z: self.motion.travel_z,
        }
    }
    pub fn set_travel(&mut self, values: Travel) {
        self.motion.avoid_crossing = values.avoid_crossing;
        self.motion.max_detour = values.max_detour;
        self.motion.print_order = values.order;
        self.motion.retraction = values.retraction;
        self.motion.initial_travel = values.first;
        self.motion.travel = values.xy;
        self.motion.travel_z = values.z;
        self.job = None;
    }
    pub fn vase(&self) -> orca_rust_core::vase::Vase {
        self.motion.vase
    }
    pub fn set_vase(&mut self, values: orca_rust_core::vase::Vase) {
        self.motion.vase = values;
        self.job = None;
    }
    pub fn small_area(&self) -> &SmallArea {
        &self.motion.small_area
    }
    pub fn pressure(&self) -> &Pressure {
        &self.motion.pressure
    }
    pub fn set_flow_controls(&mut self, small: SmallArea, pressure: Pressure) {
        self.motion.small_area = small;
        self.motion.pressure = pressure;
        self.job = None;
    }
    pub fn volumetric(&self) -> (Volumetric, f64) {
        (self.motion.volumetric, self.motion.max_flow)
    }
    pub fn set_volumetric(&mut self, model: Volumetric, maximum: f64) {
        self.motion.volumetric = model;
        self.motion.max_flow = maximum;
        self.job = None;
    }
    pub fn rates(&self) -> Rates {
        self.motion.rates
    }
    pub fn set_rates(&mut self, values: Rates) {
        self.motion.rates = values;
        self.job = None;
    }
    pub fn probing(&self) -> orca_rust_core::bed::Probing {
        self.motion.probing
    }
    pub fn set_probing(&mut self, values: orca_rust_core::bed::Probing) {
        self.motion.probing = values;
        self.job = None;
    }
    pub fn temperature(&self) -> Temperature {
        self.motion.temperature
    }
    pub fn set_temperature(&mut self, values: Temperature) {
        self.motion.temperature = values;
        self.job = None;
    }
    pub fn cooling(&self) -> Cooling {
        self.motion.cooling
    }
    pub fn set_cooling(&mut self, values: Cooling) {
        self.motion.cooling = values;
        self.job = None;
    }
    pub fn dynamics(&self) -> Dynamics {
        self.motion.dynamics
    }
    pub fn set_dynamics(&mut self, values: Dynamics) {
        self.motion.dynamics = values;
        self.job = None;
    }
    pub fn gcode(&self) -> Gcode {
        self.motion.gcode
    }
    pub fn set_gcode(&mut self, values: Gcode) {
        self.motion.gcode = values;
        self.job = None;
    }
    pub fn heights(&self) -> LayerHeights {
        self.motion.heights
    }
    pub fn set_heights(&mut self, values: LayerHeights) {
        self.motion.heights = values;
        self.job = None;
    }
    pub fn adhesion(&self) -> Adhesion {
        self.motion.adhesion
    }
    /// Edit points in the oriented mesh, keeping source annotations for 3MF and pose edits.
    pub fn set_brim_points(&mut self, points: Vec<BrimPoint>) -> Result<(), String> {
        let source = self
            .mesh
            .as_mut()
            .ok_or("Apri prima un modello STL o 3MF.")?;
        if let Some(placed) = &mut self.placed {
            let mut original = points.clone();
            source.unpose_brim(self.pose, &mut original);
            // Validate both frames before modifying either mesh.
            Mesh::validate_brim_points(&original)?;
            placed.set_brim_points(points)?;
            source.set_brim_points(original)?;
        } else {
            source.set_brim_points(points)?;
        }
        self.job = None;
        Ok(())
    }
    pub fn set_adhesion(&mut self, adhesion: Adhesion) {
        self.motion.adhesion = adhesion;
        self.job = None;
    }
    pub fn support(&self) -> Support {
        self.motion.support
    }
    pub fn set_support(&mut self, support: Support) {
        self.motion.support = support;
        self.job = None;
    }
    pub fn extra_solid(&self) -> &orca_rust_core::solid_layers::SolidLayers {
        &self.motion.extra_solid
    }
    pub fn set_extra_solid(&mut self, layers: orca_rust_core::solid_layers::SolidLayers) {
        if self.motion.extra_solid != layers {
            self.motion.extra_solid = layers;
            self.job = None;
        }
    }
    pub fn rotations(&self) -> &orca_rust_core::rotation::Templates {
        &self.motion.rotations
    }
    pub fn set_rotations(&mut self, rotations: orca_rust_core::rotation::Templates) {
        if self.motion.rotations != rotations {
            self.motion.rotations = rotations;
            self.job = None;
        }
    }
    pub fn surface(&self) -> Surface {
        self.motion.surface
    }
    pub fn set_surface(&mut self, surface: Surface) {
        self.motion.surface = surface;
        self.job = None;
    }
    pub fn walls(&self) -> WallSettings {
        self.walls
    }
    pub fn set_walls(&mut self, options: WallSettings) {
        self.job = None;
        self.walls = options;
    }
    pub fn apply_profile(&mut self, profile: &Profile) -> Result<Vec<String>, String> {
        // Removing the bed options from the draft must also restore
        // the original machine dimensions and origin.
        let mut settings = Settings {
            volume: self.default_volume,
            ..self.settings
        };
        let (mut process, mut walls) = (self.process, self.walls);
        let (motion, ignored) = profile.apply(&mut settings, &mut process, &mut walls)?;
        if motion.details.manual_filament_conflict() {
            return Err(
                "filament_printable: il materiale non è assegnabile all’estrusore 1.".into(),
            );
        }
        self.process = process;
        self.walls = walls;
        self.settings = settings;
        self.motion = motion;
        self.job = None;
        Ok(ignored)
    }
    /// Slice a row of copies without invalidating the single-model preview.
    pub fn copies(
        &self,
        profile: &Profile,
        count: usize,
        step: [f64; 2],
    ) -> Result<(orca_rust_core::job::plate::Plate, Vec<String>), String> {
        use orca_rust_core::job::plate::{Instance, Plate};
        if !(2..=64).contains(&count) {
            return Err("Scegli da 2 a 64 copie.".into());
        }
        let mesh = self.mesh().ok_or("Apri prima un modello STL o 3MF.")?;
        let mut settings = Settings {
            volume: self.default_volume,
            ..self.settings
        };
        let (mut process, mut walls) = (self.process, self.walls);
        let (motion, ignored) = profile.apply(&mut settings, &mut process, &mut walls)?;
        if motion.details.manual_filament_conflict() {
            return Err("Filamento incompatibile con l’estrusore 1.".into());
        }
        let parts: Vec<_> = (0..count)
            .map(|i| Instance {
                mesh,
                position: std::array::from_fn(|k| settings.position[k] + step[k] * i as f64),
            })
            .collect();
        Plate::prepare(&parts, settings, process, walls, motion).map(|plate| (plate, ignored))
    }
    pub fn prepare(&mut self) -> Result<(), String> {
        self.job = None;
        let mesh = self.mesh().ok_or("Apri prima un modello STL o 3MF.")?;
        self.job = Some(Job::prepare_profile(
            mesh,
            self.settings,
            self.process,
            self.walls,
            self.motion.clone(),
        )?);
        Ok(())
    }
    pub fn mesh(&self) -> Option<&Mesh> {
        self.placed.as_ref().or(self.mesh.as_ref())
    }
    pub fn source_mesh(&self) -> Option<&Mesh> {
        self.mesh.as_ref()
    }
    pub fn first_object_height(&self) -> f64 {
        if self.motion.support.raft_layers > 0 {
            self.settings.height
        } else {
            self.motion.first_height.unwrap_or(self.settings.height)
        }
    }
    pub fn variable_heights(&self) -> LayerHeights {
        self.motion
            .variable_heights(self.settings, self.process, self.walls)
    }
    pub fn set_layer_ranges(&mut self, ranges: Vec<LayerRange>) -> Result<(), String> {
        let mesh = self
            .mesh
            .as_mut()
            .ok_or("Apri prima un modello STL o 3MF.")?;
        if ranges != mesh.layer_ranges() {
            mesh.set_layer_ranges(ranges)?;
            if let Some(placed) = &mut self.placed {
                placed.set_layer_ranges(mesh.layer_ranges().to_vec())?;
            }
            self.job = None;
        }
        Ok(())
    }

    pub fn set_layer_height_profile(
        &mut self,
        curve: Option<LayerHeightProfile>,
    ) -> Result<(), String> {
        let mesh = self
            .mesh
            .as_mut()
            .ok_or("Apri prima un modello STL o 3MF.")?;
        if curve.as_ref() != mesh.layer_height_profile() {
            if let Some(placed) = &mut self.placed {
                placed.set_layer_height_profile(curve.clone());
            }
            mesh.set_layer_height_profile(curve);
            self.job = None;
        }
        Ok(())
    }
    /// Edit masks in source coordinates. Rebuild the placed copy only after
    /// the complete replacement passes the manifold and size checks.
    pub fn set_support_volumes(
        &mut self,
        volumes: Vec<(SupportVolumeKind, Vec<Triangle>)>,
    ) -> Result<(), String> {
        let mesh = self
            .mesh
            .as_mut()
            .ok_or("Apri prima un modello STL o 3MF.")?;
        mesh.set_support_volumes(volumes)?;
        self.placed = mesh.oriented(self.pose)?;
        self.job = None;
        Ok(())
    }
    /// Validate all three collections before invalidating the prepared job.
    pub fn set_volume_meshes(&mut self, volumes: Vec<VolumeEdit>) -> Result<(), String> {
        let mut next = self
            .source_mesh()
            .ok_or("Apri prima un modello STL o 3MF.")?
            .clone();
        let mut supports = Vec::new();
        let mut negative = Vec::new();
        let mut infill = Vec::new();
        for VolumeEdit {
            role,
            faces,
            options,
        } in volumes
        {
            match role {
                VolumeRole::Support(kind) => supports.push((kind, faces)),
                VolumeRole::Negative => negative.push(faces),
                VolumeRole::Infill => {
                    infill.push(orca_rust_core::mesh::InfillVolume { faces, options })
                }
            }
        }
        next.set_infill_volumes(vec![])?;
        next.set_negative_volumes(vec![])?;
        next.set_support_volumes(supports)?;
        next.set_negative_volumes(negative)?;
        next.set_infill_volumes(infill)?;
        self.placed = next.oriented(self.pose)?;
        self.mesh = Some(next);
        self.job = None;
        Ok(())
    }
    pub fn set_seam_boxes(&mut self, boxes: &[SeamBox]) -> Result<(), String> {
        let mesh = self
            .mesh
            .as_mut()
            .ok_or("Apri prima un modello STL o 3MF.")?;
        mesh.set_seam_boxes(boxes)?;
        self.placed = mesh.oriented(self.pose)?;
        self.job = None;
        Ok(())
    }
    pub fn paint_face(&mut self, face: usize, color: SeamPaint) -> Result<(), String> {
        self.paint_facet(PaintTarget::Seam, face, color)
    }
    pub fn paint_facet(
        &mut self,
        target: PaintTarget,
        face: usize,
        color: SeamPaint,
    ) -> Result<(), String> {
        let mesh = self
            .mesh
            .as_mut()
            .ok_or("Apri prima un modello STL o 3MF.")?;
        if mesh.facet_map(target).uniform(face) == Some(color) && face < mesh.face_count() {
            return Ok(());
        }
        mesh.paint_facet(target, face, color)?;
        if let Some(placed) = &mut self.placed {
            placed.paint_facet(target, face, color)?;
        }
        self.job = None;
        Ok(())
    }
    pub fn set_filament_paint(&mut self, paint: FilamentMap) -> Result<(), String> {
        let mesh = self
            .mesh
            .as_mut()
            .ok_or("Apri prima un modello STL o 3MF.")?;
        mesh.set_filament_paint(paint)?;
        if let Some(placed) = &mut self.placed {
            placed.set_filament_paint(mesh.filament_map().clone())?;
        }
        self.job = None;
        Ok(())
    }
    pub fn set_seam_paint(&mut self, paint: impl Into<SeamMap>) -> Result<(), String> {
        self.set_facet_paint(PaintTarget::Seam, paint)
    }
    pub fn set_facet_paint(
        &mut self,
        target: PaintTarget,
        paint: impl Into<SeamMap>,
    ) -> Result<(), String> {
        let mesh = self
            .mesh
            .as_mut()
            .ok_or("Apri prima un modello STL o 3MF.")?;
        mesh.set_facet_paint(target, paint)?;
        if let Some(placed) = &mut self.placed {
            placed.set_facet_paint(target, mesh.facet_map(target).clone())?;
        }
        self.job = None;
        Ok(())
    }
    pub fn auto_orientation(&self, mode: OrientMode) -> Result<Orientation, String> {
        let mesh = self
            .source_mesh()
            .ok_or("Apri prima un modello STL o 3MF.")?;
        self.motion.auto_orientation(mesh, mode)
    }

    pub fn pose(&self) -> Pose {
        self.pose
    }
    pub fn set_pose(&mut self, pose: Pose) -> Result<(), String> {
        let source = self
            .mesh
            .as_ref()
            .ok_or("Apri prima un modello STL o 3MF.")?;
        if self.pose != pose {
            self.placed = source.oriented(pose)?;
            self.pose = pose;
            self.job = None;
        }
        Ok(())
    }
    pub fn job(&self) -> Option<&Job> {
        self.job.as_ref()
    }
}
