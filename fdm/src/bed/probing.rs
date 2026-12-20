//! Adaptive probe placeholders in print space. No probing commands are emitted.
use super::{Bed, Volume};
use crate::{
    dynamics::Flavor,
    job::{PrintLayer, Role, bead_pitch},
    profile::Motion,
    slice::Point2,
};
use geo::{Coord, Intersects, Polygon, Rect, Relate};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Probing {
    pub enabled: bool,
    pub min: Point2,
    pub max: Point2,
    pub distance: Point2,
    pub margin: f64,
}
impl Default for Probing {
    fn default() -> Self {
        Self {
            enabled: false,
            min: [-99999.; 2],
            max: [99999.; 2],
            distance: [50.; 2],
            margin: 0.,
        }
    }
}
impl Probing {
    pub(crate) const KEYS: [&'static str; 4] = [
        "bed_mesh_min",
        "bed_mesh_max",
        "bed_mesh_probe_distance",
        "adaptive_bed_mesh_margin",
    ];

    pub(crate) fn set(&mut self, key: &str, text: &str) -> Result<(), String> {
        let invalid = || format!("Valore non valido per {key}: {text}");
        let number = |s: &str| s.trim().parse::<f64>().map_err(|_| invalid());
        let point = || {
            let (x, y) = text.split_once([',', 'x']).ok_or_else(invalid)?;
            Ok::<_, String>([number(x)?, number(y)?])
        };
        match key {
            "bed_mesh_min" => self.min = point()?,
            "bed_mesh_max" => self.max = point()?,
            "bed_mesh_probe_distance" => self.distance = point()?,
            "adaptive_bed_mesh_margin" => self.margin = number(text)?,
            _ => return Err(invalid()),
        }
        self.enabled = true;
        Ok(())
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.enabled
            && (self.distance.iter().any(|d| !(0.0..=99999.).contains(d))
                || self
                    .min
                    .iter()
                    .chain(&self.max)
                    .chain([&self.margin])
                    .any(|v| !(0.0..=99999.).contains(&v.abs()))
                || (0..2).any(|i| self.min[i] >= self.max[i]))
        {
            return Err("Limiti o passo della griglia di sondaggio non validi.".into());
        }
        Ok(())
    }
}

/// First-layer bounds and adaptive mesh placeholders, in millimetres.
/// The grid does not certify the physical reach of a printer's probe.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BedMesh {
    pub first_min: Point2,
    pub first_max: Point2,
    pub min: Point2,
    pub max: Point2,
    pub count: [u32; 2],
    pub outside_plate: bool,
}
impl BedMesh {
    pub fn usable(&self) -> bool {
        (0..2).all(|i| self.min[i] < self.max[i])
    }
    pub fn point(&self, x: u32, y: u32) -> Option<Point2> {
        if !self.usable() || self.count.contains(&1) || x >= self.count[0] || y >= self.count[1] {
            return None;
        }
        Some(std::array::from_fn(|i| {
            self.min[i]
                + (self.max[i] - self.min[i])
                    * (f64::from([x, y][i]) / f64::from(self.count[i] - 1))
        }))
    }
    pub fn algorithm(&self) -> &'static str {
        // At least three samples per axis, so the upstream <=6 total
        // samples branch can never select Lagrange.
        "bicubic"
    }
}

struct Extent {
    min: Point2,
    max: Point2,
}
impl Extent {
    fn include(&mut self, p: Point2, radius: f64) {
        for (i, v) in p.into_iter().enumerate() {
            self.min[i] = self.min[i].min(v - radius);
            self.max[i] = self.max[i].max(v + radius);
        }
    }
    // The extrema of a faceted round offset can fall inside an expanded
    // bounding box. Walk just its vertices, without building a second polygon.
    fn outline(&mut self, hull: &Polygon, radius: f64) {
        let ring = &hull.exterior().0;
        if radius == 0. {
            for p in ring {
                self.include((*p).into(), 0.);
            }
            return;
        }
        let step = 2. * (1. - (0.1 / radius).min(0.25)).acos();
        let normal = |d: Coord| {
            let k = radius / d.x.hypot(d.y);
            Coord {
                x: d.y * k,
                y: -d.x * k,
            }
        };
        // geo's convex hull is counterclockwise and closed.
        let mut last = normal(ring[0] - ring[ring.len() - 2]);
        for edge in hull.exterior().lines() {
            let next = normal(edge.delta());
            let angle =
                (last.x * next.y - last.y * next.x).atan2(last.x * next.x + last.y * next.y);
            self.include((edge.start + last).into(), 0.);
            for j in 1..(angle / step).round() as u32 {
                let (s, c) = (f64::from(j) * step).sin_cos();
                let p = Coord {
                    x: last.x * c - last.y * s,
                    y: last.x * s + last.y * c,
                };
                self.include((edge.start + p).into(), 0.);
            }
            self.include((edge.start + next).into(), 0.);
            last = next;
        }
    }
}

impl BedMesh {
    pub(crate) fn plan(
        hull: &Polygon,
        motion: &Motion,
        volume: Volume,
        first: &PrintLayer,
        skirt_width: f64,
    ) -> Self {
        let mut bounds = Extent {
            min: [f64::INFINITY; 2],
            max: [f64::NEG_INFINITY; 2],
        };
        let skirt = motion.adhesion.height > 0 || motion.adhesion.skirt_layers() > 0;
        let expand = if skirt {
            motion.adhesion.distance + skirt_width
        } else {
            0.
        };
        bounds.outline(hull, expand);
        if !skirt && (motion.support.enabled || motion.support.raft_layers > 0) {
            for m in first.moves.iter().filter(|m| {
                matches!(
                    m.role,
                    Role::Support | Role::SupportInterface | Role::SupportIroning
                )
            }) {
                let radius = bead_pitch(m.width, first.thickness) * 0.5;
                bounds.include(m.from, radius);
                bounds.include(m.to, radius);
            }
        }
        let cfg = motion.probing;
        // Match the integer coordinate grid before rounding intervals up.
        let scaled = |v: f64| (v * 1e6).round() / 1e6;
        let first_min = bounds.min.map(scaled);
        let first_max = bounds.max.map(scaled);
        let min = std::array::from_fn(|i| cfg.min[i].max(first_min[i] - cfg.margin));
        let max = std::array::from_fn(|i| cfg.max[i].min(first_max[i] + cfg.margin));
        let floor = if motion.dynamics.flavor == Flavor::Klipper {
            4
        } else {
            3
        };
        let count = std::array::from_fn(|i| {
            let intervals = ((max[i] - min[i]) / cfg.distance[i].max(1.)).ceil() as u32;
            floor.max(intervals + 1)
        });
        let mut mesh = BedMesh {
            first_min,
            first_max,
            min,
            max,
            count,
            outside_plate: false,
        };
        mesh.outside_plate = mesh.usable() && !inside(&motion.bed, volume, Rect::new(min, max));
        mesh
    }
}
fn inside(bed: &Bed, volume: Volume, area: Rect) -> bool {
    bed.outline(volume).relate(&area.to_polygon()).is_covers()
        && !bed.exclusion().is_some_and(|p| p.intersects(&area))
        && !bed
            .collisions()
            .iter()
            .any(|v| v.active(0., 0.) && v.footprint.intersects(&area))
}
