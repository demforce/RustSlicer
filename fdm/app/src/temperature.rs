use eframe::egui as ui;
use orca_rust_core::{
    dynamics::Flavor,
    temperature::{Plate, Temperature},
};

fn degrees(u: &mut ui::Ui, value: &mut u16, max: u16) {
    u.add(ui::DragValue::new(value).range(0..=max).suffix(" °C"));
}

pub fn controls(u: &mut ui::Ui, config: &mut Temperature, flavor: Flavor) {
    u.collapsing("Temperature di stampa", |u| {
        u.collapsing("Temperature per gli script di cambio strato", |u| {
            u.small("Lo script può leggere queste temperature anche a riscaldamento disattivato. La temperatura della camera è condivisa con la regolazione automatica.");
            u.horizontal_wrapped(|u| {
                u.label("Camera");
                degrees(u, &mut config.chamber, Temperature::MAX);
            });
            u.horizontal_wrapped(|u| {
                u.label("Minimo della camera");
                degrees(u, &mut config.chamber_minimum, Temperature::MAX);
            });
            u.horizontal_wrapped(|u| {
                u.label("Transizione vetrosa");
                u.add(ui::DragValue::new(&mut config.softening).suffix(" °C"));
            });
        });
        u.checkbox(&mut config.enabled, "Riscaldamento automatico nel G-code simulato");
        if !config.enabled {
            return;
        }
        u.small("Solo simulazione. I limiti dei campi non indicano le temperature sicure della stampante.");
        ui::ComboBox::from_label("Piatto")
            .selected_text(config.plate.name())
            .show_ui(u, |u| {
                for plate in Plate::ALL {
                    u.selectable_value(&mut config.plate, plate, plate.name());
                }
            });
        let bed = &mut config.beds[config.plate as usize];
        let limits = config.plate.limits();
        ui::Grid::new("temperatures").show(u, |u| {
            u.label("Strato");
            u.label("Ugello");
            u.label("Piatto");
            u.end_row();
            u.label("Primo");
            degrees(u, &mut config.nozzle.first, Temperature::MAX);
            degrees(u, &mut bed.first, limits.first);
            u.end_row();
            u.label("Successivi");
            degrees(u, &mut config.nozzle.other, Temperature::MAX);
            degrees(u, &mut bed.other, limits.other);
            u.end_row();
        });
        if flavor == Flavor::Klipper {
            u.small("Klipper delega le temperature iniziali al codice di avvio, escluso dalla simulazione.");
        }
        u.checkbox(&mut config.supports_chamber, "Stampante con camera riscaldata");
        if config.supports_chamber {
            u.horizontal_wrapped(|u| {
                u.checkbox(&mut config.heat_chamber, "Riscalda camera");
                if config.heat_chamber {
                    degrees(u, &mut config.chamber, Temperature::MAX);
                }
            });
        }
    });
}
