use super::{ACCENT, Studio, gpu, ui};
use orca_rust_core::job::Role;
use ui::{Color32 as Color, Vec2};

#[derive(Clone, Copy, PartialEq, Default)]
enum Mode {
    #[default]
    Role,
    Speed,
    Flow,
    Width,
}
pub struct View {
    pub playing: bool,
    pub cursor: Option<(usize, f64)>,
    pub center: [f32; 2],
    pub z: f32,
    pub pan: Vec2,
    yaw: f32,
    pitch: f32,
    mode: Mode,
    rate: f64,
}
impl View {
    pub fn a1() -> Self {
        Self {
            center: [128., 128.],
            ..Self::default()
        }
    }
}
impl Default for View {
    fn default() -> Self {
        Self {
            playing: false,
            cursor: None,
            center: [110.; 2],
            z: 0.,
            pan: Vec2::ZERO,
            yaw: -0.55,
            pitch: 0.72,
            mode: Mode::Role,
            rate: 4.,
        }
    }
}
fn color(role: Role) -> Color {
    match role {
        Role::Foot => Color::from_rgb(125, 170, 80),
        Role::Support => Color::from_rgb(80, 191, 255),
        Role::Interface => Color::from_rgb(255, 131, 64),
        Role::Travel => Color::from_rgb(128, 142, 163),
        Role::Outer => ACCENT,
        Role::Inner => Color::from_rgb(39, 155, 205),
        Role::Thin => Color::from_rgb(216, 130, 248),
        Role::Infill => Color::from_rgb(255, 172, 78),
        Role::Bottom => Color::from_rgb(91, 124, 255),
        Role::Top => Color::from_rgb(242, 211, 97),
        Role::Bridge => Color::from_rgb(255, 95, 156),
        Role::Overhang => Color::from_rgb(244, 86, 66),
    }
}
fn ramp(t: f64) -> Color {
    let t = t.clamp(0., 1.);
    Color::from_rgb(
        (40. + 215. * t) as u8,
        (117. + 100. * (t * std::f64::consts::PI).sin()) as u8,
        (240. - 182. * t) as u8,
    )
}
impl Studio {
    pub fn timeline(&mut self, u: &mut ui::Ui) {
        u.horizontal_wrapped(|u| {
            if u.button("Piatto").clicked() {
                self.view = View::default();
                let vol = self.session.settings().volume;
                self.view.center = [vol.x as f32 / 2., vol.y as f32 / 2.];
                self.zoom = 160. / vol.x.max(vol.y) as f32;
            }
            if u.button("Modello").clicked() {
                self.fit();
            }
            u.add(
                ui::Slider::new(&mut self.zoom, 0.3..=100.)
                    .logarithmic(true)
                    .text("Zoom"),
            );
            if !self.preview {
                u.small("Trascina per ruotare   ·   Tasto destro per spostare");
            } else if self.session.job().is_some() {
                for (mode, label) in [
                    (Mode::Role, "Tipo"),
                    (Mode::Width, "Larghezza"),
                    (Mode::Speed, "Velocità"),
                    (Mode::Flow, "Flusso"),
                ] {
                    u.selectable_value(&mut self.view.mode, mode, label);
                }
                u.checkbox(&mut self.show_travel, "Spostamenti");
            }
        });
        if self.preview
            && let Some(job) = self.session.job()
        {
            let v = &mut self.view;
            u.horizontal_wrapped(|u| {
                if u.button(if v.playing { "Pausa" } else { "Riproduci" })
                    .clicked()
                {
                    v.playing = !v.playing;
                    v.cursor.get_or_insert((0, 0.));
                }
                if u.button("Ferma").clicked() {
                    v.playing = false;
                    v.cursor = None;
                }
                u.add(
                    ui::DragValue::new(&mut v.rate)
                        .range(0.25..=100.)
                        .suffix("×"),
                );
                let mut n = self.layer + 1;
                if u.add(
                    ui::Slider::new(&mut n, 1..=job.layers().len())
                        .text(format!("di {} strati", job.layers().len())),
                )
                .changed()
                {
                    self.layer = n - 1;
                    v.playing = false;
                    v.cursor = None;
                }
                let layer = &job.layers()[self.layer];
                u.label(format!("Z {:.3} mm", layer.z));
                if layer.omitted > 0 {
                    let omissions = if layer.omitted == 1 {
                        "1 omissione".into()
                    } else {
                        format!("{} omissioni", layer.omitted)
                    };
                    u.colored_label(Color::LIGHT_RED, omissions);
                }
            });
            if v.playing {
                let mut dt = u.input(|i| i.stable_dt) as f64 * v.rate;
                let (mut index, mut progress) = v.cursor.unwrap_or_default();
                while dt > 0. {
                    let moves = &job.layers()[self.layer].moves;
                    if index == moves.len() {
                        if self.layer + 1 == job.layers().len() {
                            v.playing = false;
                            v.cursor = None;
                            break;
                        }
                        self.layer += 1;
                        index = 0;
                        progress = 0.;
                        continue;
                    }
                    let m = &moves[index];
                    let duration = m.length() / job.speed(self.layer, m);
                    let left = (1. - progress) * duration;
                    if left <= dt {
                        dt -= left;
                        index += 1;
                        progress = 0.;
                    } else {
                        progress += dt / duration;
                        dt = 0.;
                    }
                    v.cursor = Some((index, progress));
                }
                u.ctx().request_repaint();
            }
        }
        u.add_space(4.);
    }

