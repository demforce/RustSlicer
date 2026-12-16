use eframe::egui as ui;
use orca_rust_core::job::simulation::{Alert, Simulation};

const FRAME: f64 = 1. / 60.;
pub const DANGER: ui::Color32 = ui::Color32::from_rgb(255, 95, 92);

pub struct Player {
    pub time: f64,
    rate: f64,
    last_tick: Option<f64>,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            time: 0.,
            rate: 1.,
            last_tick: None,
        }
    }
}

impl Player {
    pub fn pause(&mut self) {
        self.last_tick = None;
    }

    pub fn seek(&mut self, time: f64, sim: &Simulation) {
        self.time = time.clamp(0., sim.duration());
        self.pause();
    }

    fn toggle(&mut self, now: f64, sim: &Simulation) {
        if self.last_tick.is_some() {
            self.pause();
        } else {
            if self.time >= sim.duration() {
                self.time = 0.;
            }
            self.last_tick = Some(now);
        }
    }

    fn tick(&mut self, now: f64, sim: &Simulation) {
        if let Some(last) = self.last_tick {
            let target = self.time + (now - last).max(0.) * self.rate;
            let next = sim.alerts().partition_point(|a| a.time <= self.time);
            if let Some(alert) = sim.alerts().get(next)
                && alert.time <= target
            {
                self.seek(alert.time, sim);
            } else if target >= sim.duration() {
                self.seek(sim.duration(), sim);
            } else {
                self.time = target;
                self.last_tick = Some(now);
            }
        }
    }

