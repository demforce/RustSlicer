mod ranges;
use eframe::egui as ui;
use orca_rust_core::{
    mesh::{LayerHeightProfile, LayerRange},
    slice::{HeightAction, HeightBrush, LayerHeights},
};
use orca_rust_desktop::Session;
pub(super) use ranges::{
    PAINT_HELP, choices as option_choices, initial as initial_option, material_slot, paint_depth,
};

pub struct Editor {
    draft: Option<Vec<[f64; 2]>>,
    ranges: Option<Vec<LayerRange>>,
    width: f64,
    strength: f64,
    last_dab: Option<f64>,
    quality: f64,
    radius: usize,
    keep_min: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            draft: None,
            ranges: None,
            width: 2.,
            strength: 0.005,
            last_dab: None,
            quality: 0.5,
            radius: 3,
            keep_min: false,
        }
    }
}

impl Editor {
    pub fn pending(&self) -> bool {
        self.draft.is_some() || self.ranges.is_some()
    }

    pub fn controls(&mut self, u: &mut ui::Ui, session: &mut Session) -> Result<bool, String> {
        let Some(mesh) = session.mesh() else {
            return Ok(false);
        };
        if !self.pending()
            && u.button(format!("Intervalli Z ({})", mesh.layer_ranges().len()))
                .clicked()
        {
            self.ranges = Some(mesh.layer_ranges().to_vec());
        }
        if self.ranges.is_some() {
            return ranges::edit(u, session, &mut self.ranges);
        }
        let nominal = session.settings().height;
        let first = session.first_object_height();
        let nozzle = session.walls().nozzle;
        let limits = session.variable_heights();
        let current = mesh.layer_height_profile();
        let top = mesh.height();
        if let Some(profile) = current {
            if !profile.matches(top, first) {
                u.colored_label(
                    u.visuals().warn_fg_color,
                    "Profilo inattivo. Il primo strato o l’altezza del pezzo sono cambiati.",
                );
            } else if self.draft.is_none() {
                graph(u, profile.points(), None);
            }
        }
        u.small("0 privilegia i dettagli, 1 la velocità. Le superfici poco inclinate richiedono strati più sottili.");
        u.add(ui::Slider::new(&mut self.quality, 0.0..=1.0).text("Qualità / velocità"));
        if u.button("Calcola profilo adattivo").clicked() {
            self.draft = Some(
                limits
                    .adaptive(mesh, first, nominal, nozzle, self.quality)?
                    .points()
                    .to_vec(),
            );
        }
        if self.draft.is_none() {
            if let Some(curve) = current {
                if u.button("Modifica profilo").clicked() {
                    self.draft = Some(curve.points().to_vec());
                }
                if u.button("Rimuovi profilo").clicked() {
                    session.set_layer_height_profile(None)?;
                    return Ok(true);
                }
            } else if u
                .add_enabled(top > first, ui::Button::new("Crea profilo manuale"))
                .clicked()
            {
                self.draft = Some(mesh.range_profile(first, nominal)?.points().to_vec());
            }
        }
        let Some(points) = &mut self.draft else {
            return Ok(false);
        };
        u.separator();
        u.strong("Bozza del profilo");
        u.small("Trascina sul grafico. Sinistro riduce lo spessore, destro lo aumenta. Con Maiusc, sinistro ripristina e destro leviga.");
        u.add(ui::Slider::new(&mut self.width, 1.5..=10.).text("Ampiezza (mm)"));
        u.add(
            ui::Slider::new(&mut self.strength, 0.001..=0.1)
                .step_by(0.001)
                .text("Intensità (mm)"),
        );
        if let Some((action, z)) = graph(u, points, Some(self.width)) {
            let now = u.input(|i| i.time);
            if self.last_dab.is_none_or(|t| now - t >= 0.05) {
                self.last_dab = Some(now);
                let brush = HeightBrush {
                    action,
                    z,
                    width: self.width,
                    strength: self.strength,
                };
                let curve = LayerHeightProfile::new(points.clone())?;
                if let Some(next) = limits.paint(&curve, mesh, nominal, nozzle, brush)? {
                    *points = next.points().to_vec();
                }
            }
        } else {
            self.last_dab = None;
        }

        u.horizontal_wrapped(|u| {
            u.add(ui::Slider::new(&mut self.radius, 1..=10).text("Raggio"));
            u.checkbox(&mut self.keep_min, "Mantieni minimi");
        });
        if u.button("Leviga").clicked() {
            let curve = LayerHeightProfile::new(points.clone())?;
            *points = limits
                .smooth(&curve, nominal, nozzle, self.radius, self.keep_min)?
                .points()
                .to_vec();
        }
        u.small(format!("Base a 0 mm, primo strato {first:.3} mm, cima a {top:.3} mm. Ripeti una quota Z per un cambio netto."));
        rows(u, points, top);
        if u.button("Applica al modello").clicked() {
            let curve = LayerHeightProfile::new(points.clone())?;
            if !curve.matches(top, first) {
                return Err("Aggiorna il primo spessore e la quota finale del profilo.".into());
            }
            session.set_layer_height_profile(Some(curve))?;
            self.draft = None;
            return Ok(true);
        }
        if u.button("Scarta bozza").clicked() {
            self.draft = None;
        }
        Ok(false)
    }
}

