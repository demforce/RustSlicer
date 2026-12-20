//! Measurements are session data. Changing them does not invalidate slicing.
use crate::ui;
use orca_rust_core::calibration::{FIELDS, QUOTES, Sheet};
use std::io::{Read, Write};
use std::path::Path;

pub(super) struct Worksheet {
    sheet: Sheet,
    path: String,
    status: String,
}

impl Default for Worksheet {
    fn default() -> Self {
        Self {
            sheet: Sheet::read(include_bytes!("../../calibration/misure.csv"), false)
                .expect("valid embedded measurement template"),
            path: "misure-a1.csv".into(),
            status: String::new(),
        }
    }
}

impl Worksheet {
    fn transfer(&mut self, save: bool) -> Result<&'static str, String> {
        let path = Path::new(self.path.trim());
        let json = match path.extension().and_then(|v| v.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("json") => true,
            Some(ext) if ext.eq_ignore_ascii_case("csv") => false,
            _ => return Err("Indica un file .csv o .json.".into()),
        };
        if save {
            let bytes = self.sheet.write(json)?;
            std::fs::File::create_new(path)
                .and_then(|mut f| f.write_all(&bytes))
                .map_err(|e| e.to_string())?;
            Ok("Scheda salvata")
        } else {
            let mut data = Vec::new();
            std::fs::File::open(path)
                .and_then(|f| f.take(1024 * 1024 + 1).read_to_end(&mut data))
                .map_err(|e| e.to_string())?;
            self.sheet = Sheet::read(&data, json)?;
            Ok("Scheda caricata")
        }
    }

    pub(super) fn show(&mut self, u: &mut ui::Ui) {
        u.collapsing("Misure del provino A1", |u| {
            u.label("Provino da 40 × 24 × 4 mm con foro da 10 mm. A pezzo freddo registra tre letture per quota in mm.");
            u.collapsing("Dati della prova", |u| {
                for (key, value) in FIELDS[..9].iter().chain(&FIELDS[14..]).zip(&mut self.sheet.metadata) {
                    u.label(key.replace('_', " "));
                    u.text_edit_singleline(value);
                }
            });
            for ((label, _), row) in QUOTES.into_iter().zip(&mut self.sheet.values) {
                u.horizontal(|u| {
                    u.label(label);
                    for v in row {
                        u.add(ui::TextEdit::singleline(v).desired_width(48.));
                    }
                });
            }
            match self.sheet.report() {
                Ok(report) => {
                    u.small("Media, scarto dal nominale e intervallo in mm");
                    u.monospace(report);
                }
                Err(message) => {u.small(message);}
            }
            u.text_edit_singleline(&mut self.path);
            for (save, label) in [(false, "Importa CSV o JSON"), (true, "Salva nuova scheda")] {
                if u.button(label).clicked() {
                    self.status = self.transfer(save).map(str::to_owned).unwrap_or_else(|e| e);
                }
            }
            u.label(&self.status);
        });
    }
}

#[test]
fn worksheet_keeps_edits_on_failed_import_and_never_overwrites() {
    let path = std::env::temp_dir().join(format!("rustslicer-measures-{}.csv", std::process::id()));
    let mut form = Worksheet {
        path: path.display().to_string(),
        ..Default::default()
    };
    form.sheet.values[0][0] = "40,1".into();
    form.transfer(true).unwrap();
    form.sheet.values[0][0].clear();
    assert!(form.transfer(true).is_err());
    form.transfer(false).unwrap();
    assert_eq!(form.sheet.values[0][0], "40,1");
    std::fs::remove_file(path).unwrap();
    assert!(form.transfer(false).is_err());
    assert_eq!(form.sheet.values[0][0], "40,1");
}
