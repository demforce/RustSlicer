//! Object-relative height ranges from Metadata/layer_config_ranges.xml.
use super::{LayerHeightProfile, Mesh};
use crate::{job::Process, slice::LayerHeights, surface::Surface, walls::WallSettings};
use std::collections::BTreeMap;

const EPS: f64 = 1e-4;
pub const MAX_RANGES: usize = 4096;
const INVALID: &str = "Intervallo di altezza non valido.";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerRange {
    pub start: f64,
    pub end: f64,
    pub height: f64,
    pub walls: Option<u8>,
    /// Only whitelisted per-region settings are accepted by set_layer_ranges.
    pub options: BTreeMap<String, String>,
}

fn width(value: &str, nozzle: f64) -> Result<Option<f64>, String> {
    let n = value
        .strip_suffix('%')
        .unwrap_or(value)
        .parse::<f64>()
        .map_err(|_| INVALID)?;
    if !n.is_finite() || n < 0. {
        return Err(INVALID.into());
    }
    Ok((n > 0.).then_some(if value.ends_with('%') {
        n * nozzle / 100.
    } else {
        n
    }))
}

impl LayerRange {
    pub(crate) fn empty(&self) -> bool {
        self.end - self.start <= EPS
    }
    pub const OVERHANG_OPTIONS: &[&str] = &["make_overhang_printable"];
    pub const HOLE_OPTIONS: &[&str] = &[
        "hole_to_polyhole",
        "hole_to_polyhole_threshold",
        "hole_to_polyhole_twisted",
        "hole_to_polyhole_max_edges",
    ];
    pub const WALL_OPTIONS: &[&str] = &[
        "outer_wall_line_width",
        "inner_wall_line_width",
        "alternate_extra_wall",
        "only_one_wall_top",
        "only_one_wall_first_layer",
        "wall_sequence",
        "wall_direction",
        "precise_outer_wall",
        "detect_thin_wall",
        "unsupported_wall_last",
        "is_infill_first",
        "filter_out_gap_fill",
        "min_width_top_surface",
        "overhang_reverse",
        "overhang_reverse_internal_only",
        "overhang_reverse_threshold",
        "fuzzy_skin",
        "fuzzy_skin_mode",
        "fuzzy_skin_noise_type",
        "fuzzy_skin_first_layer",
        "fuzzy_skin_thickness",
        "fuzzy_skin_point_distance",
        "fuzzy_skin_scale",
        "fuzzy_skin_octaves",
        "fuzzy_skin_persistence",
        "fuzzy_skin_ripples_per_layer",
        "fuzzy_skin_ripple_offset",
        "fuzzy_skin_layers_between_ripple_offset",
        "wipe_before_external_loop",
        "wipe_on_loops",
        "wipe_inward",
        "wipe_inward_distance",
        "seam_gap",
        "seam_slope_type",
        "seam_slope_inner_walls",
        "seam_slope_start_height",
        "seam_slope_min_length",
        "seam_slope_entire_loop",
        "seam_slope_steps",
        "seam_slope_conditional",
        "scarf_angle_threshold",
        "scarf_overhang_threshold",
    ];
    /// A zero depth uses the corresponding shell count in the same region.
    pub const PAINT_OPTIONS: [&'static str; 2] = [
        "top_color_penetration_layers",
        "bottom_color_penetration_layers",
    ];

    /// One-based material slots. Zero keeps the inherited selection.
    pub const MATERIAL_OPTIONS: [&'static str; 6] = [
        "outer_wall_filament_id",
        "inner_wall_filament_id",
        "sparse_infill_filament_id",
        "internal_solid_filament_id",
        "top_surface_filament_id",
        "bottom_surface_filament_id",
    ];
    pub(crate) fn material(key: &str, text: &str) -> Result<u8, String> {
        text.parse::<u8>()
            .ok()
            .filter(|n| *n <= 64)
            .ok_or_else(|| format!("{key}: scegli 0 per ereditare o un filamento da 1 a 64."))
    }

