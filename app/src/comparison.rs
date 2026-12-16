use crate::{ACCENT, DANGER, ui};
use orca_rust_desktop::ProfileReport;

pub type Reports = [Result<ProfileReport, String>; 2];

pub fn show(u: &mut ui::Ui, reports: &Reports) {
    u.heading("Confronto profili  ·  Bambu Lab A1");
    u.label("Stesso STL e stessi parametri di processo. Il profilo attivo resta invariato.");
    u.add_space(8.);
    let headers = ["Parametrico", orca_rust_core::cad::label()];
    ui::Grid::new("comparison")
        .min_col_width(165.)
        .striped(true)
        .spacing([18., 8.])
        .show(u, |u| {
            u.label("Simulazione");
            for title in headers {
                u.strong(title);
            }
            u.end_row();
            u.label("Esportazione G-code");
            for report in reports {
                if report.as_ref().is_ok_and(|r| r.exportable) {
                    u.colored_label(ACCENT, "Disponibile");
                } else {
                    u.colored_label(DANGER, "Bloccata");
                }
            }
            u.end_row();
            let mut row = |label: &str, format: fn(&ProfileReport) -> String| {
                u.label(label);
                for report in reports {
                    u.label(report.as_ref().map(format).unwrap_or_else(|_| "—".into()));
                }
                u.end_row();
            };
            row("Strati", |r| r.layers.to_string());
            row("Spessore medio per tratto", |r| {
                format!("{:.3} – {:.3} mm", r.thickness[0], r.thickness[1])
            });
            row("Pendenza massima", |r| format!("{:.2}°", r.max_slope));
            row("Limite locale minimo", |r| {
                r.limiting.map_or("—".into(), |(v, _)| format!("{v:.2}°"))
            });
            row("Componente limitante", |r| {
                r.limiting.map_or("—".into(), |(_, s)| s.to_owned())
            });
            row("Riduzione Z massima", |r| format!("{:.3} mm", r.drop_mm));
            row("Avvisi", |r| r.alerts.to_string());
            row("Durata simulata", |r| format!("{:.1} s", r.duration));
        });
    u.separator();
    for (title, r) in headers.into_iter().zip(reports) {
        if let Some(msg) = match r {
            Ok(report) => report.warning.as_ref(),
            Err(e) => Some(e),
        } {
            u.colored_label(DANGER, format!("{title} · {msg}"));
        }
    }
    u.small("I due angoli possono riferirsi a zone diverse. La verifica considera anche i movimenti e il materiale già depositato.");
    u.small("Geometria stimata, priva di validazione fisica. Solo simulazione.");
}
