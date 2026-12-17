use super::{ACCENT, Studio, ui};
use orca_rust_core::job::Statistics;

fn duration(s: f64) -> String {
    let t = s.round() as u64;
    format!("{:02} h {:02} m {:02} s", t / 3600, t / 60 % 60, t % 60)
}

fn metrics(u: &mut ui::Ui, stats: Statistics, price: Option<f64>) {
    for (name, value) in [
        ("Movimento", duration(stats.motion_seconds)),
        ("Filamento", format!("{:.3} m", stats.filament_mm / 1000.)),
        ("Volume", format!("{:.2} mm³", stats.volume_mm3)),
        ("Peso", format!("{:.3} g", stats.weight_g)),
        ("Spostamenti XY", format!("{:.2} mm", stats.travel_mm)),
    ] {
        u.label(name);
        u.colored_label(ACCENT, value);
        u.end_row();
    }
    if let Some(price) = price {
        u.label("Costo materiale");
        u.colored_label(ACCENT, format!("{:.4} €", stats.cost_eur(price)));
        u.end_row();
    }
}

impl Studio {
    pub(super) fn statistics(&mut self, u: &mut ui::Ui) {
        let Some(job) = self.session.job() else {
            return;
        };
        let estimate = job.estimate();
        u.heading("Statistiche di stampa");
        u.small("Stima del movimento senza riscaldamento, homing o retrazioni.");
        u.add_space(6.);
        u.horizontal(|u| {
            u.label("Prezzo €/kg");
            u.add(
                ui::TextEdit::singleline(&mut self.price)
                    .desired_width(104.)
                    .hint_text("Facoltativo"),
            )
            .on_hover_text("Solo per questa sessione");
        });
        let price = self
            .price
            .trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| *v >= 0. && v.is_finite() && estimate.total.cost_eur(*v).is_finite());
        if price.is_none() && !self.price.trim().is_empty() {
            u.colored_label(ui::Color32::LIGHT_RED, "Prezzo non valido.");
        }
        u.separator();
        u.label(format!("Totale · {} strati", estimate.layers.len()));
        ui::Grid::new("total").show(u, |u| metrics(u, estimate.total, price));
        u.separator();
        u.label(format!(
            "Strato {} · Z {:.2} mm",
            self.layer + 1,
            job.layers()[self.layer].z
        ));
        ui::Grid::new("selected").show(u, |u| metrics(u, estimate.layers[self.layer], price));
    }
}
