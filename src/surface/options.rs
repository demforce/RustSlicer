//! Shared parsing and editor values for solid fills and ironing.
use super::{
    Center, DensityMode, Gradient, Ironing, Order, Pattern, Plane, Surface, VerticalShell,
};

const VERTICAL: &[(&str, VerticalShell)] = &[
    ("none", VerticalShell::None),
    ("ensure_critical_only", VerticalShell::Critical),
    ("ensure_moderate", VerticalShell::Moderate),
    ("ensure_all", VerticalShell::All),
];
const DENSITY_MODES: &[(&str, DensityMode)] = &[
    ("disabled", DensityMode::Disabled),
    ("distance_warp", DensityMode::DistanceWarp),
    ("smooth_blend", DensityMode::SmoothBlend),
    ("stepped_shells", DensityMode::SteppedShells),
    ("lobes", DensityMode::Lobes),
    ("normal_z", DensityMode::NormalZ),
    ("normal_y", DensityMode::NormalY),
    ("normal_x", DensityMode::NormalX),
];
const GRADIENTS: &[(&str, Gradient)] = &[
    ("linear", Gradient::Linear),
    ("quadratic", Gradient::Quadratic),
    ("exponential", Gradient::Exponential),
];

const PATTERNS: &[(&str, Pattern)] = &[
    ("monotonic", Pattern::Monotonic),
    ("monotonicline", Pattern::MonotonicLine),
    ("rectilinear", Pattern::Rectilinear),
    ("alignedrectilinear", Pattern::Aligned),
    ("concentric", Pattern::Concentric),
    ("spiralinset", Pattern::SpiralInset),
    ("hilbertcurve", Pattern::Plane(Plane::Hilbert)),
    ("archimedeanchords", Pattern::Plane(Plane::Archimedean)),
    ("octagramspiral", Pattern::Plane(Plane::Octagram)),
];
const ORDERS: &[(&str, Order)] = &[
    ("default", Order::Default),
    ("inward", Order::Inward),
    ("outward", Order::Outward),
];
const DIRECTIONS: &[(&str, Order)] = &[
    ("inward_and_outward", Order::Default),
    ("inward", Order::Inward),
    ("outward", Order::Outward),
];
const CENTERS: &[(&str, Center)] = &[
    ("each_surface", Center::Surface),
    ("each_model", Center::Model),
    ("each_assembly", Center::Assembly),
];
const MODES: &[(&str, Ironing)] = &[
    ("no ironing", Ironing::Off),
    ("top", Ironing::Top),
    ("topmost", Ironing::Topmost),
    ("solid", Ironing::Solid),
];
const IRON_PATTERNS: &[(&str, bool)] = &[("rectilinear", false), ("concentric", true)];

fn choice<T: Copy>(values: &[(&str, T)], value: &str) -> Option<T> {
    values.iter().find(|x| x.0 == value).map(|x| x.1)
}

fn name<T: PartialEq>(values: &[(&str, T)], value: T) -> Option<String> {
    values.iter().find(|x| x.1 == value).map(|x| x.0.into())
}

