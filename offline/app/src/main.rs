mod camera;
mod placement;
mod printer;
mod scene;
mod statistics;
mod viewport;

use eframe::{App, NativeOptions, egui as ui};
use orca_rust_core::{
    job::{MoveRole, WallMode},
    profile::Profile,
};
use orca_rust_desktop::Session;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

const ACCENT: ui::Color32 = ui::Color32::from_rgb(89, 224, 190);
const LEGEND: [(MoveRole, &str); 4] = [
    (MoveRole::OuterWall, "Parete esterna"),
    (MoveRole::InnerWall, "Parete interna"),
    (MoveRole::SolidInfill, "Pieno"),
    (MoveRole::SparseInfill, "Rado"),
];

fn role_color(role: MoveRole) -> ui::Color32 {
    match role {
        MoveRole::OuterWall => ACCENT,
        MoveRole::InnerWall => ui::Color32::from_rgb(112, 170, 255),
        MoveRole::SolidInfill => ui::Color32::from_rgb(255, 190, 101),
        MoveRole::SparseInfill => ui::Color32::from_rgb(208, 154, 255),
        MoveRole::Travel => ui::Color32::from_rgb(128, 141, 160),
    }
}
const INPUT_LIMIT: u64 = 64 * 1024 * 1024;

fn main() -> eframe::Result {
    let options = NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: 24,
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
            studio.view.graphics = cc.wgpu_render_state.as_ref().map(scene::Graphics::new);
            if let Some(path) = std::env::args_os().nth(1) {
                studio.input = path.to_string_lossy().into_owned();
                studio.open_input();
            }
            Ok(Box::new(studio))
        }),
    )
}

fn grid_positions(length: f64) -> impl Iterator<Item = f64> {
    (0..(length / 10.).ceil() as u32)
        .map(|i| f64::from(i) * 10.)
        .chain([length])
}

struct Studio {
    session: Session,
    profile_path: String,
    profile_status: Option<(String, bool)>,
    input: String,
    output: String,
    layer: usize,
    view: viewport::Viewport,
    price: String,
    preview: bool,
    status: Option<(String, bool)>,
    show_travel: bool,
}
impl Studio {
    fn new() -> Self {
        Self {
            session: Session::with_profile(Profile::default(), [0., 0.]).expect("profilo A1"),
            profile_path: "profilo.json".into(),
            profile_status: None,
            input: String::new(),
            output: "modello.simulation.gcode".into(),
            layer: 0,
            view: viewport::Viewport::new(),
            price: String::new(),
            preview: false,
            status: None,
            show_travel: false,
        }
    }
    fn clear_preview(&mut self) {
        self.view.paths = None;
        self.preview = false;
        self.layer = 0;
        self.status = None;
        self.profile_status = None;
    }

