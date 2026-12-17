//! Time-indexed simulation of exactly the G1 sequence written by the exporter.
use super::{
    Job, Settings, Z_FEED,
    clearance::{Conflict, Envelope, hit},
};
use crate::{
    machine::Machine,
    mesh::{Mesh, Point, Triangle},
};

#[derive(Debug)]
pub struct Step {
    pub end: f64,
    pub layer: usize,
    pub to: Point,
    /// Zero for travel, including the implicit planar layer lift.
    pub thickness: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub step: usize,
    pub position: Point,
}

#[derive(Debug)]
pub struct Alert {
    pub time: f64,
    pub step: usize,
    /// The earlier bead, or None for a conservative whole-surface warning.
    pub obstacle: Option<usize>,
    pub message: String,
}

#[derive(Debug)]
pub struct Simulation {
    replay_origin: Option<Point>,
    job: Job,
    steps: Vec<Step>,
    starts: Vec<usize>,
    alerts: Vec<Alert>,
    bounds: (Point, f64),
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

impl Simulation {
    pub fn from_planar(job: planar::job::Job) -> Self {
        Self::index(Job::from_planar(job))
    }

    pub fn planar_move(&self, step: usize) -> Option<&planar::job::Move> {
        let job = self.job.planar()?;
        let layer = self.steps.get(step)?.layer;
        let index = step.checked_sub(self.starts[layer] + 1)?;
        job.layers()[layer].moves.get(index)
    }

    pub fn prepare(
        mesh: &Mesh,
        settings: Settings,
        machine: Option<Machine>,
    ) -> Result<Self, String> {
        let Some(m) = machine else {
            return Ok(Self::index(Job::prepare(mesh, settings)?));
        };
        let s = m.settings_for(mesh, settings)?;
        if m.max_drop > 0. {
            return super::correction::prepare(mesh, s, &m);
        }
        let (job, warning) = Job::plan(mesh, s, m.head, 0.08)?;
        Ok(Self::verify(job, warning, &Envelope::new(m.head)))
    }

    pub(super) fn verify(job: Job, warning: Option<Conflict>, envelope: &Envelope) -> Self {
        let mut sim = Self::index(job);
        sim.detect(envelope, warning);
        sim
    }

    pub(super) fn from_replay(
        job: Job,
        origin: Point,
        times: Vec<f64>,
        envelope: &Envelope,
    ) -> Self {
        let mut sim = Self::index(job);
        sim.replay_origin = Some(origin);
        for (step, end) in sim.steps.iter_mut().zip(times) {
            step.end = end;
        }
        sim.detect(envelope, None);
        sim
    }
    pub fn toolhead(&self) -> Option<crate::machine::Toolhead> {
        self.job.head
    }
    pub fn is_replay(&self) -> bool {
        self.replay_origin.is_some()
    }

    pub(crate) fn into_job(self) -> Result<Job, String> {
        if let Some(a) = self.alerts.first() {
            return Err(a.message.clone());
        }
        Ok(self.job)
    }

    pub fn cad_layers(&self) -> Option<super::CadLayers> {
        self.job.cad_layers()
    }

    pub fn local_slopes(&self) -> &[super::LocalSlope] {
        self.job.local_slopes()
    }

