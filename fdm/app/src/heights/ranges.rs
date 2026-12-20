use eframe::egui as ui;
use orca_rust_core::{
    fuzzy::{Mode, Noise, Scope as Skin},
    job::Infill,
    mesh::{LayerRange, MAX_RANGES},
    scarf::{Amount, Scope},
    slice::LayerHeights,
    surface::{Counterbore, Surface},
};
use orca_rust_desktop::Session;

pub(crate) fn initial(session: &Session, key: &str) -> String {
    use orca_rust_core::walls::Sequence;
    let w = session.walls();
    let p = session.process();
    let s = session.surface();
    let holes = session.dimensions().polyholes;
    let amount = |a: Amount| format!("{}{}", a.value, if a.percent { "%" } else { "" });
    let flag = |on: bool| u8::from(on).to_string();
    match key {
        k if LayerRange::MATERIAL_OPTIONS.contains(&k)
            || LayerRange::PAINT_OPTIONS.contains(&k) =>
        {
            "0".into()
        }
        "make_overhang_printable" => flag(session.dimensions().overhang.enabled),
        "hole_to_polyhole" => flag(holes.enabled),
        "hole_to_polyhole_threshold" => amount(holes.threshold),
        "hole_to_polyhole_twisted" => flag(holes.twist),
        "hole_to_polyhole_max_edges" => holes.max_edges.to_string(),
        "sparse_infill_density" => format!("{}%", p.density),
        "sparse_infill_pattern" => Infill::CHOICES
            .iter()
            .find(|(_, kind)| *kind == p.pattern)
            .unwrap()
            .0
            .to_string(),
        "zaa_enabled" => flag(s.contour.enabled),
        "zaa_min_z" => s.contour.minimum.to_string(),
        "zaa_minimize_perimeter_height" => s.contour.wall_angle.to_string(),
        "zaa_dont_alternate_fill_direction" => flag(s.contour.fixed_direction),
        "separated_infills" => flag(s.separated_infills),
        "adaptive_infill_interior_density" => format!("{}%", s.adaptive.interior),
        "lightning_overhang_angle" => s.lightning.overhang.to_string(),
        "lightning_prune_angle" => s.lightning.prune.to_string(),
        "lightning_straightening_angle" => s.lightning.straightening.to_string(),
        "align_infill_direction_to_model" => flag(s.align_to_model),
        "sparse_infill_rotate_template" => session.rotations().sparse.as_str().into(),
        "solid_infill_rotate_template" => session.rotations().solid.as_str().into(),
        "infill_direction" => p.angle.to_string(),
        "solid_infill_direction" => s.solid_angle.unwrap_or(p.angle).to_string(),
        "sparse_infill_line_width" => s.sparse_width.unwrap_or_default().to_string(),
        "internal_solid_infill_line_width" => s.internal_width.unwrap_or_default().to_string(),
        "top_surface_line_width" => s.top_width.unwrap_or_default().to_string(),
        "infill_wall_overlap" => format!("{}%", s.overlap),
        "top_bottom_infill_wall_overlap" => format!("{}%", s.face_overlap),
        "infill_anchor" => amount(s.anchor),
        "infill_anchor_max" => amount(s.anchor_max),
        "fill_multiline" => s.multiline.to_string(),
        "top_shell_layers" => p.top.to_string(),
        "bottom_shell_layers" => p.bottom.to_string(),
        "extra_solid_infills" => session.extra_solid().as_str().into(),
        "minimum_sparse_infill_area" => s.min_sparse_area.to_string(),
        "infill_combination" => flag(s.combine),
        "infill_combination_max_layer_height" => amount(s.combine_height),
        "gyroid_optimized" => flag(s.gyroid_optimized),
        "sparse_infill_smooth_factor" => format!("{}%", s.smooth_factor),
        "infill_complete_top" => flag(s.infill_complete_top),
        "symmetric_infill_y_axis" => flag(s.zag.mirror),
        "infill_shift_step" => s.zag.shift.to_string(),
        "lateral_lattice_angle_1" => s.lateral_lattice_angles[0].to_string(),
        "lateral_lattice_angle_2" => s.lateral_lattice_angles[1].to_string(),
        "infill_overhang_angle" => s.infill_overhang_angle.to_string(),
        "skin_infill_depth" => s.zag.skin_depth.to_string(),
        "infill_lock_depth" => s.zag.lock_depth.to_string(),
        "skin_infill_density" => format!("{}%", s.zag.skin.density),
        "skeleton_infill_density" => format!("{}%", s.zag.skeleton.density),
        "skin_infill_line_width" => amount(s.zag.skin.width),
        "skeleton_infill_line_width" => amount(s.zag.skeleton.width),
        "fuzzy_skin" => match w.fuzzy.scope {
            Skin::Off => "disabled_fuzzy",
            Skin::Painted => "none",
            Skin::External => "external",
            Skin::Hole => "hole",
            Skin::All => "all",
            Skin::AllWalls => "allwalls",
        }
        .into(),
        "fuzzy_skin_mode" => match w.fuzzy.mode {
            Mode::Displacement => "displacement",
            Mode::Extrusion => "extrusion",
            Mode::Combined => "combined",
        }
        .into(),
        "fuzzy_skin_noise_type" => match w.fuzzy.noise {
            Noise::Classic => "classic",
            Noise::Perlin => "perlin",
            Noise::Billow => "billow",
            Noise::RidgedMulti => "ridgedmulti",
            Noise::Voronoi => "voronoi",
            Noise::Ripple => "ripple",
        }
        .into(),
        "fuzzy_skin_first_layer" => flag(w.fuzzy.first_layer),
        "fuzzy_skin_thickness" => w.fuzzy.thickness.to_string(),
        "fuzzy_skin_point_distance" => w.fuzzy.distance.to_string(),
        "fuzzy_skin_scale" => w.fuzzy.scale.to_string(),
        "fuzzy_skin_octaves" => w.fuzzy.octaves.to_string(),
        "fuzzy_skin_persistence" => w.fuzzy.persistence.to_string(),
        "fuzzy_skin_ripples_per_layer" => w.fuzzy.ripples.to_string(),
        "fuzzy_skin_ripple_offset" => format!("{}%", w.fuzzy.ripple_offset),
        "fuzzy_skin_layers_between_ripple_offset" => w.fuzzy.ripple_layers.to_string(),
        "wipe_before_external_loop" => flag(w.wipe_before_external_loop),
        "wipe_on_loops" => flag(w.wipe_on_loops),
        "wipe_inward" => flag(w.wipe_inward),
        "wipe_inward_distance" => amount(w.wipe_inward_distance),
        "seam_gap" => format!("{}%", w.seam_gap),
        "seam_slope_type" => match w.scarf.scope {
            Scope::None => "none",
            Scope::External => "external",
            Scope::All => "all",
        }
        .into(),
        "seam_slope_inner_walls" => flag(w.scarf.inner),
        "seam_slope_start_height" => amount(w.scarf.start),
        "seam_slope_min_length" => w.scarf.length.to_string(),
        "seam_slope_entire_loop" => flag(w.scarf.entire),
        "seam_slope_steps" => w.scarf.steps.to_string(),
        "seam_slope_conditional" => flag(w.scarf.conditional),
        "scarf_angle_threshold" => w.scarf.angle.to_string(),
        "scarf_overhang_threshold" => format!("{}%", w.scarf.overhang),
        "wall_loops" => p.walls.to_string(),
        "bridge_angle" => s.external.angle.to_string(),
        "internal_bridge_angle" => s.bridge.angle.to_string(),
        "bridge_density" => format!("{}%", s.external.density),
        "bridge_line_width" => s
            .bridge
            .width
            .unwrap_or(if s.bridge.inherit_width { 0. } else { w.nozzle })
            .to_string(),
        "relative_bridge_angle" => flag(s.bridge.relative),
        "counterbore_hole_bridging" => s.external.counterbore.name().into(),
        "extra_perimeters_on_overhangs" => flag(s.external.extra_perimeters),
        "detect_overhang_wall" => flag(s.external.detect_walls),
        "min_width_top_surface" => amount(w.min_width_top_surface),
        "filter_out_gap_fill" => w.filter_out_gap_fill.to_string(),
        "overhang_reverse" => flag(w.overhang_reverse),
        "overhang_reverse_internal_only" => flag(w.reverse_inner_only),
        "overhang_reverse_threshold" => amount(w.reverse_threshold),
        "wall_sequence" => match w.sequence {
            Sequence::InnerOuter => "inner wall/outer wall",
            Sequence::OuterInner => "outer wall/inner wall",
            Sequence::InnerOuterInner => "inner-outer-inner wall",
        }
        .into(),
        "wall_direction" => if w.clockwise { "cw" } else { "ccw" }.into(),
        "outer_wall_line_width" => w.outer_width.unwrap_or_default().to_string(),
        "inner_wall_line_width" => w.inner_width.unwrap_or_default().to_string(),
        "is_infill_first" => flag(w.infill_first),
        "only_one_wall_first_layer" => flag(w.only_one_wall_first_layer),
        "only_one_wall_top" => flag(w.only_one_wall_top),
        "alternate_extra_wall" => flag(w.alternate_extra_wall),
        "precise_outer_wall" => flag(w.precise_outer_wall),
        "detect_thin_wall" => flag(w.detect_thin_wall),
        "unsupported_wall_last" => flag(w.unsupported_last),
        _ => s
            .range_value(key)
            .or_else(|| session.range_motion_value(key))
            .unwrap_or_else(|| "1".into()),
    }
}

