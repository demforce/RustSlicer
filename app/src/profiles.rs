use eframe::egui as ui;
use orca_rust_core::profile::{CATALOG, Profile, supported};
use orca_rust_desktop::Session;
use std::io::Write;

#[derive(Default)]
pub(super) struct Editor {
    pub open: bool,
    draft: Profile,
    filename: String,
    filter: String,
    only_native: bool,
    key: String,
    value: String,
    message: String,
}

impl Editor {
    fn load(&mut self) -> Result<(), String> {
        let path = self.filename.trim();
        let data = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        self.draft = Profile::from_json(&data)?;
        self.key.clear();
        self.value.clear();
        Ok(())
    }
    fn save(&self) -> Result<(), String> {
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(self.filename.trim())
            .and_then(|mut file| file.write_all(self.draft.json().as_bytes()))
            .map_err(|e| e.to_string())
    }
    pub fn render(&mut self, ctx: &ui::Context, session: &mut Session) -> bool {
        let mut open = self.open;
        let mut applied = false;
        ui::Window::new("Profilo JSON · OrcaSlicer 2.5.4")
            .open(&mut open)
            .default_width(560.)
            .show(ctx, |u| {
                u.label("Modifica il profilo, poi applica le opzioni supportate alla simulazione.");
                u.horizontal(|u| {
                    u.text_edit_singleline(&mut self.filename);
                    if u.button("Carica").clicked() {
                        self.message = self
                            .load()
                            .map_or_else(|e| e, |()| "Profilo caricato in bozza.".into());
                    }
                    if u.button("Salva copia").clicked() {
                        self.message = self.save().map_or_else(|e| e, |()| "Copia salvata.".into());
                    }
                });
                u.separator();
                u.horizontal(|u| {
                    u.add(ui::TextEdit::singleline(&mut self.filter).hint_text("Cerca chiave…"));
                    u.checkbox(&mut self.only_native, "Solo opzioni simulate");
                });
                let filter = self.filter.to_ascii_lowercase();
                let rows: Vec<_> = CATALOG
                    .lines()
                    .filter_map(|row| {
                        let mut fields = row.split('\t');
                        let key = fields.next()?;
                        (key.contains(&filter) && (!self.only_native || supported(key)))
                            .then_some((key, fields.next()?, fields.next()?))
                    })
                    .collect();
                u.small(format!(
                    "{} risultati · verde = simulazione · grigio = solo conservazione",
                    rows.len()
                ));
                ui::ScrollArea::vertical()
                    .max_height(207.)
                    .auto_shrink([false, false])
                    .show_rows(u, 21., rows.len(), |u, range| {
                        for &(key, kind, group) in &rows[range] {
                            u.horizontal(|u| {
                                let color = if supported(key) {
                                    super::ACCENT
                                } else {
                                    ui::Color32::LIGHT_GRAY
                                };
                                if u.selectable_label(
                                    key == self.key,
                                    ui::RichText::new(key).color(color),
                                )
                                .clicked()
                                {
                                    self.key = key.to_owned();
                                    self.value = self.draft.value(key).unwrap_or_default();
                                }
                                u.weak(format!("{group} · {kind}"));
                            });
                        }
                    });
                if !self.key.is_empty() {
                    u.label(&self.key);
                    u.small("Valore JSON, es. 2, \"20%\" o [\"0.4\"]. Lascia vuoto per rimuovere.");
                    u.text_edit_singleline(&mut self.value);
                    if u.button("Aggiorna bozza").clicked() {
                        self.message = self
                            .draft
                            .edit(&self.key, &self.value)
                            .map_or_else(|e| e, |()| "Bozza aggiornata.".into());
                    }
                }
                if u.button("Applica bozza alla simulazione").clicked() {
                    self.message = match session.apply_profile(&self.draft) {
                        Ok(ignored) => {
                            applied = true;
                            format!(
                                "Profilo applicato. {} chiavi solo conservate.",
                                ignored.len()
                            )
                        }
                        Err(error) => error,
                    };
                }
                u.label(&self.message);
            });
        self.open = open;
        applied
    }
}
