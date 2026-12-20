//! Stage a single volume edit without copying the model on each UI frame.
mod geometry;
use VolumeRole::{Infill, Negative, Support};
use eframe::egui as ui;
use geometry::{Shape, bounds, transform};
use orca_rust_core::mesh::{
    InfillVolume, LayerRange, Mesh, Point, SupportVolumeKind as Kind, Triangle,
};
use orca_rust_desktop::VolumeEdit;
use orca_rust_desktop::{Session, VolumeRole, volume_meshes};
use std::collections::BTreeMap;

const SHAPES: [(Shape, &str); 7] = [
    (Shape::Box, "Cubo"),
    (Shape::Slab, "Lastra"),
    (Shape::Cylinder, "Cilindro"),
    (Shape::Disc, "Disco"),
    (Shape::Cone, "Cono"),
    (Shape::Sphere, "Sfera"),
    (Shape::Torus, "Toro"),
];

enum Action {
    Import(Vec<Triangle>),
    Add(Shape),
    Edit(usize),
    Copy(usize),
    Remove(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Group {
    Fill,
    Walls,
    Ironing,
    Bridges,
    Seams,
    Texture,
    Contour,
    Materials,
}

impl Group {
    fn for_key(key: &str) -> Self {
        if LayerRange::MATERIAL_OPTIONS.contains(&key) || LayerRange::PAINT_OPTIONS.contains(&key) {
            Self::Materials
        } else if key.starts_with("zaa_") {
            Self::Contour
        } else if InfillVolume::bridge_key(key) {
            Self::Bridges
        } else if key.starts_with("ironing_") || key.starts_with("filament_ironing_") {
            Self::Ironing
        } else if key.starts_with("seam_")
            || key.starts_with("scarf_")
            || key.starts_with("wipe_")
            || key == "role_based_wipe_speed"
        {
            Self::Seams
        } else if key.starts_with("fuzzy_skin") {
            Self::Texture
        } else if InfillVolume::wall_key(key)
            || orca_rust_core::mesh::LayerRange::HOLE_OPTIONS.contains(&key)
        {
            Self::Walls
        } else {
            Self::Fill
        }
    }
}

struct Draft {
    action: Action,
    kind: VolumeRole,
    options: BTreeMap<String, String>,
    group: Group,
    center: Point,
    size: Point,
    angles: Point,
}

impl Draft {
    fn new(mesh: &Mesh, action: Action) -> Self {
        let (kind, center, size) = match action {
            Action::Import(ref faces) => {
                let (center, size) = bounds(faces);
                (Support(Kind::Enforcer), center, size)
            }
            Action::Add(shape) => {
                let (mut center, [x, y, z]) = bounds(mesh.triangles());
                let side = (x.min(y) * 0.5).clamp(0.1, 20.);
                let size = match shape {
                    Shape::Slab => {
                        center[2] -= z * 0.25;
                        [1.5 * x, 1.5 * y, 0.5 * z]
                    }
                    Shape::Disc => [side, 0.2, side],
                    Shape::Torus => [side * 0.75, side * 0.25, side],
                    _ => [side; 3],
                };
                (Support(Kind::Enforcer), center, size)
            }
            Action::Edit(i) | Action::Copy(i) | Action::Remove(i) => {
                let (kind, faces) = volume_meshes(mesh).nth(i).unwrap();
                let (center, size) = bounds(faces);
                (kind, center, size)
            }
        };
        let options = match action {
            Action::Edit(i) | Action::Copy(i) if kind == Infill => mesh.infill_volumes()
                [i - mesh.support_volumes().len() - mesh.negative_volumes().len()]
            .options
            .clone(),
            _ => BTreeMap::new(),
        };
        Self {
            group: [
                Group::Walls,
                Group::Bridges,
                Group::Ironing,
                Group::Seams,
                Group::Texture,
                Group::Contour,
                Group::Materials,
            ]
            .into_iter()
            .find(|&group| options.keys().any(|key| Group::for_key(key) == group))
            .unwrap_or(Group::Fill),
            options,
            action,
            kind,
            center,
            size,
            angles: [0.; 3],
        }
    }

    fn dimensions(&self) -> &'static [&'static str] {
        match self.action {
            Action::Add(shape) => shape.dimensions(),
            _ => &["X", "Y", "Z"],
        }
    }

    fn apply(&self, session: &mut Session) -> Result<usize, String> {
        let mesh = session.source_mesh().ok_or("Apri prima un modello.")?;
        let mut local = mesh.infill_volumes().iter();
        let mut volumes: Vec<_> = volume_meshes(mesh)
            .map(|(role, faces)| VolumeEdit {
                role,
                faces: faces.to_vec(),
                options: if role == Infill {
                    local.next().unwrap().options.clone()
                } else {
                    BTreeMap::new()
                },
            })
            .collect();
        if let Action::Remove(i) = self.action {
            volumes.remove(i);
            let next = i.min(volumes.len().saturating_sub(1));
            session.set_volume_meshes(volumes)?;
            return Ok(next);
        }
        if !self.size[..self.dimensions().len()]
            .iter()
            .all(|v| v.is_finite() && *v > 0.)
            || !self
                .center
                .iter()
                .chain(&self.angles)
                .all(|v| v.is_finite())
        {
            return Err("Indica dimensioni positive e coordinate e angoli validi.".into());
        }
        let mut faces = match self.action {
            Action::Add(shape) => shape.triangles(self.size)?,
            Action::Edit(i) => std::mem::take(&mut volumes[i].faces),
            Action::Copy(i) => volumes[i].faces.clone(),
            Action::Import(ref source) => source.clone(),
            Action::Remove(_) => unreachable!(),
        };
        let (pivot, scale) = if matches!(self.action, Action::Add(_)) {
            ([0.; 3], [1.; 3])
        } else {
            let (pivot, size) = bounds(&faces);
            (pivot, std::array::from_fn(|j| self.size[j] / size[j]))
        };
        transform(&mut faces, pivot, scale, self.angles, self.center);
        let edit = VolumeEdit {
            role: self.kind,
            faces,
            options: self.options.clone(),
        };
        let index = if let Action::Edit(i) = self.action {
            volumes[i] = edit;
            i
        } else {
            volumes.push(edit);
            volumes.len() - 1
        };
        // Stable grouping matches volume_meshes after a change of role.
        let group = |role| match role {
            Support(_) => 0,
            Negative => 1,
            Infill => 2,
        };
        let selected = volumes
            .iter()
            .enumerate()
            .filter(|(i, v)| (group(v.role), *i) < (group(self.kind), index))
            .count();
        session.set_volume_meshes(volumes)?;
        Ok(selected)
    }

    fn fields(&mut self, u: &mut ui::Ui, session: &Session) {
        match self.action {
            Action::Remove(i) => {
                u.label(format!("Rimuovere il volume {}?", i + 1));
                return;
            }
            Action::Import(_) => u.strong("Volume da STL"),
            Action::Copy(i) => u.strong(format!("Copia del volume {}", i + 1)),
            Action::Edit(i) => u.strong(format!("Modifica volume {}", i + 1)),
            Action::Add(shape) => u.strong(SHAPES.iter().find(|p| p.0 == shape).unwrap().1),
        };
        u.horizontal_wrapped(|u| {
            u.selectable_value(&mut self.kind, Support(Kind::Enforcer), "Forza");
            u.selectable_value(&mut self.kind, Support(Kind::Blocker), "Escludi");
            u.selectable_value(&mut self.kind, Negative, "Sottrai");
            for (group, label) in [
                (Group::Fill, "Riempimento"),
                (Group::Walls, "Pareti"),
                (Group::Ironing, "Stiratura"),
                (Group::Bridges, "Ponti"),
                (Group::Seams, "Giunzioni"),
                (Group::Texture, "Rugosità"),
                (Group::Contour, "Profilo Z"),
                (Group::Materials, "Materiali"),
            ] {
                if u.selectable_label(self.kind == Infill && self.group == group, label)
                    .clicked()
                {
                    self.kind = Infill;
                    self.group = group;
                    if self.options.is_empty() {
                        let (key, value) = match group {
                            Group::Walls => ("wall_loops", session.process().walls.to_string()),
                            Group::Fill => ("sparse_infill_density", "50%".into()),
                            Group::Ironing => ("ironing_type", "top".into()),
                            Group::Materials => ("outer_wall_filament_id", "0".into()),
                            Group::Contour => ("zaa_enabled", "1".into()),
                            Group::Texture => ("fuzzy_skin", "external".into()),
                            Group::Seams => ("seam_slope_type", "external".into()),
                            Group::Bridges => (
                                "bridge_speed",
                                super::heights::initial_option(session, "bridge_speed"),
                            ),
                        };
                        self.options.insert(key.into(), value);
                    }
                }
            }
        });
        if self.kind == Infill {
            let count = |group| {
                self.options
                    .keys()
                    .filter(|k| Group::for_key(k) == group)
                    .count()
            };
            u.small(format!(
                "Pareti {} · Riempimento {} · Stiratura {} · Ponti {} · Giunzioni {} · Rugosità {} · Profilo Z {} · Materiali {}",
                count(Group::Walls),
                count(Group::Fill),
                count(Group::Ironing),
                count(Group::Bridges),
                count(Group::Seams),
                count(Group::Texture),
                count(Group::Contour),
                count(Group::Materials)
            ));
            if self.group == Group::Materials {
                u.small("Scegli un filamento del piano materiali da 1 in poi. Zero eredita la scelta precedente. Materiali diversi sulle pareti separano i perimetri. Il G-code simulato resta a utensile singolo.");
            } else if self.group == Group::Walls {
                u.small("Flusso e soglia dei piccoli perimetri da soli non separano le pareti.");
            } else if self.group == Group::Texture {
                u.small("Usa external per i contorni, hole per i fori e allwalls anche per le pareti interne. Con none restano ruvide solo le facce dipinte. disabled_fuzzy rende liscia la zona.");
            } else if self.group == Group::Seams {
                u.small("La sciarpa inizia dal secondo strato. External esclude i fori. Lo spazio di chiusura da solo mantiene il perimetro condiviso.");
            } else if self.group == Group::Bridges {
                u.small("La velocità dei ponti è il riferimento per i ponti interni e le pareti sospese. Le percentuali degli sbalzi si riferiscono alla velocità della parete.");
            } else if self.group == Group::Ironing {
                u.small("Il filamento ha la precedenza. Scrivi nil per ripristinare il valore del processo in questo volume.");
            }
            ui::ScrollArea::vertical()
                .id_salt(("local-options", self.group))
                .max_height(155.)
                .show(u, |u| {
                    for &key in InfillVolume::OPTIONS {
                        if self.group != Group::for_key(key) {
                            continue;
                        }
                        if let Some(title) = match key {
                            "fuzzy_skin" => Some("Superficie ruvida"),
                            "fuzzy_skin_scale" => Some("Rumore"),
                            "fuzzy_skin_ripples_per_layer" => Some("Onde"),
                            "wipe_before_external_loop" => Some("Pulizia ugello"),
                            "seam_gap" => Some("Chiusura del perimetro"),
                            "seam_slope_type" => Some("Giunzione a sciarpa"),
                            "bridge_speed" => Some("Ponti"),
                            "internal_bridge_speed" => Some("Ponti interni"),
                            "detect_overhang_wall" => Some("Pareti in sbalzo"),
                            "ironing_type" => Some("Stiratura locale"),
                            "filament_ironing_speed" => Some("Stiratura del filamento"),
                            "small_support_perimeter_speed" => Some("Perimetri piccoli dei supporti"),
                            "outer_wall_flow_ratio" => Some("Flusso e interstizi"),
                            "infill_wall_overlap" => Some("Sovrapposizione e sbalzi"),
                            "hole_to_polyhole" => Some("Fori poligonali"),
                            "wall_loops" => Some("Perimetri"),
                            "outer_wall_speed" => Some("Velocità delle pareti"),
                            "print_flow_ratio" => Some("Flusso del volume"),
                            "align_infill_direction_to_model" => Some("Orientamento"),
                            "zaa_enabled" => Some("Profilo Z delle superfici"),
                            "sparse_infill_density" => Some("Riempimento rado"),
                            "adaptive_infill_mode" => Some("Densità adattiva"),
                            "lightning_overhang_angle" => Some("Lightning"),
                            "sparse_infill_smooth_factor" => Some("Finitura del riempimento"),
                            "skin_infill_depth" => Some("Locked Zag"),
                            "top_color_penetration_layers" => Some("Profondità del colore"),
                            "outer_wall_filament_id" => Some("Filamenti"),
                            "top_shell_layers" => Some("Gusci e superfici"),
                            "internal_solid_infill_speed" => Some("Solido interno"),
                            "solid_infill_direction" => Some("Direzione dei solidi"),
                            "top_surface_speed" => Some("Superficie superiore"),
                            "bottom_solid_infill_flow_ratio" => Some("Superficie inferiore"),
                            _ => None,
                        } {
                            u.strong(title);
                            if key == "zaa_enabled" {
                                u.small("La quota minima di sezione vale per tutto il pezzo dopo il primo strato. Le pareti condivise seguono la zona più densa. A parità di densità prevale la prima zona.");
                            }
                            if key == "bridge_speed" {
                                u.small("Per i fori lamati, copri lo strato sopra la cavità. Lo strato sacrificale chiude il foro con una membrana da rimuovere.");
                            }
                            if key == "detect_overhang_wall" {
                                u.small("I perimetri extra richiedono il rilevamento degli sbalzi e almeno una parete.");
                            }
                            if key == "hole_to_polyhole" {
                                u.small("Includi tutto il bordo del foro nello stesso volume. Lascia spazio per i vertici del poligono.");
                            }
                            if key == "top_color_penetration_layers" {
                                u.small(super::heights::PAINT_HELP);
                            }
                            if key == "top_shell_layers" {
                                u.small("Uno spessore minimo può aggiungere strati. Con zero strati il guscio corrispondente resta disattivato.");
                            }
                            if key == "lightning_overhang_angle" {
                                u.small("Lightning usa gli angoli della prima regione per generare i rami di tutto il pezzo. Ogni volume ritaglia i rami nella propria area.");
                            }
                            if key == "small_support_perimeter_speed" {
                                u.small("Una velocità diversa separa le pareti del volume. I supporti generati per tutto il pezzo usano il profilo generale.");
                            }
                            if key == "wipe_before_external_loop" {
                                u.small("Per la pulizia in retrazione attiva wipe nel profilo. Per usare una velocità personalizzata disattiva Usa la velocità di stampa.");
                            }
                        }
                        u.push_id(key, |u| {
                            let mut active = self.options.contains_key(key);
                            let label = match key {
                                "fuzzy_skin" => "Pareti da trattare",
                                "fuzzy_skin_mode" => "Modalità di rugosità",
                                "fuzzy_skin_noise_type" => "Tipo di rumore",
                                "fuzzy_skin_first_layer" => "Includi il primo strato",
                                "fuzzy_skin_thickness" => "Spessore della trama",
                                "fuzzy_skin_point_distance" => "Distanza tra i punti",
                                "fuzzy_skin_scale" => "Scala",
                                "fuzzy_skin_octaves" => "Ottave",
                                "fuzzy_skin_persistence" => "Persistenza",
                                "fuzzy_skin_ripples_per_layer" => "Onde per strato",
                                "fuzzy_skin_ripple_offset" => "Sfasamento",
                                "fuzzy_skin_layers_between_ripple_offset" => {
                                    "Intervallo di sfasamento"
                                }
                                "wipe_before_external_loop" => "Avvicinati alla giunzione dall’interno",
                                "wipe_on_loops" => "Rientra alla fine del perimetro",
                                "wipe_inward" => "Pulisci verso le pareti interne",
                                "wipe_inward_distance" => "Distanza verso l’interno",
                                "role_based_wipe_speed" => "Usa la velocità di stampa",
                                "wipe_speed" => "Velocità di pulizia",
                                "seam_gap" => "Spazio di chiusura",
                                "seam_slope_type" => "Tipo di sciarpa",
                                "seam_slope_inner_walls" => "Includi pareti interne",
                                "seam_slope_start_height" => "Altezza iniziale",
                                "seam_slope_min_length" => "Lunghezza della rampa",
                                "seam_slope_entire_loop" => "Intero perimetro",
                                "seam_slope_steps" => "Passi della rampa",
                                "seam_slope_conditional" => "Sciarpa condizionale",
                                "scarf_angle_threshold" => "Soglia angolare",
                                "scarf_overhang_threshold" => "Soglia di sbalzo",
                                "scarf_joint_speed" => "Velocità della sciarpa",
                                "scarf_joint_flow_ratio" => "Flusso della sciarpa",
                                "bridge_speed" => "Velocità dei ponti",
                                "bridge_angle" => "Angolo dei ponti",
                                "bridge_flow" => "Flusso dei ponti",
                                "bridge_density" => "Densità dei ponti",
                                "bridge_line_width" => "Larghezza della linea",
                                "relative_bridge_angle" => "Angolo relativo",
                                "internal_bridge_speed" => "Velocità interna",
                                "internal_bridge_angle" => "Angolo interno",
                                "internal_bridge_flow" => "Flusso interno",
                                "counterbore_hole_bridging" => "Ponti sui fori lamati",
                                "make_overhang_printable" => "Correggi la geometria degli sbalzi",
                                "extra_perimeters_on_overhangs" => "Perimetri extra sugli sbalzi",
                                "detect_overhang_wall" => "Rileva pareti in sbalzo",
                                "slowdown_for_curled_perimeters" => "Rallenta sui bordi sollevati",
                                "small_support_perimeter_speed" => "Velocità perimetri supporti",
                                "small_support_perimeter_threshold" => "Soglia perimetri supporti",
                                "filament_ironing_speed" => "Velocità del filamento",
                                "filament_ironing_flow" => "Flusso del filamento",
                                "filament_ironing_spacing" => "Passo del filamento",
                                "filament_ironing_inset" => "Rientro del filamento",
                                "enable_overhang_speed" => "Rallenta sugli sbalzi",
                                "overhang_flow_ratio" => "Flusso in sbalzo",
                                "overhang_1_4_speed" => "Velocità 10–25%",
                                "overhang_2_4_speed" => "Velocità 25–50%",
                                "overhang_3_4_speed" => "Velocità 50–75%",
                                "overhang_4_4_speed" => "Velocità 75–100%",
                                "ironing_type" => "Superfici da stirare",
                                "ironing_pattern" => "Trama di stiratura",
                                "ironing_speed" => "Velocità di stiratura",
                                "ironing_flow" => "Flusso di stiratura",
                                "ironing_spacing" => "Passo delle linee",
                                "ironing_inset" => "Rientro dal bordo",
                                "ironing_angle" => "Angolo di stiratura",
                                "ironing_angle_fixed" => "Angolo fisso",
                                "outer_wall_flow_ratio" => "Flusso esterno",
                                "inner_wall_flow_ratio" => "Flusso interno",
                                "gap_fill_flow_ratio" => "Flusso degli interstizi",
                                "filter_out_gap_fill" => "Lunghezza minima interstizi",
                                "infill_wall_overlap" => "Riempimento sulle pareti",
                                "top_bottom_infill_wall_overlap" => "Facce sulle pareti",
                                "min_width_top_surface" => "Larghezza minima in cima",
                                "overhang_reverse" => "Inverti verso sugli sbalzi",
                                "overhang_reverse_internal_only" => {
                                    "Inverti solo le pareti interne"
                                }
                                "overhang_reverse_threshold" => "Soglia di inversione",
                                "hole_to_polyhole"=>"Converti i fori circolari in poligoni",
                                "hole_to_polyhole_threshold"=>"Tolleranza",
                                "hole_to_polyhole_max_edges"=>"Lati massimi",
                                "hole_to_polyhole_twisted"=>"Ruota a ogni strato",
                                "wall_loops" => "Numero di pareti",
                                "wall_sequence" => "Ordine",
                                "wall_direction" => "Verso",
                                "outer_wall_line_width" => "Larghezza esterna",
                                "inner_wall_line_width" => "Larghezza interna",
                                "alternate_extra_wall" => "Parete extra a strati alterni",
                                "only_one_wall_first_layer" => "Una parete sul primo strato",
                                "only_one_wall_top" => "Una parete sulle superfici superiori",
                                "precise_outer_wall" => "Parete esterna precisa",
                                "detect_thin_wall" => "Recupero pareti sottili",
                                "unsupported_wall_last" => "Pareti senza appoggio per ultime",
                                "is_infill_first" => "Riempimento prima delle pareti",
                                "outer_wall_speed" => "Parete esterna",
                                "inner_wall_speed" => "Pareti interne",
                                "gap_infill_speed" => "Interstizi",
                                "small_perimeter_speed" => "Perimetri piccoli",
                                "small_perimeter_threshold" => "Soglia perimetri piccoli",
                                "print_flow_ratio" => "Flusso di stampa",
                                "first_layer_flow_ratio" => "Flusso del primo strato",
                                "small_area_infill_flow_compensation" => "Compensa tratti brevi",
                                "sparse_infill_density" => "Densità",
                                "sparse_infill_pattern" => "Trama",
                                "top_shell_layers" => "Strati superiori",
                                "bottom_shell_layers" => "Strati inferiori",
                                "top_shell_thickness" => "Spessore minimo superiore",
                                "bottom_shell_thickness" => "Spessore minimo inferiore",
                                "ensure_vertical_shell_thickness" => "Rinforzo delle pareti inclinate",
                                "top_surface_expansion" => "Espansione della superficie superiore",
                                "top_surface_expansion_direction" => "Direzione di espansione",
                                "top_surface_expansion_margin" => "Margine di espansione",
                                "minimum_sparse_infill_area" => "Area minima per il riempimento rado",
                                "extra_solid_infills" => "Strati pieni aggiuntivi",
                                "infill_combination" => "Combina il riempimento di più strati",
                                "infill_combination_max_layer_height" => "Altezza massima combinata",
                                "top_color_penetration_layers" => "Colore dalla superficie superiore",
                                "bottom_color_penetration_layers" => "Colore dalla superficie inferiore",
                                "outer_wall_filament_id" => "Filamento parete esterna",
                                "inner_wall_filament_id" => "Filamento pareti interne",
                                "sparse_infill_filament_id" => "Filamento riempimento rado",
                                "internal_solid_filament_id" => "Filamento pieno interno e ponti",
                                "top_surface_filament_id" => "Filamento superficie superiore e stiratura",
                                "bottom_surface_filament_id" => "Filamento superficie inferiore",
                                "zaa_enabled" => "Segui il profilo Z",
                                "zaa_min_z" => "Quota minima (mm)",
                                "zaa_minimize_perimeter_height" => "Angolo di riduzione delle pareti (°)",
                                "zaa_dont_alternate_fill_direction" => "Mantieni la direzione di riempimento",
                                "separated_infills" => "Origine distinta per corpo",
                                "adaptive_infill_mode" => "Modalità",
                                "adaptive_infill_gradient" => "Gradiente",
                                "adaptive_infill_interior_density" => "Densità interna",
                                "lightning_overhang_angle" => "Angolo di sbalzo",
                                "lightning_prune_angle" => "Angolo di potatura",
                                "lightning_straightening_angle" => "Angolo di raddrizzamento",
                                "align_infill_direction_to_model" => "Segui la rotazione del pezzo",
                                "center_of_surface_pattern" => "Centro del motivo",
                                "sparse_infill_rotate_template" => "Sequenza del riempimento rado",
                                "solid_infill_rotate_template" => "Sequenza dei solidi",
                                "infill_direction" => "Direzione",
                                "infill_anchor" => "Ancoraggio",
                                "infill_anchor_max" => "Ancoraggio massimo",
                                "fill_multiline" => "Linee parallele",
                                "gyroid_optimized" => "Giroide ottimizzato",
                                "symmetric_infill_y_axis" => "Simmetria sull’asse Y",
                                "infill_shift_step" => "Spostamento per strato",
                                "lateral_lattice_angle_1" => "Primo angolo del reticolo",
                                "lateral_lattice_angle_2" => "Secondo angolo del reticolo",
                                "infill_overhang_angle" => "Angolo di sbalzo",
                                "sparse_infill_smooth_factor" => "Arrotondamento",
                                "infill_complete_top" => "Chiudi celle 3D",
                                "skin_infill_depth" => "Spessore fascia esterna",
                                "infill_lock_depth" => "Sovrapposizione del nucleo",
                                "skin_infill_density" => "Densità fascia",
                                "skeleton_infill_density" => "Densità nucleo",
                                "skin_infill_line_width" => "Larghezza linea fascia",
                                "skeleton_infill_line_width" => "Larghezza linea nucleo",
                                "sparse_infill_speed"
                                | "internal_solid_infill_speed"
                                | "top_surface_speed" => "Velocità",
                                "sparse_infill_flow_ratio"
                                | "internal_solid_infill_flow_ratio"
                                | "top_solid_infill_flow_ratio"
                                | "bottom_solid_infill_flow_ratio" => "Fattore di flusso",
                                "sparse_infill_line_width"
                                | "internal_solid_infill_line_width"
                                | "top_surface_line_width" => "Larghezza linea",
                                "internal_solid_infill_pattern"
                                | "top_surface_pattern"
                                | "bottom_surface_pattern" => "Trama",
                                "solid_infill_direction" => "Angolo di base",
                                "top_layer_direction" | "bottom_layer_direction" => "Direzione",
                                "top_surface_fill_order" | "bottom_surface_fill_order" => {
                                    "Ordine di riempimento"
                                }
                                "top_surface_density" | "bottom_surface_density" => "Densità",
                                _ => key,
                            };
                            if u.checkbox(&mut active, label).on_hover_text(key).changed() {
                                if active {
                                    let value = super::heights::initial_option(session, key);
                                    self.options.insert(key.into(), value);
                                } else {
                                    self.options.remove(key);
                                }
                            }
                            if let Some(value) = self.options.get_mut(key) {
                                match key {
                                    k if LayerRange::PAINT_OPTIONS.contains(&k) => super::heights::paint_depth(u, value),
                                    k if LayerRange::MATERIAL_OPTIONS.contains(&k) => super::heights::material_slot(u, value),
                                    "sparse_infill_pattern" => {
                                        ui::ComboBox::from_id_salt("pattern")
                                            .selected_text(value.as_str())
                                            .show_ui(u, |u| {
                                                for &(name, _) in
                                                    orca_rust_core::job::Infill::CHOICES
                                                {
                                                    if !matches!(
                                                        name,
                                                        "adaptivecubic"
                                                            | "supportcubic"
                                                    ) {
                                                        u.selectable_value(
                                                            value,
                                                            name.into(),
                                                            name,
                                                        );
                                                    }
                                                }
                                            });
                                    }
                                    "extra_solid_infills" => {
                                        u.add(ui::TextEdit::singleline(value)
                                            .hint_text("Es. 4,8#2,15")
                                            .char_limit(InfillVolume::value_limit(key)));
                                        u.small("4 ripete ogni quattro strati. 4,8#2,15 seleziona 4, 8, 9 e 15 dal primo strato del modello. Vuoto disattiva la sequenza ereditata.");
                                    }
                                    "sparse_infill_rotate_template" | "solid_infill_rotate_template" => {
                                        u.add(ui::TextEdit::singleline(value)
                                            .hint_text("Es. 0,45,90,135")
                                            .char_limit(InfillVolume::value_limit(key)));
                                        u.small("Lascia vuoto per disattivare la sequenza in questo volume.");
                                    }
                                    "adaptive_infill_mode" | "adaptive_infill_gradient" | "center_of_surface_pattern"
                                    | "ensure_vertical_shell_thickness"
                                    | "top_surface_expansion_direction"
                                    | "top_surface_pattern"
                                    | "bottom_surface_pattern"
                                    | "internal_solid_infill_pattern"
                                    | "top_surface_fill_order"
                                    | "ironing_type"
                                    | "ironing_pattern"
                                    | "counterbore_hole_bridging"
                                    | "wall_sequence"
                                    | "fuzzy_skin"
                                    | "fuzzy_skin_mode"
                                    | "fuzzy_skin_noise_type"
                                    | "seam_slope_type"
                                    | "wall_direction"
                                    | "bottom_surface_fill_order" => {
                                        ui::ComboBox::from_id_salt("choice")
                                            .selected_text(value.as_str())
                                            .show_ui(u, |u| {
                                                for name in
                                                    super::heights::option_choices(key).unwrap()
                                                {
                                                    u.selectable_value(value, name.into(), name);
                                                }
                                            });
                                    }
                                    "wipe_before_external_loop"
                                    | "wipe_on_loops"
                                    | "wipe_inward"
                                    | "role_based_wipe_speed"
                                    | "zaa_enabled" | "zaa_dont_alternate_fill_direction" | "separated_infills" | "align_infill_direction_to_model"
                                    | "hole_to_polyhole" | "hole_to_polyhole_twisted"
                                    | "infill_combination"
                                    | "gyroid_optimized"
                                    | "small_area_infill_flow_compensation"
                                    | "infill_complete_top"
                                    | "symmetric_infill_y_axis"
                                    | "only_one_wall_first_layer"
                                    | "only_one_wall_top"
                                    | "alternate_extra_wall"
                                    | "precise_outer_wall"
                                    | "detect_thin_wall"
                                    | "unsupported_wall_last"
                                    | "make_overhang_printable"
                                    | "extra_perimeters_on_overhangs"
                                    | "detect_overhang_wall"
                                    | "slowdown_for_curled_perimeters"
                                    | "enable_overhang_speed"
                                    | "fuzzy_skin_first_layer"
                                    | "seam_slope_inner_walls"
                                    | "seam_slope_conditional"
                                    | "seam_slope_entire_loop"
                                    | "relative_bridge_angle"
                                    | "ironing_angle_fixed"
                                    | "overhang_reverse"
                                    | "overhang_reverse_internal_only"
                                    | "is_infill_first" => {
                                        let mut on = matches!(value.as_str(), "1" | "true");
                                        if u.checkbox(&mut on, "Attivo").changed() {
                                            *value = u8::from(on).to_string();
                                        }
                                    }
                                    _ => {
                                        u.horizontal(|u| {
                                            u.add(
                                                ui::TextEdit::singleline(value)
                                                    .desired_width(68.)
                                                    .char_limit(64),
                                            );
                                            u.small(match key {
                                                "minimum_sparse_infill_area" => "mm²",
                                                "infill_combination_max_layer_height" => "mm o % dell’ugello (0 = automatico)",
                                                "top_shell_thickness" | "bottom_shell_thickness"
                                                | "top_surface_expansion" | "top_surface_expansion_margin" => "mm",
                                                "top_shell_layers" | "bottom_shell_layers" => "strati",
                                                "sparse_infill_density"
                                                | "top_surface_density"
                                                | "skin_infill_density"
                                                | "skeleton_infill_density"
                                                | "sparse_infill_smooth_factor" => "0–100%",
                                                "bottom_surface_density" => "10–100%",
                                                "top_layer_direction"
                                                | "bottom_layer_direction" => "° (−1 auto)",
                                                "hole_to_polyhole_threshold"=>"mm o % del raggio",
                                                "hole_to_polyhole_max_edges"=>"almeno 3",
                                                "wall_loops" => "1–10",
                                                "fuzzy_skin_thickness"
                                                | "fuzzy_skin_point_distance" => "mm",
                                                "fuzzy_skin_scale" => "0,1–500",
                                                "fuzzy_skin_octaves" => "1–10",
                                                "fuzzy_skin_persistence" => "0,01–1",
                                                "fuzzy_skin_ripples_per_layer" => "onde",
                                                "fuzzy_skin_ripple_offset" => "0–100%",
                                                "fuzzy_skin_layers_between_ripple_offset" => {
                                                    "strati"
                                                }
                                                "wipe_speed" => "mm/s o % spostamento",
                                                "wipe_inward_distance" => "0–2 mm o 0–100% linea",
                                                "seam_gap" => "mm o % ugello",
                                                "seam_slope_start_height" => "mm o % strato",
                                                "seam_slope_min_length" => "mm",
                                                "seam_slope_steps" => "1–65535",
                                                "scarf_angle_threshold" => "0–180°",
                                                "scarf_overhang_threshold" => "0–100%",
                                                "scarf_joint_speed"
                                                | "internal_bridge_speed"
                                                | "overhang_1_4_speed"
                                                | "overhang_2_4_speed"
                                                | "overhang_3_4_speed"
                                                | "overhang_4_4_speed"
                                                | "small_perimeter_speed" | "small_support_perimeter_speed" => "mm/s o %",
                                                "bridge_flow" | "internal_bridge_flow" => "×",
                                                "bridge_density" => "10–125%",
                                                "bridge_angle" | "internal_bridge_angle" => {
                                                    "° (0 auto)"
                                                }
                                                "min_width_top_surface"
                                                | "overhang_reverse_threshold" => "mm o %",
                                                "infill_wall_overlap"
                                                | "top_bottom_infill_wall_overlap"
                                                | "ironing_flow" => "0–100%",
                                                "adaptive_infill_interior_density" => "1–100%",
                                                "lightning_overhang_angle" | "lightning_prune_angle" | "lightning_straightening_angle" => "5–85°",
                                                "filament_ironing_flow" => "% o nil",
                                                "filament_ironing_speed" => "mm/s o nil",
                                                "filament_ironing_inset" | "filament_ironing_spacing" => "mm o nil",
                                                "ironing_inset"
                                                | "ironing_spacing"
                                                | "filter_out_gap_fill"
                                                | "small_perimeter_threshold" | "small_support_perimeter_threshold" => "mm",
                                                k if k.ends_with("_speed") => "mm/s",
                                                k if k.ends_with("_flow_ratio") => "×",
                                                k if k.ends_with("_line_width") => "mm o % ugello",
                                                "infill_anchor" | "infill_anchor_max" => "mm o %",
                                                "fill_multiline" => "1–10",
                                                "infill_shift_step" | "skin_infill_depth"
                                                | "infill_lock_depth" => "mm",
                                                _ => "°",
                                            });
                                        });
                                    }
                                }
                            }
                        });
                    }
                });
        }
        if self.kind == Infill
            && !session.small_area().enabled
            && self
                .options
                .get("small_area_infill_flow_compensation")
                .is_some_and(|v| matches!(v.as_str(), "1" | "true"))
        {
            u.small("Per compensare i tratti brevi attiva la compensazione anche nel profilo.");
        }
        if self.kind == Infill
            && !session.other_ratios()
            && [
                "first_layer_flow_ratio",
                "outer_wall_flow_ratio",
                "inner_wall_flow_ratio",
                "gap_fill_flow_ratio",
                "sparse_infill_flow_ratio",
                "internal_solid_infill_flow_ratio",
            ]
            .iter()
            .any(|k| self.options.contains_key(*k))
        {
            u.small(
                "Per applicare questi fattori di flusso attiva set_other_flow_ratios nel profilo.",
            );
        }
        if self.kind == Negative {
            u.small("Sottrai rimuove materiale dal pezzo anche con i supporti disattivati.");
        }
        u.small("Coordinate del modello in mm, prima delle rotazioni del pezzo.");
        u.label("Dimensioni");
        ui::Grid::new("size").show(u, |u| {
            for (i, label) in self.dimensions().iter().enumerate() {
                u.label(*label);
                u.add(
                    ui::DragValue::new(&mut self.size[i])
                        .speed(0.1)
                        .range(0.000001..=2e6)
                        .clamp_existing_to_range(false),
                );
                u.end_row();
            }
        });
        ui::Grid::new("position").show(u, |u| {
            u.label("Asse");
            u.label("Centro");
            u.label("Ruota di");
            u.end_row();
            for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
                u.label(*axis);
                u.add(
                    ui::DragValue::new(&mut self.center[i])
                        .speed(0.1)
                        .range(-1e6..=1e6),
                );
                u.add(
                    ui::DragValue::new(&mut self.angles[i])
                        .speed(1.)
                        .range(-360.0..=360.)
                        .suffix("°"),
                );
                u.end_row();
            }
        });
        u.small("Le rotazioni si sommano alla posa attuale del volume in ordine X, Y, Z.");
    }
}

