#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod player;
use player::{DANGER, Player};

use eframe::{App, NativeOptions, egui as ui};
use orca_rust_core::machine::{BAMBU, Machine, Toolhead};
use orca_rust_core::{job::Settings, slice::Volume};
use orca_rust_desktop::Session;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

#[derive(Clone, Copy, PartialEq)]
enum View {
    Prepare,
    Layers,
    Simulation,
}

const ACCENT: ui::Color32 = ui::Color32::from_rgb(89, 224, 190);
const INPUT_LIMIT: u64 = 64 * 1024 * 1024;

fn main() -> eframe::Result {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--self-test")
    {
        if let Err(message) = Studio::demo() {
            eprintln!("{message}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let options = NativeOptions {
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
            cc.egui_ctx.set_theme(ui::Theme::Dark);
            let mut visuals = ui::Visuals::dark();
            visuals.panel_fill = ui::Color32::from_rgb(27, 34, 44);
            cc.egui_ctx.set_visuals_of(ui::Theme::Dark, visuals);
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
    input: String,
    component: ComponentInput,
    output: String,
    layer: usize,
    zoom: f32,
    view: View,
    player: Player,
    sim_zoom: f32,
    status: Option<(String, bool)>,
    show_travel: bool,
    movement: usize,
    show_head: bool,
}
impl Studio {
    fn new() -> Self {
        Self {
            session: Session::new(Settings {
                volume: Volume {
                    x: 220.,
                    y: 220.,
                    z: 250.,
                },
                position: [95., 95.],
                height: 0.2,
                width: 0.4,
            }),
            input: String::new(),
            component: ComponentInput::default(),
            output: "modello.simulation.gcode".into(),
            layer: 0,
            zoom: 1.,
            view: View::Prepare,
            player: Player::default(),
            sim_zoom: 1.,
            status: None,
            show_travel: false,
            movement: 0,
            show_head: false,
        }
    }
    // Keep the first run independent of the working directory and network.
    fn demo() -> Result<Self, String> {
        let mut studio = Self::new();
        studio
            .session
            .import(include_bytes!("../../samples/ridge.stl"))?;
        studio.session.set_non_planar(true);
        studio.session.prepare()?;
        let sim = studio
            .session
            .simulation()
            .ok_or("Simulazione A1 assente")?;
        if !sim.alerts().is_empty() || studio.session.job().is_none() {
            return Err("La demo A1 ha rilevato una possibile collisione.".into());
        }
        studio.view = View::Simulation;
        studio.sim_zoom = 16.;
        studio.zoom = 10.;
        studio.player.seek(sim.duration() * 0.84, sim);
        studio.status = Some((
            "Demo A1 · ridge.stl. Premi Inizio e poi Riproduci per vedere tutti gli strati.".into(),
            false,
        ));
        Ok(studio)
    }

    fn open_input(&mut self) {
        self.session.clear();
        self.layer = 0;
        self.view = View::Prepare;
        self.player.pause();
        let result = read_model(Path::new(self.input.trim())).and_then(|b| self.session.import(&b));
        self.status = Some(match result {
            Ok(()) => ("Modello caricato.".into(), false),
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

#[derive(Default)]
struct ComponentInput {
    path: String,
    result: Option<Result<String, String>>,
}

fn machine_controls(u: &mut ui::Ui, machine: &mut Machine, component: &mut ComponentInput) -> bool {
    let old = *machine;
    ui::ComboBox::from_id_salt("bambu")
        .selected_text(format!("Bambu Lab {}", machine.name))
        .show_ui(u, |u| {
            for preset in BAMBU {
                if u.selectable_label(machine.name == preset.name, preset.name)
                    .clicked()
                {
                    *machine = *preset;
                    component.result = None;
                }
            }
        });
    let v = machine.volume;
    u.small(format!("{} × {} × {} mm · ugello 0,4 mm", v.x, v.y, v.z));
    if machine.dual {
        u.small("Solo primo estrusore. Seconda punta non modellata.");
    }
    let h = &mut machine.head;
    u.label(format!(
        "Asse verticale · limite ugello {:.1}°",
        h.slope_limit()
    ));
    u.small("Geometria stimata. Verifica cono e punta.");
    u.collapsing("Ugello e ingombro testina", |u| {
        let [dx, dy] = &mut h.offset;
        for (label, value, unit) in [
            ("Cono esterno totale", &mut h.cone_deg, "°"),
            ("Incidenza massima", &mut h.incidence_deg, "°"),
            ("Aumento per strato", &mut h.step_deg, "°"),
            ("Ø esterno punta", &mut h.tip_diameter, " mm"),
            ("Sporgenza", &mut h.nozzle_height, " mm"),
            ("Raggio testina", &mut h.radius, " mm"),
            ("Centro X da punta", dx, " mm"),
            ("Centro Y da punta", dy, " mm"),
            ("Altezza traversa", &mut h.rod_height, " mm"),
            ("Margine e rialzo", &mut h.clearance, " mm"),
        ] {
            u.horizontal(|u| {
                u.label(label);
                u.add(ui::DragValue::new(value).speed(0.05).suffix(unit));
            });
        }
    });
    let mut import = None;
    if let Some(parts) = &mut h.assembly {
        u.collapsing("Componenti A1 · stime", |u| {
            u.small("Limiti min e max in mm dal centro del supporto. Z zero alla base del blocco.");
            u.small("STL del componente in mm, origine alla punta");
            if u.text_edit_singleline(&mut component.path).changed() {
                component.result = None;
            }
            if let Some(result) = &component.result {
                match result {
                    Ok(msg) => u.colored_label(ACCENT, msg),
                    Err(msg) => u.colored_label(DANGER, msg),
                };
            }
            for (index, part) in parts.iter_mut().enumerate() {
                u.collapsing(part.name, |u| {
                    if u.add_enabled(
                        !component.path.trim().is_empty(),
                        ui::Button::new("Misura ingombro da STL"),
                    )
                    .clicked()
                    {
                        import = Some((index, part.name));
                    }
                    for (i, label) in ["X", "Y", "Z"].iter().enumerate() {
                        u.horizontal(|u| {
                            u.label(*label);
                            u.add(ui::DragValue::new(&mut part.min[i]).speed(0.05));
                            u.add(ui::DragValue::new(&mut part.max[i]).speed(0.05));
                        });
                    }
                });
            }
        });
    }
    if let Some((index, name)) = import {
        component.result = Some(
            read_model(Path::new(component.path.trim()))
                .and_then(|data| orca_rust_core::mesh::Mesh::from_stl(&data))
                .and_then(|mesh| h.fit_component(index, &mesh))
                .map(|()| format!("Ingombro aggiornato · {name}")),
        );
    }
    let mut automatic = machine.max_drop > 0.;
    if u.checkbox(&mut automatic, "Correzione locale automatica")
        .changed()
    {
        machine.max_drop = if automatic { 0.1 } else { 0. };
    }
    if automatic {
        u.horizontal(|u| {
            u.label("Riduzione Z max");
            u.add(
                ui::DragValue::new(&mut machine.max_drop)
                    .speed(0.01)
                    .range(0.001..=v.z)
                    .suffix(" mm"),
            );
        });
        u.small("Può abbassare la superficie simulata. Lo STL resta invariato.");
    }
    machine.name != old.name || machine.head != old.head || machine.max_drop != old.max_drop
}

impl App for Studio {
    fn update(&mut self, ctx: &ui::Context, _: &mut eframe::Frame) {
        self.render(ctx);
    }
}
impl Studio {
    fn render(&mut self, ctx: &ui::Context) {
        let drops = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(path) = drops.first().and_then(|d| d.path.as_ref()) {
            self.input = path.to_string_lossy().into_owned();
            self.open_input();
        }
        ui::TopBottomPanel::top("bar").show(ctx, |u| {
            u.add_space(6.);
            u.horizontal(|u| {
                u.heading(ui::RichText::new("ORCA / RUST").color(ACCENT));
                u.separator();
                if u.selectable_label(self.view == View::Prepare, "1  Prepara")
                    .clicked()
                {
                    self.view = View::Prepare;
                    self.player.pause();
                }
                let sel = ui::Button::selectable(self.view == View::Layers, "2  Anteprima");
                if u.add_enabled(self.session.job().is_some(), sel).clicked() {
                    self.view = View::Layers;
                    self.player.pause();
                }
                let sim = ui::Button::selectable(self.view == View::Simulation, "3  Simula");
                if u.add_enabled(self.session.simulation().is_some(), sim)
                    .clicked()
                {
                    self.view = View::Simulation;
                }
                u.separator();
                u.label("SLICING LOCALE  ·  PROTOTIPO");
            });
            u.add_space(6.);
        });
        ui::SidePanel::right("settings")
            .default_width(255.)
            .resizable(false)
            .show(ctx, |u| {
                ui::ScrollArea::vertical().show(u, |u| self.settings_panel(u));
            });
        ui::TopBottomPanel::bottom("layer").show(ctx, |u| {
            if self.view == View::Simulation
                && let Some(sim) = self.session.simulation()
            {
                self.player.controls(u, sim);
                u.horizontal_wrapped(|u| {
                    u.add(ui::Slider::new(&mut self.sim_zoom, 0.7..=32.).text("Zoom"));
                    u.checkbox(&mut self.show_travel, "Spostamenti");
                    u.checkbox(&mut self.show_head, "Ingombro testina");
                });
                return;
            }
            u.horizontal_wrapped(|u| {
                if self.view == View::Layers
                    && let Some(job) = self.session.job()
                {
                    u.add(
                        ui::Slider::new(&mut self.layer, 0..=job.layers().len() - 1)
                            .text("Strato (indice)"),
                    );
                    let layer = &job.layers()[self.layer];
                    let range = if job.is_non_planar() {
                        let (lo, hi) = layer
                            .moves
                            .iter()
                            .filter(|m| m.extrude)
                            .flat_map(|m| [m.from_z, m.to_z])
                            .fold((f64::INFINITY, 0_f64), |(lo, hi), z| (lo.min(z), hi.max(z)));
                        format!("{lo:.3}–{hi:.3}")
                    } else {
                        format!("{:.2}", layer.z)
                    };
                    u.label(format!(
                        "{}/{} · Z {range} mm",
                        self.layer + 1,
                        job.layers().len()
                    ));
                    u.checkbox(&mut self.show_travel, "Spostamenti");
                } else {
                    u.label("Vista modello");
                }
                u.add(ui::Slider::new(&mut self.zoom, 0.7..=12.).text("Zoom"));
            });
            if self.view == View::Layers
                && let Some(job) = self.session.job()
                && job.is_non_planar()
            {
                let layer = &job.layers()[self.layer];
                u.horizontal_wrapped(|u| {
                    u.label(format!("Pendenza max {:.2}°", layer.max_slope_deg));
                    u.checkbox(&mut self.show_head, "Testina");
                    if self.show_head {
                        self.movement = self.movement.min(layer.moves.len() - 1);
                        u.add(
                            ui::Slider::new(&mut self.movement, 0..=layer.moves.len() - 1)
                                .text("Movimento"),
                        );
                        let m = &layer.moves[self.movement];
                        u.label(format!(
                            "Punta X{:.2} Y{:.2} Z{:.3} mm",
                            m.to[0], m.to[1], m.to_z
                        ));
                        if m.extrude {
                            u.label(format!("Spessore medio {:.3} mm", m.thickness));
                        } else {
                            u.label("Spostamento");
                        }
                    }
                });
            }
        });
        ui::CentralPanel::default().show(ctx, |u| self.viewport(u));
    }
}
impl Studio {
    fn settings_panel(&mut self, u: &mut ui::Ui) {
        u.heading("Piatto");
        if !self.session.non_planar() {
            u.label("FDM · un estrusore · 220 × 220 mm");
        }
        u.add_space(10.);
        u.label("Importa STL o trascinalo sul piatto");
        u.text_edit_singleline(&mut self.input);
        u.horizontal(|u| {
            if u.add_enabled(!self.input.trim().is_empty(), ui::Button::new("Apri STL"))
                .clicked()
            {
                self.open_input();
            }
            if self.session.mesh().is_none()
                && u.button(ui::RichText::new("Prova demo A1").color(ACCENT))
                    .clicked()
            {
                match Self::demo() {
                    Ok(demo) => *self = demo,
                    Err(message) => self.status = Some((message, true)),
                }
            }
        });
        if let Some(mesh) = self.session.mesh() {
            u.small(format!("{} triangoli", mesh.face_count()));
        }
        u.separator();
        let mut s = self.session.settings();
        let mut changed = false;
        for (name, value) in ["X", "Y"].into_iter().zip(&mut s.position) {
            changed |= u
                .horizontal(|u| {
                    u.label(name);
                    u.add(ui::DragValue::new(value).speed(0.5).suffix(" mm"))
                        .changed()
                })
                .inner;
        }
        changed |= u
            .horizontal(|u| {
                u.label("Altezza strato");
                u.add(
                    ui::DragValue::new(&mut s.height)
                        .range(0.02..=0.8)
                        .speed(0.01)
                        .suffix(" mm"),
                )
                .changed()
            })
            .inner;
        changed |= u
            .horizontal(|u| {
                u.label("Larghezza linea");
                u.add(
                    ui::DragValue::new(&mut s.width)
                        .range(0.15..=1.2)
                        .speed(0.01)
                        .suffix(" mm"),
                )
                .changed()
            })
            .inner;
        let mut non_planar = self.session.non_planar();
        if u.checkbox(&mut non_planar, "Slicing non planare")
            .on_hover_text(
                "Primo strato piano, poi segue la superficie superiore. Richiede pareti verticali.",
            )
            .changed()
        {
            self.session.set_non_planar(non_planar);
            changed = true;
        }
        if non_planar {
            let mut machine = self.session.machine();
            if machine_controls(u, &mut machine, &mut self.component) {
                self.session.set_machine(machine);
                changed = true;
            }
        }
        if changed {
            self.movement = 0;
            self.session.set_settings(s);
            self.view = View::Prepare;
            self.player.pause();
            self.layer = 0;
            self.status = None;
        }
        if u.add_enabled(
            self.session.mesh().is_some(),
            ui::Button::new("Affetta modello"),
        )
        .clicked()
        {
            self.layer = 0;
            let result = self.session.prepare();
            self.movement = self
                .session
                .job()
                .and_then(|job| job.layers()[0].moves.iter().position(|m| m.extrude))
                .unwrap_or(0);
            self.player = Player::default();
            self.view = View::Prepare;
            self.status = Some(match result {
                Ok(()) => {
                    let sim = self.session.simulation().unwrap();
                    let (_, span) = sim.bounds();
                    let volume = if non_planar {
                        self.session.machine().volume
                    } else {
                        s.volume
                    };
                    self.sim_zoom = (volume.x.max(volume.y) / (span * 2.7)).clamp(1., 24.) as f32;
                    if let Some(first) = sim.alerts().first() {
                        self.view = View::Simulation;
                        self.player.seek(first.time, sim);
                        ("Possibile collisione. Esportazione bloccata. Controlla gli avvisi nella simulazione.".into(), true)
                    } else {
                        self.view = View::Layers;
                        (
                            "Anteprima pronta. Apri 3  Simula per riprodurre la stampa.".into(),
                            false,
                        )
                    }
                }
                Err(e) => (e, true),
            });
        }
        u.separator();
        if let Some(sim) = self.session.simulation()
            && !sim.local_slopes().is_empty()
        {
            if let Some(report) = self.session.job().and_then(|job| job.correction()) {
                u.colored_label(
                    ui::Color32::GOLD,
                    format!("Superficie corretta · −{:.4} mm max", report.max_drop),
                );
                u.small(format!(
                    "Triangoli modificati {}, appiattiti {}",
                    report.faces, report.flat
                ));
            }
            u.collapsing("Pendenze locali", |u| {
                ui::ScrollArea::vertical()
                    .id_salt("slopes")
                    .max_height(160.)
                    .show_rows(u, 48., sim.local_slopes().len(), |u, rows| {
                        for i in rows {
                            let l = &sim.local_slopes()[i];
                            let color = if l.angle >= l.limit { DANGER } else { ACCENT };
                            u.colored_label(
                                color,
                                format!("{:.2}° / {:.2}° · {}", l.angle, l.limit, l.component),
                            );
                            u.small(format!(
                                "X{:.1} Y{:.1} · salita ({:.2}, {:.2})",
                                l.center[0], l.center[1], l.uphill[0], l.uphill[1]
                            ));
                        }
                    });
            });
        }
        u.heading("Esporta");
        u.small("Solo simulazione. Non inviare alla stampante.");
        u.text_edit_singleline(&mut self.output);
        if let Some(job) = self.session.job()
            && u.button("Salva G-code").clicked()
        {
            let result = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(self.output.trim())
                .and_then(|mut file| {
                    file.write_all(job.simulation_gcode().as_bytes())?;
                    file.sync_all()
                });
            self.status = Some(match result {
                Ok(()) => ("G-code di simulazione salvato.".into(), false),
                Err(e) => (format!("Esportazione non riuscita: {e}"), true),
            });
        }
        if let Some((s, error)) = &self.status {
            u.add_space(8.);
            u.colored_label(
                if *error {
                    ui::Color32::LIGHT_RED
                } else {
                    ACCENT
                },
                s,
            );
        }
    }

    fn viewport(&self, u: &mut ui::Ui) {
        let rect = u.available_rect_before_wrap();
        let p = u.painter_at(rect);
        p.rect_filled(rect, 4., ui::Color32::from_rgb(17, 23, 32));
        let mut s = self.session.settings();
        if self.session.non_planar() {
            s.volume = self.session.machine().volume;
        }
        let zoom = if self.view == View::Simulation {
            self.sim_zoom
        } else {
            self.zoom
        };
        let scale =
            (rect.width().min(rect.height()) / (s.volume.x.max(s.volume.y) as f32 * 1.16)) * zoom;
        let center = rect.center();
        let mut focus = [s.volume.x / 2., s.volume.y / 2., 0.];
        if self.view == View::Layers
            && self.zoom > 1.
            && let Some(job) = self.session.job()
        {
            let layer = &job.layers()[self.layer];
            let mut min = [f64::INFINITY; 3];
            let mut max = [f64::NEG_INFINITY; 3];
            for m in layer.moves.iter().filter(|m| m.extrude) {
                for p in [[m.from[0], m.from[1], m.from_z], [m.to[0], m.to[1], m.to_z]] {
                    for j in 0..3 {
                        min[j] = min[j].min(p[j]);
                        max[j] = max[j].max(p[j]);
                    }
                }
            }
            for j in 0..3 {
                focus[j] +=
                    ((min[j] + max[j]) / 2. - focus[j]) * f64::from((self.zoom - 1.).min(1.));
            }
        }
        if self.view == View::Simulation
            && let Some(sim) = self.session.simulation()
        {
            let (middle, _) = sim.bounds();
            let position = sim.frame(self.player.time).position;
            for j in 0..3 {
                let half_view = f64::from(rect.width().min(rect.height()) / scale) * 0.25;
                let target = middle[j].clamp(position[j] - half_view, position[j] + half_view);
                focus[j] += (target - focus[j]) * f64::from((zoom - 1.).clamp(0., 1.));
            }
        }
        let project = |x: f64, y: f64, z: f64| {
            let (x, y, z) = (
                (x - focus[0]) as f32,
                (y - focus[1]) as f32,
                (z - focus[2]) as f32,
            );
            if self.view == View::Layers && !self.session.non_planar() {
                center + ui::vec2(x * scale, -y * scale)
            } else {
                center + ui::vec2((x - 0.44 * y) * scale, (0.32 * x + 0.65 * y - z) * scale)
            }
        };
        let grid = ui::Stroke::new(1., ui::Color32::from_rgb(45, 58, 74));
        for n in 0..=(s.volume.x / 10.).ceil() as u32 {
            let d = (f64::from(n) * 10.).min(s.volume.x);
            p.line_segment([project(d, 0., 0.), project(d, s.volume.y, 0.)], grid);
        }
        for n in 0..=(s.volume.y / 10.).ceil() as u32 {
            let d = (f64::from(n) * 10.).min(s.volume.y);
            p.line_segment([project(0., d, 0.), project(s.volume.x, d, 0.)], grid);
        }
        if self.view == View::Simulation
            && let Some(sim) = self.session.simulation()
        {
            let frame = sim.frame(self.player.time);
            let active = self.player.active(sim);
            let layer = sim.steps()[frame.step].layer;
            let screen = |[x, y, z]: [f64; 3]| project(x, y, z);
            let width = (s.width as f32 * scale).max(1.);
            let mut material = ui::Mesh::default();
            let mut travel = Vec::new();
            for (i, from, to) in sim.visible(frame) {
                let step = &sim.steps()[i];
                if let Some([top, bottom]) = sim.ribbon(i, from, to) {
                    let color = if step.layer == layer {
                        ACCENT
                    } else {
                        ui::Color32::from_rgb(43, 137, 135)
                    };
                    let mut quad = |points: [[f64; 3]; 4], tint| {
                        let n = material.vertices.len() as u32;
                        for point in points {
                            material.colored_vertex(screen(point), tint);
                        }
                        material.add_triangle(n, n + 1, n + 2);
                        material.add_triangle(n, n + 2, n + 3);
                    };
                    quad(top, color);
                    // The oblique camera faces the positive X and Y sides.
                    for k in 0..4 {
                        let j = (k + 1) % 4;
                        let dx = top[j][0] - top[k][0];
                        let dy = top[j][1] - top[k][1];
                        if 0.44 * dy > dx {
                            let tint =
                                color.gamma_multiply(if dx.abs() > dy.abs() { 0.78 } else { 0.56 });
                            quad([top[k], top[j], bottom[j], bottom[k]], tint);
                        }
                    }
                } else if self.show_travel && step.layer == layer {
                    travel.push([screen(from), screen(to)]);
                }
            }
            if !material.is_empty() {
                p.add(ui::Shape::mesh(material));
            }
            for line in travel {
                p.line_segment(
                    line,
                    ui::Stroke::new(1., ui::Color32::from_rgb(123, 155, 194)),
                );
            }
            if let Some(alert) = active {
                if let Some(i) = alert.obstacle {
                    p.line_segment(
                        [screen(sim.from(i)), screen(sim.steps()[i].to)],
                        ui::Stroke::new(width + 2., DANGER),
                    );
                }
                p.line_segment(
                    [
                        screen(sim.from(alert.step)),
                        screen(sim.steps()[alert.step].to),
                    ],
                    ui::Stroke::new(2., DANGER),
                );
                p.circle_stroke(
                    screen(sim.frame(alert.time).position),
                    10.,
                    ui::Stroke::new(2., DANGER),
                );
            }
            draw_head(
                &p,
                project,
                frame.position,
                self.session.machine().head,
                self.show_head,
                active.is_some(),
            );
        } else if self.view == View::Layers
            && let Some(job) = self.session.job()
        {
            for m in &job.layers()[self.layer].moves {
                if m.extrude || self.show_travel {
                    let stroke = if m.extrude {
                        ui::Stroke::new((s.width as f32 * scale).max(1.0), ACCENT)
                    } else {
                        grid
                    };
                    p.line_segment(
                        [
                            project(m.from[0], m.from[1], m.from_z),
                            project(m.to[0], m.to[1], m.to_z),
                        ],
                        stroke,
                    );
                }
            }
            if job.is_non_planar() && self.show_head {
                let m = &job.layers()[self.layer].moves[self.movement];
                draw_head(
                    &p,
                    project,
                    [m.to[0], m.to[1], m.to_z],
                    self.session.machine().head,
                    true,
                    false,
                );
            }
        } else if let Some(m) = self.session.mesh() {
            let zmin = m
                .triangles()
                .iter()
                .flatten()
                .map(|p| p[2])
                .fold(f64::INFINITY, f64::min);
            for &t in m
                .triangles()
                .iter()
                .step_by(m.face_count().div_ceil(20_000).max(1))
            {
                let transform =
                    |[x, y, z]: [f64; 3]| project(x + s.position[0], y + s.position[1], z - zmin);
                for i in 0..3 {
                    p.line_segment(
                        [transform(t[i]), transform(t[(i + 1) % 3])],
                        ui::Stroke::new(1., ACCENT),
                    );
                }
            }
        } else {
            p.text(
                center,
                ui::Align2::CENTER_CENTER,
                "Trascina un modello STL sul piatto",
                ui::FontId::proportional(17.),
                ACCENT,
            );
        }
    }
}

fn draw_head(
    p: &ui::Painter,
    project: impl Fn(f64, f64, f64) -> ui::Pos2,
    [x, y, z]: [f64; 3],
    h: Toolhead,
    body: bool,
    danger: bool,
) {
    let color = if danger { DANGER } else { ui::Color32::GOLD };
    let stroke = ui::Stroke::new(1.5, color);
    if body {
        for part in h.parts() {
            let vertices = part
                .corners()
                .map(|[dx, dy, dz]| project(x + dx, y + dy, z + dz));
            for i in 0..8 {
                for bit in [1, 2, 4] {
                    if i & bit == 0 {
                        p.line_segment(
                            [vertices[i], vertices[i | bit]],
                            ui::Stroke::new(1., color.gamma_multiply(0.65)),
                        );
                    }
                }
            }
        }
    }
    let tip = h.tip_diameter / 2.;
    let top = tip + h.nozzle_height * (h.cone_deg / 2.).to_radians().tan();
    let outline = vec![
        project(x - tip, y, z),
        project(x - top, y, z + h.nozzle_height),
        project(x + top, y, z + h.nozzle_height),
        project(x + tip, y, z),
    ];
    p.add(ui::Shape::convex_polygon(
        outline,
        color.gamma_multiply(0.35),
        stroke,
    ));
    p.circle_filled(project(x, y, z), 3.5, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) mod support {
        include!("../../tests/support/mod.rs");
    }

    #[test]
    fn embedded_demo_opens_in_simulation_without_external_files() {
        let demo = Studio::demo().unwrap();
        assert!(demo.view == View::Simulation);
        assert!(demo.session.job().unwrap().is_non_planar());
        assert_eq!(demo.session.machine().name, "A1");
        assert_eq!(demo.session.job().unwrap().layers().len(), 10);
        let sim = demo.session.simulation().unwrap();
        assert!(demo.player.time > 0. && demo.player.time < sim.duration());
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
        for non_planar in [false, true] {
            studio.session.set_non_planar(non_planar);
            studio.session.prepare().unwrap();
            studio.view = View::Layers;
            studio.show_travel = non_planar;
            studio.show_head = non_planar;
            for i in [0, 9] {
                studio.layer = i;
                let output = ctx.run(data(), |c| studio.render(c));
                assert!(
                    !ctx.tessellate(output.shapes, output.pixels_per_point)
                        .is_empty()
                );
            }
            studio.view = View::Simulation;
            studio.sim_zoom = 12.;
            let duration = studio.session.simulation().unwrap().duration();
            for fraction in [0., 0.35, 1., 0.1] {
                studio
                    .player
                    .seek(duration * fraction, studio.session.simulation().unwrap());
                let output = ctx.run(data(), |c| studio.render(c));
                assert!(
                    !ctx.tessellate(output.shapes, output.pixels_per_point)
                        .is_empty()
                );
            }
            for (key, delta) in [(ui::Key::ArrowRight, 1.), (ui::Key::ArrowLeft, -1.)] {
                let mut input = data();
                input.events.push(ui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ui::Modifiers::NONE,
                });
                let old = studio.player.time;
                let _ = ctx.run(input, |c| studio.render(c));
                assert!((studio.player.time - old - delta / 60.).abs() < 1e-8);
            }
        }
    }
}