    fn index(job: Job) -> Self {
        let mut steps = Vec::new();
        let mut starts = Vec::new();
        let mut cursor = [0.; 3];
        let mut time = 0.;
        for (layer, l) in job.layers.iter().enumerate() {
            starts.push(steps.len());
            let mut append = |to: Point, thickness: f64, feed: u32| {
                let length = (to[0] - cursor[0])
                    .hypot(to[1] - cursor[1])
                    .hypot(to[2] - cursor[2]);
                time += match job.planar() {
                    Some(plan) => plan.estimate().step_seconds[steps.len()],
                    None => length * 60. / f64::from(feed),
                };
                steps.push(Step {
                    end: time,
                    layer,
                    to,
                    thickness,
                });
                cursor = to;
            };
            if !job.non_planar {
                let xy = l.moves[0].from;
                append([xy[0], xy[1], l.z], 0., Z_FEED);
            }
            for m in &l.moves {
                append([m.to[0], m.to[1], m.to_z], m.thickness, m.feed_rate());
            }
        }
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for m in job
            .layers
            .iter()
            .flat_map(|l| &l.moves)
            .filter(|m| m.extrude)
        {
            for p in [[m.from[0], m.from[1], m.from_z], [m.to[0], m.to[1], m.to_z]] {
                for j in 0..3 {
                    min[j] = min[j].min(p[j]);
                    max[j] = max[j].max(p[j]);
                }
            }
        }
        let span = (0..3).map(|i| max[i] - min[i]).fold(0., f64::max);
        Self {
            replay_origin: None,
            bounds: (lerp(min, max, 0.5), span),
            job,
            steps,
            starts,
            alerts: Vec::new(),
        }
    }

    pub fn bounds(&self) -> (Point, f64) {
        self.bounds
    }
    pub fn exportable(&self) -> Option<&Job> {
        (self.alerts.is_empty() && !self.is_replay()).then_some(&self.job)
    }
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
    pub fn alerts(&self) -> &[Alert] {
        &self.alerts
    }
    pub fn duration(&self) -> f64 {
        self.steps.last().unwrap().end
    }
    pub fn layer_count(&self) -> usize {
        self.starts.len()
    }
    pub fn slope(&self, layer: usize) -> f64 {
        self.job.layers[layer].max_slope_deg
    }
    pub fn layer_steps(&self, layer: usize) -> std::ops::Range<usize> {
        self.starts[layer]
            ..self
                .starts
                .get(layer + 1)
                .copied()
                .unwrap_or(self.steps.len())
    }
    pub fn start_time(&self, step: usize) -> f64 {
        if step == 0 {
            0.
        } else {
            self.steps[step - 1].end
        }
    }
    pub fn from(&self, step: usize) -> Point {
        if step == 0 {
            self.replay_origin.unwrap_or([0.; 3])
        } else {
            self.steps[step - 1].to
        }
    }
    pub fn frame(&self, time: f64) -> Frame {
        let time = time.clamp(0., self.duration());
        let step = self
            .steps
            .partition_point(|s| s.end <= time)
            .min(self.steps.len() - 1);
        let s = &self.steps[step];
        let start = self.start_time(step);
        let position = if time >= s.end {
            s.to
        } else {
            lerp(self.from(step), s.to, (time - start) / (s.end - start))
        };
        Frame { step, position }
    }

    /// Seeking is stateless: only the current segment is clipped, and no
    /// geometry past the cursor is ever included, even on reverse playback.
    pub fn visible(&self, frame: Frame) -> impl Iterator<Item = (usize, Point, Point)> + '_ {
        (0..=frame.step).filter_map(move |i| {
            let from = self.from(i);
            let to = if i == frame.step {
                frame.position
            } else {
                self.steps[i].to
            };
            (from != to).then_some((i, from, to))
        })
    }

    /// Top and bottom corners of a (possibly partial) deposited segment.
    pub fn ribbon(&self, step: usize, from: Point, to: Point) -> Option<[[Point; 4]; 2]> {
        let s = &self.steps[step];
        if s.thickness == 0. || from[..2] == to[..2] {
            return None;
        }
        let width = self.planar_move(step).map_or(self.job.width, |m| m.width);
        let top = Bead::new(step, [from, to]).corners(width);
        let bottom = top.map(|[x, y, z]| {
            let height = if self.job.non_planar && s.layer > 0 {
                (z - self.job.layers[0].thickness) / s.layer as f64
            } else {
                s.thickness
            };
            [x, y, z - height]
        });
        Some([top, bottom])
    }

