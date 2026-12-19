use eframe::egui as ui;
use orca_rust_core::cooling::Cooling;

fn value<T: ui::emath::Numeric>(u: &mut ui::Ui, name: &str, x: &mut T, min: f64, max: f64) {
    u.horizontal_wrapped(|u| {
        u.label(name);
        u.add(
            ui::DragValue::new(x)
                .range(min..=max)
                .speed(if T::INTEGRAL { 1. } else { 0.1 }),
        );
    });
}

pub fn controls(u: &mut ui::Ui, c: &mut Cooling) {
    u.collapsing("Raffreddamento e ventilazione", |u| {
        u.collapsing("Ventola ausiliaria al cambio strato", |u| {
            u.small("Questi valori regolano la rampa solo nei profili con uno script compatibile. La velocità finale è condivisa con il controllo automatico.");
            value(u, "Strati iniziali", &mut c.auxiliary_first_layers, 0., 1000.);
            value(u, "Velocità iniziale (%)", &mut c.auxiliary_first_speed, 0., 100.);
            value(u, "Strato a piena velocità", &mut c.auxiliary_full_layer, 0., 1000.);
            value(u, "Velocità finale (%)", &mut c.auxiliary_speed, 0., 100.);
        });
        u.checkbox(&mut c.enabled, "Raffreddamento automatico nel G-code simulato");
        if !c.enabled {
            return;
        }
        value(
            u,
            "Strati a velocità crescente",
            &mut c.ramp_layers,
            0.,
            100000.,
        );
        u.checkbox(&mut c.slow, "Rallenta gli strati brevi");
        if c.slow {
            value(u, "Velocità minima (mm/s)", &mut c.min_speed, 0., 5000.);
            u.checkbox(
                &mut c.keep_outer,
                "Mantieni la velocità delle pareti esterne",
            );
        }
        u.strong("Ventola del pezzo");
        value(u, "Tempo minimo strato (s)", &mut c.seconds, 0., 1000.);
        value(u, "Ventola al massimo (%)", &mut c.max, 0., 100.);
        value(
            u,
            "Soglia di attivazione (s)",
            &mut c.fan_seconds,
            0.,
            1000.,
        );
        value(u, "Ventola al minimo (%)", &mut c.min, 0., 100.);
        u.checkbox(&mut c.always_on, "Mantieni il minimo sugli strati lunghi");
        value(u, "Soglia PWM (%)", &mut c.min_pwm, 0., 100.);
        u.collapsing("Tempi di risposta della ventola", |u| {
            for (name, value) in [
                ("Anticipo", &mut c.advance),
                ("Impulso iniziale", &mut c.kickstart),
            ] {
                u.horizontal_wrapped(|u| {
                    u.label(name);
                    u.add(
                        ui::DragValue::new(value)
                            .speed(0.01)
                            .range(0.0..=f64::MAX)
                            .suffix(" s")
                            .clamp_existing_to_range(false),
                    );
                });
            }
            u.add_enabled_ui(c.advance != 0., |u| {
                u.checkbox(&mut c.overhangs_only, "Anticipa solo sulle pareti a sbalzo");
            });
            u.small("Zero disattiva la funzione. Il calcolo considera i movimenti lineari e ignora la durata degli archi.");
        });
        value(
            u,
            "Primi strati senza ventola",
            &mut c.off_layers,
            0.,
            1000.,
        );
        if c.off_layers == 0 {
            value(u, "Primo strato (%)", &mut c.first, -1., 100.);
        }
        value(
            u,
            "Piena velocità dallo strato",
            &mut c.full_layer,
            0.,
            1000.,
        );
        u.small(
            "−1 usa la regolazione automatica. Zero spegne la ventola per il tratto selezionato.",
        );
        u.checkbox(&mut c.bridges, "Ventilazione per ponti e sbalzi");
        if c.bridges {
            ui::ComboBox::from_label("Soglia di sbalzo")
                .selected_text(format!("{}%", c.threshold))
                .show_ui(u, |u| {
                    for t in Cooling::THRESHOLDS {
                        u.selectable_value(&mut c.threshold, t, format!("{t}%"));
                    }
                });
            value(u, "Ponti e sbalzi (%)", &mut c.overhang, 0., 100.);
            value(u, "Ponti interni (%)", &mut c.internal, -1., 100.);
        }
        value(u, "Interfaccia supporti (%)", &mut c.interface, -1., 100.);
        value(u, "Stiratura (%)", &mut c.ironing, -1., 100.);
        u.checkbox(&mut c.auxiliary, "Ventola ausiliaria");
        if c.auxiliary {
            value(
                u,
                "Velocità ausiliaria (%)",
                &mut c.auxiliary_speed,
                0.,
                100.,
            );
        }
        u.checkbox(&mut c.filtration, "Stampante con filtro aria");
        if c.filtration {
            u.checkbox(&mut c.filter, "Attiva filtrazione");
            if c.filter {
                u.checkbox(&mut c.during, "Durante la stampa");
                if c.during {
                    value(u, "Estrazione in stampa (%)", &mut c.during_speed, 0., 100.);
                }
                u.checkbox(&mut c.after, "A fine stampa");
                if c.after {
                    value(u, "Estrazione finale (%)", &mut c.after_speed, 0., 100.);
                }
            }
        }
    });
}
