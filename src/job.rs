use crate::{
    geometry::{Shapes, close_gaps, compact, distance, normalize},
    mesh::Mesh,
    planner::plan,
    profile::{Process, Profile},
    slice::{Point2, Volume, tracked_contours},
};
use rayon::prelude::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

/// One handle per request, shared with the UI. A cancellation never
/// publishes a partially computed set of layers to the cache.
#[derive(Default)]
pub struct Progress {
    cancelled: AtomicBool,
    completed: AtomicUsize,
    layers: AtomicUsize,
}
impl Progress {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
    pub(crate) fn check(&self) -> Result<(), String> {
        if self.cancelled.load(Ordering::Relaxed) {
            Err("Calcolo annullato.".into())
        } else {
            Ok(())
        }
    }
    pub fn fraction(&self) -> f32 {
        let n = self.layers.load(Ordering::Relaxed);
        if n == 0 {
            0.
        } else {
            self.completed.load(Ordering::Relaxed) as f32 / (3 * n) as f32
        }
    }
    pub(crate) fn start(&self, n: usize) {
        self.layers.store(n, Ordering::Relaxed);
    }
    pub(crate) fn tick(&self) {
        self.completed.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub volume: Volume,
    pub position: Point2,
    pub height: f64,
    pub width: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Travel,
    Outer,
    Inner,
    Thin,
    Infill,
    Top,
    Bottom,
    Bridge,
    Overhang,
    Foot,
    Support,
    Interface,
}
impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Foot => "Radice",
            Self::Support => "Supporto",
            Self::Interface => "Interfaccia",
            Self::Travel => "Spostamento",
            Self::Outer => "Parete esterna",
            Self::Inner => "Parete interna",
            Self::Thin => "Parete sottile",
            Self::Infill => "Riempimento",
            Self::Top => "Superficie superiore",
            Self::Bottom => "Base",
            Self::Bridge => "Ponte",
            Self::Overhang => "Sbalzo",
        }
    }
}
#[derive(Debug, Clone)]
pub struct Move {
    pub from: Point2,
    pub to: Point2,
    pub extrude: bool,
    pub width: f64,
    pub role: Role,
    /// Whether this segment belongs to the exterior or a thin wall,
    /// even when the overhang speed and fan settings take precedence.
    pub contour: bool,
}
impl Move {
    pub fn length(&self) -> f64 {
        distance(self.from, self.to)
    }
    fn speed(&self, thickness: f64, profile: &Profile) -> f64 {
        let p = profile.process;
        let target = match self.role {
            Role::Travel => return p.travel,
            Role::Bridge | Role::Overhang => p.bridge,
            Role::Outer | Role::Thin | Role::Top => p.speed * 0.75,
            _ => p.speed,
        };
        target
            .min(profile.filament.max_flow / (self.width * thickness * profile.filament.multiplier))
    }
}
#[derive(Debug)]
pub struct PrintLayer {
    pub z: f64,
    pub thickness: f64,
    pub moves: Vec<Move>,
    pub omitted: usize,
    pub unresolved: Vec<Point2>,
    /// Axis-aligned XY bounds of islands with no toolpath, in plate coordinates.
    pub omitted_bounds: Vec<[Point2; 2]>,
}
#[derive(Debug, Clone)]
pub struct Job {
    pub(crate) layers: Arc<Vec<PrintLayer>>,
    pub(crate) profile: Profile,
    pub(crate) settings: Settings,
}
impl Job {
    /// Preserve the original single-wall, solid simulation API.
    pub fn prepare(mesh: &Mesh, s: Settings) -> Result<Self, String> {
        let mut profile = Profile {
            process: Process::classic(),
            ..Profile::default()
        };
        profile.printer.volume = s.volume;
        Self::with_profile(mesh, s, profile)
    }
    pub fn with_profile(mesh: &Mesh, s: Settings, profile: Profile) -> Result<Self, String> {
        profile.validate(s)?;
        let progress = Progress::default();
        let layers = paths(
            &sections(mesh, s, profile.process.closing_radius, &progress)?,
            s,
            profile.process,
            &progress,
        )?;
        Ok(Self {
            layers,
            profile,
            settings: s,
        })
    }
    pub fn layers(&self) -> &[PrintLayer] {
        &self.layers
    }
    pub fn profile(&self) -> Profile {
        self.profile
    }
    pub fn speed(&self, i: usize, m: &Move) -> f64 {
        let speed = m.speed(self.layers[i].thickness, &self.profile);
        if i == 0 && m.extrude {
            speed.min(self.profile.process.first)
        } else {
            speed
        }
    }
    pub fn flow(&self, i: usize, m: &Move) -> f64 {
        self.speed(i, m) * m.width * self.layers[i].thickness * self.profile.filament.multiplier
    }
}