    fn open_input(&mut self) {
        self.session.clear();
        self.view.model = None;
        self.view.fit = Some(true);
        self.clear_preview();
        let result = read_model(Path::new(self.input.trim()))
            .and_then(|b| self.session.import(&b))
            .and_then(|()| self.session.center_model());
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

fn width_label(moves: &[orca_rust_core::job::Move]) -> Option<String> {
    let mut widths = moves.iter().filter(|m| m.extrude).map(|m| m.width);
    let first = widths.next()?;
    let (lo, hi) = widths.fold((first, first), |(lo, hi), w| (lo.min(w), hi.max(w)));
    Some(if hi - lo < 0.0005 {
        format!("Larghezza strato: {lo:.3} mm")
    } else {
        format!("Larghezze strato: {lo:.3}–{hi:.3} mm")
    })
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
                let warning_space = if self
                    .session
                    .job()
                    .is_some_and(|job| !job.warnings().is_empty())
                {
                    42.
                } else {
                    0.
                };
                ui::ScrollArea::vertical()
                    .id_salt(self.preview)
                    .max_height(u.available_height() - 48. - warning_space)
                    .auto_shrink([false, false])
                    .show(u, |u| self.settings_panel(u));
                if let Some(job) = self.session.job() {
                    for warning in job.warnings() {
                        u.add_space(5.);
                        u.colored_label(ui::Color32::from_rgb(255, 190, 101), warning);
                    }
                }
                if let Some(message) = self.session.placement_error() {
                    u.separator();
                    u.colored_label(ui::Color32::LIGHT_RED, message);
                } else if let Some((message, error)) = &self.status {
                    u.separator();
                    u.colored_label(
                        if *error {
                            ui::Color32::LIGHT_RED
                        } else {
                            ACCENT
                        },
                        message,
                    );
                }
            });
        ui::TopBottomPanel::bottom("layer").show(ctx, |u| {
            if self.preview {
                u.horizontal_wrapped(|u| {
                    for (role, label) in LEGEND {
                        u.colored_label(role_color(role), label);
                    }
                });
            }
            if self.preview
                && let Some(job) = self.session.job()
            {
                u.horizontal_wrapped(|u| {
                    let mut selected = self.layer + 1;
                    u.add(ui::Slider::new(&mut selected, 1..=job.layers().len()).text("Strato"));
                    self.layer = selected - 1;
                    u.label(format!(
                        "/ {} · Z {:.2} mm",
                        job.layers().len(),
                        job.layers()[self.layer].z
                    ));
                    u.checkbox(&mut self.view.isolate, "Isola strato");
                    u.checkbox(&mut self.show_travel, "Spostamenti");
                });
            } else {
                u.label("Vista modello");
            }
        });
        ui::CentralPanel::default().show(ctx, |u| self.viewport(u));
    }
}
impl Studio {
    fn settings_panel(&mut self, u: &mut ui::Ui) {
        if self.preview {
            self.statistics(u);
            u.separator();
            self.export_controls(u);
            return;
        }
        self.printer_controls(u);
        u.separator();
        u.heading("Modello");
        u.label("Importa STL o trascinalo sul piatto");
        u.text_edit_singleline(&mut self.input);
        if u.button("Apri STL").clicked() {
            self.open_input();
        }
        if let Some(mesh) = self.session.mesh() {
            u.small(format!("{} triangoli", mesh.face_count()));
        }
        u.separator();
        self.placement_controls(u);
        u.separator();
        self.process_controls(u);
        if u.add_enabled(
            self.session.mesh().is_some() && self.session.placement_error().is_none(),
            ui::Button::new("Affetta modello"),
        )
        .clicked()
        {
            self.clear_preview();
            let result = self.session.prepare();
            if let Some(job) = self.session.job() {
                self.layer = job.layers().len() - 1;
                self.view.isolate = false;
                self.view.fit = Some(true);
            }
            self.preview = result.is_ok();
            self.status = Some(match result {
                Ok(()) => ("Anteprima pronta.".into(), false),
                Err(e) => (e, true),
            });
        }
    }

