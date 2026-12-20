use eframe::egui as ui;
use orca_rust_core::{mesh::Mesh, profile::Profile};
use orca_rust_desktop::Session;
use std::thread::JoinHandle;

struct Layer {
    summary: String,
    image: ui::ColorImage,
}

fn calculate(draft: &Profile, mesh: &Mesh, n: usize) -> Result<Layer, String> {
    let plan = draft.resin_plan(mesh, Some(n))?;
    let r = plan.report;
    let layer = &r["layers"][n - 1];
    let mask = plan.mask.ok_or("Nessuna maschera disponibile.")?;
    let mut summary = format!(
        "{} · strato {n} di {} · esposizione {:.2} s · inclinazione {:.2} s\nTotale {:.1} s · {:.4} ml · {:.4} g · costo {:.4}",
        mesh.object_name(),
        r["layers"].as_array().unwrap().len(),
        layer["exposure_s"].as_f64().unwrap(),
        layer["tilt_s"].as_f64().unwrap(),
        r["time_s"].as_f64().unwrap(),
        r["resin_ml"].as_f64().unwrap(),
        r["mass_g"].as_f64().unwrap(),
        r["cost"].as_f64().unwrap(),
    );
    if r["hollowing"]["enabled"] == true {
        summary.push_str(&format!(
            "\nCavità {:.4} ml · parete richiesta {:.2} mm",
            r["cavity_mm3"].as_f64().unwrap() / 1000.,
            r["hollowing"]["thickness_mm"].as_f64().unwrap()
        ));
        if r["hollowing"]["generated"] == false {
            summary.push_str(" · nessuna cavità generata");
        }
    }
    if r["pad"]["enabled"] == true {
        summary.push_str(&format!(
            "\nBase {:.4} ml · sollevamento {:.2} mm",
            r["pad_mm3"].as_f64().unwrap() / 1000.,
            r["pad"]["elevation_mm"].as_f64().unwrap()
        ));
    }
    if r["supports"]["enabled"] == true {
        summary.push_str(&format!(
            "\nSupporti {:.4} ml · {} contatti · {} collegamenti · {} punti scartati",
            r["support_mm3"].as_f64().unwrap() / 1000.,
            r["supports"]["contacts"],
            r["supports"]["links"],
            r["supports"]["rejected"]
        ));
    }
    if let Some(keys) = r["ignored"].as_array()
        && !keys.is_empty()
    {
        summary.push_str(&format!("\nOpzioni ignorate nel piano SLA: {}", keys.len()));
    }
    let longest = mask.width().max(mask.height());
    let preview = if longest > 1024 {
        image::imageops::thumbnail(
            &mask,
            (mask.width() * 1024 / longest).max(1),
            (mask.height() * 1024 / longest).max(1),
        )
    } else {
        mask
    };
    let size = [preview.width() as usize, preview.height() as usize];
    Ok(Layer {
        summary,
        image: ui::ColorImage::from_gray(size, &preview),
    })
}

#[derive(Default)]
pub(super) struct Preview {
    selected: usize,
    pending: Option<JoinHandle<Result<Layer, String>>>,
    summary: String,
    texture: Option<ui::TextureHandle>,
}

impl Preview {
    pub fn panel(&mut self, u: &mut ui::Ui, draft: &Profile, session: &Session) {
        u.collapsing("Resina SLA", |u| self.controls(u, draft, session));
    }

    fn controls(&mut self, u: &mut ui::Ui, draft: &Profile, session: &Session) {
        u.small("Modello centrato sullo schermo, supporti stimati. Le cavità non hanno fori di drenaggio automatici. Ricalcola dopo ogni modifica alla bozza o al modello.");
        if self.pending.as_ref().is_some_and(JoinHandle::is_finished) {
            let handle = self.pending.take().unwrap();
            match handle
                .join()
                .unwrap_or_else(|_| Err("Calcolo SLA interrotto.".into()))
            {
                Ok(layer) => {
                    self.summary = layer.summary;
                    self.texture = Some(u.ctx().load_texture(
                        "sla",
                        layer.image,
                        ui::TextureOptions::NEAREST,
                    ));
                }
                Err(e) => self.summary = e,
            }
        }
        if self.pending.is_some() {
            u.spinner();
            u.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        let Some(mesh) = session.mesh() else {
            u.label("Apri un modello per calcolare il piano SLA.");
            return;
        };
        self.selected = self.selected.max(1);
        u.horizontal(|u| {
            u.label("Strato");
            u.add(ui::DragValue::new(&mut self.selected).range(1..=5000));
            if u.button("Calcola piano e maschera").clicked() {
                self.texture = None;
                self.summary.clear();
                let (draft, mesh, n) = (draft.clone(), mesh.clone(), self.selected);
                self.pending = Some(std::thread::spawn(move || calculate(&draft, &mesh, n)));
                u.ctx().request_repaint();
            }
        });
        u.label(&self.summary);
        if let Some(texture) = &self.texture {
            u.add(ui::Image::new(texture).max_size(ui::vec2(u.available_width(), 300.)));
        }
    }
}
