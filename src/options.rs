//! Shared parsing for local simulation settings and Orca-style option names.
use crate::{
    fuzzy::{Mode, Noise, Scope as Skin},
    job::{Infill, Process, Settings},
    scarf::{Amount, Scope},
    walls::{Generator, Seam, Sequence, WallSettings},
};

fn shell_layers(key: &str, v: &str) -> Result<usize, String> {
    v.parse::<usize>()
        .ok()
        .filter(|&n| n <= Process::MAX_SHELL_LAYERS)
        .ok_or_else(|| format!("Valore non valido per {key}: {v}"))
}

pub fn set_option(
    s: &mut Settings,
    p: &mut Process,
    w: &mut WallSettings,
    key: &str,
    v: &str,
) -> Result<(), String> {
    let error = || format!("Valore non valido per {key}: {v}");
    let decimal = || {
        v.parse::<f64>()
            .ok()
            .filter(|x| x.is_finite())
            .ok_or_else(error)
    };
    let pct = || v.trim_end_matches('%').parse::<f64>().map_err(|_| error());
    let integer = || v.trim_end_matches('%').parse::<u8>().map_err(|_| error());
    let flag = || parse_flag(key, v);
    match key {
        "layer_height" => s.height = decimal()?,
        "line_width" => s.width = decimal()?,
        "nozzle_diameter" => w.nozzle = decimal()?,
        "wall_loops" | "walls" => p.walls = integer()?,
        "sparse_infill_density" | "density" => p.density = integer()?,
        "top_shell_layers" | "top" => p.top = shell_layers(key, v)?,
        "bottom_shell_layers" | "bottom" => p.bottom = shell_layers(key, v)?,
        "infill_direction" | "angle" => p.angle = decimal()?,
        "sparse_infill_pattern" | "pattern" => p.pattern = v.parse()?,
        "wall_generator" => {
            w.generator = match v {
                "classic" => Generator::Classic,
                "arachne" => Generator::Arachne,
                _ => return Err(error()),
            }
        }
        "seam_position" => {
            w.seam = match v {
                "aligned" => Seam::Aligned,
                "aligned_back" => Seam::AlignedBack,
                "back" => Seam::Back,
                "random" => Seam::Random,
                "nearest" => Seam::Nearest,
                _ => return Err(error()),
            }
        }
        "min_feature_size" => w.min_feature_size = pct()?,
        "min_bead_width" => w.min_bead_width = pct()?,
        "initial_layer_min_bead_width" => w.initial_layer_min_bead_width = pct()?,
        "wall_transition_filter_deviation" => w.wall_transition_filter_deviation = pct()?,
        "wall_distribution_count" => {
            w.wall_distribution_count = v.trim_end_matches('%').parse().map_err(|_| error())?
        }
        "wall_maximum_deviation" => w.wall_maximum_deviation = decimal()?,
        "wall_transition_length" => w.wall_transition_length = pct()?,
        "wall_transition_angle" => w.wall_transition_angle = decimal()?,
        "wall_maximum_resolution" => w.wall_maximum_resolution = decimal()?,
        "min_length_factor" => w.min_length_factor = decimal()?,
        "gap_fill" => w.gap_fill = flag()?,
        "gap_fill_flow_ratio" => w.gap_fill_flow_ratio = decimal()?,
        "scarf_joint_speed" => {
            w.scarf.speed = Amount {
                value: pct()?,
                percent: v.ends_with('%'),
            }
        }
        "scarf_joint_flow_ratio" => w.scarf.flow = decimal()?,
        "staggered_inner_seams" => w.staggered_inner_seams = flag()?,
        _ => return set_region_wall(w, key, v),
    }
    Ok(())
}

