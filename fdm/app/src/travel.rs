use eframe::egui as ui;
use orca_rust_core::travel::{Hop, PrintOrder, Surfaces};
use orca_rust_desktop::Travel;

fn number(u: &mut ui::Ui, name: &str, value: &mut f64, units: &str, min: f64, max: f64) {
    u.horizontal(|u| {
        u.label(name);
        u.add(
            ui::DragValue::new(value)
                .speed(if units == " mm" { 0.01 } else { 0.5 })
                .range(min..=max)
                .suffix(units),
        );
    });
}
pub fn controls(u: &mut ui::Ui, travel: &mut Travel) {
    u.collapsing("Spostamenti e retrazione", |u| {
        u.label("Ordine delle isole");
        u.horizontal_wrapped(|u| {
            for (order, label) in [
                (PrintOrder::Default, "Predefinito"),
                (PrintOrder::Snake, "Serpentina"),
                (PrintOrder::BestOf, "Ciclo più breve"),
                (PrintOrder::ObjectList, "Elenco oggetti"),
            ] {
                u.selectable_value(&mut travel.order, order, label);
            }
        });
        if travel.order == PrintOrder::ObjectList {
            u.small(
                "Con un solo modello il percorso parte dalla posizione precedente dell’ugello.",
            );
        }
        u.separator();
        u.checkbox(
            &mut travel.avoid_crossing,
            "Evita di attraversare le pareti",
        );
        if travel.avoid_crossing {
            let max = &mut travel.max_detour;
            number(
                u,
                "Deviazione massima",
                &mut max.value,
                if max.percent { "%" } else { " mm" },
                0.,
                f64::INFINITY,
            );
            u.checkbox(&mut max.percent, "In percentuale della distanza diretta");
            u.small(
                "Il limite riguarda la distanza aggiuntiva. Zero consente qualsiasi deviazione.",
            );
            u.separator();
        }
        number(u, "Velocità XY", &mut travel.xy, " mm/s", 0.01, 5000.);
        number(u, "Velocità Z", &mut travel.z, " mm/s", 0., 5000.);
        u.small("Z a zero usa la velocità XY.");
        number(
            u,
            "Primo strato",
            &mut travel.first.value,
            if travel.first.percent { "%" } else { " mm/s" },
            1.,
            5000.,
        );
        u.checkbox(
            &mut travel.first.percent,
            "In percentuale della velocità XY",
        );
        u.separator();
        let r = &mut travel.retraction;
        if u.checkbox(&mut r.firmware, "Retrazione firmware (G10/G11)")
            .changed()
            && r.firmware
            && r.wipe.enabled
        {
            r.wipe.enabled = false;
            r.wipe.before = 100.;
        }
        if !r.firmware {
            number(u, "Lunghezza", &mut r.length, " mm", 0., f64::INFINITY);
            let w = &mut r.wipe;
            u.checkbox(&mut w.enabled, "Pulisci ugello durante la retrazione");
            if w.enabled {
                u.indent("wipe", |u| {
                    number(u, "Distanza", &mut w.distance, " mm", 0., f64::INFINITY);
                    if r.length > 0. {
                        number(u, "Retrazione prima", &mut w.before, "%", 0., 100.);
                        number(u, "Retrazione dopo", &mut w.after, "%", 0., 100.);
                        if w.after + w.before > 100. {
                            u.small(format!("Quota finale limitata al {:.1}%.", 100. - w.before));
                        }
                    } else {
                        u.small("Solo pulizia, senza retrarre il filamento.");
                    }
                    u.checkbox(&mut w.role_speed, "Usa la velocità di stampa precedente");
                    if !w.role_speed {
                        number(
                            u,
                            "Velocità",
                            &mut w.speed.value,
                            if w.speed.percent { "%" } else { " mm/s" },
                            0.,
                            5000.,
                        );
                        u.checkbox(&mut w.speed.percent, "In percentuale della velocità XY");
                        u.small("Velocità minima di pulizia 10 mm/s.");
                    }
                });
            }
            if !r.enabled() {
                u.small("Imposta una lunghezza positiva per attivare la retrazione.");
            }
        }
        if !r.enabled() {
            return;
        }
        if !r.firmware && r.pulls_filament() {
            number(
                u,
                "Velocità di retrazione",
                &mut r.speed,
                " mm/s",
                0.01,
                5000.,
            );
            number(
                u,
                "Velocità di ripristino",
                &mut r.restart_speed,
                " mm/s",
                0.,
                5000.,
            );
            u.small("A zero usa la velocità di retrazione.");
            number(
                u,
                "Extra al riavvio",
                &mut r.restart_extra,
                " mm",
                f64::NEG_INFINITY,
                f64::INFINITY,
            );
        }
        number(
            u,
            "Spostamento minimo",
            &mut r.minimum,
            " mm",
            0.,
            f64::INFINITY,
        );
        u.checkbox(&mut r.layer_change, "Forza al cambio di strato");
        u.checkbox(&mut r.reduce_infill, "Riduci le retrazioni nel riempimento");
        if !r.pulls_filament() {
            return;
        }
        u.separator();
        number(u, "Sollevamento Z", &mut r.hop, " mm", 0., 5.);
        if r.hop > 0. {
            u.horizontal_wrapped(|u| {
                for (kind, label) in [
                    (Hop::Auto, "Automatico"),
                    (Hop::Normal, "Verticale"),
                    (Hop::Slope, "Inclinato"),
                    (Hop::Spiral, "Spirale"),
                ] {
                    u.selectable_value(&mut r.kind, kind, label);
                }
            });
            if r.kind != Hop::Normal {
                number(u, "Inclinazione", &mut r.slope, "°", 1., 90.);
            }
            number(u, "Da quota Z", &mut r.above, " mm", 0., f64::INFINITY);
            number(u, "Fino a quota Z", &mut r.below, " mm", 0., f64::INFINITY);
            u.small("Il limite superiore a zero lascia tutte le quote disponibili.");
            for (scope, label) in [
                (Surfaces::All, "Tutte le superfici"),
                (Surfaces::Bottom, "Solo primo strato"),
                (Surfaces::Top, "Solo superfici superiori"),
                (Surfaces::Both, "Primo strato e superfici superiori"),
            ] {
                u.radio_value(&mut r.surfaces, scope, label);
            }
        }
    });
}
