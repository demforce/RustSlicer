use crate::{ACCENT, DANGER, Session, ui};
use orca_rust_core::{
    network::{Action, Connection, Host},
    process::*,
};
use std::{io::Write, thread::JoinHandle};
use ui::{Color32, Rect, Ui, vec2};
/// Copy only settings shared by the two planners. Advanced plates have a
/// single skin count and use XY offsets relative to the centre of the bed.
fn planar_plate(s: &Session) -> Result<Plate, String> {
    use orca_rust_core::profile::Preset;
    let profile = s.profile();
    let p = profile.process;
    let printer = &profile.printer;
    let v = printer.volume_mm;
    let dialect = match printer.model {
        Preset::A1 => Dialect::Bambu,
        Preset::Generic => Dialect::Marlin,
    };
    let mut device = Printer::new(&printer.name, [v.x, v.y, v.z], dialect);
    device.nozzle = printer.nozzle_mm;
    let offset = s.mesh().map_or([0.; 2], |mesh| {
        let center = s.volume().center_offset(mesh);
        std::array::from_fn(|i| s.settings().position[i] - center[i])
    });
    let plate = Plate {
        printer: device,
        offset,
        height: p.layer_height_mm,
        width: p.line_width_mm,
        walls: p.wall_count.into(),
        density: p.infill_density_percent.into(),
        skins: p.top_solid_layers.max(p.bottom_solid_layers).into(),
        speed: p.extrusion_mm_s,
        outer_speed: p.extrusion_mm_s,
        first_speed: p.extrusion_mm_s,
        travel: p.travel_mm_s,
        fill: Fill::Lines,
        ..Plate::default()
    };
    plate.json()?;
    Ok(plate)
}
enum Outcome {
    Plan(Box<Plan>),
    Cad(Box<Session>),
}
#[derive(Default)]
pub(super) struct Workshop {
    plates: Vec<Plate>,
    idx: usize,
    tab: usize,
    plan: Option<Plan>,
    layer: usize,
    zoom: bool,
    side: bool,
    file: String,
    project: String,
    message: String,
    remote: Remote,
    worksheet: crate::worksheet::Worksheet,
    task: Option<JoinHandle<Result<Outcome, String>>>,
}
fn save(path: &str, ext: &str, s: String) -> Result<String, String> {
    if !path.trim().ends_with(ext) {
        return Err(format!("Usa l’estensione {ext}"));
    }
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path.trim())
        .map_err(|e| e.to_string())?;
    f.write_all(s.as_bytes()).map_err(|e| e.to_string())?;
    Ok(format!("Salvato · {path}"))
}
macro_rules! choose {
    ($ui:expr,$name:literal,$dst:expr,$t:ty) => {{
        ui::ComboBox::new($name, $name)
            .selected_text($dst.label())
            .show_ui($ui, |u| {
                for &v in <$t>::ALL {
                    u.selectable_value(&mut $dst, v, v.label());
                }
            });
    }};
}
fn number(u: &mut Ui, name: &str, x: &mut f64, min: f64, max: f64, step: f64) {
    u.horizontal(|u| {
        u.add(ui::DragValue::new(x).range(min..=max).speed(step));
        u.label(name);
    });
}
fn printer(u: &mut Ui, p: &mut Plate) {
    let pr = &mut p.printer;
    ui::ComboBox::from_id_salt("machine")
        .width(235.)
        .selected_text(&pr.name)
        .show_ui(u, |u| {
            for v in Printer::presets() {
                if u.selectable_label(v.name == pr.name, &v.name).clicked() {
                    *pr = v;
                    p.mode = Mode::Single;
                    p.offset = [0.; 2];
                    p.probe_insets = [0.; 4];
                    if pr.tilt != 0. {
                        p.adaptive = false;
                        p.ears = 0.;
                        p.sweep = Sweep::new(Calibration::Off)
                    }
                }
            }
        });
    choose!(u, "Firmware", pr.dialect, Dialect);
    for (label, n) in ["Larghezza X", "Profondità Y", "Altezza Z"]
        .into_iter()
        .zip(&mut pr.size)
    {
        number(u, label, n, 20., 1000., 1.);
    }
    number(u, "Ugello (mm)", &mut pr.nozzle, 0.2, 1.2, 0.05);
    number(u, "Nastro (°) · 0 = piano", &mut pr.tilt, 0., 80., 1.);
    if pr.tilt > 0. {
        u.small("Sezioni inclinate · Y lungo il nastro senza vincolo di lunghezza del piatto.");
    }
    number(u, "Scostamento X", &mut p.offset[0], -1000., 1000., 0.5);
    number(u, "Scostamento Y", &mut p.offset[1], -1000., 1000., 0.5);
    u.separator();
    u.horizontal(|u| {
        u.label("Carrelli");
        for n in [1, 2, 4] {
            if u.selectable_value(&mut pr.heads, n, n.to_string())
                .clicked()
            {
                p.mode = Mode::Single;
            }
        }
    });
    if pr.heads > 1 {
        choose!(u, "Modalità", p.mode, Mode);
        number(u, "Riserva X per lato", &mut pr.clearance, 0., 100., 1.);
        u.small("Corsie X equidistanti. Inserisci le macro del tuo firmware per esportare.");
        for (label, s) in ["Ritorno al primario", "Copia", "Specchio"]
            .into_iter()
            .zip(&mut pr.parallel_codes)
        {
            u.label(label);
            u.text_edit_singleline(s);
        }
    }
}
fn quality(u: &mut Ui, p: &mut Plate) {
    if !p.non_planar_a1 {
        number(u, "Altezza strato (mm)", &mut p.height, 0.04, 0.96, 0.01);
        number(u, "Larghezza linea (mm)", &mut p.width, 0.16, 2.4, 0.01);
    } else {
        u.label("Linea 0,40 mm · strato nominale 0,20 mm");
    }
    u.horizontal(|u| {
        u.add(ui::DragValue::new(&mut p.walls).range(1..=12));
        u.label("Pareti");
    });
    u.checkbox(&mut p.precise, "Parete precisa");
    choose!(u, "Ordine", p.order, Order);
    choose!(u, "Giunzione", p.seam, Seam);
    if !p.non_planar_a1 {
        number(u, "Scarf (mm) · 0 = no", &mut p.scarf, 0., 80., 0.25);
    }
    u.checkbox(&mut p.polyholes, "Polyholes");
    if p.polyholes {
        u.checkbox(&mut p.twist, "Rotazione per strato");
    }
    u.separator();
    choose!(u, "Interno", p.fill, Fill);
    number(u, "Densità (%)", &mut p.density, 0., 100., 1.);
    u.horizontal(|u| {
        u.add(ui::DragValue::new(&mut p.skins).range(0..=50));
        u.label("Strati pieni sopra / sotto");
    });
}
fn support(u: &mut Ui, p: &mut Plate) {
    number(u, "Angolo dalla verticale", &mut p.angle, 1., 89., 1.);
    u.checkbox(&mut p.optimize, "Riduci gli sbalzi");
    if p.optimize {
        u.colored_label(DANGER, "Ritaglia il modello oltre il limite di sbalzo.");
    }
    u.checkbox(&mut p.supports, "Genera supporti");
    if p.supports {
        number(u, "Distacco Z", &mut p.support_gap, 0., 5., 0.05);
        number(u, "Distacco XY", &mut p.support_xy, 0., 10., 0.05);
        u.small("Zone nel piano di sezione · X min, Y min, X max, Y max");
        let mut delete = None;
        for (i, z) in p.zones.iter_mut().enumerate() {
            u.push_id(i, |u| {
                u.horizontal(|u| {
                    choose!(u, "Zona", z.kind, ZoneKind);
                    if u.button("Rimuovi").clicked() {
                        delete = Some(i)
                    }
                });
                u.horizontal_wrapped(|u| {
                    for v in &mut z.bounds {
                        u.add(ui::DragValue::new(v).speed(0.5));
                    }
                });
            });
        }
        if let Some(i) = delete {
            p.zones.remove(i);
        }
        if u.button("+ Zona").clicked() {
            let [l, _, r, h] = p.zones()[0];
            let x = (l + r) / 2. + p.offset[0];
            let y = h / 2. + p.offset[1];
            p.zones.push(Zone {
                kind: ZoneKind::Block,
                bounds: [x - 5., y - 5., x + 5., y + 5.],
            });
        }
    }
    u.separator();
    if p.printer.tilt == 0. {
        number(u, "Raggio orecchie (mm)", &mut p.ears, 0., 30., 0.5);
        u.checkbox(&mut p.adaptive, "Mesh adattiva");
        if p.adaptive {
            number(u, "Margine sonda", &mut p.margin, 0., 100., 0.5);
            u.label("Bordi esclusi dalla sonda (mm)");
            for (name, value) in ["Sinistro", "Anteriore", "Destro", "Posteriore"]
                .into_iter()
                .zip(&mut p.probe_insets)
            {
                number(u, name, value, 0., 1000., 0.5);
            }
            u.small("G-code per Klipper o Marlin bilineare. Controlla la corsa della sonda.");
        }
    }
}
fn material(u: &mut Ui, p: &mut Plate) {
    if p.non_planar_a1 {
        u.label("PLA Basic · 220/65 °C · flusso 0,98 · retrazione 0,8 mm");
        number(u, "Portata max (mm³/s)", &mut p.max_flow, 0.1, 21., 0.5);
        number(u, "Velocità (mm/s)", &mut p.speed, 1., 40., 1.);
        number(u, "Parete esterna", &mut p.outer_speed, 1., 40., 1.);
        number(u, "Primo strato", &mut p.first_speed, 1., 40., 1.);
        number(u, "Spostamenti", &mut p.travel, 1., 100., 1.);
        return;
    }
    for (name, value, lo, hi, step) in [
        ("Ugello (°C)", &mut p.temp, 120., 320., 1.),
        ("Piatto (°C)", &mut p.bed, 0., 130., 1.),
        ("Flusso", &mut p.flow, 0.5, 1.5, 0.005),
        ("Pressure advance", &mut p.pressure, 0., 2., 0.001),
        ("Retrazione (mm)", &mut p.retract, 0., 12., 0.05),
        ("Portata max (mm³/s)", &mut p.max_flow, 0.1, 150., 0.5),
        ("Velocità (mm/s)", &mut p.speed, 1., 500., 1.),
        ("Parete esterna", &mut p.outer_speed, 1., 500., 1.),
        ("Primo strato", &mut p.first_speed, 1., 500., 1.),
        ("Spostamenti", &mut p.travel, 1., 600., 1.),
    ] {
        number(u, name, value, lo, hi, step);
    }
    u.small("Filamento 1,75 mm. Verifica i limiti reali dell’hotend e del materiale.");
}
fn calibration(u: &mut Ui, p: &mut Plate) {
    let t = &mut p.sweep;
    let old = t.kind;
    choose!(u, "Prova", t.kind, Calibration);
    if old != t.kind {
        *t = Sweep::new(t.kind);
    }
    if t.kind == Calibration::Off {
        u.label("Scegli una calibrazione per generare il provino anche senza STL.");
        return;
    }
    u.label("Il provino sostituisce lo STL soltanto in questa anteprima.");
    number(u, "Inizio", &mut t.start, 0., 500., t.step.abs() / 10.);
    number(u, "Incremento", &mut t.step, -100., 100., 0.001);
    number(u, "Altezza fascia (mm)", &mut t.height, 0.2, 50., 0.2);
    u.horizontal(|u| {
        u.add(ui::DragValue::new(&mut t.count).range(2..=50));
        u.label("Fasce");
    });
    u.separator();
    for i in 0..t.count {
        u.label(format!(
            "{:02}     {:.4}",
            i + 1,
            t.start + i as f64 * t.step
        ));
    }
}
impl Workshop {
    pub fn cancel_task(&mut self) {
        self.task = None;
    }
    pub fn invalidate(&mut self) {
        self.plan = None;
        self.task = None;
        self.message.clear();
    }
    pub fn show(&mut self, u: &mut Ui, s: &Session, name: &str) -> Option<Box<Session>> {
        if self.plates.is_empty() {
            self.plates.push(Plate::default());
            self.file = "percorso.gcode.txt".into();
            self.project = "piatto.json".into();
        }
        if self.task.as_ref().is_some_and(|t| t.is_finished()) {
            match self
                .task
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Errore di calcolo".into()))
            {
                Ok(Outcome::Cad(session)) => return Some(session),
                Ok(Outcome::Plan(plan)) => {
                    self.layer = plan.layers.len() / 2;
                    self.side = plan.plate.printer.tilt != 0.;
                    self.zoom = plan.plate.mode == Mode::Single;
                    self.plan = Some(*plan);
                    self.message.clear();
                }
                Err(e) => self.message = e,
            }
        }
        if self.task.is_some() {
            u.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        u.horizontal(|u| {
            u.heading("Processo avanzato");
            u.label(" / ");
            u.add(ui::Label::new(name).truncate());
        });
        u.horizontal_wrapped(|u| {
            for (i, label) in [
                "Stampante",
                "Qualità",
                "Supporti",
                "Materiale",
                "Calibrazione",
                "Profili",
                "Rete",
            ]
            .iter()
            .enumerate()
            {
                u.selectable_value(&mut self.tab, i, *label);
            }
        });
        u.separator();
        let h = (u.ctx().content_rect().height() - 225.).clamp(265., 620.);
        if self.tab == 6 {
            ui::ScrollArea::vertical()
                .max_height(h)
                .show(u, |u| self.remote.show(u));
            return None;
        }
        let before = self.plates[self.idx].clone();
        let old = self.idx;
        u.horizontal_wrapped(|u| {
            ui::ComboBox::from_id_salt("plate")
                .selected_text(format!("Piatto {}", self.idx + 1))
                .show_ui(u, |u| {
                    for i in 0..self.plates.len() {
                        u.selectable_value(&mut self.idx, i, format!("Piatto {}", i + 1));
                    }
                });
            if self.plates.len() < 16 && u.button("+ Duplica").clicked() {
                self.plates.push(self.plates[self.idx].clone());
                self.idx = self.plates.len() - 1
            }
            if self.plates.len() > 1 && u.button("Rimuovi").clicked() {
                self.plates.remove(self.idx);
                self.idx = 0;
                self.plan = None;
            }
            if self.plates.len()<16 && u.button("+ Dal profilo planare")
                .on_hover_text("Copia stampante, posizione, altezza, larghezza, velocità XY, pareti e densità. Strati pieni = massimo fra sopra e sotto. Larghezza fissa.")
                .clicked(){
                match planar_plate(s) {
                    Ok(p) => { self.plates.push(p); self.idx=self.plates.len()-1; self.tab=1;
                        self.message="Profilo copiato · verifica materiale e parametri macchina prima dell’esportazione.".into(); },
                    Err(e) => self.message=e,
                }
            }
            if self.plates.len()<16 && u.button("+ A1 non planare · CAD").on_hover_text("Nuovo piatto A1 · mantiene pareti, giunzione, fori, riempimento e strati pieni").clicked(){
                let p=&self.plates[self.idx];
                self.plates.push(Plate{offset:p.offset,walls:p.walls,precise:p.precise,order:p.order,seam:p.seam,polyholes:p.polyholes,twist:p.twist,fill:p.fill,density:p.density,skins:p.skins,..Plate::a1_cad()});
                self.idx=self.plates.len()-1;
                self.tab=1;
            }
            if self.plates[self.idx].non_planar_a1{u.colored_label(ACCENT,"A1 · CAD");}else{u.label(&self.plates[self.idx].printer.name);}
        });
        let size = u.available_width();
        let vertical = ui::Layout::top_down(ui::Align::Min);
        u.horizontal_top(|u| {
            u.set_height(h);
            u.allocate_ui_with_layout(vec2(285., h), vertical, |u| {
                u.set_width(285.);
                u.set_height(h);
                ui::ScrollArea::vertical()
                    .id_salt(("settings", self.tab))
                    .max_height(h - 52.)
                    .show(u, |u| {
                        let p = &mut self.plates[self.idx];
                        match self.tab {
                            0 if p.non_planar_a1=>{
                                u.label("Bambu Lab A1 · testina CAD");
                                u.label("Posizione rispetto al centro del piatto");
                                number(u,"X (mm)",&mut p.offset[0],-128.,128.,0.5);
                                number(u,"Y (mm)",&mut p.offset[1],-128.,128.,0.5);
                            }
                            2|4 if p.non_planar_a1=>{u.label("Sul piatto A1 non planare supporti, calibrazioni, scarf, orecchie e mesh adattiva sono disattivati.");}
                            0 => printer(u, p),
                            1 => quality(u, p),
                            2 => support(u, p),
                            3 => material(u, p),
                            4 => { calibration(u, p); self.worksheet.show(u); },
                            _ => self.profile(u),
                        }
                    });
                if self.idx != old || before != self.plates[self.idx] {
                    self.plan = None;
                    self.task = None;
                    if self.tab != 5 {
                        self.message.clear()
                    }
                }
                u.separator();
                let button =
                    ui::Button::new(if self.plates[self.idx].non_planar_a1{"Simula A1 · CAD"}else{"Genera percorsi"}).fill(Color32::from_rgb(28, 85, 138));
                if u.add_enabled(self.task.is_none(), button).clicked() {
                    let p = self.plates[self.idx].clone();
                    let mesh = if p.sweep.kind == Calibration::Off {
                        s.mesh().cloned()
                    } else {
                        None
                    };
                    self.plan = None;
                    self.message.clear();
                    let machine=if s.machine().name=="A1" {s.machine()}else{orca_rust_core::machine::BAMBU[0]};
                    self.task = Some(std::thread::spawn(move || if p.non_planar_a1 {
                        Session::from_process(mesh.ok_or("Apri uno STL per la simulazione A1.")?,p,machine).map(|s|Outcome::Cad(Box::new(s)))
                    }else{p.slice(mesh.as_ref()).map(|plan|Outcome::Plan(Box::new(plan)))}));
                }
            });
            let w = (size - 310.).max(260.);
            u.allocate_ui_with_layout(vec2(w, h), vertical, |u| {
                u.set_width(w);
                u.set_height(h);
                self.result(u, h);
            });
        });
        if self.plates[self.idx].non_planar_a1 {
            u.small("Esportazione sperimentale dalla simulazione · nessun invio alla stampante.");
        } else {
            u.small("Percorso sperimentale · manca la sequenza macchina. Non inviare direttamente alla stampante.");
        }
        None
    }
    fn profile(&mut self, u: &mut Ui) {
        u.label("Profilo del piatto · JSON");
        u.text_edit_singleline(&mut self.project);
        let p = &mut self.plates[self.idx];
        u.horizontal(|u| {
            if u.button("Salva copia").clicked() {
                self.message = p
                    .json()
                    .and_then(|v| save(&self.project, ".json", v))
                    .unwrap_or_else(|e| e);
            }
            if u.button("Carica").clicked() {
                let load = crate::read_model(std::path::Path::new(self.project.trim()), false)
                    .and_then(|data| String::from_utf8(data).map_err(|e| e.to_string()))
                    .and_then(|s| Plate::from_json(&s));
                match load {
                    Ok(v) => {
                        *p = v;
                        self.message = "Profilo caricato".into();
                    }
                    Err(e) => self.message = e,
                }
            }
        });
        u.label(
            "I profili salvano le impostazioni del piatto, escluse le chiavi di rete e il modello.",
        );
    }
    fn result(&mut self, u: &mut Ui, h: f32) {
        if let Some(plan) = &self.plan {
            u.horizontal(|u| {
                u.checkbox(&mut self.zoom, "Dettaglio");
                u.checkbox(&mut self.side, "Laterale");
                u.label(format!("{} strati", plan.layers.len()));
            });
            preview(u, plan, self.layer, self.zoom, self.side, h - 186.);
            let label = format!(
                "Strato {} · Z {:.2}",
                self.layer + 1,
                plan.layers[self.layer].z
            );
            u.add(
                ui::Slider::new(&mut self.layer, 0..=plan.layers.len() - 1)
                    .show_value(false)
                    .text(label),
            );
            let l = &plan.layers[self.layer];
            let line = format!(
                "{} tratti · {:.0} °C · flusso {:.3} · {:.2} mm² oltre soglia",
                l.lines.len(),
                l.tune.temperature,
                l.tune.flow,
                l.unsupported
            );
            u.label(line);
            u.horizontal_wrapped(|u| {
                let legend = [
                    (Role::Wall(0), "Pareti"),
                    (Role::Fill, "Interno"),
                    (Role::Support, "Supporti"),
                    (Role::Scarf, "Scarf"),
                    (Role::Ear, "Brim"),
                ];
                for (role, label) in legend {
                    u.colored_label(ink(role), label);
                }
            });
            u.horizontal(|u| {
                let path = ui::TextEdit::singleline(&mut self.file)
                    .desired_width((u.available_width() - 140.).max(100.));
                u.add(path);
                if u.button("Esporta corpo").clicked() {
                    self.message = plan
                        .gcode()
                        .and_then(|v| save(&self.file, ".gcode.txt", v))
                        .unwrap_or_else(|e| e);
                }
            });
        } else if self.task.is_some() {
            u.spinner();
            u.label("Calcolo delle sezioni e delle traiettorie…");
        } else {
            u.add_space(20.);
            if self.plates[self.idx].non_planar_a1 {
                u.heading("Simulazione A1 non planare");
                u.label("Trascina uno STL con fondo piano, pareti verticali e una sola superficie superiore. Regola qualità e velocità, poi premi Simula A1 · CAD.");
                u.label("Il primo strato resta piano. Le quote successive seguono il rilievo con spessore locale da 0,08 a 0,28 mm.");
                u.label("Gli avvisi di collisione bloccano l’esportazione G-code e 3MF.");
            } else {
                u.heading("Anteprima del piatto");
                u.label("Trascina uno STL oppure scegli un provino nella scheda Calibrazione. Poi premi Genera percorsi.");
            }
        }
        if !self.message.is_empty() {
            u.add(ui::Label::new(ui::RichText::new(&self.message).color(ACCENT)).truncate())
                .on_hover_text(&self.message);
        }
    }
}
fn ink(role: Role) -> Color32 {
    match role {
        Role::Wall(0) => ACCENT,
        Role::Wall(_) => Color32::from_rgb(79, 142, 205),
        Role::Fill => Color32::from_rgb(102, 215, 173),
        Role::Skin => Color32::from_rgb(92, 185, 160),
        Role::Support | Role::Interface => Color32::from_rgb(254, 182, 89),
        Role::Ear => Color32::from_rgb(192, 148, 255),
        Role::Scarf => Color32::from_rgb(255, 131, 160),
    }
}
fn preview(u: &mut Ui, plan: &Plan, index: usize, zoom: bool, side: bool, height: f32) {
    let (r, _) = u.allocate_exact_size(
        vec2(u.available_width(), height.max(88.)),
        ui::Sense::hover(),
    );
    let p = u.painter_at(r);
    p.rect_filled(r, 6., Color32::from_rgb(20, 25, 33));
    let [sx, sy, sz] = plan.plate.printer.size;
    let angle = plan.plate.printer.tilt.to_radians();
    let belt = angle > 0.;
    let mut area = plan.bounds;
    if side {
        area = [area[1], 0., area[3], plan.layers.last().unwrap().z];
    }
    if !zoom && !belt {
        area = if side {
            [0., 0., sy, sz]
        } else {
            [0., 0., sx, sy]
        };
    }
    let [a, b, c, d] = area;
    let scale = ((r.width() - 24.) / (c - a).max(0.1) as f32)
        .min((r.height() - 24.) / (d - b).max(0.1) as f32);
    let at = |x: f64, y: f64| {
        r.center()
            + vec2(
                (x - (a + c) * 0.5) as f32 * scale,
                ((b + d) * 0.5 - y) as f32 * scale,
            )
    };
    let bounds = |[a, b, c, d]: [f64; 4]| Rect::from_two_pos(at(a, b), at(c, d));
    let border =
        |z: [f64; 4], color| p.rect_stroke(bounds(z), 1., (1., color), ui::StrokeKind::Inside);
    if !side {
        if !belt {
            p.rect_filled(bounds([0., 0., sx, sy]), 0., Color32::from_rgb(73, 39, 49));
            for zone in &plan.zones {
                p.rect_filled(bounds(*zone), 0., Color32::from_rgb(29, 40, 52));
                border(*zone, Color32::from_gray(95));
            }
        }
        if let Some(probe) = plan.probe {
            border(probe, Color32::YELLOW);
        }
        for zone in &plan.plate.zones {
            border(
                zone.bounds,
                if zone.kind == ZoneKind::Block {
                    DANGER
                } else {
                    Color32::GREEN
                },
            );
        }
    } else {
        let x = plan.layers.last().unwrap().z;
        let floor = if belt {
            [at(0., 0.), at(x / angle.tan(), x)]
        } else {
            [at(0., 0.), at(sy, 0.)]
        };
        p.line_segment(floor, (3., Color32::GRAY));
    }
    let point = |v: [f64; 3], i| {
        if side {
            at(v[1], v[2])
        } else {
            let q = plan.instance(v, i);
            at(q[0], q[1])
        }
    };
    let layers = if side {
        &plan.layers[..=index]
    } else {
        &plan.layers[index..=index]
    };
    for layer in layers.iter().step_by((layers.len() / 500).max(1)) {
        for line in layer
            .lines
            .iter()
            .step_by((layer.lines.len() / if side { 180 } else { 50000 }).max(1))
        {
            for head in 0..if side { 1 } else { plan.zones.len() } {
                p.line_segment(
                    [point(line.a, head), point(line.b, head)],
                    (
                        (scale * plan.plate.width as f32 * 0.83).clamp(0.85, 7.),
                        ink(line.role),
                    ),
                );
            }
        }
    }
    if !side && plan.zones.len() > 1 && !zoom {
        for (i, z) in plan.zones.iter().enumerate() {
            p.text(
                at((z[0] + z[2]) / 2., z[3]),
                ui::Align2::CENTER_TOP,
                format!("T{i}"),
                ui::FontId::proportional(12.),
                Color32::WHITE,
            );
        }
    }
}
#[derive(Default)]
struct Remote {
    link: Connection,
    path: String,
    name: String,
    result: String,
    confirm: Option<(Action, String)>,
    pending: Option<JoinHandle<Result<String, String>>>,
}
impl Remote {
    fn run(&mut self, action: Action) {
        let link = self.link.clone();
        let path = self.path.clone();
        self.result.clear();
        self.pending = Some(std::thread::spawn(move || {
            let action = if let Action::Upload { .. } = action {
                let path = std::path::Path::new(path.trim());
                let name = path
                    .file_name()
                    .and_then(|v| v.to_str())
                    .ok_or("Nome non valido")?
                    .to_owned();
                let data = crate::read_model(path, false)?;
                Action::Upload { name, data }
            } else {
                action
            };
            link.execute(action)
                .map(|v| v.to_string().chars().take(2500).collect())
        }));
    }
    fn show(&mut self, u: &mut Ui) {
        u.heading("Server di stampa");
        if self.pending.as_ref().is_some_and(|t| t.is_finished()) {
            self.result = self
                .pending
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Richiesta interrotta".into()))
                .unwrap_or_else(|e| e);
        }
        if self.pending.is_some() {
            u.spinner();
            u.label("Richiesta in corso…");
            u.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        if let Some((action, label)) = self.confirm.take() {
            u.colored_label(
                DANGER,
                format!("{label} · {:?} · {}", self.link.host, self.link.base),
            );
            u.label("Verifica destinazione, lavoro e stato della macchina prima di confermare.");
            if u.button("Conferma operazione").clicked() {
                self.run(action);
            } else if !u.button("Indietro").clicked() {
                self.confirm = Some((action, label));
            }
            return;
        }
        u.horizontal_wrapped(|u| {
            for (v, label) in [
                (Host::Moonraker, "Klipper / Moonraker"),
                (Host::OctoPrint, "OctoPrint"),
                (Host::PrusaLink, "PrusaLink"),
            ] {
                if u.selectable_value(&mut self.link.host, v, label).changed() {
                    self.link.key.clear();
                    self.result.clear();
                }
            }
        });
        u.horizontal(|u| {
            u.label("URL");
            if u.text_edit_singleline(&mut self.link.base).changed() {
                self.link.key.clear();
                self.result.clear();
            }
            u.label("API key");
            u.add(ui::TextEdit::singleline(&mut self.link.key).password(true));
        });
        u.small("Solo server fidati. HTTP trasmette la chiave in chiaro. La chiave resta in memoria e non entra nei profili.");
        u.horizontal_wrapped(|u| {
            if u.button("Stato").clicked() {
                self.run(Action::Status);
            }
            for (op, label) in [
                (Action::Pause, "Pausa"),
                (Action::Resume, "Riprendi"),
                (Action::Cancel, "Annulla stampa"),
            ] {
                if u.button(label).clicked() {
                    self.confirm = Some((op, label.into()))
                }
            }
        });
        u.separator();
        u.label("File macchina esterno già verificato · il caricamento non avvia la stampa");
        u.horizontal(|u| {
            u.text_edit_singleline(&mut self.path);
            if u.button("Carica sul server").clicked() {
                self.confirm = Some((
                    Action::Upload {
                        name: String::new(),
                        data: vec![],
                    },
                    format!("Carica {}", self.path),
                ))
            }
        });
        u.horizontal(|u| {
            u.label("File remoto");
            u.text_edit_singleline(&mut self.name);
            if u.button("Avvia stampa").clicked() {
                self.confirm = Some((
                    Action::Start(self.name.clone()),
                    format!("Avvia {}", self.name),
                ))
            }
        });
        if !self.result.is_empty() {
            u.separator();
            u.add(ui::Label::new(&self.result).wrap());
        }
    }
}

pub(super) fn self_test() -> Result<(), String> {
    let ridge = orca_rust_core::mesh::Mesh::from_stl(include_bytes!("../../samples/ridge.stl"))?;
    let cad = Session::from_process(ridge, Plate::a1_cad(), orca_rust_core::machine::BAMBU[0])?;
    let output = cad
        .simulation()
        .ok_or("Simulazione A1 mancante")?
        .export_a1(orca_rust_core::job::toolpath::Extrusion::Projected)?;
    if !output.gcode().contains("; ORCA_VARIABLE_PATHS ") {
        return Err("Processo A1 mancante".into());
    }
    let mesh = orca_rust_core::mesh::Mesh::from_stl(include_bytes!("../../samples/polyhole.stl"))?;
    let p = Plate {
        polyholes: true,
        twist: true,
        scarf: 15.,
        fill: Fill::Triangles,
        adaptive: true,
        ..Plate::default()
    };
    let plan = p.slice(Some(&mesh))?;
    let code = plan.gcode()?;
    if plan.holes != 25 || !code.contains("; TYPE Scarf") || !code.contains("BED_MESH_CALIBRATE") {
        return Err("Verifica processo avanzato fallita".into());
    }
    Ok(())
}

#[cfg(test)]
mod bridge_tests {
    use super::*;
    #[test]
    fn advanced_plate_keeps_model_offset_and_planar_profile() {
        let mut s = Session::desktop();
        s.open_geometry(include_bytes!("../../samples/ridge.stl"), "Rampa")
            .unwrap();
        let mut profile = s.profile().clone();
        profile.process.top_solid_layers = 4;
        s.apply_profile(profile.clone()).unwrap();
        let mut settings = s.settings();
        settings.position[0] += 2.;
        s.set_settings(settings);
        let plate = planar_plate(&s).unwrap();
        assert_eq!(plate.printer.dialect, Dialect::Bambu);
        assert_eq!(plate.skins, 4);
        assert_eq!(plate.density, 15.);
        assert_eq!(plate.offset, [2., 0.]);
        let cad = Plate {
            offset: plate.offset,
            skins: plate.skins,
            walls: plate.walls,
            density: plate.density,
            ..Plate::a1_cad()
        };
        let result = Session::from_process(s.mesh().unwrap().clone(), cad, s.machine()).unwrap();
        s.apply_workshop(result);
        assert!(s.process().is_some());
        s.set_non_planar(false);
        assert_eq!(s.scene().items[0].name, "Rampa");
        assert_eq!(s.settings().position, settings.position);
        assert_eq!(s.profile(), &profile);
        assert!(s.job().is_none());
    }
}
