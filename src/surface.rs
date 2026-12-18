//! Solid-surface controls independent of the perimeter gap-fill switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapTarget {
    Nowhere,
    TopBottom,
    Everywhere,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ironing {
    Off,
    Top,
    Topmost,
    Solid,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    Hilbert,
    Archimedean,
    Octagram,
}
impl Plane {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "hilbertcurve" => Some(Self::Hilbert),
            "archimedeanchords" => Some(Self::Archimedean),
            "octagramspiral" => Some(Self::Octagram),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Center {
    Surface,
    Model,
    Assembly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    Plane(Plane),
    Rectilinear,
    Aligned,
    Monotonic,
    MonotonicLine,
    Concentric,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Default,
    Inward,
    Outward,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZagRows {
    pub density: f64,
    pub width: crate::scarf::Amount,
}

impl Default for ZagRows {
    fn default() -> Self {
        Self {
            density: 25.,
            width: crate::scarf::Amount {
                value: 100.,
                percent: true,
            },
        }
    }
}

impl ZagRows {
    pub(crate) fn line_width(self, nozzle: f64) -> f64 {
        if self.width.value == 0. {
            1.125 * nozzle
        } else {
            self.width.resolve(nozzle)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zag {
    pub mirror: bool,
    pub shift: f64,
    pub skin_depth: f64,
    pub lock_depth: f64,
    pub skin: ZagRows,
    pub skeleton: ZagRows,
}

impl Default for Zag {
    fn default() -> Self {
        Self {
            mirror: false,
            shift: 0.4,
            skin_depth: 2.,
            lock_depth: 1.,
            skin: ZagRows::default(),
            skeleton: ZagRows::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    pub density: f64,
    pub pattern: Pattern,
    pub order: Order,
    pub thickness: f64,
}
impl Default for Face {
    fn default() -> Self {
        Self {
            density: 100.,
            pattern: Pattern::Monotonic,
            order: Order::Default,
            thickness: 0.,
        }
    }
}
/// Treatment of the first layer above a stepped through-hole.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Counterbore {
    #[default]
    None,
    Partial,
    Sacrificial,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExternalBridge {
    pub counterbore: Counterbore,
    pub second: bool,
    pub thick: bool,
    pub angle: f64,
    pub density: f64,
    pub flow: f64,
    pub detect_walls: bool,
    pub extra_perimeters: bool,
    pub wall_flow: f64,
    pub slowdown: bool,
    pub curled: bool,
    pub speeds: [crate::scarf::Amount; 4],
}
impl Default for ExternalBridge {
    fn default() -> Self {
        Self {
            counterbore: Counterbore::None,
            second: false,
            thick: false,
            angle: 0.,
            density: 100.,
            flow: 1.,
            detect_walls: true,
            extra_perimeters: false,
            wall_flow: 1.,
            slowdown: true,
            curled: false,
            speeds: [crate::scarf::Amount {
                value: 0.,
                percent: false,
            }; 4],
        }
    }
}

/// How aggressively to reinforce sloped walls around the sparse core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerticalShell {
    None,
    Critical,
    Moderate,
    #[default]
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeFilter {
    Standard,
    Limited,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InternalBridge {
    pub filter: BridgeFilter,
    pub second: bool,
    pub thick: bool,
    pub width: Option<f64>,
    pub inherit_width: bool,
    pub angle: f64,
    pub relative: bool,
    pub density: f64,
    pub flow: f64,
    pub base_speed: f64,
    pub speed: crate::scarf::Amount,
}
impl Default for InternalBridge {
    fn default() -> Self {
        Self {
            filter: BridgeFilter::Standard,
            second: false,
            thick: true,
            width: None,
            inherit_width: false,
            angle: 0.,
            relative: false,
            density: 100.,
            flow: 1.,
            base_speed: 25.,
            speed: crate::scarf::Amount {
                value: 150.,
                percent: true,
            },
        }
    }
}
impl InternalBridge {
    pub(crate) fn fixed_angle(self) -> Option<f64> {
        (!self.relative && self.angle > 0.).then_some(self.angle)
    }

    pub fn validate(self, nozzle: f64) -> Result<(), String> {
        if self.width.is_some_and(|x| !(0.01..=nozzle).contains(&x))
            || !(0.0..=180.).contains(&self.angle)
            || !(10.0..=125.).contains(&self.density)
            || !(0.01..=2.).contains(&self.flow)
            || !(1.0..=5000.).contains(&self.base_speed)
            || (self.speed.value != 0. && !(1.0..=5000.).contains(&self.speed.value))
        {
            return Err("Parametri ponte interno non validi.".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DensityMode {
    Disabled,
    DistanceWarp,
    SmoothBlend,
    SteppedShells,
    Lobes,
    NormalZ,
    NormalY,
    NormalX,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gradient {
    Linear,
    Quadratic,
    Exponential,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Adaptive {
    pub mode: DensityMode,
    pub interior: f64,
    pub gradient: Gradient,
}

impl Default for Adaptive {
    fn default() -> Self {
        Self {
            mode: DensityMode::Disabled,
            interior: 5.,
            gradient: Gradient::Linear,
        }
    }
}

/// Angles from the vertical. Each is converted to a lateral distance
/// using the configured layer height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lightning {
    pub overhang: f64,
    pub prune: f64,
    pub straightening: f64,
}

impl Default for Lightning {
    fn default() -> Self {
        Self {
            overhang: 45.,
            prune: 45.,
            straightening: 45.,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    pub contour: crate::contour::ContourZ,
    pub vertical_shell: VerticalShell,
    pub adaptive: Adaptive,
    pub lightning: Lightning,
    pub top_expansion: f64,
    pub expansion_margin: f64,
    /// Default grows both the outer edge and the edges of holes.
    pub expansion_direction: Order,
    pub bridge: InternalBridge,
    pub external: ExternalBridge,
    pub top: Face,
    pub bottom: Face,
    pub internal: Pattern,
    pub detect_narrow: bool,
    pub top_width: Option<f64>,
    pub sparse_width: Option<f64>,
    pub internal_width: Option<f64>,
    pub bottom_angle: Option<f64>,
    pub align_to_model: bool,
    pub separated_infills: bool,
    pub zag: Zag,
    pub infill_complete_top: bool,
    pub lateral_lattice_angles: [f64; 2],
    pub infill_overhang_angle: f64,
    pub gyroid_optimized: bool,
    pub combine: bool,
    pub combine_height: crate::scarf::Amount,
    pub min_sparse_area: f64,
    pub multiline: u8,
    pub center: Center,
    pub calibration_order: bool,
    pub smooth_factor: f64,
    pub anchor: crate::scarf::Amount,
    pub anchor_max: crate::scarf::Amount,
    pub overlap: f64,
    pub face_overlap: f64,
    pub gap_target: GapTarget,
    pub solid_angle: Option<f64>,
    pub top_angle: Option<f64>,
    pub ironing: Ironing,
    pub concentric: bool,
    pub flow: f64,
    pub spacing: f64,
    pub inset: f64,
    pub speed: f64,
    pub angle: f64,
    pub fixed: bool,
}
impl Default for Surface {
    fn default() -> Self {
        Self {
            contour: Default::default(),
            vertical_shell: VerticalShell::default(),
            bridge: InternalBridge::default(),
            external: ExternalBridge::default(),
            top_expansion: 0.,
            expansion_margin: 0.,
            expansion_direction: Order::Default,
            top: Face {
                pattern: Pattern::MonotonicLine,
                ..Face::default()
            },
            bottom: Face::default(),
            internal: Pattern::Monotonic,
            detect_narrow: true,
            top_width: None,
            sparse_width: None,
            internal_width: None,
            bottom_angle: None,
            align_to_model: false,
            separated_infills: false,
            zag: Zag::default(),
            infill_complete_top: false,
            lateral_lattice_angles: [-45., 45.],
            adaptive: Adaptive::default(),
            lightning: Lightning::default(),
            infill_overhang_angle: 60.,
            gyroid_optimized: false,
            combine: false,
            combine_height: crate::scarf::Amount {
                value: 100.,
                percent: true,
            },
            min_sparse_area: 0.,
            multiline: 1,
            center: Center::Surface,
            calibration_order: false,
            smooth_factor: 0.,
            anchor: crate::scarf::Amount {
                value: 400.,
                percent: true,
            },
            anchor_max: crate::scarf::Amount {
                value: 20.,
                percent: false,
            },
            overlap: 15.,
            face_overlap: 25.,
            gap_target: GapTarget::Nowhere,
            solid_angle: None,
            top_angle: None,
            ironing: Ironing::Off,
            concentric: false,
            flow: 10.,
            spacing: 0.1,
            inset: 0.,
            speed: 20.,
            angle: 0.,
            fixed: false,
        }
    }
}
impl Surface {
    pub(crate) fn ironing_height(&self, layer: f64, nozzle: f64) -> f64 {
        layer * self.flow * 0.01 * self.spacing / nozzle
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        self.contour.validate()?;
        let ext = self.external;
        if !(10.0..=125.).contains(&ext.density)
            || !(0.0..=180.).contains(&ext.angle)
            || !(0.01..=2.).contains(&ext.flow)
            || !(0.01..=2.).contains(&ext.wall_flow)
            || ext.speeds.iter().any(|a| !(0.0..=5000.).contains(&a.value))
        {
            return Err("Parametri ponte esterno o sbalzo non validi.".into());
        }
        let zag = self.zag;
        if !(0.0..=10.).contains(&zag.shift)
            || [
                zag.skin_depth,
                zag.lock_depth,
                zag.skin.density,
                zag.skeleton.density,
            ]
            .iter()
            .any(|a| !(0.0..=100.).contains(a))
            || [zag.skin.width, zag.skeleton.width]
                .iter()
                .any(|a| !a.value.is_finite() || a.value < 0.)
        {
            return Err("Parametri del riempimento a zig zag non validi.".into());
        }
        if !(1.0..=100.).contains(&self.adaptive.interior) {
            return Err("adaptive_infill_interior_density deve essere tra 1% e 100%.".into());
        }
        let angles = self.lightning;
        for (key, angle) in [
            ("lightning_overhang_angle", angles.overhang),
            ("lightning_prune_angle", angles.prune),
            ("lightning_straightening_angle", angles.straightening),
        ] {
            if !(5.0..=85.).contains(&angle) {
                return Err(format!("{key} deve essere tra 5° e 85°."));
            }
        }
        if !(15.0..=75.).contains(&self.infill_overhang_angle) {
            return Err("infill_overhang_angle deve essere tra 15° e 75°.".into());
        }
        if self
            .lateral_lattice_angles
            .iter()
            .any(|a| !(-75.0..=75.).contains(a))
        {
            return Err(
                "Le inclinazioni del reticolo laterale devono essere tra −75° e 75°.".into(),
            );
        }
        if !(0.0..=100.).contains(&self.smooth_factor) {
            return Err("sparse_infill_smooth_factor deve essere tra 0 e 100%.".into());
        }
        if !(1..=10).contains(&self.multiline) {
            return Err("fill_multiline deve essere un intero da 1 a 10.".into());
        }
        if !(0.0..=1000.).contains(&self.top_expansion)
            || !(0.0..=10.).contains(&self.expansion_margin)
            || !(0.0..=100.).contains(&self.top.density)
            || !(10.0..=100.).contains(&self.bottom.density)
            || !(0.0..=1000.).contains(&self.top.thickness)
            || !(0.0..=1000.).contains(&self.bottom.thickness)
            || !(0.0..=1e6).contains(&self.min_sparse_area)
            || !(0.0..=1000.).contains(&self.anchor_max.value)
            || !(0.0..=1000.).contains(&self.anchor.value)
            || !(0.0..=1000.).contains(&self.combine_height.value)
            || !(0.0..=100.).contains(&self.overlap)
            || !(0.0..=100.).contains(&self.face_overlap)
        {
            return Err("Densità, sovrapposizione o spessore dei gusci non validi.".into());
        }
        if !(0.0..=100.).contains(&self.flow)
            || !(0.01..=1.).contains(&self.spacing)
            || !(0.0..=100.).contains(&self.inset)
            || !(1.0..=5000.).contains(&self.speed)
            || !(0.0..=359.).contains(&self.angle)
            || [self.solid_angle, self.top_angle, self.bottom_angle]
                .into_iter()
                .flatten()
                .any(|a| !(0.0..=360.).contains(&a))
        {
            return Err("Angolo o parametri stiratura non validi.".into());
        }
        Ok(())
    }
}
