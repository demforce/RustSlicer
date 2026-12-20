//! Single-object FDM orientation. Weights and angle bands follow OrcaSlicer
//! 2.5.4, libslic3r/Orient.cpp, Orient.hpp and GUI/Jobs/OrientJob.cpp.
use super::{Mesh, Pose};
use crate::profile::Motion;
use glam::{DQuat, DVec3, EulerRot, Vec3A};
use quickhull::ConvexTriangleMesh;
use rayon::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrientMode {
    /// Orca's --orient 1 uses the default area weights and a fixed 60° threshold.
    Automatic,
    /// Use the desktop support area weights and profile threshold.
    Area,
    /// Estimate support volume from height and inclination.
    Volume,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orientation {
    pub pose: Pose,
    /// Unit vector in the original object frame that will point up.
    pub up: [f64; 3],
    pub candidates: usize,
    /// Weighted contact at 0.1 and 0.2 mm, in mm².
    pub bottom: f64,
    /// Support proxy in mm² (area modes) or weighted mm³ (volume mode).
    pub overhang: f64,
    pub cost: f64,
}

struct Face {
    points: [Vec3A; 3],
    normal: Vec3A,
    area: f64,
}

impl Face {
    fn new(points: [Vec3A; 3]) -> Option<Self> {
        let [a, b, c] = points;
        let cross = (b - a).cross(c - a);
        Some(Self {
            points,
            normal: cross.try_normalize()?,
            area: f64::from(cross.length()) * 0.5,
        })
    }

    fn heights(&self, up: Vec3A) -> Vec3A {
        Vec3A::from_array(self.points.map(|p| p.dot(up)))
    }
}

fn hull(faces: &[Face]) -> Vec<Face> {
    let mut points: Vec<_> = faces.iter().flat_map(|f| f.points).collect();
    points.sort_unstable_by(|a, b| a.to_array().partial_cmp(&b.to_array()).unwrap());
    points.dedup();
    // Bound the optional hull work on dense curved parts. Scoring and
    // normal candidates always use the complete input surface.
    let Ok(hull) = ConvexTriangleMesh::try_from_points(&points, Some(8192)) else {
        return Vec::new();
    };
    hull.indices()
        .iter()
        .filter_map(|abc| Face::new(abc.map(|i| hull.vertices()[i as usize])))
        .collect()
}

fn candidates(faces: &[Face], hull: &[Face]) -> Vec<Vec3A> {
    let mut out = vec![Vec3A::Z];
    let mut add = |up: Vec3A| {
        if !out.iter().any(|a| a.distance_squared(up) < 1e-14) {
            out.push(up);
        }
    };
    for (surface, limit) in [(faces, 10), (hull, 14)] {
        let mut groups = BTreeMap::new();
        for f in surface {
            let key = (f.normal * 1000.).floor().as_ivec3().to_array();
            let (total, largest) = groups.entry(key).or_insert((0., f));
            *total += f.area;
            if f.area > largest.area {
                *largest = f;
            }
        }
        let mut groups: Vec<_> = groups.into_values().collect();
        groups.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, face) in groups.into_iter().take(limit) {
            add(-face.normal);
        }
    }
    for x in -1i32..=1 {
        for y in -1i32..=1 {
            for z in -1i32..=1 {
                if matches!(x.abs() + y.abs() + z.abs(), 1 | 2) {
                    add(Vec3A::new(x as f32, y as f32, z as f32).normalize());
                }
            }
        }
    }
    out
}

const EPS: f32 = 0.0001;
struct Score {
    up: Vec3A,
    base: f32,
    bottom: f64,
    overhang: f64,
    cost: f64,
}

