mod adhesion;
mod bed_view;
mod cooling;
mod dynamics;
mod flow;
mod fuzzy;
mod heads;
mod heights;
mod material;
mod paint;
mod probing;
mod profiles;
mod resin;
mod seams;
mod supports;
mod surfaces;
mod temperature;
mod travel;
mod volumes;
use eframe::{App, NativeOptions, egui as ui};
use orca_rust_core::{
    job::{Infill, Role, Settings},
    mesh::{OrientMode, SupportVolumeKind},
    scarf::Scope,
    slice::{LayerHeights, Volume},
    walls::{Generator, Seam, Sequence, WallSettings},
};
use orca_rust_desktop::{Session, VolumeRole, volume_meshes};
use std::{fs::File, io::Read, path::Path};

const COLLISION: ui::Color32 = ui::Color32::from_rgb(255, 172, 78);
const ACCENT: ui::Color32 = ui::Color32::from_rgb(89, 224, 190);
fn volume_color(role: VolumeRole) -> ui::Color32 {
    match role {
        VolumeRole::Support(kind) => support_color(kind),
        VolumeRole::Negative => ui::Color32::from_rgb(188, 151, 255),
        VolumeRole::Infill => ui::Color32::from_rgb(83, 194, 237),
    }
}

fn support_color(kind: SupportVolumeKind) -> ui::Color32 {
    match kind {
        SupportVolumeKind::Enforcer => ui::Color32::LIGHT_GREEN,
        SupportVolumeKind::Blocker => ui::Color32::LIGHT_RED,
    }
}

const INPUT_LIMIT: u64 = 64 * 1024 * 1024;

const LEGEND: [(Role, &str, ui::Color32); 20] = [
    (Role::Skirt, "Skirt", ui::Color32::from_rgb(151, 209, 250)),
    (Role::Brim, "Brim", ui::Color32::from_rgb(225, 175, 115)),
    (
        Role::Bridge,
        "Ponte esterno",
        ui::Color32::from_rgb(240, 104, 49),
    ),
    (
        Role::Overhang,
        "Parete a sbalzo",
        ui::Color32::from_rgb(255, 74, 129),
    ),
    (
        Role::InternalBridge,
        "Ponte interno",
        ui::Color32::from_rgb(87, 178, 252),
    ),
    (Role::OuterWall, "Parete esterna", ACCENT),
    (Role::InnerWall, "Parete interna", ui::Color32::LIGHT_BLUE),
    (
        Role::Sparse,
        "Riempimento",
        ui::Color32::from_rgb(193, 149, 255),
    ),
    (
        Role::Top,
        "Superficie superiore",
        ui::Color32::from_rgb(255, 232, 112),
    ),
    (
        Role::Bottom,
        "Superficie inferiore",
        ui::Color32::from_rgb(240, 150, 209),
    ),
    (
        Role::Solid,
        "Solido interno",
        ui::Color32::from_rgb(255, 185, 92),
    ),
    (
        Role::SupportIroning,
        "Stiratura supporti",
        ui::Color32::from_rgb(240, 191, 255),
    ),
    (Role::Ironing, "Stiratura", ui::Color32::LIGHT_GREEN),
    (Role::Gap, "Interstizi", ui::Color32::LIGHT_RED),
    (
        Role::Support,
        "Supporto",
        ui::Color32::from_rgb(35, 187, 115),
    ),
    (
        Role::SupportInterface,
        "Interfaccia",
        ui::Color32::from_rgb(65, 243, 210),
    ),
    (Role::Travel, "Spostamenti", ui::Color32::GRAY),
    (Role::Wipe, "Pulizia ugello", ui::Color32::LIGHT_GREEN),
    (
        Role::SeamEntry,
        "Ingresso giunzione",
        ui::Color32::LIGHT_BLUE,
    ),
    (Role::SeamExit, "Uscita giunzione", ui::Color32::GOLD),
];
fn vase_controls(u: &mut ui::Ui, vase: &mut orca_rust_core::vase::Vase, relative: bool) {
    u.checkbox(&mut vase.enabled, "Vaso a spirale");
    if !vase.enabled {
        return;
    }
    u.indent("vase",|u|{
        u.small("Una parete continua sopra il fondo, senza tetto né riempimento. Si usa il contorno esterno più grande. Disattiva supporti e raft.");
        u.checkbox(&mut vase.smooth,"Smussa il percorso XY");
        if vase.smooth {
            u.horizontal(|u|{
                u.label("Distanza massima");
                let d=&mut vase.distance;
                u.checkbox(&mut d.percent,"% ugello");
                let limit=if d.percent {1000.}else{10.};
                u.add(ui::DragValue::new(&mut d.value).range(0.0..=limit)
                    .speed(if d.percent{1.}else{0.01}).suffix(if d.percent{" %"}else{" mm"}));
                d.value=d.value.min(limit);
            });
        }
        u.add_enabled_ui(relative,|u|{
            u.add(ui::Slider::new(&mut vase.start,0.0..=1.).text("Flusso iniziale"));
            u.add(ui::Slider::new(&mut vase.finish,0.0..=1.).text("Flusso finale"));
        });
        if !relative {u.small("Le rampe di flusso e il giro di chiusura richiedono l’estrusione relativa.");}
    });
}

