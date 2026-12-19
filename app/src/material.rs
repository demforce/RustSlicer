use eframe::egui as ui;
use orca_rust_core::material::{Material, Usage};

pub fn controls(u: &mut ui::Ui, material: &mut Material, diameter: &mut f64, vendor: &mut String) {
    u.collapsing("Materiale e ritiro", |u| {
        u.label("Produttore del filamento");
        u.text_edit_singleline(vendor);
        panel(u, material, diameter);
    });
}

fn panel(u: &mut ui::Ui, material: &mut Material, diameter: &mut f64) {
    u.small("Dimensioni dopo il raffreddamento rispetto al modello. Se 100 mm diventano 98 mm, inserisci 98%.");
    for (label, v) in [
        ("Ritiro XY", &mut material.xy),
        ("Ritiro Z", &mut material.z),
    ] {
        u.horizontal_wrapped(|u| {
            u.label(label);
            u.add(
                ui::DragValue::new(v)
                    .speed(0.1)
                    .range(50.0..=150.)
                    .suffix("%"),
            );
            u.label(format!("× {:.4}", 100. / *v));
        });
    }
    u.small("La scala parte dall’origine XY del file e dalla base del pezzo. Controlla lo spazio sul piatto.");
    u.separator();
    u.checkbox(&mut material.pellets, "Estrusore a pellet");
    if material.pellets {
        u.horizontal_wrapped(|u| {
            u.label("Coefficiente pellet");
            u.add(
                ui::DragValue::new(&mut material.coefficient)
                    .speed(0.0001)
                    .range(4. / (25. * std::f64::consts::PI)..=16. / std::f64::consts::PI),
            );
        });
        u.small(format!(
            "Diametro equivalente {:.4} mm",
            material.pellet_diameter()
        ));
    } else {
        u.horizontal_wrapped(|u| {
            u.label("Diametro filamento o pistone");
            u.add(
                ui::DragValue::new(diameter)
                    .speed(0.01)
                    .range(0.5..=orca_rust_core::material::MAX_FEED_DIAMETER)
                    .suffix(" mm"),
            );
        });
    }
    for (label, v, unit) in [
        ("Densità", &mut material.density, " g/cm³"),
        ("Prezzo", &mut material.price, " /kg"),
    ] {
        u.horizontal_wrapped(|u| {
            u.label(label);
            u.add(
                ui::DragValue::new(v)
                    .speed(0.01)
                    .range(0.0..=f64::MAX)
                    .suffix(unit),
            );
        });
    }
    u.small("Inserisci la densità per stimare il peso e il prezzo al kg per stimare il costo.");
}

pub fn estimate(u: &mut ui::Ui, usage: Usage, material: Material) {
    u.strong("Materiale depositato");
    let label = if material.pellets {
        "Avanzamento equivalente"
    } else {
        "Filamento"
    };
    u.label(format!("{label} {:.2} mm", usage.length));
    u.label(format!("Volume {:.3} cm³", usage.volume_cm3));
    if material.density > 0. {
        u.label(format!("Peso {:.3} g", usage.mass_g));
        if material.price > 0. {
            u.label(format!("Costo materiale {:.4}", usage.cost));
        }
    }
    u.separator();
}