pub(crate) const PAINT_HELP: &str = "Il conteggio include la superficie dipinta. Zero usa gli strati del guscio corrispondente. La profondità massima fra le regioni può estendere il colore anche fuori dal modificatore.";

pub(crate) fn paint_depth(u: &mut ui::Ui, value: &mut String) {
    let mut depth = value.parse::<i32>().unwrap_or_default();
    if u.add(ui::DragValue::new(&mut depth).range(0..=i32::MAX))
        .changed()
    {
        *value = depth.to_string();
    }
    u.small(match depth {
        0 => "Come il guscio",
        1 => "strato",
        _ => "strati",
    });
}

pub(crate) fn material_slot(u: &mut ui::Ui, value: &mut String) {
    let mut slot = value.parse::<u8>().unwrap_or_default();
    if u.add(ui::DragValue::new(&mut slot).range(0..=64)).changed() {
        *value = slot.to_string();
    }
    if slot == 0 {
        u.small("Eredita");
    }
}

pub(crate) fn choices(key: &str) -> Option<Vec<&'static str>> {
    match key {
        "fuzzy_skin" => Some(vec![
            "disabled_fuzzy",
            "none",
            "external",
            "hole",
            "all",
            "allwalls",
        ]),
        "fuzzy_skin_mode" => Some(vec!["displacement", "extrusion", "combined"]),
        "fuzzy_skin_noise_type" => Some(vec![
            "classic",
            "perlin",
            "billow",
            "ridgedmulti",
            "voronoi",
            "ripple",
        ]),
        "seam_slope_type" => Some(vec!["none", "external", "all"]),
        "wall_direction" => Some(vec!["cw", "ccw"]),
        "counterbore_hole_bridging" => Some(Counterbore::CHOICES.map(Counterbore::name).to_vec()),
        "wall_sequence" => Some(vec![
            "inner wall/outer wall",
            "outer wall/inner wall",
            "inner-outer-inner wall",
        ]),
        _ => Surface::choices(key),
    }
}

