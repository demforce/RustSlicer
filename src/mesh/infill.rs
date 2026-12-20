//! Closed parameter modifiers in object coordinates, ordered as in the 3MF.
use super::{BTreeMap, LayerRange, MAX_FACES, Mesh, Point, Triangle};
use crate::{job::Process, surface::Surface};

#[derive(Debug, Clone, PartialEq)]
pub struct InfillVolume {
    pub faces: Vec<Triangle>,
    pub options: BTreeMap<String, String>,
}

impl InfillVolume {
    pub const OPTIONS: &[&str] = &[
        "outer_wall_filament_id",
        "inner_wall_filament_id",
        "sparse_infill_filament_id",
        "internal_solid_filament_id",
        "top_surface_filament_id",
        "bottom_surface_filament_id",
        "print_flow_ratio",
        "first_layer_flow_ratio",
        "small_area_infill_flow_compensation",
        "zaa_enabled",
        "zaa_min_z",
        "zaa_minimize_perimeter_height",
        "zaa_dont_alternate_fill_direction",
        "sparse_infill_density",
        "sparse_infill_pattern",
        "minimum_sparse_infill_area",
        "extra_solid_infills",
        "infill_combination",
        "infill_combination_max_layer_height",
        "separated_infills",
        "infill_direction",
        "infill_anchor",
        "infill_anchor_max",
        "fill_multiline",
        "gyroid_optimized",
        "symmetric_infill_y_axis",
        "infill_shift_step",
        "lateral_lattice_angle_1",
        "lateral_lattice_angle_2",
        "infill_overhang_angle",
        "sparse_infill_speed",
        "sparse_infill_flow_ratio",
        "sparse_infill_line_width",
        "adaptive_infill_mode",
        "adaptive_infill_gradient",
        "adaptive_infill_interior_density",
        "lightning_overhang_angle",
        "lightning_prune_angle",
        "lightning_straightening_angle",
        "sparse_infill_smooth_factor",
        "infill_complete_top",
        "skin_infill_depth",
        "infill_lock_depth",
        "skin_infill_density",
        "skeleton_infill_density",
        "skin_infill_line_width",
        "skeleton_infill_line_width",
        "top_color_penetration_layers",
        "bottom_color_penetration_layers",
        "top_shell_layers",
        "top_shell_thickness",
        "bottom_shell_layers",
        "bottom_shell_thickness",
        "ensure_vertical_shell_thickness",
        "top_surface_expansion",
        "top_surface_expansion_direction",
        "top_surface_expansion_margin",
        "internal_solid_infill_speed",
        "internal_solid_infill_flow_ratio",
        "internal_solid_infill_line_width",
        "internal_solid_infill_pattern",
        "solid_infill_direction",
        "align_infill_direction_to_model",
        "center_of_surface_pattern",
        "sparse_infill_rotate_template",
        "solid_infill_rotate_template",
        "top_surface_speed",
        "top_solid_infill_flow_ratio",
        "top_surface_line_width",
        "top_surface_pattern",
        "top_surface_fill_order",
        "top_surface_density",
        "top_layer_direction",
        "bottom_solid_infill_flow_ratio",
        "bottom_surface_pattern",
        "bottom_surface_fill_order",
        "bottom_surface_density",
        "bottom_layer_direction",
        "bridge_speed",
        "bridge_flow",
        "bridge_density",
        "bridge_line_width",
        "bridge_angle",
        "relative_bridge_angle",
        "internal_bridge_speed",
        "internal_bridge_flow",
        "internal_bridge_angle",
        "counterbore_hole_bridging",
        "detect_overhang_wall",
        "extra_perimeters_on_overhangs",
        "make_overhang_printable",
        "overhang_flow_ratio",
        "enable_overhang_speed",
        "slowdown_for_curled_perimeters",
        "overhang_1_4_speed",
        "overhang_2_4_speed",
        "overhang_3_4_speed",
        "overhang_4_4_speed",
        "ironing_type",
        "ironing_pattern",
        "ironing_speed",
        "ironing_flow",
        "ironing_spacing",
        "ironing_inset",
        "ironing_angle",
        "ironing_angle_fixed",
        "filament_ironing_speed",
        "filament_ironing_flow",
        "filament_ironing_spacing",
        "filament_ironing_inset",
        "hole_to_polyhole",
        "hole_to_polyhole_threshold",
        "hole_to_polyhole_twisted",
        "hole_to_polyhole_max_edges",
        "wall_loops",
        "outer_wall_line_width",
        "inner_wall_line_width",
        "wall_sequence",
        "wall_direction",
        "is_infill_first",
        "only_one_wall_first_layer",
        "only_one_wall_top",
        "alternate_extra_wall",
        "precise_outer_wall",
        "detect_thin_wall",
        "unsupported_wall_last",
        "outer_wall_speed",
        "inner_wall_speed",
        "gap_infill_speed",
        "small_perimeter_speed",
        "small_perimeter_threshold",
        "small_support_perimeter_speed",
        "small_support_perimeter_threshold",
        "outer_wall_flow_ratio",
        "inner_wall_flow_ratio",
        "gap_fill_flow_ratio",
        "filter_out_gap_fill",
        "infill_wall_overlap",
        "top_bottom_infill_wall_overlap",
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
        "scarf_joint_speed",
        "scarf_joint_flow_ratio",
        "wipe_before_external_loop",
        "wipe_on_loops",
        "wipe_inward",
        "wipe_inward_distance",
        "role_based_wipe_speed",
        "wipe_speed",
    ];

