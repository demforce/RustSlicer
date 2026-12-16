use orca_rust_core::{
    job::{Job, Settings, simulation::Simulation},
    machine::{BAMBU, Machine},
    mesh::Mesh,
};
pub struct Session {
    settings: Settings,
    mesh: Option<Mesh>,
    simulation: Option<Simulation>,
    non_planar: bool,
    machine: Machine,
}
impl Session {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            mesh: None,
            simulation: None,
            non_planar: false,
            machine: BAMBU[0],
        }
    }
    pub fn clear(&mut self) {
        self.mesh = None;
        self.simulation = None;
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
        self.simulation = None;
    }
    pub fn non_planar(&self) -> bool {
        self.non_planar
    }
    pub fn set_non_planar(&mut self, enabled: bool) {
        if enabled != self.non_planar {
            self.non_planar = enabled;
            self.simulation = None;
        }
    }
    pub fn machine(&self) -> Machine {
        self.machine
    }
    pub fn set_machine(&mut self, machine: Machine) {
        self.machine = machine;
        self.simulation = None;
    }
    pub fn prepare(&mut self) -> Result<(), String> {
        self.simulation = None;
        let mesh = self.mesh.as_ref().ok_or("Apri prima un modello STL.")?;
        self.simulation = Some(Simulation::prepare(
            mesh,
            self.settings,
            self.non_planar.then_some(self.machine),
        )?);
        Ok(())
    }
    pub fn mesh(&self) -> Option<&Mesh> {
        self.mesh.as_ref()
    }
    pub fn job(&self) -> Option<&Job> {
        self.simulation.as_ref().and_then(Simulation::exportable)
    }
    pub fn simulation(&self) -> Option<&Simulation> {
        self.simulation.as_ref()
    }
}
