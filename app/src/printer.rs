use super::{ACCENT, Studio, ui};
use orca_rust_core::{
    planar::job::WallMode,
    profile::{A1_NOZZLES, Preset, Profile},
};
use std::path::Path;

impl Studio {
    fn apply_profile(&mut self, profile: Profile) {
        if profile == *self.session.profile() {
            return;
        }
        match self.session.apply_profile(profile) {
            Ok(()) => self.clear_preview(),
            Err(e) => self.status = Some((e, true)),
        }
    }

    pub(super) fn printer_controls(&mut self, u: &mut ui::Ui) {
        u.heading("Stampante");
        let mut profile = self.session.profile().clone();
        let mut model = profile.printer.model;
        u.horizontal(|u| {
            u.selectable_value(&mut model, Preset::A1, "Bambu Lab A1");
            u.selectable_value(&mut model, Preset::Generic, "Generic FDM");
        });
        if model != profile.printer.model {
            profile = model.profile();
        }
        let p = &mut profile.printer;
        let v = p.volume_mm;
        u.label(format!("{} × {} × {} mm", v.x, v.y, v.z));
        let old_nozzle = p.nozzle_mm;
        u.horizontal(|u| {
            u.label("Ugello");
            if model == Preset::A1 {
                ui::ComboBox::from_id_salt("nozzle")
                    .selected_text(format!("{:.1} mm", p.nozzle_mm))
                    .show_ui(u, |u| {
                        for value in A1_NOZZLES {
                            u.selectable_value(&mut p.nozzle_mm, value, format!("{value:.1} mm"));
                        }
                    });
            } else {
                u.add(mm(&mut p.nozzle_mm, 0.15..=1.2));
            }
        });
        let s = &mut profile.process;
        if old_nozzle != p.nozzle_mm {
            s.line_width_mm = p.nozzle_mm;
            s.layer_height_mm = s.layer_height_mm.min(p.nozzle_mm);
        }

        u.collapsing("Parametri stampante e velocità", |u| {
            u.label("Nome stampante");
            u.add(ui::TextEdit::singleline(&mut p.name).char_limit(80));
            ui::Grid::new("printer_values").num_columns(2).show(u, |u| {
                if model == Preset::Generic {
                    let v = &mut p.volume_mm;
                    for (label, value) in [
                        ("Piatto X", &mut v.x),
                        ("Piatto Y", &mut v.y),
                        ("Volume Z", &mut v.z),
                    ] {
                        u.label(label);
                        u.add(mm(value, 0.01..=1000.).speed(1.));
                        u.end_row();
                    }
                }
                u.label("Filamento");
                u.add(mm(&mut p.filament_mm, 1.0..=3.0));
                u.end_row();
                for (label, value) in [
                    ("Estrusione", &mut s.extrusion_mm_s),
                    ("Spostamento", &mut s.travel_mm_s),
                    ("Asse Z", &mut s.z_mm_s),
                ] {
                    u.label(label);
                    u.add(
                        ui::DragValue::new(value)
                            .speed(0.1)
                            .range(0.01..=500.)
                            .suffix(" mm/s"),
                    );
                    u.end_row();
                }
            });
        });
        u.collapsing("Materiale e accelerazioni", |u| {
            let e = &mut profile.estimation;
            ui::Grid::new("estimates").show(u, |u| {
                u.label("Densità");
                u.add(
                    ui::DragValue::new(&mut e.density_g_cm3)
                        .range(0.01..=30.)
                        .speed(0.01)
                        .suffix(" g/cm³"),
                );
                u.end_row();
                for (name, value) in [
                    ("Estrusione", &mut e.extrusion_accel_mm_s2),
                    ("Spostamento", &mut e.travel_accel_mm_s2),
                    ("Asse Z", &mut e.z_accel_mm_s2),
                ] {
                    u.label(name);
                    u.add(
                        ui::DragValue::new(value)
                            .speed(1.)
                            .range(0.01..=100000.)
                            .suffix(" mm/s²"),
                    );
                    u.end_row();
                }
                u.label("Dev. giunzione");
                u.add(
                    ui::DragValue::new(&mut e.junction_deviation_mm)
                        .speed(0.001)
                        .range(0.0..=10.)
                        .suffix(" mm"),
                );
                u.end_row();
            });
            u.small("Valori per la simulazione del movimento.");
        });
        self.apply_profile(profile);
        u.collapsing("Profilo locale (JSON)", |u| {
            u.add(
                ui::TextEdit::singleline(&mut self.profile_path).hint_text("Percorso file .json"),
            );
            u.horizontal(|u| {
                if u.button("Carica profilo").clicked() {
                    self.load_profile();
                }
                if u.button("Salva profilo")
                    .on_hover_text("Crea un nuovo file senza sovrascrivere.")
                    .clicked()
                {
                    self.profile_status = Some(
                        match self
                            .session
                            .profile()
                            .save(Path::new(self.profile_path.trim()))
                        {
                            Ok(()) => ("Profilo salvato.".into(), false),
                            Err(e) => (e, true),
                        },
                    );
                }
            });
            if u.button("Ripristina predefiniti").clicked() {
                self.apply_profile(model.profile());
                self.profile_status = Some(("Valori predefiniti ripristinati.".into(), false));
            }
            if let Some((msg, error)) = &self.profile_status {
                u.colored_label(
                    if *error {
                        ui::Color32::LIGHT_RED
                    } else {
                        ACCENT
                    },
                    msg,
                );
            }
        });
    }

    pub(super) fn load_profile(&mut self) {
        self.profile_status = Some(match Profile::load(Path::new(self.profile_path.trim())) {
            Ok(profile) => {
                self.apply_profile(profile);
                ("Profilo caricato.".into(), false)
            }
            Err(e) => (e, true),
        });
    }

    pub(super) fn process_controls(&mut self, u: &mut ui::Ui) {
        let mut profile = self.session.profile().clone();
        let s = &mut profile.process;
        ui::Grid::new("process").num_columns(2).show(u, |u| {
            u.label("Altezza strato");
            u.add(mm(
                &mut s.layer_height_mm,
                0.02..=profile.printer.nozzle_mm.min(s.line_width_mm),
            ));
            u.end_row();
            u.label("Larghezza linea");
            u.add(mm(&mut s.line_width_mm, s.layer_height_mm.max(0.15)..=1.2));
            u.end_row();
            u.label("Pareti");
            u.add(ui::DragValue::new(&mut s.wall_count).range(1..=10));
            u.end_row();
            u.label("Densità riempimento");
            u.add(
                ui::DragValue::new(&mut s.infill_density_percent)
                    .range(0..=100)
                    .suffix(" %"),
            );
            u.end_row();
            u.label("Strati superiori");
            u.add(ui::DragValue::new(&mut s.top_solid_layers).range(0..=20));
            u.end_row();
            u.label("Strati inferiori");
            u.add(ui::DragValue::new(&mut s.bottom_solid_layers).range(0..=20));
            u.end_row();
        });
        let mut variable = s.wall_mode == WallMode::Variable;
        if u.checkbox(&mut variable, "Larghezza variabile")
            .on_hover_text(
                "Una sola linea al centro di pareti sottili isolate o anelli con lati paralleli.",
            )
            .changed()
        {
            s.wall_mode = if variable {
                WallMode::Variable
            } else {
                WallMode::Fixed
            };
        }
        self.apply_profile(profile);
    }
}

fn mm(value: &mut f64, range: std::ops::RangeInclusive<f64>) -> ui::DragValue<'_> {
    ui::DragValue::new(value)
        .range(range)
        .speed(0.01)
        .suffix(" mm")
}