pub(crate) fn set_region_wall(w: &mut WallSettings, key: &str, v: &str) -> Result<(), String> {
    let error = || format!("Valore non valido per {key}: {v}");
    let flag = || parse_flag(key, v);
    let pct = || {
        v.strip_suffix('%')
            .unwrap_or(v)
            .parse::<f64>()
            .map_err(|_| error())
    };
    let decimal = || {
        v.parse::<f64>()
            .ok()
            .filter(|x| x.is_finite())
            .ok_or_else(error)
    };
    match key {
        "wipe_before_external_loop" => w.wipe_before_external_loop = flag()?,
        "wipe_on_loops" => w.wipe_on_loops = flag()?,
        "wipe_inward" => w.wipe_inward = flag()?,
        "wipe_inward_distance" => {
            w.wipe_inward_distance = Amount {
                value: pct()?,
                percent: v.ends_with('%'),
            }
        }
        "fuzzy_skin" => {
            w.fuzzy.scope = match v {
                "disabled_fuzzy" => Skin::Off,
                "none" => Skin::Painted,
                "external" => Skin::External,
                "hole" => Skin::Hole,
                "all" => Skin::All,
                "allwalls" => Skin::AllWalls,
                _ => return Err(error()),
            }
        }
        "fuzzy_skin_mode" => {
            w.fuzzy.mode = match v {
                "displacement" => Mode::Displacement,
                "extrusion" => Mode::Extrusion,
                "combined" => Mode::Combined,
                _ => return Err(error()),
            }
        }
        "fuzzy_skin_noise_type" => {
            w.fuzzy.noise = match v {
                "classic" => Noise::Classic,
                "perlin" => Noise::Perlin,
                "billow" => Noise::Billow,
                "ridgedmulti" => Noise::RidgedMulti,
                "voronoi" => Noise::Voronoi,
                "ripple" => Noise::Ripple,
                _ => return Err(error()),
            }
        }
        "fuzzy_skin_first_layer" => w.fuzzy.first_layer = flag()?,
        "fuzzy_skin_thickness" => w.fuzzy.thickness = decimal()?,
        "fuzzy_skin_point_distance" => w.fuzzy.distance = decimal()?,
        "fuzzy_skin_scale" => w.fuzzy.scale = decimal()?,
        "fuzzy_skin_octaves" => w.fuzzy.octaves = v.parse().map_err(|_| error())?,
        "fuzzy_skin_persistence" => w.fuzzy.persistence = decimal()?,
        "fuzzy_skin_ripples_per_layer" => w.fuzzy.ripples = v.parse().map_err(|_| error())?,
        "fuzzy_skin_ripple_offset" => w.fuzzy.ripple_offset = pct()?,
        "fuzzy_skin_layers_between_ripple_offset" => {
            w.fuzzy.ripple_layers = v.parse().map_err(|_| error())?
        }
        "scarf_angle_threshold" => w.scarf.angle = v.parse().map_err(|_| error())?,
        "seam_slope_type" => {
            w.scarf.scope = match v {
                "none" => Scope::None,
                "external" => Scope::External,
                "all" => Scope::All,
                _ => return Err(error()),
            }
        }
        "seam_slope_inner_walls" => w.scarf.inner = flag()?,
        "seam_slope_conditional" => w.scarf.conditional = flag()?,
        "seam_slope_entire_loop" => w.scarf.entire = flag()?,
        "seam_slope_min_length" => w.scarf.length = v.parse::<f64>().map_err(|_| error())?,
        "seam_slope_steps" => w.scarf.steps = v.parse().map_err(|_| error())?,
        "seam_slope_start_height" => {
            w.scarf.start = Amount {
                value: pct()?,
                percent: v.ends_with('%'),
            }
        }
        "scarf_overhang_threshold" => w.scarf.overhang = pct()?,
        "seam_gap" => {
            w.seam_gap = if v.ends_with('%') {
                pct()?
            } else {
                v.parse::<f64>().map_err(|_| error())? * 100. / w.nozzle
            }
        }
        "overhang_reverse" => w.overhang_reverse = flag()?,
        "overhang_reverse_internal_only" => w.reverse_inner_only = flag()?,
        "overhang_reverse_threshold" | "min_width_top_surface" => {
            let amount = Amount {
                value: v
                    .strip_suffix('%')
                    .unwrap_or(v)
                    .parse()
                    .map_err(|_| error())?,
                percent: v.ends_with('%'),
            };
            if key == "min_width_top_surface" {
                w.min_width_top_surface = amount;
            } else {
                w.reverse_threshold = amount;
            }
        }
        "filter_out_gap_fill" => w.filter_out_gap_fill = v.parse().map_err(|_| error())?,
        "wall_sequence" => {
            w.sequence = match v {
                "inner wall/outer wall" | "inner-outer" => Sequence::InnerOuter,
                "outer wall/inner wall" | "outer-inner" => Sequence::OuterInner,
                "inner-outer-inner wall" | "inner-outer-inner" => Sequence::InnerOuterInner,
                _ => return Err(error()),
            }
        }
        "unsupported_wall_last" => w.unsupported_last = flag()?,
        "wall_direction" => {
            w.clockwise = match v {
                "cw" => true,
                "ccw" => false,
                _ => return Err(error()),
            }
        }
        "alternate_extra_wall" => w.alternate_extra_wall = flag()?,
        "only_one_wall_top" => w.only_one_wall_top = flag()?,
        "only_one_wall_first_layer" => w.only_one_wall_first_layer = flag()?,
        "is_infill_first" => w.infill_first = flag()?,
        "precise_outer_wall" => w.precise_outer_wall = flag()?,
        "detect_thin_wall" => w.detect_thin_wall = flag()?,
        _ => return Err(format!("Opzione non supportata: {key}")),
    }
    Ok(())
}

