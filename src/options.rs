//! Shared parsing for local simulation settings and Orca-style option names.
use crate::{
    fuzzy::{Mode, Noise, Scope as Skin},
    job::{Infill, Process, Settings},
    scarf::{Amount, Scope},
    walls::{Generator, Seam, Sequence, WallSettings},
};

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
    let shell_layers = || {
        v.parse::<usize>()
            .ok()
            .filter(|&n| n <= Process::MAX_SHELL_LAYERS)
            .ok_or_else(error)
    };
    let flag = || match v {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(error()),
    };
    match key {
        "layer_height" => s.height = decimal()?,
        "line_width" => s.width = decimal()?,
        "nozzle_diameter" => w.nozzle = decimal()?,
        "wall_loops" | "walls" => p.walls = integer()?,
        "sparse_infill_density" | "density" => p.density = integer()?,
        "top_shell_layers" | "top" => p.top = shell_layers()?,
        "bottom_shell_layers" | "bottom" => p.bottom = shell_layers()?,
        "infill_direction" | "angle" => p.angle = decimal()?,
        "sparse_infill_pattern" | "pattern" => {
            p.pattern = match v {
                "rectilinear" => Infill::Rectilinear,
                "alignedrectilinear" => Infill::Aligned,
                "grid" => Infill::Grid,
                "zigzag" => Infill::ZigZag,
                "crosszag" => Infill::CrossZag,
                "lockedzag" => Infill::LockedZag,
                "line" => Infill::Line,
                "concentric" => Infill::Concentric,
                "triangles" => Infill::Triangles,
                "tri-hexagon" => Infill::Stars,
                "cubic" => Infill::Cubic,
                "adaptivecubic" => Infill::AdaptiveCubic,
                "lightning" => Infill::Lightning,
                "supportcubic" => Infill::SupportCubic,
                "quartercubic" => Infill::QuarterCubic,
                "honeycomb" => Infill::Honeycomb,
                "crosshatch" => Infill::CrossHatch,
                "3dhoneycomb" => Infill::Honeycomb3D,
                "lateral-lattice" => Infill::LateralLattice,
                "lateral-honeycomb" => Infill::LateralHoneycomb,
                "gyroid" => Infill::Gyroid,
                "tpmsd" => Infill::SchwarzD,
                "tpmsfk" => Infill::FischerKoch,
                _ => Infill::Plane(crate::surface::Plane::parse(v).ok_or_else(error)?),
            }
        }
        "fuzzy_skin" => {
            w.fuzzy.scope = match v {
                "none" | "disabled_fuzzy" => Skin::Off,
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
        "wall_generator" => {
            w.generator = match v {
                "classic" => Generator::Classic,
                "arachne" => Generator::Arachne,
                _ => return Err(error()),
            }
        }
        "wipe_before_external_loop" => w.wipe_before_external_loop = flag()?,
        "wipe_on_loops" => w.wipe_on_loops = flag()?,
        "wipe_inward" => w.wipe_inward = flag()?,
        "wipe_inward_distance" => {
            w.wipe_inward_distance = Amount {
                value: pct()?,
                percent: v.ends_with('%'),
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
        "wall_sequence" => {
            w.sequence = match v {
                "inner wall/outer wall" | "inner-outer" => Sequence::InnerOuter,
                "outer wall/inner wall" | "outer-inner" => Sequence::OuterInner,
                "inner-outer-inner wall" | "inner-outer-inner" => Sequence::InnerOuterInner,
                _ => return Err(error()),
            }
        }
        "unsupported_wall_last" => w.unsupported_last = flag()?,
        "overhang_reverse" => w.overhang_reverse = flag()?,
        "overhang_reverse_internal_only" => w.reverse_inner_only = flag()?,
        "overhang_reverse_threshold" => {
            w.reverse_threshold = Amount {
                value: pct()?,
                percent: v.ends_with('%'),
            }
        }
        "wall_direction" => {
            w.clockwise = match v {
                "cw" => true,
                "ccw" => false,
                _ => return Err(error()),
            }
        }
        "min_feature_size" => w.min_feature_size = pct()?,
        "min_bead_width" => w.min_bead_width = pct()?,
        "initial_layer_min_bead_width" => w.initial_layer_min_bead_width = pct()?,
        "wall_transition_filter_deviation" => w.wall_transition_filter_deviation = pct()?,
        "wall_distribution_count" => w.wall_distribution_count = integer()?,
        "wall_maximum_deviation" => w.wall_maximum_deviation = decimal()?,
        "wall_transition_length" => w.wall_transition_length = pct()?,
        "wall_transition_angle" => w.wall_transition_angle = decimal()?,
        "wall_maximum_resolution" => w.wall_maximum_resolution = decimal()?,
        "min_length_factor" => w.min_length_factor = decimal()?,
        "gap_fill" => w.gap_fill = flag()?,
        "filter_out_gap_fill" => w.filter_out_gap_fill = decimal()?,
        "gap_fill_flow_ratio" => w.gap_fill_flow_ratio = decimal()?,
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
        "seam_slope_min_length" => w.scarf.length = decimal()?,
        "seam_slope_steps" => w.scarf.steps = v.parse().map_err(|_| error())?,
        "seam_slope_start_height" => {
            w.scarf.start = Amount {
                value: pct()?,
                percent: v.ends_with('%'),
            }
        }
        "scarf_angle_threshold" => w.scarf.angle = integer()?,
        "scarf_overhang_threshold" => w.scarf.overhang = pct()?,
        "scarf_joint_speed" => {
            w.scarf.speed = Amount {
                value: pct()?,
                percent: v.ends_with('%'),
            }
        }
        "scarf_joint_flow_ratio" => w.scarf.flow = decimal()?,
        "seam_gap" => {
            w.seam_gap = if v.ends_with('%') {
                pct()?
            } else {
                decimal()? * 100. / w.nozzle
            }
        }
        "alternate_extra_wall" => w.alternate_extra_wall = flag()?,
        "min_width_top_surface" => {
            w.min_width_top_surface = Amount {
                value: v
                    .strip_suffix('%')
                    .unwrap_or(v)
                    .parse()
                    .map_err(|_| error())?,
                percent: v.ends_with('%'),
            }
        }
        "only_one_wall_top" => w.only_one_wall_top = flag()?,
        "only_one_wall_first_layer" => w.only_one_wall_first_layer = flag()?,
        "is_infill_first" => w.infill_first = flag()?,
        "precise_outer_wall" => w.precise_outer_wall = flag()?,
        "detect_thin_wall" => w.detect_thin_wall = flag()?,
        "staggered_inner_seams" => w.staggered_inner_seams = flag()?,
        _ => return Err(format!("Opzione non supportata: {key}")),
    }
    Ok(())
}