    fn detect(&mut self, envelope: &Envelope, warning: Option<Conflict>) {
        // With changing XY paths, even a much earlier bead may be exposed.
        // Discard it only when every remaining move stays above its top.
        let mut floor = vec![f64::INFINITY; self.layer_count() + 1];
        if self.job.process.is_some() {
            for layer in (0..self.layer_count()).rev() {
                floor[layer] = self.layer_steps(layer).fold(floor[layer + 1], |low, i| {
                    low.min(self.from(i)[2]).min(self.steps[i].to[2])
                });
            }
        }
        let mut previous = Vec::new();
        let mut current = Vec::new();
        for layer in 0..self.layer_count() {
            let mut high = previous.iter().map(|b: &Bead| b.high).fold(0., f64::max);
            for i in self.layer_steps(layer) {
                let step = &self.steps[i];
                let path = [self.from(i), step.to];
                if path[0] == path[1] {
                    continue;
                }
                let low = path[0][2].min(path[1][2]);
                if high > low + 1e-8 {
                    // The lift at a layer change departs from the last bead of
                    // the old layer, still inside its deposition contact zone.
                    let departing = (i == self.starts[layer]
                        || (i == self.starts[layer] + 1 && self.from(i - 1) == path[0]))
                        && path[0][..2] == path[1][..2]
                        && path[1][2] > path[0][2];
                    let reach = envelope.reach(high - low) + self.job.width / 2.;
                    let near = |j: usize| {
                        (
                            path[0][j].min(path[1][j]) - reach,
                            path[0][j].max(path[1][j]) + reach,
                        )
                    };
                    let region = [near(0), near(1)];
                    let mut first = None;
                    for bead in previous.iter().chain(current.iter()) {
                        if bead.high <= low + 1e-8 || bead.outside(region) {
                            continue;
                        }
                        let same = self.steps[bead.step].layer == layer
                            || (departing && self.steps[bead.step].layer + 1 == layer);
                        if let Some((t, part)) = bead.contact(
                            path,
                            envelope,
                            self.job.width,
                            if same {
                                envelope.tip + self.job.width / 2.
                            } else {
                                0.
                            },
                        ) && first.is_none_or(|(best, _, _)| t < best)
                        {
                            first = Some((t, part, bead.step));
                            if t == 0. {
                                break;
                            }
                        }
                    }
                    if let Some((t, part, obstacle)) = first {
                        let time = self.start_time(i) + t * (step.end - self.start_time(i));
                        self.alerts.push(Alert {
                            time,
                            step: i,
                            obstacle: Some(obstacle),
                            message: format!(
                                "Possibile collisione testina · {part} · strato {} · movimento {}",
                                layer + 1,
                                i + 1
                            ),
                        });
                    }
                }
                if step.thickness > 0. {
                    let bead = Bead::new(i, path);
                    high = high.max(bead.high);
                    current.push(bead);
                }
            }
            if self.job.process.is_some() {
                previous.append(&mut current);
                previous.retain(|b| b.high > floor[layer + 1] + 1e-8);
            } else {
                std::mem::swap(&mut previous, &mut current);
                current.clear();
            }
        }
        if let Some(w) = warning {
            // Preserve the slicer's stricter rejection even if the material in
            // question hasn't been deposited at that time.
            let i = self
                .layer_steps(w.layer)
                .filter(|&i| self.steps[i].thickness > 0.)
                .nth(w.segment)
                .unwrap();
            if !self.alerts.iter().any(|a| a.step == i) {
                self.alerts.push(Alert {
                    time: self.start_time(i),
                    step: i,
                    obstacle: None,
                    message: format!("Verifica preventiva · {}", w.message),
                });
                self.alerts.sort_by(|a, b| a.time.total_cmp(&b.time));
            }
        }
    }
}

// Flat-topped ribbon swept by an extruded line, with its actual changing Z.
struct Bead {
    step: usize,
    high: f64,
    path: [Point; 2],
}
impl Bead {
    fn new(step: usize, [a, b]: [Point; 2]) -> Self {
        Self {
            step,
            high: a[2].max(b[2]),
            path: [a, b],
        }
    }