    pub fn viewport(&mut self, u: &mut ui::Ui) {
        let rect = u.available_rect_before_wrap();
        let response = u.allocate_rect(rect, ui::Sense::click_and_drag());
        let v = &mut self.view;
        let delta = response.drag_delta();
        if response.dragged_by(ui::PointerButton::Secondary) || (response.dragged() && self.preview)
        {
            v.pan += delta;
        } else if response.dragged() {
            v.yaw += delta.x * 0.01;
            v.pitch = (v.pitch + delta.y * 0.01).clamp(0.06, 1.57);
        }
        if response.hovered() {
            self.zoom =
                (self.zoom * (u.input(|i| i.smooth_scroll_delta.y) * 0.004).exp()).clamp(0.3, 100.);
        }
        let p = u.painter_at(rect);
        let bg = if self.dark {
            Color::from_rgb(16, 23, 32)
        } else {
            Color::from_rgb(228, 236, 242)
        };
        p.rect_filled(rect, 6., bg);
        let scale = rect.width().min(rect.height()) / 255. * self.zoom;
        let center = rect.center() + v.pan;
        let (sy, cy) = v.yaw.sin_cos();
        let (sp, cp) = v.pitch.sin_cos();
        let project = |[x, y]: [f64; 2]| {
            let (x, y) = (x as f32 - v.center[0], y as f32 - v.center[1]);
            let xy = if self.preview {
                ui::vec2(x, -y)
            } else {
                ui::vec2(x * cy - y * sy, -(x * sy + y * cy) * sp + v.z * cp)
            };
            center + xy * scale
        };
        let s = self.session.settings();
        let (x, y) = (s.volume.x, s.volume.y);
        let plate = vec![[0., 0.], [x, 0.], [x, y], [0., y]]
            .into_iter()
            .map(project)
            .collect();
        let grid = if self.dark {
            Color::from_rgb(53, 67, 81)
        } else {
            Color::from_rgb(192, 205, 216)
        };
        let base = if self.dark {
            Color::from_rgb(30, 40, 52)
        } else {
            Color::from_rgb(248, 250, 253)
        };
        p.add(ui::Shape::convex_polygon(
            plate,
            base,
            ui::Stroke::new(1.5, grid),
        ));
        for i in 1..(x.max(y) / 10.).ceil() as usize {
            let d = i as f64 * 10.;
            let stroke = ui::Stroke::new(if i % 5 == 0 { 1.3 } else { 0.6 }, grid);
            if d < x {
                p.line_segment([project([d, 0.]), project([d, y])], stroke);
            }
            if d < y {
                p.line_segment([project([0., d]), project([x, d])], stroke);
            }
        }
        if self.preview
            && let Some(job) = self.session.job()
        {
            let layer = &job.layers()[self.layer];
            let (stop, fraction) = v.cursor.unwrap_or((layer.moves.len(), 1.));
            let max = match v.mode {
                Mode::Width => s.width * 1.5,
                Mode::Speed => job.profile().process.speed,
                Mode::Flow => job.profile().filament.max_flow,
                _ => 1.,
            };
            if let Some(pt) = response.hover_pos() {
                p.text(
                    rect.right_bottom() - ui::vec2(10., 10.),
                    ui::Align2::RIGHT_BOTTOM,
                    format!(
                        "X {:.2}   Y {:.2} mm",
                        v.center[0] + (pt.x - center.x) / scale,
                        v.center[1] - (pt.y - center.y) / scale
                    ),
                    ui::FontId::monospace(13.),
                    u.visuals().text_color(),
                );
            }
            let mut tip = None;
            let selected: Vec<_> = self
                .editor
                .scene
                .items
                .iter()
                .filter(|o| self.editor.selected.contains(&o.id))
                .map(|o| o.bounds())
                .collect();
            for index in self.layer.saturating_sub(self.editor.range)..=self.layer {
                let last = if index == self.layer {
                    stop
                } else {
                    job.layers()[index].moves.len()
                };
                for (j, m) in job.layers()[index].moves.iter().enumerate().take(last + 1) {
                    if self.editor.role.is_some_and(|r| m.role != r)
                        || (self.editor.only_selection
                            && !selected.iter().any(|[lo, hi]| {
                                (0..2).all(|k| {
                                    (lo[k] - 0.001..=hi[k] + 0.001)
                                        .contains(&(m.to[k] - s.position[k]))
                                })
                            }))
                    {
                        continue;
                    }

                    let a = project(m.from);
                    let mut b = project(m.to);
                    if j == last {
                        b = a.lerp(b, fraction as f32);
                        tip = Some(b);
                    }
                    if !m.extrude && !self.show_travel {
                        continue;
                    }
                    let stroke = (m.width as f32 * scale).max(1.);
                    if !rect.expand(stroke).intersects(ui::Rect::from_two_pos(a, b)) {
                        continue;
                    }
                    let c = match v.mode {
                        Mode::Width if m.extrude => ramp(m.width / max),
                        Mode::Speed if m.extrude => ramp(job.speed(index, m) / max),
                        Mode::Flow if m.extrude => ramp(job.flow(index, m) / max),
                        _ => color(m.role),
                    };
                    p.line_segment(
                        [a, b],
                        ui::Stroke::new(
                            stroke,
                            if index == self.layer {
                                c
                            } else {
                                c.gamma_multiply(0.25)
                            },
                        ),
                    );
                }
            }
            let warning = Color::from_rgb(255, 88, 98);
            for &[lo, hi] in &layer.omitted_bounds {
                let area = ui::Rect::from_two_pos(project(lo), project(hi));
                let r = 6. + area.size().length() * 0.5;
                p.circle_stroke(area.center(), r, ui::Stroke::new(2., warning));
                if response
                    .hover_pos()
                    .is_some_and(|p| p.distance(area.center()) <= r)
                {
                    response.clone().on_hover_text_at_pointer(format!(
                        "Isola omessa\nX {:.3}–{:.3} mm · Y {:.3}–{:.3} mm\nDimensioni {:.5} × {:.5} mm",
                        lo[0], hi[0], lo[1], hi[1], hi[0]-lo[0], hi[1]-lo[1]
                    ));
                }
            }
            if let Some(point) = tip {
                p.circle(point, 5., Color::WHITE, ui::Stroke::new(2., Color::BLACK));
            }
            let start = rect.min + ui::vec2(12., 12.);
            let mut legend = Vec::new();
            if v.mode == Mode::Role {
                for role in [
                    Role::Outer,
                    Role::Inner,
                    Role::Thin,
                    Role::Bottom,
                    Role::Top,
                    Role::Infill,
                    Role::Bridge,
                    Role::Overhang,
                    Role::Foot,
                    Role::Support,
                    Role::Interface,
                ] {
                    if layer.moves.iter().any(|m| m.role == role) {
                        legend.push((role.label().to_string(), color(role)));
                    }
                }
            } else {
                for i in 0..=4 {
                    let t = i as f64 / 4.;
                    legend.push((
                        format!(
                            "{:.2} {}",
                            max * t,
                            if v.mode == Mode::Width {
                                "mm"
                            } else if v.mode == Mode::Speed {
                                "mm/s"
                            } else {
                                "mm³/s"
                            }
                        ),
                        ramp(t),
                    ));
                }
            }
            if layer.omitted > 0 {
                legend.push(("Isola omessa".to_string(), warning));
            }
            p.rect_filled(
                ui::Rect::from_min_size(start, ui::vec2(162., 12. + legend.len() as f32 * 19.)),
                5.,
                Color::from_black_alpha(192),
            );
            for (j, (name, c)) in legend.into_iter().enumerate() {
                let at = start + ui::vec2(12., 15. + j as f32 * 19.);
                p.circle_filled(at, 4., c);
                p.text(
                    at + ui::vec2(11., 0.),
                    ui::Align2::LEFT_CENTER,
                    name,
                    ui::FontId::proportional(12.),
                    Color::WHITE,
                );
            }
        } else if let Some(mesh) = self.session.shared_mesh() {
            let zmin = mesh.bounds()[0][2] as f32;
            let (x, y) = (2. / rect.width(), 2. / rect.height());
            let model = gpu::Model {
                mesh,
                camera: [
                    s.position[0] as f32 - v.center[0],
                    s.position[1] as f32 - v.center[1],
                    -zmin - v.z,
                    0.,
                    cy,
                    sy,
                    sp,
                    cp,
                    scale * x,
                    scale * y,
                    v.pan.x * x,
                    -v.pan.y * y,
                ],
            };
            p.add(eframe::egui_wgpu::Callback::new_paint_callback(rect, model));
            for item in &self.editor.scene.items {
                let [a, b] = item.bounds();
                let label = project([
                    (a[0] + b[0]) * 0.5 + s.position[0],
                    (a[1] + b[1]) * 0.5 + s.position[1],
                ]) - ui::vec2(0., (b[2] as f32 - zmin) * scale * cp);
                if self.editor.scene.items.len() > 1 {
                    let hit = ui::Rect::from_center_size(label, ui::vec2(34., 22.));
                    if u.interact(hit, u.id().with(item.id), ui::Sense::click())
                        .clicked()
                    {
                        if !u.input(|i| i.modifiers.shift) {
                            self.editor.selected.clear();
                        }
                        self.editor.selected.insert(item.id);
                    }
                    p.rect_filled(
                        hit,
                        5.,
                        if self.editor.selected.contains(&item.id) {
                            Color::from_rgb(255, 209, 102)
                        } else {
                            Color::WHITE
                        },
                    );
                    p.text(
                        label,
                        ui::Align2::CENTER_CENTER,
                        item.id,
                        ui::FontId::proportional(13.),
                        Color::BLACK,
                    );
                }
            }
        } else {
            p.text(
                center,
                ui::Align2::CENTER_CENTER,
                "Trascina un modello STL sul piatto",
                ui::FontId::proportional(19.),
                u.visuals().text_color(),
            );
        }
    }
}
