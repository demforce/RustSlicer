use eframe::egui as ui;
use orca_rust_core::mesh::{Mesh, SeamBox, SeamTarget};
use orca_rust_desktop::Session;

pub fn color(target: SeamTarget) -> ui::Color32 {
    match target {
        SeamTarget::Left | SeamTarget::Center | SeamTarget::Right => ui::Color32::GOLD,
        SeamTarget::Enforced => ui::Color32::LIGHT_GREEN,
        SeamTarget::Blocked => ui::Color32::LIGHT_RED,
        SeamTarget::Neutral => ui::Color32::LIGHT_BLUE,
    }
}

fn rear(mesh: &Mesh) -> SeamBox {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for v in mesh.triangles().iter().flatten() {
        for i in 0..3 {
            lo[i] = lo[i].min(v[i]);
            hi[i] = hi[i].max(v[i]);
        }
    }
    let x = lo[0].midpoint(hi[0]);
    let dx = (hi[0] - lo[0]) * 0.15;
    SeamBox {
        target: SeamTarget::Center,
        min: [x - dx, hi[1] - (hi[1] - lo[1]) * 0.25, lo[2]],
        max: [x + dx, (hi[1] + 1.).min(1e6), hi[2]],
    }
}

pub fn controls(
    u: &mut ui::Ui,
    session: &mut Session,
    draft: &mut Option<Vec<SeamBox>>,
) -> Result<bool, String> {
    let Some(mesh) = session.source_mesh() else {
        return Ok(false);
    };
    let boxes = draft.get_or_insert_with(|| mesh.seam_boxes().map(|(spec, _)| spec).collect());
    u.small("Coordinate XYZ del modello in mm, prima delle rotazioni. I punti precisi hanno precedenza sulle zone. A parità di priorità vince il primo volume. Per conservare i volumi applicati usa Salva nuovo 3MF.");
    u.small("Sinistra e destra indicano inizio e fine del tratto in senso antiorario.");
    u.small("Preferisci attira la giunzione nella zona. Evita la sposta fuori quando possibile. Neutra annulla le preferenze dei volumi successivi nella stessa zona.");
    let mut remove = None;
    let mut promote = None;
    for (i, spec) in boxes.iter_mut().enumerate() {
        u.push_id(i, |u| {
            u.separator();
            u.horizontal_wrapped(|u| {
                u.colored_label(
                    color(spec.target),
                    ui::RichText::new(format!("Volume {}", i + 1)).strong(),
                );
                if i > 0 && u.small_button("Sposta su").clicked() {
                    promote = Some(i)
                }
                if u.small_button("Rimuovi").clicked() {
                    remove = Some(i)
                }
            });
            u.horizontal_wrapped(|u| {
                for (target, name) in [
                    (SeamTarget::Left, "Sinistra"),
                    (SeamTarget::Center, "Centro"),
                    (SeamTarget::Right, "Destra"),
                    (SeamTarget::Enforced, "Preferisci"),
                    (SeamTarget::Blocked, "Evita"),
                    (SeamTarget::Neutral, "Neutra"),
                ] {
                    u.selectable_value(&mut spec.target, target, name);
                }
            });
            ui::Grid::new("coords").show(u, |u| {
                u.label("Asse");
                u.label("Min");
                u.label("Max");
                u.end_row();
                for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
                    u.label(*axis);
                    for limits in [&mut spec.min, &mut spec.max] {
                        u.add(
                            ui::DragValue::new(&mut limits[i])
                                .speed(0.1)
                                .range(-1e6..=1e6),
                        );
                    }
                    u.end_row();
                }
            });
        });
    }
    if let Some(i) = remove {
        boxes.remove(i);
    } else if let Some(i) = promote {
        boxes.swap(i - 1, i);
    }
    if u.button("Aggiungi volume").clicked() {
        boxes.push(rear(mesh));
    }
    if boxes
        .iter()
        .copied()
        .ne(mesh.seam_boxes().map(|(spec, _)| spec))
    {
        u.small("Modifiche da applicare prima di affettare.");
        if u.button("Applica e mostra sul modello").clicked() {
            session.set_seam_boxes(boxes)?;
            return Ok(true);
        }
        if u.small_button("Annulla modifiche").clicked() {
            *draft = None;
        }
    }
    Ok(false)
}
