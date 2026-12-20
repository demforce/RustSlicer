//! Explicit placements, one common process and a single simulated nozzle.
use super::{Job, MAX_MOVES, Mesh, Motion, Point2, Process, Role, Settings, WallSettings};
use geo::{BoundingRect, Distance, Euclidean, Polygon};

#[derive(Clone, Copy, Debug)]
pub struct Instance<'a> {
    pub mesh: &'a Mesh,
    /// XY translation on the bed, after orientation and shrink compensation.
    pub position: Point2,
}

#[derive(Debug)]
pub struct Plate {
    jobs: Vec<Job>,
    objects: usize,
}

impl Plate {
    /// Sequential printing follows the given order. Reject a conflicting
    /// order instead of implicitly moving an object or changing its index.
    pub fn prepare(
        parts: &[Instance<'_>],
        mut s: Settings,
        p: Process,
        walls: WallSettings,
        motion: Motion,
    ) -> Result<Self, String> {
        let objects = parts.len();
        if !(1..=64).contains(&objects)
            || parts.iter().map(|o| o.mesh.face_count()).sum::<usize>() > crate::mesh::MAX_FACES
        {
            return Err("Il piatto richiede 1–64 oggetti e al massimo 500000 triangoli.".into());
        }
        let sequential = motion.details.get("print_sequence") == "by object";
        let mut jobs = Vec::new();
        if objects == 1 {
            s.position = parts[0].position;
            jobs.push(Job::prepare_profile(parts[0].mesh, s, p, walls, motion)?);
        } else {
            super::validate_config(s, p, walls, &motion)?;
            let scale = motion.material.scale();
            let mut hulls = Vec::new();
            for part in parts {
                if !part
                    .position
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 1e7)
                {
                    return Err("Posizione di stampa non valida.".into());
                }
                let scaled = part.mesh.compensated(scale);
                let mesh = scaled.as_ref().unwrap_or(part.mesh);
                motion
                    .bed
                    .check_model(mesh, s.volume, part.position, motion.belt.open_y())?;
                hulls.push(Polygon::new(
                    mesh.projected_hull(part.position).into(),
                    vec![],
                ));
            }
            if sequential && motion.belt.enabled {
                return Err(
                    "Sul nastro usa la sequenza per strato per condividere il piano inclinato."
                        .into(),
                );
            }
            if sequential {
                let mut moves = MAX_MOVES;
                let mut layers = crate::slice::MAX_LAYERS;
                for (i, part) in parts.iter().enumerate() {
                    s.position = part.position;
                    let job = Job::prepare_instance(part.mesh, s, p, walls, motion.clone(), i, &[])
                        .map_err(|why| format!("Oggetto {}: {why}", i + 1))?;
                    layers = layers
                        .checked_sub(job.layers.len())
                        .ok_or("Troppi strati sul piatto.")?;
                    for layer in &job.layers {
                        moves = moves
                            .checked_sub(layer.moves.len())
                            .ok_or("Troppi movimenti sul piatto.")?;
                    }
                    jobs.push(job);
                }
                clearances(&jobs, &hulls)?;
                if !motion.bed.collisions().is_empty() {
                    motion
                        .bed
                        .verify(motion.gcode.extruder_offset, &jobs[0].sequence_body(&jobs))?;
                }
            } else {
                if motion.vase.enabled {
                    return Err("La modalità vaso richiede la stampa per oggetto.".into());
                }
                for (i, a) in hulls.iter().enumerate() {
                    if hulls[..i].iter().any(|b| Euclidean.distance(a, b) < 1e-5) {
                        return Err("Proiezioni convesse degli oggetti sovrapposte.".into());
                    }
                }
                let mesh = Mesh::assemble(parts, scale)?;
                s.position = [0.; 2];
                let mut job = Job::prepare_instance(&mesh, s, p, walls, motion, 0, &hulls)?;
                if !job.labels.is_empty() {
                    job.labels = parts
                        .iter()
                        .enumerate()
                        .filter_map(|(i, part)| {
                            let scaled = part.mesh.compensated(scale);
                            super::gcode::Labels::new(
                                scaled.as_ref().unwrap_or(part.mesh),
                                part.position,
                                &job.motion,
                                i,
                            )
                        })
                        .collect();
                }
                // The offline material plan can assign gradients by part even without labels.
                job.label_regions = hulls;
                jobs.push(job);
            }
        }
        Ok(Self { jobs, objects })
    }

    /// One shared pass by layer, one complete pass per object otherwise.
    pub fn passes(&self) -> &[Job] {
        &self.jobs
    }

    pub fn simulation_gcode(&self) -> String {
        self.jobs[0].export_sequence(&self.jobs)
    }

