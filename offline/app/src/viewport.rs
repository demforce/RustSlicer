use super::{
    ACCENT, Studio,
    camera::{Camera, Frame, View, model_center},
    grid_positions,
    scene::{Geometry, Graphics, Style},
    ui,
};
use std::sync::Arc;
use ui::PointerButton;

#[derive(Default)]
pub struct Viewport {
    pub graphics: Option<Arc<Graphics>>,
    pub model: Option<Geometry>,
    pub paths: Option<Geometry>,
    pub camera: Camera,
    pub isolate: bool,
    pub fit: Option<bool>,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
enum Drag {
    Pan,
    Orbit,
    Model,
}

impl Viewport {
    pub fn new() -> Self {
        Self {
            fit: Some(false),
            ..Self::default()
        }
    }
}

impl Studio {
    fn navigation(&mut self, u: &mut ui::Ui) {
        let v = &mut self.view;
        let shortcut = |key| !u.ctx().wants_keyboard_input() && u.input(|i| i.key_pressed(key));
        let fit = shortcut(ui::Key::F);
        let reset = shortcut(ui::Key::Home);
        u.horizontal_wrapped(|u| {
            for (name, preset) in [
                ("Iso", View::Iso),
                ("Alto", View::Top),
                ("Fronte", View::Front),
                ("Lato", View::Side),
            ] {
                if u.button(name).clicked() {
                    v.camera.preset(preset);
                    v.fit = Some(true);
                }
            }
            u.separator();
            if u.button("Inquadra")
                .on_hover_text("Inquadra il modello (F)")
                .clicked()
                || fit
            {
                v.fit = Some(true);
            }
            if u.button("Piatto")
                .on_hover_text("Ripristina vista (Home)")
                .clicked()
                || reset
            {
                v.camera = Camera::default();
                v.fit = Some(false);
            }
            u.label("Zoom");
            u.add(
                ui::DragValue::new(&mut v.camera.zoom)
                    .speed(0.05)
                    .range(0.000001..=1e6)
                    .suffix("×"),
            );
        });
    }

    fn interact(&mut self, response: &ui::Response) {
        let mut settings = self.session.settings();
        let frame = self.view.camera.frame(response.rect, settings.volume);
        if response.drag_started() {
            let (shift, origin) = response
                .ctx
                .input(|i| (i.modifiers.shift, i.pointer.press_origin()));
            self.view.drag = Some(
                if response.drag_started_by(PointerButton::Middle)
                    || shift && response.drag_started_by(PointerButton::Primary)
                {
                    Drag::Pan
                } else if response.drag_started_by(PointerButton::Primary)
                    && !self.preview
                    && let (Some(m), Some(start)) = (self.session.mesh(), origin)
                    && frame.hit(m, settings.position, start)
                {
                    Drag::Model
                } else {
                    Drag::Orbit
                },
            );
        }
        if response.dragged() {
            // The first frame can include pointer motion before the press.
            let delta = if response.drag_started() {
                response.total_drag_delta().unwrap_or_default()
            } else {
                response.drag_delta()
            };
            match self.view.drag {
                Some(Drag::Pan) => self.view.camera.pan(delta, frame.scale),
                Some(Drag::Orbit) => self.view.camera.orbit(delta),
                Some(Drag::Model) => {
                    let shift = frame.plate_delta(delta);
                    if shift != [0.; 2] {
                        for (v, d) in settings.position.iter_mut().zip(shift) {
                            *v += d;
                        }
                        self.session.set_settings(settings);
                        self.clear_preview();
                    }
                }
                None => {}
            }
        }
        if response.drag_stopped() {
            self.view.drag = None;
        }
        if response.hovered() {
            let scroll = response.ctx.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0. {
                let camera = &mut self.view.camera;
                camera.zoom =
                    (camera.zoom * (f64::from(scroll) * 0.004).exp()).clamp(0.000001, 1e6);
                if let Some(cursor) = response.hover_pos() {
                    let scale = camera.frame(response.rect, settings.volume).scale;
                    camera.pan(
                        (cursor - response.rect.center()) * ((frame.scale / scale - 1.) as f32),
                        frame.scale,
                    );
                }
            }
        }
    }

    pub(super) fn viewport(&mut self, u: &mut ui::Ui) {
        self.navigation(u);
        let rect = u.available_rect_before_wrap();
        if rect.width() < 2. || rect.height() < 2. {
            return;
        }
        let response = u.allocate_rect(rect, ui::Sense::drag());
        let s = self.session.settings();
        if let Some(fit) = self.view.fit.take() {
            let model = self.session.mesh().filter(|_| fit).map(|m| (m, s.position));
            self.view.camera.fit(rect, s.volume, model);
        }
        self.interact(&response);
        let s = self.session.settings();
        let frame = self.view.camera.frame(rect, s.volume);
        let p = u.painter_at(rect);
        p.rect_filled(rect, 4., ui::Color32::from_rgb(17, 23, 32));
        plate(&p, &frame, s.volume);
        if let Some(m) = self.session.mesh() {
            let job = self.session.job().filter(|_| self.preview);
            let center = model_center(m, s.position);
            let span = m.bounds().size().into_iter().sum::<f64>()
                + crate::camera::sub(center, frame.target)
                    .into_iter()
                    .map(f64::abs)
                    .sum::<f64>();
            let style = Style {
                origin: if job.is_some() { [0.; 3] } else { center },
                color: if self.session.placement_error().is_some() {
                    ui::Color32::LIGHT_RED
                } else {
                    ACCENT
                },
                depth_span: 4. * span.max(1000.),
                layer: self.layer,
                isolate: self.view.isolate,
                travel: self.show_travel,
            };
            if let Some(g) = &self.view.graphics {
                let slot = if job.is_some() {
                    &mut self.view.paths
                } else {
                    &mut self.view.model
                };
                slot.get_or_insert_with(|| Geometry::upload(g, m, job))
                    .paint(g, &p, &frame, style);
            }
        } else {
            p.text(
                rect.center(),
                ui::Align2::CENTER_CENTER,
                "Trascina un modello STL sul piatto",
                ui::FontId::proportional(17.),
                ACCENT,
            );
        }
        let hint = if self.preview {
            "Trascina per ruotare  ·  Maiusc per spostare la vista"
        } else {
            "Trascina il modello  ·  Tasto destro per ruotare  ·  Maiusc per spostare la vista"
        };
        if rect.width() > 520. {
            p.text(
                rect.left_bottom() + ui::vec2(12., -10.),
                ui::Align2::LEFT_BOTTOM,
                hint,
                ui::FontId::proportional(12.),
                ui::Color32::from_gray(175),
            );
        }
    }
}

fn plate(p: &ui::Painter, f: &Frame, v: orca_rust_core::slice::Volume) {
    let point = |x, y| f.project([x, y, 0.]);
    let grid = ui::Stroke::new(1., ui::Color32::from_rgb(45, 58, 74));
    let edge = ui::Stroke::new(1.5, ui::Color32::from_rgb(97, 130, 157));
    for x in grid_positions(v.x) {
        let border = x == 0. || x == v.x;
        if border || f.axes[2][2] > 0.01 {
            p.line_segment(
                [point(x, 0.), point(x, v.y)],
                if border { edge } else { grid },
            );
        }
    }
    for y in grid_positions(v.y) {
        let border = y == 0. || y == v.y;
        if border || f.axes[2][2] > 0.01 {
            p.line_segment(
                [point(0., y), point(v.x, y)],
                if border { edge } else { grid },
            );
        }
    }
}