    pub const INFILL_OPTIONS: &[&str] = &[
        "bridge_angle",
        "internal_bridge_angle",
        "relative_bridge_angle",
        "bridge_line_width",
        "bridge_density",
        "counterbore_hole_bridging",
        "detect_overhang_wall",
        "extra_perimeters_on_overhangs",
        "sparse_infill_density",
        "sparse_infill_pattern",
        "zaa_enabled",
        "zaa_min_z",
        "zaa_minimize_perimeter_height",
        "zaa_dont_alternate_fill_direction",
        "separated_infills",
        "adaptive_infill_mode",
        "adaptive_infill_gradient",
        "adaptive_infill_interior_density",
        "lightning_overhang_angle",
        "lightning_prune_angle",
        "lightning_straightening_angle",
        "infill_direction",
        "solid_infill_direction",
        "sparse_infill_line_width",
        "internal_solid_infill_line_width",
        "top_surface_line_width",
        "infill_wall_overlap",
        "top_bottom_infill_wall_overlap",
        "infill_anchor",
        "infill_anchor_max",
        "fill_multiline",
        "minimum_sparse_infill_area",
        "extra_solid_infills",
        "top_shell_layers",
        "bottom_shell_layers",
        "infill_combination",
        "infill_combination_max_layer_height",
        "gyroid_optimized",
        "sparse_infill_smooth_factor",
        "infill_complete_top",
        "symmetric_infill_y_axis",
        "infill_shift_step",
        "lateral_lattice_angle_1",
        "lateral_lattice_angle_2",
        "infill_overhang_angle",
        "skin_infill_depth",
        "infill_lock_depth",
        "skin_infill_density",
        "skeleton_infill_density",
        "skin_infill_line_width",
        "skeleton_infill_line_width",
    ];
    pub const SURFACE_OPTIONS: &[&str] = &[
        "top_surface_pattern",
        "bottom_surface_pattern",
        "internal_solid_infill_pattern",
        "top_surface_fill_order",
        "bottom_surface_fill_order",
        "center_of_surface_pattern",
        "top_shell_thickness",
        "bottom_shell_thickness",
        "ensure_vertical_shell_thickness",
        "top_surface_expansion_direction",
        "ironing_type",
        "ironing_pattern",
        "top_surface_density",
        "bottom_surface_density",
        "top_layer_direction",
        "bottom_layer_direction",
        "top_surface_expansion",
        "top_surface_expansion_margin",
        "ironing_angle_fixed",
        "ironing_spacing",
        "ironing_inset",
        "ironing_angle",
    ];
    pub const MOTION_OPTIONS: &[&str] = &[
        "outer_wall_speed",
        "inner_wall_speed",
        "gap_infill_speed",
        "sparse_infill_speed",
        "internal_solid_infill_speed",
        "top_surface_speed",
        "small_perimeter_threshold",
        "small_perimeter_speed",
        "small_support_perimeter_speed",
        "small_support_perimeter_threshold",
        "print_flow_ratio",
        "first_layer_flow_ratio",
        "outer_wall_flow_ratio",
        "inner_wall_flow_ratio",
        "gap_fill_flow_ratio",
        "sparse_infill_flow_ratio",
        "internal_solid_infill_flow_ratio",
        "top_solid_infill_flow_ratio",
        "bottom_solid_infill_flow_ratio",
        "bridge_speed",
        "bridge_flow",
        "internal_bridge_speed",
        "internal_bridge_flow",
        "overhang_flow_ratio",
        "enable_overhang_speed",
        "slowdown_for_curled_perimeters",
        "overhang_1_4_speed",
        "overhang_2_4_speed",
        "overhang_3_4_speed",
        "overhang_4_4_speed",
        "ironing_speed",
        "ironing_flow",
        "filament_ironing_speed",
        "filament_ironing_flow",
        "filament_ironing_spacing",
        "filament_ironing_inset",
        "role_based_wipe_speed",
        "wipe_speed",
        "scarf_joint_speed",
        "scarf_joint_flow_ratio",
        "small_area_infill_flow_compensation",
    ];
    pub(super) fn supported(key: &str) -> bool {
        matches!(key, "layer_height" | "wall_loops")
            || Self::OVERHANG_OPTIONS.contains(&key)
            || Self::HOLE_OPTIONS.contains(&key)
            || Self::WALL_OPTIONS.contains(&key)
            || Self::INFILL_OPTIONS.contains(&key)
            || Self::SURFACE_OPTIONS.contains(&key)
            || Self::MATERIAL_OPTIONS.contains(&key)
            || Self::PAINT_OPTIONS.contains(&key)
            || Self::MOTION_OPTIONS.contains(&key)
    }

