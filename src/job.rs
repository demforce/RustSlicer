pub mod color;
pub mod gcode;
pub mod plate;
use crate::profile::Motion;
use crate::surface::{GapTarget, Ironing, Plane};
use crate::toolpath::{Band, Geometry, Paths, Section, supports::Raft};
use crate::walls::{Seam, WallSettings};
use crate::{
    mesh::Mesh,
    slice::{Layer, LayerHeights, Point2, Volume, visit_layers},
};
use std::{collections::VecDeque, f64::consts::PI, rc::Rc, sync::Arc};

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub volume: Volume,
    pub position: Point2,
    pub height: f64,
    pub width: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Infill {
    Rectilinear,
    Aligned,
    ZigZag,
    CrossZag,
    LockedZag,
    Line,
    Grid,
    Concentric,
    Triangles,
    Stars,
    Cubic,
    QuarterCubic,
    AdaptiveCubic,
    SupportCubic,
    Lightning,
    Honeycomb,
    Honeycomb3D,
    CrossHatch,
    LateralHoneycomb,
    LateralLattice,
    Gyroid,
    SchwarzD,
    FischerKoch,
    Plane(Plane),
}

impl Infill {
    // A single angle keeps adjacent bridges over repeated right-angle
    // turns aligned, regardless of which local stroke is sampled.
    pub(crate) fn turning(self) -> bool {
        matches!(self, Self::Plane(Plane::Hilbert | Plane::Octagram))
    }

    pub fn supports_adaptive_density(self) -> bool {
        matches!(self, Self::Gyroid | Self::SchwarzD | Self::FischerKoch)
    }

    pub(crate) fn periodic_surface(self) -> bool {
        self.supports_adaptive_density() || self == Self::CrossHatch
    }

    pub(crate) fn octree(self) -> bool {
        matches!(self, Self::AdaptiveCubic | Self::SupportCubic)
    }

    pub(crate) fn honeycomb(self) -> bool {
        matches!(self, Self::Honeycomb | Self::Honeycomb3D)
    }

    pub fn zag(self) -> bool {
        matches!(self, Self::ZigZag | Self::CrossZag | Self::LockedZag)
    }

    pub(crate) fn lateral(self) -> bool {
        matches!(self, Self::LateralLattice | Self::LateralHoneycomb)
    }

    pub(crate) fn sample_strokes(self) -> bool {
        self.octree()
            || self.periodic_surface()
            || self.honeycomb()
            || matches!(self, Self::Plane(_) | Self::Line | Self::Lightning)
    }

