//! Nominal geometry only. See docs/non-planar.md for sources and assumptions.
mod assembly;
use crate::{
    job::{Job, Settings},
    mesh::Mesh,
    slice::{Point2, Volume},
};
pub use assembly::{A1_PARTS, Part};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Toolhead {
    /// Registered local A1 assembly. Geometry is fixed in the active tip frame.
    pub cad: bool,
    /// Included angle of the *outer* cone, in degrees. The axis stays vertical.
    pub cone_deg: f64,
    pub tip_diameter: f64,
    /// Maximum allowed angle between the surface normal and the nozzle axis.
    pub incidence_deg: f64,
    pub step_deg: f64,
    pub nozzle_height: f64,
    pub radius: f64,
    /// Centre of the head envelope relative to the active nozzle.
    pub offset: Point2,
    pub rod_height: f64,
    pub clearance: f64,
    pub assembly: Option<[Part; A1_PARTS.len()]>,
}

impl Toolhead {
    pub fn slope_limit(&self) -> f64 {
        self.incidence_deg.min(90. - self.cone_deg / 2.)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let dimensions_ok = [
            self.tip_diameter,
            self.nozzle_height,
            self.radius,
            self.rod_height,
            self.clearance,
        ]
        .iter()
        .all(|v| *v > 0. && *v <= 1000.);
        let angles_ok = [
            (self.cone_deg, 180.),
            (self.step_deg, 90.),
            (self.incidence_deg, 90.),
        ]
        .iter()
        .all(|&(value, limit)| 0. < value && value < limit);
        if !dimensions_ok
            || !angles_ok
            || !self
                .offset
                .iter()
                .all(|v| v.abs() + self.tip_diameter / 2. <= self.radius)
            || self.clearance >= self.nozzle_height.min(self.rod_height)
        {
            return Err("Angoli, ingombri o margine della testina non validi.".into());
        }
        if self.cad {
            if !crate::cad::AVAILABLE
                || self.assembly.is_some()
                || self.offset != [0., 0.]
                || self.tip_diameter != 1.
                || self.cone_deg != crate::cad::CONE_DEG
                || self.nozzle_height != 2.
            {
                return Err("Geometria CAD A1 assente o parametri CAD incoerenti.".into());
            }
            return Ok(());
        }
        self.validate_assembly()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Machine {
    pub name: &'static str,
    pub volume: Volume,
    pub head: Toolhead,
    pub dual: bool,
    /// Maximum allowed change to the original surface in mm. Zero keeps strict mode.
    pub max_drop: f64,
    excluded_corner: bool,
    saved_parametric: Option<Toolhead>,
}

impl Machine {
    /// Exchange only the geometry, retaining the user's process limits.
    pub fn with_cad(mut self, enabled: bool) -> Result<Self, String> {
        if self.name != "A1" || (enabled && !crate::cad::AVAILABLE) {
            return Err("Il modello CAD locale richiede il profilo A1 e i dati STEP.".into());
        }
        if self.head.cad == enabled {
            return Ok(self);
        }
        let mut h = if enabled {
            self.saved_parametric = Some(self.head);
            BAMBU[0].head
        } else {
            self.saved_parametric.take().unwrap_or(BAMBU[0].head)
        };
        h.incidence_deg = self.head.incidence_deg;
        h.step_deg = self.head.step_deg;
        h.clearance = self.head.clearance;
        h.rod_height = self.head.rod_height;
        if enabled {
            h.cad = true;
            h.assembly = None;
            h.tip_diameter = 1.;
            h.cone_deg = crate::cad::CONE_DEG;
            h.nozzle_height = 2.;
        }
        self.head = h;
        Ok(self)
    }

    pub fn prepare(self, mesh: &Mesh, s: Settings) -> Result<Job, String> {
        crate::job::simulation::Simulation::prepare(mesh, s, Some(self))?.into_job()
    }
    pub(crate) fn settings_for(self, mesh: &Mesh, mut s: Settings) -> Result<Settings, String> {
        s.volume = self.volume;
        if !self.max_drop.is_finite() || !(0.0..=self.volume.z).contains(&self.max_drop) {
            return Err("Tolleranza di correzione Z non valida.".into());
        }
        if self.excluded_corner
            && mesh.triangles().iter().any(|tri| {
                tri.iter().any(|p| p[0] + s.position[0] <= 18.)
                    && tri.iter().any(|p| p[1] + s.position[1] <= 28.)
            })
        {
            return Err("Modello vicino alla zona esclusa del piatto (18 × 28 mm).".into());
        }
        if !(0.08..=0.28).contains(&s.height) {
            return Err("Per il profilo da 0,4 mm usa altezze da 0,08 a 0,28 mm.".into());
        }
        Ok(s)
    }
}

#[allow(clippy::too_many_arguments)]
const fn machine(
    name: &'static str,
    x: f64,
    y: f64,
    z: f64,
    nozzle_height: f64,
    radius: f64,
    rod_height: f64,
    excluded_corner: bool,
    dual: bool,
) -> Machine {
    Machine {
        name,
        volume: Volume { x, y, z },
        dual,
        max_drop: 0.,
        excluded_corner,
        saved_parametric: None,
        head: Toolhead {
            cad: false,
            nozzle_height,
            radius,
            rod_height,
            // Demonstration values, NOT Bambu Lab nozzle measurements.
            cone_deg: 60.,
            tip_diameter: 0.6,
            incidence_deg: 20.,
            step_deg: 5.,
            offset: [0., 0.],
            clearance: 0.2,
            assembly: None,
        },
    }
}

const fn a1() -> Machine {
    let mut profile = machine("A1", 256., 256., 256., 4.76, 73., 25., false, false);
    profile.head.assembly = Some(A1_PARTS);
    profile
}

// Bambu Studio BBL 02.09.00.89, 0.4 mm, first extruder.
#[rustfmt::skip]
pub const BAMBU: &[Machine] = &[
    a1(),
    machine("A1 mini", 180., 180., 180., 4.76, 73., 25., false, false),
    machine("A2L", 330., 320., 325., 4.76, 73., 25., false, false),
    machine("H2C", 325., 320., 320., 4., 96., 47.4, false, true),
    machine("H2D", 325., 320., 320., 4., 96., 47.4, false, true),
    machine("H2D Pro", 325., 320., 320., 4., 96., 47.4, false, true),
    machine("H2S", 340., 320., 340., 4., 81., 33., false, false),
    machine("H3C", 330., 320., 325., 4., 95., 26., false, false),
    machine("P1P", 256., 256., 250., 4.2, 68., 34., true, false),
    machine("P1S", 256., 256., 250., 4.2, 68., 34., true, false),
    machine("P2S", 256., 256., 256., 4.2, 72., 32.5, false, false),
    machine("P3C", 256., 256., 260., 4., 92., 26., false, false),
    machine("X1", 256., 256., 250., 4.2, 68., 34., true, false),
    machine("X1 Carbon", 256., 256., 250., 4.2, 68., 34., true, false),
    machine("X1E", 256., 256., 250., 4.2, 68., 34., true, false),
    machine("X2D", 256., 256., 261., 4., 60., 32.8, false, true),
];