    pub(super) fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        if !Self::supported(key) || value.len() > super::InfillVolume::value_limit(key) {
            return Err(INVALID.into());
        }
        match key {
            "layer_height" => self.height = value.parse().map_err(|_| INVALID)?,
            "wall_loops" => self.walls = Some(value.parse().map_err(|_| INVALID)?),
            _ => {
                self.options.insert(key.into(), value.into());
            }
        }
        Ok(())
    }

    pub(crate) fn apply_infill(
        &self,
        p: &mut Process,
        surface: &mut Surface,
        nozzle: f64,
    ) -> Result<(), String> {
        for (k, v) in &self.options {
            if k == "extra_solid_infills" {
                v.parse::<crate::solid_layers::SolidLayers>()
                    .map_err(|e: String| format!("{k}: {e}"))?;
            } else if Self::INFILL_OPTIONS.contains(&k.as_str()) {
                crate::options::set_infill(p, surface, nozzle, k, v)?;
            } else if Self::SURFACE_OPTIONS.contains(&k.as_str()) {
                surface.set_face(k, v)?;
            }
        }
        if p.density > 100 || !(0.0..=180.).contains(&p.angle) {
            return Err(INVALID.into());
        }
        surface.bridge.validate(nozzle)?;
        surface.validate()
    }

    pub(crate) fn apply(&self, options: &mut WallSettings) -> Result<(), String> {
        // Use the same option decoder as the process profile. Only the explicitly
        // allowed region options may be imported through a range.
        for (key, value) in &self.options {
            if !Self::supported(key) || value.len() > super::InfillVolume::value_limit(key) {
                return Err(INVALID.into());
            }
            match key.as_str() {
                "layer_height" | "wall_loops" => return Err(INVALID.into()),
                "outer_wall_line_width" => options.outer_width = width(value, options.nozzle)?,
                "inner_wall_line_width" => options.inner_width = width(value, options.nozzle)?,
                "make_overhang_printable" => {
                    crate::options::parse_flag(key, value)?;
                }
                k if Self::PAINT_OPTIONS.contains(&k) => {
                    if !value.parse::<i32>().is_ok_and(|n| n >= 0) {
                        return Err(format!(
                            "{k}: serve un numero intero di strati non negativo."
                        ));
                    }
                }
                k if Self::MATERIAL_OPTIONS.contains(&k) => {
                    Self::material(k, value)?;
                }
                k if Self::HOLE_OPTIONS.contains(&k) => {
                    crate::polyhole::Polyholes::default().set(k, value)?;
                }
                k if Self::INFILL_OPTIONS.contains(&k)
                    || Self::MOTION_OPTIONS.contains(&k)
                    || Self::SURFACE_OPTIONS.contains(&k) =>
                {
                    continue;
                }
                _ => crate::options::set_region_wall(options, key, value)?,
            }
        }
        Ok(())
    }
}

