use eframe::egui as ui;
use orca_rust_core::support::{BasePattern, Interface, Support, Tree, TreeStyle};

fn distance(u: &mut ui::Ui, name: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>) {
    u.horizontal(|u| {
        u.label(name);
        u.add(ui::DragValue::new(v).speed(0.05).range(range).suffix(" mm"));
    });
}

fn branches(u: &mut ui::Ui, tree: &mut Tree) {
    u.horizontal_wrapped(|u| {
        for (style, label) in [
            (TreeStyle::Organic, "Organico"),
            (TreeStyle::Slim, "Snello"),
            (TreeStyle::Strong, "Robusto"),
            (TreeStyle::Hybrid, "Ibrido"),
        ] {
            u.selectable_value(&mut tree.style, style, label);
        }
    });
    let organic = tree.style == TreeStyle::Organic;
    let (angle, diameter, spacing) = if organic {
        (
            &mut tree.organic_angle,
            &mut tree.organic_diameter,
            &mut tree.organic_distance,
        )
    } else {
        (&mut tree.angle, &mut tree.diameter, &mut tree.distance)
    };
    u.add(ui::Slider::new(angle, 0.0..=60.).text("Inclinazione max °"));
    if organic {
        u.add(ui::Slider::new(&mut tree.slow_angle, 10.0..=85.).text("Preferita °"));
        u.add(ui::Slider::new(&mut tree.top_rate, 5.0..=100.).text("Densità punte %"));
        distance(u, "Diametro punta", &mut tree.tip, 0.1..=100.);
    }
    distance(u, "Diametro ramo", diameter, 1.0..=10.);
    distance(u, "Distanza rami", spacing, 1.0..=10.);
    u.add(ui::Slider::new(&mut tree.taper, 0.0..=15.).text("Allargamento °"));
    u.add(ui::Slider::new(&mut tree.walls, 0..=2).text("Pareti ramo"));
    u.small("0 sceglie una o due pareti in base alla sezione.");
    if !organic {
        u.checkbox(&mut tree.auto_brim, "Bordo automatico");
        if !tree.auto_brim {
            distance(u, "Larghezza bordo", &mut tree.brim, 0.0..=100.);
        }
    }
}