fn graph(u: &mut ui::Ui, points: &[[f64; 2]], width: Option<f64>) -> Option<(HeightAction, f64)> {
    let peak = points.iter().map(|p| p[1]).fold(0., f64::max);
    let extent = points.last().unwrap()[0].max(0.001);
    let sense = if width.is_some() {
        ui::Sense::click_and_drag()
    } else {
        ui::Sense::hover()
    };
    let (r, response) = u.allocate_exact_size(ui::vec2(u.available_width(), 88.), sense);
    if !u.is_rect_visible(r) || r.width() <= 10. {
        return None;
    }
    let painter = u.painter_at(r);
    painter.rect_filled(r, 3., u.visuals().extreme_bg_color);
    let r = r.shrink(5.);
    let line = points
        .iter()
        .map(|[z, h]| {
            ui::pos2(
                r.left() + r.width() * (z / extent).min(1.) as f32,
                r.bottom() - r.height() * (h / peak) as f32,
            )
        })
        .collect();
    painter.add(ui::Shape::line(
        line,
        ui::Stroke::new(1.7, u.visuals().hyperlink_color),
    ));
    u.small(format!(
        "Z da 0 a {extent:.3} mm   ·   Spessore massimo {peak:.3} mm"
    ));
    let width = width?;
    let pos = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos())?;
    let x = pos.x.clamp(r.left(), r.right());
    let z = f64::from((x - r.left()) / r.width()) * extent;
    let size = ui::vec2((width / extent) as f32 * r.width(), r.height());
    let area = ui::Rect::from_center_size(ui::pos2(x, r.center().y), size);
    painter.rect_filled(
        area.intersect(r),
        0.,
        u.visuals().hyperlink_color.gamma_multiply(0.18),
    );
    let active = |button| response.clicked_by(button) || response.dragged_by(button);
    let primary = active(ui::PointerButton::Primary);
    if !primary && !active(ui::PointerButton::Secondary) {
        return None;
    }
    let action = match (primary, u.input(|i| i.modifiers.shift)) {
        (true, false) => HeightAction::Decrease,
        (false, false) => HeightAction::Increase,
        (true, true) => HeightAction::Restore,
        (false, true) => HeightAction::Smooth,
    };
    Some((action, z))
}

fn rows(u: &mut ui::Ui, points: &mut Vec<[f64; 2]>, top: f64) {
    u.small("Quota Z (mm)      Spessore (mm)");
    let mut add = None;
    let mut remove = None;
    let last = points.len() - 1;
    ui::ScrollArea::vertical()
        .id_salt("height-points")
        .max_height(155.)
        .show_rows(u, u.spacing().interact_size.y, points.len(), |u, range| {
            for i in range {
                let lo = points[i.saturating_sub(1)][0];
                let hi = if i == last {
                    top.max(points[last][0]).max(lo)
                } else {
                    points[i + 1][0]
                };
                u.horizontal(|u| {
                    u.add_enabled(
                        i > 0,
                        ui::DragValue::new(&mut points[i][0])
                            .range(lo..=hi)
                            .speed(0.01)
                            .min_decimals(3),
                    );
                    u.add(
                        ui::DragValue::new(&mut points[i][1])
                            .range(LayerHeights::RANGE)
                            .speed(0.001)
                            .min_decimals(3),
                    );
                    if i < last
                        && u.small_button("+")
                            .on_hover_text("Inserisci dopo questo punto")
                            .clicked()
                    {
                        add = Some(i);
                    }
                    if i > 0
                        && i < last
                        && last > 2
                        && u.small_button("−").on_hover_text("Elimina punto").clicked()
                    {
                        remove = Some(i);
                    }
                });
            }
        });
    if let Some(i) = add {
        let [z, h] = points[i];
        points.insert(
            i + 1,
            [z.midpoint(points[i + 1][0]), h.midpoint(points[i + 1][1])],
        );
    } else if let Some(i) = remove {
        points.remove(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn primary_secondary_and_shift_select_the_four_height_actions() {
        use ui::PointerButton::{Primary, Secondary};
        for (button, shift, expected) in [
            (Primary, false, HeightAction::Decrease),
            (Secondary, false, HeightAction::Increase),
            (Primary, true, HeightAction::Restore),
            (Secondary, true, HeightAction::Smooth),
        ] {
            let ctx = ui::Context::default();
            let pos = ui::pos2(200., 48.);
            let modifiers = ui::Modifiers {
                shift,
                ..Default::default()
            };
            let mut action = None;
            for step in [None, Some(true), Some(false)] {
                let mut events = vec![ui::Event::PointerMoved(pos)];
                if let Some(pressed) = step {
                    events.push(ui::Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers,
                    });
                }
                let input = ui::RawInput {
                    events,
                    modifiers,
                    screen_rect: Some(ui::Rect::from_min_size(
                        ui::Pos2::ZERO,
                        ui::vec2(400., 200.),
                    )),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    ui::CentralPanel::default().show(ctx, |u| {
                        action = graph(u, &[[0., 0.2], [0.2, 0.2], [2., 0.15]], Some(2.));
                    });
                });
            }
            let (selected, z) = action.unwrap();
            assert_eq!(selected, expected);
            assert!((z - 1.).abs() < 1e-6);
        }
    }
}