    pub(crate) fn shell_key(key: &str) -> bool {
        matches!(
            key,
            "top_shell_layers"
                | "top_shell_thickness"
                | "bottom_shell_layers"
                | "bottom_shell_thickness"
                | "ensure_vertical_shell_thickness"
                | "top_surface_expansion"
                | "top_surface_expansion_direction"
                | "top_surface_expansion_margin"
        )
    }

    pub fn value_limit(key: &str) -> usize {
        match key {
            "extra_solid_infills"
            | "sparse_infill_rotate_template"
            | "solid_infill_rotate_template" => 512,
            _ => 64,
        }
    }

    pub fn bridge_key(key: &str) -> bool {
        matches!(
            key,
            "bridge_speed"
                | "bridge_flow"
                | "bridge_density"
                | "bridge_line_width"
                | "bridge_angle"
                | "relative_bridge_angle"
                | "internal_bridge_speed"
                | "internal_bridge_flow"
                | "internal_bridge_angle"
                | "counterbore_hole_bridging"
                | "make_overhang_printable"
                | "extra_perimeters_on_overhangs"
                | "detect_overhang_wall"
                | "overhang_flow_ratio"
                | "enable_overhang_speed"
                | "slowdown_for_curled_perimeters"
                | "overhang_1_4_speed"
                | "overhang_2_4_speed"
                | "overhang_3_4_speed"
                | "overhang_4_4_speed"
        )
    }

    pub(crate) fn wipe_speed(key: &str) -> bool {
        matches!(key, "wipe_speed" | "role_based_wipe_speed")
    }

    pub(crate) fn shared_flow(key: &str) -> bool {
        matches!(key, "print_flow_ratio" | "first_layer_flow_ratio")
    }

    pub fn wall_key(key: &str) -> bool {
        Self::wipe_speed(key)
            || matches!(key, "outer_wall_filament_id" | "inner_wall_filament_id")
            || key == "wall_loops"
            || LayerRange::WALL_OPTIONS.contains(&key)
            || matches!(
                key,
                "scarf_joint_speed"
                    | "scarf_joint_flow_ratio"
                    | "detect_overhang_wall"
                    | "counterbore_hole_bridging"
                    | "extra_perimeters_on_overhangs"
                    | "bridge_speed"
                    | "bridge_flow"
                    | "bridge_line_width"
                    | "enable_overhang_speed"
                    | "slowdown_for_curled_perimeters"
                    | "overhang_flow_ratio"
                    | "overhang_1_4_speed"
                    | "overhang_2_4_speed"
                    | "overhang_3_4_speed"
                    | "overhang_4_4_speed"
                    | "outer_wall_speed"
                    | "inner_wall_speed"
                    | "gap_infill_speed"
                    | "small_perimeter_speed"
                    | "small_perimeter_threshold"
                    | "small_support_perimeter_speed"
                    | "small_support_perimeter_threshold"
                    | "outer_wall_flow_ratio"
                    | "inner_wall_flow_ratio"
                    | "gap_fill_flow_ratio"
                    | "infill_wall_overlap"
                    | "top_bottom_infill_wall_overlap"
            )
    }

