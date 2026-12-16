use super::*;
use orca_rust_core::{
    calibration::{FIELDS, QUOTES, Sheet},
    job::Settings,
    profile::Preset,
};
#[derive(Default)]
pub struct Lab {
    sheet: Sheet,
    path: String,
    plate: String,
    preset: String,
    guide: usize,
    pub(super) correction: i8,
}
fn save(path: &Path, data: &[u8]) -> Result<(), String> {
    File::create_new(path)
        .and_then(|mut f| f.write_all(data))
        .map_err(|e| e.to_string())
}
impl Studio {
    pub fn lab(&mut self, u: &mut ui::Ui) -> Result<(), String> {
        u.collapsing("Calibrazione guidata", |u| self.worksheet(u))
            .body_returned
            .unwrap_or(Ok(()))
    }
    fn worksheet(&mut self, u: &mut ui::Ui) -> Result<(), String> {
        if u.button("Carica provino 40 × 24 × 4").clicked() {
            self.loading = None;
            self.editor.add = false;
            self.load_scene(Scene::read(
                include_bytes!("../../calibration/A1-40x24x4.stl"),
                "Provino A1",
            )?)?;
        }
        let lab = &mut self.lab;
        u.horizontal_wrapped(|u| {
            for (k, label) in ["Temperatura", "Flusso", "Retrazione", "Quote"]
                .into_iter()
                .enumerate()
            {
                u.selectable_value(&mut lab.guide, k, label);
            }
        });
        u.label(["Tre provini separati. Nello slicer ufficiale scegli temperatura nominale e ±5 °C solo entro i limiti del filamento. Confronta adesione e finitura a pari velocità.",
 "Tre provini identici con rapporto base e ±2% nello slicer di destinazione. Mantieni fissa la temperatura. Confronta vuoti e creste sul piano superiore.",
 "Duplica il provino a distanza di 20 mm. Confronta tre lavori con retrazione nominale e ±0,1 mm nei limiti del produttore. Valuta fili e ripartenze.",
 "A freddo misura X, Y, Z e foro sui due assi tre volte. Mantieni orientamento e materiale. Il rapporto mostra media, scarto e intervallo in mm."][lab.guide]);
        u.small("Solo geometria. Imposta e verifica ogni variante nello slicer ufficiale. Nessuna variazione automatica lungo Z.");
        for (k, v) in lab.sheet.metadata.iter_mut().enumerate() {
            u.horizontal(|u| {
                u.label(FIELDS[if k == 9 { 14 } else { k }]);
                u.text_edit_singleline(v);
            });
        }
        for ((label, _), row) in QUOTES.into_iter().zip(&mut lab.sheet.values) {
            u.horizontal(|u| {
                u.label(label);
                for v in row {
                    u.add(ui::TextEdit::singleline(v).desired_width(53.));
                }
            });
        }
        match lab.sheet.report() {
            Ok(r) => u.monospace(r),
            Err(e) => u.small(e),
        };
        if lab.path.is_empty() {
            lab.path = "sessione.csv".into()
        }
        u.text_edit_singleline(&mut lab.path);
        let path = Path::new(lab.path.trim());
        let json = path.extension().is_some_and(|s| s == "json");
        if u.button("Importa CSV / JSON").clicked() {
            lab.sheet = Sheet::read(&read_model(path)?, json)?;
            self.status = Some(("Scheda caricata".into(), false))
        }
        if u.button("Salva nuova scheda").clicked() {
            save(path, &lab.sheet.write(json)?)?;
            self.status = Some(("Scheda salvata".into(), false))
        }
        Ok(())
    }
    pub fn presets(
        &mut self,
        u: &mut ui::Ui,
        p: &mut Profile,
        s: &mut Settings,
    ) -> Result<(), String> {
        if self.lab.plate.is_empty() {
            self.lab.plate = "PEI testurizzato".into()
        }
        if self.lab.preset.is_empty() {
            self.lab.preset = "profilo-1".into()
        }
        let a1 = p.printer.machine == Machine::BambuA1;
        if a1 {
            u.horizontal(|u| {
                u.label("Ugello mm");
                for d in [0.2, 0.4, 0.6, 0.8] {
                    if u.add_enabled(
                        d != 0.2 || self.filament != "TPU",
                        ui::Button::selectable(p.printer.nozzle == d, d.to_string()),
                    )
                    .clicked()
                    {
                        *p = Profile::a1(d, self.filament).unwrap();
                        let defaults = p.settings();
                        s.height = defaults.height;
                        s.width = defaults.width
                    }
                }
            });
        }
        u.collapsing("Profili locali · v1", |u| -> Result<(), String> {
            u.small("Simulazione A1 da dati Orca 2.5.4. Nessuna verifica su macchina.");
            for plate in ["PEI testurizzato", "PEI liscio"] {
                u.selectable_value(&mut self.lab.plate, plate.into(), plate);
            }
            let default = if a1 {
                Profile::a1(p.printer.nozzle, self.filament)?
            } else {
                Profile::default()
            };
            u.label(
                if *p == default
                    && s.height == default.settings().height
                    && s.width == default.settings().width
                {
                    "Valori di base"
                } else {
                    "Personalizzazione locale"
                },
            );
            if u.button("Ripristina base").clicked() {
                *p = default;
                if !a1 {
                    self.filament = "PLA"
                }
                s.height = p.settings().height;
                s.width = p.settings().width;
            }
            u.text_edit_singleline(&mut self.lab.preset);
            let name = self.lab.preset.trim();
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
            {
                return Err("Nome profilo non valido".into());
            }
            let dir = std::env::var_os("APPDATA")
                .or_else(|| std::env::var_os("HOME"))
                .ok_or("Cartella utente assente")?;
            let dir = Path::new(&dir).join("OrcaRust");
            let path = dir.join(format!("{name}.json"));
            u.small(path.display().to_string());
            u.collapsing("Correzione di flusso",|u|{
                u.small("Solo dopo la prova. Seleziona il campione con meno vuoti e creste. Conferma con Salva copia, poi carica la copia per applicarla.");
                u.horizontal(|u|{
                    for delta in [-2,0,2]{u.selectable_value(&mut self.lab.correction,delta,format!("{delta:+}%"));}
                });
                u.label(format!("Rapporto proposto {:.4}",p.filament.multiplier*(1.+self.lab.correction as f64/100.)));
            });
            if u.button("Salva copia").clicked() {
                let mut copy=*p;
                copy.filament.multiplier*=1.+self.lab.correction as f64/100.;
                let data = Preset {
                    version: 1,
                    profile: copy,
                    settings: *s,
                    plate: self.lab.plate.clone(),
                    material: self.filament.into(),
                }
                .encode()?;
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                save(&path, &data)?;self.lab.correction=0;
                self.status = Some(("Copia salvata".into(), false))
            }
            if u.button("Carica copia").clicked() {
                let preset = Preset::decode(&read_model(&path)?)?;
                if preset.profile.printer.machine != p.printer.machine {
                    return Err("Seleziona prima la macchina corrispondente".into());
                }
                *p = preset.profile;self.lab.correction=0;
                s.height = preset.settings.height;
                s.width = preset.settings.width;
                self.lab.plate = preset.plate;
                self.filament = match preset.material.as_str() {
                    "TPU" => "TPU",
                    "PETG" => "PETG",
                    _ => "PLA",
                };
            }
            Ok(())
        })
        .body_returned
        .unwrap_or(Ok(()))
    }
}
