use orca_rust_core::{
    job::{Engine, Job, Progress, Settings},
    mesh::Mesh,
    profile::Profile,
};
use std::sync::{
    Arc,
    mpsc::{self, Receiver, TryRecvError},
};

type Output = (Engine, Result<Job, String>);
pub struct Session {
    settings: Settings,
    profile: Profile,
    source: Option<Arc<Mesh>>,
    mesh: Option<Arc<Mesh>>,
    job: Option<Job>,
    generation: u64,
    engine: Engine,
    progress: Arc<Progress>,
    pending: Option<(u64, Receiver<Output>)>,
}
impl Session {
    pub fn new(settings: Settings) -> Self {
        let mut profile = Profile::default();
        profile.printer.volume = settings.volume;
        Self {
            settings,
            profile,
            source: None,
            mesh: None,
            job: None,
            generation: 0,
            engine: Engine::default(),
            progress: Arc::default(),
            pending: None,
        }
    }
    fn invalidate(&mut self) {
        self.progress.cancel();
        self.job = None;
        self.generation += 1;
    }
    pub fn clear(&mut self) {
        self.source = None;
        self.mesh = None;
        self.engine = Engine::default();
        self.invalidate();
    }
    pub fn import(&mut self, data: &[u8]) -> Result<(), String> {
        self.clear();
        self.set_mesh(Mesh::from_stl(data)?);
        Ok(())
    }
    pub fn set_mesh(&mut self, mesh: Mesh) {
        self.clear();
        self.source = Some(Arc::new(mesh));
        self.mesh = self.source.clone();
    }
    pub fn transform(&mut self, angles: [f64; 3], scale: f64) -> Result<(), String> {
        let mesh = self.source.as_ref().ok_or("Apri prima un modello STL.")?;
        self.mesh = Some(Arc::new(mesh.transformed(angles, scale)?));
        self.invalidate();
        Ok(())
    }
    pub fn center(&mut self) {
        if let Some(m) = self.mesh() {
            let v = self.settings.volume;
            self.settings.position = m.centered_offset([v.x, v.y]);
            self.invalidate();
        }
    }
    pub fn settings(&self) -> Settings {
        self.settings
    }
    pub fn profile(&self) -> Profile {
        self.profile
    }
    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
        self.profile.printer.volume = settings.volume;
        self.invalidate();
    }
    pub fn set_profile(&mut self, profile: Profile) {
        self.profile = profile;
        self.settings.volume = profile.printer.volume;
        self.invalidate();
    }
    pub fn prepare(&mut self) -> Result<(), String> {
        self.invalidate();
        let mesh = self.mesh.clone().ok_or("Apri prima un modello STL.")?;
        self.job = Some(self.engine.prepare(mesh, self.settings, self.profile)?);
        Ok(())
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn progress(&self) -> f32 {
        self.progress.fraction()
    }
    pub fn cancel(&mut self) {
        self.invalidate();
    }
    pub fn start(&mut self) -> Result<(), String> {
        if self.busy() {
            return Err("Calcolo in corso.".into());
        }
        self.invalidate();
        let mesh = self.mesh.clone().ok_or("Apri prima un modello STL.")?;
        self.progress = Arc::default();
        let progress = self.progress.clone();
        let (s, p) = (self.settings, self.profile);
        let mut engine = std::mem::take(&mut self.engine);
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("slicing".into())
            .spawn(move || {
                let result = engine.prepare_tracked(mesh, s, p, &progress);
                let _ = tx.send((engine, result));
            })
            .map_err(|e| e.to_string())?;
        self.pending = Some((self.generation, rx));
        Ok(())
    }
    pub fn poll(&mut self) -> Option<Result<(), String>> {
        let (version, rx) = self.pending.as_ref()?;
        let current = *version == self.generation;
        let result = rx.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return None;
        }
        self.pending = None;
        let Ok((engine, result)) = result else {
            return Some(Err("Calcolo interrotto.".into()));
        };
        if self.mesh.is_some() {
            self.engine = engine
        }
        if !current {
            return None;
        }
        Some(result.map(|job| self.job = Some(job)))
    }
    pub fn mesh(&self) -> Option<&Mesh> {
        self.mesh.as_deref()
    }
    pub fn shared_mesh(&self) -> Option<Arc<Mesh>> {
        self.mesh.clone()
    }
    pub fn job(&self) -> Option<&Job> {
        self.job.as_ref()
    }
}
