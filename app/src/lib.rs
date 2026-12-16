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

pub struct ProfileReport {
    pub layers: usize,
    pub alerts: usize,
    pub warning: Option<String>,
    pub max_slope: f64,
    pub limiting: Option<(f64, &'static str)>,
    pub drop_mm: f64,
    pub duration: f64,
    pub exportable: bool,
    pub thickness: [f64; 2],
}

impl ProfileReport {
    fn from_simulation(sim: &Simulation) -> Self {
        let slopes = sim.local_slopes();
        let limiting = slopes
            .iter()
            .filter(|l| l.angle > 0.)
            .min_by(|a, b| a.limit.total_cmp(&b.limit))
            .map(|l| (l.limit, l.component));
        let thickness = sim
            .steps()
            .iter()
            .map(|s| s.thickness)
            .filter(|&t| t > 0.)
            .fold([f64::INFINITY, 0.], |[min, max], v| {
                [min.min(v), max.max(v)]
            });
        Self {
            layers: sim.layer_count(),
            alerts: sim.alerts().len(),
            warning: sim.alerts().first().map(|a| a.message.clone()),
            max_slope: slopes.iter().map(|l| l.angle).fold(0., f64::max),
            limiting,
            drop_mm: sim
                .exportable()
                .and_then(Job::correction)
                .map_or(0., |c| c.max_drop),
            duration: sim.duration(),
            exportable: sim.exportable().is_some(),
            thickness,
        }
    }
}

impl Session {
    /// Compare the two A1 geometries at identical process settings. Keep the
    /// active simulation and its export decision intact even if one fails.
    pub fn compare_a1(&self) -> [Result<ProfileReport, String>; 2] {
        [false, true].map(|cad| {
            let mesh = self.mesh().ok_or("Apri prima un modello STL.")?;
            let machine = self.machine.with_cad(cad)?;
            if self.non_planar
                && cad == self.machine.head.cad
                && let Some(sim) = self.simulation()
            {
                return Ok(ProfileReport::from_simulation(sim));
            }
            Simulation::prepare(mesh, self.settings, Some(machine))
                .map(|sim| ProfileReport::from_simulation(&sim))
        })
    }
}
