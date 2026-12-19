//! Automatic and painted supports, synchronized with object layers.
use crate::scarf::Amount;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BasePattern {
    Default,
    Rectilinear,
    Grid,
    Honeycomb,
    Lightning,
    Hollow,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Interface {
    Auto,
    Rectilinear,
    Interlaced,
    Concentric,
    Grid,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TreeStyle {
    Organic,
    Slim,
    Strong,
    Hybrid,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tree {
    pub enabled: bool,
    pub style: TreeStyle,
    pub critical_only: bool,
    pub max_bridge: f64,
    pub angle: f64,
    pub organic_angle: f64,
    pub slow_angle: f64,
    pub diameter: f64,
    pub organic_diameter: f64,
    pub distance: f64,
    pub organic_distance: f64,
    pub tip: f64,
    pub taper: f64,
    pub top_rate: f64,
    pub auto_brim: bool,
    pub brim: f64,
    pub walls: u8,
    pub infill: bool,
}
impl Default for Tree {
    fn default() -> Self {
        Self {
            enabled: false,
            style: TreeStyle::Organic,
            critical_only: false,
            max_bridge: 10.,
            angle: 40.,
            organic_angle: 40.,
            slow_angle: 25.,
            diameter: 5.,
            organic_diameter: 2.,
            distance: 5.,
            organic_distance: 1.,
            tip: 0.8,
            taper: 5.,
            top_rate: 30.,
            auto_brim: true,
            brim: 3.,
            walls: 0,
            infill: false,
        }
    }
}
impl Tree {
    fn valid(self) -> bool {
        [self.angle, self.organic_angle]
            .into_iter()
            .all(|v| (0.0..=60.).contains(&v))
            && [
                self.diameter,
                self.organic_diameter,
                self.distance,
                self.organic_distance,
            ]
            .into_iter()
            .all(|v| (1.0..=10.).contains(&v))
            && (10.0..=85.).contains(&self.slow_angle)
            && (0.1..=100.).contains(&self.tip)
            && (0.0..=15.).contains(&self.taper)
            && (5.0..=100.).contains(&self.top_rate)
            && (0.0..=100.).contains(&self.brim)
            && (0.0..=10000.).contains(&self.max_bridge)
            && self.walls <= 2
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Support {
    pub raft_layers: u8,
    pub raft_expansion: f64,
    pub raft_gap: f64,
    /// Preserve the requested raft gap. Other supports still follow model Z.
    pub independent_height: bool,
    pub tree: Tree,
    pub enabled: bool,
    pub manual: bool,
    pub snug: bool,
    pub plate_only: bool,
    pub skip_bridges: bool,
    pub remove_small: bool,
    pub enforce_layers: u16,
    /// Build plate rotation about the X and Y axes in degrees. Only
    /// used when detecting overhangs for automatic supports.
    pub tilt: [f64; 2],
    pub threshold: u8,
    pub overlap: Amount,
    pub expansion: f64,
    pub xy: f64,
    pub first_gap: f64,
    pub top_gap: f64,
    pub bottom_gap: f64,
    pub top_layers: u8,
    pub bottom_layers: i16,
    pub angle: f64,
    pub base: BasePattern,
    pub interface: Interface,
    pub spacing: f64,
    pub interface_spacing: f64,
    pub bottom_spacing: f64,
    pub width: Option<f64>,
    pub first_density: f64,
    pub first_expansion: f64,
    pub speed: f64,
    pub interface_speed: f64,
    pub flow: f64,
    pub interface_flow: f64,
    pub interface_loop: bool,
    pub ironing: bool,
    pub iron_concentric: bool,
    pub iron_flow: f64,
    pub iron_spacing: f64,
    pub small_threshold: f64,
    pub small_speed: Amount,
}

impl Default for Support {
    fn default() -> Self {
        Self {
            raft_layers: 0,
            raft_expansion: 1.5,
            raft_gap: 0.1,
            independent_height: true,
            tree: Tree::default(),
            enabled: false,
            manual: false,
            snug: false,
            plate_only: false,
            skip_bridges: false,
            remove_small: true,
            enforce_layers: 0,
            tilt: [0.; 2],
            threshold: 30,
            overlap: Amount {
                value: 50.,
                percent: true,
            },
            expansion: 0.,
            xy: 0.35,
            first_gap: 0.2,
            top_gap: 0.2,
            bottom_gap: 0.2,
            top_layers: 3,
            bottom_layers: 0,
            angle: 0.,
            base: BasePattern::Default,
            interface: Interface::Auto,
            spacing: 2.5,
            interface_spacing: 0.5,
            bottom_spacing: 0.5,
            width: None,
            first_density: 90.,
            first_expansion: 2.,
            speed: 80.,
            interface_speed: 80.,
            flow: 1.,
            interface_flow: 1.,
            interface_loop: false,
            ironing: false,
            iron_concentric: false,
            iron_flow: 10.,
            iron_spacing: 0.1,
            small_threshold: 0.,
            small_speed: Amount {
                value: 50.,
                percent: true,
            },
        }
    }
}

impl Support {
    // Resolve only after all profile fields have been read. Switching styles in
    // the editor must retain the selected pattern, including legacy aliases.
    pub(crate) fn effective_base(self) -> BasePattern {
        use BasePattern::*;
        match self.base {
            Hollow if !self.tree.enabled => Rectilinear,
            Lightning if !self.tree.enabled || self.tree.style == TreeStyle::Organic => Rectilinear,
            other => other,
        }
    }

    pub(crate) fn filled_branches(self) -> bool {
        match self.effective_base() {
            BasePattern::Default => self.tree.infill,
            BasePattern::Hollow => false,
            _ => true,
        }
    }

    pub fn base_warning(self) -> Option<&'static str> {
        if !self.enabled {
            return None;
        }
        if self.effective_base() != self.base {
            return Some(match self.base {
                BasePattern::Hollow => {
                    "Hollow non disponibile per i supporti normali. Si usa il motivo rettilineo."
                }
                _ => {
                    "Lightning non disponibile per i supporti normali e organici. Si usa il motivo rettilineo."
                }
            });
        }
        if self.tree.enabled
            && self.tree.style == TreeStyle::Organic
            && self.tree.walls > 1
            && self.filled_branches()
        {
            return Some(
                "Per avere due pareti sui supporti organici seleziona il motivo cavo o predefinito.",
            );
        }
        None
    }

    // At zero contact gap the underside rests directly on automatic
    // support, unless the selected policy deliberately leaves spans open.
    pub(crate) fn supports_bottom(&self) -> bool {
        self.enabled
            && !self.manual
            && self.top_gap == 0.
            && if self.tree.enabled {
                self.top_layers > 0 && self.tree.max_bridge == 0. && !self.tree.critical_only
            } else {
                !self.skip_bridges
            }
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if !(0.0..=100.).contains(&self.iron_flow) || (self.ironing && self.iron_flow == 0.) {
            return Err("Per stirare i supporti serve un flusso positivo fino al 100%.".into());
        }
        if !(0.0..=1.).contains(&self.iron_spacing)
            || !(0.0..=10000.).contains(&self.small_threshold)
            || !(0.0..=5000.).contains(&self.small_speed.value)
            || self.raft_layers > 100
            || !self.tree.valid()
            || self.tilt.iter().any(|angle| !(-89.0..=89.).contains(angle))
            || self.threshold > 90
            || self.enforce_layers > 5000
            || self.top_layers > 100
            || !(-1..=100).contains(&self.bottom_layers)
            || !(0.0..=100.).contains(&self.overlap.value)
            || !(0.0..=359.).contains(&self.angle)
            || !(1.0..=100.).contains(&self.first_density)
            || !(-100.0..=100.).contains(&self.expansion)
            || [self.xy, self.first_gap]
                .iter()
                .any(|d| !(0.0..=10.).contains(d))
            || [
                self.top_gap,
                self.bottom_gap,
                self.spacing,
                self.interface_spacing,
                self.bottom_spacing,
                self.first_expansion,
                self.raft_gap,
                self.raft_expansion,
            ]
            .iter()
            .any(|d| !(0.0..=100.).contains(d))
            || [self.speed, self.interface_speed]
                .iter()
                .any(|d| !(1.0..=5000.).contains(d))
            || [self.flow, self.interface_flow]
                .iter()
                .any(|d| !(0.01..=5.).contains(d))
        {
            return Err("Parametri dei supporti non validi.".into());
        }
        Ok(())
    }

    pub(crate) fn set(&mut self, key: &str, v: &str) -> Result<(), String> {
        let invalid = || format!("Valore non supportato per {key}: {v}");
        let flag = || match v {
            "1" | "true" => Ok(true),
            "0" | "false" => Ok(false),
            _ => Err(invalid()),
        };
        let number = || v.parse::<f64>().map_err(|_| invalid());
        let percent = || {
            v.strip_suffix('%')
                .unwrap_or(v)
                .parse::<f64>()
                .map_err(|_| invalid())
        };
        match key {
            "support_interface_loop_pattern" => self.interface_loop = flag()?,
            "support_ironing" => self.ironing = flag()?,
            "support_ironing_pattern" => {
                self.iron_concentric = match v {
                    "rectilinear" | "zig-zag" => false,
                    "concentric" => true,
                    _ => return Err(invalid()),
                }
            }
            "support_ironing_flow" => self.iron_flow = percent()?,
            "support_ironing_spacing" => self.iron_spacing = number()?,
            "small_support_perimeter_threshold" => self.small_threshold = number()?,
            "small_support_perimeter_speed" => {
                self.small_speed = Amount {
                    value: percent()?,
                    percent: v.ends_with('%'),
                }
            }
            "enable_support" => self.enabled = flag()?,
            "support_critical_regions_only" => self.tree.critical_only = flag()?,
            "max_bridge_length" => self.tree.max_bridge = number()?,
            "tree_support_branch_angle" => self.tree.angle = number()?,
            "tree_support_branch_angle_organic" => self.tree.organic_angle = number()?,
            "tree_support_angle_slow" => self.tree.slow_angle = number()?,
            "tree_support_branch_distance" => self.tree.distance = number()?,
            "tree_support_branch_distance_organic" => self.tree.organic_distance = number()?,
            "tree_support_branch_diameter" => self.tree.diameter = number()?,
            "tree_support_branch_diameter_organic" => self.tree.organic_diameter = number()?,
            "tree_support_branch_diameter_angle" => self.tree.taper = number()?,
            "tree_support_brim_width" => self.tree.brim = number()?,
            "tree_support_auto_brim" => self.tree.auto_brim = flag()?,
            "tree_support_wall_count" if v == "-1" => self.tree.walls = 0,
            "tree_support_wall_count" => self.tree.walls = v.parse().map_err(|_| invalid())?,
            "tree_support_with_infill" => self.tree.infill = flag()?,
            "tree_support_tip_diameter" => self.tree.tip = number()?,
            "tree_support_top_rate" => self.tree.top_rate = percent()?,
            "support_type" => {
                (self.tree.enabled, self.manual) = match v {
                    "normal(auto)" => (false, false),
                    "tree(auto)" | "hybrid(auto)" => (true, false),
                    "normal" | "normal(manual)" => (false, true),
                    "tree" | "tree(manual)" => (true, true),
                    _ => return Err(invalid()),
                }
            }
            "support_style" if self.tree.enabled => {
                self.tree.style = match v {
                    "default" | "organic" | "grid" | "snug" => TreeStyle::Organic,
                    "tree_slim" => TreeStyle::Slim,
                    "tree_strong" => TreeStyle::Strong,
                    "tree_hybrid" => TreeStyle::Hybrid,
                    _ => return Err(invalid()),
                };
            }
            "support_style" => {
                self.snug = match v {
                    "default" | "grid" => false,
                    "snug" => true,
                    _ => return Err(invalid()),
                }
            }
            "support_on_build_plate_only" => self.plate_only = flag()?,
            "bridge_no_support" => self.skip_bridges = flag()?,
            "support_remove_small_overhang" => self.remove_small = flag()?,
            "enforce_support_layers" => self.enforce_layers = v.parse().map_err(|_| invalid())?,
            "build_plate_tilt_x" => self.tilt[0] = number()?,
            "build_plate_tilt_y" => self.tilt[1] = number()?,
            "support_threshold_angle" => self.threshold = v.parse().map_err(|_| invalid())?,
            "support_threshold_overlap" => {
                self.overlap = Amount {
                    value: percent()?,
                    percent: v.ends_with('%'),
                }
            }
            "support_expansion" => self.expansion = number()?,
            "support_object_xy_distance" => self.xy = number()?,
            "support_object_first_layer_gap" => self.first_gap = number()?,
            "support_top_z_distance" => self.top_gap = number()?,
            "support_bottom_z_distance" => self.bottom_gap = number()?,
            "support_interface_top_layers" => self.top_layers = v.parse().map_err(|_| invalid())?,
            "support_interface_bottom_layers" => {
                self.bottom_layers = v.parse().map_err(|_| invalid())?
            }
            "support_angle" => self.angle = number()?,
            "support_base_pattern" => {
                self.base = match v {
                    "default" => BasePattern::Default,
                    "rectilinear" => BasePattern::Rectilinear,
                    "rectilinear-grid" => BasePattern::Grid,
                    "honeycomb" => BasePattern::Honeycomb,
                    "lightning" => BasePattern::Lightning,
                    "hollow" | "none" => BasePattern::Hollow,
                    _ => return Err(invalid()),
                }
            }
            "support_interface_pattern" => {
                self.interface = match v {
                    "auto" => Interface::Auto,
                    "rectilinear" => Interface::Rectilinear,
                    "rectilinear_interlaced" => Interface::Interlaced,
                    "grid" => Interface::Grid,
                    "concentric" => Interface::Concentric,
                    _ => return Err(invalid()),
                }
            }
            "support_base_pattern_spacing" => self.spacing = number()?,
            "support_interface_spacing" => self.interface_spacing = number()?,
            "support_bottom_interface_spacing" => self.bottom_spacing = number()?,
            "raft_layers" => self.raft_layers = v.parse().map_err(|_| invalid())?,
            "raft_expansion" => self.raft_expansion = number()?,
            "raft_contact_distance" => self.raft_gap = number()?,
            "independent_support_layer_height" => self.independent_height = flag()?,
            "raft_first_layer_density" => self.first_density = percent()?,
            "raft_first_layer_expansion" => self.first_expansion = number()?,
            "support_speed" => self.speed = number()?,
            "support_interface_speed" => self.interface_speed = number()?,
            "support_flow_ratio" => self.flow = number()?,
            "support_interface_flow_ratio" => self.interface_flow = number()?,
            _ => return Err(invalid()),
        }
        Ok(())
    }
}
