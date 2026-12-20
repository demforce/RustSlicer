use super::{OpenOptions, Path, Player, Studio, View, Write, ui};
use orca_rust_core::{mesh::Transform, scene::Scene};

pub(super) struct Editor {
    pub selected: usize,
    import: String,
    export: String,
    gap: f64,
}
impl Default for Editor {
    fn default() -> Self {
        Self {
            selected: 0,
            import: String::new(),
            export: "scena.3mf".into(),
            gap: 3.,
        }
    }
}
impl Studio {
    pub(super) fn clear_preview(&mut self) {
        self.paths = None;
        self.workshop.invalidate();
        self.view = View::Prepare;
        self.player = Player::default();
        self.layer = 0;
        self.movement = 0;
        self.status = None;
    }

    fn edit_result(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.clear_preview();
                self.model = None;
                self.objects.selected = self
                    .objects
                    .selected
                    .min(self.session.scene().items.len().saturating_sub(1));
            }
            Err(msg) => self.status = Some((msg, true)),
        }
    }

    pub(super) fn object_controls(&mut self, u: &mut ui::Ui) {
        let n = self.session.scene().items.len();
        if n == 0 {
            return;
        }
        self.objects.selected = self.objects.selected.min(n - 1);
        ui::CollapsingHeader::new(format!("Oggetti · {n}"))
            .id_salt("objects")
            .default_open(n > 1)
            .show(u, |u| {
                let index = self.objects.selected;
                ui::ComboBox::from_id_salt("sel")
                    .width(200.)
                    .selected_text(format!(
                        "{} · {}",
                        index + 1,
                        self.session.scene().items[index].name
                    ))
                    .show_ui(u, |u| {
                        for (i, item) in self.session.scene().items.iter().enumerate() {
                            u.selectable_value(
                                &mut self.objects.selected,
                                i,
                                format!("{} · {}", i + 1, item.name),
                            );
                        }
                    });
                let index = self.objects.selected;
                let mut scene = self.session.scene().clone();
                let item = &mut scene.items[index];
                let mut changed = u
                    .add(ui::TextEdit::singleline(&mut item.name).char_limit(256))
                    .changed();
                if n > 1 {
                    let b = item.bounds()[0];
                    let pos = self.session.settings().position;
                    let mut xy = [b[0] + pos[0], b[1] + pos[1]];
                    let mut moved = false;
                    u.horizontal(|u| {
                        for (axis, x) in ["X", "Y"].into_iter().zip(&mut xy) {
                            u.label(axis);
                            moved |= u
                                .add(ui::DragValue::new(x).speed(0.1).suffix(" mm"))
                                .changed();
                        }
                    });
                    if moved {
                        item.place([xy[0] - pos[0], xy[1] - pos[1]]);
                        changed = true;
                    }
                }
                if changed {
                    let result = self.session.replace_scene(scene, false);
                    self.edit_result(result);
                }
                u.add(
                    ui::TextEdit::singleline(&mut self.objects.import)
                        .hint_text("Percorso STL o 3MF"),
                );
                u.horizontal_wrapped(|u| {
                    if u.button("Aggiungi").clicked() {
                        let path = Path::new(self.objects.import.trim());
                        let result = super::read_model(path, false)
                            .and_then(|b| {
                                Scene::read(
                                    &b,
                                    &path.file_name().unwrap_or_default().to_string_lossy(),
                                )
                            })
                            .and_then(|extra| self.session.add_objects(extra, self.objects.gap));
                        if result.is_ok() {
                            self.objects.selected = n;
                        }
                        self.edit_result(result)
                    }
                    if u.button("Duplica").clicked() {
                        let mut scene = self.session.scene().clone();
                        let result = scene
                            .duplicate(index)
                            .and_then(|()| self.session.arrange(scene, self.objects.gap));
                        if result.is_ok() {
                            self.objects.selected = n;
                        }
                        self.edit_result(result)
                    }
                    if u.add_enabled(n > 1, ui::Button::new("Elimina")).clicked() {
                        let mut scene = self.session.scene().clone();
                        scene.items.remove(index);
                        let result = self.session.replace_scene(scene, false);
                        self.edit_result(result);
                    }
                });
                u.horizontal(|u| {
                    u.label("Distanza");
                    u.add(
                        ui::DragValue::new(&mut self.objects.gap)
                            .speed(0.1)
                            .range(0.1..=100.)
                            .suffix(" mm"),
                    );
                    if u.button("Disponi").clicked() {
                        let result = self
                            .session
                            .arrange(self.session.scene().clone(), self.objects.gap);
                        self.edit_result(result);
                    }
                });
                u.horizontal(|u| {
                    for (label, redo) in [("Annulla", false), ("Ripeti", true)] {
                        if u.add_enabled(self.session.can_restore(redo), ui::Button::new(label))
                            .clicked()
                        {
                            let result = self.session.restore(redo);
                            self.edit_result(result);
                        }
                    }
                });
                u.text_edit_singleline(&mut self.objects.export);
                for (label, fdm) in [("Salva geometria 3MF", false), ("Salva 3MF per FDM", true)] {
                    if u.button(label).clicked() {
                        self.status = Some(match self.save_geometry(fdm) {
                            Ok(()) if fdm => ("Modello unico salvato per l’app FDM".into(), false),
                            Ok(()) => ("Geometria salvata · senza G-code".into(), false),
                            Err(msg) => (msg, true),
                        });
                    }
                }
                u.small("Il 3MF per FDM raggruppa i pezzi in un modello unico. Usa Salva geometria per mantenere gli oggetti separati.");
            });
    }
    fn save_geometry(&self, fdm: bool) -> Result<(), String> {
        let path = self.objects.export.trim();
        if !path.to_ascii_lowercase().ends_with(".3mf")
            || path.to_ascii_lowercase().ends_with(".gcode.3mf")
        {
            return Err("Usa un nuovo file .3mf per la geometria.".into());
        }
        let scene = self.session.scene();
        let offset = self.session.settings().position;
        let data = if fdm {
            scene.export_for_fdm(offset)?
        } else {
            scene.export(offset)?
        };
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        f.write_all(&data)
            .and_then(|()| f.sync_all())
            .map_err(|e| e.to_string())
    }
}
impl Studio {
    pub(super) fn placement_controls(&mut self, u: &mut ui::Ui) {
        let Some(item) = self.session.scene().items.get(self.objects.selected) else {
            return;
        };
        let mut transform = item.transform;
        let original = transform;
        let mut settings = self.session.settings();
        let initial_position = settings.position;
        u.horizontal(|u| {
            for (name, value) in ["X", "Y"].into_iter().zip(&mut settings.position) {
                u.label(name);
                u.add(ui::DragValue::new(value).speed(0.5).suffix(" mm"))
                    .on_hover_text("Spostamento rispetto alle coordinate dello STL");
            }
        });
        let mut center = false;
        u.horizontal(|u| {
            center = u.button("Centra sul piatto").clicked();
            if u.button("Ripristina")
                .on_hover_text("Scala 100%, rotazioni a zero e modello centrato.")
                .clicked()
            {
                transform = Transform::default();
                center = true;
            }
        });
        ui::CollapsingHeader::new("Rotazione e scala")
            .default_open(false)
            .show(u, |u| {
                ui::Grid::new("transform").show(u, |u| {
                    for (axis, angle) in
                        ["X", "Y", "Z"].into_iter().zip(&mut transform.rotation_deg)
                    {
                        u.label(format!("Asse {axis}"));
                        u.add(
                            ui::DragValue::new(angle)
                                .speed(1.)
                                .range(-360.0..=360.0)
                                .suffix("°"),
                        );
                        for (label, delta) in [("−90°", -90.), ("+90°", 90.)] {
                            if u.button(label).clicked() {
                                *angle = (*angle + delta) % 360.;
                            }
                        }
                        u.end_row();
                    }
                });
                u.horizontal(|u| {
                    u.label("Scala uniforme");
                    u.add(
                        ui::DragValue::new(&mut transform.scale_percent)
                            .speed(0.5)
                            .range(Transform::SCALE_RANGE)
                            .suffix(" %"),
                    );
                });
            });
        if original != transform {
            self.model = None;
            if let Err(e) = self
                .session
                .transform_item(self.objects.selected, transform)
            {
                self.status = Some((e, true));
                return;
            }

            self.clear_preview();
        }
        if center {
            self.command("fit");
            let previous = self.session.settings().position;
            if let Err(e) = self.session.center_model() {
                self.status = Some((e, true));
            } else if self.session.settings().position != previous {
                self.clear_preview();
            }
        } else if initial_position != settings.position {
            self.session.set_settings(settings);
            self.clear_preview();
        }
        if let Some(mesh) = self.session.mesh() {
            let [x, y, z] = mesh.bounds().size();
            u.label(format!("XYZ  {x:.2} × {y:.2} × {z:.2} mm"));
        }
    }
}