impl std::str::FromStr for LayerRange {
    type Err = String;
    fn from_str(line: &str) -> Result<Self, String> {
        let mut fields = line.split(',').map(str::trim);
        let mut number = || {
            fields
                .next()
                .ok_or(INVALID)?
                .parse::<f64>()
                .map_err(|_| INVALID)
        };
        let mut range = Self {
            start: number()?,
            end: number()?,
            height: number()?,
            ..Self::default()
        };
        let mut fields = fields.peekable();
        while let Some(field) = fields.next() {
            let (key, value) = field
                .split_once('=')
                .ok_or("Usa nome=valore dopo le tre quote dell’intervallo.")?;
            if key == "extra_solid_infills" {
                // In the CLI, commas also delimit entries in a layer list.
                let mut sequence = value.to_owned();
                while fields.peek().is_some_and(|s| !s.contains('=')) {
                    sequence.push(',');
                    sequence.push_str(fields.next().unwrap());
                    if sequence.len() > super::InfillVolume::value_limit(key) {
                        return Err(INVALID.into());
                    }
                }
                range.set(key, &sequence)?;
            } else {
                range.set(key, value)?;
            }
        }
        Ok(range)
    }
}

impl Mesh {
    pub fn layer_ranges(&self) -> &[LayerRange] {
        &self.ranges
    }

    pub fn set_layer_ranges(&mut self, mut ranges: Vec<LayerRange>) -> Result<(), String> {
        if ranges.len() > MAX_RANGES {
            return Err("Troppi intervalli di altezza.".into());
        }
        let mut defaults = None;
        for r in &ranges {
            if !(0.0..r.end).contains(&r.start)
                || !r.end.is_finite()
                || !LayerHeights::RANGE.contains(&r.height)
                || r.walls.is_some_and(|n| !(1..=10).contains(&n))
            {
                return Err(INVALID.into());
            }
            let mut wall = WallSettings::default();
            r.apply(&mut wall)?;
            wall.validate()?;
            if r.options
                .keys()
                .any(|k| LayerRange::MOTION_OPTIONS.contains(&k.as_str()))
            {
                defaults
                    .get_or_insert_with(|| {
                        crate::profile::Deposition::new(&crate::profile::Motion::default(), &wall)
                    })
                    .clone()
                    .apply_range(r, &mut Process::default(), wall.nozzle)?;
            } else {
                r.apply_infill(
                    &mut Process::default(),
                    &mut Surface::default(),
                    wall.nozzle,
                )?;
            }
        }
        ranges.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.end.total_cmp(&b.end)));
        if ranges
            .windows(2)
            .any(|p| p[0].start == p[1].start && p[0].end == p[1].end)
        {
            return Err("Intervallo di altezza duplicato.".into());
        }
        self.ranges = ranges;
        Ok(())
    }

    pub(crate) fn variable_layers(&self) -> bool {
        self.heights.is_some() || !self.ranges.is_empty()
    }

    /// Build the editable step curve without the explicit painted profile.
    /// The fixed first layer precedes all ranges, even one starting at zero.
    pub fn range_profile(&self, first: f64, nominal: f64) -> Result<LayerHeightProfile, String> {
        self.range_profile_at(self.height(), first, nominal)
    }

    pub(crate) fn range_profile_at(
        &self,
        extent: f64,
        first: f64,
        nominal: f64,
    ) -> Result<LayerHeightProfile, String> {
        if extent <= first {
            return Err("Modello più basso del primo strato.".into());
        }
        let mut points = vec![[0., first], [first, first]];
        let mut last = first;
        for r in &self.ranges {
            let lo = r.start.max(last);
            let hi = r.end.min(extent);
            if lo + EPS >= hi {
                continue;
            }
            if lo > last + EPS {
                points.extend([[last, nominal], [lo, nominal]]);
            }
            points.extend([[lo, r.height], [hi, r.height]]);
            last = hi;
        }
        if last < extent {
            points.extend([[last, nominal], [extent, nominal]]);
        }
        LayerHeightProfile::new(points)
    }
}