impl Surface {
    pub fn choices(key: &str) -> Option<Vec<&'static str>> {
        fn keys<T>(table: &[(&'static str, T)]) -> Vec<&'static str> {
            table.iter().map(|x| x.0).collect()
        }
        Some(match key {
            "adaptive_infill_mode" => keys(DENSITY_MODES),
            "adaptive_infill_gradient" => keys(GRADIENTS),
            "top_surface_pattern" | "bottom_surface_pattern" | "internal_solid_infill_pattern" => {
                keys(PATTERNS)
            }
            "top_surface_fill_order" | "bottom_surface_fill_order" => keys(ORDERS),
            "center_of_surface_pattern" => keys(CENTERS),
            "ensure_vertical_shell_thickness" => keys(VERTICAL),
            "top_surface_expansion_direction" => keys(DIRECTIONS),
            "ironing_type" => keys(MODES),
            "ironing_pattern" => keys(IRON_PATTERNS),
            _ => return None,
        })
    }

    pub fn range_value(&self, key: &str) -> Option<String> {
        match key {
            "adaptive_infill_mode" => name(DENSITY_MODES, self.adaptive.mode),
            "adaptive_infill_gradient" => name(GRADIENTS, self.adaptive.gradient),
            "top_surface_pattern" => name(PATTERNS, self.top.pattern),
            "bottom_surface_pattern" => name(PATTERNS, self.bottom.pattern),
            "internal_solid_infill_pattern" => name(PATTERNS, self.internal),
            "top_surface_fill_order" => name(ORDERS, self.top.order),
            "bottom_surface_fill_order" => name(ORDERS, self.bottom.order),
            "center_of_surface_pattern" => name(CENTERS, self.center),
            "top_shell_thickness" => Some(self.top.thickness.to_string()),
            "bottom_shell_thickness" => Some(self.bottom.thickness.to_string()),
            "ensure_vertical_shell_thickness" => name(VERTICAL, self.vertical_shell),
            "top_surface_expansion_direction" => name(DIRECTIONS, self.expansion_direction),
            "ironing_type" => name(MODES, self.ironing),
            "ironing_pattern" => name(IRON_PATTERNS, self.concentric),
            "top_surface_density" => Some(format!("{}%", self.top.density)),
            "bottom_surface_density" => Some(format!("{}%", self.bottom.density)),
            "top_layer_direction" => Some(self.top_angle.unwrap_or(-1.).to_string()),
            "bottom_layer_direction" => Some(self.bottom_angle.unwrap_or(-1.).to_string()),
            "top_surface_expansion" => Some(self.top_expansion.to_string()),
            "top_surface_expansion_margin" => Some(self.expansion_margin.to_string()),
            "ironing_angle_fixed" => Some(u8::from(self.fixed).to_string()),
            "ironing_spacing" => Some(self.spacing.to_string()),
            "ironing_inset" => Some(self.inset.to_string()),
            "ironing_angle" => Some(self.angle.to_string()),
            _ => None,
        }
    }

    pub(crate) fn set_face(&mut self, key: &str, value: &str) -> Result<(), String> {
        let invalid = || format!("Valore non valido per {key}: {value}");
        let number = |v: &str| {
            v.parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or_else(invalid)
        };
        let direction = || {
            let a = number(value)?;
            if !(-1.0..=360.).contains(&a) {
                return Err(invalid());
            }
            Ok((a >= 0.).then_some(a))
        };
        let pattern = if value == "zig-zag" {
            "rectilinear"
        } else {
            value
        };
        let percent = || number(value.strip_suffix('%').unwrap_or(value));
        match key {
            "adaptive_infill_mode" => {
                self.adaptive.mode = choice(DENSITY_MODES, value).ok_or_else(invalid)?
            }
            "adaptive_infill_gradient" => {
                self.adaptive.gradient = choice(GRADIENTS, value).ok_or_else(invalid)?
            }
            "top_surface_pattern" => {
                self.top.pattern = choice(PATTERNS, pattern).ok_or_else(invalid)?
            }
            "bottom_surface_pattern" => {
                self.bottom.pattern = choice(PATTERNS, pattern).ok_or_else(invalid)?
            }
            "internal_solid_infill_pattern" => {
                self.internal = choice(PATTERNS, pattern).ok_or_else(invalid)?
            }
            "top_surface_fill_order" => {
                self.top.order = choice(ORDERS, value).ok_or_else(invalid)?
            }
            "bottom_surface_fill_order" => {
                self.bottom.order = choice(ORDERS, value).ok_or_else(invalid)?
            }
            "center_of_surface_pattern" => {
                self.center = choice(CENTERS, value).ok_or_else(invalid)?
            }
            "top_shell_thickness" => self.top.thickness = number(value)?,
            "bottom_shell_thickness" => self.bottom.thickness = number(value)?,
            "ensure_vertical_shell_thickness" => {
                self.vertical_shell = match value {
                    "0" => VerticalShell::Moderate,
                    "1" => VerticalShell::All,
                    _ => choice(VERTICAL, value).ok_or_else(invalid)?,
                }
            }
            "top_surface_expansion_direction" => {
                self.expansion_direction = choice(DIRECTIONS, value).ok_or_else(invalid)?
            }
            "ironing_type" => self.ironing = choice(MODES, value).ok_or_else(invalid)?,
            "ironing_pattern" => {
                self.concentric = choice(IRON_PATTERNS, pattern).ok_or_else(invalid)?
            }
            "top_surface_density" => self.top.density = percent()?,
            "bottom_surface_density" => self.bottom.density = percent()?,
            "top_layer_direction" => self.top_angle = direction()?,
            "bottom_layer_direction" => self.bottom_angle = direction()?,
            "top_surface_expansion" => self.top_expansion = number(value)?,
            "top_surface_expansion_margin" => self.expansion_margin = number(value)?,
            "ironing_angle_fixed" => {
                self.fixed = match value {
                    "0" | "false" => false,
                    "1" | "true" => true,
                    _ => return Err(invalid()),
                }
            }
            "ironing_spacing" => self.spacing = number(value)?,
            "ironing_inset" => self.inset = number(value)?,
            "ironing_angle" => self.angle = number(value)?.max(0.),
            _ => return Err(invalid()),
        }
        Ok(())
    }
}
