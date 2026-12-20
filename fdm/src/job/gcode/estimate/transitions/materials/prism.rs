//! Offline belt purge budget. Size a sacrificial prism as in
//! GUI/BeltPurgeTower.cpp, then intersect it with each actual model layer.
//! The capacity estimate is not an assertion that a toolpath fits.
use super::{Config, Job, Value, json, number};
use crate::belt::Axis;
use geo::{Intersects, Rect, Relate};
use std::collections::BTreeSet;

const EFFICIENCY: f64 = 0.85;
const SAFETY: f64 = 1.6;

pub(super) struct Prism {
    axis: usize,
    span: [f64; 2],
    height: f64,
    printable: f64,
    conflicts: Vec<&'static str>,
    report: Value,
    last_change: usize,
    matrix: bool,
    prime: f64,
}

impl Prism {
    pub fn new(job: &Job, orders: &[Vec<usize>], c: &Config) -> Option<Self> {
        let belt = job.motion.belt;
        let frame = job.frame.as_ref()?;
        if !belt.purge || belt.purge_object || job.motion.vase.enabled {
            return None;
        }
        let used = orders.iter().flatten().copied().collect::<BTreeSet<_>>();
        let count = used.len().checked_sub(1)?;
        if count == 0 {
            return None;
        }
        let mut active = orders[0][0];
        let mut last_change = 0;
        for (i, order) in orders.iter().enumerate() {
            for &to in order {
                if active != to {
                    last_change = i;
                    active = to;
                }
            }
        }
        let matrix = c.shared && c.machine.get("purge_in_prime_tower") == "1";
        let prime = number(&c.machine, "prime_volume");
        let mut worst = 0_f64;
        if matrix {
            for &i in &used {
                for &j in &used {
                    if i != j {
                        worst = worst.max(c.purge.raw(0, i, j));
                    }
                }
            }
        }
        let flush = if worst > 0. {
            worst * c.purge.scale(0, false)
        } else {
            prime
        };
        let width = belt.purge_width.max(2. * count as f64 - 1.);
        let printable = width - (count - 1) as f64;
        let axis = usize::from(belt.axis != Axis::Y);
        let theta = if matches!(belt.axis, Axis::X | Axis::Y) && belt.angle.abs() > 1e-4 {
            belt.angle.abs().clamp(5., 90.)
        } else {
            90.
        };
        let (sin, cos) = theta.to_radians().sin_cos();
        let target =
            SAFETY * count as f64 * flush * sin / (printable * job.model_height * EFFICIENCY);
        let height = target.clamp(8., job.build_volume.z.max(8.));
        let bed = &job.motion.bed;
        let volume = job.build_volume;
        let plate = bed.bounds(volume);
        let model = job.model_bounds;
        let along = |p: geo::Coord| if axis == 1 { p.y } else { p.x };
        let across = |p: geo::Coord| if axis == 1 { p.x } else { p.y };
        let point = |u, v| if axis == 1 { [v, u] } else { [u, v] };
        let ramp = height / sin;
        let end = (along(model.max()) + 5. + ramp + frame.model_height() * cos / sin)
            .min(along(plate.max()) - 1.);
        let start = (along(model.min()) - ramp)
            .min(end - 10.)
            .max(along(plate.min()));
        let length = (end - start).max(10.);
        let span = [start, start + length];
        let right = across(plate.max()) - 1.;
        let left = right - width;
        let outline = Rect::new(point(start, left), point(span[1], right));
        let mut conflicts = vec![];
        if width > across(plate.max()) - across(plate.min())
            || !bed
                .outline(volume)
                .relate(&outline.to_polygon())
                .is_covers()
        {
            conflicts.push("outside_plate");
        }
        if height > volume.z {
            conflicts.push("height_limit");
        }
        if outline.intersects(&model) {
            conflicts.push("model_bounds");
        }
        if bed.exclusion().is_some_and(|p| p.intersects(&outline)) {
            conflicts.push("excluded_area");
        }
        let report = json!({
            "estimated":true, "belt_purge_tower_object":true,
            "belt_axis":if axis==1{"y"}else{"x"},
            "width_mm":width,"islands":count,"island_width_mm":printable/count as f64,
            "gap_mm":1.,"height_mm":height,"length_mm":length,"span_mm":span,
            "center_mm":point(start+length/2.,right-width/2.),
            "worst_change_mm3":flush,"height_limited":height<target,
            "last_change_layer":last_change,"conflicts":conflicts,
        });
        Some(Self {
            axis,
            span,
            height,
            printable,
            conflicts,
            report,
            last_change,
            matrix,
            prime,
        })
    }
    pub fn demand(&self, c: &Config, from: usize, to: usize) -> f64 {
        if self.matrix {
            c.purge.raw(0, from, to) * c.purge.scale(0, false)
        } else {
            self.prime
        }
    }
    pub fn capacity(&self, job: &Job, i: usize) -> f64 {
        if i > self.last_change || !self.conflicts.is_empty() {
            return 0.;
        }
        let layer = &job.layers[i];
        let mid = layer.z - layer.thickness / 2.;
        job.frame
            .as_ref()
            .unwrap()
            .prism_span(mid, self.axis, self.span, self.height)
            * self.printable
            * layer.thickness
            * EFFICIENCY
    }
    pub fn report(mut self, total: f64, leftover: f64) -> Value {
        self.report["absorbed_mm3"] = json!(total);
        self.report["unabsorbed_mm3"] = json!(leftover);
        self.report["insufficient_capacity"] = json!(leftover > 1.);
        self.report
    }
}
