#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod a1;
mod art;
mod cad_view;
mod comparison;
mod compass;
mod fonts;
mod glyphs;
mod gpu;
mod planar_ui;
mod player;
mod printer;
mod projection;
mod statistics;
use orca_rust_core::planar::job::MoveRole;

mod shell;
mod viewport;
mod worksheet;
mod workshop;
use player::{DANGER, Player};
use shell::LayoutState;

use eframe::{App, NativeOptions, egui as ui};
use orca_rust_core::machine::{BAMBU, Machine, Toolhead};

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

const ACCENT: ui::Color32 = ui::Color32::from_rgb(99, 178, 255);
const LEGEND: [(MoveRole, &str); 4] = [
    (MoveRole::OuterWall, "Parete esterna"),
    (MoveRole::InnerWall, "Parete interna"),
    (MoveRole::SolidInfill, "Pieno"),
    (MoveRole::SparseInfill, "Rado"),
];

fn role_color(role: MoveRole) -> ui::Color32 {
    match role {
        MoveRole::OuterWall => ui::Color32::from_rgb(89, 224, 190),
        MoveRole::InnerWall => ui::Color32::from_rgb(112, 170, 255),
        MoveRole::SolidInfill => ui::Color32::from_rgb(255, 190, 101),
        MoveRole::SparseInfill => ui::Color32::from_rgb(208, 154, 255),
        MoveRole::Travel => ui::Color32::from_rgb(128, 141, 160),
    }
}
const INPUT_LIMIT: u64 = 64 * 1024 * 1024;

fn load_registered_head() -> Result<(), String> {
    let file = match std::env::var_os("ORCARUST_A1_HEAD") {
        Some(path) => std::path::PathBuf::from(path),
        None => std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("head.bin"),
    };
    let input = match File::open(file) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Impossibile leggere head.bin · {e}")),
    };
    let mut data = Vec::new();
    input
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    orca_rust_core::cad::install_registered(&data).map_err(String::from)
}

fn test_planar() -> Result<(), String> {
    use orca_rust_core::scene::Scene;
    let mut session = Session::desktop();
    let cube = include_bytes!("../../samples/cube.stl");
    session.open_geometry(cube, "Cubo")?;
    session.add_objects(Scene::read(cube, "Copia")?, 2.)?;
    let data = session.scene().export(session.settings().position)?;
    session.open_geometry(&data, "Scena")?;
    session.prepare()?;
    let job = session
        .job()
        .and_then(|job| job.planar())
        .ok_or("Anteprima planare assente")?;
    if session.scene().items.len() != 2
        || job.estimate().total.weight_g <= 0.
        || (session
            .simulation()
            .ok_or("Simulazione assente")?
            .duration()
            - job.estimate().total.motion_seconds)
            .abs()
            > 1e-6
    {
        return Err("Verifica della scena planare fallita".into());
    }
    Ok(())
}
fn main() -> eframe::Result {
    let profile = load_registered_head();
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--self-test")
    {
        if let Err(message) = profile
            .and_then(|_| test_planar())
            .and_then(|_| Studio::test_a1())
            .and_then(|_| workshop::self_test())
        {
            eprintln!("{message}");
            std::process::exit(1);
        }
        println!("A1 · {}", orca_rust_core::cad::label());
        return Ok(());
    }
    let options = NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: 24,
        viewport: ui::ViewportBuilder::default()
            .with_inner_size([1360., 840.])
            .with_min_inner_size([800., 540.]),
        ..Default::default()
    };
    eframe::run_native(
        "Orca Rust",
        options,
        Box::new(|cc| {
            shell::install(&cc.egui_ctx);
            let mut studio = Studio::new();
            if let Some(path) = std::env::args_os().nth(1) {
                studio.input = path.to_string_lossy().into_owned();
                studio.open_input();
            }
            if let Err(e) = profile {
                studio.status = Some((format!("{e} Uso il CAD integrato."), true));
            }
            Ok(Box::new(studio))
        }),
    )
}

struct Studio {
    profile_path: String,
    profile_status: Option<(String, bool)>,
    price: String,
    isolate: bool,
    objects: planar_ui::Editor,
    graphics: Option<std::sync::Arc<gpu::Graphics>>,
    paths: Option<gpu::Geometry>,
    model: Option<gpu::Geometry>,

