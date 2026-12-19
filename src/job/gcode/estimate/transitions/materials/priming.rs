//! Type 2 front-edge priming, separate from the tower at the part.
//! Positions and requested volumes only, without generating printer motion.
use super::{Job, Plan, Value, json, number};
use geo::BoundingRect;
use std::collections::BTreeSet;

struct Layout {
    origin: [f64; 2],
    width: f64,
}

impl Layout {
    fn new(
        profile: &Value,
        job: Option<&Job>,
        diameter: f64,
        count: usize,
    ) -> Result<Self, String> {
        let (surface, volume) = super::material_bed(profile, job)?;
        let polygon = surface.outline(volume);
        let bounds = polygon.bounding_rect().unwrap();
        let w = bounds.width();
        let center = bounds.center();
        let ring = &polygon.exterior().0;
        let points = &ring[..ring.len() - 1];
        let width = (0.9 * w / count as f64).min(60.);
        // WipeTower2::prime uses a looser circle test than the bed editor.
        let origin = if points.len() == 4 {
            let anchor = surface.priming_anchor();
            [anchor.x + 0.02 * w, anchor.y + 0.01 + diameter * 0.625]
        } else if points.iter().all(|p| {
            let d = *p - center;
            (d.x * d.x + d.y * d.y - w * w / 4.).abs() <= w * w / 100.
        }) {
            let half = count as f64 * width * 0.5;
            [-half, -(w * w / 4. - (1.05 * half).powi(2)).max(0.).sqrt()]
        } else {
            [0.02 * w, 0.01 + diameter * 0.625]
        };
        Ok(Self { origin, width })
    }
}

impl Plan {
    pub(super) fn prime_sections(
        &self,
        profile: &Value,
        job: Option<&Job>,
        orders: &[Vec<usize>],
    ) -> Result<Vec<Value>, String> {
        let c = &self.config;
        if c.machine.get("enable_prime_tower") != "1"
            || c.machine.get("wipe_tower_type") != "type2"
            || c.machine.get("single_extruder_multi_material_priming") != "1"
        {
            return Ok(vec![]);
        }
        let first = orders[0][0];
        let mut used = orders.iter().flatten().copied().collect::<BTreeSet<_>>();
        if used.len() < 2
            && c.machine.get("timelapse_type") != "1"
            && c.machine.get("enable_wrapping_detection") != "1"
        {
            return Ok(vec![]);
        }
        used.remove(&first);
        let tools = used.into_iter().chain([first]).collect::<Vec<_>>();
        let diameter = if profile.get("nozzle_diameter").is_none()
            && let Some(job) = job
        {
            job.nozzle
        } else {
            c.hardware
                .heads
                .get(c.filaments.len() - 1)
                .unwrap_or(&c.hardware.heads[0])
                .diameter
        };
        let layout = Layout::new(profile, job, diameter, tools.len())?;
        let mut sections = Vec::new();
        for (i, &to) in tools.iter().enumerate() {
            let unload = i + 1 < tools.len();
            let requested = if unload {
                20.
            } else if i == 0 {
                0.
            } else {
                // WipeTower2 takes the first block of the scaled wipe
                // matrix. A nonzero entry may be replaced by prime_volume.
                let v = c.purge.raw(0, tools[i - 1], to) * c.purge.scale(0, false);
                if v > 0. && (!c.shared || c.machine.get("purge_in_prime_tower") != "1") {
                    number(&c.machine, "prime_volume")
                } else {
                    v
                }
            };
            let origin = [layout.origin[0] + layout.width * i as f64, layout.origin[1]];
            sections.push(json!({"to":to,"origin_mm":origin,"width_mm":layout.width,"unload":unload,
                "wipe_mm3":requested,"skip_change_script":i==0 && self.enabled("manual_filament_change")}));
        }
        Ok(sections)
    }
}