    fn outside(&self, region: [(f64, f64); 2]) -> bool {
        let [a, b] = self.path;
        (0..2).any(|j| a[j].min(b[j]) > region[j].1 || a[j].max(b[j]) < region[j].0)
    }

    fn corners(&self, width: f64) -> [Point; 4] {
        let [a, b] = self.path;
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let k = width / (2. * dx.hypot(dy));
        let offset = |p: Point, sign: f64| [p[0] - sign * dy * k, p[1] + sign * dx * k, p[2]];
        let [l, r, u, v] = [offset(a, 1.), offset(a, -1.), offset(b, 1.), offset(b, -1.)];
        [l, r, v, u]
    }

    fn contact(
        &self,
        [a, b]: [Point; 2],
        h: &Envelope,
        width: f64,
        contact: f64,
    ) -> Option<(f64, &'static str)> {
        let [l, r, v, u] = self.corners(width);
        let faces: [Triangle; 2] = [[l, r, v], [l, v, u]];
        let test = |end: Point| {
            let rise = self.high - a[2].min(end[2]);
            if rise >= h.rod_gap {
                Some("traversa")
            } else if let Some(name) = h.body_contact(&faces, [a, end], rise) {
                Some(name)
            } else if faces
                .iter()
                .any(|&tri| hit(tri, [a, end], &h.cone, contact))
            {
                Some("ugello")
            } else {
                None
            }
        };
        let mut part = test(b)?;
        if let Some(initial) = test(a) {
            return Some((0., initial));
        }
        // A swept prefix containing a collision keeps containing it as it grows.
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.;
            if let Some(p) = test(lerp(a, b, mid)) {
                hi = mid;
                part = p;
            } else {
                lo = mid;
            }
        }
        Some((hi, part))
    }
}

#[cfg(test)]
#[test]
fn cad_previous_ribbon_catches_the_housing_during_travel() {
    let head = crate::machine::BAMBU[0].with_cad(true).unwrap().head;
    let envelope = Envelope::new(head);
    let path = [[-50., 0., 1.], [50., 0., 1.]];
    let ribbon = |z| Bead::new(0, [[0., 54., z], [0., 56., z]]);
    let (t, part) = ribbon(6.3).contact(path, &envelope, 0.4, 0.).unwrap();
    assert!(t > 0.1 && t < 0.5);
    assert!(part.contains("23"));
    assert!(ribbon(6.).contact(path, &envelope, 0.4, 0.).is_none());
}

#[test]
fn variable_paths_keep_exposed_material_from_two_layers_ago() {
    use crate::{machine::BAMBU, process::Plate};
    let machine = BAMBU[0].with_cad(true).unwrap();
    let mesh = Mesh::from_stl(include_bytes!("../../samples/ridge.stl")).unwrap();
    let mut sim = Simulation::prepare_a1_process(&mesh, &Plate::a1_cad(), machine).unwrap();
    // A tall bead at Y155, a distant second layer, then a low traverse
    // whose midpoint sweeps the housing through the first layer.
    sim.starts = vec![0, 2, 4];
    sim.steps = [
        (0, [100., 154., 6.3], 0.),
        (0, [100., 156., 6.3], 0.2),
        (1, [50., 10., 8.], 0.),
        (1, [50., 11., 8.], 0.2),
        (2, [50., 100., 1.], 0.),
        (2, [150., 100., 1.], 0.),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (layer, to, thickness))| Step {
        end: (i + 1) as f64,
        layer,
        to,
        thickness,
    })
    .collect();
    sim.alerts.clear();
    sim.detect(&Envelope::new(machine.head), None);
    assert!(
        sim.alerts
            .iter()
            .any(|a| a.step == 5 && a.obstacle == Some(1))
    );
    assert!(sim.exportable().is_none());
}