#[derive(Default)]
pub(super) struct Editor {
    selected: usize,
    draft: Option<Draft>,
    error: Option<String>,
    path: String,
}

fn label(index: usize, kind: VolumeRole) -> String {
    let name = match kind {
        Support(Kind::Enforcer) => "Forza",
        Support(Kind::Blocker) => "Escludi",
        Negative => "Sottrai",
        Infill => "Modificatore",
    };
    format!("{} · {name}", index + 1)
}

impl Editor {
    fn import(&mut self, mesh: &Mesh, data: &[u8]) -> Result<(), String> {
        let volume = Mesh::from_stl(data)?;
        self.draft = Some(Draft::new(
            mesh,
            Action::Import(volume.triangles().to_vec()),
        ));
        self.error = None;
        Ok(())
    }

    pub(super) fn selected(&self) -> usize {
        self.selected
    }

    pub(super) fn pending(&self) -> bool {
        self.draft.is_some()
    }

    pub(super) fn controls(&mut self, u: &mut ui::Ui, session: &mut Session) -> bool {
        let Some(mesh) = session.source_mesh() else {
            return false;
        };
        if !session.support().enabled
            && self
                .draft
                .as_ref()
                .is_some_and(|d| matches!(d.kind, Support(_)))
        {
            u.small("Attiva Genera supporti per usare Forza ed Escludi.");
        }
        if let Some(draft) = &mut self.draft {
            draft.fields(u, session);
            if let Some(msg) = &self.error {
                u.colored_label(ui::Color32::LIGHT_RED, msg);
            }
            let button = if matches!(draft.action, Action::Remove(_)) {
                "Conferma rimozione"
            } else {
                "Applica"
            };
            if u.button(button).clicked() {
                match draft.apply(session) {
                    Ok(i) => {
                        self.selected = i;
                        self.draft = None;
                        self.error = None;
                        return true;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            if u.small_button("Annulla").clicked() {
                self.draft = None;
                self.error = None;
            }
            return false;
        }
        u.small("Forza ed Escludi regolano i supporti. Sottrai rimuove materiale. Pareti, Riempimento e Stiratura modificano la stessa zona. Salva in 3MF per conservare i volumi.");
        if let Some((kind, faces)) = volume_meshes(mesh).nth(self.selected) {
            ui::ComboBox::from_id_salt("support-volume")
                .selected_text(label(self.selected, kind))
                .show_ui(u, |u| {
                    for (i, (kind, _)) in volume_meshes(mesh).enumerate() {
                        u.selectable_value(&mut self.selected, i, label(i, kind));
                    }
                });
            u.colored_label(
                super::volume_color(kind),
                format!("{} triangoli", faces.len()),
            );
            u.horizontal_wrapped(|u| {
                for (title, action) in [
                    ("Modifica", Action::Edit(self.selected)),
                    ("Duplica", Action::Copy(self.selected)),
                    ("Rimuovi", Action::Remove(self.selected)),
                ] {
                    if u.button(title).clicked() {
                        self.error = None;
                        self.draft = Some(Draft::new(mesh, action));
                    }
                }
            });
        }
        u.menu_button("Aggiungi volume", |u| {
            for (shape, name) in SHAPES {
                if u.button(name).clicked() {
                    self.error = None;
                    self.draft = Some(Draft::new(mesh, Action::Add(shape)));
                    u.close();
                }
            }
        });
        u.collapsing("Volume da STL", |u| {
            u.small("Usa una mesh chiusa. Le coordinate iniziali sono quelle del file STL.");
            u.add(ui::TextEdit::singleline(&mut self.path).hint_text("Percorso del file STL"));
            if u.button("Carica come volume").clicked() {
                let path = std::path::Path::new(self.path.trim());
                if let Err(e) = super::read_model(path).and_then(|bytes| self.import(mesh, &bytes))
                {
                    self.error = Some(e);
                }
            }
        });
        if let Some(msg) = &self.error {
            u.colored_label(ui::Color32::LIGHT_RED, msg);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orca_rust_core::{
        job::{Role, Settings},
        mesh::{Model, Pose},
        profile::Profile,
        slice::Volume,
    };

    fn arch() -> Session {
        let mut session = Session::new(Settings {
            volume: Volume {
                x: 220.,
                y: 220.,
                z: 250.,
            },
            position: [100., 100.],
            height: 0.2,
            width: 0.4,
        });
        session
            .import(include_bytes!("../../examples/support-volumes.3mf"))
            .unwrap();
        session.set_support_volumes(vec![]).unwrap();
        let mut profile = Profile::from_json(include_str!("../../examples/supports.json")).unwrap();
        profile.put("support_type", "normal(manual)");
        session.apply_profile(&profile).unwrap();
        session
    }

    #[test]
    fn seven_support_shapes_survive_slicing_and_3mf_export() {
        for (shape, name) in SHAPES {
            let mut session = arch();
            let mut draft = Draft::new(session.source_mesh().unwrap(), Action::Add(shape));
            draft.center = [0., 0., 2.1];
            if shape == Shape::Torus {
                draft.size = [3., 2., 0.];
            }
            assert_eq!(draft.apply(&mut session).unwrap(), 0);
            let mesh = session.source_mesh().unwrap();
            let (_, faces) = mesh.support_volumes().next().unwrap();
            let (origin, size) = bounds(faces);
            assert!((origin[2] - 2.1).abs() < 0.003, "{name}");
            assert!(size.into_iter().all(|x| x > 0.), "{name}");
            let saved = mesh.to_3mf(Pose::default(), [100., 100.]).unwrap();
            let loaded = Model::from_3mf(&saved).unwrap();
            assert!(
                loaded.mesh.support_volumes().eq(mesh.support_volumes()),
                "{name}"
            );
            session.prepare().unwrap();
            assert!(
                session.job().unwrap().distance(Role::SupportInterface) > 0.,
                "{name}"
            );
        }
    }

    #[test]
    fn editing_a_perforated_mask_keeps_the_hole_and_changes_only_the_copy() {
        let mut session = arch();
        let frame = super::super::tests::support::stock(2., true);
        session
            .set_support_volumes(vec![(Kind::Blocker, frame.triangles().to_vec())])
            .unwrap();
        let mut copy = Draft::new(session.source_mesh().unwrap(), Action::Copy(0));
        copy.center = [-2., 1., 2.];
        copy.size = [4., 8., 2.];
        copy.angles = [0., 0., 90.];
        copy.kind = Support(Kind::Enforcer);
        assert_eq!(copy.apply(&mut session).unwrap(), 1);
        let mesh = session.source_mesh().unwrap();
        let mut volumes = mesh.support_volumes();
        assert_eq!(volumes.next(), Some((Kind::Blocker, frame.triangles())));
        let (kind, faces) = volumes.next().unwrap();
        assert_eq!(kind, Kind::Enforcer);
        assert_eq!(bounds(faces), ([-2., 1., 2.], [8., 4., 2.]));
        assert_eq!(faces.len(), frame.face_count());
        for (p, q) in frame
            .triangles()
            .iter()
            .flatten()
            .zip(faces.iter().flatten())
        {
            assert_eq!(*q, [2. - p[1], 0.5 * p[0] - 1., p[2] + 1.]);
        }
        let mut edit = Draft::new(mesh, Action::Edit(1));
        edit.kind = Support(Kind::Blocker);
        let expected = faces.to_vec();
        drop(volumes);
        edit.apply(&mut session).unwrap();
        assert_eq!(
            session.source_mesh().unwrap().support_volumes().nth(1),
            Some((Kind::Blocker, expected.as_slice()))
        );
        let remove = Draft::new(session.source_mesh().unwrap(), Action::Remove(1));
        assert_eq!(remove.apply(&mut session).unwrap(), 0);
        assert!(
            session
                .source_mesh()
                .unwrap()
                .support_volumes()
                .eq([(Kind::Blocker, frame.triangles())])
        );
    }

    #[test]
    fn volume_buttons_add_cancel_duplicate_and_remove() {
        let ctx = ui::Context::default();
        let mut session = arch();
        let mut editor = Editor::default();
        let mut frame = |events| {
            let raw = ui::RawInput {
                screen_rect: Some(ui::Rect::from_min_size(
                    ui::Pos2::ZERO,
                    ui::vec2(255., 740.),
                )),
                events,
                ..Default::default()
            };
            let output = ctx.run(raw, |ctx| {
                ui::CentralPanel::default().show(ctx, |u| {
                    editor.controls(u, &mut session);
                });
            });
            (
                output,
                editor.pending(),
                session.source_mesh().unwrap().support_volumes().len(),
            )
        };
        let mut click = |label: &str| {
            frame(vec![]);
            let (out, _, _) = frame(vec![]);
            let point = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    ui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + 0.5 * t.galley.size())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Pulsante non trovato: {label}"));
            for pressed in [true, false] {
                frame(vec![
                    ui::Event::PointerMoved(point),
                    ui::Event::PointerButton {
                        pos: point,
                        button: ui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
            let (_, pending, count) = frame(vec![]);
            (pending, count)
        };
        click("Aggiungi volume");
        assert_eq!(click("Cilindro"), (true, 0));
        assert_eq!(click("Applica"), (false, 1));
        assert_eq!(click("Duplica"), (true, 1));
        click("Escludi");
        assert_eq!(click("Applica"), (false, 2));
        click("Modifica");
        click("Forza");
        assert_eq!(click("Annulla"), (false, 2));
        assert_eq!(click("Rimuovi"), (true, 2));
        assert_eq!(click("Conferma rimozione"), (false, 1));
        assert_eq!(click("Modifica"), (true, 1));
        click("Sottrai");
        assert_eq!(click("Applica"), (false, 0));
        assert_eq!(click("Duplica"), (true, 0));
        click("Riempimento");
        click("Trama");
        click("Materiali");
        click("Filamento parete esterna");
        click("Profilo Z");
        click("Segui il profilo Z");
        click("Pareti");
        click("Numero di pareti");
        click("Stiratura");
        click("Superfici da stirare");
        click("Ponti");
        click("Velocità dei ponti");
        click("Giunzioni");
        click("Tipo di sciarpa");
        click("Rugosità");
        click("Pareti da trattare");
        assert_eq!(click("Applica"), (false, 0));
        assert_eq!(editor.selected(), 1);
        let mesh = session.source_mesh().unwrap();
        assert_eq!(mesh.negative_volumes().len(), 1);
        let options = &mesh.infill_volumes()[0].options;
        assert_eq!(options["sparse_infill_density"], "50%");
        assert!(options.contains_key("sparse_infill_pattern"));
        assert_eq!(options["outer_wall_filament_id"], "0");
        assert!(options.contains_key("zaa_enabled"));
        assert!(options.contains_key("wall_loops"));
        assert!(options.contains_key("ironing_type"));
        assert!(options.contains_key("bridge_speed"));
        assert!(options.contains_key("seam_slope_type"));
        assert!(options.contains_key("fuzzy_skin"));
    }

    #[test]
    fn infill_options_round_trip_and_reopen_in_the_fill_tab() {
        let mut session = arch();
        let mut draft = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        draft.kind = Infill;
        for &key in InfillVolume::OPTIONS {
            if Group::for_key(key) == Group::Fill {
                draft.options.insert(
                    key.into(),
                    super::super::heights::initial_option(&session, key),
                );
            }
        }
        assert_eq!(draft.options.len(), 66);
        draft.apply(&mut session).unwrap();
        let mesh = session.source_mesh().unwrap();
        let saved = mesh.to_3mf(Pose::default(), [100., 100.]).unwrap();
        let model = Model::from_3mf(&saved).unwrap();
        let edit = Draft::new(&model.mesh, Action::Edit(0));
        assert_eq!(edit.group, Group::Fill);
        assert_eq!(edit.options, draft.options);
    }

    #[test]
    fn contour_options_round_trip_without_changing_density() {
        let mut session = arch();
        let mut draft = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        draft.kind = Infill;
        for &key in InfillVolume::OPTIONS {
            if Group::for_key(key) == Group::Contour {
                draft.options.insert(
                    key.into(),
                    super::super::heights::initial_option(&session, key),
                );
            }
        }
        assert_eq!(draft.options.len(), 4);
        assert_eq!(draft.options["zaa_enabled"], "0");
        assert_eq!(draft.options["zaa_min_z"], "0.05");
        assert_eq!(draft.options["zaa_minimize_perimeter_height"], "35");
        assert_eq!(draft.options["zaa_dont_alternate_fill_direction"], "0");
        draft.options.insert("zaa_enabled".into(), "1".into());
        draft.apply(&mut session).unwrap();
        let mesh = session.source_mesh().unwrap();
        let saved = mesh.to_3mf(Pose::default(), [100., 100.]).unwrap();
        let model = Model::from_3mf(&saved).unwrap();
        let edit = Draft::new(&model.mesh, Action::Edit(0));
        assert_eq!(edit.group, Group::Contour);
        assert_eq!(edit.options, draft.options);
    }

    #[test]
    fn material_options_round_trip_without_changing_density() {
        let mut session = arch();
        let mut draft = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        draft.kind = Infill;
        for &key in InfillVolume::OPTIONS {
            if Group::for_key(key) == Group::Materials {
                draft.options.insert(
                    key.into(),
                    super::super::heights::initial_option(&session, key),
                );
            }
        }
        assert_eq!(draft.options.len(), 8);
        for key in LayerRange::PAINT_OPTIONS {
            assert_eq!(draft.options[key], "0");
            draft.options.insert(key.into(), "85".into());
        }
        for (i, key) in LayerRange::MATERIAL_OPTIONS.iter().enumerate() {
            assert_eq!(draft.options[*key], "0");
            draft.options.insert((*key).into(), (i + 1).to_string());
        }
        draft.apply(&mut session).unwrap();
        let mesh = session.source_mesh().unwrap();
        let saved = mesh.to_3mf(Pose::default(), [100., 100.]).unwrap();
        let model = Model::from_3mf(&saved).unwrap();
        let edit = Draft::new(&model.mesh, Action::Edit(0));
        assert_eq!(edit.group, Group::Materials);
        assert_eq!(edit.options, draft.options);
    }

    #[test]
    fn bridge_options_round_trip_and_reopen_in_the_bridge_tab() {
        let mut session = arch();
        let mut draft = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        draft.kind = Infill;
        for &key in InfillVolume::OPTIONS {
            if Group::for_key(key) == Group::Bridges {
                draft.options.insert(
                    key.into(),
                    super::super::heights::initial_option(&session, key),
                );
            }
        }
        assert_eq!(draft.options.len(), 20);
        assert_eq!(draft.options["make_overhang_printable"], "0");
        draft
            .options
            .insert("make_overhang_printable".into(), "1".into());
        assert_eq!(draft.options["counterbore_hole_bridging"], "none");
        assert_eq!(draft.options["extra_perimeters_on_overhangs"], "0");
        draft
            .options
            .insert("counterbore_hole_bridging".into(), "partiallybridge".into());
        draft
            .options
            .insert("extra_perimeters_on_overhangs".into(), "1".into());
        draft.apply(&mut session).unwrap();
        let mesh = session.source_mesh().unwrap();
        let saved = mesh.to_3mf(Pose::default(), [100., 100.]).unwrap();
        let model = Model::from_3mf(&saved).unwrap();
        let edit = Draft::new(&model.mesh, Action::Edit(0));
        assert_eq!(edit.group, Group::Bridges);
        assert_eq!(edit.options, draft.options);
    }

    #[test]
    fn ironing_options_round_trip_with_filament_overrides() {
        let mut session = arch();
        let mut draft = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        draft.kind = Infill;
        for &key in InfillVolume::OPTIONS {
            if Group::for_key(key) == Group::Ironing {
                draft.options.insert(
                    key.into(),
                    super::super::heights::initial_option(&session, key),
                );
            }
        }
        assert_eq!(draft.options.len(), 12);
        draft
            .options
            .insert("filament_ironing_inset".into(), "nil".into());
        draft.apply(&mut session).unwrap();
        let mesh = session.source_mesh().unwrap();
        let saved = mesh.to_3mf(Pose::default(), [100., 100.]).unwrap();
        let model = Model::from_3mf(&saved).unwrap();
        let edit = Draft::new(&model.mesh, Action::Edit(0));
        assert_eq!(edit.group, Group::Ironing);
        assert_eq!(edit.options, draft.options);
    }

    #[test]
    fn seam_options_round_trip_and_reopen_in_the_seam_tab() {
        let mut session = arch();
        let mut draft = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        draft.kind = Infill;
        for &key in InfillVolume::OPTIONS {
            if Group::for_key(key) == Group::Seams {
                draft.options.insert(
                    key.into(),
                    super::super::heights::initial_option(&session, key),
                );
            }
        }
        assert_eq!(draft.options.len(), 18);
        draft.apply(&mut session).unwrap();
        let mesh = session.source_mesh().unwrap();
        let saved = mesh.to_3mf(Pose::default(), [100., 100.]).unwrap();
        let model = Model::from_3mf(&saved).unwrap();
        let edit = Draft::new(&model.mesh, Action::Edit(0));
        assert_eq!(edit.group, Group::Seams);
        assert_eq!(edit.options, draft.options);
    }

    #[test]
    fn texture_options_round_trip_and_reopen_in_the_texture_tab() {
        let mut session = arch();
        let mut draft = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        draft.kind = Infill;
        for &key in InfillVolume::OPTIONS {
            if Group::for_key(key) == Group::Texture {
                draft.options.insert(
                    key.into(),
                    super::super::heights::initial_option(&session, key),
                );
            }
        }
        assert_eq!(draft.options.len(), 12);
        draft.apply(&mut session).unwrap();
        let mesh = session.source_mesh().unwrap();
        let saved = mesh.to_3mf(Pose::default(), [100., 100.]).unwrap();
        let model = Model::from_3mf(&saved).unwrap();
        let edit = Draft::new(&model.mesh, Action::Edit(0));
        assert_eq!(edit.group, Group::Texture);
        assert_eq!(edit.options, draft.options);
    }

    #[test]
    fn wall_options_start_from_the_process_and_survive_export() {
        let mut session = arch();
        let mut w = session.walls();
        w.clockwise = true;
        w.outer_width = Some(0.52);
        session.set_walls(w);
        let mut draft = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        draft.kind = Infill;
        for key in [
            "hole_to_polyhole",
            "hole_to_polyhole_twisted",
            "hole_to_polyhole_max_edges",
            "hole_to_polyhole_threshold",
            "wall_loops",
            "wall_direction",
            "outer_wall_line_width",
            "inner_wall_speed",
            "wall_sequence",
        ] {
            draft.options.insert(
                key.into(),
                super::super::heights::initial_option(&session, key),
            );
        }
        assert_eq!(draft.options["hole_to_polyhole_threshold"], "0.01");
        assert_eq!(draft.options["hole_to_polyhole_max_edges"], "50");
        assert_eq!(draft.options["wall_direction"], "cw");
        assert_eq!(draft.options["outer_wall_line_width"], "0.52");
        assert_eq!(
            draft.options["wall_loops"],
            session.process().walls.to_string()
        );
        draft.apply(&mut session).unwrap();
        let mesh = session.source_mesh().unwrap();
        let saved = mesh.to_3mf(Pose::default(), [100., 100.]).unwrap();
        let model = Model::from_3mf(&saved).unwrap();
        let copy = Draft::new(&model.mesh, Action::Copy(0));
        assert_eq!(copy.group, Group::Walls);
        assert_eq!(copy.options, draft.options);
    }

    #[test]
    fn local_volume_editor_preserves_face_settings_and_allows_correction() {
        let mut session = arch();
        let mut draft = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        draft.kind = Infill;
        draft.options = [
            ("top_surface_pattern".into(), "concentric".into()),
            ("top_surface_speed".into(), "24".into()),
            ("internal_solid_infill_flow_ratio".into(), "1.1".into()),
        ]
        .into();
        draft.apply(&mut session).unwrap();
        session.prepare().unwrap();
        let mut edit = Draft::new(session.source_mesh().unwrap(), Action::Edit(0));
        edit.options.insert("top_surface_speed".into(), "-2".into());
        assert!(edit.apply(&mut session).is_err());
        assert!(session.job().is_some());
        assert_eq!(
            session.source_mesh().unwrap().infill_volumes()[0].options,
            draft.options
        );
        edit.options.insert("top_surface_speed".into(), "36".into());
        edit.apply(&mut session).unwrap();
        assert!(session.job().is_none());
        let saved = session
            .source_mesh()
            .unwrap()
            .to_3mf(Pose::default(), [100., 100.])
            .unwrap();
        assert_eq!(
            Model::from_3mf(&saved).unwrap().mesh.infill_volumes()[0].options,
            edit.options
        );
    }

    #[test]
    fn local_infill_volume_copy_keeps_options_and_invalid_edits_keep_preview() {
        let mut session = arch();
        let mut add = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        add.kind = Infill;
        add.options
            .insert("sparse_infill_density".into(), "40%".into());
        assert_eq!(add.apply(&mut session).unwrap(), 0);
        let mut copy = Draft::new(session.source_mesh().unwrap(), Action::Copy(0));
        assert_eq!(copy.options, add.options);
        copy.center[0] += 3.;
        copy.options.insert("infill_direction".into(), "90".into());
        assert_eq!(copy.apply(&mut session).unwrap(), 1);
        session.prepare().unwrap();
        let mut edit = Draft::new(session.source_mesh().unwrap(), Action::Edit(0));
        edit.options.clear();
        assert!(edit.apply(&mut session).is_err());
        assert!(session.job().is_some());
        edit.kind = Support(Kind::Blocker);
        assert_eq!(edit.apply(&mut session).unwrap(), 0);
        let mesh = session.source_mesh().unwrap();
        assert_eq!(mesh.infill_volumes().len(), 1);
        assert_eq!(mesh.infill_volumes()[0].options, copy.options);
        assert_eq!(Draft::new(mesh, Action::Edit(1)).kind, Infill);
    }

    #[test]
    fn negative_volume_editor_switches_roles_and_preserves_selection() {
        let mut session = arch();
        let mut add = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Box));
        add.kind = Negative;
        add.center = [0., 0., 3.];
        add.size = [3., 3., 4.];
        assert_eq!(add.apply(&mut session).unwrap(), 0);
        session.prepare().unwrap();
        let mut support = Draft::new(session.source_mesh().unwrap(), Action::Copy(0));
        support.center[0] = 4.;
        support.kind = Support(Kind::Enforcer);
        assert_eq!(support.apply(&mut session).unwrap(), 0);
        assert!(session.job().is_none());
        let mut edit = Draft::new(session.source_mesh().unwrap(), Action::Edit(1));
        assert_eq!(edit.kind, Negative);
        assert_eq!(edit.center, add.center);
        edit.kind = Support(Kind::Blocker);
        assert_eq!(edit.apply(&mut session).unwrap(), 1);
        let mut switch = Draft::new(session.source_mesh().unwrap(), Action::Edit(0));
        switch.kind = Negative;
        assert_eq!(switch.apply(&mut session).unwrap(), 1);
        let mesh = session.source_mesh().unwrap();
        assert_eq!(
            bounds(mesh.negative_volumes().next().unwrap()).0,
            support.center
        );
        assert_eq!(mesh.support_volumes().next().unwrap().0, Kind::Blocker);
        assert_eq!(
            Draft::new(mesh, Action::Remove(1))
                .apply(&mut session)
                .unwrap(),
            0
        );
        assert_eq!(session.source_mesh().unwrap().negative_volumes().len(), 0);
    }

    #[test]
    fn stl_import_preserves_model_coordinates_until_apply() {
        let mut session = arch();
        let body = session.source_mesh().unwrap().triangles().to_vec();
        let mut editor = Editor::default();
        let mesh = session.source_mesh().unwrap();
        assert!(editor.import(mesh, b"solid broken").is_err());
        assert!(!editor.pending());
        let frame = super::super::tests::support::stock(2., true);
        let mut bytes = vec![0; 80];
        bytes.extend((frame.face_count() as u32).to_le_bytes());
        for tri in frame.triangles() {
            bytes.extend([0; 12]);
            for x in tri.iter().flatten() {
                bytes.extend((*x as f32).to_le_bytes());
            }
            bytes.extend([0; 2]);
        }
        editor.import(mesh, &bytes).unwrap();
        assert_eq!(mesh.support_volumes().len(), 0);
        let mut draft = editor.draft.take().unwrap();
        assert_eq!(draft.center, [4., 4., 1.]);
        draft.center = [0., 0., 2.];
        draft.apply(&mut session).unwrap();
        let source = session.source_mesh().unwrap();
        assert_eq!(source.triangles(), body);
        let (kind, mask) = source.support_volumes().next().unwrap();
        assert_eq!(kind, Kind::Enforcer);
        assert_eq!(bounds(mask), ([0., 0., 2.], [8., 8., 2.]));
        assert_eq!(mask.len(), frame.face_count());
        session.prepare().unwrap();
        assert!(session.job().unwrap().distance(Role::SupportInterface) > 0.);
    }

    #[test]
    fn invalid_volume_dimensions_do_not_discard_prepared_paths() {
        let mut session = arch();
        session.prepare().unwrap();
        let mut add = Draft::new(session.source_mesh().unwrap(), Action::Add(Shape::Torus));
        for diameter in [0., -1., f64::NAN, f64::INFINITY, 1e6] {
            add.size = [diameter, diameter, 0.];
            assert!(add.apply(&mut session).is_err());
            assert!(session.job().is_some());
            assert_eq!(session.source_mesh().unwrap().support_volumes().len(), 0);
        }
    }
}