pub(crate) fn parse_flag(key: &str, v: &str) -> Result<bool, String> {
    match v {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(format!("Valore non valido per {key}: {v}")),
    }
}

impl Infill {
    /// Canonical process keys, also used in 3MF layer ranges.
    pub const CHOICES: &[(&str, Self)] = &[
        ("rectilinear", Self::Rectilinear),
        ("alignedrectilinear", Self::Aligned),
        ("grid", Self::Grid),
        ("zigzag", Self::ZigZag),
        ("crosszag", Self::CrossZag),
        ("lockedzag", Self::LockedZag),
        ("line", Self::Line),
        ("concentric", Self::Concentric),
        ("triangles", Self::Triangles),
        ("tri-hexagon", Self::Stars),
        ("cubic", Self::Cubic),
        ("adaptivecubic", Self::AdaptiveCubic),
        ("lightning", Self::Lightning),
        ("supportcubic", Self::SupportCubic),
        ("quartercubic", Self::QuarterCubic),
        ("honeycomb", Self::Honeycomb),
        ("crosshatch", Self::CrossHatch),
        ("3dhoneycomb", Self::Honeycomb3D),
        ("lateral-lattice", Self::LateralLattice),
        ("lateral-honeycomb", Self::LateralHoneycomb),
        ("gyroid", Self::Gyroid),
        ("tpmsd", Self::SchwarzD),
        ("tpmsfk", Self::FischerKoch),
        ("hilbertcurve", Self::Plane(crate::surface::Plane::Hilbert)),
        (
            "archimedeanchords",
            Self::Plane(crate::surface::Plane::Archimedean),
        ),
        (
            "octagramspiral",
            Self::Plane(crate::surface::Plane::Octagram),
        ),
    ];
}

impl std::str::FromStr for Infill {
    type Err = String;
    fn from_str(v: &str) -> Result<Self, String> {
        Self::CHOICES
            .iter()
            .find_map(|&(name, kind)| (name == v).then_some(kind))
            .ok_or_else(|| format!("Valore non valido per sparse_infill_pattern: {v}"))
    }
}