    pub fn active<'a>(&self, sim: &'a Simulation) -> Option<&'a Alert> {
        let n = sim.alerts().partition_point(|a| a.time <= self.time);
        sim.alerts()
            .get(n.checked_sub(1)?)
            .filter(|a| self.time <= sim.steps()[a.step].end)
    }

    fn track(&mut self, u: &mut ui::Ui, sim: &Simulation) {
        let (rect, response) = u.allocate_exact_size(
            ui::vec2(u.available_width(), 22.),
            ui::Sense::click_and_drag(),
        );
        let bar = rect.shrink2(ui::vec2(7., 8.));
        if (response.clicked() || response.dragged())
            && let Some(p) = response.interact_pointer_pos()
        {
            self.seek(
                f64::from((p.x - bar.left()) / bar.width()) * sim.duration(),
                sim,
            );
        }
        let x = |time| bar.left() + bar.width() * (time / sim.duration()) as f32;
        let painter = u.painter();
        painter.rect_filled(bar, 3., solidcraft_theme::Tokens::get().border);
        let cursor = x(self.time);
        painter.rect_filled(
            ui::Rect::from_min_max(bar.min, ui::pos2(cursor, bar.bottom())),
            3.,
            super::ACCENT,
        );
        let t = solidcraft_theme::Tokens::get();
        for layer in (1..sim.layer_count()).step_by(sim.layer_count().div_ceil(100)) {
            let at = x(sim.start_time(sim.layer_steps(layer).start));
            painter.vline(
                at,
                rect.top() + 2. ..=rect.bottom() - 2.,
                ui::Stroke::new(1., t.text_dim),
            );
        }
        let mut last = -1.;
        for a in sim.alerts() {
            let pos = x(a.time);
            if pos - last >= 1. {
                painter.vline(pos, rect.y_range(), ui::Stroke::new(2., DANGER));
                last = pos;
            }
        }
        painter.circle_filled(ui::pos2(cursor, bar.center().y), 6., ui::Color32::WHITE);
    }

    pub fn controls(&mut self, u: &mut ui::Ui, sim: &Simulation) {
        let now = u.input(|i| i.time);
        self.tick(now, sim);
        let key = |k| !u.ctx().egui_wants_keyboard_input() && u.input(|i| i.key_pressed(k));
        if key(ui::Key::Space) {
            self.toggle(now, sim);
        }
        if key(ui::Key::ArrowLeft) {
            self.seek(self.time - FRAME, sim);
        }
        if key(ui::Key::ArrowRight) {
            self.seek(self.time + FRAME, sim);
        }

        self.track(u, sim);
        u.horizontal_wrapped(|u| {
            let mut transport = |what: &str, label: &str| {
                let (rect, response) =
                    u.allocate_exact_size(ui::vec2(28., 24.), ui::Sense::click());
                let t = solidcraft_theme::Tokens::get();
                if response.hovered() {
                    u.painter().rect_filled(rect, t.radius_sm, t.hover);
                }
                solidcraft_ui_kit::icons::glyphs::transport_glyph(
                    u.painter(),
                    rect.center(),
                    what,
                    t.text,
                );
                response.on_hover_text(label).clicked()
            };
            if transport("first", "Inizio") {
                self.seek(0., sim);
            }
            if transport("back", "Indietro di un fotogramma") {
                self.seek(self.time - FRAME, sim);
            }
            let (action, label) = if self.last_tick.is_some() {
                ("pause", "Pausa")
            } else {
                ("play", "Riproduci")
            };
            if transport(action, label) {
                self.toggle(now, sim);
            }
            if transport("forward", "Avanti di un fotogramma") {
                self.seek(self.time + FRAME, sim);
            }
            if transport("last", "Fine") {
                self.seek(sim.duration(), sim);
            }
            u.separator();
            ui::ComboBox::from_id_salt("speed")
                .width(66.)
                .selected_text(format!("{}×", self.rate))
                .show_ui(u, |u| {
                    for speed in [0.1, 0.25, 0.5, 1., 2., 4., 8., 16., 32.] {
                        u.selectable_value(&mut self.rate, speed, format!("{speed}×"));
                    }
                });
            u.monospace(format!("{:.3} / {:.3} s", self.time, sim.duration()));
        });
        u.horizontal_wrapped(|u| {
            let mut layer = sim.steps()[sim.frame(self.time).step].layer + 1;
            u.label("Strato");
            if u.add(ui::DragValue::new(&mut layer).range(1..=sim.layer_count()))
                .changed()
            {
                self.seek(sim.start_time(sim.layer_steps(layer - 1).start), sim);
            }
            u.label(format!("/ {}", sim.layer_count()));
            let frame = sim.frame(self.time);
            let [x, y, z] = frame.position;
            let t = solidcraft_theme::Tokens::get();
            u.separator();
            for (name, value, color) in [
                ("X", format!("{x:.2}"), t.axis_x),
                ("Y", format!("{y:.2}"), t.axis_y),
                ("Z", format!("{z:.3}"), t.axis_z),
            ] {
                u.label(
                    ui::RichText::new(name)
                        .color(color.lerp_to_gamma(ui::Color32::WHITE, 0.35))
                        .font(solidcraft_ui_kit::type_face::semibold(13.)),
                );
                u.monospace(value);
            }
            u.label("mm");
            u.separator();
            let step = &sim.steps()[frame.step];
            u.label(format!("Pendenza max {:.2}°", sim.slope(step.layer)));
            u.separator();
            if step.thickness > 0. {
                u.colored_label(
                    super::ACCENT,
                    format!("Estrusione · {:.3} mm", step.thickness),
                );
            } else {
                u.label("Spostamento");
            }
        });
        if !sim.alerts().is_empty() {
            u.horizontal_wrapped(|u| {
                let alerts = sim.alerts();
                u.colored_label(DANGER, format!("Avvisi: {}", alerts.len()));
                let prev = alerts.partition_point(|a| a.time < self.time);
                let next = alerts.partition_point(|a| a.time <= self.time);
                if u.add_enabled(prev > 0, ui::Button::new("Precedente"))
                    .clicked()
                {
                    self.seek(alerts[prev - 1].time, sim);
                }
                if u.add_enabled(next < alerts.len(), ui::Button::new("Successivo"))
                    .clicked()
                {
                    self.seek(alerts[next].time, sim);
                }
                if let Some(a) = self.active(sim) {
                    u.colored_label(DANGER, &a.message);
                }
            });
        }
        if self.last_tick.is_some() {
            u.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Studio, tests::support};
    use orca_rust_core::{machine::BAMBU, mesh::Mesh};

    fn sample(collision: bool) -> Simulation {
        let s = Studio::new().session.settings();
        let base = support::stock(2., false);
        if !collision {
            return Simulation::prepare(&base, s, None).unwrap();
        }
        let mut stl = vec![0; 80];
        stl.extend((base.face_count() as u32).to_le_bytes());
        for face in base.triangles() {
            stl.extend([0; 12]);
            for &[x, y, z] in face {
                let h = if z > 0. { z - x / 8. } else { z };
                for v in [x, y, h] {
                    stl.extend((v as f32).to_le_bytes());
                }
            }
            stl.extend([0; 2]);
        }
        let mut machine = BAMBU[0];
        machine.head.nozzle_height = 0.65;
        Simulation::prepare(&Mesh::from_stl(&stl).unwrap(), s, Some(machine)).unwrap()
    }

    #[test]
    fn clock_pauses_changes_rate_and_restarts_at_end() {
        let sim = sample(false);
        let mut p = Player::default();
        p.toggle(5., &sim);
        p.tick(5.5, &sim);
        assert_eq!(p.time, 0.5);
        p.rate = 4.;
        p.tick(6., &sim);
        assert_eq!(p.time, 2.5);
        p.toggle(6., &sim);
        p.tick(10., &sim);
        assert_eq!(p.time, 2.5);
        p.toggle(11., &sim);
        p.tick(11. + sim.duration(), &sim);
        assert_eq!(p.time, sim.duration());
        assert!(p.last_tick.is_none());
        p.toggle(100., &sim);
        assert_eq!(p.time, 0.);
        p.seek(-FRAME, &sim);
        assert_eq!(p.time, 0.);
        assert!(p.last_tick.is_none());
    }

    #[test]
    fn fast_play_stops_at_first_alert_and_rewind_clears_highlight() {
        let sim = sample(true);
        let mut p = Player {
            rate: 32.,
            ..Default::default()
        };
        p.toggle(0., &sim);
        p.tick(sim.duration(), &sim);
        assert_eq!(p.time, sim.alerts()[0].time);
        assert!(p.active(&sim).is_some());
        assert!(p.last_tick.is_none());
        p.seek(p.time - FRAME, &sim);
        assert!(p.active(&sim).is_none());
        let ctx = ui::Context::default();
        crate::shell::install(&ctx);
        p.seek(sim.alerts()[0].time, &sim);
        let mut out = ctx.run_ui(ui::RawInput::default(), |ctx| {
            ui::CentralPanel::default().show(ctx, |u| p.controls(u, &sim));
        });
        out.textures_delta.clear();
        assert!(!ctx.tessellate(out.shapes, out.pixels_per_point).is_empty());
    }
}
