//! Per-nozzle reach guides placement and spiral lifts. Like the single-tool
//! reference, keep explicit placements printable inside the physical bed.
use super::{Bed, Plate, Shape, points};
use crate::{
    job::PrintLayer,
    slice::{Point2, Volume},
};
use geo::{Area, BooleanOps, Distance, Euclidean, Intersects, Line, Point, Polygon, Rect, Relate};
use serde_json::Value;
use std::sync::Arc;

impl Bed {
    pub fn extruder_area(&self) -> Option<&Polygon> {
        self.reach.as_ref().map(|p| &p.outline)
    }

    pub fn extruder_height(&self) -> Option<f64> {
        self.extruder_height
    }

    pub(crate) fn set_extruder_height(&mut self, height: f64) -> Result<(), String> {
        if !(0.0..=1000.).contains(&height) {
            return Err("extruder_printable_height deve essere compreso tra 0 e 1000 mm.".into());
        }
        self.extruder_height = (height > 0.).then_some(height);
        Ok(())
    }

    pub(crate) fn set_reach(&mut self, value: &Value, volume: Volume) -> Result<(), String> {
        // PointsGroups uses one comma-separated point list per nozzle.
        // Accept a single nested group or a flat point list as well.
        let multiple = "extruder_printable_area: serve un solo estrusore.";
        let value = match value {
            Value::Array(a) if a.len() == 1 => &a[0],
            Value::Array(a)
                if a.iter()
                    .any(|v| v.is_array() || v.as_str().is_some_and(|s| s.contains(','))) =>
            {
                return Err(multiple.into());
            }
            _ => value,
        };
        if value.as_str().is_some_and(|s| s.contains('#')) {
            return Err(multiple.into());
        }
        let Some(area) = points("extruder_printable_area", value)? else {
            return Ok(());
        };
        let clipped = self
            .outline(volume)
            .intersection(&area)
            .0
            .into_iter()
            .filter(|p| p.unsigned_area() > 1e-8)
            .max_by(|a, b| a.unsigned_area().total_cmp(&b.unsigned_area()))
            .ok_or("extruder_printable_area non interseca il piatto.")?;
        let mut plate = Plate::new(clipped, volume.y.max(1000.))?;
        // The lift test uses actual edge distances even for a discretized disk.
        if !matches!(plate.shape, Shape::Rectangle) {
            plate.shape = Shape::Polygon;
        }
        self.reach = Some(Arc::new(plate));
        Ok(())
    }

    pub(crate) fn covers_spiral(
        &self,
        volume: Volume,
        center: Point2,
        radius: f64,
        offset: Point2,
    ) -> bool {
        // GCodeWriter tests the circle in carriage coordinates. Also keep
        // the nozzle on the physical plate when an offset is configured.
        let fits = |plate: Option<&Plate>, [x, y]: Point2| {
            let b = plate.map_or_else(|| self.bounds(volume), |p| p.bounds);
            if !b.intersects(&Point::new(x - radius, y - radius))
                || !b.intersects(&Point::new(x + radius, y + radius))
            {
                return false;
            }
            let Some(p) = plate.filter(|p| !matches!(p.shape, Shape::Rectangle)) else {
                return true;
            };
            let c = Point::new(x, y);
            p.outline.intersects(&c)
                && Euclidean.distance(&c, p.outline.exterior()) >= radius - 1e-9
        };
        let carriage = [center[0] - offset[0], center[1] - offset[1]];
        fits(self.reach.as_deref().or(self.plate.as_deref()), carriage)
            && (offset == [0.; 2] || fits(self.plate.as_deref(), center))
    }

    pub(crate) fn reach_warnings(
        &self,
        layers: &[PrintLayer],
        volume: Volume,
        offset: Point2,
    ) -> Vec<String> {
        let mut warnings = Vec::new();
        // Orca's CLI also checks the exported coordinates against the physical
        // bed. Firmware-local XY can fail that check despite correct placement.
        if self.head_plan().is_some_and(|p| p.offset != [0.; 2]) {
            let bounds = self.bounds(volume);
            let outside = |[x, y]: Point2| {
                let x = x - offset[0];
                let y = y - offset[1];
                x < bounds.min().x || x > bounds.max().x || y < bounds.min().y || y > bounds.max().y
            };
            if let Some(i) = layers.iter().position(|l| {
                l.moves
                    .iter()
                    .any(|m| m.extrude && (outside(m.from) || outside(m.to)))
            }) {
                warnings.push(format!(
                    "Le coordinate locali IMEX escono dai limiti XY del piatto allo strato {}. La CLI di OrcaSlicer può rifiutare il G-code con errore -102.",
                    i + 1
                ));
            }
        }
        if let Some(height) = self.extruder_height
            && let Some(i) = layers.iter().position(|l| l.z > height + 1e-6)
        {
            warnings.push(format!(
                "Lo strato {} supera l’altezza dell’estrusore di {height} mm.",
                i + 1
            ));
        }
        let Some(reach) = &self.reach else {
            return warnings;
        };
        let mut checked = std::collections::HashSet::new();
        for (i, layer) in layers.iter().enumerate() {
            if !checked.insert(Arc::as_ptr(&layer.moves.0)) {
                continue;
            }
            let mut moves = layer.moves.iter().filter(|m| m.extrude);
            if matches!(reach.shape, Shape::Polygon) {
                let mut lo = [f64::INFINITY; 2];
                let mut hi = [f64::NEG_INFINITY; 2];
                for m in moves.clone() {
                    for k in 0..2 {
                        lo[k] = lo[k].min(m.from[k]).min(m.to[k]);
                        hi[k] = hi[k].max(m.from[k]).max(m.to[k]);
                    }
                }
                if !lo[0].is_finite()
                    || (lo[0] < hi[0]
                        && lo[1] < hi[1]
                        && reach
                            .outline
                            .relate(&Rect::new(lo, hi).to_polygon())
                            .is_covers())
                {
                    continue;
                }
            }
            if let Some(m) = moves.find(|m| !reach.covers(&Line::new(m.from, m.to))) {
                warnings.push(format!(
                    "{} fuori dall’area dell’estrusore sullo strato {}.",
                    m.role.label(),
                    i + 1
                ));
                break;
            }
        }
        warnings
    }
}