// Only settings that affect the current region can enter via layer_config_ranges.xml.
// Share units and parsing with normal process profiles.
pub(crate) fn set_infill(
    p: &mut Process,
    s: &mut crate::surface::Surface,
    nozzle: f64,
    key: &str,
    v: &str,
) -> Result<(), String> {
    let invalid = || format!("Valore non valido per {key}: {v}");
    let decimal = |text: &str| {
        text.parse::<f64>()
            .ok()
            .filter(|x| x.is_finite())
            .ok_or_else(invalid)
    };
    let bare = v.strip_suffix('%').unwrap_or(v);
    let amount = || {
        Ok::<_, String>(Amount {
            value: decimal(bare)?,
            percent: v.ends_with('%'),
        })
    };
    let width = || {
        let w = amount()?.resolve(nozzle);
        if w < 0. || !w.is_finite() {
            return Err(invalid());
        }
        Ok((w != 0.).then_some(w))
    };
    match key {
        "top_shell_layers" => p.top = shell_layers(key, v)?,
        "bottom_shell_layers" => p.bottom = shell_layers(key, v)?,
        "bridge_angle" => s.external.angle = decimal(v)?,
        "internal_bridge_angle" => s.bridge.angle = decimal(v)?,
        "relative_bridge_angle" => s.bridge.relative = parse_flag(key, v)?,
        "bridge_density" => s.external.density = decimal(bare)?,
        "counterbore_hole_bridging" => {
            s.external.counterbore = crate::surface::Counterbore::parse(v)?
        }
        "extra_perimeters_on_overhangs" => s.external.extra_perimeters = parse_flag(key, v)?,
        "detect_overhang_wall" => s.external.detect_walls = parse_flag(key, v)?,
        "bridge_line_width" => {
            s.bridge.width = width()?;
            s.bridge.inherit_width = s.bridge.width.is_none();
        }
        "sparse_infill_density" => p.density = bare.parse().map_err(|_| invalid())?,
        "sparse_infill_pattern" => {
            p.pattern = if v == "zig-zag" {
                Infill::Rectilinear
            } else {
                v.parse()?
            }
        }
        "zaa_enabled" => s.contour.enabled = parse_flag(key, v)?,
        "zaa_min_z" => s.contour.minimum = decimal(v)?,
        "zaa_minimize_perimeter_height" => s.contour.wall_angle = decimal(v)?,
        "zaa_dont_alternate_fill_direction" => s.contour.fixed_direction = parse_flag(key, v)?,
        "separated_infills" => s.separated_infills = parse_flag(key, v)?,
        "adaptive_infill_mode" | "adaptive_infill_gradient" => s.set_face(key, v)?,
        "adaptive_infill_interior_density" => s.adaptive.interior = decimal(bare)?,
        "lightning_overhang_angle" => s.lightning.overhang = decimal(v)?,
        "lightning_prune_angle" => s.lightning.prune = decimal(v)?,
        "lightning_straightening_angle" => s.lightning.straightening = decimal(v)?,
        "align_infill_direction_to_model" => s.align_to_model = parse_flag(key, v)?,
        "infill_direction" => p.angle = decimal(v)?,
        "solid_infill_direction" => s.solid_angle = Some(decimal(v)?),
        "sparse_infill_line_width" => s.sparse_width = width()?,
        "internal_solid_infill_line_width" => s.internal_width = width()?,
        "top_surface_line_width" => s.top_width = width()?,
        "infill_wall_overlap" => s.overlap = decimal(bare)?,
        "top_bottom_infill_wall_overlap" => s.face_overlap = decimal(bare)?,
        "infill_anchor" => s.anchor = amount()?,
        "infill_anchor_max" => s.anchor_max = amount()?,
        "fill_multiline" => s.multiline = v.parse().map_err(|_| invalid())?,
        "minimum_sparse_infill_area" => s.min_sparse_area = decimal(v)?,
        "infill_combination" => s.combine = parse_flag(key, v)?,
        "infill_combination_max_layer_height" => s.combine_height = amount()?,
        "gyroid_optimized" => s.gyroid_optimized = parse_flag(key, v)?,
        "sparse_infill_smooth_factor" => s.smooth_factor = decimal(bare)?,
        "infill_complete_top" => s.infill_complete_top = parse_flag(key, v)?,
        "symmetric_infill_y_axis" => s.zag.mirror = parse_flag(key, v)?,
        "infill_shift_step" => s.zag.shift = decimal(v)?,
        "lateral_lattice_angle_1" => s.lateral_lattice_angles[0] = decimal(v)?,
        "lateral_lattice_angle_2" => s.lateral_lattice_angles[1] = decimal(v)?,
        "infill_overhang_angle" => s.infill_overhang_angle = decimal(v)?,
        "skin_infill_depth" => s.zag.skin_depth = decimal(v)?,
        "infill_lock_depth" => s.zag.lock_depth = decimal(v)?,
        "skin_infill_density" => s.zag.skin.density = decimal(bare)?,
        "skeleton_infill_density" => s.zag.skeleton.density = decimal(bare)?,
        "skin_infill_line_width" => s.zag.skin.width = amount()?,
        "skeleton_infill_line_width" => s.zag.skeleton.width = amount()?,
        _ => return Err(invalid()),
    }
    Ok(())
}
