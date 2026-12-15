use eframe::{App, NativeOptions, egui as ui};
use orca_rust_core::{job::Settings, slice::Volume};
use orca_rust_desktop::Session;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

const ACCENT: ui::Color32 = ui::Color32::from_rgb(89, 224, 190);
const INPUT_LIMIT: u64 = 64 * 1024 * 1024;

fn main() -> eframe::Result {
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

struct Studio {
    session: Session,
    input: String,
    output: String,
    layer: usize,
    zoom: f32,
    preview: bool,
    status: Option<(String, bool)>,
    show_travel: bool,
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
        }
    }
    fn open_input(&mut self) {
        self.session.clear();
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
                u.add(ui::Slider::new(&mut self.zoom, 0.7..=12.).text("Zoom"));
            });
        });
        ui::CentralPanel::default().show(ctx, |u| self.viewport(u));
    }
}
impl Studio {
    fn viewport(&self, u: &mut ui::Ui) {
        let rect = u.available_rect_before_wrap();
        let p = u.painter_at(rect);
        p.rect_filled(rect, 4., ui::Color32::from_rgb(17, 23, 32));
        let s = self.session.settings();
        let scale = (rect.width().min(rect.height()) / 255.) * self.zoom;
        let center = rect.center();
        let project = |x: f64, y: f64, z: f64| {
            let (x, y, z) = (
                (x - s.volume.x / 2.) as f32,
                (y - s.volume.y / 2.) as f32,
                z as f32,
            );
            if self.preview {
                center + ui::vec2(x * scale, -y * scale)
            } else {
                center + ui::vec2((x - 0.44 * y) * scale, (0.32 * x + 0.65 * y - z) * scale)
            }
        };
        let grid = ui::Stroke::new(1., ui::Color32::from_rgb(45, 58, 74));
        for n in 0..=22 {
            let d = f64::from(n) * 10.;
            p.line_segment([project(d, 0., 0.), project(d, s.volume.y, 0.)], grid);
            p.line_segment([project(0., d, 0.), project(s.volume.x, d, 0.)], grid);
        }
        if self.preview
            && let Some(job) = self.session.job()
        {
            for m in &job.layers()[self.layer].moves {
                if m.extrude || self.show_travel {
                    let stroke = if m.extrude {
                        ui::Stroke::new((0.4 * scale).max(1.0), ACCENT)
                    } else {
                        grid
                    };
                    p.line_segment(
                        [
                            project(m.from[0], m.from[1], 0.),
                            project(m.to[0], m.to[1], 0.),
                        ],
                        stroke,
                    );
                }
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
