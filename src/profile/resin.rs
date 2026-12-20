//! Offline SLA evaluation. Resin sections use their own height grid, exposure
//! schedule and display. No nozzle or filament settings enter this path.
mod hollow;
mod pad;
mod raster;
mod tree;
use super::Profile;
use crate::{
    dimensions::Dimensions,
    mesh::Mesh,
    slice::{Planes, Volume, visit_layers},
    slicing::{Slicing, SlicingMode},
};
use geo::{Area, BooleanOps, MultiPolygon};
use image::GrayImage;
use serde_json::{Value, json};

pub fn metadata(key: &str) -> bool {
    matches!(
        key,
        "default_sla_material_profile"
            | "default_sla_print_profile"
            | "sla_print_settings_id"
            | "sla_material_settings_id"
            | "material_colour"
            | "material_type"
            | "material_vendor"
            | "material_print_speed"
    )
}

pub fn supports(key: &str) -> bool {
    metadata(key)
        || matches!(
            key,
            "hollowing_enable"
                | "hollowing_min_thickness"
                | "hollowing_closing_distance"
                | "hollowing_quality"
                | "supports_enable"
                | "support_head_front_diameter"
                | "support_head_penetration"
                | "support_head_width"
                | "support_pillar_diameter"
                | "support_small_pillar_diameter_percent"
                | "support_max_bridges_on_pillar"
                | "support_pillar_connection_mode"
                | "support_buildplate_only"
                | "support_pillar_widening_factor"
                | "support_base_diameter"
                | "support_base_height"
                | "support_base_safety_distance"
                | "support_critical_angle"
                | "support_max_bridge_length"
                | "support_max_pillar_link_distance"
                | "support_object_elevation"
                | "support_points_density_relative"
                | "support_points_minimal_distance"
                | "pad_around_object"
                | "pad_around_object_everywhere"
                | "pad_brim_size"
                | "pad_enable"
                | "pad_max_merge_distance"
                | "pad_object_connector_penetration"
                | "pad_object_connector_stride"
                | "pad_object_connector_width"
                | "pad_object_gap"
                | "pad_wall_height"
                | "pad_wall_slope"
                | "pad_wall_thickness"
                | "bottle_cost"
                | "bottle_volume"
                | "bottle_weight"
                | "material_density"
                | "area_fill"
                | "display_height"
                | "display_width"
                | "fast_tilt_time"
                | "slow_tilt_time"
                | "initial_layer_height"
                | "faded_layers"
                | "min_exposure_time"
                | "max_exposure_time"
                | "min_initial_exposure_time"
                | "max_initial_exposure_time"
                | "exposure_time"
                | "initial_exposure_time"
                | "absolute_correction"
                | "relative_correction"
                | "relative_correction_x"
                | "relative_correction_y"
                | "relative_correction_z"
                | "material_correction"
                | "material_correction_x"
                | "material_correction_y"
                | "material_correction_z"
                | "elefant_foot_min_width"
                | "display_orientation"
                | "display_mirror_x"
                | "display_mirror_y"
                | "display_pixels_x"
                | "display_pixels_y"
                | "gamma_correction"
        )
}

pub struct Plan {
    pub report: Value,
    pub mask: Option<GrayImage>,
}

struct Input<'a>(&'a Profile);

fn numeric(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|v| v.is_finite())
}