fn score(faces: &[Face], hull: &[Face], up: Vec3A, mode: OrientMode, threshold: f32) -> Score {
    let base = faces
        .iter()
        .map(|f| f.heights(up).min_element())
        .fold(f32::INFINITY, f32::min);
    let mut bottom = 0.;
    let mut overhang = 0.;
    let mut shallow = 0.;
    let low = if mode == OrientMode::Area {
        0.97
    } else {
        0.9703
    };
    for f in faces {
        let heights = f.heights(up);
        let top = heights.max_element();
        let dot = f.normal.dot(up);
        if top < base + 0.2 - EPS {
            bottom += 0.5 * f.area;
        }
        if top < base + 0.1 - EPS {
            bottom += f.area;
        } else if dot < threshold {
            overhang += if mode == OrientMode::Volume {
                f.area * f64::from((heights.element_sum() / 3. - base).max(0.) * (threshold - dot))
            } else {
                f.area
            };
        }
        if dot.abs() > low && dot.abs() < 0.999 && top > base + 0.2 {
            shallow += f.area;
        }
    }
    let footprint: f64 = hull
        .iter()
        .filter(|f| f.heights(up).max_element() < base + 0.2 - EPS)
        .map(|f| f.area)
        .sum();
    let perimeter = 4. * bottom.sqrt();
    let mut cost = if mode == OrientMode::Area {
        20. * (0.1 * overhang + 1. + 0.001 * shallow)
            / (1. + 0.5 * perimeter + 2.5 * bottom + 0.1 * footprint)
    } else {
        let volume = mode == OrientMode::Volume;
        let value = if volume { overhang / 25. } else { overhang };
        let relative = 6.610621 * (value * 0.2430807 + 0.62845155 + 0.01 * shallow)
            / (0.62845155 + 0.23228623 * perimeter + 1.167152 * bottom + 0.1 * footprint);
        if volume {
            relative + 0.01 * (value + 0.177)
        } else {
            relative
        }
    };
    if bottom < 0.1 {
        cost += 100.;
    }
    Score {
        up,
        base,
        bottom,
        overhang,
        cost,
    }
}

fn cooling_angle(faces: &[Face], best: &Score, rotation: DQuat, fan: f64) -> f64 {
    let weighted: Vec<_> = faces
        .iter()
        .filter_map(|f| {
            let dot = f.normal.dot(best.up);
            (dot > -0.97
                && dot < -0.6427
                && f.heights(best.up).max_element() >= best.base + 0.1 - EPS)
                .then(|| {
                    (rotation * f.normal.as_dvec3()).truncate() * (f.area * f64::from(1. - dot))
                })
        })
        .collect();
    let projected = |angle: f64| {
        let dir = glam::DVec2::from_angle(angle);
        weighted.iter().map(|v| v.dot(dir).max(0.)).sum::<f64>()
    };
    let original = projected(fan);
    let mut max = original;
    let mut angle = fan;
    for i in 0..180 {
        let a = f64::from(i * 2).to_radians();
        let area = projected(a);
        if area > max {
            max = area;
            angle = a;
        }
    }
    if max - original < 1. { 0. } else { fan - angle }
}

impl Motion {
    /// Evaluate an unplaced object. Apply the result through Mesh::oriented
    /// so all face annotations and attached volumes follow the same transform.
    pub fn auto_orientation(&self, mesh: &Mesh, mode: OrientMode) -> Result<Orientation, String> {
        let faces: Vec<_> = mesh
            .faces
            .iter()
            .filter_map(|t| Face::new(t.map(|p| DVec3::from_array(p).as_vec3a())))
            .collect();
        if faces.is_empty() {
            return Err("Nessuna faccia valida per l’orientamento.".into());
        }
        let hull = hull(&faces);
        let axes = candidates(&faces, &hull);
        let threshold = if mode == OrientMode::Automatic {
            -0.5
        } else {
            -f64::from(self.support.threshold).to_radians().cos() as f32
        };
        let scores: Vec<_> = axes
            .par_iter()
            .map(|&up| score(&faces, &hull, up, mode, threshold))
            .collect();
        let best = scores
            .iter()
            .min_by(|a, b| a.cost.total_cmp(&b.cost))
            .unwrap();
        let best = if scores[0].cost - best.cost < f64::from(EPS) {
            &scores[0]
        } else {
            best
        };

        let up = best.up.as_dvec3().normalize();
        let axis = up.cross(DVec3::Z);
        let mut rotation = if let Some(unit) = axis.try_normalize() {
            DQuat::from_axis_angle(unit, axis.length().atan2(up.z))
        } else if up.z < 0. {
            DQuat::from_rotation_x(std::f64::consts::PI)
        } else {
            DQuat::IDENTITY
        };
        if mode != OrientMode::Automatic && self.cooling.auxiliary {
            let fan = match self.details.get("fan_direction") {
                "right" => Some(0.),
                "left" | "both" => Some(std::f64::consts::PI),
                _ => None,
            };
            if let Some(fan) = fan {
                rotation =
                    DQuat::from_rotation_z(cooling_angle(&faces, best, rotation, fan)) * rotation;
            }
        }
        let (z, y, x) = rotation.to_euler(EulerRot::ZYX);
        let object = [x, y, z].map(|r| {
            let deg = r.to_degrees();
            let quarter = (deg / 90.).round() * 90.;
            if (deg - quarter).abs() < 1e-10 {
                quarter
            } else {
                deg
            }
        });
        Ok(Orientation {
            pose: Pose {
                object,
                instance_z: 0.,
            },
            up: up.to_array(),
            candidates: axes.len(),
            bottom: best.bottom,
            overhang: best.overhang,
            cost: best.cost,
        })
    }
}