    workshop: workshop::Workshop,
    layout: LayoutState,
    camera: viewport::Camera,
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
            workshop: Default::default(),
            layout: LayoutState::default(),
            camera: viewport::Camera::default(),
            profile_path: "profilo.json".into(),
            profile_status: None,
            price: String::new(),
            isolate: false,
            objects: Default::default(),
            graphics: None,
            paths: None,
            model: None,
            session: Session::desktop(),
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
    fn open_sample(&mut self, mut sample: Self) {
        // Only the model and its simulation belong to the demo.
        sample.session.inherit_profile(&self.session);
        sample.profile_path = std::mem::take(&mut self.profile_path);
        sample.price = std::mem::take(&mut self.price);
        sample.graphics = self.graphics.take();
        self.workshop.invalidate();
        sample.workshop = std::mem::take(&mut self.workshop);
        *self = sample;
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
        studio.sim_zoom = 1.;
        studio.zoom = 1.;
        studio.player.seek(sim.duration() * 0.84, sim);
        studio.status = Some(("Demo A1 pronta".into(), false));
        Ok(studio)
    }

    fn cad_demo() -> Result<Self, String> {
        let mut studio = Self::demo()?;
        studio
            .session
            .set_machine(studio.session.machine().with_cad(true)?);
        studio.session.prepare()?;
        let sim = studio
            .session
            .simulation()
            .ok_or("Simulazione CAD assente")?;
        let job = sim
            .exportable()
            .ok_or("La demo CAD ha segnalato una collisione.")?;
        if !job.simulation_gcode().contains("A1 CAD") {
            return Err("Esportazione CAD assente.".into());
        }
        studio.player.seek(sim.duration() * 0.84, sim);
        studio.show_head = true;
        studio.status = Some(("Demo CAD A1 pronta".into(), false));
        Ok(studio)
    }