impl<'a> Input<'a> {
    fn get(&self, key: &str) -> Option<&'a Value> {
        self.0
            .0
            .get(key)
            .map(|v| match v.as_array().map(Vec::as_slice) {
                Some([one]) => one,
                _ => v,
            })
    }
    fn text(&self, key: &str, default: &'a str) -> Result<&'a str, String> {
        match self.get(key) {
            None => Ok(default),
            Some(v) => v
                .as_str()
                .ok_or_else(|| format!("Testo SLA non valido per {key}.")),
        }
    }
    fn number(&self, key: &str, default: f64, min: f64, max: f64) -> Result<f64, String> {
        let Some(v) = self.get(key) else {
            return Ok(default);
        };
        numeric(v)
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(|| format!("Valore SLA fuori intervallo per {key}."))
    }
    fn integer(&self, key: &str, default: usize, min: usize, max: usize) -> Result<usize, String> {
        let n = self.number(key, default as f64, min as f64, max as f64)?;
        if n.fract() != 0. {
            return Err(format!("Intero richiesto per {key}."));
        }
        Ok(n as usize)
    }
    fn flag(&self, key: &str, default: bool) -> Result<bool, String> {
        match self.get(key) {
            None => Ok(default),
            Some(v) if *v == 1 || *v == "1" || *v == "true" || *v == true => Ok(true),
            Some(v) if *v == 0 || *v == "0" || *v == "false" || *v == false => Ok(false),
            _ => Err(format!("Valore booleano richiesto per {key}.")),
        }
    }
    fn exposure(&self, key: &str, default: f64, limit: f64) -> Result<f64, String> {
        let min = self.number(&format!("min_{key}"), 0., 0., 1e9)?;
        let max = self.number(&format!("max_{key}"), limit, 0., 1e9)?;
        let t = self.number(key, default, 0., 1e9)?;
        if !(min..=max).contains(&t) {
            return Err(format!("{key} fuori dai limiti della stampante."));
        }
        Ok(t)
    }
    // handle_legacy_sla maps element 0 to both X and Y, element 1 to Z.
    // Modern per-axis overrides have priority over individual legacy values.
    fn scale(&self, key: &str) -> Result<[f64; 3], String> {
        let legacy = match self.0.0.get(key) {
            None => vec![1., 1.],
            Some(v) => {
                let parts: Vec<_> = match v {
                    Value::Array(a) => a.iter().map(numeric).collect(),
                    Value::String(s) => {
                        s.split(',').map(|x| x.trim().parse::<f64>().ok()).collect()
                    }
                    _ => vec![],
                };
                if !(2..=3).contains(&parts.len())
                    || parts
                        .iter()
                        .any(|v| !v.is_some_and(|x| x > 0. && x <= 100.))
                {
                    return Err(format!("Correzione SLA non valida per {key}."));
                }
                parts.into_iter().flatten().collect()
            }
        };
        let axis = |name, default| self.number(&format!("{key}_{name}"), default, 1e-6, 100.);
        Ok([
            axis("x", legacy[0])?,
            axis("y", legacy[0])?,
            axis("z", legacy[1])?,
        ])
    }
    fn identifiers(&self) -> Result<Value, String> {
        let speed = self.text("material_print_speed", "fast")?;
        if !matches!(speed, "slow" | "fast") {
            return Err("material_print_speed richiede slow o fast.".into());
        }
        let mut info = json!({"material_type":self.text("material_type","Tough")?,
            "material_vendor":self.text("material_vendor","")?,
            "material_colour":self.text("material_colour","#29B2B2")?,
            "material_print_speed":speed,"expUserProfile":u8::from(speed=="slow")});
        for kind in ["material", "print"] {
            let default = format!("default_sla_{kind}_profile");
            let id = format!("sla_{kind}_settings_id");
            let name = self.text(&default, "")?;
            let selected = self.text(&id, "")?;
            info[default] = json!(name);
            info[id] = json!(if selected.is_empty() { name } else { selected });
        }
        Ok(info)
    }
}

