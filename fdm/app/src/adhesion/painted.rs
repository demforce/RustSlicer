use eframe::egui as ui;
use orca_rust_core::{
    mesh::{BrimPoint, Pose},
    slice::{Point2, brim_contours},
};
use orca_rust_desktop::Session;

pub struct Editor {
    cache: Option<(Pose, f64)>,
    rings: Vec<Vec<Point2>>,
    radius: f64,
    selected: usize,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            cache: None,
            rings: vec![],
            radius: 3.,
            selected: 0,
        }
    }
}

fn nearest(rings: &[Vec<Point2>], [x, y]: Point2) -> Option<Point2> {
    let distance = |q: &Point2| (q[0] - x).hypot(q[1] - y);
    rings
        .iter()
        .flat_map(|ring| ring.windows(2))
        .map(|edge| {
            let [a, b] = edge[0];
            let (u, v) = (edge[1][0] - a, edge[1][1] - b);
            let t = (((x - a) * u + (y - b) * v) / (u * u + v * v).max(f64::EPSILON)).clamp(0., 1.);
            [a + u * t, b + v * t]
        })
        .min_by(|p, q| distance(p).total_cmp(&distance(q)))
}

impl Editor {
    pub(super) fn controls(
        &mut self,
        u: &mut ui::Ui,
        session: &mut Session,
    ) -> Result<bool, String> {
        let Some(mesh) = session.mesh() else {
            u.small("Apri un modello per aggiungere dischi.");
            return Ok(false);
        };
        let key = (session.pose(), session.first_object_height());
        if self.cache != Some(key) {
            self.rings = brim_contours(mesh, key.1)?;
            self.cache = Some(key);
        }
        let base = mesh.base();
        let mut points = mesh.brim_points().to_vec();
        let mut bounds = ui::Rect::NOTHING;
        for &[x, y] in self.rings.iter().flatten() {
            bounds.extend_with(ui::pos2(x as f32, -(y as f32)));
        }
        if bounds.is_positive() {
            u.small("Sezione grezza del primo strato. Clic per aggiungere sul bordo più vicino, clic destro per rimuovere.");
            u.horizontal(|u| {
                u.label("Raggio nuovo disco");
                u.add(
                    ui::DragValue::new(&mut self.radius)
                        .range(0.1..=100.)
                        .speed(0.05)
                        .suffix(" mm"),
                );
            });
            let side = u.available_width().clamp(100., 300.);
            let (rect, response) = u.allocate_exact_size(ui::Vec2::splat(side), ui::Sense::click());
            let painter = u.painter_at(rect);
            painter.rect_filled(rect, 4., u.visuals().extreme_bg_color);
            let scale = side * 0.68 / bounds.width().max(bounds.height());
            let screen = |x: f64, y: f64| {
                rect.center() + (ui::pos2(x as f32, -(y as f32)) - bounds.center()) * scale
            };
            for ring in &self.rings {
                painter.add(ui::Shape::line(
                    ring.iter().map(|&[x, y]| screen(x, y)).collect(),
                    ui::Stroke::new(1.5, u.visuals().text_color()),
                ));
            }
            let mut hit = None;
            for (i, p) in points.iter().enumerate() {
                let [x, y, z] = p.position;
                let center = screen(x, y);
                let color = if z > base + 1e-6 {
                    ui::Color32::GRAY
                } else if i == self.selected {
                    ui::Color32::from_rgb(234, 146, 40)
                } else {
                    ui::Color32::from_rgb(40, 159, 197)
                };
                painter.circle(
                    center,
                    p.radius as f32 * scale,
                    color.gamma_multiply(0.16),
                    ui::Stroke::new(1.5, color),
                );
                painter.circle_filled(center, 3.5, color);
                if response
                    .interact_pointer_pos()
                    .is_some_and(|pos| pos.distance(center) < 8.)
                {
                    hit = Some(i);
                }
            }
            if let Some(i) = hit {
                if response.secondary_clicked() {
                    points.remove(i);
                } else if response.clicked() {
                    self.selected = i;
                }
            } else if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
            {
                let v = bounds.center() + (pos - rect.center()) / scale;
                if let Some([x, y]) = nearest(&self.rings, [f64::from(v.x), -f64::from(v.y)]) {
                    self.selected = points.len();
                    points.push(BrimPoint {
                        position: [x, y, base],
                        radius: self.radius,
                    });
                }
            }
        } else {
            u.small("Nessun contorno sul primo strato.");
        }
        if !points.is_empty() {
            self.selected = self.selected.min(points.len() - 1);
            let mut remove = false;
            u.horizontal(|u| {
                if u.add_enabled(self.selected > 0, ui::Button::new("◀"))
                    .clicked()
                {
                    self.selected -= 1;
                }
                u.label(format!("Disco {} di {}", self.selected + 1, points.len()));
                if u.add_enabled(self.selected + 1 < points.len(), ui::Button::new("▶"))
                    .clicked()
                {
                    self.selected += 1;
                }
                remove = u.button("Rimuovi").clicked();
            });
            let p = &mut points[self.selected];
            u.horizontal_wrapped(|u| {
                for (i, name) in ["X", "Y"].iter().enumerate() {
                    u.label(*name);
                    u.add(
                        ui::DragValue::new(&mut p.position[i])
                            .speed(0.05)
                            .suffix(" mm"),
                    );
                }
                u.label("Raggio");
                u.add(
                    ui::DragValue::new(&mut p.radius)
                        .range(0.001..=100.)
                        .clamp_existing_to_range(false)
                        .speed(0.05)
                        .suffix(" mm"),
                );
            });
            if p.position[2] > base + 1e-6
                && u.button("Disco sollevato · porta sul piatto").clicked()
            {
                p.position[2] = base;
            }
            if remove {
                points.remove(self.selected);
            }
        }
        if points == mesh.brim_points() {
            return Ok(false);
        }
        session.set_brim_points(points)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snaps_to_segments_corners_and_holes() {
        let rings = vec![vec![[0., 0.], [8., 0.], [8., 8.]], vec![[2., 2.], [2., 6.]]];
        assert_eq!(nearest(&rings, [1.5, -1.]), Some([1.5, 0.]));
        assert_eq!(nearest(&rings, [9., -1.]), Some([8., 0.]));
        assert_eq!(nearest(&rings, [2.1, 3.]), Some([2., 3.]));
    }

    #[test]
    fn click_places_and_secondary_click_removes_a_disc_on_the_outline() {
        let mut session = crate::Studio::new().session;
        let model = crate::tests::support::stock(2., false)
            .to_3mf(Pose::default(), [10., 10.])
            .unwrap();
        session.import(&model).unwrap();
        let ctx = ui::Context::default();
        let mut editor = Editor::default();
        let mut draw = |events| {
            ctx.run(
                ui::RawInput {
                    screen_rect: Some(ui::Rect::from_min_size(
                        ui::Pos2::ZERO,
                        ui::vec2(400., 650.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    ui::CentralPanel::default().show(ctx, |u| {
                        editor.controls(u, &mut session).unwrap();
                    });
                },
            )
        };
        let initial = draw(vec![]);
        let pos = initial
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                ui::Shape::Path(path) if path.points.len() == 5 => Some(path.points[0]),
                _ => None,
            })
            .unwrap();
        for (button, count) in [
            (ui::PointerButton::Primary, 1),
            (ui::PointerButton::Secondary, 0),
        ] {
            let event = |pressed| ui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: ui::Modifiers::NONE,
            };
            draw(vec![ui::Event::PointerMoved(pos), event(true)]);
            draw(vec![event(false)]);
            let frame = draw(vec![]);
            assert_eq!(
                frame
                    .shapes
                    .iter()
                    .filter(|s| matches!(&s.shape,ui::Shape::Circle(c) if c.radius==3.5))
                    .count(),
                count
            );
        }
        assert!(session.mesh().unwrap().brim_points().is_empty());
    }
}
