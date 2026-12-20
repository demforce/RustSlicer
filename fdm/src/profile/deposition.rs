//! Region-scoped parts of the process. Machine, filament and firmware
//! settings remain shared, regardless of how many Z ranges are present.
use super::{Motion, Surface, WallSettings};
use crate::{
    flow::SmallArea,
    mesh::LayerRange,
    scarf::{Amount, Scarf},
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Deposition {
    /// Per-feature overrides carried by the same region as the flow.
    /// An unbound zero is resolved when the offline plan is requested.
    pub materials: [u8; 6],
    pub surface: Surface,
    pub scarf: Scarf,
    pub wipe: crate::travel::Wipe,
    pub wall_wipe: crate::travel::WallWipe,
    pub small_area: SmallArea,
    pub speed: [f64; 7],
    pub ratios: [f64; 7],
    pub flow: f64,
    pub first_flow: f64,
    pub small_perimeter_speed: Amount,
    pub threshold: f64,
    pub small_support_speed: Amount,
    pub small_support_threshold: f64,
    pub ironing_process: crate::surface::IroningValues,
    pub gap_fill: bool,
}

enum Field<'a> {
    Number(&'a mut f64),
    Percent(&'a mut f64),
    Amount(&'a mut Amount),
    Flag(&'a mut bool),
}

impl Deposition {
    pub fn new(m: &Motion, w: &WallSettings) -> Self {
        let mut ratios = m.ratios;
        ratios[2] = w.gap_fill_flow_ratio;
        Self {
            materials: m.details.region_materials,
            surface: m.surface,
            scarf: w.scarf,
            wipe: m.retraction.wipe,
            wall_wipe: crate::travel::WallWipe::new(w, None),
            small_area: m.small_area.clone(),
            speed: m.speed,
            ratios,
            flow: m.flow,
            first_flow: m.first_flow,
            small_perimeter_speed: m.small_perimeter_speed,
            threshold: w.small_perimeter_threshold,
            small_support_speed: m.support.small_speed,
            small_support_threshold: m.support.small_threshold,
            ironing_process: m
                .details
                .ironing_process
                .for_profile(m.filament_ironing, &m.surface),
            gap_fill: w.gap_fill,
        }
    }

    fn field(&mut self, key: &str) -> Option<Field<'_>> {
        use Field::*;
        let s = &mut self.surface;
        Some(match key {
            "wipe_speed" => Amount(&mut self.wipe.speed),
            "role_based_wipe_speed" => Flag(&mut self.wipe.role_speed),
            "outer_wall_speed" => Number(&mut self.speed[0]),
            "inner_wall_speed" => Number(&mut self.speed[1]),
            "gap_infill_speed" => Number(&mut self.speed[2]),
            "sparse_infill_speed" => Number(&mut self.speed[3]),
            "internal_solid_infill_speed" => Number(&mut self.speed[4]),
            "top_surface_speed" => Number(&mut self.speed[5]),
            "small_support_perimeter_threshold" => Number(&mut self.small_support_threshold),
            "small_support_perimeter_speed" => Amount(&mut self.small_support_speed),
            "slowdown_for_curled_perimeters" => Flag(&mut s.external.curled),
            "small_perimeter_threshold" => Number(&mut self.threshold),
            "small_perimeter_speed" => Amount(&mut self.small_perimeter_speed),
            "print_flow_ratio" => Number(&mut self.flow),
            "first_layer_flow_ratio" => Number(&mut self.first_flow),
            "outer_wall_flow_ratio" => Number(&mut self.ratios[0]),
            "inner_wall_flow_ratio" => Number(&mut self.ratios[1]),
            "gap_fill_flow_ratio" => Number(&mut self.ratios[2]),
            "sparse_infill_flow_ratio" => Number(&mut self.ratios[3]),
            "internal_solid_infill_flow_ratio" => Number(&mut self.ratios[4]),
            "top_solid_infill_flow_ratio" => Number(&mut self.ratios[5]),
            "bottom_solid_infill_flow_ratio" => Number(&mut self.ratios[6]),
            "bridge_speed" => Number(&mut s.bridge.base_speed),
            "bridge_flow" => Number(&mut s.external.flow),
            "internal_bridge_speed" => Amount(&mut s.bridge.speed),
            "internal_bridge_flow" => Number(&mut s.bridge.flow),
            "overhang_flow_ratio" => Number(&mut s.external.wall_flow),
            "enable_overhang_speed" => Flag(&mut s.external.slowdown),
            "overhang_1_4_speed" => Amount(&mut s.external.speeds[0]),
            "overhang_2_4_speed" => Amount(&mut s.external.speeds[1]),
            "overhang_3_4_speed" => Amount(&mut s.external.speeds[2]),
            "overhang_4_4_speed" => Amount(&mut s.external.speeds[3]),
            "ironing_speed" => Number(&mut s.speed),
            "ironing_flow" => Percent(&mut s.flow),
            "scarf_joint_speed" => Amount(&mut self.scarf.speed),
            "scarf_joint_flow_ratio" => Number(&mut self.scarf.flow),
            "small_area_infill_flow_compensation" => Flag(&mut self.small_area.enabled),
            _ => return None,
        })
    }

    pub(crate) fn set(&mut self, key: &str, v: &str) -> Result<(), String> {
        let invalid = || format!("Valore non valido per {key}: {v}");
        let decimal = |text: &str| {
            text.parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or_else(invalid)
        };
        let bare = v.strip_suffix('%').unwrap_or(v);
        match self.field(key).ok_or_else(invalid)? {
            Field::Number(n) => {
                let value = decimal(v)?;
                if key == "gap_infill_speed" && value == 0. {
                    self.gap_fill = false;
                } else {
                    *n = value;
                }
            }
            Field::Percent(n) => *n = decimal(bare)?,
            Field::Amount(a) => {
                *a = Amount {
                    value: decimal(bare)?,
                    percent: v.ends_with('%'),
                }
            }
            Field::Flag(f) => {
                *f = match v {
                    "true" | "1" => true,
                    "false" | "0" => false,
                    _ => return Err(invalid()),
                }
            }
        }
        Ok(())
    }

    pub fn apply_range(
        &mut self,
        range: &LayerRange,
        process: &mut crate::job::Process,
        nozzle: f64,
    ) -> Result<(), String> {
        let mut filament = self.ironing_process.exchange(&mut self.surface);
        range.apply_infill(process, &mut self.surface, nozzle)?;
        for (k, v) in &range.options {
            if let Some(i) = LayerRange::MATERIAL_OPTIONS
                .iter()
                .position(|name| name == k)
            {
                let id = LayerRange::material(k, v)?;
                if id != 0 {
                    self.materials[i] = id;
                }
            } else if LayerRange::MOTION_OPTIONS.contains(&k.as_str()) {
                if k.starts_with("filament_ironing_") {
                    filament.set(k, v)?;
                    continue;
                }
                // Nil is an unset per-extruder entry in Orca projects.
                if v == "nil"
                    && !crate::mesh::InfillVolume::wipe_speed(k)
                    && (k.ends_with("_speed") && k != "ironing_speed" && k != "scarf_joint_speed"
                        || matches!(
                            k.as_str(),
                            "small_perimeter_threshold"
                                | "small_support_perimeter_threshold"
                                | "slowdown_for_curled_perimeters"
                                | "top_solid_infill_flow_ratio"
                                | "enable_overhang_speed"
                        ))
                {
                    continue;
                }
                if k == "gap_infill_speed" {
                    self.gap_fill = true;
                }
                self.set(k, v)?;
            }
        }
        self.surface.validate()?;
        self.ironing_process = filament.exchange(&mut self.surface);
        self.surface.bridge.validate(nozzle)?;
        self.scarf.validate()?;
        self.wipe.validate()?;
        if !(0.0..=1e6).contains(&self.threshold)
            || !(0.0..=5000.).contains(&self.small_perimeter_speed.value)
            || !(0.0..=5000.).contains(&self.small_support_speed.value)
            || !(0.0..=10000.).contains(&self.small_support_threshold)
            || self.speed.iter().any(|v| !(0.01..=5000.).contains(v))
            || self
                .ratios
                .iter()
                .chain([&self.flow, &self.first_flow])
                .any(|v| !(0.01..=5.).contains(v))
            || self.ratios[2] > 3.
        {
            return Err("Velocità o flusso non validi nell’intervallo Z.".into());
        }
        Ok(())
    }
}

impl Motion {
    /// Seed the range editor from the active process, retaining relative units.
    pub fn range_motion_value(&self, w: &WallSettings, key: &str) -> Option<String> {
        if let Some(name) = key.strip_prefix("filament_ironing_") {
            return match name {
                "speed" => Some(self.surface.speed.to_string()),
                "flow" => Some(format!("{}%", self.surface.flow)),
                "spacing" => Some(self.surface.spacing.to_string()),
                "inset" => Some(self.surface.inset.to_string()),
                _ => None,
            };
        }
        let mut rates = Deposition::new(self, w);
        Some(match rates.field(key)? {
            Field::Number(n) => n.to_string(),
            Field::Percent(n) => format!("{n}%"),
            Field::Amount(a) => format!("{}{}", a.value, if a.percent { "%" } else { "" }),
            Field::Flag(f) => u8::from(*f).to_string(),
        })
    }

    pub(super) fn set_deposition(
        &mut self,
        w: &mut WallSettings,
        key: &str,
        v: &str,
    ) -> Result<(), String> {
        let mut rates = Deposition::new(self, w);
        rates.set(key, v)?;
        self.speed = rates.speed;
        self.ratios = rates.ratios;
        self.flow = rates.flow;
        self.first_flow = rates.first_flow;
        self.small_perimeter_speed = rates.small_perimeter_speed;
        self.support.small_speed = rates.small_support_speed;
        self.support.small_threshold = rates.small_support_threshold;
        self.surface = rates.surface;
        self.small_area = rates.small_area;
        w.gap_fill_flow_ratio = rates.ratios[2];
        w.gap_fill = rates.gap_fill;
        w.scarf = rates.scarf;
        w.small_perimeter_threshold = rates.threshold;
        if key == "outer_wall_speed" {
            self.details.has_outer_speed = true;
        }
        Ok(())
    }
}
