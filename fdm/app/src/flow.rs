use eframe::egui as ui;
use orca_rust_core::flow::{Compensation, Measurements, Pressure, SmallArea};
use std::str::FromStr;

#[derive(Default)]
pub struct Drafts {
    flow: Option<String>,
    pressure: Option<String>,
}

fn table<T: FromStr<Err = String> + ToString + Default>(
    u: &mut ui::Ui,
    active: &mut T,
    draft: &mut Option<String>,
    hint: &str,
) {
    if let Some(text) = draft {
        u.add(
            ui::TextEdit::multiline(text)
                .desired_rows(7)
                .desired_width(210.)
                .hint_text(hint),
        );
        let parsed = text.parse::<T>();
        if let Err(message) = &parsed {
            u.colored_label(ui::Color32::LIGHT_RED, message);
        }
        u.horizontal_wrapped(|u| {
            if u.add_enabled(parsed.is_ok(), ui::Button::new("Applica dati"))
                .clicked()
            {
                *active = parsed.unwrap();
                *draft = None;
            }
            if u.button("Annulla").clicked() {
                *draft = None;
            }
            if u.button("Predefiniti").clicked() {
                *draft = Some(T::default().to_string());
            }
        });
    } else {
        u.monospace(active.to_string().trim());
        if u.button("Modifica dati…").clicked() {
            *draft = Some(active.to_string());
        }
    }
}

pub fn controls(
    u: &mut ui::Ui,
    small: &mut SmallArea,
    pressure: &mut Pressure,
    drafts: &mut Drafts,
) {
    u.collapsing("Flusso nelle aree piccole", |u| {
        u.checkbox(&mut small.enabled, "Compensa i tratti brevi");
        if !small.enabled {
            return;
        }
        u.small("Solo riempimento solido e superfici rettilinee o monotone.");
        u.label("Lunghezza (mm), fattore");
        table::<Compensation>(u, &mut small.model, &mut drafts.flow, "0,0;\n1,0.5;\n8,1;");
        u.small("Flusso applicato con i dati attivi");
        ui::Grid::new("small_flow").show(u, |u| {
            for length in [0.4, 1., 5., 10.] {
                u.label(format!("{length} mm"));
                u.label(format!("{:.2}%", 100. * small.model.factor(length)));
                u.end_row();
            }
        });
    });
    u.collapsing("Pressure advance",|u| {
        u.checkbox(&mut pressure.enabled,"Imposta nel G-code");
        if !pressure.enabled {return;}
        u.horizontal(|u| {
            u.label("Valore base");
            u.add(ui::DragValue::new(&mut pressure.value).range(0.0..=2.).speed(0.001));
        });
        u.checkbox(&mut pressure.adaptive,"Adatta a portata e accelerazione");
        if !pressure.adaptive {return;}
        u.checkbox(&mut pressure.within,"Aggiorna anche nello stesso tratto");
        u.horizontal(|u| {
            u.label("Ponti e sbalzi");
            u.add(ui::DragValue::new(&mut pressure.bridges).range(0.0..=2.).speed(0.001));
        });
        u.small("Zero usa la curva anche sui ponti esterni e sulle pareti a sbalzo.");
        u.label("PA, portata (mm³/s), accelerazione (mm/s²)");
        u.small("Inserisci almeno due portate per accelerazione. Lascia vuoto per usare il valore base.");
        table::<Measurements>(u,&mut pressure.model,&mut drafts.pressure,"0.05,2,500\n0.03,8,500");
    });
}

pub fn rates(u: &mut ui::Ui, cfg: &mut orca_rust_core::rates::Rates) {
    u.collapsing("Velocità delle pareti e variazione di portata", |u| {
        u.checkbox(&mut cfg.resonance, "Evita la risonanza sulle pareti esterne");
        u.add_enabled_ui(cfg.resonance, |u| {
            u.horizontal_wrapped(|u| {
                u.label("Minimo");
                u.add(ui::DragValue::new(&mut cfg.min).range(0.01..=cfg.max).suffix(" mm/s"));
                u.label("Massimo");
                u.add(ui::DragValue::new(&mut cfg.max).range(cfg.min..=5000.).suffix(" mm/s"));
            });
            u.small("Nella metà superiore dell’intervallo la velocità sale al massimo, anche oltre il limite di portata del filamento.");
        });
        u.separator();
        u.horizontal_wrapped(|u| {
            u.label("Variazione massima di portata");
            u.add(ui::DragValue::new(&mut cfg.slope).speed(0.1).range(0.0..=f64::MAX).suffix(" mm³/s²"));
        });
        u.small("Zero disattiva la regolazione. Un valore positivo disattiva la conversione in archi.");
        u.add_enabled_ui(cfg.slope > 0., |u| {
            u.horizontal_wrapped(|u| {
                u.label("Lunghezza dei segmenti");
                u.add(ui::DragValue::new(&mut cfg.segment).speed(0.1).range(0.5..=5.).suffix(" mm"));
            });
            u.checkbox(&mut cfg.external_only, "Solo pareti esterne e a sbalzo");
        });
    });
}

pub fn volumetric(u: &mut ui::Ui, cfg: &mut orca_rust_core::rates::Volumetric, maximum: &mut f64) {
    u.collapsing("Portata volumetrica del filamento", |u| {
        u.horizontal_wrapped(|u| {
            u.label("Massimo");
            u.add(ui::DragValue::new(maximum).speed(0.1).range(0.0..=1000.).suffix(" mm³/s"));
        });
        u.small("Zero disattiva il limite fisso. Per i ponti interni a velocità automatica serve un massimo positivo.");
        u.checkbox(&mut cfg.adaptive, "Portata adattiva");
        if !cfg.adaptive { return; }
        u.small("Imposta la velocità a zero in Ponti interni. La portata calcolata non può superare il massimo del filamento. Le velocità esplicite ignorano i coefficienti.");
        u.small("h è l’altezza del cordone, l è la larghezza in mm.");
        ui::Grid::new("volumetric_coefficients").num_columns(2).show(u, |u| {
            for (term, coefficient) in ["h²", "l²", "h × l", "h", "l", "Costante"].into_iter().zip(&mut cfg.coefficients) {
                u.label(term);
                u.add(ui::DragValue::new(coefficient).speed(0.01).max_decimals(8));
                u.end_row();
            }
        });
        if cfg.coefficients == [0.; 6] {
            u.small("Tutti i coefficienti sono nulli. Si usa il massimo fisso.");
        } else if *maximum > 0. {
            u.label("Esempi di portata per sezione");
            for (h, w) in [(0.2, 0.4), (0.4, 0.4)] {
                let limit = cfg.limit(h, w, *maximum);
                if limit > 0. {
                    u.monospace(format!("{h} × {w} mm   {limit:.3} mm³/s"));
                } else {
                    u.colored_label(ui::Color32::LIGHT_RED, format!("{h} × {w} mm   Portata non valida"));
                }
            }
        }
    });
}
