use eframe::egui as ui;
use orca_rust_core::job::Infill;
use orca_rust_core::rotation::Templates;
use orca_rust_core::solid_layers::SolidLayers;
use orca_rust_core::surface::{
    BridgeFilter, Center, Counterbore, Face, GapTarget, Ironing, Order, Pattern, Plane, Surface,
    VerticalShell, Zag,
};

pub const CURVES: [(Plane, &str); 3] = [
    (Plane::Hilbert, "Curva di Hilbert"),
    (Plane::Archimedean, "Corde di Archimede"),
    (Plane::Octagram, "Spirale a otto punte"),
];

fn zag_controls(u: &mut ui::Ui, pattern: Infill, z: &mut Zag) {
    u.checkbox(&mut z.mirror, "Specchia il riempimento sull’asse Y");
    if pattern != Infill::ZigZag {
        u.add(
            ui::Slider::new(&mut z.shift, 0.0..=10.)
                .suffix(" mm")
                .text("Passo di traslazione"),
        );
    }
    if pattern == Infill::LockedZag {
        u.add(
            ui::Slider::new(&mut z.skin_depth, 0.0..=100.)
                .suffix(" mm")
                .text("Fascia esterna"),
        );
        u.add(
            ui::Slider::new(&mut z.lock_depth, 0.0..=100.)
                .suffix(" mm")
                .text("Sovrapposizione"),
        );
        for (label, rows) in [("Fascia esterna", &mut z.skin), ("Nucleo", &mut z.skeleton)] {
            u.label(label);
            u.add(
                ui::Slider::new(&mut rows.density, 0.0..=100.)
                    .suffix("%")
                    .text("Densità"),
            );
            u.horizontal(|u| {
                u.label("Larghezza");
                u.add(
                    ui::DragValue::new(&mut rows.width.value)
                        .range(0.0..=1000.)
                        .speed(if rows.width.percent { 1. } else { 0.01 }),
                );
                u.radio_value(&mut rows.width.percent, true, "% ugello");
                u.radio_value(&mut rows.width.percent, false, "mm");
            });
        }
    }
}

fn pattern(u: &mut ui::Ui, value: &mut Pattern) {
    let choices = [
        (Pattern::Monotonic, "Monotono"),
        (Pattern::MonotonicLine, "Linee monotone"),
        (Pattern::Rectilinear, "Rettilineo"),
        (Pattern::Aligned, "Rettilineo allineato"),
        (Pattern::Concentric, "Concentrico"),
        (Pattern::SpiralInset, "Spirale a rientrare"),
    ];
    let choices = choices
        .into_iter()
        .chain(CURVES.map(|(p, label)| (Pattern::Plane(p), label)));
    let name = choices.clone().find(|x| x.0 == *value).unwrap().1;
    ui::ComboBox::from_label("Motivo")
        .selected_text(name)
        .show_ui(u, |u| {
            for (v, s) in choices {
                u.selectable_value(value, v, s);
            }
        });
}

fn face(u: &mut ui::Ui, face: &mut Face, direction: &mut Option<f64>, min: f64) {
    pattern(u, &mut face.pattern);
    if matches!(
        face.pattern,
        Pattern::Concentric
            | Pattern::SpiralInset
            | Pattern::Plane(Plane::Archimedean | Plane::Octagram)
    ) {
        u.horizontal_wrapped(|u| {
            for (v, s) in [
                (Order::Default, "Auto"),
                (Order::Inward, "Verso il centro"),
                (Order::Outward, "Verso il bordo"),
            ] {
                u.selectable_value(&mut face.order, v, s);
            }
        });
    }
    if !matches!(face.pattern, Pattern::Concentric | Pattern::SpiralInset) {
        u.horizontal(|u| {
            let mut active = direction.is_some();
            if u.checkbox(&mut active, "Angolo fisso").changed() {
                *direction = active.then_some(0.);
            }
            if let Some(angle) = direction {
                u.add(ui::DragValue::new(angle).range(0.0..=360.).suffix("°"));
            }
        });
    }
    u.add(ui::Slider::new(&mut face.density, min..=100.).text("Densità %"));
    u.horizontal(|u| {
        u.label("Guscio minimo");
        u.add(
            ui::DragValue::new(&mut face.thickness)
                .speed(0.05)
                .range(0.0..=1000.)
                .suffix(" mm"),
        );
    });
}