    fn export_controls(&mut self, u: &mut ui::Ui) {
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
        if self.session.wall_mode() == WallMode::Variable
            && let Some(job) = self.session.job()
        {
            let moves = &job.layers()[self.layer].moves;
            if let Some(label) = width_label(moves) {
                u.small(label);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orca_rust_core::slice::Volume;
    pub(crate) mod support {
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
        studio
            .session
            .import(&as_stl(support::stock(2., true)))
            .unwrap();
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

    fn as_stl(mesh: orca_rust_core::mesh::Mesh) -> Vec<u8> {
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
    fn zoom_keeps_offset_model_visible_and_respects_line_width() {
        let ctx = ui::Context::default();
        let mut studio = Studio::new();
        studio
            .session
            .import(&as_stl(support::stock(2., true)))
            .unwrap();
        let mut settings = studio.session.settings();
        settings.position = [10., 10.];
        settings.width = 0.8;
        studio.session.set_settings(settings);
        studio.session.prepare().unwrap();
        studio.view.fit = Some(true);
        for preview in [true, false] {
            studio.preview = preview;
            let frame = || ui::RawInput {
                screen_rect: Some(ui::Rect::from_min_size(
                    ui::Pos2::ZERO,
                    ui::vec2(740., 480.),
                )),
                ..Default::default()
            };
            // egui sizes the bottom panel from the previous frame.
            let _ = ctx.run(frame(), |c| studio.render(c));
            let output = ctx.run(frame(), |c| studio.render(c));
            let m = studio.session.mesh().unwrap();
            let rect = ui::Rect::from_min_size(ui::Pos2::ZERO, ui::vec2(460., 310.));
            let mut camera = studio.view.camera;
            camera.fit(rect, settings.volume, Some((m, settings.position)));
            let projection = camera.frame(rect, settings.volume);
            for &[x, y, z] in m.triangles().iter().flatten() {
                assert!(rect.contains(projection.project([x + 10., y + 10., z])));
            }
            let instances = scene::extrusion_instances(studio.session.job().unwrap(), 0);
            assert!(instances.iter().all(|v| v[1][2] == 0.8));
            let zoom_visible = output.shapes.iter().any(|clip| {
                matches!(&clip.shape,ui::Shape::Text(t) if t.galley.text()=="Zoom" &&
                    clip.clip_rect.contains_rect(t.galley.rect.translate(t.pos.to_vec2())))
            });
            assert!(zoom_visible);
        }
    }

    #[test]
    fn thin_wall_preview_uses_actual_width_and_switching_mode_clears_the_job() {
        let mut studio = Studio::new();
        studio
            .session
            .import(&as_stl(support::stock_inner(2., Some(0.3))))
            .unwrap();
        assert!(studio.session.prepare().is_err());
        studio.session.set_wall_mode(WallMode::Variable);
        studio.session.prepare().unwrap();
        studio.preview = true;
        studio.view.fit = Some(true);
        let ctx = ui::Context::default();
        let data = ui::RawInput {
            screen_rect: Some(ui::Rect::from_min_size(
                ui::Pos2::ZERO,
                ui::vec2(1130., 735.),
            )),
            ..Default::default()
        };
        let _ = ctx.run(data, |c| studio.render(c));
        let instances = scene::extrusion_instances(studio.session.job().unwrap(), 0);
        assert_eq!(instances.len(), 4);
        for [xy, dims, _] in instances {
            assert!((dims[2] - 0.3).abs() < 1e-5);
            assert!(((xy[0] - xy[2]).hypot(xy[1] - xy[3]) - 7.7).abs() < 1e-5);
        }
        studio.session.set_wall_mode(WallMode::Fixed);
        assert!(studio.session.job().is_none());
        assert!(studio.session.prepare().is_err());
        assert!(studio.session.job().is_none());
    }

    #[test]
    fn navigation_and_price_preserve_export_but_dragging_the_model_invalidates_it() {
        let ctx = ui::Context::default();
        let mut studio = Studio::new();
        studio
            .session
            .import(&as_stl(support::stock(2., false)))
            .unwrap();
        studio.session.center_model().unwrap();
        studio.session.prepare().unwrap();
        studio.preview = true;
        studio.view.fit = Some(true);
        let code = studio.session.job().unwrap().simulation_gcode();
        let pos = studio.session.settings().position;
        let render = |s: &mut Studio, events: Vec<ui::Event>| {
            ctx.run(
                ui::RawInput {
                    screen_rect: Some(ui::Rect::from_min_size(
                        ui::Pos2::ZERO,
                        ui::vec2(1130., 735.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| s.render(ctx),
            )
        };
        let _ = render(&mut studio, vec![]);
        studio.price = "24,90".into();
        let screen = render(&mut studio, vec![]);
        assert!(
            screen.shapes.iter().any(
                |s| matches!(&s.shape,ui::Shape::Text(t) if t.galley.text()=="Costo materiale")
            )
        );
        let center = ui::pos2(430., 375.);
        let drag = |s: &mut Studio| {
            let button = |pos, pressed| ui::Event::PointerButton {
                pos,
                button: ui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let end = center + ui::vec2(41., 12.);
            let _ = render(
                s,
                vec![ui::Event::PointerMoved(center), button(center, true)],
            );
            let _ = render(s, vec![ui::Event::PointerMoved(end)]);
            let _ = render(s, vec![button(end, false)]);
        };
        let yaw = studio.view.camera.yaw;
        drag(&mut studio);
        assert_ne!(studio.view.camera.yaw, yaw);
        assert_eq!(studio.session.settings().position, pos);
        assert_eq!(studio.session.job().unwrap().simulation_gcode(), code);
        studio.preview = false;
        let _ = render(&mut studio, vec![]);
        drag(&mut studio);
        assert_ne!(studio.session.settings().position, pos);
        assert!(studio.session.job().is_none());
    }

    #[test]
    fn plate_fits_in_both_views_and_grid_ends_at_the_actual_edges() {
        let studio = Studio::new();
        assert_eq!(studio.session.profile(), &Profile::default());
        let v = studio.session.settings().volume;
        let size = ui::vec2(460., 370.);
        for vol in [
            v,
            Volume {
                x: 175.,
                y: 355.,
                z: 100.,
            },
        ] {
            let rect = ui::Rect::from_min_size(ui::Pos2::ZERO, size);
            for view in [
                camera::View::Iso,
                camera::View::Top,
                camera::View::Side,
                camera::View::Front,
            ] {
                let mut camera = camera::Camera::default();
                camera.preset(view);
                camera.fit(rect, vol, None);
                let frame = camera.frame(rect, vol);
                for x in [0., vol.x] {
                    for y in [0., vol.y] {
                        assert!(rect.contains(frame.project([x, y, 0.])));
                    }
                }
            }
        }
        assert_eq!(grid_positions(256.).last(), Some(256.));
        assert_eq!(grid_positions(220.).count(), 23);
        assert_eq!(
            grid_positions(23.5).collect::<Vec<_>>(),
            [0., 10., 20., 23.5]
        );
    }
}