pub(super) fn edit(
    u: &mut ui::Ui,
    session: &mut Session,
    draft: &mut Option<Vec<LayerRange>>,
) -> Result<bool, String> {
    let Some(ranges) = draft else {
        return Ok(false);
    };
    let mesh = session.mesh().unwrap();
    let top = mesh.height();
    u.strong("Intervalli Z relativi alla base (mm)");
    if mesh.layer_height_profile().is_some() {
        u.small("La curva attiva ha precedenza sugli spessori. Le opzioni locali di pareti e riempimento restano valide.");
    }
    u.small("In caso di sovrapposizione ha precedenza il primo intervallo in ordine di quota.");
    let mut remove = None;
    ui::ScrollArea::vertical()
        .id_salt("height-ranges")
        .max_height(240.)
        .show(u, |u| {
            for (i, r) in ranges.iter_mut().enumerate() {
                u.push_id(i, |u| {
                    u.horizontal_wrapped(|u| {
                        u.label("Da");
                        u.add(ui::DragValue::new(&mut r.start).speed(0.01).min_decimals(3));
                        u.label("a");
                        u.add(ui::DragValue::new(&mut r.end).speed(0.01).min_decimals(3));
                        if u.small_button("Elimina").clicked() {
                            remove = Some(i);
                        }
                    });
                    u.horizontal_wrapped(|u| {
                        u.label("Spessore");
                        u.add(
                            ui::DragValue::new(&mut r.height)
                                .range(LayerHeights::RANGE)
                                .speed(0.001)
                                .min_decimals(3),
                        );
                        let mut enabled = r.walls.is_some();
                        if u.checkbox(&mut enabled, "Pareti").changed() {
                            r.walls = enabled.then_some(session.process().walls.clamp(1, 10));
                        }
                        if let Some(n) = &mut r.walls {
                            u.add(ui::DragValue::new(n).range(1..=10));
                        }
                    });
                    r.options.retain(|key, value| {
                        u.horizontal_wrapped(|u| {
                            u.small(key);
                            match (key.as_str(), choices(key)) {
                                (k,_) if LayerRange::PAINT_OPTIONS.contains(&k) => paint_depth(u, value),
                                (k,_) if LayerRange::MATERIAL_OPTIONS.contains(&k) => material_slot(u, value),
                                ("extra_solid_infills",_) => {
                                    u.add(ui::TextEdit::singleline(value).desired_width(140.).char_limit(orca_rust_core::mesh::InfillVolume::value_limit(key)).hint_text("Es. 4,8#2,15"));
                                    u.small("Numeri dal primo strato del modello. Vuoto disattiva la sequenza.");
                                }
                                ("sparse_infill_pattern",_) => {
                                    ui::ComboBox::from_id_salt(key)
                                        .selected_text(value.as_str())
                                        .show_ui(u, |u| {
                                            for &(name, _) in Infill::CHOICES {
                                                u.selectable_value(value, name.to_string(), name);
                                            }
                                        });
                                }
                                (_,Some(choices)) => {
                                    ui::ComboBox::from_id_salt(key)
                                        .selected_text(value.as_str())
                                        .show_ui(u, |u| {
                                            for item in choices {
                                                u.selectable_value(value, item.to_string(), item);
                                            }
                                        });
                                }
                                ("hole_to_polyhole" | "hole_to_polyhole_twisted" |
                                "wipe_before_external_loop" | "wipe_on_loops" | "wipe_inward" | "role_based_wipe_speed" |
                                "fuzzy_skin_first_layer" | "seam_slope_inner_walls" | "seam_slope_conditional" | "seam_slope_entire_loop" |
                                "detect_overhang_wall" | "make_overhang_printable" | "extra_perimeters_on_overhangs" | "relative_bridge_angle" | "overhang_reverse" | "overhang_reverse_internal_only" | "ironing_angle_fixed" |
                                "small_area_infill_flow_compensation" | "enable_overhang_speed" | "slowdown_for_curled_perimeters" | "infill_combination"
                                | "zaa_enabled" | "zaa_dont_alternate_fill_direction" | "separated_infills" | "align_infill_direction_to_model" | "gyroid_optimized"
                                | "infill_complete_top"
                                | "symmetric_infill_y_axis"
                                | "alternate_extra_wall"
                                | "only_one_wall_top"
                                | "only_one_wall_first_layer"
                                | "precise_outer_wall"
                                | "detect_thin_wall"
                                | "unsupported_wall_last"
                                | "is_infill_first", _) => {
                                    let mut on = matches!(value.as_str(), "1" | "true");
                                    if u.checkbox(&mut on, "").changed() {
                                        *value = if on { "1" } else { "0" }.into();
                                    }
                                }
                                _ => {
                                    u.add(
                                        ui::TextEdit::singleline(value)
                                            .desired_width(72.)
                                            .char_limit(64),
                                    );
                                    let units = match key.as_str() {
                                        "infill_anchor" | "infill_anchor_max" => {
                                            "mm o % della spaziatura"
                                        }
                                        "hole_to_polyhole_threshold"=>"mm o % del raggio",
                                        "hole_to_polyhole_max_edges"=>"almeno 3",
                                        "fuzzy_skin_thickness" | "fuzzy_skin_point_distance" => "mm",
                                        "fuzzy_skin_scale" => "0,1–500",
                                        "fuzzy_skin_octaves" => "1–10",
                                        "fuzzy_skin_persistence" => "0,01–1",
                                        "fuzzy_skin_ripples_per_layer" => "onde",
                                        "fuzzy_skin_ripple_offset" => "0–100%",
                                        "fuzzy_skin_layers_between_ripple_offset" => "strati",
                                        "wipe_speed" => "mm/s o % spostamento",
                                        "wipe_inward_distance" => "0–2 mm o 0–100% linea",
                                        "seam_gap" => "mm o % ugello",
                                        "seam_slope_start_height" => "mm o % strato",
                                        "seam_slope_min_length" => "mm",
                                        "seam_slope_steps" => "1–65535",
                                        "scarf_angle_threshold" => "0–180°",
                                        "scarf_overhang_threshold" => "0–100%",
                                        "minimum_sparse_infill_area" => "mm²",
                                        "overhang_reverse_threshold" | "min_width_top_surface" => "mm o %",
                                        "filter_out_gap_fill" | "ironing_spacing" | "ironing_inset" | "top_surface_expansion"
                                        | "top_shell_thickness" | "bottom_shell_thickness" | "top_surface_expansion_margin" | "small_support_perimeter_threshold" | "small_perimeter_threshold"=>"mm",
                                        "top_layer_direction" | "bottom_layer_direction" => "° (−1 = automatico)",
                                        "adaptive_infill_interior_density" => "1–100%",
                                        "lightning_overhang_angle" | "lightning_prune_angle" | "lightning_straightening_angle" => "5–85°",
                                        "ironing_angle" | "bridge_angle" | "internal_bridge_angle" => "°",
                                        "bridge_flow" | "internal_bridge_flow" => "×",
                                        "small_perimeter_speed"|"small_support_perimeter_speed"|"internal_bridge_speed"|"scarf_joint_speed"|
                                        "overhang_1_4_speed"|"overhang_2_4_speed"|"overhang_3_4_speed"|"overhang_4_4_speed"=>"mm/s o %",
                                        "filament_ironing_flow"=>"% o nil",
                                        "filament_ironing_speed"=>"mm/s o nil",
                                        "filament_ironing_spacing"|"filament_ironing_inset"=>"mm o nil",
                                        k if k.ends_with("_speed")=>"mm/s",
                                        k if k.ends_with("_flow_ratio")=>"×",
                                        "fill_multiline" => "1–10",
                                        "infill_direction"
                                        | "solid_infill_direction"
                                        | "lateral_lattice_angle_1"
                                        | "lateral_lattice_angle_2"
                                        | "infill_overhang_angle" => "°",
                                        "infill_shift_step" | "infill_lock_depth"
                                        | "skin_infill_depth" => "mm",
                                        k if k.ends_with("line_width")
                                            || k == "infill_combination_max_layer_height" =>
                                        {
                                            "mm o % dell’ugello"
                                        }
                                        _ => "%",
                                    };
                                    u.small(units);
                                }
                            }
                            !u.small_button("−")
                                .on_hover_text("Eredita dal profilo")
                                .clicked()
                        })
                        .inner
                    });
                    ui::ComboBox::from_id_salt("range-key")
                        .selected_text("Aggiungi opzione")
                        .show_ui(u, |u| {
                            for (name, keys) in [("Pareti",LayerRange::WALL_OPTIONS), ("Materiali",&LayerRange::MATERIAL_OPTIONS[..]), ("Profondità del colore",&LayerRange::PAINT_OPTIONS[..]), ("Correzione degli sbalzi",LayerRange::OVERHANG_OPTIONS), ("Fori poligonali",LayerRange::HOLE_OPTIONS), ("Riempimento",LayerRange::INFILL_OPTIONS), ("Superfici e stiratura", LayerRange::SURFACE_OPTIONS), ("Velocità e flusso", LayerRange::MOTION_OPTIONS)] {
                                if keys.iter().all(|&key|r.options.contains_key(key)) {continue;}
                                u.strong(name);
                                for &key in keys {
                                    if !r.options.contains_key(key) && u.selectable_label(false,key).clicked() {
                                        r.options.insert(key.into(),initial(session,key));
                                    }
                                }
                            }
                        });
                    if r.options.keys().any(|k|LayerRange::PAINT_OPTIONS.contains(&k.as_str())) {
                        u.small(PAINT_HELP);
                    }
                    if r.options.keys().any(|k|LayerRange::MATERIAL_OPTIONS.contains(&k.as_str())) {
                        u.small("Il piano materiali usa i numeri dei filamenti da 1 in poi. Zero eredita la scelta del profilo. La simulazione G-code resta a utensile singolo.");
                    }
                    if !session.other_ratios() && r.options.keys().any(|k| matches!(k.as_str(),
                        "outer_wall_flow_ratio"|"inner_wall_flow_ratio"|"sparse_infill_flow_ratio"|"internal_solid_infill_flow_ratio"|
                        "gap_fill_flow_ratio"|"overhang_flow_ratio"|"first_layer_flow_ratio")){
                        u.small("Per applicare i rapporti di flusso aggiuntivi attiva set_other_flow_ratios nel profilo generale.");
                    }
                    if !session.small_area().enabled && r.options.get("small_area_infill_flow_compensation").is_some_and(|v| matches!(v.as_str(),"1"|"true")) {
                        u.small("Attiva la compensazione delle piccole aree anche nel profilo generale.");
                    }
                    u.separator();
                });
            }
        });
    if let Some(i) = remove {
        ranges.remove(i);
    }
    if u.add_enabled(
        ranges.len() < MAX_RANGES,
        ui::Button::new("Aggiungi intervallo"),
    )
    .clicked()
    {
        let start = ranges.last().map_or(0., |r| r.end).clamp(0., top);
        ranges.push(LayerRange {
            start: if start < top { start } else { 0. },
            end: top,
            height: session.settings().height,
            ..Default::default()
        });
    }
    if u.button("Applica intervalli").clicked() {
        session.set_layer_ranges(ranges.clone())?;
        *draft = None;
        return Ok(true);
    }
    if u.button("Scarta modifiche").clicked() {
        *draft = None;
    }
    Ok(false)
}