pub fn controls(
    u: &mut ui::Ui,
    s: &mut Surface,
    other_ratios: bool,
    process: orca_rust_core::job::Process,
) {
    if [s.top.pattern, s.bottom.pattern]
        .iter()
        .any(|p| matches!(p, Pattern::Plane(_)))
    {
        u.label("Origine del motivo delle superfici");
        u.horizontal_wrapped(|u| {
            for (center, label) in [
                (Center::Surface, "Per superficie"),
                (Center::Model, "Per modello"),
                (Center::Assembly, "Intero assieme"),
            ] {
                u.selectable_value(&mut s.center, center, label);
            }
        });
    }
    u.label("Rinforzo delle pareti inclinate");
    u.horizontal_wrapped(|u| {
        for (mode, label) in [
            (VerticalShell::None, "Nessuno"),
            (VerticalShell::Critical, "Solo zone critiche"),
            (VerticalShell::Moderate, "Moderato"),
            (VerticalShell::All, "Completo"),
        ] {
            u.selectable_value(&mut s.vertical_shell, mode, label);
        }
    });
    if s.vertical_shell == VerticalShell::None {
        u.label("Controlla in anteprima che le superfici inclinate abbiano appoggio sufficiente.");
    }
    u.collapsing("Profilo Z", |u| {
        let c=&mut s.contour;
        u.checkbox(&mut c.enabled, "Segui in Z le superfici inclinate");
        if c.enabled {
            u.small("Dal secondo strato modifica il piano di sezione e le quote di pareti, superfici superiori e stiratura. Disattivato in modalità vaso.");
            u.horizontal_wrapped(|u| {
                u.label("Spessore minimo");
                u.add(ui::DragValue::new(&mut c.minimum).range(0.0..=100.).speed(0.005).suffix(" mm"));
            });
            u.add(ui::Slider::new(&mut c.wall_angle,0.0..=90.).suffix("°").text("Riduci il bordo oltre"));
            u.small("0° disattiva la correzione del bordo della parete.");
            u.checkbox(&mut c.fixed_direction,"Non alternare la direzione del riempimento");
        }
    });
    u.collapsing("Superficie superiore", |u| {
        face(u, &mut s.top, &mut s.top_angle, 0.);
        if s.top.pattern == Pattern::Plane(Plane::Archimedean) && s.top.order == Order::Default {
            u.checkbox(
                &mut s.calibration_order,
                "Spirale centrale per ultima (calibrazione flusso)",
            );
        }
        u.horizontal(|u| {
            u.label("Espansione");
            u.add(
                ui::DragValue::new(&mut s.top_expansion)
                    .range(0.0..=1000.)
                    .speed(0.05)
                    .suffix(" mm"),
            );
        });
        if s.top_expansion > 0. {
            u.horizontal(|u| {
                u.label("Margine dalle pareti");
                u.add(
                    ui::DragValue::new(&mut s.expansion_margin)
                        .range(0.0..=10.)
                        .speed(0.05)
                        .suffix(" mm"),
                );
            });
            u.label("Espandi verso");
            for (direction, label) in [
                (Order::Default, "Entrambe le direzioni"),
                (Order::Inward, "Interno dei fori"),
                (Order::Outward, "Esterno del contorno"),
            ] {
                u.radio_value(&mut s.expansion_direction, direction, label);
            }
        }
    });
    u.collapsing("Superficie inferiore", |u| {
        face(u, &mut s.bottom, &mut s.bottom_angle, 10.)
    });
    u.collapsing("Linee e ancoraggi del riempimento", |u| {
        match process.pattern {
            pattern if pattern.zag() => zag_controls(u, pattern, &mut s.zag),
            Infill::Honeycomb3D => {
                u.checkbox(&mut s.infill_complete_top, "Chiudi le celle superiori")
                    .on_hover_text("Aggiunge una trama fitta sulle facce orizzontali delle celle del nido d’ape 3D.");
            }
            Infill::Lightning => {
                u.small("I rami sostengono le coperture interne. Gli angoli si misurano dalla verticale.");
                for (value, label) in [
                    (&mut s.lightning.overhang, "Sbalzo"),
                    (&mut s.lightning.prune, "Potatura"),
                    (&mut s.lightning.straightening, "Raddrizzamento"),
                ] {
                    u.add(ui::Slider::new(value, 5.0..=85.).suffix("°").text(label));
                }
            }
            Infill::LateralLattice => {
                for (i, angle) in s.lateral_lattice_angles.iter_mut().enumerate() {
                    u.add(ui::Slider::new(angle, -75.0..=75.).suffix("°")
                        .text(format!("Inclinazione {} da Z", i + 1)));
                }
            }
            Infill::LateralHoneycomb => {
                u.add(ui::Slider::new(&mut s.infill_overhang_angle, 15.0..=75.).suffix("°")
                    .text("Angolo di sbalzo"));
            }
            _ => {}
        }
        if process.pattern.supports_adaptive_density() {
            use orca_rust_core::surface::{DensityMode::*, Gradient::*};
            let a = &mut s.adaptive;
            let modes = [
                (Disabled, "Disattivata"), (DistanceWarp, "Deformazione per distanza"),
                (SmoothBlend, "Fusione graduale"), (SteppedShells, "Gusci a gradini"),
                (Lobes, "Lobi"), (NormalZ, "Normale Z"), (NormalY, "Normale Y"), (NormalX, "Normale X")
            ];
            ui::ComboBox::from_label("Densità adattiva")
                .selected_text(modes.iter().find(|m| m.0 == a.mode).unwrap().1)
                .show_ui(u, |u| {
                    for (mode, label) in modes { u.selectable_value(&mut a.mode, mode, label); }
                });
            if a.mode != Disabled {
                u.small("La densità sparsa si applica alla superficie. Il gradiente controlla la variazione verso il centro.");
                u.add(ui::Slider::new(&mut a.interior, 1.0..=100.).suffix("%").text("Densità interna"));
                u.horizontal_wrapped(|u| {
                    for (g, label) in [(Linear, "Lineare"), (Quadratic, "Quadratico"), (Exponential, "Esponenziale")] {
                        u.selectable_value(&mut a.gradient, g, label);
                    }
                });
            }
        }
        if process.pattern == Infill::Gyroid && s.adaptive.mode == orca_rust_core::surface::DensityMode::Disabled {
            u.checkbox(&mut s.gyroid_optimized, "Ottimizzazione Z del giroide (sperimentale)")
                .on_hover_text("Riduce il periodo verticale del giroide a bassa densità. La fase e le curve cambiano anche quando il periodo rimane invariato.");
        }
        u.checkbox(&mut s.align_to_model, "Allinea il riempimento al modello")
            .on_hover_text("Aggiunge la rotazione sul piatto alle direzioni del riempimento, della stiratura e dei ponti con angolo assoluto. Le rotazioni della geometria non modificano le direzioni.");
        u.checkbox(&mut s.separated_infills, "Centra il riempimento su ogni corpo")
            .on_hover_text("Le parti separate hanno origini indipendenti. Le isole che si uniscono su altri strati condividono la stessa origine. Il concentrico segue sempre il contorno.");
        u.add_enabled(!process.pattern.zag() && process.pattern != Infill::Line,
            ui::Slider::new(&mut s.multiline, 1..=10).text("Linee per gruppo"))
            .on_disabled_hover_text("I motivi a zig zag e Linea usano passate singole.");
        u.add_enabled((1..100).contains(&process.density) && process.pattern.supports_smoothing(s.multiline),
            ui::Slider::new(&mut s.smooth_factor, 0.0..=100.).text("Arrotondamento %")
        ).on_disabled_hover_text("Attivo per Fulmine, tratteggio incrociato, nido d’ape piano e 3D, concentrico, Hilbert, spirale a otto punte e per gruppi di almeno due linee di griglia, triangoli, tri-esagono e cubico con densità tra 0 e 100%.");
        for (label, length) in [
            ("Ancoraggio a un estremo", &mut s.anchor),
            ("Lunghezza massima", &mut s.anchor_max),
        ] {
            u.label(label);
            u.horizontal(|u| {
                let max = if length.percent { f64::from(f32::MAX) } else { 1000. };
                u.add(ui::DragValue::new(&mut length.value)
                    .range(0.0..=max)
                    .speed(if length.percent { 1. } else { 0.1 }));
                u.radio_value(&mut length.percent, true, "% passo");
                if u.radio_value(&mut length.percent, false, "mm").changed() {
                    length.value = length.value.min(1000.);
                }
            });
        }
        u.small("Sotto 0,05 mm il massimo disattiva gli ancoraggi. I motivi incrociati possono ancora unire estremi vicini.");
    });
    u.collapsing("Combinazione del riempimento", |u| {
        u.checkbox(&mut s.combine, "Combina più strati");
        u.add_enabled_ui(s.combine, |u| {
            u.label("Altezza massima combinata");
            u.horizontal(|u| {
                let height = &mut s.combine_height;
                u.add(
                    ui::DragValue::new(&mut height.value)
                        .range(0.0..=1000.)
                        .speed(if height.percent { 1. } else { 0.01 }),
                );
                u.radio_value(&mut height.percent, true, "% ugello");
                u.radio_value(&mut height.percent, false, "mm");
            });
            u.small(
                "Zero usa il diametro dell'ugello. Con densità 100% si combina il solido interno.",
            );
        });
    });
    u.collapsing("Solido interno e sovrapposizioni", |u| {
        pattern(u, &mut s.internal);
        u.checkbox(&mut s.detect_narrow, "Rileva zone solide strette");
        u.horizontal(|u| {
            u.label("Area minima");
            u.add(
                ui::DragValue::new(&mut s.min_sparse_area)
                    .range(0.0..=1e6)
                    .suffix(" mm²"),
            );
        });
        u.label("Sovrapposizione con la parete");
        u.add(ui::Slider::new(&mut s.overlap, 0.0..=100.).text("Interno %"));
        u.add(ui::Slider::new(&mut s.face_overlap, 0.0..=100.).text("Facce %"));
        u.label("Interstizi dopo il riempimento");
        for (v, label) in [
            (GapTarget::Nowhere, "Disattivati"),
            (GapTarget::TopBottom, "Solo superfici"),
            (GapTarget::Everywhere, "Ovunque"),
        ] {
            u.radio_value(&mut s.gap_target, v, label);
        }
    });
    u.collapsing("Ponti esterni e sbalzi", |u| {
        let b = &mut s.external;
        u.label("Ponti sui fori lamati");
        for (mode, label) in [
            (Counterbore::None, "Disattivati"),
            (Counterbore::Partial, "Parziali"),
            (Counterbore::Sacrificial, "Strato sacrificale"),
        ] {
            u.radio_value(&mut b.counterbore, mode, label);
        }
        match b.counterbore {
            Counterbore::None => {},
            Counterbore::Partial => { u.small("Collega i bordi della lamatura ai lati del foro passante."); },
            Counterbore::Sacrificial => { u.small("Chiude il foro per uno strato. Rimuovi la membrana dopo la stampa."); },
        }
        u.separator();
        u.checkbox(&mut b.thick, "Sezione circolare");
        u.checkbox(&mut b.second, "Secondo strato di ponte esterno");
        u.add(ui::Slider::new(&mut b.density, 10.0..=125.).text("Densità %"));
        u.add(ui::Slider::new(&mut b.angle, 0.0..=180.).text("Angolo °"))
            .on_hover_text("0° per la direzione automatica");
        u.checkbox(&mut s.bridge.relative, "Angoli relativi per tutti i ponti");
        u.add(ui::Slider::new(&mut b.flow, 0.01..=2.).text("Flusso ponti"))
            .on_hover_text("Modifica la sezione del cordone anche sui ponti interni");
        u.horizontal(|u| {
            u.label("Velocità di base");
            u.add(
                ui::DragValue::new(&mut s.bridge.base_speed)
                    .range(1.0..=5000.)
                    .suffix(" mm/s"),
            );
        });
        u.checkbox(&mut b.detect_walls, "Rileva pareti a sbalzo");
        if b.detect_walls {
            u.checkbox(&mut b.extra_perimeters, "Perimetri extra sugli sbalzi")
                .on_hover_text("Estende le pareti verso gli sbalzi ripidi che non possono essere coperti da un ponte.");
            if other_ratios {
                u.add(ui::Slider::new(&mut b.wall_flow, 0.01..=2.).text("Flusso sbalzi"));
            }
        }
        u.checkbox(&mut b.slowdown, "Rallenta sugli sbalzi");
        if b.slowdown {
            u.checkbox(&mut b.curled, "Rallenta sui perimetri arricciati")
                .on_hover_text("Tiene conto del sollevamento stimato degli spigoli sugli strati precedenti.");
            u.small("Dal 10% di sbalzo la velocità varia gradualmente tra le soglie.");
            if !b.curled {
                u.small("Dall’87% al 100% si passa alla velocità dei ponti.");
            }
            for (band, rate) in ["25%", "50%", "75%", "87%"]
                .into_iter()
                .zip(&mut b.speeds)
            {
                u.horizontal(|u| {
                    u.label(band);
                    u.add(
                        ui::DragValue::new(&mut rate.value)
                            .range(0.0..=5000.)
                            .suffix(if rate.percent { " %" } else { " mm/s" }),
                    );
                    u.checkbox(&mut rate.percent, "Relativa");
                });
            }
            u.label("0 usa la velocità di riferimento della parete.");
        }
    });
    u.collapsing("Ponti interni", |u| {
        let b = &mut s.bridge;
        u.label("Filtro dei ponti piccoli");
        u.horizontal_wrapped(|u| {
            for (mode, label) in [
                (BridgeFilter::Standard,"Normale"),
                (BridgeFilter::Limited,"Limitato"),
                (BridgeFilter::None,"Nessuno"),
            ] {
                u.radio_value(&mut b.filter,mode,label);
            }
        }).response.on_hover_text("Riduci il filtro per sostenere anche piccole superfici sopra il riempimento rado. Serve comunque spazio per i cordoni del ponte.");
        u.checkbox(&mut b.thick, "Sezione circolare");
        u.add(ui::Slider::new(&mut b.density, 10.0..=125.).text("Densità %"));
        u.add(ui::Slider::new(&mut b.flow, 0.01..=2.).text("Fattore di flusso"));
        u.checkbox(&mut b.second, "Secondo strato di ponte interno");
        u.checkbox(&mut b.relative, "Angoli relativi per tutti i ponti");
        u.add(ui::Slider::new(&mut b.angle, 0.0..=180.).text("Angolo °"))
            .on_hover_text("0° per la direzione automatica");
        u.horizontal(|u| {
            u.label("Velocità");
            u.add(
                ui::DragValue::new(&mut b.speed.value)
                    .range(0.0..=5000.)
                    .suffix(if b.speed.percent { " %" } else { " mm/s" }),
            );
            u.checkbox(&mut b.speed.percent, "Relativa");
        });
        u.small("Zero usa la portata volumetrica del filamento. Imposta un massimo positivo nella sezione dedicata.");
        if b.speed.percent && b.speed.value != 0. {
            u.horizontal(|u| {
                u.label("Velocità di base");
                u.add(
                    ui::DragValue::new(&mut b.base_speed)
                        .range(1.0..=5000.)
                        .suffix(" mm/s"),
                );
            });
        }
    });
    u.collapsing("Stiratura", |u| {
        for (v, label) in [
            (Ironing::Off, "Disattivata"),
            (Ironing::Top, "Superfici superiori"),
            (Ironing::Topmost, "Ultimo strato"),
            (Ironing::Solid, "Tutti i solidi"),
        ] {
            u.radio_value(&mut s.ironing, v, label);
        }
        if s.ironing != Ironing::Off {
            u.checkbox(&mut s.concentric, "Concentrica");
            u.add(ui::Slider::new(&mut s.flow, 0.0..=100.).text("Flusso %"));
            for (label, value, unit, min, max) in [
                ("Passo", &mut s.spacing, " mm", 0.01, 1.),
                ("Rientro", &mut s.inset, " mm", 0., 100.),
                ("Velocità", &mut s.speed, " mm/s", 1., 5000.),
            ] {
                u.horizontal(|u| {
                    u.label(label);
                    u.add(
                        ui::DragValue::new(value)
                            .range(min..=max)
                            .speed(if max > 100. { 1. } else { 0.01 })
                            .suffix(unit),
                    );
                });
            }
        }
    });
}