fn wall_controls(u: &mut ui::Ui, w: &mut WallSettings, other_ratios: bool) {
    u.separator();
    u.label("Generatore pareti");
    u.horizontal(|u| {
        u.selectable_value(&mut w.generator, Generator::Arachne, "Arachne");
        u.selectable_value(&mut w.generator, Generator::Classic, "Classico");
    });
    if w.generator == Generator::Classic {
        u.checkbox(&mut w.detect_thin_wall, "Recupera pareti sottili");
    }
    fuzzy::controls(u, &mut w.fuzzy, w.generator);
    u.collapsing("Pareti per strato", |u| {
        u.checkbox(
            &mut w.only_one_wall_first_layer,
            "Una parete sul primo strato",
        );
        u.checkbox(&mut w.only_one_wall_top, "Una parete sulle superfici superiori");
        if w.only_one_wall_top {
            let threshold = &mut w.min_width_top_surface;
            u.horizontal(|u| {
                u.label("Soglia");
                u.add(ui::DragValue::new(&mut threshold.value)
                    .range(0.0..=1e6)
                    .speed(if threshold.percent {1.} else {0.01}));
                u.selectable_value(&mut threshold.percent, true, "%");
                u.selectable_value(&mut threshold.percent, false, "mm");
            });
            u.small("Percentuale della larghezza della parete interna. Richiede almeno uno strato superiore.");
        }
        u.checkbox(&mut w.alternate_extra_wall, "Parete extra a strati alterni");
        u.checkbox(
            &mut w.precise_outer_wall,
            "Parete precisa (interna / esterna)",
        );
        for (label, setting) in [
            ("Larghezza esterna", &mut w.outer_width),
            ("Larghezza interna", &mut w.inner_width),
        ] {
            u.horizontal(|u| {
                let mut enabled = setting.is_some();
                if u.checkbox(&mut enabled, label).changed() {
                    *setting = enabled.then_some(w.nozzle.max(0.15));
                }
                if let Some(width) = setting {
                    u.add(
                        ui::DragValue::new(width)
                            .range(WallSettings::line_width_range(w.nozzle)).clamp_existing_to_range(false)
                            .speed(0.01)
                            .suffix(" mm"),
                    );
                }
            });
        }
    });
    u.collapsing("Larghezza e interstizi", |u| {
        let mut number = |s: &str, x: &mut f64, lo: f64, hi: f64| {
            u.horizontal(|u| {
                u.label(s);
                u.add(
                    ui::DragValue::new(x)
                        .range(lo..=hi)
                        .speed(if hi > 10. { 1. } else { 0.01 }),
                );
            });
        };
        number("Ugello (mm)", &mut w.nozzle, 0.1, WallSettings::MAX_NOZZLE);
        let max_feature = WallSettings::max_feature_percent(w.nozzle);
        number(
            "Dettaglio min. (%)",
            &mut w.min_feature_size,
            0.,
            max_feature,
        );
        number("Linea min. (%)", &mut w.min_bead_width, 0., max_feature);
        number(
            "Primo strato (%)",
            &mut w.initial_layer_min_bead_width,
            0.,
            max_feature,
        );
        number("Fattore lunghezza", &mut w.min_length_factor, 0., 25.);
        number(
            "Transizione (%)",
            &mut w.wall_transition_length,
            0.,
            WallSettings::MAX_TRANSITION_PERCENT,
        );
        number("Angolo limite (°)", &mut w.wall_transition_angle, 1., 59.);
        number("Segmento (mm)", &mut w.wall_maximum_resolution, 0.005, 0.5);
        number(
            "Deviazione (mm)",
            &mut w.wall_maximum_deviation,
            0.005,
            0.05,
        );
        number(
            "Filtro transizione (%)",
            &mut w.wall_transition_filter_deviation,
            0.,
            WallSettings::MAX_TRANSITION_PERCENT,
        );
        number("Filtro vuoti (mm)", &mut w.filter_out_gap_fill, 0., 1e6);
        if other_ratios {
            number("Flusso interstizi", &mut w.gap_fill_flow_ratio, 0.01, 3.);
        }
        u.horizontal(|u| {
            u.label("Distribuzione");
            u.add(ui::DragValue::new(&mut w.wall_distribution_count).range(1..=i32::MAX));
        });
        u.checkbox(&mut w.gap_fill, "Riempi interstizi");
    });
    u.collapsing("Ordine e giunzioni", |u| {
        u.checkbox(&mut w.infill_first, "Riempimento prima delle pareti");
        for (v, s) in [
            (Sequence::InnerOuter, "Interna / esterna"),
            (Sequence::OuterInner, "Esterna / interna"),
            (Sequence::InnerOuterInner, "Interna / esterna / interna"),
        ] {
            u.radio_value(&mut w.sequence, v, s);
        }
        u.checkbox(&mut w.clockwise, "Senso orario");
        u.checkbox(&mut w.unsupported_last, "Pareti senza appoggio per ultime");
        u.checkbox(
            &mut w.overhang_reverse,
            "Inverti gli sbalzi sugli strati pari",
        );
        if w.overhang_reverse {
            u.checkbox(&mut w.reverse_inner_only, "Solo pareti interne");
            u.horizontal(|u| {
                let t = &mut w.reverse_threshold;
                u.label("Soglia");
                u.checkbox(&mut t.percent, "%");
                let max = if t.percent { 1000. } else { 20. };
                u.add(
                    ui::DragValue::new(&mut t.value)
                        .range(0.0..=max)
                        .speed(if t.percent { 1. } else { 0.01 })
                        .suffix(if t.percent { " %" } else { " mm" }),
                );
            });
        }
        u.separator();
        for (v, s) in [
            (Seam::Aligned, "Allineata"),
            (Seam::Nearest, "Più vicina"),
            (Seam::Back, "Posteriore"),
            (Seam::AlignedBack, "Allineata sul retro"),
            (Seam::Random, "Casuale"),
        ] {
            u.radio_value(&mut w.seam, v, s);
        }
        u.checkbox(&mut w.staggered_inner_seams, "Sfalsa le giunzioni interne");
        u.add(ui::Slider::new(&mut w.seam_gap, 0.0..=100.).text("Spazio %"));
        u.checkbox(&mut w.wipe_before_external_loop, "Avvicinati alla giunzione dall'interno");
        u.checkbox(&mut w.wipe_on_loops, "Rientra alla fine dell'anello");
        u.checkbox(&mut w.wipe_inward, "Pulisci verso le pareti interne");
        if w.wipe_inward {
            let d=&mut w.wipe_inward_distance;
            u.horizontal(|u| {
                u.label("Distanza");
                if u.checkbox(&mut d.percent, "%").changed() {
                    let width=w.outer_width.unwrap_or(w.nozzle);
                    d.value=if d.percent { (100.*d.value/width).min(100.) } else {d.value*width/100.};
                }
                u.add(ui::DragValue::new(&mut d.value)
                    .range(0.0..=if d.percent {100.} else {2.})
                    .speed(if d.percent {1.} else {0.01})
                    .suffix(if d.percent {" %"} else {" mm"}));
            });
            u.small("Percentuale della larghezza estrusa. Attiva la pulizia dell'ugello in Spostamenti e retrazione.");
        }
    });
    u.collapsing("Giunzione a sciarpa", |u| {
        let scarf = &mut w.scarf;
        for (v, s) in [
            (Scope::None, "Disattivata"),
            (Scope::External, "Solo contorni"),
            (Scope::All, "Contorni e fori"),
        ] {
            u.radio_value(&mut scarf.scope, v, s);
        }
        if scarf.scope == Scope::None {
            return;
        }
        u.checkbox(&mut scarf.inner, "Anche pareti interne");
        u.checkbox(&mut scarf.conditional, "Solo su pareti lisce");
        if scarf.conditional {
            u.add(ui::Slider::new(&mut scarf.angle, 0..=180).text("Angolo °"));
            u.add(ui::Slider::new(&mut scarf.overhang, 0.0..=100.).text("Sbalzo %"));
        }
        u.checkbox(&mut scarf.entire, "Intero anello");
        if !scarf.entire {
            u.horizontal(|u| {
                u.label("Lunghezza");
                u.add(
                    ui::DragValue::new(&mut scarf.length)
                        .range(0.0..=1e6)
                        .speed(0.1)
                        .suffix(" mm"),
                );
            });
        }
        u.horizontal(|u| {
            u.label("Passi minimi");
            u.add(ui::DragValue::new(&mut scarf.steps).range(1..=u16::MAX));
        });
        for (label, amount, unit, min) in [
            ("Altezza iniziale", &mut scarf.start, "mm", 0.),
            ("Velocità", &mut scarf.speed, "mm/s", 1.),
        ] {
            u.horizontal(|u| {
                u.label(label);
                u.add(
                    ui::DragValue::new(&mut amount.value)
                        .range(min..=1e6)
                        .speed(if amount.percent { 1. } else { 0.01 }),
                );
                u.selectable_value(&mut amount.percent, true, "%");
                u.selectable_value(&mut amount.percent, false, unit);
            });
        }
        u.add(ui::Slider::new(&mut scarf.flow, 0.0..=2.).text("Flusso"));
    });
}

fn main() -> eframe::Result {
    let options = NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: ui::ViewportBuilder::default()
            .with_inner_size([1130., 735.])
            .with_min_inner_size([740., 480.]),
        ..Default::default()
    };
    eframe::run_native(
        "Orca in Rust | laboratorio",
        options,
        Box::new(|cc| {
            let mut visuals = ui::Visuals::dark();
            visuals.panel_fill = ui::Color32::from_rgb(27, 34, 44);
            cc.egui_ctx.set_visuals(visuals);
            let mut studio = Studio::new();
            if let Some(path) = std::env::args_os().nth(1) {
                studio.input = path.to_string_lossy().into_owned();
                studio.open_input();
            }
            Ok(Box::new(studio))
        }),
    )
}

