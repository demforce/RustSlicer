use eframe::{App, NativeOptions, egui as ui};
use orca_rust_core::{job::Settings, slice::Volume};
use orca_rust_desktop::{
    Session,
    viewport::{self, Camera, Scene},
};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
    sync::Arc,
};

const ACCENT: ui::Color32 = ui::Color32::from_rgb(89, 224, 190);
const INPUT_LIMIT: u64 = 64 * 1024 * 1024;

fn main() -> eframe::Result {
    let options = NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: viewport::DEPTH_BITS,
        viewport: ui::ViewportBuilder::default()
            .with_inner_size([1130., 735.])
            .with_min_inner_size([740., 480.]),
        ..Default::default()
    };
    eframe::run_native(
        "Orca in Rust | laboratorio",
        options,
        Box::new(|cc| {
            let state = cc
                .wgpu_render_state
                .as_ref()
                .ok_or("Impossibile inizializzare il renderer wgpu")?;
            viewport::install(state);
            let mut visuals = ui::Visuals::dark();
            visuals.panel_fill = ui::Color32::from_rgb(27, 34, 44);
            cc.egui_ctx.set_visuals(visuals);
            let mut studio = Studio::new();
            if let Some(path) = std::env::args_os().nth(1) {
                studio.input = path.to_string_lossy().into_owned();
                studio.open_input();
            }
            Ok(Box::new(studio))
        }),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum SceneMode {
    Model,
    Layer { index: usize, show_travel: bool },
}

struct Studio {
    session: Session,
    input: String,
    output: String,
    layer: usize,
    zoom: f32,
    preview: bool,
    status: Option<(String, bool)>,
    show_travel: bool,
    yaw: f32,
    pitch: f32,
    pan: [f32; 2],
    scene: Option<(SceneMode, Arc<Scene>)>,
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
            output: "modello.simulation.gcode".into(),
            layer: 0,
            zoom: 1.,
            preview: false,
            status: None,
            show_travel: false,
            yaw: 0.45,
            pitch: 0.65,
            pan: [0., 0.],
            scene: None,
        }
    }
    fn open_input(&mut self) {
        self.session.clear();
        self.scene = None;
        self.layer = 0;
        self.preview = false;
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
                if u.selectable_label(!self.preview, "1  Prepara").clicked() {
                    self.preview = false;
                }
                let sel = ui::Button::selectable(self.preview, "2  Anteprima");
                if u.add_enabled(self.session.job().is_some(), sel).clicked() {
                    self.preview = true;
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
                u.heading("Piatto");
                u.label("FDM · un estrusore · 220 × 220 mm");
                u.add_space(10.);
                u.label("Importa STL o trascinalo sul piatto");
                u.text_edit_singleline(&mut self.input);
                if u.button("Apri STL").clicked() {
                    self.open_input();
                }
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
                if changed {
                    self.session.set_settings(s);
                    self.scene = None;
                    self.preview = false;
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
                    self.scene = None;
                    self.preview = result.is_ok();
                    self.status = Some(match result {
                        Ok(()) => ("Anteprima pronta.".into(), false),
                        Err(e) => (e, true),
                    });
                }
                u.separator();
                u.heading("3  Esporta");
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
            });
        ui::TopBottomPanel::bottom("layer").show(ctx, |u| {
            u.horizontal(|u| {
                if self.preview
                    && let Some(job) = self.session.job()
                {
                    u.add(
                        ui::Slider::new(&mut self.layer, 0..=job.layers().len() - 1)
                            .text("Strato (indice)"),
                    );
                    u.label(format!(
                        "{}/{} · Z {:.2} mm",
                        self.layer + 1,
                        job.layers().len(),
                        job.layers()[self.layer].z
                    ));
                    u.checkbox(&mut self.show_travel, "Spostamenti");
                } else {
                    u.label("Vista modello");
                }
                u.add(ui::Slider::new(&mut self.zoom, 0.35..=24.).text("Zoom"));
                if u.button("Dall’alto").clicked() {
                    self.yaw = 0.;
                    self.pitch = 0.;
                }
            });
        });
        ui::CentralPanel::default().show(ctx, |u| self.viewport(u));
    }
}
impl Studio {
    fn viewport(&mut self, u: &mut ui::Ui) {
        let size = u.available_size();
        if size.x < 1. || size.y < 1. {
            return;
        }
        let (rect, response) = u.allocate_exact_size(size, ui::Sense::drag());
        let delta = response.drag_delta();
        if response.dragged_by(ui::PointerButton::Primary) {
            self.yaw = (self.yaw - delta.x * 0.009).rem_euclid(std::f32::consts::TAU);
            self.pitch = (self.pitch + delta.y * 0.009).clamp(0., 1.47);
        }
        if response.hovered() {
            let scroll = u.input(|i| i.smooth_scroll_delta.y);
            self.zoom = (self.zoom * (scroll * 0.004).exp()).clamp(0.35, 24.);
        }
        let s = self.session.settings();
        let short = size.x.min(size.y);
        let half_span = (s.volume.x.max(s.volume.y) as f32 * 0.7) / self.zoom;
        let span = [size.x / short * half_span, size.y / short * half_span];
        if response.dragged_by(ui::PointerButton::Secondary)
            || response.dragged_by(ui::PointerButton::Middle)
        {
            let (sin, cos) = self.yaw.sin_cos();
            let x = -2. * delta.x * span[0] / size.x;
            let y = 2. * delta.y * span[1] / size.y / self.pitch.cos().max(0.3);
            self.pan[0] = (self.pan[0] + cos * x - sin * y).clamp(-1000., 1000.);
            self.pan[1] = (self.pan[1] + sin * x + cos * y).clamp(-1000., 1000.);
        }
        let mode = if self.preview {
            SceneMode::Layer {
                index: self.layer,
                show_travel: self.show_travel,
            }
        } else {
            SceneMode::Model
        };
        if self.scene.as_ref().is_none_or(|(last, _)| *last != mode) {
            self.scene = Some((mode, Arc::new(self.build_scene(mode))));
        }
        let scene = Arc::clone(&self.scene.as_ref().unwrap().1);
        let z = match mode {
            SceneMode::Layer { index, .. } => self
                .session
                .job()
                .and_then(|job| job.layers().get(index))
                .map_or(0., |layer| layer.z as f32),
            SceneMode::Model => 0.,
        };
        let camera = Camera {
            target: [
                s.volume.x as f32 * 0.5 + self.pan[0],
                s.volume.y as f32 * 0.5 + self.pan[1],
                z,
            ],
            yaw: self.yaw,
            pitch: self.pitch,
            span,
            depth_span: 4096.,
        };
        let painter = u.painter_at(rect);
        painter.rect_filled(rect, 4., ui::Color32::from_rgb(17, 23, 32));
        painter.add(viewport::paint(rect, scene, camera));
        if self.session.mesh().is_none() {
            painter.text(
                rect.center(),
                ui::Align2::CENTER_CENTER,
                "Trascina un modello STL sul piatto",
                ui::FontId::proportional(17.),
                ACCENT,
            );
        }
    }

