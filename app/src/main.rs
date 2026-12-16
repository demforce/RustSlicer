mod editor;
mod gpu;
mod lab;
mod viewport;
use eframe::{App, NativeOptions, egui as ui};
use orca_rust_core::{
    gcode::Estimate,
    infill::Pattern,
    profile::{Filament, Machine, Process, Profile},
    scene::Scene,
};
use orca_rust_desktop::Session;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use viewport::View;

const ACCENT: ui::Color32 = ui::Color32::from_rgb(89, 224, 190);
const INPUT_LIMIT: u64 = 64 * 1024 * 1024;

fn main() -> eframe::Result {
    let options = NativeOptions {
        depth_buffer: 32,
        renderer: eframe::Renderer::Wgpu,
        viewport: ui::ViewportBuilder::default()
            .with_inner_size([1130., 735.])
            .with_min_inner_size([740., 480.]),
        ..Default::default()
    };
    eframe::run_native(
        "Orca in Rust | laboratorio",
        options,
        Box::new(|cc| {
            gpu::init(cc.wgpu_render_state.as_ref().unwrap());
            theme(&cc.egui_ctx, true);
            let mut studio = Studio::new();
            if let Some(path) = std::env::args_os().nth(1) {
                studio.input = path.to_string_lossy().into_owned();
                studio.open_input();
            }
            Ok(Box::new(studio))
        }),
    )
}

struct Studio {
    session: Session,
    lab: lab::Lab,
    editor: editor::Editor,
    input: String,
    saving: Option<Receiver<Result<String, String>>>,
    loading: Option<Receiver<Result<Scene, String>>>,
    stl_output: String,
    output: String,
    layer: usize,
    zoom: f32,
    preview: bool,
    status: Option<(String, bool)>,
    show_travel: bool,
    dark: bool,
    hardware: bool,
    angles: [f64; 3],
    scale: f64,
    view: View,
    estimate: Option<Estimate>,
    filament: &'static str,
}
impl Studio {
    fn new() -> Self {
        let a1 = Profile::a1_simulation();
        let mut session = Session::new(a1.settings());
        session.set_profile(a1);
        Self {
            session,
            lab: Default::default(),
            editor: Default::default(),
            saving: None,
            loading: None,
            stl_output: "modello-preparato.stl".into(),
            input: String::new(),
            output: "modello.simulation.gcode".into(),
            layer: 0,
            zoom: 1.,
            preview: false,
            status: None,
            show_travel: false,
            dark: true,
            hardware: false,
            angles: [0.; 3],
            scale: 100.,
            view: View::a1(),
            estimate: None,
            filament: "PLA",
        }
    }
    fn save_async(
        &mut self,
        path: String,
        produce: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static,
    ) {
        if self.saving.is_some() {
            self.status = Some(("Esportazione già in corso".into(), true));
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.saving = Some(rx);
        self.status = Some(("Esportazione in corso…".into(), false));
        std::thread::spawn(move || {
            let result = produce().and_then(|bytes| {
                let mut file = File::create_new(path.trim()).map_err(|e| e.to_string())?;
                file.write_all(&bytes)
                    .and_then(|_| file.sync_all())
                    .map_err(|e| e.to_string())?;
                Ok(format!("Salvato {path}"))
            });
            let _ = tx.send(result);
        });
    }
    fn open_input(&mut self) {
        self.session.cancel();
        self.reset();
        self.layer = 0;
        self.preview = false;
        let file = std::path::PathBuf::from(self.input.trim());
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        if let Err(e) = std::thread::Builder::new()
            .name("STL".into())
            .spawn(move || {
                let _ = tx.send(read_model(&file).and_then(|b| {
                    Scene::read(&b, &file.file_name().unwrap_or_default().to_string_lossy())
                }));
            })
        {
            self.loading = None;
            self.status = Some((e.to_string(), true));
        }
    }
    fn poll_input(&mut self) {
        let Some(rx) = &self.loading else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Importazione interrotta.".into()),
        };
        self.loading = None;
        let loaded = result.and_then(|scene| self.load_scene(scene));
        self.editor.add = false;
        self.status = Some(match loaded {
            Ok(()) => {
                self.angles = [0.; 3];
                self.scale = 100.;
                self.fit();
                (
                    "Geometria centrata · Profili e comandi incorporati ignorati".into(),
                    false,
                )
            }
            Err(e) => (e, true),
        });
    }
}
fn read_model(p: &Path) -> Result<Vec<u8>, String> {
    let f = File::open(p).map_err(|e| format!("Non riesco ad aprire lo STL: {e}"))?;
    if !f.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Indica un file STL regolare.".into());
    }
    let mut buffer = Vec::new();
    f.take(INPUT_LIMIT + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    if buffer.len() as u64 > INPUT_LIMIT {
        return Err("Lo STL supera 64 MiB.".into());
    }
    Ok(buffer)
}

