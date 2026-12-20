mod painted;
use eframe::egui as ui;
use orca_rust_core::adhesion::{Adhesion, Brim};
pub use painted::Editor;

fn mm(u: &mut ui::Ui, name: &str, value: &mut f64, max: f64) {
    u.horizontal(|u| {
        u.label(name);
        u.add(
            ui::DragValue::new(value)
                .speed(0.05)
                .range(0.0..=max)
                .suffix(" mm"),
        );
    });
}

pub fn controls(
    u: &mut ui::Ui,
    a: &mut Adhesion,
    raft: bool,
    editor: &mut Editor,
    session: &mut orca_rust_desktop::Session,
) -> Result<bool, String> {
    let mut result = Ok(false);
    u.collapsing("Adesione al piatto", |u| {
        u.strong("Brim");
        if raft {
            u.small("Con il raft attivo il brim è escluso.");
        }
        u.add_enabled_ui(!raft, |u| {
            for (v, text) in [
                (Brim::Off, "Disattivato"),
                (Brim::Auto, "Automatico"),
                (Brim::Outer, "Esterno"),
                (Brim::Inner, "Interno"),
                (Brim::Both, "Esterno e interno"),
                (Brim::Ears, "Dischi agli angoli"),
                (Brim::Painted, "Dischi manuali"),
            ] {
                if u.radio_value(&mut a.brim, v, text).changed()
                    && a.width == 0.
                    && !matches!(v, Brim::Off | Brim::Auto)
                {
                    a.width = 3.;
                }
            }
            if a.brim != Brim::Off {
                if a.brim == Brim::Painted {
                    result = editor.controls(u, session);
                    if !a.outer_only {
                        mm(u, "Larghezza nei fori", &mut a.width, 100.);
                    }
                } else if a.brim != Brim::Auto {
                    mm(u, "Larghezza", &mut a.width, 100.);
                }
                mm(u, "Distanza dal modello", &mut a.gap, 2.);
                u.add(ui::Slider::new(&mut a.flow, 0.0..=2.).text("Flusso"));
                if a.brim == Brim::Ears {
                    u.add(ui::Slider::new(&mut a.ears_angle, 0.0..=180.).text("Angolo massimo °"));
                    mm(u, "Semplificazione", &mut a.ears_length, f64::MAX);
                }
                if matches!(a.brim, Brim::Painted | Brim::Ears) {
                    u.checkbox(&mut a.outer_only, "Solo sul profilo esterno");
                }
            }
        });
        u.separator();
        u.strong("Skirt e protezione dalle correnti");
        u.add(ui::Slider::new(&mut a.loops, 0..=10).text("Anelli"));
        if a.loops == 0 {
            return;
        }
        u.checkbox(&mut a.per_object, "Uno per oggetto");
        u.small("Il simulatore gestisce un oggetto per volta.");
        mm(u, "Distanza", &mut a.distance, 60.);
        mm(u, "Filamento minimo", &mut a.min_length, f64::MAX);
        u.add(ui::Slider::new(&mut a.angle, -180.0..=180.).text("Angolo iniziale °"));
        u.add(
            ui::Slider::new(&mut a.speed, 0.0..=5000.)
                .logarithmic(true)
                .text("Velocità mm/s"),
        );
        u.checkbox(&mut a.shield, "Estendi a tutta altezza");
        if !a.shield {
            u.add(
                ui::Slider::new(&mut a.height, 0..=10000)
                    .logarithmic(true)
                    .text("Strati"),
            );
        }
        if a.shield || a.height > 1 {
            u.checkbox(&mut a.single, "Un solo anello dopo il primo strato");
        }
    });
    result
}