    pub(crate) fn wall_settings(&self, local_bridges: bool) -> Result<Option<LayerRange>, String> {
        let mut settings = LayerRange::default();
        for (k, v) in &self.options {
            // Texture changes subdivide a bead, never the material section.
            if k.starts_with("zaa_")
                || Self::shared_flow(k)
                || Self::wall_key(k) && !k.starts_with("fuzzy_skin")
                || local_bridges
                    && matches!(
                        k.as_str(),
                        "sparse_infill_density"
                            | "bridge_angle"
                            | "relative_bridge_angle"
                            | "bridge_density"
                    )
            {
                settings.set(k, v)?;
            }
        }
        Ok((settings.walls.is_some() || !settings.options.is_empty()).then_some(settings))
    }

    fn validate(&self) -> Result<(), String> {
        if self.options.is_empty() {
            return Err("Modificatore di riempimento senza parametri.".into());
        }
        let mut p = Process::default();
        let mut s = Surface::default();
        let mut settings = LayerRange::default();
        for (key, value) in &self.options {
            if !Self::OPTIONS.contains(&key.as_str()) || value.len() > Self::value_limit(key) {
                return Err(format!(
                    "Opzione di riempimento locale non supportata: {key}"
                ));
            }
            match key.as_str() {
                "sparse_infill_rotate_template" | "solid_infill_rotate_template" => {
                    value
                        .parse::<crate::rotation::Template>()
                        .map_err(|e| format!("{key}: {e}"))?;
                }
                "align_infill_direction_to_model" => {
                    crate::options::set_infill(&mut p, &mut s, 0.4, key, value)?;
                }
                _ => settings.set(key, value)?,
            }
        }
        if settings.walls.is_some_and(|n| !(1..=10).contains(&n)) {
            return Err("Il numero di pareti locali deve essere compreso tra 1 e 10.".into());
        }
        let mut walls = crate::walls::WallSettings::default();
        settings.apply(&mut walls)?;
        walls.validate()?;

        if settings
            .options
            .keys()
            .any(|k| LayerRange::MOTION_OPTIONS.contains(&k.as_str()))
        {
            crate::profile::Deposition::new(&Default::default(), &Default::default())
                .apply_range(&settings, &mut p, 0.4)?;
        } else {
            settings.apply_infill(&mut p, &mut s, 0.4)?;
        }
        if p.pattern.octree() {
            return Err("Parametri di riempimento locale non supportati.".into());
        }
        Ok(())
    }
}

impl Mesh {
    pub fn infill_volumes(&self) -> &[InfillVolume] {
        &self.infill_volumes
    }
    pub fn set_infill_volumes(&mut self, mut volumes: Vec<InfillVolume>) -> Result<(), String> {
        if volumes.len() + self.negative_volumes.len() + self.support_volumes.len() > 4094
            || self.face_count()
                + self.support_volumes().map(|(_, f)| f.len()).sum::<usize>()
                + self.negative_volumes().map(<[_]>::len).sum::<usize>()
                + volumes.iter().map(|v| v.faces.len()).sum::<usize>()
                > MAX_FACES
        {
            return Err("Troppi volumi o facce di riempimento.".into());
        }
        for volume in &mut volumes {
            volume.validate()?;
            volume.faces = Self::validate(std::mem::take(&mut volume.faces))?.faces;
        }
        self.infill_volumes = volumes;
        Ok(())
    }

    pub(super) fn transform_infill(&self, transform: impl Fn(Point) -> Point) -> Vec<InfillVolume> {
        self.infill_volumes
            .iter()
            .map(|v| InfillVolume {
                options: v.options.clone(),
                faces: v.faces.iter().map(|face| face.map(&transform)).collect(),
            })
            .collect()
    }
}
