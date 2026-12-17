use super::{DANGER, OpenOptions, Path, Player, Session, Studio, View, Write, ui};
use orca_rust_core::job::{machine_a1::Output, simulation::Simulation, toolpath::Extrusion};

#[derive(Default)]
pub(super) struct Export {
    output: Option<Result<Output, String>>,
    mode: Extrusion,
    package: bool,
    path: String,
    reopen: bool,
    error: Option<String>,
}

impl Export {
    pub fn new(session: &Session) -> Self {
        let mut export = Self {
            package: true,
            path: "modello.experimental.gcode.3mf".into(),
            ..Self::default()
        };
        export.refresh(session);
        export
    }
    fn refresh(&mut self, session: &Session) {
        self.error = None;
        self.output = session.simulation().map(|s| s.export_a1(self.mode));
    }
    fn write(&self, out: &Output) -> Result<(), String> {
        let path = Path::new(self.path.trim());
        let ext = if self.package { "3mf" } else { "gcode" };
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(ext))
        {
            return Err(format!("Indica un file .{ext}"));
        }
        let bytes = if self.package {
            out.three_mf()?
        } else {
            out.gcode().as_bytes().to_owned()
        };
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(|e| format!("Scegli un nuovo percorso · {e}"))?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())?;
        drop(file);
        let saved = super::read_model(path, true)?;
        if saved != bytes || !Simulation::replay_a1(&saved)?.alerts().is_empty() {
            return Err("File salvato ma verifica fallita.".into());
        }
        Ok(())
    }
    pub fn show(&mut self, u: &mut ui::Ui, session: &Session) -> Option<Option<String>> {
        u.heading("Bambu Lab A1 · Esportazione");
        u.label("Ugello 0,4 mm · PLA Basic · PEI testurizzato");
        u.colored_label(DANGER,"Sperimentale. Firmware e macchina non collaudati. Non inviare direttamente alla stampante.");
        u.separator();
        let before = self.mode;
        u.horizontal(|u| {
            u.radio_value(&mut self.mode, Extrusion::Projected, "Proiezione XY");
            u.radio_value(&mut self.mode, Extrusion::Spatial, "Percorso XYZ");
        });
        if before != self.mode {
            self.refresh(session);
        }
        let out = match self.output.as_ref()? {
            Ok(out) => out,
            Err(e) => {
                u.colored_label(DANGER, e);
                return None;
            }
        };
        let r = out.report();
        u.label(format!(
            "Volume XY {:.2} mm³    XYZ {:.2} mm³    Δ {:+.2} %",
            r.volumes.projected,
            r.volumes.spatial,
            100. * (r.volumes.spatial / r.volumes.projected - 1.)
        ));
        u.label(format!(
            "{} strati · {:.2} mm di filamento · {:.3} g",
            r.layers, r.filament_mm, r.grams
        ));
        u.label(format!(
            "Picco {:.2} mm³/s · Z {:.2} mm/s",
            r.peak_flow, r.peak_z
        ));
        u.small(format!(
            "Solo pezzo · {:.1} s nominali · {} estrusioni",
            r.seconds, r.deposits
        ));
        u.separator();
        let was = self.package;
        u.horizontal(|u| {
            u.radio_value(&mut self.package, true, "Bambu 3MF");
            u.radio_value(&mut self.package, false, "G-code");
        });
        if was != self.package {
            self.path = self
                .path
                .trim()
                .trim_end_matches(".3mf")
                .trim_end_matches(".gcode")
                .to_owned()
                + if self.package { ".gcode.3mf" } else { ".gcode" };
            self.error = None;
        }
        u.label("Percorso di un nuovo file");
        u.add(ui::TextEdit::singleline(&mut self.path).desired_width(f32::INFINITY));
        u.checkbox(
            &mut self.reopen,
            "Riapri nel visualizzatore al posto del progetto",
        );
        if u.button("Salva e verifica").clicked() {
            match self.write(out) {
                Ok(()) => return Some(self.reopen.then(|| self.path.trim().into())),
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(e) = &self.error {
            u.colored_label(DANGER, e);
        }
        None
    }
}
impl Studio {
    pub fn test_a1() -> Result<(), String> {
        let studio = Self::cad_demo()?;
        let sim = studio
            .session
            .simulation()
            .ok_or("Simulazione A1 assente")?;
        let out = sim.export_a1(Extrusion::Projected)?;
        let replay = Simulation::replay_a1(&out.three_mf()?)?;
        if replay.layer_count() != sim.layer_count() || !replay.alerts().is_empty() {
            return Err("Verifica A1 fallita.".into());
        }
        Ok(())
    }
    pub fn show_replay(&mut self) {
        self.view = View::Simulation;
        self.player = Player::default();
        self.sim_zoom = 1.;
        self.show_head = true;
        let sim = self.session.simulation().unwrap();
        self.status = Some(if let Some(first) = sim.alerts().first() {
            self.player.seek(first.time, sim);
            ("Possibile collisione nel file.".into(), true)
        } else {
            self.player.seek(sim.duration() * 0.8, sim);
            ("Percorso A1 riletto dal file.".into(), false)
        });
    }
}

use orca_rust_core::{
    machine::BAMBU,
    models::{Sample, Shape},
};
impl Studio {
    pub fn generate_sample(&mut self, sample: Sample) -> Result<(), String> {
        let machine = BAMBU[0].with_cad(true)?;
        let mut next = Self::new();
        next.session.import(&sample.stl()?)?;
        next.input = format!("{}.stl", sample.shape.name());
        next.session.set_non_planar(true);
        next.session.set_machine(machine);
        next.session.set_settings(orca_rust_core::job::Settings {
            volume: machine.volume,
            position: sample.size.map(|v| 128. - v / 2.),
            width: 0.4,
            height: 0.2,
        });
        next.slice();
        if let Some(sim) = next.session.simulation()
            && sim.alerts().is_empty()
        {
            next.view = View::Simulation;
            next.player.seek(sim.duration() * 0.8, sim);
        }
        self.open_sample(next);
        Ok(())
    }
}
pub fn library(u: &mut ui::Ui, s: &mut Sample) -> bool {
    u.heading("Libreria non planare · A1");
    u.label("Campioni pieni con fondo piano e altezza variabile.");
    u.horizontal_wrapped(|u| {
        for shape in Shape::ALL {
            u.selectable_value(&mut s.shape, shape, shape.name());
        }
    });
    let [x, y] = &mut s.size;
    ui::Grid::new("sample").show(u, |u| {
        for (name, value, limits) in [
            ("Larghezza", x, 4.0..=32.),
            ("Profondità", y, 4.0..=32.),
            ("Base", &mut s.base, 0.4..=6.),
            ("Rilievo", &mut s.relief, 0.0..=4.),
        ] {
            u.label(name);
            u.add(
                ui::DragValue::new(value)
                    .speed(0.1)
                    .range(limits)
                    .suffix(" mm"),
            );
            u.end_row();
        }
        u.label("Celle per lato");
        u.add(ui::DragValue::new(&mut s.cells).range(4..=12));
        u.end_row();
    });
    u.label(
        "Il campione sostituisce il progetto e viene centrato sul piatto con il profilo A1 CAD.",
    );
    u.small("Primo strato 0,20 mm · Linea 0,40 mm");
    u.horizontal(|u| {
        let run = u.button("Genera e simula").clicked();
        if u.button("Ripristina valori").clicked() {
            *s = Sample::default();
        }
        run
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_files_reopen_in_read_only_player() {
        let studio = Studio::cad_demo().unwrap();
        let mut export = Export::new(&studio.session);
        let dir = std::env::temp_dir().join(format!("Orca Rust A1 test {}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        for (package, filename) in [(true, "plate.gcode.3mf"), (false, "plate.gcode")] {
            export.path = dir.join(filename).to_string_lossy().to_string();
            export.package = package;
            let out = export.output.as_ref().unwrap().as_ref().unwrap();
            export.write(out).unwrap();
            assert!(export.write(out).is_err());
            let mut reader = Studio::new();
            reader.input = export.path.clone();
            reader.open_input();
            assert!(reader.view == View::Simulation && reader.session.is_replay());
            assert!(reader.show_head && reader.session.job().is_none());
            for id in ["flat", "layers", "save", "a1"] {
                reader.command(id);
            }
            assert!(reader.view == View::Simulation && reader.session.is_replay());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