pub fn solid_layers(
    u: &mut ui::Ui,
    active: &SolidLayers,
    draft: &mut Option<String>,
) -> Option<SolidLayers> {
    let mut apply = None;
    u.collapsing("Inserisci strati solidi", |u| {
        let text = draft.get_or_insert_with(|| active.as_str().to_owned());
        u.add(ui::TextEdit::singleline(text).hint_text("5#2 oppure 4,9#2,18"));
        u.small("5 riempie ogni quinto strato. 5#2 riempie gli strati 5 e 6, 10 e 11 e così via.                  4,9#2,18 seleziona solo 4, 9, 10 e 18. Il primo strato del modello è 1, anche con il raft.                  Lascia vuoto per disattivare. La modalità vaso ignora questa opzione.");
        if text == active.as_str() {
            return;
        }
        let parsed = text.parse::<SolidLayers>();
        if let Err(message) = &parsed {
            u.colored_label(ui::Color32::LIGHT_RED, message);
        }
        u.horizontal(|u| {
            if u.add_enabled(parsed.is_ok(), ui::Button::new("Applica strati")).clicked() {
                apply = parsed.ok();
                *draft = None;
            }
            if u.button("Annulla").clicked() {
                *draft = None;
            }
        });
    });
    apply
}

pub fn rotations(
    u: &mut ui::Ui,
    active: &Templates,
    draft: &mut Option<[String; 2]>,
) -> Option<Templates> {
    let mut apply = None;
    u.collapsing("Rotazione per strato", |u| {
        let [sparse, solid] = draft.get_or_insert_with(|| {
            [active.sparse.as_str().to_owned(), active.solid.as_str().to_owned()]
        });
        u.label("Riempimento sparso");
        u.add(ui::TextEdit::singleline(sparse).hint_text("0,30,60,90"));
        u.label("Solido e superfici");
        u.add(ui::TextEdit::singleline(solid).hint_text("+5#5"));
        u.small(
            "Usa gradi separati da virgole oppure +5#5 per avanzare di 5° ogni cinque strati. \
             Lascia vuoto per usare gli angoli normali. Gli angoli fissi delle facce hanno precedenza.",
        );
        if sparse == active.sparse.as_str() && solid == active.solid.as_str() {
            return;
        }
        let parsed = sparse.parse().and_then(|sparse| {
            solid.parse().map(|solid| Templates { sparse, solid })
        });
        if let Err(message) = &parsed {
            u.colored_label(ui::Color32::LIGHT_RED, message);
        }
        u.small("Modifiche da applicare");
        u.horizontal(|u| {
            if u.add_enabled(parsed.is_ok(), ui::Button::new("Applica rotazioni")).clicked() {
                apply = parsed.ok();
                *draft = None;
            }
            if u.button("Annulla").clicked() {
                *draft = None;
            }
        });
    });
    apply
}