pub(crate) struct Section {
    pub z: f64,
    pub thickness: f64,
    pub area: Shapes,
}
fn sections(
    mesh: &Mesh,
    s: Settings,
    radius: f64,
    progress: &Progress,
) -> Result<Vec<Section>, String> {
    tracked_contours(mesh, s.volume, s.position, s.height, progress)?
        .into_par_iter()
        .map(|l| {
            progress.check()?;
            let area = compact(normalize(&l.contours), 0.005);
            let area = if !area.is_empty()
                && (area.len() > 1 || area[0].len() > 1 || area[0][0].len() > 4)
            {
                compact(close_gaps(&area, radius), 0.0005)
            } else {
                area
            };
            if area.is_empty() {
                return Err(format!("Sezione vuota a Z {:.3} mm.", l.top));
            }
            progress.tick();
            Ok(Section {
                z: l.top,
                thickness: l.thickness,
                area,
            })
        })
        .collect()
}
fn paths(
    data: &[Section],
    s: Settings,
    p: Process,
    progress: &Progress,
) -> Result<Arc<Vec<PrintLayer>>, String> {
    let supports = crate::supports::build(data, s, p.supports, progress)?;
    let budget = AtomicUsize::new(0);
    let mut layers: Vec<PrintLayer> = (0..data.len())
        .into_par_iter()
        .map(|i| {
            progress.check()?;
            let layer = plan(data, i, s, p, &budget, &supports[i])?;
            progress.tick();
            Ok::<_, String>(layer)
        })
        .collect::<Result<_, _>>()?;
    // Parallel layers are independent until we link their travel moves.
    let mut last = [0., 0.];
    for layer in &mut layers {
        layer.moves[0].from = last;
        last = layer.moves.last().unwrap().to;
    }
    Ok(Arc::new(layers))
}

/// The mesh is immutable. Keep only the most recent slice and toolpaths.
#[derive(Default)]
pub struct Engine {
    geometry: Option<(Arc<Mesh>, Settings, Vec<Section>, f64)>,
    planned: Option<(f64, Process, Arc<Vec<PrintLayer>>)>,
    pub slices: usize,
    pub plans: usize,
}
impl Engine {
    pub fn prepare(
        &mut self,
        mesh: Arc<Mesh>,
        s: Settings,
        profile: Profile,
    ) -> Result<Job, String> {
        self.prepare_tracked(mesh, s, profile, &Progress::default())
    }
    pub fn prepare_tracked(
        &mut self,
        mesh: Arc<Mesh>,
        s: Settings,
        profile: Profile,
        progress: &Progress,
    ) -> Result<Job, String> {
        progress.check()?;
        profile.validate(s)?;
        if !self.geometry.as_ref().is_some_and(|(m, k, _, radius)| {
            Arc::ptr_eq(m, &mesh)
                && *radius == profile.process.closing_radius
                && k.volume == s.volume
                && k.position == s.position
                && k.height == s.height
        }) {
            self.geometry = Some((
                mesh.clone(),
                s,
                sections(&mesh, s, profile.process.closing_radius, progress)?,
                profile.process.closing_radius,
            ));
            self.planned = None;
            self.slices += 1;
        } else {
            let n = self.geometry.as_ref().unwrap().2.len();
            progress.start(n);
            progress.completed.store(2 * n, Ordering::Relaxed);
        }
        let p = profile.process;
        let key = Process {
            speed: 0.,
            travel: 0.,
            first: 0.,
            bridge: 0.,
            acceleration: 0.,
            ..p
        };
        if !self
            .planned
            .as_ref()
            .is_some_and(|(w, k, _)| *w == s.width && *k == key)
        {
            let data = &self.geometry.as_ref().unwrap().2;
            self.planned = Some((s.width, key, paths(data, s, p, progress)?));
            self.plans += 1;
        }
        progress.check()?;
        progress.completed.store(
            3 * self.planned.as_ref().unwrap().2.len(),
            Ordering::Relaxed,
        );
        Ok(Job {
            layers: self.planned.as_ref().unwrap().2.clone(),
            profile,
            settings: s,
        })
    }
}
