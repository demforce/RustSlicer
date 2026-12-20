use eframe::egui as ui;
use orca_rust_core::{
    fuzzy::{Fuzzy, Mode, Noise, Scope},
    walls::Generator,
};

fn choice<T: Copy + PartialEq>(
    u: &mut ui::Ui,
    label: &str,
    selected: &mut T,
    values: &[(T, &str)],
) {
    let name = values.iter().find(|x| x.0 == *selected).unwrap().1;
    ui::ComboBox::from_label(label)
        .selected_text(name)
        .show_ui(u, |u| {
            for &(value, name) in values {
                u.selectable_value(selected, value, name);
            }
        });
}

pub fn controls(u: &mut ui::Ui, f: &mut Fuzzy, generator: Generator) {
    u.collapsing("Superficie ruvida (Fuzzy skin)", |u| {
        choice(
            u,
            "Pareti",
            &mut f.scope,
            &[
                (Scope::Off, "Disattivata"),
                (Scope::Painted, "Solo zone dipinte"),
                (Scope::External, "Solo contorno"),
                (Scope::Hole, "Solo fori"),
                (Scope::All, "Contorno e fori"),
                (Scope::AllWalls, "Tutte le pareti"),
            ],
        );
        if f.scope == Scope::Off {
            return;
        }
        u.checkbox(&mut f.first_layer, "Anche sul primo strato");
        choice(
            u,
            "Motivo",
            &mut f.noise,
            &[
                (Noise::Classic, "Casuale"),
                (Noise::Perlin, "Perlin"),
                (Noise::Billow, "Billow"),
                (Noise::RidgedMulti, "Ridged Multi"),
                (Noise::Voronoi, "Voronoi"),
                (Noise::Ripple, "Ondulato"),
            ],
        );
        if generator == Generator::Arachne && f.noise != Noise::Ripple {
            choice(
                u,
                "Metodo",
                &mut f.mode,
                &[
                    (Mode::Displacement, "Spostamento"),
                    (Mode::Extrusion, "Estrusione"),
                    (Mode::Combined, "Combinato"),
                ],
            );
        } else {
            u.small("Varia solo la posizione dei punti sui perimetri chiusi.");
        }
        u.add(ui::Slider::new(&mut f.thickness, 0.0..=2.).text("Ampiezza (mm)"));
        u.add(
            ui::Slider::new(&mut f.distance, 0.01..=5.)
                .logarithmic(true)
                .text("Passo (mm)"),
        );
        match f.noise {
            Noise::Classic => {}
            Noise::Ripple => {
                u.horizontal(|u| {
                    u.label("Onde per strato");
                    u.add(ui::DragValue::new(&mut f.ripples).range(1..=i32::MAX));
                });
                u.add(ui::Slider::new(&mut f.ripple_offset, 0.0..=100.).text("Sfasamento (%)"));
                u.horizontal(|u| {
                    u.label("Strati per fase");
                    u.add(ui::DragValue::new(&mut f.ripple_layers).range(1..=i32::MAX));
                });
            }
            _ => {
                u.add(
                    ui::Slider::new(&mut f.scale, 0.1..=500.)
                        .logarithmic(true)
                        .text("Scala (mm)"),
                );
                if f.noise != Noise::Voronoi {
                    u.add(ui::Slider::new(&mut f.octaves, 1..=10).text("Ottave"));
                    if f.noise != Noise::RidgedMulti {
                        u.add(ui::Slider::new(&mut f.persistence, 0.01..=1.).text("Persistenza"));
                    }
                }
            }
        }
    });
}