    fn build_scene(&self, mode: SceneMode) -> Scene {
        const GRID: [f32; 3] = [0.18, 0.23, 0.29];
        const TRAVEL: [f32; 3] = [0.46, 0.51, 0.58];
        const MATERIAL: [f32; 3] = [0.35, 0.88, 0.75];
        let mut scene = Scene::default();
        let s = self.session.settings();
        let (x, y) = (s.volume.x as f32, s.volume.y as f32);
        for n in 0..=22 {
            let f = n as f32 / 22.;
            scene.line([f * x, 0., -0.02], [f * x, y, -0.02], GRID);
            scene.line([0., f * y, -0.02], [x, f * y, -0.02], GRID);
        }
        match mode {
            SceneMode::Layer { index, show_travel } => {
                if let Some(layer) = self.session.job().and_then(|job| job.layers().get(index)) {
                    // Travel is submitted first so extrusion wins if the two overlap.
                    let add = |scene: &mut Scene, extrude: bool, color| {
                        for m in layer.moves.iter().filter(|m| m.extrude == extrude) {
                            let p = |[x, y]: [f64; 2]| [x as f32, y as f32, layer.z as f32];
                            scene.line(p(m.from), p(m.to), color);
                        }
                    };
                    if show_travel {
                        add(&mut scene, false, TRAVEL);
                    }
                    add(&mut scene, true, MATERIAL);
                }
            }
            SceneMode::Model => {
                if let Some(mesh) = self.session.mesh() {
                    let zmin = mesh
                        .triangles()
                        .iter()
                        .flatten()
                        .map(|p| p[2])
                        .fold(f64::INFINITY, f64::min);
                    for &t in mesh.triangles() {
                        let [a, b, c] = t;
                        let [ux, uy, uz] = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                        let [vx, vy, vz] = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                        let [nx, ny, nz] =
                            [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
                        let len = nx.hypot(ny).hypot(nz);
                        let light = (0.25 * nx - 0.35 * ny + 0.9 * nz) / len;
                        let shade = (0.48 + 0.52 * light.max(0.)) as f32;
                        let p = t.map(|[x, y, z]| {
                            [
                                (x + s.position[0]) as f32,
                                (y + s.position[1]) as f32,
                                (z - zmin) as f32,
                            ]
                        });
                        scene.triangle(p, MATERIAL.map(|v| v * shade));
                    }
                }
            }
        }
        scene
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    mod support {
        include!("../../tests/support/mod.rs");
    }

    fn fixture_stl(mesh: &orca_rust_core::mesh::Mesh) -> Vec<u8> {
        let mut stl = vec![0; 80];
        stl.extend((mesh.face_count() as u32).to_le_bytes());
        for tri in mesh.triangles() {
            stl.extend([0; 12]);
            for x in tri.iter().flatten() {
                stl.extend((*x as f32).to_le_bytes());
            }
            stl.extend([0; 2]);
        }
        stl
    }

    #[test]
    fn preview_buffers_use_the_same_destinations_as_export_at_layer_z() {
        let mut studio = Studio::new();
        studio
            .session
            .import(&fixture_stl(&support::stock(2., true)))
            .unwrap();
        studio.session.prepare().unwrap();
        let layer = &studio.session.job().unwrap().layers()[4];
        let first = studio.build_scene(SceneMode::Layer {
            index: 4,
            show_travel: false,
        });
        assert!(first.triangles.is_empty());
        let grid_vertices = first
            .lines
            .iter()
            .take_while(|v| v.position[2] < 0.)
            .count();
        let positions = first.lines[grid_vertices..].iter().map(|v| v.position);
        let expected = layer
            .moves
            .iter()
            .filter(|m| m.extrude)
            .flat_map(|m| [m.from, m.to])
            .map(|[x, y]| [x as f32, y as f32, layer.z as f32]);
        assert!(positions.eq(expected));
        let with_travel = studio.build_scene(SceneMode::Layer {
            index: 4,
            show_travel: true,
        });
        assert_eq!(
            with_travel.lines.len(),
            grid_vertices + 2 * layer.moves.len()
        );
    }

    #[test]
    fn orbit_and_pan_drags_update_the_camera_without_rebuilding_the_scene() {
        let ctx = ui::Context::default();
        let mut studio = Studio::new();
        let at = |x, y| ui::pos2(x, y);
        let send = |studio: &mut Studio, events| {
            let frame = ui::RawInput {
                screen_rect: Some(ui::Rect::from_min_size(
                    ui::Pos2::ZERO,
                    ui::vec2(1130., 735.),
                )),
                events,
                ..Default::default()
            };
            let _ = ctx.run(frame, |c| studio.render(c));
        };
        let click = |pos, button, pressed| ui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: ui::Modifiers::NONE,
        };
        send(&mut studio, vec![ui::Event::PointerMoved(at(300., 300.))]);
        let scene = Arc::clone(&studio.scene.as_ref().unwrap().1);
        let yaw = studio.yaw;
        send(
            &mut studio,
            vec![click(at(300., 300.), ui::PointerButton::Primary, true)],
        );
        send(&mut studio, vec![ui::Event::PointerMoved(at(323., 318.))]);
        assert_ne!(studio.yaw, yaw);
        assert!(studio.pitch > 0.65);
        send(
            &mut studio,
            vec![click(at(323., 318.), ui::PointerButton::Primary, false)],
        );
        send(
            &mut studio,
            vec![click(at(323., 318.), ui::PointerButton::Secondary, true)],
        );
        send(&mut studio, vec![ui::Event::PointerMoved(at(353., 338.))]);
        assert!(studio.pan[0].abs() > 0.1);
        assert!(Arc::ptr_eq(&scene, &studio.scene.as_ref().unwrap().1));
    }

    #[test]
    fn native_model_and_preview_enqueue_a_wgpu_draw() {
        let ctx = ui::Context::default();
        let data = || ui::RawInput {
            screen_rect: Some(ui::Rect::from_min_size(
                ui::Pos2::ZERO,
                ui::vec2(1130., 735.),
            )),
            ..Default::default()
        };
        let mut studio = Studio::new();
        let mesh = support::stock(2., false);
        let stl = fixture_stl(&mesh);
        studio.session.import(&stl).unwrap();
        studio.session.prepare().unwrap();
        for preview in [false, true] {
            studio.preview = preview;
            let output = ctx.run(data(), |c| studio.render(c));
            let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
            assert_eq!(
                primitives
                    .iter()
                    .filter(|p| matches!(p.primitive, ui::epaint::Primitive::Callback(_)))
                    .count(),
                1
            );
        }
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
        let stl = fixture_stl(&mesh);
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