    fn open_input(&mut self) {
        self.workshop.invalidate();
        self.camera = viewport::Camera::default();
        self.zoom = 1.;
        let was_replay = self.session.is_replay();
        self.session.clear();
        if was_replay {
            self.session.set_non_planar(false);
        }
        self.paths = None;
        self.model = None;
        self.objects = Default::default();
        self.layer = 0;
        self.view = View::Prepare;
        self.player.pause();
        let path = Path::new(self.input.trim());
        let extension = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default();
        let package = extension.eq_ignore_ascii_case("3mf");
        let gcode = extension.eq_ignore_ascii_case("gcode");
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let result = read_model(path, package || gcode).and_then(|bytes| {
            if gcode || (package && orca_rust_core::scene::has_gcode(&bytes)?) {
                self.session.import_a1(&bytes)
            } else {
                self.session.open_geometry(&bytes, &name)
            }
        });
        if result.is_ok() && self.session.is_replay() {
            self.show_replay();
            return;
        }
        self.status = Some(match result {
            Ok(()) => ("Modello caricato.".into(), false),
            Err(e) => (e, true),
        });
    }
}
fn read_model(p: &Path, replay: bool) -> Result<Vec<u8>, String> {
    let limit = if replay {
        96 * 1024 * 1024
    } else {
        INPUT_LIMIT
    };
    let f = File::open(p).map_err(|e| format!("Apertura fallita · {e}"))?;
    if !f.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Indica un file regolare.".into());
    }
    let mut buffer = Vec::new();
    f.take(limit + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    if buffer.len() as u64 > limit {
        return Err(format!("Dimensione massima {} MiB", limit >> 20));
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
    if machine.name == "A1" {
        let mut cad = machine.head.cad;
        u.horizontal(|u| {
            u.selectable_value(&mut cad, false, "Parametrico");
            u.selectable_value(&mut cad, true, orca_rust_core::cad::label());
        });
        if cad != machine.head.cad {
            *machine = machine.with_cad(cad).unwrap();
        }
    }
    let h = &mut machine.head;
    u.label(format!(
        "Asse verticale · limite ugello {:.1}°",
        h.slope_limit()
    ));
    if h.cad {
        u.small(if orca_rust_core::cad::registered() {
            "STEP · 24 solidi · punta Ø 1 mm · cono 53,13°"
        } else {
            "Ricostruzione · punta Ø 1 mm · cono 53,13°"
        });
        u.collapsing("Limiti di processo", |u| {
            for (name, value, unit) in [
                ("Incidenza massima", &mut h.incidence_deg, "°"),
                ("Aumento per strato", &mut h.step_deg, "°"),
                ("Altezza traversa", &mut h.rod_height, " mm"),
                ("Margine e rialzo", &mut h.clearance, " mm"),
            ] {
                u.horizontal(|u| {
                    u.label(name);
                    u.add(ui::DragValue::new(value).speed(0.05).suffix(unit));
                });
            }
        });
    } else {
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
                u.small(
                    "Limiti min e max in mm dal centro del supporto. Z zero alla base del blocco.",
                );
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
                read_model(Path::new(component.path.trim()), false)
                    .and_then(|data| orca_rust_core::mesh::Mesh::from_stl(&data))
                    .and_then(|mesh| h.fit_component(index, &mesh))
                    .map(|()| format!("Ingombro aggiornato · {name}")),
            );
        }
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
    fn ui(&mut self, u: &mut ui::Ui, frame: &mut eframe::Frame) {
        if self.graphics.is_none() {
            self.graphics = frame.wgpu_render_state().map(gpu::Graphics::new);
        }
        self.render(u);
    }
}
impl Studio {
    fn layer_controls(&mut self, u: &mut ui::Ui) {
        u.horizontal_wrapped(|u| {
            if self.view == View::Layers
                && let Some(job) = self.session.job()
            {
                let mut selected = self.layer + 1;
                u.add(ui::Slider::new(&mut selected, 1..=job.layers().len()).text("Strato"));
                self.layer = selected - 1;
                if job.planar().is_some() {
                    u.checkbox(&mut self.isolate, "Isola strato");
                }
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
            u.add(ui::Slider::new(&mut self.zoom, 0.1..=12.).text("Zoom"));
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
    }
    fn settings_panel(&mut self, u: &mut ui::Ui) {
        let t = solidcraft_theme::Tokens::get();
        u.horizontal(|u| {
            shell::icon(u, "model");
            u.add(
                ui::Label::new(
                    ui::RichText::new(self.filename())
                        .font(solidcraft_ui_kit::type_face::semibold(14.)),
                )
                .truncate(),
            );
        });
        if u.button("Processo avanzato · Rete").clicked() {
            self.command("process");
        }
        if u.button("Libreria non planare · A1").clicked() {
            self.command("library");
        }
        if self.session.is_replay() {
            let sim = self.session.simulation().unwrap();
            shell::section(u, "simulate", "Lettura file A1");
            u.label(format!(
                "{} strati · {} comandi G1",
                sim.layer_count(),
                sim.steps().len()
            ));
            u.label(format!(
                "{:.1} s nominali · {} avvisi",
                sim.duration(),
                sim.alerts().len()
            ));
            u.label("Solo percorso del pezzo. Posizione iniziale convenzionale. Calibrazione, spurgo e parcheggio esclusi.");
            u.colored_label(DANGER, "File sperimentale. Nessun collaudo sulla macchina.");
            if u.button("Apri un altro file").clicked() {
                self.command("open");
            }
            return;
        }
        if self
            .session
            .job()
            .is_some_and(|job| job.cad_layers().is_some())
            && u.button("Esporta A1 · G-code / 3MF").clicked()
        {
            self.command("a1");
        }
        if let Some(mesh) = self.session.mesh() {
            u.label(
                ui::RichText::new(format!("      {} triangoli", mesh.face_count()))
                    .color(t.text_dim),
            );
        } else {
            u.label("Trascina uno STL o un 3MF sul piatto");
            if u.button("Prova demo A1").clicked() {
                self.command("model");
            }
            if u.button("Prova demo CAD A1").clicked() {
                self.command("cad_demo");
            }
        }
        if self.session.job().and_then(|j| j.planar()).is_some() && self.view != View::Prepare {
            self.statistics(u);
            u.separator();
            u.horizontal_wrapped(|u| {
                for (role, label) in LEGEND {
                    u.colored_label(role_color(role), label);
                }
            });
            if let Some(plan) = self.session.job().and_then(|j| j.planar()) {
                for warning in plan.warnings() {
                    u.colored_label(ui::Color32::GOLD, warning);
                }
            }
            if u.button("Salva G-code di simulazione").clicked() {
                self.command("save");
            }
            u.small("Solo simulazione. Non inviare alla stampante.");
            if u.button("Modifica modello e profilo").clicked() {
                self.view = View::Prepare;
                self.player.pause();
            }
            return;
        }
        if self.session.process().is_none() {
            if self.session.mesh().is_some() {
                self.object_controls(u);
                if self.session.mesh().is_some() {
                    self.placement_controls(u);
                }
                if let Some(msg) = self.session.placement_error() {
                    u.colored_label(DANGER, msg);
                }
            }
            if !self.session.non_planar() {
                shell::section(u, "layers", "Processo planare");
                self.process_controls(u);
                self.printer_controls(u);
                return;
            }
        }
        if let Some(p) = self.session.process() {
            shell::section(u, "head", "A1 non planare · CAD");
            u.label(format!(
                "{} pareti · {} · {} %",
                p.walls,
                p.fill.label(),
                p.density
            ));
            u.label(
                "Modifica il piatto in Processo avanzato e premi Simula A1 · CAD per riapplicarlo.",
            );
            if u.button("Torna al processo classico").clicked() {
                self.session.leave_process();
                self.player = Player::default();
                self.view = View::Prepare;
                self.layer = 0;
                self.movement = 0;
                self.status = None;
            }
        } else {
            let mut s = self.session.settings();
            let mut changed = false;
            shell::section(u, "layers", "Parametri di stampa");
            changed |= u
                .horizontal(|u| {
                    u.add_sized([115., 20.], ui::Label::new("Altezza strato"));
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
                    u.add_sized([115., 20.], ui::Label::new("Larghezza linea"));
                    u.add(
                        ui::DragValue::new(&mut s.width)
                            .range(0.15..=1.2)
                            .speed(0.01)
                            .suffix(" mm"),
                    )
                    .changed()
                })
                .inner;
            if u.button("Torna al profilo planare").clicked() {
                self.command("flat");
                return;
            }
            shell::section(u, "head", "Stampante");
            {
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
            if self.session.machine().name == "A1"
                && u.add_enabled(
                    self.session.mesh().is_some(),
                    ui::Button::new("Confronta profili A1"),
                )
                .clicked()
            {
                self.command("compare");
            }
        }
        if self.session.non_planar()
            && self.session.machine().head.cad
            && self.view == View::Simulation
            && self.show_head
        {
            u.horizontal(|u| {
                if u.button("Dettaglio punta").clicked() {
                    self.sim_zoom = 6.;
                    self.camera.pan = ui::Vec2::ZERO;
                }
                if u.button("Vista intera").clicked() {
                    self.command("fit");
                }
            });
        }
        u.separator();
        if let Some(sim) = self.session.simulation()
            && !sim.local_slopes().is_empty()
        {
            if let Some(plan) = sim.cad_layers() {
                u.label(format!(
                    "Strati CAD · {} → {}",
                    plan.nominal,
                    sim.layer_count()
                ));
                u.small(format!(
                    "Spessore locale {:.3} – {:.3} mm",
                    plan.minimum, plan.maximum
                ));
            }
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
    }
    fn slice(&mut self) {
        self.layer = 0;
        let result = self.session.prepare();
        self.finish_slice(result);
    }
    fn finish_slice(&mut self, result: Result<(), String>) {
        self.paths = None;
        self.isolate = false;
        self.layer = 0;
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
                self.sim_zoom = 1.;
                self.zoom = 1.;
                self.camera.pan = ui::Vec2::ZERO;
                if let Some(first) = sim.alerts().first() {
                    self.view = View::Simulation;
                    self.player.seek(first.time, sim);
                    ("Possibile collisione. Esportazione bloccata. Controlla gli avvisi nella simulazione.".into(), true)
                } else {
                    self.view = View::Layers;
                    if let Some(plan) = self.session.job().and_then(|j| j.planar()) {
                        self.layer = plan.layers().len() - 1;
                    }
                    ("Anteprima pronta".into(), false)
                }
            }
            Err(e) => (e, true),
        });
    }

    fn export(&mut self) {
        if let Some(job) = self.session.job() {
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
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    pub(super) mod support {
        include!("../../tests/support/mod.rs");
    }

    #[test]
    fn comparison_preserves_the_active_profile_and_handles_one_sided_failure() {
        let mut demo = Studio::cad_demo().unwrap();
        let [old, cad] = demo.session.compare_a1();
        assert_eq!(old.unwrap().layers, 10);
        assert_eq!(cad.unwrap().layers, 8);
        assert_eq!(demo.session.job().unwrap().layers().len(), 8);
        let mut m = demo.session.machine().with_cad(false).unwrap();
        m.head.tip_diameter = 0.77;
        m.head.cone_deg = 170.;
        let cad = m.with_cad(true).unwrap();
        assert_eq!(cad.with_cad(false).unwrap().head, m.head);
        demo.session.set_machine(cad);
        demo.session.prepare().unwrap();
        let [old, cad] = demo.session.compare_a1();
        assert!(old.is_err());
        assert!(cad.unwrap().exportable);
        assert!(demo.session.job().is_some());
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
        shell::install(&ctx);
        let data = || ui::RawInput {
            screen_rect: Some(ui::Rect::from_min_size(
                ui::Pos2::ZERO,
                ui::vec2(1360., 840.),
            )),
            ..Default::default()
        };
        let mut studio = Studio::new();
        let mut output = ctx.run_ui(data(), |c| studio.render(c));
        output.textures_delta.clear();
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
                let mut output = ctx.run_ui(data(), |c| studio.render(c));
                output.textures_delta.clear();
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
                let mut output = ctx.run_ui(data(), |c| studio.render(c));
                output.textures_delta.clear();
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
                ctx.run_ui(input, |c| studio.render(c))
                    .textures_delta
                    .clear();
                assert!((studio.player.time - old - delta / 60.).abs() < 1e-8);
            }
        }
    }
}