    pub fn report(&self) -> serde_json::Value {
        let first = &self.jobs[0];
        let a = first.motion.adhesion;
        serde_json::json!({
            "objects":self.objects,
            "print_sequence":first.motion.details.get("print_sequence"),
            "combine_brims":self.objects>1 && self.jobs.len()==1 && first.motion.details.get("combine_brims")=="1" && !(a.per_object && a.skirt_layers()>0),
            "passes":self.jobs.iter().map(|j|serde_json::json!({
                "layers":j.layers.len(),"height_mm":j.layers.last().unwrap().z,
                "brim_mm":j.distance(Role::Brim),"skirt_mm":j.distance(Role::Skirt),
                "wall_mm":j.distance(Role::OuterWall),"filament_mm":j.usage().length,
                "warning":j.warning()
            })).collect::<Vec<_>>()
        })
    }
}

fn clearances(jobs: &[Job], hulls: &[Polygon]) -> Result<(), String> {
    let first = &jobs[0];
    let mm = |key| first.motion.details.get(key).parse::<f64>().unwrap();
    let radius = mm("extruder_clearance_radius");
    let heights: Vec<_> = jobs.iter().map(|j| j.layers.last().unwrap().z).collect();
    let short = heights.iter().all(|&h| h < mm("nozzle_height"));
    // Print.cpp sequential_print_horizontal_clearance_valid tolerates
    // 0.1 mm per hull. For short parts only the 4 mm nozzle body matters.
    let a = first.motion.adhesion;
    let skirt = if a.per_object && a.skirt_layers() > 0 {
        let width = first.layers[0]
            .moves
            .iter()
            .find(|m| m.role == Role::Skirt)
            .map_or(first.nozzle, |m| m.width);
        let edge = a.distance
            + width
            + f64::from(a.loops - 1) * super::bead_pitch(width, first.layers[0].thickness);
        if short {
            edge
        } else if a.shield || f64::from(a.height) * first.model_height > mm("nozzle_height") {
            a.distance + width
        } else {
            (edge - radius / 2.).max(0.)
        }
    } else {
        0.
    };
    let half = radius / 2. + skirt;
    let gap = if short {
        4_f64.max(2. * skirt)
    } else {
        2. * half
    };
    let bounds: Vec<_> = hulls.iter().map(|h| h.bounding_rect().unwrap()).collect();
    let mut footprints = vec![];
    for (i, job) in jobs.iter().enumerate() {
        use geo::{ConvexHull, MultiPoint, Point};
        let points: MultiPoint = job
            .layers
            .iter()
            .flat_map(|l| &l.moves)
            .filter(|m| m.extrude)
            .flat_map(|m| [Point::from(m.from), Point::from(m.to)])
            .collect();
        let outline = points.convex_hull();
        let bead = job
            .layers
            .iter()
            .flat_map(|l| &l.moves)
            .map(|m| m.width)
            .fold(0., f64::max);
        for (k, (prior, width)) in footprints.iter().enumerate() {
            if Euclidean.distance(&hulls[k], &hulls[i]) < (gap - 0.2).max(1e-5)
                || Euclidean.distance(prior, &outline) < (bead + width) * 0.5 - 1e-6
            {
                return Err(format!(
                    "Distanza insufficiente tra gli oggetti {} e {}.",
                    k + 1,
                    i + 1
                ));
            }
        }
        footprints.push((outline, bead));
        if i + 1 == jobs.len() {
            break;
        }
        if job.transfer_z(heights[i]) > job.build_volume.z {
            return Err("Quota di trasferimento fuori volume.".into());
        }
        let b = bounds[i];
        let rod = bounds[i + 1..]
            .iter()
            .any(|r| b.max().y > r.min().y - half && b.min().y < r.max().y + half);
        let key = if rod {
            "extruder_clearance_height_to_rod"
        } else {
            "extruder_clearance_height_to_lid"
        };
        if heights[i] > mm(key) + 1e-7 {
            return Err(format!("Oggetto {} troppo alto per {key}.", i + 1));
        }
    }
    Ok(())
}

impl Job {
    pub(super) fn transfer_z(&self, highest: f64) -> f64 {
        highest + self.motion.retraction.hop.max(self.model_height) + self.motion.gcode.z_offset
    }
    // A continuous path cannot cross the gap between disjoint models.
    // Shared supports outside the projection use the nearest instance.
    pub(super) fn label_index(&self, at: Point2) -> usize {
        let point = geo::Point::from(at);
        let mut nearest = 0;
        let mut shortest = f64::INFINITY;
        for (i, hull) in self.label_regions.iter().enumerate() {
            let d = Euclidean.distance(&point, hull);
            if d == 0. {
                return i;
            }
            if d < shortest {
                shortest = d;
                nearest = i;
            }
        }
        nearest
    }
}