impl App for Studio {
    fn update(&mut self, ctx: &ui::Context, _: &mut eframe::Frame) {
        self.render(ctx);
    }
}
fn theme(ctx: &ui::Context, dark: bool) {
    let mut visuals = if dark {
        ui::Visuals::dark()
    } else {
        ui::Visuals::light()
    };
    if dark {
        visuals.panel_fill = ui::Color32::from_rgb(26, 33, 43);
    }
    visuals.selection.bg_fill = ui::Color32::from_rgb(23, 110, 107);
    visuals.selection.stroke.color = ui::Color32::WHITE;
    ctx.set_visuals(visuals);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = ui::vec2(8., 7.);
        s.spacing.button_padding = ui::vec2(10., 5.);
    });
}
fn value(u: &mut ui::Ui, label: &str, v: &mut f64, min: f64, max: f64, step: f64, suffix: &str) {
    u.horizontal(|u| {
        u.add(
            ui::DragValue::new(v)
                .range(min..=max)
                .speed(step)
                .suffix(suffix),
        );
        u.label(label);
    });
}
impl Studio {
    fn reset(&mut self) {
        self.preview = false;
        self.layer = 0;
        self.estimate = None;
        self.status = None;
        self.view.playing = false;
        self.view.cursor = None;
        if self.hardware {
            self.hardware = false;
            self.output = "modello.simulation.gcode".into();
        }
    }
    fn fit(&mut self) {
        if let Some(mesh) = self.session.mesh() {
            let [lo, hi] = mesh.bounds();
            let size = (hi[0] - lo[0]).hypot(hi[1] - lo[1]).hypot(hi[2] - lo[2]);
            self.zoom = (195. / size as f32).clamp(0.3, 100.);
            self.view.center = std::array::from_fn(|i| {
                ((lo[i] + hi[i]) * 0.5 + self.session.settings().position[i]) as f32
            });
            self.view.z = (hi[2] - lo[2]) as f32 * 0.5;
            self.view.pan = ui::Vec2::ZERO;
        }
    }
    fn render(&mut self, ctx: &ui::Context) {
        self.poll_input();
        if let Some(rx) = &self.saving {
            let result = match rx.try_recv() {
                Ok(Ok(text)) => Some((text, false)),
                Ok(Err(text)) => Some((text, true)),
                Err(TryRecvError::Disconnected) => Some(("Esportazione interrotta".into(), true)),
                Err(TryRecvError::Empty) => None,
            };
            if result.is_some() {
                self.saving = None;
                self.status = result
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(32))
            }
        }
        self.shortcuts(ctx);
        if let Some(result) = self.session.poll() {
            self.preview = result.is_ok();
            self.estimate = self.session.job().map(|j| j.estimate());
            self.status = Some(match result {
                Ok(()) => ("Anteprima pronta".into(), false),
                Err(e) => (e, true),
            });
        }
        if self.session.busy() || self.loading.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(32));
        }
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().and_then(|d| d.path.clone()))
        {
            self.editor.add = false;
            self.input = path.to_string_lossy().into_owned();
            self.open_input();
        }
        let accent = if self.dark {
            ACCENT
        } else {
            ui::Color32::from_rgb(0, 104, 96)
        };
        ui::TopBottomPanel::top("bar").show(ctx, |u| {
            u.add_space(6.);
            u.horizontal(|u| {
                u.heading(ui::RichText::new("ORCA / RUST").strong().color(accent));
                u.separator();
                if u.selectable_label(!self.preview, "1  Prepara").clicked() {
                    self.preview = false;
                    self.view.playing = false;
                }
                if u.add_enabled(
                    self.session.job().is_some(),
                    ui::Button::selectable(self.preview, "2  Anteprima"),
                )
                .clicked()
                {
                    self.preview = true;
                }
                u.with_layout(ui::Layout::right_to_left(ui::Align::Center), |u| {
                    if u.button(if self.dark {
                        "Tema chiaro"
                    } else {
                        "Tema scuro"
                    })
                    .clicked()
                    {
                        self.dark = !self.dark;
                        theme(ctx, self.dark);
                    }
                    u.small(
                        if self.session.profile().printer.machine == Machine::BambuA1 {
                            "A1   /   SIMULAZIONE"
                        } else {
                            "MARLIN   /   OFFLINE"
                        },
                    );
                });
            });
            u.add_space(6.);
        });
        ui::TopBottomPanel::bottom("status").show(ctx, |u| {
            u.horizontal_wrapped(|u| {
                if self.loading.is_some() {
                    u.spinner();
                    u.label("Lettura e verifica…");
                } else if self.session.busy() {
                    u.label("Slicing");
                    u.add(
                        ui::ProgressBar::new(self.session.progress())
                            .show_percentage()
                            .desired_width(180.),
                    );
                    if u.button("Annulla").clicked() {
                        self.session.cancel();
                        self.status = Some(("Calcolo annullato".into(), false));
                    }
                } else if let Some((text, error)) = &self.status {
                    u.colored_label(
                        if *error {
                            ui::Color32::from_rgb(226, 95, 85)
                        } else {
                            accent
                        },
                        text,
                    );
                } else {
                    u.label("Pronto");
                }
                if let Some(e) = self.estimate {
                    u.separator();
                    u.label(format!(
                        "Stima   {:.0} min    ·    {:.2} g    ·    {:.2} m",
                        e.seconds / 60.,
                        e.grams,
                        e.filament_mm / 1000.
                    ));
                    if e.omitted > 0 {
                        u.colored_label(
                            ui::Color32::LIGHT_RED,
                            if e.omitted == 1 {
                                "1 sezione sottile omessa · solo simulazione".into()
                            } else {
                                format!("{} sezioni sottili omesse · solo simulazione", e.omitted)
                            },
                        );
                    }
                    if e.omitted > 0
                        && u.small_button("Vai alla prossima omissione").clicked()
                        && let Some(job) = self.session.job()
                    {
                        let n = job.layers().len();
                        if let Some(i) = (1..=n)
                            .map(|d| (d + self.layer) % n)
                            .find(|&i| job.layers()[i].omitted > 0)
                        {
                            self.layer = i;
                            self.preview = true;
                            self.view.playing = false;
                            self.view.cursor = None;
                        }
                    }
                    if e.bridges + e.overhangs > 0 {
                        u.label(format!(
                            "Ponti e sbalzi da verificare   ·   {} segmenti",
                            e.bridges + e.overhangs
                        ));
                    }
                }
            });
        });
        ui::SidePanel::right("controls")
            .exact_width(290.)
            .resizable(false)
            .show(ctx, |u| {
                u.add_space(6.);
                u.horizontal(|u| {
                    let a1 = self.session.profile().printer.machine == Machine::BambuA1;
                    if u.selectable_label(a1, "Bambu Lab A1").clicked() && !a1 {
                        self.machine(Profile::a1_simulation());
                    }
                    if u.selectable_label(!a1, "Marlin 220").clicked() && a1 {
                        self.machine(Profile::default());
                    }
                });
                let slice = ui::Button::new(
                    ui::RichText::new("Affetta modello")
                        .strong()
                        .color(ui::Color32::from_rgb(12, 40, 44)),
                )
                .fill(ACCENT)
                .min_size(ui::vec2(u.available_width(), 34.));
                if u.add_enabled(
                    self.loading.is_none() && self.session.mesh().is_some() && !self.session.busy(),
                    slice,
                )
                .clicked()
                {
                    self.reset();
                    if let Err(e) = self.session.start() {
                        self.status = Some((e, true));
                    }
                }
                ui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(u, |u| {
                        if self.session.job().is_some() {
                            self.filters(u);
                            self.export_panel(u);
                            u.separator();
                        }
                        self.controls(u);
                    });
            });
        ui::TopBottomPanel::bottom("timeline").show(ctx, |u| self.timeline(u));
        ui::CentralPanel::default().show(ctx, |u| self.viewport(u));
    }

    fn machine(&mut self, profile: Profile) {
        self.lab.correction = 0;
        self.reset();
        self.session.set_profile(profile);
        self.session.set_settings(profile.settings());
        self.session.center();
        self.filament = "PLA";
        self.fit();
    }
    fn controls(&mut self, u: &mut ui::Ui) {
        u.heading("Modello");
        u.horizontal(|u| {
            u.add(
                ui::TextEdit::singleline(&mut self.input)
                    .hint_text("STL o 3MF")
                    .desired_width(181.),
            );
            if u.button("Apri").clicked() {
                self.editor.add = false;
                self.open_input();
            }
        });
        if let Err(e) = self.objects(u) {
            self.status = Some((e, true))
        }
        if let Err(e) = self.lab(u) {
            self.status = Some((e, true))
        }
        let mut s = self.session.settings();
        let mut profile = self.session.profile();
        if let Some(mesh) = self.session.mesh() {
            let [lo, hi] = mesh.bounds();
            u.small(format!(
                "{:.1} × {:.1} × {:.1} mm    ·    {} facce",
                hi[0] - lo[0],
                hi[1] - lo[1],
                hi[2] - lo[2],
                mesh.face_count()
            ));
            u.small("Selezione · rotazione e scala relative");
            u.horizontal(|u| {
                for (i, v) in self.angles.iter_mut().enumerate() {
                    u.add(
                        ui::DragValue::new(v)
                            .prefix(["X ", "Y ", "Z "][i])
                            .range(-360.0..=360.0)
                            .suffix("°"),
                    );
                }
            });
            u.horizontal(|u| {
                u.add(
                    ui::DragValue::new(&mut self.scale)
                        .range(0.1..=10000.)
                        .prefix("Scala ")
                        .suffix("%"),
                );
                if u.button("Centra sul piatto").clicked() {
                    self.session.center();
                    self.reset();
                    s = self.session.settings();
                    self.fit();
                }
            });
            if u.button("Applica alla selezione").clicked() {
                self.reset();
                let mut scene = self.editor.scene.clone();
                let result = (|| -> Result<(), String> {
                    if self.editor.selected.is_empty() {
                        return Err("Seleziona un oggetto".into());
                    }
                    for item in &mut scene.items {
                        if self.editor.selected.contains(&item.id) {
                            item.mesh = std::sync::Arc::new(
                                item.mesh.transformed(self.angles, self.scale / 100.)?,
                            );
                            item.shift[2] = -item.mesh.bounds()[0][2]
                        }
                    }
                    self.edit(scene, false)
                })();
                self.angles = [0.; 3];
                self.scale = 100.;
                if let Err(e) = result {
                    self.status = Some((e, true));
                }
                self.fit();
            }
            u.horizontal(|u| {
                for (axis, v) in ["X ", "Y "].into_iter().zip(&mut s.position) {
                    u.add(ui::DragValue::new(v).speed(0.2).prefix(axis).suffix(" mm"));
                }
            });
        }
        if let Some(mesh) = self.session.shared_mesh() {
            u.collapsing("Esporta STL trasformato", |u| {
                u.text_edit_singleline(&mut self.stl_output);
                if u.button("Crea STL").clicked() {
                    self.save_async(self.stl_output.clone(), move || {
                        let mut out = vec![];
                        mesh.write_stl(&mut out, s.position)
                            .map_err(|e| e.to_string())?;
                        Ok(out)
                    });
                }
            });
        }
        let a1 = profile.printer.machine == Machine::BambuA1;
        u.separator();
        if let Err(e) = self.presets(u, &mut profile, &mut s) {
            self.status = Some((e, true))
        }
        let defaults = profile.settings();
        let nozzle = profile.printer.nozzle;
        u.heading("Processo");
        let p = &mut profile.process;
        u.horizontal(|u| {
            if u.button("Standard").clicked() {
                *p = if a1 {
                    Profile::a1(nozzle, self.filament).unwrap().process
                } else {
                    Process::default()
                };
                s.height = defaults.height;
                s.width = defaults.width;
            }
            if u.button("Fine").clicked() {
                *p = Process::detail();
                s.height = nozzle * 0.3;
                s.width = defaults.width;
            }
            if u.button("Classico").clicked() {
                *p = Process::classic();
                s.height = defaults.height;
                s.width = defaults.width;
            }
        });
        value(u, "Altezza strato", &mut s.height, 0.02, 0.8, 0.01, " mm");
        value(u, "Larghezza linea", &mut s.width, 0.15, 1.2, 0.01, " mm");
        if let Some(w) = p.first_width {
            u.small(format!(
                "Base {w:.2} mm   ·   Compensazione {:.3} mm",
                p.foot_compensation
            ));
        }
        self.options(u, p);
        u.checkbox(&mut p.adaptive, "Larghezza adattiva");
        u.horizontal(|u| {
            u.add(
                ui::DragValue::new(&mut p.walls)
                    .range(1..=12)
                    .prefix("Pareti "),
            );
            u.add(
                ui::DragValue::new(&mut p.top)
                    .range(0..=20)
                    .prefix("Sopra "),
            );
            u.add(
                ui::DragValue::new(&mut p.bottom)
                    .range(0..=20)
                    .prefix("Sotto "),
            );
        });
        let mut density = p.density * 100.;
        if u.add(
            ui::Slider::new(&mut density, 0.0..=100.)
                .integer()
                .suffix("%")
                .text("Riempimento"),
        )
        .changed()
        {
            p.density = density / 100.;
        }
        u.horizontal(|u| {
            for (pattern, name) in [
                (Pattern::Rectilinear, "Rettilineo"),
                (Pattern::Grid, "Grid"),
                (Pattern::Gyroid, "Gyroid"),
            ] {
                u.selectable_value(&mut p.pattern, pattern, name);
            }
        });
        u.collapsing("Velocità e accelerazione", |u| {
            for (v, name) in [
                (&mut p.speed, "Stampa"),
                (&mut p.first, "Primo strato"),
                (&mut p.travel, "Spostamenti"),
                (&mut p.bridge, "Ponti e sbalzi"),
            ] {
                value(u, name, v, 1., 300., 1., " mm/s");
            }
            value(
                u,
                "Accelerazione",
                &mut p.acceleration,
                50.,
                5000.,
                10.,
                " mm/s²",
            );
        });
        u.separator();
        u.heading("Stampante e materiale");
        u.label(if a1 {
            "Bambu Lab A1   ·   256 × 256 × 256 mm"
        } else {
            "Marlin 2   ·   220 × 220 × 250 mm"
        });
        if a1 {
            u.small("Simulazione geometrica · Per la stampa usa lo STL con il profilo A1 in OrcaSlicer o Bambu Studio.");
        }
        u.small(format!("Ugello {nozzle:.1} mm · Filamento 1,75 mm"));
        let f = &mut profile.filament;
        u.horizontal(|u| {
            for name in ["PLA", "PETG", "TPU"] {
                if name == "TPU" && (!a1 || nozzle == 0.2) {
                    continue;
                }
                if u.selectable_value(&mut self.filament, name, name).clicked() {
                    *f = if a1 {
                        orca_rust_core::profile::a1_filament(name, nozzle).unwrap()
                    } else if name == "PLA" {
                        Filament::PLA
                    } else {
                        Filament::PETG
                    }
                }
            }
            u.label(format!("{} °C   /   {} °C", f.nozzle_temp, f.bed_temp));
        });
        u.collapsing("Temperature, flusso e retrazione", |u| {
            u.add(ui::Slider::new(&mut f.nozzle_temp, 170..=260).text("Ugello °C"));
            u.add(ui::Slider::new(&mut f.bed_temp, 0..=110).text("Piatto °C"));
            u.add(ui::Slider::new(&mut f.fan, 0..=100).text("Ventola %"));
            value(
                u,
                "Flusso massimo",
                &mut f.max_flow,
                0.5,
                40.,
                0.1,
                " mm³/s",
            );
            value(u, "Moltiplicatore", &mut f.multiplier, 0.5, 2., 0.01, "");
            value(
                u,
                "Retrazione",
                &mut profile.printer.retract,
                0.,
                8.,
                0.05,
                " mm",
            );
            value(
                u,
                "Velocità retrazione",
                &mut profile.printer.retract_speed,
                1.,
                60.,
                1.,
                " mm/s",
            );
        });
        if s != self.session.settings() || profile != self.session.profile() {
            self.lab.correction = 0;
            self.reset();
            self.session.set_settings(s);
            self.session.set_profile(profile);
        }
    }
    fn export_panel(&mut self, u: &mut ui::Ui) {
        u.heading("3  Esporta");
        if self.session.profile().printer.machine == Machine::Marlin
            && u.checkbox(&mut self.hardware, "Marlin sperimentale")
                .changed()
        {
            self.output = if self.hardware {
                "modello.marlin.gcode"
            } else {
                "modello.simulation.gcode"
            }
            .into();
        }
        u.small(if self.hardware{"Profilo non collaudato. Verifica firmware, piatto, materiale e percorsi prima della stampa."}else{"Solo simulazione. Non inviare alla stampante."});
        u.text_edit_singleline(&mut self.output);
        if u.button(if self.hardware {
            "Salva Marlin"
        } else {
            "Salva simulazione"
        })
        .clicked()
        {
            let job = self.session.job().unwrap().clone();
            let hardware = self.hardware;
            self.save_async(self.output.clone(), move || {
                if hardware {
                    job.marlin_gcode().map(String::into_bytes)
                } else {
                    Ok(job.simulation_gcode().into_bytes())
                }
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    mod support {
        include!("../../tests/support/mod.rs");
    }

    #[test]
    fn egui_builds_prepare_and_each_preview_layer_without_a_display() {
        let ctx = ui::Context::default();
        let data = || ui::RawInput {
            screen_rect: Some(ui::Rect::from_min_size(
                ui::Pos2::ZERO,
                ui::vec2(1130., 735.),
            )),
            ..Default::default()
        };
        let mut studio = Studio::new();
        let output = ctx.run(data(), |c| studio.render(c));
        assert!(studio.session.job().is_none());
        assert!(
            !ctx.tessellate(output.shapes, output.pixels_per_point)
                .is_empty()
        );
        let mesh = support::stock(2., true);
        let mut stl = vec![0; 80];
        stl.extend((mesh.face_count() as u32).to_le_bytes());
        for tri in mesh.triangles() {
            stl.extend([0; 12]);
            for x in tri.iter().flatten() {
                stl.extend((*x as f32).to_le_bytes());
            }
            stl.extend([0; 2]);
        }
        studio.session.import(&stl).unwrap();
        studio.session.prepare().unwrap();
        studio.preview = true;
        for i in [0, 9] {
            studio.layer = i;
            let output = ctx.run(data(), |c| studio.render(c));
            assert!(
                !ctx.tessellate(output.shapes, output.pixels_per_point)
                    .is_empty()
            );
        }
    }
}

#[cfg(test)]
mod beta_tests {
    use super::*;
    fn studio() -> Studio {
        let mut s = Studio::new();
        s.load_scene(
            Scene::read(include_bytes!("../../calibration/A1-40x24x4.stl"), "A1").unwrap(),
        )
        .unwrap();
        s
    }
    #[test]
    fn duplicate_undo_redo_and_invalidation() {
        let mut s = studio();
        s.session.prepare().unwrap();
        s.editor.add = true;
        s.load_scene(s.editor.scene.clone()).unwrap();
        assert!(s.session.job().is_none());
        assert_eq!(s.editor.scene.items.len(), 2);
        s.history(false);
        assert_eq!(s.editor.scene.items.len(), 1);
        s.history(true);
        assert_eq!(s.editor.scene.items.len(), 2);
    }
    #[test]
    fn scaled_small_windows_both_themes() {
        let mut s = studio();
        let ctx = ui::Context::default();
        for dark in [true, false] {
            s.dark = dark;
            theme(&ctx, dark);
            for zoom in [1., 1.5, 2.] {
                ctx.set_pixels_per_point(zoom);
                let raw = ui::RawInput {
                    screen_rect: Some(ui::Rect::from_min_size(
                        ui::Pos2::ZERO,
                        ui::vec2(740., 480.),
                    )),
                    ..Default::default()
                };
                let result = ctx.run(raw, |c| s.render(c));
                assert!(!result.shapes.is_empty())
            }
        }
    }
}
