//! Plate overlays for independent heads. The preview mirrors existing paths,
//! keeping E, retractions and motion estimates on the primary only.
use eframe::egui as ui;
use orca_rust_core::{
    profile::{
        Profile,
        heads::{Kind, Plan, Zone},
    },
    slice::Volume,
};

fn color(theme: &str, kind: Kind) -> ui::Color32 {
    // PartPlate.cpp, order: copy, mirror, clearance, advisory margin.
    let colors = match theme {
        "deuteranopia" => [
            [0, 114, 178, 128],
            [240, 228, 66, 128],
            [51, 26, 204, 166],
            [204, 121, 167, 115],
        ],
        "tritanopia" => [
            [213, 94, 0, 128],
            [204, 121, 167, 128],
            [217, 26, 26, 140],
            [0, 179, 153, 115],
        ],
        "high_contrast" => [
            [0, 153, 255, 166],
            [255, 153, 0, 166],
            [255, 0, 0, 191],
            [0, 255, 51, 153],
        ],
        _ => [
            [86, 180, 233, 56],
            [230, 159, 0, 56],
            [217, 26, 26, 102],
            [77, 230, 51, 51],
        ],
    };
    let [r, g, b, a] = colors[match kind {
        Kind::Copy => 0,
        Kind::Mirror => 1,
        Kind::Collision => 2,
        Kind::Margin => 3,
    }];
    ui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn overlay<'a>(
    p: &ui::Painter,
    plan: Option<&'a Plan>,
    project: impl Fn(f64, f64, f64) -> ui::Pos2,
) -> Vec<&'a Zone> {
    let mut copies = vec![];
    let Some(plan) = plan else { return copies };
    for zone in &plan.layout.zones {
        let a = zone.area.min();
        let b = zone.area.max();
        let points = vec![
            project(a.x, a.y, 0.),
            project(a.x, b.y, 0.),
            project(b.x, b.y, 0.),
            project(b.x, a.y, 0.),
        ];
        p.add(ui::Shape::convex_polygon(
            points,
            color(&plan.theme, zone.kind),
            ui::Stroke::NONE,
        ));
        if let Some(head) = zone.head {
            let kind = if zone.kind == Kind::Copy {
                "Copia"
            } else {
                "Specchio"
            };
            p.text(
                project(a.x, b.y, 0.) + ui::vec2(6., 6.),
                ui::Align2::LEFT_TOP,
                format!("T{head} · {kind}"),
                ui::FontId::proportional(13.),
                ui::Color32::WHITE,
            );
            copies.push(zone);
        }
    }
    copies
}

pub fn selector(u: &mut ui::Ui, selected: &mut Option<usize>, count: usize) {
    ui::ComboBox::from_label("Estrusore per il filamento 1")
        .selected_text(selected.map_or_else(|| "Scegli".into(), |id| format!("{id} di {count}")))
        .show_ui(u, |u| {
            u.selectable_value(selected, None, "Nessuna assegnazione");
            for id in 1..=count {
                u.selectable_value(selected, Some(id), id.to_string());
            }
        });
}

pub fn panel(
    u: &mut ui::Ui,
    draft: &mut Profile,
    volume: Volume,
) -> Result<Option<&'static str>, String> {
    let plan = draft.head_plan(volume)?;
    let count = draft.tool_count();
    let assignment = draft.assigned_tool();
    let mut key = None;
    let mut change = |k: &'static str, v: &str| -> Result<(), String> {
        draft.edit_project(k, v)?;
        key = Some(k);
        Ok(())
    };
    if !plan.enabled && (2..=10).contains(&count) {
        let mut selected = assignment;
        selector(u, &mut selected, count);
        if selected != assignment {
            change(
                "filament_map",
                &selected.map_or_else(String::new, |id| format!("[{id}]")),
            )?;
        }
    }
    let mut enabled = plan.enabled;
    if u.checkbox(&mut enabled, "Attiva teste indipendenti IMEX")
        .changed()
    {
        change("is_imex", if enabled { "true" } else { "false" })?;
    }
    if enabled {
        let mut mode = plan.mode.clone();
        ui::ComboBox::from_label("Modalità del piatto")
            .selected_text(&mode)
            .show_ui(u, |u| {
                u.selectable_value(&mut mode, "primary".into(), "primary");
                for (i, row) in plan.modes.iter().enumerate() {
                    if row.name.is_empty()
                        || row.name == "primary"
                        || plan.modes[..i].iter().any(|m| m.name == row.name)
                    {
                        continue;
                    }
                    u.selectable_value(
                        &mut mode,
                        row.name.clone(),
                        format!("{} · {}", row.name, row.roster),
                    );
                }
            });
        if mode != plan.mode {
            let mut field = Profile::default();
            field.put("imex_parallel_mode", &mode);
            change(
                "imex_parallel_mode",
                &field.value("imex_parallel_mode").unwrap(),
            )?;
        }
        let mut theme = plan.theme.as_str();
        ui::ComboBox::from_label("Colori delle zone")
            .selected_text(theme)
            .show_ui(u, |u| {
                for option in ["standard", "deuteranopia", "tritanopia", "high_contrast"] {
                    u.selectable_value(&mut theme, option, option);
                }
            });
        if theme != plan.theme {
            change("imex_viz_theme", &format!(r#""{theme}""#))?;
        }
        u.label(format!(
            "Griglia {} × {} · Principale T{}",
            plan.grid[0], plan.grid[1], plan.primary
        ));
        if let Some(area) = plan.layout.available {
            u.label(format!(
                "Area disponibile {:.1} × {:.1} mm",
                area.width(),
                area.height()
            ));
        }
        let links = plan
            .slots
            .iter()
            .map(|(h, s)| format!("T{h} → F{s}"))
            .collect::<Vec<_>>()
            .join("   ");
        u.small(links);
        for warning in plan.warnings {
            u.colored_label(ui::Color32::YELLOW, warning);
        }
        u.small("Applica il profilo e centra il modello. La simulazione calcola i percorsi della testa principale. Le altre copie sono proiezioni grafiche.");
    }
    let mut parallel = plan.parallel;
    if u.checkbox(&mut parallel, "Usa esclusioni per teste parallele")
        .changed()
    {
        change(
            "support_parallel_printheads",
            if parallel { "true" } else { "false" },
        )?;
    }
    if parallel {
        let mut count = plan.count;
        if u.add(ui::Slider::new(&mut count, 1..=4).text("Teste attive"))
            .changed()
        {
            change("parallel_printheads_count", &count.to_string())?;
        }
        u.small(
            plan.exclusion
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("Nessuna esclusione dedicata."),
        );
    }
    Ok(key)
}