    pub fn supports_smoothing(self, lines: u8) -> bool {
        matches!(self, Self::Concentric | Self::CrossHatch | Self::Lightning)
            || self.honeycomb()
            || self.turning()
            || lines > 1
                && matches!(
                    self,
                    Self::Grid | Self::Triangles | Self::Stars | Self::Cubic
                )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Process {
    pub walls: u8,
    pub density: u8,
    pub pattern: Infill,
    pub angle: f64,
    pub top: usize,
    pub bottom: usize,
}
impl Process {
    /// Orca's coInt count is signed and cannot be negative. A project can
    /// request more solid layers than the object actually contains.
    pub const MAX_SHELL_LAYERS: usize = i32::MAX as usize;
}
impl Default for Process {
    fn default() -> Self {
        Self {
            walls: 1,
            density: 100,
            pattern: Infill::Rectilinear,
            angle: 0.,
            top: 3,
            bottom: 3,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Skirt,
    Brim,
    Travel,
    Wipe,
    SeamEntry,
    SeamExit,
    OuterWall,
    InnerWall,
    Gap,
    Ironing,
    Support,
    SupportInterface,
    SupportIroning,
    Sparse,
    Bridge,
    Overhang,
    InternalBridge,
    Top,
    Bottom,
    Solid,
}
impl Role {
    pub(crate) fn travel(self) -> bool {
        matches!(self, Self::Travel | Self::Wipe)
    }
    pub fn is_bridge(self) -> bool {
        matches!(self, Self::Bridge | Self::InternalBridge)
    }
    pub fn is_solid(self) -> bool {
        matches!(
            self,
            Self::Top | Self::Bottom | Self::Solid | Self::Bridge | Self::InternalBridge
        )
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Skirt => "Skirt",
            Self::Brim => "Brim",
            Self::Travel => "Travel",
            Self::Wipe => "Wipe",
            Self::SeamEntry => "move inwards before retraction/seam",
            Self::SeamExit => "move inwards before travel",
            Self::OuterWall => "Outer wall",
            Self::InnerWall => "Inner wall",
            Self::Ironing => "Ironing",
            Self::Support => "Support",
            Self::SupportInterface => "Support interface",
            Self::SupportIroning => "Support ironing",
            Self::Gap => "Gap infill",
            Self::Sparse => "Sparse infill",
            Self::Bridge => "Bridge",
            Self::Overhang => "Overhang wall",
            Self::InternalBridge => "Internal Bridge",
            Self::Top => "Top surface",
            Self::Bottom => "Bottom surface",
            Self::Solid => "Internal solid infill",
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Move {
    pub from: Point2,
    pub to: Point2,
    pub role: Role,
    pub width: f64,
    pub seam: bool,
    /// Side of the solid at this wall seam after any direction reversal.
    pub(crate) material_right: bool,
    pub small_perimeter: bool,
    /// Vertical adjustment for combined infill, a raft gap or a belt brim.
    pub extra_height: f32,
    /// Speed band for partly supported walls, 0 for normal speed.
    pub overhang: u8,
    /// A wall segment that meets an unsupported span at one end.
    pub(crate) bridge_edge: bool,
    /// Less than 90% supported at an endpoint, limiting a resonance boost.
    pub(crate) partial_support: bool,
    /// Interpolated overhang speed in mm/s. Zero keeps the legacy bands.
    pub(crate) curled_speed: u16,
    pub scarf: Option<crate::scarf::Slope>,
    pub spiral: Option<crate::vase::Ramp>,
    /// Z offsets in mm at the start and end, relative to PrintLayer::z.
    pub contour: [f32; 2],
    pub extrude: bool,
    pub(crate) internal_travel: bool,
    /// Separate continuous features that share an endpoint without travel.
    pub(crate) starts_path: bool,
    pub(crate) filament: u8,
}
impl Move {
    pub fn contoured(&self) -> bool {
        self.contour != [0.; 2]
    }
    pub(crate) fn path_length(&self) -> f64 {
        let d = crate::medial::length(self.from, self.to);
        if self.contour[0] == self.contour[1] {
            d
        } else {
            d.hypot(f64::from(self.contour[1] - self.contour[0]))
        }
    }

    pub(crate) fn limit_speed(&self, speed: f64) -> f64 {
        if self.curled_speed == 0 {
            speed
        } else {
            speed.min(f64::from(self.curled_speed))
        }
    }
    pub(crate) fn transit(from: Point2, to: Point2, role: Role) -> Move {
        Move {
            from,
            to,
            role,
            extrude: false,
            width: 0.,
            seam: false,
            small_perimeter: false,
            extra_height: 0.,
            overhang: 0,
            bridge_edge: false,
            partial_support: false,
            curled_speed: 0,
            scarf: None,
            spiral: None,
            contour: [0.; 2],
            internal_travel: false,
            filament: 0,
            starts_path: false,
            material_right: false,
        }
    }
}
/// Immutable so identical layers can share their move storage.
#[derive(Clone, Debug)]
pub struct Moves(pub(crate) Arc<[Move]>);
impl std::ops::Deref for Moves {
    type Target = [Move];
    fn deref(&self) -> &[Move] {
        &self.0
    }
}
impl<'a> IntoIterator for &'a Moves {
    type Item = &'a Move;
    type IntoIter = std::slice::Iter<'a, Move>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
#[derive(Debug)]
pub struct PrintLayer {
    pub z: f64,
    pub thickness: f64,
    pub moves: Moves,
    pub retractions: Vec<crate::travel::Pullback>,
}
impl PrintLayer {
    /// Each deposition is one step. Consecutive travel legs form a single
    /// step with one possible retraction, lift and restart.
    pub(crate) fn steps(&self) -> impl Iterator<Item = (usize, &[Move])> {
        self.moves
            .chunk_by(|a, b| a.role.travel() && b.role.travel())
            .scan(0, |index, moves| {
                let first = *index;
                *index += moves.len();
                Some((first, moves))
            })
    }
    pub(crate) fn from_paths(z: f64, thickness: f64, paths: &mut Paths) -> Result<Self, String> {
        if !paths.moves.iter().any(|m| m.extrude) {
            return Err("Strato senza estrusioni.".into());
        }
        Ok(Self {
            z,
            thickness,
            retractions: Vec::new(),
            moves: Moves(std::mem::take(&mut paths.moves).into()),
        })
    }
}
#[derive(Debug)]
pub struct Job {
    frame: Option<crate::belt::Frame>,
    object_index: usize,
    program: gcode::Program,
    preview: gcode::Preview,
    labels: Vec<gcode::Labels>,
    label_regions: Vec<geo::Polygon>,
    bed_mesh: Option<crate::bed::BedMesh>,
    tower: Option<crate::bed::TowerPreview>,
    reach_warnings: Vec<String>,
    paint: Vec<Vec<color::Span>>,
    loads: Vec<crate::dynamics::LayerLoad>,
    estimate: std::sync::OnceLock<gcode::Estimate>,
    usage: std::sync::OnceLock<crate::material::Usage>,
    layers: Vec<PrintLayer>,
    // The optional flat spiral rim is a separate motion pass at the last Z.
    physical_layers: usize,
    motion: Motion,
    scarf: crate::scarf::Scarf,
    reduced_layers: usize,
    unused_boxes: usize,
    blocked_seam: bool,
    model_height: f64,
    build_volume: Volume,
    model_bounds: geo::Rect,
    nozzle: f64,
}
// A deposited bead has a rectangular middle and two semicircular ends.
// Its area divided by layer height is the pitch for adjacent solid lines.
pub(crate) fn bead_pitch(width: f64, height: f64) -> f64 {
    width - height * (1. - PI / 4.)
}

pub(crate) const MAX_MOVES: usize = 1_000_000;
/// Process-only preset checks can inspect a draft without assigning hardware.
/// Every actual job must also pass the physical nozzle check.
pub(crate) fn validate_nozzle(height: f64, first: Option<f64>, nozzle: f64) -> Result<(), String> {
    if height > nozzle || first.is_some_and(|h| h > nozzle) {
        return Err(format!(
            "Altezza strato superiore al diametro dell’ugello ({nozzle} mm). Scegli una stampante compatibile."
        ));
    }
    Ok(())
}
pub(crate) fn validate_config(
    s: Settings,
    p: Process,
    options: WallSettings,
    motion: &Motion,
) -> Result<Raft, String> {
    options.validate()?;
    motion.validate()?;
    let contour = motion.surface.contour;
    if contour.enabled && !motion.vase.enabled && contour.minimum > s.height + 1e-6 {
        return Err("Quota minima del profilo Z superiore allo spessore dello strato.".into());
    }
    if motion.dimensions.slicing.radius() > s.volume.x.max(s.volume.y) {
        return Err("Raggio di chiusura maggiore del piatto.".into());
    }
    let widths = WallSettings::line_width_range(options.nozzle);
    let bridge = motion.surface.bridge;
    bridge.validate(options.nozzle)?;
    if (!bridge.thick || !motion.surface.external.thick)
        && !bridge.inherit_width
        && bridge.width.unwrap_or(options.nozzle) < s.height
    {
        return Err("Larghezza del ponte inferiore allo spessore dello strato.".into());
    }
    let first_height = motion.first_height.unwrap_or(s.height);
    let first_width = motion.first_width.unwrap_or(s.width);
    if !LayerHeights::RANGE.contains(&first_height)
        || !widths.contains(&first_width)
        || first_height > first_width
    {
        return Err("Primo strato non valido.".into());
    }
    for width in [
        motion.support.width,
        options.outer_width,
        options.inner_width,
        motion.surface.internal_width,
        motion.surface.top_width,
        motion.surface.sparse_width,
        (p.pattern == Infill::LockedZag)
            .then(|| motion.surface.zag.skin.line_width(options.nozzle)),
        (p.pattern == Infill::LockedZag)
            .then(|| motion.surface.zag.skeleton.line_width(options.nozzle)),
    ]
    .into_iter()
    .flatten()
    {
        if !widths.contains(&width)
            || width < s.height
            || (motion.support.raft_layers == 0
                && motion.first_width.is_none()
                && width < first_height)
        {
            return Err("Larghezza di estrusione incompatibile con lo strato.".into());
        }
    }
    if !(1..=10).contains(&p.walls)
        || p.density > 100
        || !(0.0..=180.).contains(&p.angle)
        || p.top > Process::MAX_SHELL_LAYERS
        || p.bottom > Process::MAX_SHELL_LAYERS
    {
        return Err("Parametri pareti, superfici o riempimento non validi.".into());
    }
    if !LayerHeights::RANGE.contains(&s.height) || !widths.contains(&s.width) || s.height > s.width
    {
        return Err("Larghezza di estrusione non valida per questo strato.".into());
    }
    Raft::new(s, options.nozzle, motion)
}

struct LayerInput {
    layer: Layer,
    width: f64,
    effective: WallSettings,
    correction: crate::dimensions::Correction,
}

impl LayerInput {
    fn geometry(&self, projected: Option<geo::MultiPolygon>) -> Result<Geometry, String> {
        let material = match projected {
            Some(m) => m,
            None => self.correction.slicing.material(&self.layer.contours)?,
        };
        Section::geometry(
            material,
            self.width,
            bead_pitch(self.width, self.layer.thickness),
            self.effective,
            self.correction,
        )
    }
}

// One-layer lookahead confirms a bore starting above the plate. The
// previous layer stores the original circle for runs longer than two.
struct PendingLayer {
    input: LayerInput,
    geometry: Geometry,
    index: usize,
    holes: crate::polyhole::Candidates,
}
impl PendingLayer {
    fn prepare(
        input: LayerInput,
        geometry: Geometry,
        config: crate::polyhole::Polyholes,
        index: usize,
    ) -> Self {
        let holes = crate::polyhole::Candidates::detect(&geometry.material, config, index == 0);
        Self {
            geometry,
            input,
            index,
            holes,
        }
    }

    fn finish(
        mut self,
        config: crate::polyhole::Polyholes,
    ) -> Result<(LayerInput, Geometry), String> {
        self.holes
            .replace(
                &mut self.geometry.material,
                config,
                self.input.effective.nozzle,
                self.index,
            )
            .map_err(|e| format!("Strato {}: {e}", self.index + 1))?;
        Ok((self.input, self.geometry))
    }
}

impl Job {
    pub fn prepare(mesh: &Mesh, s: Settings) -> Result<Self, String> {
        Self::prepare_with(mesh, s, Process::default())
    }
    pub fn prepare_with(mesh: &Mesh, s: Settings, p: Process) -> Result<Self, String> {
        Self::prepare_configured(mesh, s, p, WallSettings::default())
    }
    pub fn prepare_configured(
        mesh: &Mesh,
        s: Settings,
        p: Process,
        options: WallSettings,
    ) -> Result<Self, String> {
        Self::prepare_profile(mesh, s, p, options, Motion::default())
    }
    pub fn prepare_profile(
        mesh: &Mesh,
        s: Settings,
        p: Process,
        options: WallSettings,
        motion: Motion,
    ) -> Result<Self, String> {
        Self::prepare_instance(mesh, s, p, options, motion, 0, &[])
    }
    fn prepare_instance(
        mesh: &Mesh,
        s: Settings,
        mut p: Process,
        mut options: WallSettings,
        mut motion: Motion,
        object_index: usize,
        owners: &[geo::Polygon],
    ) -> Result<Self, String> {
        // Orca also computes the print footprint with default mesh settings
        // when a start macro references it. No hardware probing is performed.
        motion.probing.enabled |= motion.layer_changes.needs_mesh();
        let raft = validate_config(s, p, options, &motion)?;
        validate_nozzle(s.height, motion.first_height, options.nozzle)?;
        motion.details.normalize_tower();
        if options.scarf.scope != crate::scarf::Scope::None {
            motion.details.mark_scarf();
        }
        if motion.vase.enabled {
            // Derive an effective process for this job only. Disabling vase
            // mode must restore the user's original shells and infill.
            p.walls = 1;
            p.top = 0;
            p.density = 0;
            options.alternate_extra_wall = false;
            options.scarf.scope = crate::scarf::Scope::None;
            options.wipe_before_external_loop = false;
            options.wipe_on_loops = false;
            options.seam = Seam::Nearest;
            motion.retraction.layer_change = false;
            motion.surface.external.extra_perimeters = false;
            motion.surface.external.curled = false;
            motion.surface.contour.enabled = false;
        }
        // Classic skips the final gap collection pass on hollow parts.
        if p.density == 0 && options.generator == crate::walls::Generator::Classic {
            options.gap_fill = false;
        }
        motion.ratios[2] = if motion.other_ratios {
            options.gap_fill_flow_ratio
        } else {
            1.
        };
        let raised = raft.count > 0;
        let first_height = if raised {
            s.height
        } else {
            motion.first_height.unwrap_or(s.height)
        };
        let first_width = if raised {
            s.width
        } else {
            motion.first_width.unwrap_or(s.width)
        };
        let mut foundation = Vec::new();
        let mut footprint = crate::toolpath::adhesion::Footprint::new(&motion);
        let mut layers = Vec::<PrintLayer>::new();
        let mut wipe_routes = crate::toolpath::WipeRoutes::default();
        let external = motion.surface.external;
        let mut curl =
            (external.slowdown && external.curled).then(crate::toolpath::curl::State::default);
        let mut identical = 0;
        // The last section received may be far ahead of the layer being
        // emitted when planning across the full model.
        let mut repeats = Vec::new();
        let mut previous_plan = None;
        let mut reduced_layers = 0;
        let mut window = VecDeque::<Band>::new();
        // The shared infill lattice stays registered to the original
        // instance. The clipping polygons and per-body bounds do scale.
        let frames = crate::toolpath::origins::Frames::new(mesh, s.position, p, &motion);
        let source = mesh;
        let compensated = mesh.compensated(motion.material.scale());
        let mesh = compensated.as_ref().unwrap_or(mesh);
        motion.check_wrapping(mesh, s.position)?;
        let physical = mesh;
        let mut slicing_volume = s.volume;
        let rotated = mesh.oriented(motion.belt.pose())?;
        let mesh = rotated.as_ref().unwrap_or(mesh);
        let mut frame = if motion.belt.enabled {
            if !motion.bed.collisions().is_empty() {
                return Err("Volumi anticollisione 3D non disponibili sul nastro.".into());
            }
            motion
                .bed
                .check_model(physical, s.volume, s.position, motion.belt.open_y())?;
            let height = physical
                .triangles()
                .iter()
                .flatten()
                .map(|p| p[2] - physical.base())
                .fold(0., f64::max);
            if !s.volume.z.is_finite() || s.volume.z > 214_700. || height + raft.lift() > s.volume.z
            {
                return Err("Altezza del modello fuori volume.".into());
            }
            let max = motion.bed.bounds(s.volume).max();
            // Slice Z can span the whole length of a part laid along the belt.
            if rotated.is_some() {
                slicing_volume.z = 214_700.;
            }
            motion.retraction.kind = crate::travel::Hop::Normal;
            motion.gcode.arcs = gcode::ArcFitting::Disabled;
            Some(
                motion
                    .belt
                    .frame([max.x, max.y, s.volume.z])
                    .placed(physical, mesh, s.position, height),
            )
        } else {
            None
        };
        let belt_brim = !raised && motion.belt.brim(motion.adhesion);
        if belt_brim && motion.vase.enabled {
            return Err("Il brim sul nastro è incompatibile con la modalità vaso.".into());
        }
        let mut heights = motion.heights;
        if motion.material.z != 100. || motion.surface.contour.enabled || rotated.is_some() {
            // A compensated top normally falls between layer boundaries.
            // Orca selects the last layer by midpoint unless precision is requested.
            heights.precise.get_or_insert(false);
        }
        if heights.max == 0. {
            heights.max = options.nozzle * 0.75;
        }
        // Avoid growing a corrected layer beyond any of its active widths.
        heights.max = [
            options.outer_width,
            options.inner_width,
            motion.surface.internal_width,
            motion.surface.top_width,
            motion.surface.sparse_width,
            (p.pattern == Infill::LockedZag)
                .then(|| motion.surface.zag.skin.line_width(options.nozzle)),
            (p.pattern == Infill::LockedZag)
                .then(|| motion.surface.zag.skeleton.line_width(options.nozzle)),
            motion.support.width,
        ]
        .into_iter()
        .flatten()
        .fold(heights.max.min(s.width), f64::min);
        let mut planes = crate::slice::plan_layers(
            mesh,
            Volume {
                z: slicing_volume.z - raft.lift(),
                ..s.volume
            },
            s.position,
            s.height,
            first_height,
            heights,
            match &frame {
                Some(f) => crate::slice::LayerSpace::Belt(f),
                None => crate::slice::LayerSpace::Plate(&motion.bed),
            },
        )?;
        motion
            .bed
            .check_collision_model(mesh, s.position, raft.lift(), planes.extent)?;
        if motion.surface.contour.enabled {
            planes.contour(motion.surface.contour.minimum)?;
        }
        let mut leading_contacts = vec![];
        if motion.surface.contour.enabled || rotated.is_some() {
            let minimum = if motion.dimensions.contour != 0. || heights.precise == Some(true) {
                0.
            } else if options.generator == crate::walls::Generator::Arachne {
                let correction = -bead_pitch(0., s.height);
                let precise = options.precise_outer_wall
                    && options.sequence == crate::walls::Sequence::InnerOuter;
                options.min_feature_size * options.nozzle / 100.
                    + if precise { 2. * correction } else { correction }
            } else if options.detect_thin_wall {
                0.
            } else {
                let outer = options.outer_width.unwrap_or(s.width);
                crate::walls::short_width(outer, bead_pitch(outer, s.height))
            };
            reduced_layers += planes.trim_tip(mesh, minimum);
            if rotated.is_some() {
                let lead = planes.trim_lead(mesh, minimum);
                reduced_layers += lead.len();
                // Even a tip too thin for an object wall participates in the
                // belt contact footprint and sets the leading-edge cutoff.
                if belt_brim && lead.len() > 0 {
                    visit_layers(mesh, s.position, &lead, |layer, _| {
                        let material = motion.dimensions.slicing.material(&layer.contours)?;
                        leading_contacts.push((layer.top, layer.thickness, material));
                        Ok(())
                    })?;
                }
            }
        }
        let contour = if motion.surface.contour.enabled {
            Some(crate::contour::Index::new(
                mesh,
                s.position,
                motion.surface.contour,
            ))
        } else {
            None
        };
        let mut rotations = motion.rotations.schedule(&planes, p)?;
        rotations.align(&mut p, &mut motion.surface, mesh.instance_z);
        let mut vase = crate::toolpath::vase::Plan::new(&planes, p, &motion);
        let first_turn = vase.first;
        let bodies = frames.needs_bodies;
        let octree = p.pattern.octree() && (1..100).contains(&p.density);
        let adaptive = motion.surface.adaptive.mode != crate::surface::DensityMode::Disabled
            && p.pattern.supports_adaptive_density()
            && (1..100).contains(&p.density);
        let lightning = p.pattern == Infill::Lightning && (1..100).contains(&p.density);
        let mut plan_seams = false;
        let mut modifiers = crate::toolpath::seams::Modifiers::new(mesh, s.position);
        let mut align_paint = !motion.vase.enabled
            && p.walls > 0
            && planes.len() >= 6
            && modifiers.can_align_paint()
            && matches!(options.seam, Seam::Back | Seam::Aligned | Seam::AlignedBack);
        let precise =
            (mesh.seam_boxes().len() > 0 || !mesh.seam_paint().is_empty()) && !motion.vase.enabled;
        let mut paths = Paths {
            resonance: motion.rates.resonance && motion.surface.external.slowdown,
            fan_threshold: (motion.cooling.enabled && motion.cooling.bridges)
                .then_some(motion.cooling.threshold),
            vase: motion.vase.enabled,
            seams: Default::default(),
            adaptive: None,
            lightning: Default::default(),
            frames,
            octrees: Default::default(),
            smoothing: crate::toolpath::smoothing::Smoothing::new(
                motion.surface.smooth_factor,
                motion.dimensions.slicing.resolution,
            ),
            combination: Default::default(),
            rotations,
            tour: Default::default(),
            routes: Default::default(),
            solid_density: 100.,
            raft_layers: raft.count,
            raft_lift: raft.lift(),
            last: [0., 0.],
            nominal: s.width,
            sparse_pitch: bead_pitch(motion.surface.sparse_width.unwrap_or(s.width), s.height),
            surface: motion.surface,
            supported_bottom: motion.support.supports_bottom(),
            clearance: crate::toolpath::internal::Clearance::new(
                &planes,
                motion.surface,
                options.nozzle,
                p.density,
            ),
            sparse_below: None,
            second: Vec::new(),
            remaining: MAX_MOVES,
            moves: Vec::new(),
        };
        let mut section_budget = 2_000_000usize;
        let mut next = 0;
        // A directly exposed face can occur anywhere in the object, even
        // at 100% infill. Keep an extra neighbor for a partial last layer.
        let covered = p.bottom >= planes.len() || p.top >= planes.len();
        let depth = |count: usize, mm: f64| {
            if p.density == 100 || count == 0 {
                1
            } else {
                // Fully solid stacks only need adjacent faces and the
                // second neighbor for expansion. Do not retain hundreds
                // of layers for a deep HueForge floor on a thin model.
                let limit = if covered { 2 } else { planes.len() };
                count.max((mm / s.height).ceil() as usize + 1).min(limit)
            }
        };
        let above =
            depth(p.top, motion.surface.top.thickness) + usize::from(p.density < 100 && p.top > 0);
        let below = depth(p.bottom, motion.surface.bottom.thickness);
        let deep_shell = above > 21 || below > 20;
        let regional = motion.color.regional(mesh, motion.vase.enabled);
        let groups = crate::toolpath::combine::Groups::new(
            &planes,
            if regional {
                0.
            } else {
                motion.surface.combination_limit(p, options.nozzle, s.width)
            },
            raised,
            above,
            below,
        );
        let holes = motion.dimensions.polyholes;
        let counterbores = motion.surface.external.counterbore != crate::surface::Counterbore::None
            && !motion.vase.enabled;
        let mut pending: Option<PendingLayer> = None;
        // A twisted bore returns to its original orientation after five layers.
        // Cache geometry only, never the seam, support or infill moves.
        let mut cycle: [Option<(_, f64, Rc<Section>)>; 5] = std::array::from_fn(|_| None);
        let mut process = |input: LayerInput,
                           geometry: Option<Geometry>,
                           n: usize|
         -> Result<(), String> {
            let LayerInput {
                layer: _,
                width,
                mut effective,
                correction,
            } = input;
            let index = next;
            // Keep exposed ends at the default short-line threshold. The
            // effective setting is part of both section reuse keys.
            if effective.generator == crate::walls::Generator::Arachne
                && (index == 0 || index + 1 == n)
            {
                effective.min_length_factor = 0.5;
            }
            next += 1;
            let loops =
                if index == 0 && !raised && options.only_one_wall_first_layer && p.bottom > 0
                    || index + 1 == n && options.only_one_wall_top && p.top > 0
                {
                    1
                } else {
                    p.walls
                        + u8::from(
                            options.alternate_extra_wall
                                && (index + raft.count) % 2 == 1
                                && p.density > 0,
                        )
                };
            let plan = (loops, width, effective, correction);
            let thickness = input.layer.thickness;
            let same_shape = |section: &Section, h: f64| {
                (h - thickness).abs() < 1e-9
                    && section.matches(&input.layer.contours, geometry.as_ref())
            };
            let slot = &mut cycle[index % 5];
            let cached = if let Some(prev) = window.back()
                && previous_plan == Some(plan)
                && same_shape(&prev.section, prev.thickness)
            {
                identical += 1;
                Some(Rc::clone(&prev.section))
            } else {
                identical = 0;
                slot.as_ref().and_then(|(key, h, section)| {
                    (*key == plan && same_shape(section, *h)).then(|| Rc::clone(section))
                })
            };
            let fresh = cached.is_none();
            let section = if let Some(section) = cached {
                section
            } else {
                let mut geometry = match geometry {
                    Some(g) => g,
                    None => input
                        .geometry(None)
                        .map_err(|e| format!("Strato {}: {e}", index + 1))?,
                };
                if counterbores && let Some(lower) = window.back() {
                    geometry.bridge_counterbores(
                        &lower.section,
                        motion.surface,
                        effective,
                        width,
                        thickness,
                    );
                }
                let section = Rc::new(
                    Section::new(
                        input.layer.contours,
                        width,
                        bead_pitch(width, thickness),
                        loops,
                        effective,
                        if index == 0 && motion.first_width.is_some() {
                            None
                        } else {
                            motion.surface.internal_width
                        },
                        geometry,
                    )
                    .map_err(|e| format!("Strato {}: {e}", index + 1))?,
                );
                // A counterbore also depends on the preceding section. A
                // five-layer shape match alone cannot establish that.
                if !counterbores
                    && holes.enabled
                    && holes.twist
                    && section.retained_points() <= 25_000
                {
                    *slot = Some((plan, thickness, Rc::clone(&section)));
                }
                section
            };
            previous_plan = Some(plan);
            repeats.push(identical);
            reduced_layers += usize::from(section.reduced);
            window.push_back(Band {
                index,
                extra_solid: !motion.vase.enabled
                    && p.density < 100
                    && motion.extra_solid.contains(index + 1),
                top: input.layer.top,
                thickness: input.layer.thickness,
                section,
            });
            if identical == 0 {
                footprint.observe(
                    window.back().unwrap(),
                    motion.adhesion,
                    raised || motion.belt.enabled,
                    motion.dimensions.follow_brim,
                );
            }
            if index == 0 && p.walls > 0 && !motion.vase.enabled {
                plan_seams = crate::toolpath::seams::needed(&planes, &window[0]);
            }
            // Seam strings, body centering, cubic refinement below roofs and
            // support projection require upper sections before starting paths.
            let needs_model = belt_brim
                || regional
                || motion.support.enabled
                || bodies
                || octree
                || lightning
                || adaptive;
            if fresh && (needs_model || plan_seams || align_paint || deep_shell) {
                let retained = window.back().unwrap().section.retained_points();
                if let Some(left) = section_budget.checked_sub(retained) {
                    section_budget = left;
                } else if needs_model || deep_shell {
                    return Err("Troppe sezioni complesse da conservare.".into());
                } else {
                    // Resume streaming with local starts if keeping the full
                    // model just for seam alignment would exceed the budget.
                    plan_seams = false;
                    align_paint = false;
                }
            }
            if needs_model || plan_seams || align_paint {
                if next < n {
                    return Ok(());
                }
                if plan_seams {
                    paths.seams = crate::toolpath::seams::Plan::build(
                        mesh,
                        &planes,
                        s.position,
                        &window,
                        holes.enabled && holes.twist,
                    );
                }
                if align_paint {
                    modifiers.align_paint(&window, &planes);
                }
                if bodies {
                    paths.frames.index(&window)?;
                }
                if adaptive {
                    paths.prepare_density(&window, s.height)?;
                }
                if lightning {
                    paths.prepare_lightning(&window, p, s.height, above, below)?;
                }
                if octree {
                    paths.prepare_octrees(mesh, s, p, &window, above)?;
                }
            }
            let mut regions = if regional {
                Some(color::Regions::build(
                    mesh,
                    s.position,
                    &planes,
                    p,
                    &motion,
                    options.outer_width.unwrap_or(s.width),
                    &window,
                )?)
            } else {
                None
            };
            let supports = if motion.support.enabled {
                crate::toolpath::supports::plan(
                    &window,
                    s,
                    motion.support,
                    (motion.surface, p.bottom > 0),
                    crate::toolpath::supports::Annotations::new(
                        mesh,
                        s.position,
                        &planes,
                        motion.support.tree.enabled,
                    )?,
                    (&motion.bed, raft.lift()),
                    frame
                        .as_ref()
                        .and_then(|f| f.floor())
                        .map(|b| b.shifted(motion.belt.support_offset)),
                )?
            } else {
                Vec::new()
            };
            let mut brim = if belt_brim && let Some(floor) = frame.as_ref().and_then(|f| f.floor())
            {
                crate::toolpath::adhesion::belt::Plan::build(
                    &window,
                    &leading_contacts,
                    floor,
                    &motion,
                    first_width,
                    options.outer_width.unwrap_or(s.width),
                )?
            } else {
                None
            };
            if let Some(plan) = &mut brim {
                foundation = plan.prologue(&mut paths, &window)?;
            }
            let mut shells = crate::toolpath::supports::Batch::default();
            if let Some(base) = supports.first() {
                footprint.exclude_supports(base);
            }
            // Keep model indices relative to the STL for shell detection,
            // lookahead and caching, even with separate support-only layers.
            if raised && foundation.is_empty() {
                foundation = raft.generate(&mut paths, &window[0], supports.first(), s, &motion)?;
                if foundation.len() + n > crate::slice::MAX_LAYERS {
                    return Err("Troppi strati compreso il raft.".into());
                }
            }
            while layers.len() < n
                && (next == n || layers.len() + groups.lookahead(layers.len()) < next)
            {
                let i = layers.len();
                let band = &window[i - window[0].index];
                paths.solid_density = motion.dimensions.solid_density(i + raft.count);
                // Solid rasters repeat every two layers when the entry point
                // also matches. Still charge every move against the export limit.
                let reusable_curl = curl
                    .as_ref()
                    .is_none_or(|state| state.reusable(band, motion.cooling.ramp_layers));
                let moves = if !belt_brim && !regional && contour.is_none() && reusable_curl && !bodies && !groups.enabled() && !motion.support.enabled && motion.surface.ironing == Ironing::Off
                        && motion.surface.gap_target != GapTarget::TopBottom
                        && motion.surface.top_angle.is_none()
                        && !options.fuzzy.enabled()
                        && options.seam != Seam::Random
                        && p.density == 100
                        // Both layers and their immediate neighbors must have
                        // the same material. Never reuse the first/last face.
                        && i>=3 && i+1<n && repeats[i+1]>=4 && paths.seams.same(i,i-2)
                        && (!precise || modifiers.same(planes.mesh_z(i),planes.mesh_z(i-2)))
                        && paths.rotations.solid.get(i)==paths.rotations.solid.get(i-2)
                        && (!motion.avoid_crossing || i-2 >= motion.adhesion.skirt_layers())
                        && paths.solid_density == motion.dimensions.solid_density(i+raft.count-2)
                        && paths.second.is_empty()
                        && (!motion.surface.external.second || !layers[i-2].moves.iter().any(|m|m.role==Role::Bridge))
                        && layers[i - 2].moves[0].from == paths.last
                {
                    wipe_routes.repeat(i + paths.raft_layers);
                    let previous = &layers[i - 2].moves;
                    paths.charge(previous.len())?;
                    paths.last = previous.last().unwrap().to;
                    previous.clone()
                } else {
                    paths.nominal = if i == 0 { first_width } else { s.width };
                    if groups.enabled() {
                        paths.prepare_group(
                            &window,
                            &groups,
                            i,
                            p,
                            layers.last().map_or(&[], |l| &l.moves),
                        )?;
                    }
                    // The same section may be buried on one layer and exposed
                    // on another. Never put a ledge-specific plan in the cache.
                    let j = i - window[0].index;
                    let ledge = if !regional && options.only_one_wall_top && p.top > 0 && i + 1 < n
                    {
                        band.ledge(
                            j.checked_sub(1).map(|k| &window[k]),
                            &window[j + 1],
                            paths.nominal,
                            motion.surface,
                        )?
                    } else {
                        None
                    };
                    let band = ledge.as_ref().unwrap_or(band);
                    if precise {
                        modifiers.apply(&mut paths.seams, band, planes.mesh_z(i));
                    }
                    if let Some(plan) = &mut brim {
                        plan.layer(&mut paths, band, supports.get(i))?;
                    }
                    if let Some(support) = supports.get(i) {
                        let mut config = motion.support;
                        if i == 0 && !raised && motion.first_width.is_some() {
                            config.width = None
                        }
                        let prepared =
                            shells.take(&supports[i..], window.range(j..), s.width, motion.support);
                        paths.support(band, support, config, prepared)?;
                    }
                    let model_start = paths.moves.len();
                    let start = i.saturating_sub(below) - window[0].index;
                    if let Some(regions) = regions.as_mut() {
                        let end = (i + above + 1 - window[0].index).min(window.len());
                        regions.emit(
                            &mut paths,
                            &window,
                            start..end,
                            i,
                            p,
                            layers.last().map_or(&[], |layer| &layer.moves),
                        )?;
                    } else if i >= first_turn {
                        vase.turn(&mut paths, band, i + 1 == n)?;
                    } else {
                        // The upper face of a multi-layer vase floor is
                        // exposed inside the vessel, even with no top shell.
                        let floor = motion.vase.enabled && i > 0 && i + 1 == p.bottom.min(n);
                        let end = if floor { i + 1 } else { i + above + 1 };
                        paths.layer(
                            band,
                            window.range(start..(end - window[0].index).min(window.len())),
                            if floor { i + 1 } else { n },
                            if floor { Process { top: 1, ..p } } else { p },
                            motion.print_order,
                            layers.last().map_or(&[], |layer| &layer.moves),
                        )?;
                    }
                    if let Some(state) = &mut curl {
                        let lower = j.checked_sub(1).map(|k| &window[k]);
                        state.layer(&mut paths, model_start, band, lower, &motion)?;
                    }
                    if options.wipe_before_external_loop || options.wipe_on_loops && p.walls > 1 {
                        paths.seam_moves(band, model_start, p.walls)?;
                    }
                    if let Some(index) = &contour {
                        index.layer(
                            &mut paths,
                            model_start,
                            band,
                            planes.mesh_z(i),
                            band.top + raft.lift(),
                            slicing_volume.z,
                        )?;
                    }
                    if motion.avoid_crossing && i < first_turn {
                        // The adhesion pass replaces the entry move. Avoid
                        // routing it, the initial approach or support paths.
                        let skip_entry =
                            i == 0 || i < motion.adhesion.skirt_layers() || model_start > 0;
                        paths.route(
                            band,
                            window.get(i + 1 - window[0].index),
                            model_start + usize::from(skip_entry),
                            motion.max_detour,
                            motion.retraction.wipe.active().then_some(&mut wipe_routes),
                        )?;
                    }
                    if motion.retraction.enabled()
                        && motion.retraction.reduce_infill
                        && p.density > 0
                        && i > 0
                        && i + 1 < n
                    {
                        band.section.mark_internal(
                            &mut paths.moves,
                            &window[j - 1].section,
                            &window[j + 1].section,
                        );
                    }
                    if paths.moves.is_empty() {
                        return Err("Strato senza percorsi.".into());
                    }
                    Moves(std::mem::take(&mut paths.moves).into())
                };
                layers.push(PrintLayer {
                    z: band.top + raft.lift(),
                    thickness: band.thickness,
                    moves,
                    retractions: Vec::new(),
                });
                // Keep one previous section for reusing identical cross-sections.
                while window.len() > 1 && window[0].index + below <= i {
                    window.pop_front();
                }
            }
            Ok(())
        };
        let mut received = 0;
        let mut emit = |layer: Layer, n: usize, projected: Option<geo::MultiPolygon>| {
            let index = received;
            received += 1;
            let width = if index == 0 { first_width } else { s.width };
            let mut effective = options;
            if index == 0 && !raised {
                effective.min_bead_width = options.initial_layer_min_bead_width;
                if motion.first_width.is_some() {
                    effective.inner_width = None;
                    effective.outer_width = None;
                }
            }
            let correction = motion.dimensions.correction(index, raised, s.volume);
            let mut projected = projected;
            if index >= first_turn {
                effective.generator = crate::walls::Generator::Classic;
                effective.detect_thin_wall = false;
                effective.gap_fill = false;
                if layer.contours.len() > 1 || projected.is_some() {
                    let material = match projected {
                        Some(region) => region,
                        None => correction.slicing.material(&layer.contours)?,
                    };
                    projected = Some(crate::toolpath::vase::largest(material)?);
                }
            }
            let input = LayerInput {
                layer,
                width,
                effective,
                correction,
            };
            if projected.is_none() && !holes.enabled {
                return process(input, None, n);
            }
            let geometry = input
                .geometry(projected)
                .map_err(|e| format!("Strato {}: {e}", index + 1))?;
            if !holes.enabled {
                return process(input, Some(geometry), n);
            }
            let mut current = PendingLayer::prepare(input, geometry, holes, index);
            if let Some(mut previous) = pending.take() {
                previous.holes.link(&mut current.holes);
                let (input, geometry) = previous.finish(holes)?;
                process(input, Some(geometry), n)?;
            }
            if received == n {
                let (input, geometry) = current.finish(holes)?;
                process(input, Some(geometry), n)?;
            } else {
                pending = Some(current);
            }
            Ok(())
        };
        // A conical overhang depends on the fully modified layer above.
        // Ordinary jobs still stream sections directly to the wall planner.
        let mut projection =
            crate::dimensions::Projection::new(motion.dimensions.overhang, s.height);
        visit_layers(
            mesh,
            s.position,
            &planes,
            |layer, n| match &mut projection {
                Some(stack) => stack.push(layer, motion.dimensions.slicing),
                None => emit(layer, n, None),
            },
        )?;
        if let Some(stack) = projection {
            stack.finish(emit)?;
        }
        let base = foundation.len();
        if !foundation.is_empty() {
            foundation.append(&mut layers);
            layers = foundation;
        }
        if belt_brim
            && base > 0
            && let Some(frame) = &mut frame
        {
            let shift = (layers[0].thickness - layers[0].z).max(0.);
            frame.raise(shift);
            for layer in &mut layers {
                layer.z += shift;
            }
            wipe_routes.prepend(base);
        }
        let has_rim = vase.rim.is_some();
        if let Some(rim) = vase.rim {
            if layers.len() >= crate::slice::MAX_LAYERS {
                return Err("Troppi strati compresa la chiusura del vaso.".into());
            }
            layers.push(rim);
        }
        let bed_mesh = footprint.prepend(&mut paths, &mut layers, s, &motion, options, owners)?;
        motion
            .bed
            .check_paths(s.volume, &layers, options.fuzzy.enabled(), frame.as_ref())?;
        crate::travel::plan(
            &mut layers,
            &motion,
            options,
            s.volume,
            paths.remaining,
            &wipe_routes,
        )?;
        let mut paint = if regional {
            layers[base..]
                .iter()
                .map(|layer| {
                    layer
                        .moves
                        .iter()
                        .enumerate()
                        .filter(|(_, m)| m.extrude && m.filament != 0)
                        .map(|(movement, m)| color::Span {
                            movement,
                            filament: m.filament,
                            range: [0., 1.],
                        })
                        .collect()
                })
                .collect()
        } else {
            color::project(
                mesh,
                s.position,
                &planes,
                &layers[base..],
                p,
                motion.color,
                options.outer_width.unwrap_or(s.width),
            )?
        };
        if !paint.is_empty() && base > 0 {
            paint.splice(0..0, (0..base).map(|_| Vec::new()));
        }
        let mut job = Self {
            frame,
            paint,
            object_index,
            loads: Vec::new(),
            program: Default::default(),
            labels: gcode::Labels::new(source, s.position, &motion, object_index)
                .into_iter()
                .collect(),
            label_regions: Vec::new(),
            preview: gcode::Preview::new(mesh, s.position, &motion.details)?,
            bed_mesh,
            tower: crate::bed::TowerPreview::estimate(
                &motion,
                mesh,
                s,
                options.nozzle,
                layers.last().unwrap().z,
            ),
            reach_warnings: motion.bed.reach_warnings(
                &layers,
                s.volume,
                motion.gcode.extruder_offset,
            ),
            estimate: Default::default(),
            usage: Default::default(),
            physical_layers: layers.len() - usize::from(has_rim),
            layers,
            motion,
            scarf: options.scarf,
            reduced_layers,
            unused_boxes: modifiers.unused(),
            blocked_seam: modifiers.blocked,
            model_height: s.height,
            build_volume: s.volume,
            model_bounds: if frame.is_some() {
                physical.xy_bounds(s.position)
            } else {
                source.xy_bounds(s.position)
            },
            nozzle: options.nozzle,
        };
        job.check_auto_speed()?;
        job.prepare_loads()?;
        job.check_layer_changes()?;
        job.prepare_program(mesh, s)?;
        if !job.motion.bed.collisions().is_empty() {
            job.motion
                .bed
                .verify(job.motion.gcode.extruder_offset, &job.simulation_body())?;
        }
        Ok(job)
    }
    pub fn tower_preview(&self) -> Option<&crate::bed::TowerPreview> {
        self.tower.as_ref()
    }
    pub fn bed_mesh(&self) -> Option<crate::bed::BedMesh> {
        self.bed_mesh
    }
    pub fn warning(&self) -> Option<String> {
        let mut warnings = self.reach_warnings.clone();
        if self.frame.is_some() && self.motion.belt.purge {
            warnings.push("La torre a nastro è stimata nel piano materiali. Il G-code non include spurghi nel prisma.".into());
        }
        if self.frame.is_some() {
            warnings.push("Simulazione a nastro. Anteprima nel piano di taglio, G-code negli assi macchina. Il brim segue il nastro inclinato. I supporti sono ritagliati sul piano del nastro.".into());
        }
        if self.paint.iter().any(|layer| !layer.is_empty()) {
            warnings.push("Colori applicati in anteprima e nel piano materiali. Il G-code di simulazione rimane a utensile singolo.".into());
        }
        if let Some(tower) = self.tower_preview() {
            warnings.push(
                "Torre di spurgo solo in anteprima. I percorsi di spurgo non sono simulati.".into(),
            );
            warnings.extend(tower.conflicts.iter().map(|message| message.to_string()));
        }
        if let Some(message) = self.motion.support.base_warning() {
            warnings.push(message.into());
        }
        self.motion
            .details
            .warn(self.motion.temperature, &mut warnings);
        if self.motion.dynamics.load.active() && self.motion.material.density == 0. {
            warnings.push("Densità assente o nulla. Il carico stampato risulta nullo e i limiti di massa non sono verificabili.".into());
        }
        if let Some(mesh) = self.bed_mesh {
            if !mesh.usable() {
                warnings.push("Griglia di sondaggio vuota. Controlla margine e limiti XY.".into());
            } else if mesh.outside_plate {
                warnings.push(
                    "La griglia di sondaggio esce dal piatto o interseca una zona esclusa.".into(),
                );
            }
        }
        if self.reduced_layers > 0 {
            warnings.push(format!(
                "Pareti ridotte o dettagli esclusi in {} strati.",
                self.reduced_layers
            ));
        }
        if self.unused_boxes > 0 {
            warnings.push(format!(
                "Volumi di giunzione senza effetto: {}.",
                self.unused_boxes
            ));
        }
        if self.blocked_seam {
            warnings.push("Almeno un perimetro è interamente bloccato. Per quel perimetro si usa la giunzione automatica.".to_string());
        }
        (!warnings.is_empty()).then(|| warnings.join(" "))
    }
    pub fn painted(&self, layer: usize) -> &[color::Span] {
        self.paint.get(layer).map_or(&[], Vec::as_slice)
    }
    pub fn layers(&self) -> &[PrintLayer] {
        &self.layers
    }

    pub fn distance(&self, role: Role) -> f64 {
        self.layers
            .iter()
            .flat_map(|l| &l.moves)
            .filter(|m| m.role == role)
            .map(Move::path_length)
            // Compensated sum keeps totals stable across different travel
            // orders, including layers with many short corner segments.
            .fold((0., 0.), |(total, error), length| {
                let add = length - error;
                let next = total + add;
                (next, (next - total) - add)
            })
            .0
    }
}
