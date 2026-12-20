use eframe::egui as ui;
use orca_rust_core::{
    dynamics::{Dynamics, Flavor, SHAPERS},
    scarf::Amount,
};

fn number(u: &mut ui::Ui, name: &str, v: &mut f64, step: f64, max: f64) {
    u.horizontal_wrapped(|u| {
        u.label(name);
        u.add(ui::DragValue::new(v).speed(step).range(0.0..=max));
    });
}

fn amount(u: &mut ui::Ui, name: &str, v: &mut Amount, base: f64) {
    u.horizontal_wrapped(|u| {
        u.label(name);
        u.add(
            ui::DragValue::new(&mut v.value)
                .speed(0.5)
                .range(0.0..=f64::from(i32::MAX)),
        );
        u.checkbox(&mut v.percent, "%");
        if v.percent {
            u.small(format!("= {:.2}", v.resolve(base)));
        }
    });
}

pub fn controls(u: &mut ui::Ui, cfg: &mut Dynamics) {
    u.collapsing("Accelerazione e jerk", |u| settings(u, cfg));
    u.collapsing("Carico del piatto mobile", |u| {
        let load = &mut cfg.load;
        number(u, "Forza massima Y (N)", &mut load.force_y, 0.1, f64::MAX);
        number(u, "Massa del piatto (g)", &mut load.bed_mass, 1., f64::MAX);
        number(u, "Massa stampata massima (g)", &mut load.max_printed_mass, 1., f64::MAX);
        u.small("Imposta la densità in Materiale e ritiro. Usa zero per disattivare un limite.");
        u.small("Forza e massa del piatto determinano il limite Y in anteprima. Per usarlo nella simulazione inserisci M201 Y{round(curr_y_acceleration_limit)} in layer_change_gcode.");
        if let Some(y) = cfg.limits.silent_y {
            u.label(format!("Limite Y in modalità silenziosa dal profilo: {y} mm/s²"));
        }
    });
}

fn settings(u: &mut ui::Ui, cfg: &mut Dynamics) {
    use Flavor::*;
    u.checkbox(&mut cfg.enabled, "Includi nel G-code di simulazione");
    if !cfg.enabled {
        return;
    }
    u.horizontal_wrapped(|u| {
        for (flavor, name) in [
            (Marlin, "Marlin"),
            (Marlin2, "Marlin 2"),
            (Klipper, "Klipper"),
            (RepRapFirmware, "RepRapFirmware"),
            (Repetier, "Repetier"),
        ] {
            u.selectable_value(&mut cfg.flavor, flavor, name);
        }
    });
    let (a, j, m, s) = (
        &mut cfg.acceleration,
        &mut cfg.jerk,
        &mut cfg.limits,
        &mut cfg.shaping,
    );
    u.separator();
    u.label("Accelerazione (mm/s²)");
    u.small("Con il valore generale a zero non si inviano modifiche per percorso.");
    for (name, v) in [
        ("Generale", &mut a.default),
        ("Primo strato", &mut a.first),
        ("Parete esterna", &mut a.outer),
        ("Parete interna", &mut a.inner),
        ("Superficie superiore", &mut a.top),
        ("Spostamenti", &mut a.travel),
    ] {
        number(u, name, v, 10., f64::from(i32::MAX));
    }
    amount(u, "Primi spostamenti", &mut a.first_travel, a.travel);
    amount(u, "Ponti", &mut a.bridge, a.outer);
    amount(u, "Sparso", &mut a.sparse, a.default);
    amount(u, "Solido interno", &mut a.solid, a.default);
    u.small("Ponti in % della parete esterna. Riempimenti in % del valore generale.");
    if cfg.flavor == Klipper {
        u.checkbox(&mut a.decel, "Regola accel_to_decel");
        if a.decel {
            u.add(ui::Slider::new(&mut a.decel_factor, 1.0..=100.).suffix("%"));
        }
    }
    u.collapsing("Jerk XY (mm/s)", |u| {
        u.small(
            "Zero disattiva il jerk generale o eredita il valore generale per un singolo ruolo.",
        );
        for (name, v) in [
            ("Generale", &mut j.default),
            ("Primo strato", &mut j.first),
            ("Parete esterna", &mut j.outer),
            ("Parete interna", &mut j.inner),
            ("Superficie superiore", &mut j.top),
            ("Riempimento", &mut j.infill),
            ("Spostamenti", &mut j.travel),
        ] {
            number(u, name, v, 0.1, f64::from(i32::MAX));
        }
        amount(u, "Primi spostamenti", &mut j.first_travel, j.travel);
        if cfg.flavor == Marlin2 {
            number(
                u,
                "Deviazione agli angoli (mm)",
                &mut j.junction,
                0.001,
                0.3,
            );
        }
    });
    u.collapsing("Limiti della macchina", |u| {
        if matches!(cfg.flavor, Klipper | Repetier) {
            u.small("Questo firmware non usa il blocco iniziale dei limiti.");
        } else {
            u.checkbox(&mut m.emit, "Esporta i limiti iniziali");
        }
        u.small("Per i profili con due modalità si usa il valore normale.");
        for (i, key) in ["X", "Y", "Z", "E"].into_iter().enumerate() {
            u.collapsing(format!("Asse {key}"), |u| {
                number(
                    u,
                    "Velocità (mm/s)",
                    &mut m.speed[i],
                    1.,
                    f64::from(i32::MAX),
                );
                number(
                    u,
                    "Accelerazione (mm/s²)",
                    &mut m.acceleration[i],
                    10.,
                    f64::from(i32::MAX),
                );
                number(u, "Jerk (mm/s)", &mut m.jerk[i], 0.1, f64::from(i32::MAX));
            });
        }
        u.label("Accelerazione massima (mm/s²)");
        number(u, "Estrusione", &mut m.extruding, 10., f64::from(i32::MAX));
        number(u, "Retrazione", &mut m.retracting, 10., f64::from(i32::MAX));
        number(u, "Spostamenti", &mut m.travel, 10., f64::from(i32::MAX));
        if cfg.flavor == Marlin2 {
            number(u, "Deviazione massima (mm)", &mut m.junction, 0.001, 0.3);
        }
    });
    if m.emit && matches!(cfg.flavor, Marlin2 | RepRapFirmware) {
        u.collapsing("Input shaping", |u| {
            u.checkbox(&mut s.emit, "Imposta nel blocco dei limiti");
            if !s.emit {
                return;
            }
            ui::ComboBox::from_label("Tipo")
                .selected_text(s.kind)
                .show_ui(u, |u| {
                    for kind in SHAPERS {
                        u.selectable_value(&mut s.kind, kind, kind);
                    }
                });
            if s.kind == "Disable" {
                return;
            }
            if cfg.flavor == Marlin2 {
                u.small("Marlin 2 usa il tipo configurato nel firmware.");
            }
            for (i, key) in ["X", "Y"].into_iter().enumerate() {
                if i == 1 && cfg.flavor == RepRapFirmware {
                    u.small("RepRapFirmware usa gli stessi valori per X e Y.");
                    break;
                }
                number(
                    u,
                    &format!("Frequenza {key} (Hz)"),
                    &mut s.frequency[i],
                    0.1,
                    1000.,
                );
                number(
                    u,
                    &format!("Smorzamento {key}"),
                    &mut s.damping[i],
                    0.001,
                    1.,
                );
            }
        });
    }
}
