use orca_rust_core::{
    job::{Job, Settings},
    mesh::Mesh,
};
pub struct Session {
    settings: Settings,
    mesh: Option<Mesh>,
    job: Option<Job>,
}
impl Session {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            mesh: None,
            job: None,
        }
    }
    pub fn clear(&mut self) {
        self.mesh = None;
        self.job = None;
    }
    pub fn import(&mut self, data: &[u8]) -> Result<(), String> {
        self.clear();
        self.mesh = Some(Mesh::from_stl(data)?);
        Ok(())
    }
    pub fn settings(&self) -> Settings {
        self.settings
    }
    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
        self.job = None;
    }
    pub fn prepare(&mut self) -> Result<(), String> {
        self.job = None;
        let mesh = self.mesh.as_ref().ok_or("Apri prima un modello STL.")?;
        self.job = Some(Job::prepare(mesh, self.settings)?);
        Ok(())
    }
    pub fn mesh(&self) -> Option<&Mesh> {
        self.mesh.as_ref()
    }
    pub fn job(&self) -> Option<&Job> {
        self.job.as_ref()
    }
}

pub mod viewport;