pub fn controls(
    u: &mut ui::Ui,
    s: &mut Support,
    ratios: bool,
    ironing_speed: &mut f64,
    nozzle: f64,
) {
    u.collapsing("Supporti", |u| {
        u.checkbox(&mut s.enabled, "Genera supporti");
        u.collapsing("Raft", |u| {
            u.add(ui::Slider::new(&mut s.raft_layers, 0..=100).text("Strati"));
            if s.raft_layers == 0 {
                u.small("0 disattiva il raft.");
                return;
            }
            distance(u, "Espansione raft", &mut s.raft_expansion, 0.0..=100.);
            distance(u, "Distanza dal modello", &mut s.raft_gap, 0.0..=100.);
            u.checkbox(&mut s.independent_height, "Distanza Z indipendente");
            if s.top_gap == 0. {
                u.small("Con distanza Z superiore impostata a 0 il modello tocca il raft.");
            } else if !s.independent_height {
                u.small("Distanza arrotondata allo strato più vicino.");
            }
        });
        if !s.enabled && s.raft_layers == 0 {
            return;
        }
        if s.enabled {
            u.horizontal(|u| {
                u.selectable_value(&mut s.manual,false,"Automatici");
                u.selectable_value(&mut s.manual,true,"Manuali");
            });
            if s.manual {
                u.small("Usa Dipingi → Supporti sulle superfici inferiori. Restano attivi gli strati iniziali forzati.");
            }
            u.horizontal(|u| {
                u.selectable_value(&mut s.tree.enabled, false, "Normali");
                u.selectable_value(&mut s.tree.enabled, true, "Ad albero");
            });
            if s.tree.enabled {
                branches(u, &mut s.tree);
            } else {
                u.horizontal(|u| {
                    u.selectable_value(&mut s.snug, false, "Griglia");
                    u.selectable_value(&mut s.snug, true, "Aderente");
                });
            }
            u.checkbox(&mut s.plate_only, "Solo dal piatto");
            if s.tree.enabled {
                u.checkbox(&mut s.tree.critical_only, "Solo zone critiche")
                    .on_hover_text("Limita i supporti a sbalzi estesi e punte sottili o sospese. Controlla i ponti in anteprima.");
                distance(
                    u,
                    "Ponte senza supporto",
                    &mut s.tree.max_bridge,
                    0.0..=10000.,
                );
            } else {
                u.checkbox(&mut s.skip_bridges, "Escludi i ponti dai supporti")
                    .on_hover_text("Mantiene i supporti sotto gli angoli liberi e le pareti senza appoggio alle due estremità.");
            }
            u.collapsing("Inclinazione del piatto", |u| {
                u.small("Per individuare gli sbalzi, la rotazione attorno a X sposta la proiezione lungo Y e quella attorno a Y lungo X. Il modello resta fermo.");
                for (value, axis) in s.tilt.iter_mut().zip(["X","Y"]) {
                    u.horizontal(|u| {
                        u.label(format!("Attorno a {axis}"));
                        u.add(ui::DragValue::new(value).speed(0.1).range(-89.0..=89.).suffix("°"));
                    });
                }
                if u.button("Azzera inclinazione").clicked() { s.tilt = [0.;2]; }
            });
            u.checkbox(&mut s.remove_small, "Escludi piccoli sbalzi");
            u.add(ui::Slider::new(&mut s.threshold, 0..=90).text("Soglia °"));
            if s.threshold == 0 {
                u.horizontal(|u| {
                    u.label("Sovrapposizione");
                    u.add(ui::DragValue::new(&mut s.overlap.value).range(0.0..=100.));
                    u.checkbox(&mut s.overlap.percent, "%");
                });
            }
            u.add(
                ui::Slider::new(&mut s.enforce_layers, 0..=5000)
                    .logarithmic(true)
                    .text("Strati forzati"),
            );
            if !s.tree.enabled {
                distance(u, "Espansione", &mut s.expansion, -100.0..=100.);
            }
            distance(u, "Distanza XY", &mut s.xy, 0.0..=10.);
            distance(u, "XY primo strato", &mut s.first_gap, 0.0..=10.);
            distance(u, "Distanza Z inferiore", &mut s.bottom_gap, 0.0..=100.);
        } else {
            u.checkbox(&mut s.snug, "Raft aderente");
        }
        distance(u, "Distanza Z superiore", &mut s.top_gap, 0.0..=100.);
        u.collapsing("Struttura e primo strato", |u| {
            u.label("Motivo della base");
            u.horizontal_wrapped(|u| {
                for (value, label) in [
                    (BasePattern::Default,"Predefinito"),
                    (BasePattern::Rectilinear,"Rettilineo"),
                    (BasePattern::Grid,"Rettilineo alternato"),
                    (BasePattern::Honeycomb,"Nido d’ape"),
                    (BasePattern::Lightning,"Lightning"),
                    (BasePattern::Hollow,"Cavo"),
                ] {
                    u.selectable_value(&mut s.base, value, label);
                }
            });
            if s.tree.enabled && s.base == BasePattern::Default {
                u.checkbox(&mut s.tree.infill, "Riempimento interno dei rami");
            }
            if let Some(warning) = s.base_warning() {
                u.small(warning);
            }
            u.add(ui::Slider::new(&mut s.angle, 0.0..=359.).text("Rotazione °"));
            distance(u, "Spazio tra linee", &mut s.spacing, 0.0..=100.);
            let mut custom = s.width.is_some();
            if u.checkbox(&mut custom, "Larghezza specifica").changed() {
                s.width = custom.then_some(nozzle.max(0.15))
            }
            if let Some(width) = &mut s.width {
                u.horizontal(|u| {
                    u.label("Larghezza");
                    u.add(ui::DragValue::new(width).speed(0.05)
                        .range(orca_rust_core::walls::WallSettings::line_width_range(nozzle))
                        .clamp_existing_to_range(false).suffix(" mm"));
                });
            }
            u.add(ui::Slider::new(&mut s.first_density, 1.0..=100.).text("Densità iniziale %"));
            distance(u, "Espansione iniziale", &mut s.first_expansion, 0.0..=100.);
            u.add(
                ui::Slider::new(&mut s.speed, 1.0..=5000.)
                    .logarithmic(true)
                    .text("Velocità mm/s"),
            );
            if ratios {
                u.add(ui::Slider::new(&mut s.flow, 0.01..=5.).text("Flusso"));
            }
        });
        u.collapsing("Piccoli perimetri dei supporti", |u| {
            distance(u, "Raggio limite", &mut s.small_threshold, 0.0..=10000.);
            u.small("0 disattiva il cambio di velocità.");
            u.horizontal(|u| {
                u.label("Velocità");
                u.add(ui::DragValue::new(&mut s.small_speed.value).range(0.0..=5000.));
                u.checkbox(&mut s.small_speed.percent, "%");
                if !s.small_speed.percent {
                    u.label("mm/s");
                }
            });
            u.small("0 dimezza la velocità della struttura o dell’interfaccia.");
        });
        u.collapsing("Interfacce", |u| {
            if !s.tree.enabled {
                u.checkbox(&mut s.interface_loop, "Anello di contatto dentellato");
            }
            for (pattern, name) in [
                (Interface::Auto, "Automatico"),
                (Interface::Rectilinear, "Rettilineo"),
                (Interface::Interlaced, "Alternato ±45°"),
                (Interface::Concentric, "Concentrico"),
                (Interface::SpiralInset, "Spirale a rientrare"),
                (Interface::Grid, "Griglia"),
            ] {
                u.selectable_value(&mut s.interface, pattern, name);
            }
            u.add(ui::Slider::new(&mut s.top_layers, 0..=100).text("Strati superiori"));
            u.add(ui::Slider::new(&mut s.bottom_layers, -1..=100).text("Strati inferiori"));
            u.small("−1 usa il numero di strati superiori.");
            distance(u, "Spazio superiore", &mut s.interface_spacing, 0.0..=100.);
            distance(u, "Spazio inferiore", &mut s.bottom_spacing, 0.0..=100.);
            u.add(
                ui::Slider::new(&mut s.interface_speed, 1.0..=5000.)
                    .logarithmic(true)
                    .text("Velocità mm/s"),
            );
            if ratios {
                u.add(ui::Slider::new(&mut s.interface_flow, 0.01..=5.).text("Flusso"));
            }
        });
        u.collapsing("Stiratura dei supporti", |u| {
            u.checkbox(&mut s.ironing, "Stira le superfici di contatto");
            if !s.ironing {
                return;
            }
            if s.top_layers == 0 && s.raft_layers == 0 {
                u.small("Attiva almeno uno strato superiore di interfaccia.");
            } else {
                u.small("Gli strati superiori diventano pieni.");
            }
            u.checkbox(&mut s.iron_concentric, "Concentrica");
            u.add(ui::Slider::new(&mut s.iron_flow, 0.1..=100.).text("Flusso %"));
            u.add(ui::Slider::new(&mut s.iron_spacing, 0.05..=1.).text("Passo mm"));
            u.add(
                ui::Slider::new(ironing_speed, 1.0..=5000.)
                    .logarithmic(true)
                    .text("Velocità mm/s"),
            );
            u.small("Velocità condivisa con la stiratura del modello.");
        });
    });
}
