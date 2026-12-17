use super::{Studio, ui};
use orca_rust_core::mesh::Transform;

impl Studio {
    pub(super) fn placement_controls(&mut self, u: &mut ui::Ui) {
        let Some(mut transform) = self.session.transform() else {
            return;
        };
        let mut settings = self.session.settings();
        let initial_position = settings.position;
        u.horizontal(|u| {
            for (name, value) in ["X", "Y"].into_iter().zip(&mut settings.position) {
                u.label(name);
                u.add(ui::DragValue::new(value).speed(0.5).suffix(" mm"))
                    .on_hover_text("Spostamento rispetto alle coordinate dello STL");
            }
        });
        let mut center = false;
        u.horizontal(|u| {
            center = u.button("Centra sul piatto").clicked();
            if u.button("Ripristina")
                .on_hover_text("Scala 100%, rotazioni a zero e modello centrato.")
                .clicked()
            {
                transform = Transform::default();
                center = true;
            }
        });
        ui::CollapsingHeader::new("Rotazione e scala")
            .default_open(true)
            .show(u, |u| {
                ui::Grid::new("transform").show(u, |u| {
                    for (axis, angle) in
                        ["X", "Y", "Z"].into_iter().zip(&mut transform.rotation_deg)
                    {
                        u.label(format!("Asse {axis}"));
                        u.add(
                            ui::DragValue::new(angle)
                                .speed(1.)
                                .range(-360.0..=360.0)
                                .suffix("°"),
                        );
                        for (label, delta) in [("−90°", -90.), ("+90°", 90.)] {
                            if u.button(label).clicked() {
                                *angle = (*angle + delta) % 360.;
                            }
                        }
                        u.end_row();
                    }
                });
                u.horizontal(|u| {
                    u.label("Scala uniforme");
                    u.add(
                        ui::DragValue::new(&mut transform.scale_percent)
                            .speed(0.5)
                            .range(Transform::SCALE_RANGE)
                            .suffix(" %"),
                    );
                });
            });
        if self.session.transform() != Some(transform) {
            if let Err(e) = self.session.set_transform(transform) {
                self.status = Some((e, true));
                return;
            }
            self.view.model = None;
            self.clear_preview();
        }
        if center {
            self.view.fit = Some(true);
            let previous = self.session.settings().position;
            if let Err(e) = self.session.center_model() {
                self.status = Some((e, true));
            } else if self.session.settings().position != previous {
                self.clear_preview();
            }
        } else if initial_position != settings.position {
            self.session.set_settings(settings);
            self.clear_preview();
        }
        if let Some(mesh) = self.session.mesh() {
            let [x, y, z] = mesh.bounds().size();
            u.label(format!("XYZ  {x:.2} × {y:.2} × {z:.2} mm"));
        }
    }
}