impl Profile {
    /// Evaluate a centered, oriented solid. A requested mask uses one-based
    /// numbering to match the layer numbers in the report.
    pub fn resin_plan(&self, mesh: &Mesh, mask_layer: Option<usize>) -> Result<Plan, String> {
        let p = Input(self);
        if p.text("printer_technology", "SLA")? != "SLA" {
            return Err("Il piano resina richiede printer_technology SLA.".into());
        }
        let material = p.identifiers()?;
        let initial = p.exposure("initial_exposure_time", 15., 150.)?;
        let exposure = p.exposure("exposure_time", 10., 100.)?;
        let fade = p.integer("faded_layers", 10, 3, 20)?;
        let tilt_fast = p.number("fast_tilt_time", 5., 0., 1e9)?;
        let tilt_slow = p.number("slow_tilt_time", 8., 0., 1e9)?;
        let threshold = p.number("area_fill", 50., 0., 1e9)? * 0.01;
        let volume = Volume {
            x: p.number("display_width", 120., 1., 1000.)?,
            y: p.number("display_height", 68., 1., 1000.)?,
            z: p.number("printable_height", 100., 0.001, 214700.)?,
        };
        let screen = raster::Screen::new(&p, volume)?;
        let first = p.number("initial_layer_height", 0.3, 0.001, 10.)?;
        let step = p.number("layer_height", 0.2, 0.001, 10.)?;
        let bottle = p.number("bottle_volume", 1000., 50., 1e9)?;
        let density = p.number("material_density", 1., 0., 1e9)?;
        let weight = p.number("bottle_weight", 1., 0., 1e9)?;
        let price = p.number("bottle_cost", 0., 0., 1e9)?;
        let device = p.scale("relative_correction")?;
        let resin = p.scale("material_correction")?;
        let scale = std::array::from_fn(|i| device[i] * resin[i]);
        let scaled = mesh.compensated(scale);
        let model = scaled.as_ref().unwrap_or(mesh);
        let bounds = model.xy_bounds([0., 0.]);
        let center = bounds.center();
        let offset = [volume.x / 2. - center.x, volume.y / 2. - center.y];
        if bounds.width() > volume.x + 1e-6 || bounds.height() > volume.y + 1e-6 {
            return Err("Il modello supera lo schermo SLA.".into());
        }
        let pad_config = pad::Config::read(&p)?;
        let config = tree::Config::read(&p, &pad_config)?;
        let planes = Planes::resin(
            model,
            first,
            step,
            volume.z,
            pad_config.lift() + config.elevation,
        )?;
        if mask_layer.is_some_and(|n| !(1..=planes.len()).contains(&n)) {
            return Err(format!("Seleziona uno strato SLA da 1 a {}.", planes.len()));
        }
        let absolute = p.number("absolute_correction", 0., -1000., 1000.)?;
        let min_width = p.number("elefant_foot_min_width", 0.2, 0., 1000.)?;
        let dimensions = Dimensions {
            slicing: Slicing {
                mode: SlicingMode::Regular,
                closing_radius: Some(p.number("slice_closing_radius", 0.049, 0., 1000.)?),
                resolution: 0.,
            },
            contour: absolute,
            hole: -absolute,
            foot: p.number("elefant_foot_compensation", 0., 0., 1000.)?,
            layers: fade.min(planes.len()).saturating_sub(1).max(1),
            ..Default::default()
        };
        let cavity = hollow::Cavity::build(&p, model, offset, &planes, dimensions.slicing)?;
        let mut tree = tree::Tree::build(
            config,
            model,
            offset,
            &planes,
            dimensions.slicing,
            volume,
            &cavity,
        )?;
        let mut removed = 0.;
        let mut pad = pad::Pad::build(pad_config, model, offset, step, volume, tree.feet())?;
        let mut support_used = 0.;
        let mut mask = None;
        let mut pad_used = 0.;
        let mut layers = Vec::with_capacity(planes.len());
        let mut total = 0.;
        let mut fast_count = 0;
        let mut used = 0.;
        let delta = (initial - exposure) / (fade + 1) as f64;
        let mut current = initial;
        let mut previous = None;
        visit_layers(
            model,
            offset,
            &planes,
            dimensions.slicing,
            |layer, _, cut| {
                let i = layers.len();
                let correction = dimensions.correction(i, false, volume);
                let phase = pad.phase(layer.z);
                let state = (phase, tree.phase(layer.z), cavity.index(i));
                let (model_area, pad_area, support_area, void_area) =
                    if let Some((last, prior, shape, areas)) = &previous
                        && layer.contours == *last
                        && *prior == correction
                        && *shape == state
                        && mask_layer != Some(i + 1)
                    {
                        *areas
                    } else {
                        let mut solid_area = None;
                        let section = &if layer.contours.is_empty() {
                            MultiPolygon::empty()
                        } else {
                            let region = match cut {
                                Some(m) => m,
                                None => dimensions.slicing.material(&layer.contours)?,
                            };
                            let shell = if let Some(void) = cavity.section(i) {
                                solid_area = Some(
                                    correction
                                        .apply(region.clone(), min_width / 2.)?
                                        .0
                                        .unsigned_area(),
                                );
                                hollow::subtract(&region, void)
                            } else {
                                region
                            };
                            correction.apply(shell, min_width / 2.)?.0
                        };
                        let model_area = section.unsigned_area();
                        let mut base = pad.section(phase)?;
                        if !base.0.is_empty() {
                            base = correction.apply(base, min_width / 2.)?.0;
                            // Connector penetration overlaps the part. Expose that
                            // area once and charge it to the model, as in SLAPrintSteps.
                            if !section.0.is_empty() {
                                base = base.difference(section);
                            }
                        }
                        let pad_area = base.unsigned_area();
                        let mut supports = tree.section(layer.z)?;
                        if !supports.0.is_empty() {
                            supports = correction.apply(supports, min_width / 2.)?.0;
                            if !section.0.is_empty() {
                                supports = supports.difference(section);
                            }
                            if !base.0.is_empty() {
                                supports = supports.difference(&base);
                            }
                        }
                        let support_area = supports.unsigned_area();
                        if mask_layer == Some(i + 1) {
                            if !supports.0.is_empty() {
                                base = base.union(&supports);
                            }
                            mask = Some(if base.0.is_empty() {
                                screen.draw(section)?
                            } else if section.0.is_empty() {
                                screen.draw(&base)?
                            } else {
                                screen.draw(&section.union(&base))?
                            });
                        }
                        let areas = (
                            model_area,
                            pad_area,
                            support_area,
                            (solid_area.unwrap_or(model_area) - model_area).max(0.),
                        );
                        previous = Some((layer.contours, correction, state, areas));
                        areas
                    };
                let area = model_area + pad_area + support_area;
                let fast = area <= volume.x * volume.y * threshold;
                fast_count += usize::from(fast);
                let tilt = if fast { tilt_fast } else { tilt_slow };
                let light = if i < 3 {
                    initial
                } else if current > exposure {
                    current -= delta;
                    current
                } else {
                    exposure
                };
                let time = light + tilt;
                total += time;
                used += model_area * layer.thickness;
                removed += void_area * layer.thickness;
                support_used += support_area * layer.thickness;
                pad_used += pad_area * layer.thickness;
                layers.push(
                json!({"layer":i+1,"top_mm":layer.top,"height_mm":layer.thickness,
                "area_mm2":area,"cavity_mm2":void_area,"model_mm2":model_area,"pad_mm2":pad_area,"support_mm2":support_area,"fast":fast,"tilt_s":tilt,"exposure_s":light,"time_s":time}),
            );
                Ok(())
            },
        )?;
        if used <= 0. {
            return Err("Nessuna sezione SLA stampabile.".into());
        }
        let ml = (used + pad_used + support_used) / 1000.;
        let ignored: Vec<_> = self
            .0
            .keys()
            .filter(|k| {
                !supports(k)
                    && !matches!(
                        k.as_str(),
                        "printer_technology"
                            | "printable_height"
                            | "layer_height"
                            | "slice_closing_radius"
                            | "elefant_foot_compensation"
                    )
            })
            .collect();
        let report = json!({"mode":if cavity.enabled(){"sla_hollow_preview"}else{"sla_solid_preview"},"hollowing":cavity.report(removed),"cavity_mm3":removed,"ignored":ignored,"profile":material,
            "display":screen.report(),"scale":scale,"layers":layers,
            "time_s":total,"fast_layers":fast_count,"slow_layers":planes.len()-fast_count,
            "model_mm3":used,"pad_mm3":pad_used,"pad":pad.report(),"supports":tree.report(),"support_mm3":support_used,"resin_ml":ml,"mass_g":ml*density,"cost":ml/bottle*price,
            "bottle_fraction":ml/bottle,"bottle_weight_kg":weight,"bottle_volume_ml":bottle,
            "bottle_mass_difference_g":weight*1000.-density*bottle});
        Ok(Plan { report, mask })
    }
}
