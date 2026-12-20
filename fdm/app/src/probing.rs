use eframe::egui as ui;
use orca_rust_core::bed::{BedMesh, Probing};

const COLOR: ui::Color32 = ui::Color32::from_rgb(73, 228, 238);
const MAX_AXIS: u32 = 48;

pub fn controls(u: &mut ui::Ui, cfg: &mut Probing) {
    u.collapsing("Sondaggio adattivo", |u|{
        u.checkbox(&mut cfg.enabled,"Calcola la griglia del piatto");
        if !cfg.enabled {return;}
        u.small("Solo simulazione. Specifica i limiti raggiungibili dalla sonda in mm.");
        ui::Grid::new("probe_bounds").min_col_width(42.).show(u,|u|{
            u.label("mm");
            u.label("X");
            u.label("Y");
            u.end_row();
            for (name,point,min) in [("Min",&mut cfg.min,-99999.),("Max",&mut cfg.max,-99999.),("Passo",&mut cfg.distance,0.)]{
                u.label(name);
                for value in point {u.add(ui::DragValue::new(value).speed(0.1).range(min..=99999.));}
                u.end_row();
            }
        });
        u.horizontal(|u|{
            u.label("Margine");
            u.add(ui::DragValue::new(&mut cfg.margin).speed(0.1).range(-99999.0..=99999.).suffix(" mm"));
        });
        u.small("Il passo minimo è 1 mm. Anche senza anelli, lo skirt con altezza positiva aggiunge la sua distanza.");
    });
}

pub fn summary(u: &mut ui::Ui, mesh: BedMesh, show: &mut bool) {
    if !mesh.usable() {
        u.colored_label(
            ui::Color32::LIGHT_RED,
            "Griglia vuota. Verifica limiti e margine.",
        );
        return;
    }
    let [x, y] = mesh.count;
    let color = if mesh.outside_plate {
        ui::Color32::LIGHT_RED
    } else {
        COLOR
    };
    u.checkbox(
        show,
        ui::RichText::new(format!("Sondaggio {x} × {y} · {}", mesh.algorithm())).color(color),
    );
    if *show {
        u.small(format!(
            "X {:.2} … {:.2}   Y {:.2} … {:.2} mm",
            mesh.min[0], mesh.max[0], mesh.min[1], mesh.max[1]
        ));
        if mesh.outside_plate {
            u.small("La griglia supera il piatto o tocca una zona esclusa.");
        }
        if x.max(y) > MAX_AXIS {
            u.small("Anteprima ridotta. Il conteggio include tutti i punti.");
        }
    }
}

// Bound painting work independently of profile limits. Keep both endpoints.
fn samples(n: u32) -> impl Iterator<Item = u32> {
    let shown = n.min(MAX_AXIS);
    (0..shown).map(move |i| i * (n - 1) / (shown - 1))
}

pub fn draw(p: &ui::Painter, mesh: BedMesh, project: impl Fn(f64, f64, f64) -> ui::Pos2) {
    if !mesh.usable() {
        return;
    }
    let color = if mesh.outside_plate {
        ui::Color32::LIGHT_RED
    } else {
        COLOR
    };
    let [x, y] = mesh.min;
    let [u, v] = mesh.max;
    let corners = vec![
        project(x, y, 0.),
        project(x, v, 0.),
        project(u, v, 0.),
        project(u, y, 0.),
    ];
    p.add(ui::Shape::closed_line(corners, ui::Stroke::new(1.3, color)));
    for i in samples(mesh.count[0]) {
        for j in samples(mesh.count[1]) {
            if let Some([x, y]) = mesh.point(i, j) {
                p.circle_filled(project(x, y, 0.), 2.3, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn large_grid_preview_retains_corners() {
        for n in [3, 4, 48, 49, 199999] {
            let indices = super::samples(n).collect::<Vec<_>>();
            assert_eq!(indices.len(), n.min(super::MAX_AXIS) as usize);
            assert_eq!(indices.first(), Some(&0));
            assert_eq!(indices.last(), Some(&(n - 1)));
            assert!(indices.windows(2).all(|p| p[0] < p[1]));
        }
    }
}
