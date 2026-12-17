//! Shared path planning for planar, conveyor and non-planar A1 slicing.
mod geometry;
pub(crate) use geometry::footprint;
mod render;
use crate::{
    mesh::Mesh,
    slice::{self, Point2},
};
pub use geometry::polyhole;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

macro_rules! options {
 ($name:ident, $($v:ident => $text:literal),+) => {
 #[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
 pub enum $name { $($v),+ }
 impl $name {
 pub const ALL:&'static[Self]=&[$(Self::$v),+];
 pub fn label(self)->&'static str { match self {$(Self::$v=>$text),+} }
 }
 };
}
options!(Order,Inside=>"Interna → esterna",Outside=>"Esterna → interna",Sandwich=>"Sandwich");
options!(Seam,Rear=>"Posteriore",Front=>"Anteriore",Nearest=>"Più vicina",Staggered=>"Sfalsata");
options!(Fill,Raster=>"Raster 0°",Diagonal=>"Raster −45°",Lines=>"Linee alternate",Grid=>"Griglia",Triangles=>"Triangoli",Concentric=>"Concentrico");
options!(Calibration,Off=>"STL attivo",Temperature=>"Torre temperatura",Flow=>"Flusso",Retraction=>"Retrazione",Pressure=>"Pressure advance",Speed=>"Velocità",Volumetric=>"Portata volumetrica");
options!(Mode,Single=>"Singolo",Copy=>"Copia",Mirror=>"Specchio");
options!(Dialect,Marlin=>"Marlin",Klipper=>"Klipper",Bambu=>"Bambu Lab",Prusa=>"Prusa",Custom=>"Personalizzato");
options!(ZoneKind,Block=>"Blocca",Force=>"Forza");
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub kind: ZoneKind,
    pub bounds: [f64; 4],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Printer {
    pub name: String,
    pub size: [f64; 3],
    pub dialect: Dialect,
    pub nozzle: f64,
    pub tilt: f64,
    pub heads: usize,
    pub clearance: f64,
    /// Firmware-specific commands for copy/mirror mode and return to primary.
    pub parallel_codes: [String; 3],
}
impl Printer {
    pub fn new(name: &str, size: [f64; 3], dialect: Dialect) -> Self {
        Self {
            name: name.into(),
            size,
            dialect,
            nozzle: 0.4,
            tilt: 0.,
            heads: 1,
            clearance: 10.,
            parallel_codes: Default::default(),
        }
    }
    pub fn presets() -> Vec<Self> {
        use Dialect::*;
        let mut v = vec![
            Self::new("Voron 2.4 · 300", [300., 300., 300.], Klipper),
            Self::new("Prusa MK4S", [250., 210., 220.], Prusa),
            Self::new("Prusa MINI+", [180., 180., 180.], Prusa),
            Self::new("Creality Ender-3 V2", [220., 220., 250.], Marlin),
            Self::new("Creality K1", [220., 220., 250.], Klipper),
            Self::new("Voron Trident 250", [250., 250., 250.], Klipper),
            Self::new("Sovol SV06", [220., 220., 250.], Marlin),
            Self::new("Anycubic Kobra 2", [220., 220., 250.], Marlin),
        ];
        let mut belt = Self::new("Creality CR-30 · nastro", [200., 1000., 170.], Marlin);
        belt.tilt = 45.;
        v.push(belt);
        for (name, heads) in [("IDEX · 2", 2), ("IQEX · 4", 4)] {
            let mut p = Self::new(name, [heads as f64 * 160., 250., 250.], Custom);
            p.heads = heads;
            v.push(p);
        }
        v.extend(crate::machine::BAMBU.iter().map(|m| {
            Self::new(
                &format!("Bambu Lab {}", m.name),
                [m.volume.x, m.volume.y, m.volume.z],
                Bambu,
            )
        }));
        v
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Sweep {
    pub kind: Calibration,
    pub start: f64,
    pub step: f64,
    pub count: usize,
    pub height: f64,
}
impl Sweep {
    pub fn new(kind: Calibration) -> Self {
        use Calibration::*;
        let (start, step) = match kind {
            Off | Temperature => (230., -5.),
            Flow => (0.9, 0.05),
            Retraction => (0., 0.4),
            Pressure => (0., 0.015),
            Speed => (30., 15.),
            Volumetric => (5., 2.),
        };
        Self {
            kind,
            start,
            step,
            count: 5,
            height: 4.,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plate {
    #[serde(default)]
    pub non_planar_a1: bool,
    pub printer: Printer,
    pub mode: Mode,
    pub offset: Point2,
    pub height: f64,
    pub width: f64,
    pub walls: usize,
    pub precise: bool,
    pub order: Order,
    pub seam: Seam,
    pub scarf: f64,
    pub polyholes: bool,
    pub twist: bool,
    pub fill: Fill,
    pub density: f64,
    pub skins: usize,
    pub supports: bool,
    pub optimize: bool,
    pub angle: f64,
    pub support_gap: f64,
    pub support_xy: f64,
    pub zones: Vec<Zone>,
    pub ears: f64,
    pub adaptive: bool,
    pub margin: f64,
    /// Unreachable distances from left, front, right and back bed edges.
    #[serde(default)]
    pub probe_insets: [f64; 4],
    pub temp: f64,
    pub bed: f64,
    pub flow: f64,
    pub pressure: f64,
    pub retract: f64,
    pub speed: f64,
    pub outer_speed: f64,
    pub first_speed: f64,
    pub travel: f64,
    pub max_flow: f64,
    pub sweep: Sweep,
}
impl Default for Plate {
    fn default() -> Self {
        Self {
            non_planar_a1: false,
            printer: Printer::presets().remove(0),
            mode: Mode::Single,
            offset: [0.; 2],
            height: 0.2,
            width: 0.42,
            walls: 3,
            precise: true,
            order: Order::Sandwich,
            seam: Seam::Rear,
            scarf: 0.,
            polyholes: false,
            twist: false,
            fill: Fill::Lines,
            density: 20.,
            skins: 3,
            supports: false,
            optimize: false,
            angle: 45.,
            support_gap: 0.2,
            support_xy: 0.3,
            zones: Vec::new(),
            ears: 0.,
            adaptive: false,
            margin: 5.,
            probe_insets: [0.; 4],
            temp: 210.,
            bed: 60.,
            flow: 1.,
            pressure: 0.,
            retract: 0.8,
            speed: 60.,
            outer_speed: 35.,
            first_speed: 20.,
            travel: 120.,
            max_flow: 16.,
            sweep: Sweep::new(Calibration::Off),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Wall(usize),
    Fill,
    Skin,
    Support,
    Interface,
    Ear,
    Scarf,
}
#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub role: Role,
    pub filament: f64,
    pub speed: f64,
}
#[derive(Debug, Clone, Copy)]
pub struct Tune {
    pub temperature: f64,
    pub flow: f64,
    pub retract: f64,
    pub pressure: f64,
    pub speed: f64,
    pub band: usize,
}
#[derive(Debug)]
pub struct Layer {
    pub lines: Vec<Line>,
    pub z: f64,
    pub height: f64,
    pub tune: Tune,
    pub unsupported: f64,
}
#[derive(Debug)]
pub struct Plan {
    pub plate: Plate,
    pub layers: Vec<Layer>,
    pub zones: Vec<[f64; 4]>,
    pub probe: Option<[f64; 4]>,
    pub bounds: [f64; 4],
    pub holes: usize,
    pub ears: usize,
    pub modified_area: f64,
}
fn check(ok: bool, msg: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(msg.into()) }
}
impl Plate {
    /// Fixed material and machine settings of the offline A1 driver.
    pub fn a1_cad() -> Self {
        Self {
            non_planar_a1: true,
            printer: Printer::new("Bambu Lab A1", [256.; 3], Dialect::Bambu),
            width: 0.4,
            temp: 220.,
            bed: 65.,
            flow: 0.98,
            speed: 40.,
            travel: 100.,
            ..Self::default()
        }
    }

    pub(crate) fn validate_a1(&self) -> Result<(), String> {
        self.validate()?;
        let a = Self::a1_cad();
        check(
            self.non_planar_a1
                && self.printer == a.printer
                && self.mode == Mode::Single
                && self.width == a.width
                && self.height == a.height
                && self.flow == a.flow
                && self.temp == a.temp
                && self.bed == a.bed
                && self.retract == a.retract
                && self.pressure == a.pressure,
            "Richiesto il preset A1 CAD · 0,40 × 0,20 mm · PLA Basic 220/65 °C · flusso 0,98 · retrazione 0,8 mm.",
        )?;
        check(
            self.sweep.kind == Calibration::Off
                && !self.supports
                && !self.optimize
                && self.zones.is_empty()
                && !self.adaptive
                && self.scarf == 0.
                && self.ears == 0.,
            "A1 non planare · disattiva calibrazione, supporti, zone, ottimizzazione, mesh adattiva, scarf e orecchie.",
        )
    }

    pub fn json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }
    pub fn from_json(s: &str) -> Result<Self, String> {
        check(s.len() <= 128 * 1024, "Profilo troppo grande")?;
        let p: Self = serde_json::from_str(s).map_err(|e| e.to_string())?;
        p.validate()?;
        Ok(p)
    }
    pub fn wall_order(&self, layer: usize) -> Vec<usize> {
        let mut ids: Vec<_> = (0..self.walls).collect();
        if self.order != Order::Outside {
            ids.reverse();
        }
        if self.order == Order::Sandwich && layer > 0 && self.walls >= 3 {
            ids = vec![1, 0];
            ids.extend(2..self.walls);
        }
        ids
    }
    pub fn inset(&self, i: usize, h: f64) -> f64 {
        let overlap = h * (1. - PI / 4.);
        // Orca Classic applies Precise Wall only to Inner/Outer.
        // Keep the experimental A1 CAD profile's existing spacing policy.
        let precise = self.precise && (self.order == Order::Inside || self.non_planar_a1);
        self.width / 2.
            + i as f64 * (self.width - overlap)
            + if precise && i > 0 { overlap } else { 0. }
    }
    pub fn tune(&self, band: usize) -> Result<Tune, String> {
        let mut t = Tune {
            temperature: self.temp,
            flow: self.flow,
            retract: self.retract,
            pressure: self.pressure,
            speed: self.speed,
            band,
        };
        let v = self.sweep.start + band as f64 * self.sweep.step;
        use Calibration::*;
        match self.sweep.kind {
            Off => (),
            Temperature => t.temperature = v,
            Flow => t.flow = v,
            Retraction => t.retract = v,
            Pressure => t.pressure = v,
            Speed => t.speed = v,
            Volumetric => {
                check(
                    v > 0. && v <= self.max_flow,
                    "Portata richiesta oltre il limite",
                )?;
                t.speed =
                    v / (self.flow * self.height * (self.width - self.height * (1. - PI / 4.)));
            }
        }
        check(
            (120.0..=320.).contains(&t.temperature)
                && (0.5..=1.5).contains(&t.flow)
                && (0.0..=12.).contains(&t.retract)
                && (0.0..=2.).contains(&t.pressure)
                && (1.0..=500.).contains(&t.speed),
            "Temperatura, portata, retrazione, pressione o velocità fuori intervallo",
        )?;
        Ok(t)
    }
    fn validate(&self) -> Result<(), String> {
        let p = &self.printer;
        let belt = p.tilt != 0.;
        let [l, f, r, b] = self.probe_insets;
        check(
            self.probe_insets.iter().all(|n| n.is_finite() && *n >= 0.)
                && l + r < p.size[0]
                && f + b < p.size[1],
            "Zona raggiungibile dalla sonda non valida",
        )?;
        check(
            p.name.len() <= 128 && !p.name.contains(['\n', '\r']),
            "Nome macchina non valido",
        )?;
        check(
            p.size.iter().all(|n| (20.0..=1000.).contains(n))
                && (0.2..=1.2).contains(&p.nozzle)
                && (0.04..=p.nozzle * 0.8).contains(&self.height)
                && (p.nozzle * 0.8..=p.nozzle * 2.).contains(&self.width)
                && self.height < self.width,
            "Dimensioni macchina o estrusione non valide",
        )?;
        check(
            (1..=12).contains(&self.walls)
                && self.skins <= 50
                && (0.0..=100.).contains(&self.density)
                && (0.0..=80.).contains(&self.scarf)
                && (1.0..=89.).contains(&self.angle)
                && (0.0..=5.).contains(&self.support_gap)
                && (0.0..=10.).contains(&self.support_xy)
                && (0.0..=30.).contains(&self.ears)
                && (0.0..=100.).contains(&self.margin),
            "Parametri geometrici fuori intervallo",
        )?;
        check(
            (0.0..=130.).contains(&self.bed)
                && (0.1..=150.).contains(&self.max_flow)
                && [self.outer_speed, self.first_speed, self.travel]
                    .iter()
                    .all(|x| (1.0..=600.).contains(x))
                && self.offset.iter().all(|x| x.is_finite()),
            "Limiti di processo non validi",
        )?;
        check(
            matches!(p.heads, 1 | 2 | 4)
                && (0.0..=100.).contains(&p.clearance)
                && (self.mode == Mode::Single
                    || p.heads >= 2 && p.clearance * 2. < p.size[0] / p.heads as f64),
            "Configurazione carrelli non valida",
        )?;
        check(
            !belt
                || (20.0..=80.).contains(&p.tilt)
                    && self.mode == Mode::Single
                    && !self.adaptive
                    && self.ears == 0.
                    && self.sweep.kind == Calibration::Off,
            "Nastro 20–80° con STL, senza copie, orecchie o mesh",
        )?;
        check(
            self.zones.len() <= 100
                && self.zones.iter().all(|z| {
                    let [x, y, a, b] = z.bounds;
                    x < a && y < b && z.bounds.iter().all(|n| n.is_finite() && n.abs() < 1e6)
                }),
            "Zona supporti non valida",
        )?;
        check(
            (2..=50).contains(&self.sweep.count)
                && (self.height..=50.).contains(&self.sweep.height)
                && self.sweep.start.is_finite()
                && self.sweep.step.is_finite()
                && (self.sweep.kind == Calibration::Off || self.sweep.step != 0.),
            "Sequenza di calibrazione non valida",
        )?;
        for i in 0..self.sweep.count {
            let tune = self.tune(i)?;
            if self.sweep.kind == Calibration::Speed {
                let area = (self.width - self.height * (1. - PI / 4.)) * self.height;
                check(
                    area * tune.flow * tune.speed <= self.max_flow,
                    "La portata massima falserebbe la prova di velocità",
                )?;
            }
        }
        check(
            p.parallel_codes
                .iter()
                .all(|s| s.len() <= 256 && !s.contains(['\n', '\r', '\0'])),
            "Comando parallelo non valido",
        )
    }
    pub fn zones(&self) -> Vec<[f64; 4]> {
        let [x, y, _] = self.printer.size;
        if self.mode == Mode::Single {
            return vec![[0., 0., x, y]];
        }
        let n = self.printer.heads;
        let dx = x / n as f64;
        let c = self.printer.clearance;
        (0..n)
            .map(|i| [i as f64 * dx + c, 0., (i + 1) as f64 * dx - c, y])
            .collect()
    }
    pub fn slice(&self, mesh: Option<&Mesh>) -> Result<Plan, String> {
        self.validate()?;
        check(
            !self.non_planar_a1,
            "Il piatto non planare richiede la simulazione CAD A1.",
        )?;
        geometry::slice(self, mesh)
    }
}
impl Plan {
    pub fn instance(&self, mut p: [f64; 3], head: usize) -> [f64; 3] {
        let [lo, _, hi, _] = self.zones[head];
        let x = p[0] - self.zones[0][0];
        p[0] = if self.plate.mode == Mode::Mirror && head % 2 == 1 {
            hi - x
        } else {
            lo + x
        };
        p
    }
    /// Machine coordinates for an inclined X gantry. Y is distance from the
    /// belt along the gantry, Z is forward belt travel.
    pub fn machine_point(&self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        let a = self.plate.printer.tilt.to_radians();
        if a == 0. {
            [x, y, z]
        } else {
            [x, z / a.tan() - y, z / a.sin()]
        }
    }
}
