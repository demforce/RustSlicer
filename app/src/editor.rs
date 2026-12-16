use super::*;
use orca_rust_core::{job::Role, scene::Scene, supports::Mode};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Editor {
    pub scene: Scene,
    pub selected: BTreeSet<u32>,
    undo: Vec<Scene>,
    redo: Vec<Scene>,
    pub add: bool,
    name: String,
    file: String,
    margin: f64,
    pub role: Option<Role>,
    pub only_selection: bool,
    pub range: usize,
    advanced: bool,
    search: String,
}
impl Studio {
    pub fn apply_scene(&mut self, scene: Scene, center: bool) -> Result<(), String> {
        let mesh = if scene.items.is_empty() {
            None
        } else {
            Some(scene.merged()?)
        };
        self.reset();
        if let Some(mesh) = mesh {
            self.session.set_mesh(mesh);
            if center {
                self.session.center()
            }
            self.fit();
        } else {
            self.session.clear()
        }
        self.editor
            .selected
            .retain(|id| scene.items.iter().any(|a| a.id == *id));
        if self.editor.selected.is_empty()
            && let Some(item) = scene.items.first()
        {
            self.editor.selected.insert(item.id);
        }
        self.editor.scene = scene;
        Ok(())
    }
    pub fn edit(&mut self, scene: Scene, center: bool) -> Result<(), String> {
        let old = self.editor.scene.clone();
        self.apply_scene(scene, center)?;
        self.editor.redo.clear();
        self.editor.undo.push(old);
        if self.editor.undo.len() > 12 {
            self.editor.undo.remove(0);
        }
        Ok(())
    }
    pub fn load_scene(&mut self, incoming: Scene) -> Result<(), String> {
        if self.editor.add {
            let mut scene = self.editor.scene.clone();
            for item in incoming.items {
                scene.push(item.name, item.mesh, item.shift)?
            }
            self.arrange(scene)
        } else {
            self.apply_scene(incoming, true)?;
            self.editor.undo.clear();
            self.editor.redo.clear();
            Ok(())
        }
    }
    fn arrange(&mut self, mut scene: Scene) -> Result<(), String> {
        let v = self.session.settings().volume;
        let sup = self.session.profile().process.supports;
        let margin = self.editor.margin.max(2.)
            + if sup.mode == Mode::Off {
                0.
            } else {
                4. * sup.radius + sup.xy
            };
        scene.arrange([v.x, v.y], margin, &[])?;
        self.edit(scene, true)
    }
    pub(super) fn history(&mut self, redo: bool) {
        let e = &mut self.editor;
        let stack = if redo { &mut e.redo } else { &mut e.undo };
        if let Some(scene) = stack.pop() {
            let old = e.scene.clone();
            if self.apply_scene(scene, true).is_ok() {
                if redo {
                    self.editor.undo.push(old)
                } else {
                    self.editor.redo.push(old)
                }
            }
        }
    }
    pub fn objects(&mut self, u: &mut ui::Ui) -> Result<(), String> {
        u.horizontal(|u| {
            if u.button("Aggiungi").clicked() {
                self.editor.add = true;
                self.open_input()
            }
            if u.button("Annulla").on_hover_text("Ctrl+Z").clicked() {
                self.history(false)
            }
            if u.button("Ripeti").on_hover_text("Ctrl+Y").clicked() {
                self.history(true)
            }
        });
        if self.editor.scene.items.is_empty() {
            return Ok(());
        }
        u.collapsing(
            format!("Oggetti  ·  {}", self.editor.scene.items.len()),
            |u| -> Result<(), String> {
                let mut scene = self.editor.scene.clone();
                for item in &scene.items {
                    let mut checked = self.editor.selected.contains(&item.id);
                    if u.checkbox(&mut checked, format!("{}  {}", item.id, item.name))
                        .changed()
                    {
                        if checked {
                            self.editor.selected.insert(item.id);
                        } else {
                            self.editor.selected.remove(&item.id);
                        }
                    }
                }
                let selected = self.editor.selected.clone();
                let mut changed = false;
                if !selected.is_empty() {
                    u.horizontal(|u| {
                        u.add(ui::TextEdit::singleline(&mut self.editor.name).desired_width(115.));
                        if u.button("Rinomina").clicked() && !self.editor.name.trim().is_empty() {
                            for i in &mut scene.items {
                                if selected.contains(&i.id) {
                                    i.name.clone_from(&self.editor.name)
                                }
                            }
                            changed = true
                        }
                    });
                    for i in &mut scene.items {
                        if !selected.contains(&i.id) {
                            continue;
                        }
                        u.push_id(i.id, |u| {
                            u.horizontal(|u| {
                                u.label(format!("#{}", i.id));
                                for (a, x) in ["X ", "Y "].into_iter().zip(&mut i.shift) {
                                    changed |= u
                                        .add(
                                            ui::DragValue::new(x)
                                                .speed(0.1)
                                                .prefix(a)
                                                .suffix(" mm"),
                                        )
                                        .changed()
                                }
                            });
                        });
                    }
                    u.horizontal_wrapped(|u| -> Result<(), String> {
                        if u.button("Duplica").clicked() {
                            for i in &self.editor.scene.items {
                                if selected.contains(&i.id) {
                                    scene.push(i.name.clone(), i.mesh.clone(), i.shift)?
                                }
                            }
                            return self.arrange(scene.clone());
                        }
                        if u.button("Elimina").clicked() {
                            scene.items.retain(|i| !selected.contains(&i.id));
                            changed = true
                        }
                        if u.button("Appoggia").clicked() {
                            for i in &mut scene.items {
                                if selected.contains(&i.id) {
                                    i.shift[2] = -i.mesh.bounds()[0][2]
                                }
                            }
                            changed = true
                        }
                        Ok(())
                    })
                    .inner?;
                }
                u.horizontal(|u| {
                    u.add(
                        ui::DragValue::new(&mut self.editor.margin)
                            .range(2.0..=50.)
                            .prefix("Distanza ")
                            .suffix(" mm"),
                    );
                    if u.button("Disponi").clicked() {
                        self.arrange(scene.clone())
                    } else {
                        Ok(())
                    }
                })
                .inner?;
                if changed {
                    self.edit(scene, false)?
                }
                Ok(())
            },
        )
        .body_returned
        .unwrap_or(Ok(()))?;
        u.collapsing("Esporta 3MF geometrico", |u| -> Result<(), String> {
            u.small(
                "Solo geometria. Materiali, profili ed estensioni proprietarie andranno persi.",
            );
            if self.editor.file.is_empty() {
                self.editor.file = "scena.3mf".into()
            }
            u.text_edit_singleline(&mut self.editor.file);
            if u.button("Crea 3MF").clicked() {
                let scene = self.editor.scene.clone();
                let offset = self.session.settings().position;
                self.save_async(self.editor.file.clone(), move || scene.export(offset));
            }
            Ok(())
        })
        .body_returned
        .unwrap_or(Ok(()))?;
        Ok(())
    }
    pub fn options(&mut self, u: &mut ui::Ui, p: &mut Process) {
        let e = &mut self.editor;
        u.checkbox(&mut e.advanced, "Avanzata");
        u.add(ui::TextEdit::singleline(&mut e.search).hint_text("Cerca parametri avanzati"));
        let q = e.search.to_lowercase();
        if e.advanced || !q.is_empty() {
            for (label, x, min, max) in [
                ("Larghezza minima", &mut p.bead_min, 0.5, 1.),
                ("Larghezza massima", &mut p.bead_max, 1., 1.6),
                ("Dettaglio minimo", &mut p.feature, 0.25, 1.),
                ("Isteresi transizione", &mut p.hysteresis, 0., 0.25),
            ] {
                if label.to_lowercase().contains(&q) {
                    value(u, label, x, min, max, 0.01, " × linea")
                }
            }
        }
        let s = &mut p.supports;
        u.label("Supporti sperimentali");
        u.horizontal(|u| {
            for (mode, name) in [
                (Mode::Off, "No"),
                (Mode::Normal, "Normali"),
                (Mode::Tree, "Albero"),
            ] {
                u.selectable_value(&mut s.mode, mode, name);
            }
        });
        if s.mode != Mode::Off {
            u.checkbox(&mut s.plate_only, "Solo dal piatto");
            for (name, x, min, max, unit) in [
                ("Angolo da verticale", &mut s.angle, 10., 85., "°"),
                ("Distanza XY", &mut s.xy, 0., 4., " mm"),
                ("Distacco Z", &mut s.gap, 0., 2., " mm"),
                ("Densità", &mut s.density, 0.05, 1., ""),
                ("Raggio ramo", &mut s.radius, 0.5, 4., " mm"),
                ("Pendenza ramo", &mut s.lean, 0., 60., "°"),
                ("Ponte libero", &mut s.bridge, 0., 50., " mm"),
            ] {
                if name.to_lowercase().contains(&q) {
                    value(u, name, x, min, max, 0.05, unit)
                }
            }
            u.add(ui::Slider::new(&mut s.interface, 0..=10).text("Interfacce"));
        }
    }
    pub fn filters(&mut self, u: &mut ui::Ui) {
        let e = &mut self.editor;
        u.collapsing("Filtri anteprima", |u| {
            u.checkbox(&mut e.only_selection, "Solo selezione XY");
            u.add(
                ui::DragValue::new(&mut e.range)
                    .prefix("Strati precedenti ")
                    .range(0..=100),
            );
            u.horizontal_wrapped(|u| {
                u.selectable_value(&mut e.role, None, "Tutti");
                for r in [
                    Role::Outer,
                    Role::Inner,
                    Role::Infill,
                    Role::Top,
                    Role::Bottom,
                    Role::Thin,
                    Role::Overhang,
                    Role::Bridge,
                    Role::Foot,
                    Role::Support,
                    Role::Interface,
                ] {
                    u.selectable_value(&mut e.role, Some(r), r.label());
                }
            });
        });
        if let Some(job) = self.session.job()
            && let Some((i, layer)) = job
                .layers()
                .iter()
                .enumerate()
                .cycle()
                .skip(self.layer + 1)
                .take(job.layers().len())
                .find(|(_, l)| !l.unresolved.is_empty())
        {
            let [x, y] = layer.unresolved[0];
            if u.button(format!(
                "Supporto senza appoggio · Z {:.2} X {x:.1} Y {y:.1}",
                layer.z
            ))
            .clicked()
            {
                self.layer = i;
                self.preview = true;
                self.view.cursor = None;
                self.view.playing = false
            }
        }
    }
    pub fn shortcuts(&mut self, ctx: &ui::Context) {
        if !ctx.wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_key(ui::Modifiers::COMMAND, ui::Key::Z)) {
                self.history(false)
            }
            if ctx.input_mut(|i| i.consume_key(ui::Modifiers::COMMAND, ui::Key::Y)) {
                self.history(true)
            }
        }
    }
}
