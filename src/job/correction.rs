//! Optional, bounded lowering of the roof. Never change the input mesh,
//! the XY footprint, or return an unverified modified path.
use std::collections::BTreeMap;

use super::{
    Job, Settings, clearance::Envelope, non_planar::surface, simulation::Simulation, slope,
    validate_width,
};
use crate::{
    machine::Machine,
    mesh::{Mesh, Point, Triangle},
    slice::layout,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct Correction {
    pub faces: usize,
    pub flat: usize,
    pub max_drop: f64,
}

fn report(original: &[Triangle], roof: &[Triangle]) -> Correction {
    let mut result = Correction::default();
    for (before, after) in original.iter().zip(roof) {
        let drop = before
            .iter()
            .zip(after)
            .map(|(p, q)| p[2] - q[2])
            .fold(0., f64::max);
        if drop > 0. {
            result.faces += 1;
            result.max_drop = result.max_drop.max(drop);
            if after.iter().all(|p| p[2] == after[0][2])
                && before.iter().any(|p| p[2] != before[0][2])
            {
                result.flat += 1;
            }
        }
    }
    result
}

// Key by XY, not triangle index: both sides of every edge must agree.
type Caps = BTreeMap<[u64; 2], f64>;
fn key(p: Point) -> [u64; 2] {
    [p[0], p[1]].map(|x| if x == 0. { 0 } else { x.to_bits() })
}
fn lower(face: &Triangle, fraction: f64, floor: f64, caps: &mut Caps) {
    for &p in face {
        let z = floor + (p[2] - floor) * fraction;
        if z < p[2] {
            caps.entry(key(p))
                .and_modify(|v| *v = v.min(z))
                .or_insert(z);
        }
    }
}
fn lowest(face: &Triangle) -> f64 {
    face.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min)
}

fn on_face(p: Point, t: Triangle) -> bool {
    (0..3).all(|j| {
        let a = t[j];
        let b = t[(j + 1) % 3];
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) >= -1e-8
    })
}

pub(super) fn prepare(mesh: &Mesh, s: Settings, m: &Machine) -> Result<Simulation, String> {
    validate_width(s)?;
    m.head.validate()?;
    let (bottom, _, _) = layout(mesh, s.volume, s.position, s.height)?;
    let original = surface(mesh, bottom, s.position)?;
    let mut roof = original.clone();
    let parts = m.head.parts();
    let envelope = Envelope::new(m.head);
    let mut baseline = None;
    let mut previous = Vec::new();
    let mut reason = String::new();
    for iteration in 0..=12 {
        let mut caps = Caps::new();
        // Scale the gradient of violating facets around their lowest point.
        // Changes to neighbours are re-evaluated in the next pass.
        for face in &roof {
            let l = slope::analyze(*face, &m.head, &parts)?;
            if l.angle >= l.limit {
                let fraction = 0.999 * l.limit.to_radians().tan() / l.angle.to_radians().tan();
                lower(
                    face,
                    if iteration < 8 { fraction } else { 0. },
                    lowest(face),
                    &mut caps,
                );
            }
        }

        match Job::plan_roof(mesh, s, m.head, 0.08, bottom, &roof) {
            Ok((mut job, warning)) => {
                let conflict = warning.as_ref().map(|w| w.face);
                if iteration > 0 {
                    job.correction = Some(report(&original, &roof));
                }
                let sim = Simulation::verify(job, warning, &envelope);
                if sim.alerts().is_empty() {
                    if iteration == 0 {
                        return Ok(sim);
                    }
                    // A correction step may overshoot. Search back towards the
                    // last rejected patch, retaining only revalidated solutions.
                    let mut best = sim;
                    let mut trial = roof.clone();
                    let mut high = 1.;
                    let mut low = 0.;
                    let delta = report(&previous, &roof).max_drop;
                    for _ in 0..8 {
                        if (high - low) * delta <= 0.001 {
                            break;
                        }
                        let t = (high + low) * 0.5;
                        for ((p, q), r) in previous
                            .iter()
                            .flatten()
                            .zip(roof.iter().flatten())
                            .zip(trial.iter_mut().flatten())
                        {
                            r[2] = p[2] + t * (q[2] - p[2]);
                        }
                        if let Ok((mut candidate, None)) =
                            Job::plan_roof(mesh, s, m.head, 0.08, bottom, &trial)
                        {
                            candidate.correction = Some(report(&original, &trial));
                            let verified = Simulation::verify(candidate, None, &envelope);
                            if verified.alerts().is_empty() {
                                high = t;
                                best = verified;
                                continue;
                            }
                        }
                        low = t;
                    }
                    return Ok(best);
                }
                // A remote obstacle can interfere even when all local slopes pass.
                // Relax the offending patch progressively, then try a flat patch.
                if caps.is_empty() {
                    let fraction = [0.9, 0.75, 0.5, 0.25].get(iteration).copied().unwrap_or(0.);
                    if let Some(i) = conflict {
                        lower(&roof[i], fraction, lowest(&roof[i]), &mut caps);
                    }
                    if let Some(i) = sim.alerts().iter().find_map(|a| a.obstacle) {
                        let a = sim.from(i);
                        let b = sim.steps()[i].to;
                        let mid = std::array::from_fn(|j| (a[j] + b[j]) / 2.);
                        for face in roof.iter().filter(|t| on_face(mid, **t)) {
                            lower(face, fraction, lowest(face), &mut caps);
                        }
                    }
                }
                if iteration == 0 {
                    baseline = Some(sim);
                }
            }
            Err(error) => {
                if iteration == 0 {
                    reason = error;
                }
                // Cap only high vertices that exceed the thickness budget
                // of the thinnest region. The per-vertex user budget is
                // applied below and the full plan is rechecked.
                if m.head.cad && caps.is_empty() {
                    let low = roof.iter().map(lowest).fold(f64::INFINITY, f64::min);
                    let n = ((low - s.height + 1e-8) / 0.08).floor().max(0.);
                    let ceiling = s.height + n * s.width.min(0.28);
                    for &p in roof.iter().flatten().filter(|p| p[2] > ceiling) {
                        caps.insert(key(p), ceiling);
                    }
                    if n >= 2. {
                        let grad = n * m.head.step_deg.to_radians().tan();
                        for face in &roof {
                            let l = slope::analyze(*face, &m.head, &parts)?;
                            if l.angle.to_radians().tan() > grad {
                                lower(
                                    face,
                                    0.999 * grad / l.angle.to_radians().tan(),
                                    lowest(face),
                                    &mut caps,
                                );
                            }
                        }
                    }
                }
                // A very thin ramp may fit only two layers. Try a planar cap
                // only on that patch, still subject to the same error budget.
                if caps.is_empty() {
                    let required = s.height + 2. * 0.08;
                    for face in &roof {
                        let z = lowest(face);
                        if z < required && z >= s.height + 0.08 {
                            lower(face, 0., z, &mut caps);
                        }
                    }
                }
            }
        }
        previous.clone_from(&roof);
        let mut changed = false;
        for (src, p) in original.iter().flatten().zip(roof.iter_mut().flatten()) {
            if let Some(&cap) = caps.get(&key(*src)) {
                let next = cap.max(src[2] - m.max_drop);
                if next < p[2] - 1e-10 {
                    p[2] = next;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    // Diagnostic playback always shows the original rejected paths.
    if let Some(sim) = baseline {
        return Ok(sim);
    }
    Err(format!(
        "{reason} Nessuna correzione verificata entro {:.3} mm.",
        m.max_drop
    ))
}