struct Studio {
    session: Session,
    input: String,
    imported: std::path::PathBuf,
    output: String,
    model_output: String,
    layer: usize,
    zoom: f32,
    preview: bool,
    status: Option<(String, bool)>,
    show_travel: bool,
    show_seams: bool,
    show_probes: bool,
    editor: profiles::Editor,
    plate: bed_view::BedView,
    paint: paint::Editor,
    flow_drafts: flow::Drafts,
    solid_draft: Option<String>,
    seam_draft: Option<Vec<orca_rust_core::mesh::SeamBox>>,
    volume_editor: volumes::Editor,
    height_editor: heights::Editor,
    brim_editor: adhesion::Editor,
    rotation_draft: Option<[String; 2]>,
}
impl Studio {
    fn new() -> Self {
        Self {
            session: Session::new(Settings {
                volume: Volume {
                    x: 220.,
                    y: 220.,
                    z: 250.,
                },
                position: [95., 95.],
                height: 0.2,
                width: 0.4,
            }),
            input: String::new(),
            imported: Default::default(),
            output: "modello.simulation.gcode".into(),
            model_output: "modello.3mf".into(),
            layer: 0,
            zoom: 1.,
            preview: false,
            status: None,
            show_travel: false,
            show_seams: true,
            show_probes: true,
            editor: profiles::Editor::default(),
            plate: Default::default(),
            paint: paint::Editor::default(),
            flow_drafts: Default::default(),
            solid_draft: None,
            seam_draft: None,
            volume_editor: Default::default(),
            height_editor: Default::default(),
            brim_editor: Default::default(),
            rotation_draft: None,
        }
    }
    fn open_input(&mut self) {
        self.session.clear();
        self.seam_draft = None;
        self.volume_editor = Default::default();
        self.height_editor = Default::default();
        self.brim_editor = Default::default();
        self.paint = paint::Editor::default();
        self.layer = 0;
        self.preview = false;
        let result = read_model(Path::new(self.input.trim())).and_then(|b| {
            self.session.import_file(&b, Path::new(self.input.trim()))?;
            self.imported = Path::new(self.input.trim()).to_owned();
            Ok(orca_rust_core::mesh::Model::is_3mf(&b))
        });
        self.status = Some(match result {
            Ok(true) => (
                "3MF caricato con geometria e annotazioni. Resta attivo il profilo corrente."
                    .into(),
                false,
            ),
            Ok(false) => ("Modello caricato.".into(), false),
            Err(e) => (e, true),
        });
    }
}
fn read_model(p: &Path) -> Result<Vec<u8>, String> {
    let f = File::open(p).map_err(|e| format!("Non riesco ad aprire il modello: {e}"))?;
    if !f.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Indica un file STL o 3MF regolare.".into());
    }
    let mut buffer = Vec::new();
    f.take(INPUT_LIMIT + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    if buffer.len() as u64 > INPUT_LIMIT {
        return Err("Il file supera 64 MiB.".into());
    }
    Ok(buffer)
}

fn slicing_controls(
    u: &mut ui::Ui,
    slicing: &mut orca_rust_core::slicing::Slicing,
    gcode: &mut orca_rust_core::job::gcode::Gcode,
) {
    use orca_rust_core::slicing::SlicingMode;
    u.collapsing("Interpretazione dei contorni", |u| {
        for (mode, label) in [
            (SlicingMode::Strict, "Convalida rigorosa"),
            (SlicingMode::Regular, "Regolare"),
            (SlicingMode::EvenOdd, "Pari e dispari"),
            (SlicingMode::CloseHoles, "Chiudi tutti i fori"),
        ] {
            u.radio_value(&mut slicing.mode, mode, label);
        }
        let mut automatic = slicing.closing_radius.is_none();
        if u.checkbox(&mut automatic, "Raggio predefinito").changed() {
            slicing.closing_radius = (!automatic).then(|| slicing.radius());
        }
        u.horizontal(|u| {
            u.label("Raggio di chiusura");
            let mut radius = slicing.radius();
            if u.add_enabled(
                !automatic,
                ui::DragValue::new(&mut radius)
                    .speed(0.001)
                    .range(0.0..=f64::INFINITY)
                    .suffix(" mm"),
            )
            .changed()
            {
                slicing.closing_radius = Some(radius);
            }
        });
        u.small("Chiude fessure fino a circa due volte il raggio.");
        u.horizontal(|u| {
            u.label("Risoluzione");
            u.add(
                ui::DragValue::new(&mut slicing.resolution)
                    .speed(0.001)
                    .range(0.0..=f64::INFINITY)
                    .suffix(" mm"),
            );
        });
    });
    u.collapsing("G-code di simulazione", |u| {
        u.radio_value(
            &mut gcode.high_precision,
            None,
            "Precisione originale del simulatore",
        );
        u.radio_value(
            &mut gcode.high_precision,
            Some(false),
            "Standard (XYZ 3, E 5 decimali)",
        );
        u.radio_value(
            &mut gcode.high_precision,
            Some(true),
            "Alta (XYZ 4, E 6 decimali)",
        );
        use orca_rust_core::job::gcode::ArcFitting;
        u.label("Archi G2/G3");
        u.radio_value(&mut gcode.arcs, ArcFitting::Disabled, "Disattivati");
        u.radio_value(
            &mut gcode.arcs,
            ArcFitting::Sparse,
            "Solo riempimento sparso",
        );
        u.radio_value(
            &mut gcode.arcs,
            ArcFitting::Enabled,
            "Tutti i percorsi compatibili",
        );
        if gcode.arcs == ArcFitting::Enabled && slicing.resolution == 0. {
            u.small("Con risoluzione zero, pareti e superfici restano lineari.");
            if u.button("Imposta risoluzione a 0,01 mm").clicked() {
                slicing.resolution = 0.01;
            }
        }
        u.checkbox(&mut gcode.relative, "Estrusione relativa");
        u.checkbox(&mut gcode.comments, "Commenti dettagliati");
        u.checkbox(&mut gcode.line_numbers, "Numera le righe del G-code")
            .on_hover_text("Inizia da N1 e include commenti e righe vuote.");
        u.checkbox(&mut gcode.label_objects, "Etichetta oggetto nei commenti");
        u.checkbox(&mut gcode.exclude_object, "Comandi di esclusione oggetto");
        if gcode.exclude_object {
            u.small("Un solo oggetto. Klipper usa il contorno, Marlin e RepRapFirmware usano M486. Repetier non emette comandi.");
            u.horizontal(|u| {
                u.label("Tolleranza contorno Klipper");
                u.add(ui::DragValue::new(&mut gcode.exclude_tolerance).speed(0.01).range(0.0..=5.0).suffix(" mm"));
            });
        }
        u.horizontal(|u| {
            u.label("Offset estrusore");
            for (axis,d) in ["X","Y"].into_iter().zip(&mut gcode.extruder_offset){
                u.add(ui::DragValue::new(d).prefix(axis).speed(0.01).range(-1000.0..=1000.0).suffix(" mm"));
            }
        });
        u.small("L’offset XY viene sottratto dalle coordinate inviate al carrello.");
        u.horizontal(|u| {
            u.label("Offset Z");
            u.add(
                ui::DragValue::new(&mut gcode.z_offset)
                    .speed(0.0001)
                    .suffix(" mm"),
            );
        });
        u.small("L’offset Z viene applicato solo al file esportato.");
    });
}

fn dimension_controls(u: &mut ui::Ui, values: &mut orca_rust_core::dimensions::Dimensions) {
    u.collapsing("Rendi stampabili gli sbalzi", |u| {
        let overhang = &mut values.overhang;
        u.checkbox(&mut overhang.enabled, "Aggiungi materiale sotto gli sbalzi");
        u.small("Modifica la geometria affettata, anche sotto i ponti. Il file originale resta invariato.");
        u.add_enabled_ui(overhang.enabled, |u| {
            u.add(ui::Slider::new(&mut overhang.angle, 0.0..=90.).suffix("°").text("Angolo dalla verticale"));
            u.horizontal(|u| {
                u.label("Area limite dei fori");
                u.add(ui::DragValue::new(&mut overhang.hole_area).range(0.0..=f64::MAX).speed(0.1).suffix(" mm²"));
            });
            u.small("Conserva i fori ciechi dal basso sotto questa soglia. Con 0 mm² possono riempirsi.");
        });
    });
    u.collapsing("Compensazione dimensionale", |u| {
        u.small("I valori positivi allargano il contorno o il foro su ogni lato.");
        for (label, v) in [
            ("Contorno XY", &mut values.contour),
            ("Fori XY", &mut values.hole),
        ] {
            u.horizontal(|u| {
                u.label(label);
                u.add(ui::DragValue::new(v).speed(0.01).suffix(" mm"));
            });
        }
        let holes = &mut values.polyholes;
        u.checkbox(&mut holes.enabled, "Converti i fori circolari in poligoni");
        if holes.enabled {
            u.horizontal(|u| {
                u.label("Tolleranza");
                u.add(
                    ui::DragValue::new(&mut holes.threshold.value)
                        .speed(0.001)
                        .range(0.0..=f64::MAX),
                );
                u.checkbox(&mut holes.threshold.percent, "% del raggio")
                    .on_hover_text("Se disattivata, la tolleranza è in mm.");
            });
            u.horizontal(|u| {
                u.label("Lati massimi");
                u.add(ui::DragValue::new(&mut holes.max_edges).range(3..=usize::MAX));
            });
            u.checkbox(&mut holes.twist, "Ruota a ogni strato");
            u.small("Il poligono circoscritto richiede spazio intorno al foro.");
        }
        u.strong("Piede d'elefante");
        u.horizontal(|u| {
            u.label("Riduzione iniziale");
            u.add(
                ui::DragValue::new(&mut values.foot)
                    .speed(0.01)
                    .range(0.0..=f64::MAX)
                    .suffix(" mm"),
            );
        });
        u.horizontal(|u| {
            u.label("Strati");
            u.add(ui::DragValue::new(&mut values.layers).range(1..=usize::MAX));
        });
        u.add(
            ui::Slider::new(&mut values.density, 50.0..=100.0)
                .text("Solido interno al secondo strato")
                .suffix("%"),
        );
        u.checkbox(&mut values.follow_brim, "Brim sul profilo ridotto");
        u.small("La riduzione sfuma sui primi strati. Con il raft la geometria resta invariata.");
    });
}

