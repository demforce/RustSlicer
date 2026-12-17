//! Versioned, local single-extruder simulation profiles. Positions belong to the job.
use crate::{
    job::{Settings, WallMode},
    slice::{Point2, Volume},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

const MAX_BYTES: u64 = 64 * 1024;
pub const A1_NOZZLES: [f64; 4] = [0.2, 0.4, 0.6, 0.8];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    A1,
    Generic,
}

impl Preset {
    pub fn profile(self) -> Profile {
        let json = match self {
            Self::A1 => include_str!("../profiles/a1.json"),
            Self::Generic => include_str!("../profiles/generic.json"),
        };
        Profile::from_json(json).expect("profilo incorporato non valido")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterProfile {
    pub model: Preset,
    pub name: String,
    pub volume_mm: Volume,
    pub nozzle_mm: f64,
    pub filament_mm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProcessSettings {
    pub layer_height_mm: f64,
    pub line_width_mm: f64,
    pub wall_mode: WallMode,
    pub wall_count: u8,
    pub infill_density_percent: u8,
    pub top_solid_layers: u8,
    pub bottom_solid_layers: u8,
    pub extrusion_mm_s: f64,
    pub travel_mm_s: f64,
    pub z_mm_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EstimationSettings {
    pub density_g_cm3: f64,
    pub extrusion_accel_mm_s2: f64,
    pub travel_accel_mm_s2: f64,
    pub z_accel_mm_s2: f64,
    pub junction_deviation_mm: f64,
}

impl Default for EstimationSettings {
    fn default() -> Self {
        Self {
            density_g_cm3: 1.24,
            extrusion_accel_mm_s2: 1000.,
            travel_accel_mm_s2: 2000.,
            z_accel_mm_s2: 100.,
            junction_deviation_mm: 0.02,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    pub printer: PrinterProfile,
    pub process: ProcessSettings,
    pub estimation: EstimationSettings,
}

impl Default for Profile {
    fn default() -> Self {
        Preset::A1.profile()
    }
}

impl Profile {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 3 {
            return Err(format!(
                "Versione del profilo non supportata: {}.",
                self.version
            ));
        }
        let e = &self.estimation;
        if !(0.01..=30.).contains(&e.density_g_cm3) {
            return Err("La densità del materiale deve essere tra 0,01 e 30 g/cm³.".into());
        }
        if [
            e.extrusion_accel_mm_s2,
            e.travel_accel_mm_s2,
            e.z_accel_mm_s2,
        ]
        .iter()
        .any(|a| !(0.01..=100_000.).contains(a))
        {
            return Err("Le accelerazioni devono essere tra 0,01 e 100000 mm/s².".into());
        }
        if !(0.0..=10.).contains(&e.junction_deviation_mm) {
            return Err("La deviazione di giunzione deve essere tra 0 e 10 mm.".into());
        }
        let p = &self.printer;
        if p.name.trim().is_empty()
            || p.name.chars().count() > 80
            || p.name.chars().any(char::is_control)
        {
            return Err("Indica un nome di stampante da 1 a 80 caratteri.".into());
        }
        let v = p.volume_mm;
        if !v.is_valid() || v.x.min(v.y).min(v.z) < 0.01 {
            return Err("Le dimensioni del volume devono essere tra 0,01 e 1000 mm.".into());
        }
        if p.model == Preset::A1 {
            if [v.x, v.y, v.z] != [256.; 3] {
                return Err("Il volume della A1 è 256 × 256 × 256 mm. Per altre dimensioni usa Generic FDM.".into());
            }
            if !A1_NOZZLES.contains(&p.nozzle_mm) {
                return Err("Ugello A1 non valido. Usa 0,2, 0,4, 0,6 o 0,8 mm.".into());
            }
        }
        if !(0.15..=1.2).contains(&p.nozzle_mm) {
            return Err("Diametro ugello fuori intervallo (0,15–1,20 mm).".into());
        }
        if !(1.0..=3.0).contains(&p.filament_mm) {
            return Err("Diametro filamento fuori intervallo (1–3 mm).".into());
        }
        let s = self.process;
        if !(1..=10).contains(&s.wall_count) {
            return Err("Il numero di pareti deve essere tra 1 e 10.".into());
        }
        if s.infill_density_percent > 100 {
            return Err("La densità di riempimento deve essere tra 0 e 100%.".into());
        }
        if s.top_solid_layers > 20 || s.bottom_solid_layers > 20 {
            return Err("Gli strati superiori e inferiori devono essere tra 0 e 20.".into());
        }
        if !(0.15..=1.2).contains(&s.line_width_mm) {
            return Err("Larghezza linea fuori intervallo (0,15–1,20 mm).".into());
        }
        if !(0.02..=s.line_width_mm.min(p.nozzle_mm)).contains(&s.layer_height_mm) {
            return Err("Altezza strato minima 0,02 mm, massima pari al minore tra ugello e larghezza linea.".into());
        }
        if [s.extrusion_mm_s, s.travel_mm_s, s.z_mm_s]
            .iter()
            .any(|speed| !(0.01..=500.).contains(speed))
        {
            return Err("Le velocità devono essere comprese tra 0,01 e 500 mm/s.".into());
        }
        Ok(())
    }

    pub fn settings(&self, position: Point2) -> Settings {
        Settings {
            volume: self.printer.volume_mm,
            position,
            height: self.process.layer_height_mm,
            width: self.process.line_width_mm,
        }
    }

    // Existing callers provided no nozzle. Use the nominal line width for it.
    pub fn from_settings(s: Settings, mode: WallMode) -> Self {
        let mut profile = Preset::Generic.profile();
        profile.printer.volume_mm = s.volume;
        profile.printer.nozzle_mm = s.width;
        profile.process.line_width_mm = s.width;
        profile.process.layer_height_mm = s.height;
        profile.process.wall_mode = mode;
        profile.process.wall_count = 1;
        profile.process.infill_density_percent = 100;
        profile.process.top_solid_layers = 0;
        profile.process.bottom_solid_layers = 0;
        profile
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let invalid = |e: serde_json::Error| format!("Profilo JSON non valido: {e}");
        let header: Header = serde_json::from_str(json).map_err(invalid)?;
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct LegacyProfile<P> {
            #[serde(rename = "version")]
            _version: u32,
            printer: PrinterProfile,
            process: P,
        }
        let profile: Self = match header.version {
            3 => serde_json::from_str(json).map_err(invalid)?,
            2 => {
                let old: LegacyProfile<ProcessSettings> =
                    serde_json::from_str(json).map_err(invalid)?;
                Self {
                    version: 3,
                    printer: old.printer,
                    process: old.process,
                    estimation: EstimationSettings::default(),
                }
            }
            1 => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct LegacyProcess {
                    layer_height_mm: f64,
                    line_width_mm: f64,
                    wall_mode: WallMode,
                    extrusion_mm_s: f64,
                    travel_mm_s: f64,
                    z_mm_s: f64,
                }
                let old: LegacyProfile<LegacyProcess> =
                    serde_json::from_str(json).map_err(invalid)?;
                let s = old.process;
                Self {
                    version: 3,
                    estimation: EstimationSettings::default(),
                    printer: old.printer,
                    process: ProcessSettings {
                        layer_height_mm: s.layer_height_mm,
                        line_width_mm: s.line_width_mm,
                        wall_mode: s.wall_mode,
                        extrusion_mm_s: s.extrusion_mm_s,
                        travel_mm_s: s.travel_mm_s,
                        z_mm_s: s.z_mm_s,
                        wall_count: 1,
                        infill_density_percent: 100,
                        top_solid_layers: 0,
                        bottom_solid_layers: 0,
                    },
                }
            }
            n => return Err(format!("Versione del profilo non supportata: {n}.")),
        };
        profile.validate()?;
        Ok(profile)
    }

    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string_pretty(self)
            .map_err(|e| format!("Impossibile serializzare il profilo: {e}"))
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("Impossibile aprire il profilo: {e}"))?;
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("Serve un file JSON regolare.".into());
        }
        let mut json = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut json)
            .map_err(|e| format!("Profilo illeggibile: {e}"))?;
        if json.len() as u64 > MAX_BYTES {
            return Err("Il profilo supera 64 KiB.".into());
        }
        Self::from_json(
            std::str::from_utf8(&json)
                .map_err(|_| "Il profilo deve essere un file JSON in formato UTF-8.")?,
        )
    }

    /// Save a new copy, never replace an existing profile or unrelated file.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = self.to_json()?;
        let mut file = File::create_new(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                "Il file esiste già. Scegli un nome nuovo per il profilo.".into()
            } else {
                format!("Impossibile creare il profilo: {e}")
            }
        })?;
        writeln!(file, "{json}")
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("Salvataggio profilo non riuscito: {e}"))
    }
}