fn layer_height_controls(u: &mut ui::Ui, heights: &mut orca_rust_core::slice::LayerHeights) {
    u.collapsing("Altezza Z finale", |u| {
        u.radio_value(&mut heights.precise, None, "Ultimo strato parziale");
        u.radio_value(&mut heights.precise, Some(false), "Strati uniformi");
        u.radio_value(
            &mut heights.precise,
            Some(true),
            "Correzione sugli ultimi cinque",
        );
        if heights.precise == Some(true) {
            for (label, v) in [("Minimo", &mut heights.min), ("Massimo", &mut heights.max)] {
                u.horizontal(|u| {
                    u.label(label);
                    u.add(
                        ui::DragValue::new(v)
                            .speed(0.01)
                            .range(0.0..=LayerHeights::MAX_HEIGHT)
                            .suffix(" mm"),
                    );
                });
            }
            u.small(
                "0 usa 0,07 mm per il minimo e il 75% del diametro dell’ugello per il massimo.",
            );
        }
    });
}

impl App for Studio {
    fn update(&mut self, ctx: &ui::Context, _: &mut eframe::Frame) {
        self.render(ctx);
    }
}
impl Studio {
    fn render(&mut self, ctx: &ui::Context) {
        let drops = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(path) = drops.first().and_then(|d| d.path.as_ref()) {
            self.input = path.to_string_lossy().into_owned();
            self.open_input();
        }
        ui::TopBottomPanel::top("bar").show(ctx, |u| {
            u.add_space(6.);
            u.horizontal(|u| {
                u.heading(ui::RichText::new("ORCA / RUST").color(ACCENT));
                u.separator();
                if u.selectable_label(!self.preview, "1  Prepara").clicked() {
                    self.preview = false;
                }
                let sel = ui::Button::selectable(self.preview, "2  Anteprima");
                if u.add_enabled(
                    self.session.job().is_some() && !self.volume_editor.pending(),
                    sel,
                )
                .clicked()
                {
                    self.preview = true;
                }
                u.separator();
                if u.button("Profilo JSON…").clicked() {
                    self.editor.open = true;
                }
                u.label("SOLO SIMULAZIONE");
            });
            u.add_space(6.);
        });
        if self.editor.render(ctx, &mut self.session) {
            let info = self.session.profile_details();
            self.plate
                .configure(self.editor.bed_paths(info), info.bambu());
            self.solid_draft = None;
            self.rotation_draft = None;
            self.flow_drafts = Default::default();
            self.layer = 0;
            self.preview = false;
            self.status = None;
        }
        ui::SidePanel::right("settings")
            .default_width(255.)
            .resizable(false)
            .show(ctx, |u| {
                ui::ScrollArea::vertical().show(u, |u| {
                    u.heading("Piatto");
                    let volume=self.session.settings().volume;
                    u.label(format!("FDM · {} × {} × {} mm",volume.x,volume.y,volume.z))
                        .on_hover_text("In Profilo JSON imposta printable_area, printable_height e bed_exclude_area.");
                    self.plate.controls(u,&mut self.editor);
                    if self.session.bed().extruder_area().is_some() {
                        u.colored_label(ui::Color32::LIGHT_GREEN,"Verde · area dell’estrusore");
                    }
                    if let Some(z)=self.session.bed().extruder_height(){
                        u.small(format!("Altezza estrusore · {z} mm"));
                    }
                    if self.session.bed().exclusion().is_some() {
                        u.colored_label(ui::Color32::LIGHT_RED, "Rosso · zona esclusa dalla stampa");
                    }
                    if self.session.wrapping_active() {
                        u.colored_label(ui::Color32::LIGHT_BLUE, "Azzurro · zona riservata nella disposizione automatica");
                    }
                    let obstacles=self.session.bed().collisions();
                    if !obstacles.is_empty() {
                        u.collapsing(ui::RichText::new(format!("Volumi di collisione · {}",obstacles.len())).color(COLLISION),|u|{
                            u.small("In anteprima il contorno arancione indica un volume attivo nello spessore dello strato.");
                            for (i,c) in obstacles.iter().enumerate(){
                                u.label(format!("{}   Z {} – {} mm",i+1,c.bottom,c.top));
                            }
                        });
                    }
                    u.add_space(10.);
                    u.horizontal(|u|{
                        u.label("Rotazione Z dei prossimi STL");
                        let mut angle=self.session.preferred_orientation();
                        if u.add(ui::DragValue::new(&mut angle).range(-360.0..=360.).suffix("°")).changed(){
                            self.session.set_preferred_orientation(angle);
                        }
                    });
                    u.label("Importa o trascina un file STL o 3MF");
                    u.text_edit_singleline(&mut self.input);
                    if u.button("Apri STL o 3MF").clicked() {
                        self.open_input();
                    }
                    if let Some(mesh) = self.session.mesh() {
                        u.small(format!("{} triangoli", mesh.face_count()));
                        if !mesh.infill_volumes().is_empty() {
                            u.colored_label(volume_color(VolumeRole::Infill), format!("Riempimento ({})", mesh.infill_volumes().len()));
                        }
                        if mesh.negative_volumes().len() > 0 {
                            u.colored_label(volume_color(VolumeRole::Negative),format!("Sottrai ({})",mesh.negative_volumes().len()));
                        }
                        if mesh.support_volumes().len() > 0 {
                            u.small("Volumi sul modello");
                            for (kind, label) in [(SupportVolumeKind::Enforcer, "Forza"), (SupportVolumeKind::Blocker, "Escludi")] {
                                let count = mesh.support_volumes().filter(|(k, _)| *k == kind).count();
                                if count > 0 {
                                    u.colored_label(support_color(kind), format!("{label} ({count})"));
                                }
                            }
                        }
                    }
                    u.separator();
                    let mut s = self.session.settings();
                    let mut changed = false;
                    if self.session.mesh().is_some() {
                        let mut pose = self.session.pose();
                        u.horizontal(|u| {
                            u.label("Rotazione sul piatto (Z)");
                            u.add(ui::DragValue::new(&mut pose.instance_z).range(-360.0..=360.).suffix("°"));
                        });
                        u.collapsing("Ruota geometria", |u| {
                            u.small("Rotazioni in ordine X, Y, Z intorno al centro dell’ingombro. La base torna sul piatto.");
                            u.horizontal_wrapped(|u| {
                                for (axis, angle) in ["X", "Y", "Z"].into_iter().zip(&mut pose.object) {
                                    u.label(axis);
                                    u.add(ui::DragValue::new(angle).range(-360.0..=360.).suffix("°"));
                                }
                            });
                            u.label("Orientamento automatico");
                            u.small("Ricalcola le rotazioni dal modello originale. Dopo la rotazione verifica la posizione sul piatto.");
                            u.horizontal_wrapped(|u| {
                                for (label,mode) in [("Riduci area supporti",OrientMode::Area),("Riduci volume supporti",OrientMode::Volume)] {
                                    if u.button(label).clicked(){
                                        match self.session.auto_orientation(mode){
                                            Ok(choice)=>pose=choice.pose,
                                            Err(e)=>self.status=Some((e,true)),
                                        }
                                    }
                                }
                            });
                            if u.button("Azzera tutte le rotazioni").clicked() {
                                pose = Default::default();
                            }
                        });
                        u.collapsing("Volumi e modificatori", |u| {
                            if self.volume_editor.controls(u, &mut self.session) {
                                changed = true;
                                self.paint.open = false;
                            }
                            if self.volume_editor.pending() {
                                self.preview = false;
                            }
                        });
                        u.collapsing("Giunzione precisa", |u| {
                            match seams::controls(u,&mut self.session,&mut self.seam_draft) {
                                Ok(applied)=>changed|=applied,
                                Err(e)=>self.status=Some((e,true)),
                            }
                        });
                        if u.toggle_value(&mut self.paint.open, "Dipingi il modello").changed() {
                            self.preview=false;
                        }
                        if self.session.pose() != pose {
                            match self.session.set_pose(pose) {
                                Ok(()) => changed = true,
                                Err(e) => self.status = Some((e, true)),
                            }
                        }
                    }
                    if let Some(position)=self.session.centered_position()
                        && u.button("Centra sul piatto").on_hover_text("Centra il modello nell’area dell’estrusore o sul piatto. Controlla le zone escluse prima di affettare.").clicked() {
                        s.position=position;
                        changed=true;
                    }
                    if self.session.mesh().is_some()
                        && u.button("Disponi con margine").on_hover_text("Centra l’ingombro con margine per i supporti. Controlla le zone escluse.").clicked()
                    {
                        match self.session.try_arranged_position(){
                            Ok(position)=>{s.position=position;changed=true;}
                            Err(message)=>self.status=Some((message,true)),
                        }
                    }
                    for (name, value) in ["X", "Y"].into_iter().zip(&mut s.position) {
                        changed |= u
                            .horizontal(|u| {
                                u.label(name);
                                u.add(ui::DragValue::new(value).speed(0.5).suffix(" mm"))
                                    .changed()
                            })
                            .inner;
                    }
                    changed |= u
                        .horizontal(|u| {
                            u.label("Altezza strato");
                            u.add(
                                ui::DragValue::new(&mut s.height)
                                    .range(LayerHeights::RANGE)
                                    .speed(0.01)
                                    .suffix(" mm"),
                            )
                            .changed()
                        })
                        .inner;
                    changed |= u
                        .horizontal(|u| {
                            u.label("Larghezza linea");
                            u.add(
                                ui::DragValue::new(&mut s.width)
                                    .range(WallSettings::line_width_range(self.session.walls().nozzle)).clamp_existing_to_range(false)
                                    .speed(0.01)
                                    .suffix(" mm"),
                            )
                            .changed()
                        })
                        .inner;
                    u.separator();
                    let mut material = self.session.material();
                    let mut diameter = self.session.filament_diameter();
                    let mut vendor = self.session.filament_vendor().to_owned();
                    material::controls(u, &mut material, &mut diameter, &mut vendor);
                    profiles::details(u, self.session.profile_details());
                    let mut probing = self.session.probing();
                    probing::controls(u,&mut probing);
                    let mut temperature = self.session.temperature();
                    temperature::controls(u, &mut temperature, self.session.dynamics().flavor);
                    let mut dimensions = self.session.dimensions();
                    let mut travel = self.session.travel();
                    travel::controls(u, &mut travel);
                    let mut rates = self.session.rates();
                    flow::rates(u, &mut rates);
                    let (mut volumetric, mut max_flow) = self.session.volumetric();
                    flow::volumetric(u, &mut volumetric, &mut max_flow);
                    let mut cooling = self.session.cooling();
                    cooling::controls(u, &mut cooling);
                    let mut dynamics = self.session.dynamics();
                    dynamics::controls(u, &mut dynamics);
                    let mut small = self.session.small_area().clone();
                    let mut pressure = self.session.pressure().clone();
                    flow::controls(u, &mut small, &mut pressure, &mut self.flow_drafts);
                    let mut gcode = self.session.gcode();
                    slicing_controls(u, &mut dimensions.slicing, &mut gcode);
                    dimension_controls(u, &mut dimensions);
                    let mut heights = self.session.heights();
                    layer_height_controls(u, &mut heights);
                    if self.session.mesh().is_some() {
                        u.collapsing("Altezza variabile degli strati", |u| {
                            match self.height_editor.controls(u,&mut self.session) {
                                Ok(applied)=>changed|=applied,
                                Err(e)=>self.status=Some((e,true)),
                            }
                        });
                    }
                    let mut process = self.session.process();
                    ui::Grid::new("process").show(u, |u| {
                        for (label, val, range) in [
                            ("Pareti", &mut process.walls, 1..=10),
                            ("Riempimento (%)", &mut process.density, 0..=100),
                        ] {
                            u.label(label);
                            u.add(ui::DragValue::new(val).range(range));
                            u.end_row();
                        }
                        for (label, val) in [
                            ("Strati superiori", &mut process.top),
                            ("Strati inferiori", &mut process.bottom),
                        ] {
                            u.label(label);
                            u.add(ui::DragValue::new(val).range(0..=orca_rust_core::job::Process::MAX_SHELL_LAYERS));
                            u.end_row();
                        }
                        u.label("Angolo");
                        u.add(
                            ui::DragValue::new(&mut process.angle)
                                .range(0.0..=180.)
                                .suffix("°"),
                        );
                        u.end_row();
                    });
                    u.add_enabled_ui(process.density > 0 && process.density < 100, |u| {
                        u.horizontal_wrapped(|u| {
                            u.selectable_value(
                                &mut process.pattern,
                                Infill::Rectilinear,
                                "Rettilineo",
                            );
                            u.selectable_value(
                                &mut process.pattern,
                                Infill::Aligned,
                                "Rettilineo allineato",
                            );
                            u.selectable_value(&mut process.pattern, Infill::Grid, "Griglia");
                            u.selectable_value(
                                &mut process.pattern,
                                Infill::Concentric,
                                "Concentrico",
                            );
                            u.selectable_value(
                                &mut process.pattern,
                                Infill::Triangles,
                                "Triangoli",
                            );
                            u.selectable_value(&mut process.pattern, Infill::Stars, "Tri-esagono");
                            u.selectable_value(&mut process.pattern, Infill::Cubic, "Cubico");
                            u.selectable_value(
                                &mut process.pattern,
                                Infill::QuarterCubic,
                                "Cubico a quarti",
                            );
                            for (pattern, label) in [
                                (Infill::AdaptiveCubic, "Cubico adattivo"),
                                (Infill::Lightning, "Fulmine (Lightning)"),
                                (Infill::SupportCubic, "Cubico di supporto"),
                                (Infill::ZigZag, "Zig zag"),
                                (Infill::CrossZag, "Zig zag incrociato"),
                                (Infill::LockedZag, "Zig zag a incastro"),
                                (Infill::Line, "Linea"),
                                (Infill::Honeycomb, "Nido d’ape"),
                                (Infill::CrossHatch, "Tratteggio incrociato"),
                                (Infill::Honeycomb3D, "Nido d’ape 3D"),
                                (Infill::LateralHoneycomb, "Nido d’ape laterale"),
                                (Infill::LateralLattice, "Reticolo laterale"),
                            ] {
                                u.selectable_value(&mut process.pattern, pattern, label);
                            }
                            u.selectable_value(&mut process.pattern, Infill::Gyroid, "Giroide");
                            u.selectable_value(&mut process.pattern, Infill::SchwarzD, "Schwarz D");
                            u.selectable_value(
                                &mut process.pattern,
                                Infill::FischerKoch,
                                "Fischer–Koch",
                            );
                            for (pattern, label) in surfaces::CURVES {
                                u.selectable_value(
                                    &mut process.pattern,
                                    Infill::Plane(pattern),
                                    label,
                                );
                            }
                        });
                        if matches!(process.pattern, Infill::AdaptiveCubic | Infill::SupportCubic) {
                            u.small("La griglia cubica 3D ha orientamento fisso. Angolo e sequenza di rotazione non modificano il riempimento sparso.");
                        }
                    });
                    if let Some(layers) =
                        surfaces::solid_layers(u, self.session.extra_solid(), &mut self.solid_draft)
                    {
                        self.session.set_extra_solid(layers);
                        self.preview = false;
                        self.layer = 0;
                        self.status = None;
                    }
                    if let Some(rotations) =
                        surfaces::rotations(u, self.session.rotations(), &mut self.rotation_draft)
                    {
                        self.session.set_rotations(rotations);
                        self.preview = false;
                        self.layer = 0;
                        self.status = None;
                    }
                    let mut surface = self.session.surface();
                    let mut ratios = self.session.other_ratios();
                    u.checkbox(&mut ratios, "Flussi specifici per ruolo");
                    let mut support = self.session.support();
                    let mut adhesion = self.session.adhesion();
                    match adhesion::controls(u, &mut adhesion, support.raft_layers > 0,&mut self.brim_editor,&mut self.session) {
                        Ok(true)=>{self.preview=false;self.layer=0;self.status=None;}
                        Ok(false)=>{}
                        Err(e)=>self.status=Some((e,true)),
                    }
                    supports::controls(u, &mut support, ratios, &mut surface.speed,self.session.walls().nozzle);
                    surfaces::controls(u, &mut surface, ratios, process);
                    let mut walls = self.session.walls();
                    let mut vase=self.session.vase();
                    vase_controls(u,&mut vase,gcode.relative);
                    wall_controls(u, &mut walls, ratios);
                    if changed
                        || process != self.session.process()
                        || vase != self.session.vase()
                        || walls != self.session.walls()
                        || ratios != self.session.other_ratios()
                        || travel != self.session.travel()
                        || (volumetric, max_flow) != self.session.volumetric()
                        || rates != self.session.rates()
                        || cooling != self.session.cooling()
                        || temperature != self.session.temperature()
                        || probing != self.session.probing()
                        || dynamics != self.session.dynamics()
                        || small != *self.session.small_area()
                        || pressure != *self.session.pressure()
                        || gcode != self.session.gcode()
                        || vendor != self.session.filament_vendor()
                        || material != self.session.material()
                        || diameter != self.session.filament_diameter()
                        || dimensions != self.session.dimensions()
                        || heights != self.session.heights()
                        || adhesion != self.session.adhesion()
                        || support != self.session.support()
                        || surface != self.session.surface()
                    {
                        self.session.set_other_ratios(ratios);
                        self.session.set_surface(surface);
                        self.session.set_heights(heights);
                        self.session.set_travel(travel);
                        self.session.set_gcode(gcode);
                        self.session.set_rates(rates);
                        self.session.set_volumetric(volumetric, max_flow);
                        self.session.set_cooling(cooling);
                        self.session.set_temperature(temperature);
                        self.session.set_probing(probing);
                        self.session.set_dynamics(dynamics);
                        self.session.set_flow_controls(small, pressure);
                        self.session.set_material(material, diameter);
                        self.session.set_filament_vendor(&vendor);
                        self.session.set_dimensions(dimensions);
                        self.session.set_adhesion(adhesion);
                        self.session.set_support(support);
                        self.session.set_vase(vase);
                        self.session.set_walls(walls);
                        self.session.set_process(process);
                        self.session.set_settings(s);
                        self.preview = false;
                        self.layer = 0;
                        self.status = None;
                    }
                    if self.volume_editor.pending() {
                        u.small("Applica o annulla la modifica in Volumi e modificatori.");
                    }
                    if self.height_editor.pending() {
                        u.small("Applica o scarta la bozza in Altezza variabile degli strati.");
                    }
                    if u.add_enabled(
                        self.session.mesh().is_some() && !self.height_editor.pending() && !self.volume_editor.pending(),
                        ui::Button::new("Affetta modello"),
                    )
                    .clicked()
                    {
                        self.layer = 0;
                        let result = self.session.prepare();
                        self.preview = result.is_ok();
                        self.status = Some(match result {
                            Ok(()) => ("Anteprima pronta.".into(), false),
                            Err(e) => (e, true),
                        });
                    }
                    u.separator();
                    if let Some(message) = self.session.job().and_then(|job| job.warning()) {
                        u.colored_label(ui::Color32::YELLOW, message);
                    }
                    if let Some(job) = self.session.job() {
                        material::estimate(u, job.usage(), self.session.material());
                        if job.reports_time(){
                            let estimate=job.estimate();
                            u.label(format!("Movimento stimato {} · costo totale {:.2}",estimate.short_time(),estimate.total_cost));
                        }
                    }
                    u.heading("3  Esporta");
                    if let Some(source) = self.session.source_mesh() {
                        u.small("Il 3MF conserva geometria, posizione, colori, giunzioni, altezze variabili, volumi e modificatori di riempimento. I preset restano separati.");
                        u.text_edit_singleline(&mut self.model_output);
                        let pending = self.seam_draft.as_ref().is_some_and(|boxes|
                            boxes.iter().copied().ne(source.seam_boxes().map(|(spec, _)| spec)));
                        if pending {
                            u.small("Applica i volumi in Giunzione precisa prima di salvare.");
                        }
                        if u.add_enabled(!pending && !self.height_editor.pending() && !self.volume_editor.pending(), ui::Button::new("Salva nuovo 3MF")).clicked() {
                            self.status = Some(match self.session.save_3mf(Path::new(self.model_output.trim())) {
                                Ok(()) => ("Modello 3MF salvato.".into(), false),
                                Err(e) => (e, true),
                            });
                        }
                        u.separator();
                    }
                    u.small("Solo simulazione. Non inviare alla stampante.");
                    if let Some(job)=self.session.job() && (job.has_filename_format() || job.uses_3mf()) && u.button("Usa nome del profilo").clicked(){
                        match job.suggested_filename(&self.imported){
                            Ok(name)=>{
                                let current=Path::new(self.output.trim());
                                self.output=if current.is_dir(){current.join(name)}else{current.with_file_name(name)}.to_string_lossy().into_owned();
                                self.status=None;
                            }
                            Err(why)=>self.status=Some((why,true)),
                        }
                    }
                    u.text_edit_singleline(&mut self.output);
                    if let Some(job) = self.session.job()
                        && !self.volume_editor.pending()
                        && u.button(if job.uses_3mf() {"Salva .gcode.3mf"}else{"Salva G-code"}).clicked()
                    {
                        let result = job.save_simulation(Path::new(self.output.trim()));
                        self.status = Some(match result {
                            Ok(()) => ("G-code di simulazione salvato.".into(), false),
                            Err(e) => (format!("Esportazione non riuscita: {e}"), true),
                        });
                    }
                    if let Some((s, error)) = &self.status {
                        u.add_space(8.);
                        u.colored_label(
                            if *error {
                                ui::Color32::LIGHT_RED
                            } else {
                                ACCENT
                            },
                            s,
                        );
                    }
                });
            });
        ui::TopBottomPanel::bottom("layer").show(ctx, |u| {
            u.horizontal(|u| {
                if self.preview
                    && let Some(job) = self.session.job()
                {
                    u.add(
                        ui::Slider::new(&mut self.layer, 0..=job.layers().len() - 1)
                            .text("Strato (indice)"),
                    );
                    u.label(format!(
                        "{}/{} · Z {:.2} mm",
                        self.layer + 1,
                        job.layers().len(),
                        job.layers()[self.layer].z
                    ));
                    if let Some(load) = job.layer_load(self.layer) {
                        u.label(format!(
                            "Carico prima dello strato {:.4} g · precedente {:.4} g",
                            load.accumulated_g, load.previous_g
                        ));
                        u.label(format!("Limite Y {:.2} mm/s²", load.acceleration_y));
                    }
                    let selected = &job.layers()[self.layer];
                    if self.session.surface().contour.enabled {
                        let range = selected
                            .moves
                            .iter()
                            .filter(|m| m.extrude)
                            .flat_map(|m| m.contour)
                            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), z| {
                                (lo.min(z), hi.max(z))
                            });
                        if range.0.is_finite() && range != (0., 0.) {
                            u.label(format!(
                                "Profilo Z da {:.3} a {:.3} mm",
                                selected.z + f64::from(range.0),
                                selected.z + f64::from(range.1)
                            ));
                        }
                    }
                    if let Some(ramp) = selected.moves.iter().find_map(|m| m.spiral) {
                        if ramp.from == 1. {
                            u.label("Giro finale a quota costante");
                        } else {
                            u.label(format!(
                                "Spirale da Z {:.2} a {:.2} mm",
                                selected.z - selected.thickness,
                                selected.z
                            ));
                        }
                    }
                    if let Some(mesh) = job.bed_mesh() {
                        probing::summary(u, mesh, &mut self.show_probes);
                    }
                    if let Some(tower)=job.tower_preview(){
                        u.collapsing(ui::RichText::new("Ingombro stimato della torre").color(ui::Color32::LIGHT_GRAY), |u|{
                            u.label(format!("{:.2} × {:.2} mm · bordo {:.2} mm",tower.width,tower.depth,tower.brim));
                            u.small(format!("Dislivello massimo stimato in caso di discesa della testa · {:.2} mm",tower.allowed_rise));
                            u.small("In viola il primo strato stimato con il bordo. La torre non viene estrusa.");
                            for message in &tower.conflicts{u.colored_label(ui::Color32::LIGHT_RED,*message);}
                        });
                    }
                    u.checkbox(&mut self.show_travel, "Spostamenti");
                    u.checkbox(&mut self.show_seams, "Giunzioni")
                        .on_hover_text("Bianco: giunzione normale. Giallo: giunzione a sciarpa.");
                } else {
                    u.label("Vista modello");
                }
                if self.preview || !self.paint.open {
                    u.add(ui::Slider::new(&mut self.zoom, 0.7..=12.).text("Zoom"));
                }
            });
        });
        ui::CentralPanel::default().show(ctx, |u| {
            if self.preview {
                u.horizontal_wrapped(|u| {
                    if self.show_travel
                        && let Some(job) = self.session.job()
                    {
                        let count = job.layers()[self.layer].retractions.len();
                        if count > 0 {
                            u.colored_label(
                                ui::Color32::LIGHT_RED,
                                format!("Retrazioni ({count})"),
                            );
                        }
                    }
                    for (role, name, color) in LEGEND {
                        if !matches!(
                            role,
                            Role::Travel | Role::Wipe | Role::SeamEntry | Role::SeamExit
                        ) || self.show_travel
                        {
                            u.colored_label(color, name);
                        }
                    }
                });
            }
            if self.paint.open && !self.preview && self.session.mesh().is_some() {
                match self.paint.show(u, &mut self.session) {
                    Ok(Some(message)) => self.status = Some((message, false)),
                    Ok(None) => (),
                    Err(e) => self.status = Some((e, true)),
                }
            } else {
                self.viewport(u);
            }
        });
    }
}
impl Studio {
    fn viewport(&self, u: &mut ui::Ui) {
        let rect = u.available_rect_before_wrap();
        let p = u.painter_at(rect);
        p.rect_filled(rect, 4., ui::Color32::from_rgb(17, 23, 32));
        let s = self.session.settings();
        let bed = self.session.bed();
        let bounds = bed.bounds(s.volume);
        let origin = bounds.center();
        let span = if self.preview {
            bounds.width()
        } else {
            bounds.width() + 0.44 * bounds.height()
        };
        let scale = (rect.width() / span as f32).min(rect.height() / bounds.height() as f32)
            * 0.88
            * self.zoom;
        let center = rect.center();
        let project = |x: f64, y: f64, z: f64| {
            let [px, py] =
                orca_rust_desktop::plate::project([x - origin.x, y - origin.y, z], self.preview);
            center + ui::vec2(px as f32, py as f32) * scale
        };
        let edge = bed.outline(s.volume);
        self.plate.paint(&p, &edge, self.preview, scale, project);
        let grid = ui::Stroke::new(1., ui::Color32::from_rgb(45, 58, 74));
        let draw = |line: Vec<ui::Pos2>, stroke| {
            p.add(ui::Shape::line(line, stroke));
        };
        for row in bed.grid(s.volume) {
            draw(row.0.iter().map(|c| project(c.x, c.y, 0.)).collect(), grid);
        }
        let copies = heads::overlay(&p, bed.head_plan(), project);
        for (area, color) in std::iter::once((&edge, ui::Color32::from_rgb(86, 112, 134)))
            .chain(
                bed.extruder_area()
                    .map(|poly| (poly, ui::Color32::LIGHT_GREEN)),
            )
            .chain(
                bed.exclusion()
                    .into_iter()
                    .flatten()
                    .map(|poly| (poly, ui::Color32::LIGHT_RED)),
            )
            .chain(
                bed.wrapping_area()
                    .filter(|_| self.session.wrapping_active())
                    .map(|poly| (poly, ui::Color32::LIGHT_BLUE)),
            )
        {
            for ring in std::iter::once(area.exterior()).chain(area.interiors()) {
                draw(
                    ring.0.iter().map(|c| project(c.x, c.y, 0.)).collect(),
                    ui::Stroke::new(1.6, color),
                );
            }
        }
        for obstacle in bed.collisions() {
            let ring = obstacle.footprint.exterior();
            if self.preview {
                if let Some(layer) = self
                    .session
                    .job()
                    .and_then(|job| job.layers().get(self.layer))
                    && obstacle.active(layer.z - layer.thickness, layer.z)
                {
                    draw(
                        ring.0.iter().map(|q| project(q.x, q.y, 0.)).collect(),
                        ui::Stroke::new(2., COLLISION),
                    );
                }
            } else {
                for z in [obstacle.bottom, obstacle.top] {
                    draw(
                        ring.0.iter().map(|q| project(q.x, q.y, z)).collect(),
                        ui::Stroke::new(1.6, COLLISION),
                    );
                }
                for q in ring.0.iter().skip(1) {
                    p.line_segment(
                        [
                            project(q.x, q.y, obstacle.bottom),
                            project(q.x, q.y, obstacle.top),
                        ],
                        ui::Stroke::new(1., COLLISION.gamma_multiply(0.65)),
                    );
                }
            }
        }
        if self.preview
            && let Some(job) = self.session.job()
        {
            if let Some(tower) = job.tower_preview() {
                let color = ui::Color32::from_rgb(207, 155, 255);
                let rim = if tower.conflicts.is_empty() {
                    color
                } else {
                    ui::Color32::LIGHT_RED
                };
                for (polygon, stroke) in [
                    (&tower.outline, ui::Stroke::new(1.7, color)),
                    (&tower.footprint, ui::Stroke::new(1., rim)),
                ] {
                    draw(
                        polygon
                            .exterior()
                            .0
                            .iter()
                            .map(|q| project(q.x, q.y, 0.))
                            .collect(),
                        stroke,
                    );
                }
            }

            for m in &job.layers()[self.layer].moves {
                if m.extrude || self.show_travel {
                    let stroke = if m.extrude {
                        ui::Stroke::new(
                            (m.width as f32 * scale).max(1.0),
                            LEGEND.iter().find(|item| item.0 == m.role).unwrap().2,
                        )
                    } else if m.role != Role::Travel {
                        ui::Stroke::new(2., LEGEND.iter().find(|item| item.0 == m.role).unwrap().2)
                    } else {
                        ui::Stroke::new(1., ui::Color32::GRAY)
                    };
                    if m.extrude {
                        for copy in &copies {
                            let [a, b] = [m.from, m.to].map(|xy| {
                                let [x, y] = copy.project(xy);
                                project(x, y, 0.)
                            });
                            p.line_segment(
                                [a, b],
                                ui::Stroke::new(stroke.width, stroke.color.gamma_multiply(0.65)),
                            );
                        }
                    }
                    p.line_segment(
                        [
                            project(m.from[0], m.from[1], 0.),
                            project(m.to[0], m.to[1], 0.),
                        ],
                        stroke,
                    );
                }
            }
            for span in job.painted(self.layer) {
                let m = &job.layers()[self.layer].moves[span.movement];
                let stroke = ui::Stroke::new(
                    (m.width as f32 * scale).max(1.0),
                    paint::filament_color(span.filament),
                );
                let points = span.range.map(|t| {
                    [
                        m.from[0] + (m.to[0] - m.from[0]) * t,
                        m.from[1] + (m.to[1] - m.from[1]) * t,
                    ]
                });
                for copy in &copies {
                    p.line_segment(
                        points.map(|xy| {
                            let [x, y] = copy.project(xy);
                            project(x, y, 0.)
                        }),
                        ui::Stroke::new(stroke.width, stroke.color.gamma_multiply(0.65)),
                    );
                }
                p.line_segment(points.map(|[x, y]| project(x, y, 0.)), stroke);
            }
            if self.show_travel {
                let layer = &job.layers()[self.layer];
                for pull in &layer.retractions {
                    let [x, y] = layer.moves[pull.before].from;
                    if let orca_rust_core::travel::Lift::Spiral {
                        center: [cx, cy], ..
                    } = pull.lift
                    {
                        let [x, y] = layer.moves[pull.before..]
                            .iter()
                            .find(|m| m.role != Role::Wipe)
                            .unwrap()
                            .from;
                        p.circle_stroke(
                            project(cx, cy, 0.),
                            (cx - x).hypot(cy - y) as f32 * scale,
                            ui::Stroke::new(1., ui::Color32::GRAY),
                        );
                    }
                    p.circle_stroke(
                        project(x, y, 0.),
                        5.,
                        ui::Stroke::new(2., ui::Color32::LIGHT_RED),
                    );
                }
            }
            if self.show_probes
                && let Some(mesh) = job.bed_mesh()
            {
                probing::draw(&p, mesh, project);
            }
            if self.show_seams {
                for m in job.layers()[self.layer].moves.iter().filter(|m| m.seam) {
                    p.circle(
                        project(m.from[0], m.from[1], 0.),
                        3.,
                        if m.scarf.is_some() {
                            ui::Color32::YELLOW
                        } else {
                            ui::Color32::WHITE
                        },
                        ui::Stroke::new(1., ui::Color32::BLACK),
                    );
                }
            }
        } else if let Some(m) = self.session.mesh() {
            let [sx, sy, sz] = self.session.material().scale();
            let transform = |[x, y, z]: [f64; 3]| {
                project(
                    x * sx + s.position[0],
                    y * sy + s.position[1],
                    (z - m.base()) * sz,
                )
            };
            for &t in m
                .triangles()
                .iter()
                .step_by(m.face_count().div_ceil(20_000).max(1))
            {
                for i in 0..3 {
                    p.line_segment(
                        [transform(t[i]), transform(t[(i + 1) % 3])],
                        ui::Stroke::new(1., ACCENT),
                    );
                }
            }
            for copy in copies {
                for &t in m
                    .triangles()
                    .iter()
                    .step_by(m.face_count().div_ceil(4_000).max(1))
                {
                    let points = t.map(|[x, y, z]| {
                        let [a, b] = copy.project([x * sx + s.position[0], y * sy + s.position[1]]);
                        project(a, b, (z - m.base()) * sz)
                    });
                    p.add(ui::Shape::closed_line(
                        points.to_vec(),
                        ui::Stroke::new(1., ACCENT.gamma_multiply(0.58)),
                    ));
                }
            }
            let mask_faces = volume_meshes(m)
                .map(|(_, faces)| faces.len())
                .sum::<usize>();
            let stride = mask_faces.div_ceil(10_000).max(1);
            for (i, (kind, faces)) in volume_meshes(m).enumerate() {
                let selected = i == self.volume_editor.selected();
                let stroke = ui::Stroke::new(if selected { 1.8 } else { 1. }, volume_color(kind));
                for face in faces.iter().step_by(stride) {
                    p.add(ui::Shape::closed_line(face.map(transform).to_vec(), stroke));
                }
                if selected {
                    p.text(
                        transform(faces[0][0]),
                        ui::Align2::LEFT_BOTTOM,
                        format!("Volume {}", i + 1),
                        ui::FontId::proportional(14.),
                        volume_color(kind),
                    );
                }
            }
            for (i, (spec, corners)) in m.seam_boxes().enumerate() {
                let points = corners.map(transform);
                for (j, &from) in points.iter().enumerate() {
                    for mask in [1, 2, 4] {
                        if j & mask == 0 {
                            p.line_segment(
                                [from, points[j | mask]],
                                ui::Stroke::new(1.5, seams::color(spec.target)),
                            );
                        }
                    }
                }
                p.text(
                    points[7],
                    ui::Align2::LEFT_BOTTOM,
                    format!("#{}", i + 1),
                    ui::FontId::proportional(14.),
                    seams::color(spec.target),
                );
            }
        } else {
            p.text(
                center,
                ui::Align2::CENTER_CENTER,
                "Trascina un file STL o 3MF sul piatto",
                ui::FontId::proportional(17.),
                ACCENT,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) mod support {
        include!("../../tests/support/mod.rs");
    }

    #[test]
    fn prepare_shows_both_support_masks_on_the_rotated_mesh() {
        use orca_rust_core::mesh::Pose;
        let mut mesh = support::stock(2., false);
        let faces = support::stock(1., false).triangles().to_vec();
        let other = faces
            .iter()
            .map(|t| t.map(|[x, y, z]| [x + 5., y, z]))
            .collect();
        mesh.set_support_volumes(vec![
            (SupportVolumeKind::Enforcer, faces),
            (SupportVolumeKind::Blocker, other),
        ])
        .unwrap();
        let pose = Pose {
            instance_z: 90.,
            ..Default::default()
        };
        let mut studio = Studio::new();
        studio
            .session
            .import(&mesh.to_3mf(pose, [45., 45.]).unwrap())
            .unwrap();
        let ctx = ui::Context::default();
        let data = ui::RawInput {
            screen_rect: Some(ui::Rect::from_min_size(
                ui::Pos2::ZERO,
                ui::vec2(1130., 735.),
            )),
            ..Default::default()
        };
        let output = ctx.run(data, |c| studio.render(c));
        for kind in [SupportVolumeKind::Enforcer, SupportVolumeKind::Blocker] {
            let count = output
                .shapes
                .iter()
                .filter(|s| {
                    let ui::Shape::Path(path) = &s.shape else {
                        return false;
                    };
                    path.closed
                        && path.points.len() == 3
                        && path.stroke.color == ui::epaint::ColorMode::Solid(support_color(kind))
                })
                .count();
            assert_eq!(count, 12);
        }
    }

    #[test]
    fn egui_builds_prepare_and_each_preview_layer_without_a_display() {
        let ctx = ui::Context::default();
        let data = || ui::RawInput {
            screen_rect: Some(ui::Rect::from_min_size(
                ui::Pos2::ZERO,
                ui::vec2(1130., 735.),
            )),
            ..Default::default()
        };
        let mut studio = Studio::new();
        let output = ctx.run(data(), |c| studio.render(c));
        assert!(studio.session.job().is_none());
        assert!(
            !ctx.tessellate(output.shapes, output.pixels_per_point)
                .is_empty()
        );
        let mesh = support::stock(2., true);
        let mut stl = vec![0; 80];
        stl.extend((mesh.face_count() as u32).to_le_bytes());
        for tri in mesh.triangles() {
            stl.extend([0; 12]);
            for x in tri.iter().flatten() {
                stl.extend((*x as f32).to_le_bytes());
            }
            stl.extend([0; 2]);
        }
        studio.session.import(&stl).unwrap();
        let profile =
            orca_rust_core::profile::Profile::from_json(include_str!("../../examples/scarf.json"))
                .unwrap();
        studio.session.apply_profile(&profile).unwrap();
        studio.show_seams = true;
        studio.session.set_probing(orca_rust_core::bed::Probing {
            enabled: true,
            ..Default::default()
        });
        studio.session.prepare().unwrap();
        studio.preview = true;
        for i in [0, 9] {
            studio.editor.open = i == 9;
            studio.layer = i;
            let output = ctx.run(data(), |c| studio.render(c));
            assert!(
                !ctx.tessellate(output.shapes, output.pixels_per_point)
                    .is_empty()
            );
        }
    }
}
