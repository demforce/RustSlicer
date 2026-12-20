use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::{Model, OrientMode, SeamBox, SeamTarget},
    profile::{ConflictChoice, Profile, supported},
    slice::Volume,
    walls::WallSettings,
};
use std::{io::Read, path::Path};
fn inspect() -> Result<(), String> {
    let input = std::env::args_os()
        .nth(1)
        .ok_or("Uso: cargo run --example inspect -- <file.stl|file.3mf>")?;
    if input == "--heads" {
        let path = std::env::args_os()
            .nth(2)
            .ok_or("Indica un profilo JSON.")?;
        let mut profile =
            Profile::from_json(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)?;
        if let Some(mode) = std::env::args().nth(3) {
            profile.put("imex_parallel_mode", &mode);
        }
        println!(
            "{}",
            profile
                .head_plan(Volume {
                    x: 220.,
                    y: 220.,
                    z: 250.
                })?
                .report()
        );
        return Ok(());
    }
    if input == "--integrations" {
        let path = std::env::args_os()
            .nth(2)
            .ok_or("Indicare il percorso del profilo JSON.")?;
        let profile =
            Profile::from_json(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)?;
        println!("{}", profile.integrations()?.report());
        return Ok(());
    }
    if input == "--list-options" {
        use orca_rust_core::profile::{CATALOG, Details};
        for row in CATALOG.lines() {
            let (key, _) = row.split_once('\t').unwrap();
            let status = if orca_rust_core::profile::presets::supports(key) {
                "preset"
            } else if orca_rust_core::profile::resin::metadata(key)
                || orca_rust_core::profile::integrations::supports(key)
                || Details::supports(key)
                    && !key.starts_with("extruder_clearance_")
                    && !matches!(
                        key,
                        "print_sequence"
                            | "combine_brims"
                            | "nozzle_height"
                            | "enable_prime_tower"
                            | "prime_tower_brim_width"
                            | "prime_tower_width"
                            | "wipe_tower_cone_angle"
                            | "wipe_tower_extra_rib_length"
                            | "wipe_tower_rib_width"
                            | "wipe_tower_rotation_angle"
                            | "wipe_tower_type"
                            | "wipe_tower_wall_type"
                            | "wipe_tower_x"
                            | "wipe_tower_y"
                            | "thumbnails"
                            | "machine_load_filament_time"
                            | "thumbnails_format"
                            | "use_3mf"
                            | "best_object_pos"
                            | "timelapse_type"
                            | "farthest_point_timelapse"
                            | "wrapping_detection_layers"
                            | "enable_wrapping_detection"
                    )
            {
                "profile"
            } else if supported(key) {
                "active"
            } else {
                "inactive"
            };
            println!("{row}\t{status}");
        }
        return Ok(());
    }
    let file = std::fs::File::open(&input).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Serve un file STL o 3MF regolare.".into());
    }
    let mut buffer = Vec::new();
    file.take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    let Model {
        mut mesh,
        mut pose,
        position,
    } = Model::from_file_bytes(&buffer, std::path::Path::new(&input))?;
    if position.is_some() {
        eprintln!(
            "Importate geometria e annotazioni del 3MF. Preset di stampa incorporati ignorati."
        );
    }
    let mut boxes = Vec::new();
    let mut export = None;
    let mut ranges = mesh.layer_ranges().to_vec();
    let mut brushes = Vec::new();
    let mut adaptive = None;
    let mut smoothing = None;
    let mut keep_min = false;
    let mut settings = Settings {
        volume: Volume {
            x: 220.,
            y: 220.,
            z: 250.,
        },
        position: position.unwrap_or_default(),
        height: 0.2,
        width: 0.4,
    };
    let mut process = Process::default();
    let mut walls = WallSettings::default();
    let mut resin = false;
    let mut mask_layer = None;
    let mut materials = None;
    let mut profile = Profile::default();
    let mut simulation_dir = None;
    let mut library: Option<orca_rust_core::profile::PresetLibrary> = None;
    let mut a1 = false;
    let mut refresh = false;
    let mut auto_printer = false;
    let mut shared = false;
    let mut corrections = Vec::new();
    let mut switch = None;
    let mut changes = Vec::new();
    let mut center = false;
    let mut arrange = false;
    let mut orient = None;
    let mut manual_rotation = false;
    let mut explicit_z = false;
    let mut explicit_xy = false;
    let mut args = std::env::args_os().skip(2);
    while let Some(flag) = args.next() {
        let flag = flag
            .to_str()
            .and_then(|f| f.strip_prefix("--"))
            .ok_or("Opzione non valida")?;
        if flag == "sla-plan" {
            resin = true;
            continue;
        }
        if flag == "bambu-a1" {
            if library.is_some() {
                return Err("Indica un solo catalogo prima di --preset-library.".into());
            }
            library = Some(orca_rust_core::profile::PresetLibrary::bambu_a1()?);
            a1 = true;
            continue;
        }
        if flag == "shared-filaments" {
            shared = true;
            continue;
        }
        if flag == "auto-printer" {
            auto_printer = true;
            continue;
        }
        if flag == "refresh-presets" {
            refresh = true;
            continue;
        }
        if flag == "center-on-bed" {
            center = true;
            continue;
        }
        let (key, value) = match flag.split_once('=') {
            Some((name, v)) => (name, v.to_owned()),
            None => (
                flag,
                args.next()
                    .and_then(|s| s.into_string().ok())
                    .ok_or("Valore mancante")?,
            ),
        };
        let name = key.replace('-', "_");
        explicit_z |= name == "rotate";
        manual_rotation |= matches!(
            name.as_str(),
            "rotate_x" | "rotate_y" | "rotate" | "instance_rotation"
        );
        explicit_xy |= matches!(name.as_str(), "position_x" | "position_y");
        let coordinate = match name.as_str() {
            "position_x" => Some(&mut settings.position[0]),
            "position_y" => Some(&mut settings.position[1]),
            "rotate_x" => Some(&mut pose.object[0]),
            "rotate_y" => Some(&mut pose.object[1]),
            "rotate" => Some(&mut pose.object[2]),
            "instance_rotation" => Some(&mut pose.instance_z),
            _ => None,
        };
        if let Some(target) = coordinate {
            *target = value
                .parse()
                .map_err(|_| format!("Valore non valido per {key}"))?;
            continue;
        }
        let key = match name.as_str() {
            "sla_mask_layer" => {
                mask_layer = Some(
                    value
                        .parse::<usize>()
                        .map_err(|_| "Numero di strato SLA non valido.")?,
                );
                continue;
            }
            "orient" => {
                orient = match value.as_str() {
                    "0" => None,
                    "1" => Some(OrientMode::Automatic),
                    "area" => Some(OrientMode::Area),
                    "volume" => Some(OrientMode::Volume),
                    _ => return Err("Per --orient usa 0, 1, area o volume.".into()),
                };
                continue;
            }
            "arrange" => {
                arrange = match value.as_str() {
                    "0" => false,
                    "1" => true,
                    _ => return Err("Per --arrange usa 0 o 1.".into()),
                };
                continue;
            }
            "simulation_dir" => {
                if !Path::new(&value).is_dir() || simulation_dir.replace(value).is_some() {
                    return Err("Indica una sola cartella di destinazione esistente.".into());
                }
                continue;
            }
            "adaptive_layer_height" => {
                adaptive = Some(
                    value
                        .parse::<f64>()
                        .map_err(|_| "Usa un fattore di qualità da 0 a 1.")?,
                );
                continue;
            }
            "smooth_layer_height" => {
                smoothing = Some(
                    value
                        .parse::<usize>()
                        .map_err(|_| "Usa un raggio intero da 1 a 10.")?,
                );
                continue;
            }
            "keep_min" => {
                keep_min = match value.as_str() {
                    "0" => false,
                    "1" => true,
                    _ => return Err("Per --keep-min usa 0 o 1.".into()),
                };
                continue;
            }
            "layer_range" => {
                if value == "off" {
                    ranges.clear();
                } else {
                    ranges.push(value.parse()?);
                }
                continue;
            }
            "height_brush" => {
                brushes.push(value.parse()?);
                continue;
            }
            "layer_height_profile" => {
                mesh.set_layer_height_profile(if value == "off" {
                    None
                } else {
                    Some(value.parse()?)
                });
                continue;
            }
            "export_3mf" => {
                if export.replace(value).is_some() {
                    return Err("Specifica un solo file 3MF di uscita.".into());
                }
                continue;
            }
            "paint_color" => {
                let input: std::collections::BTreeMap<usize, serde_json::Value> =
                    serde_json::from_slice(&std::fs::read(value).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let mut map = mesh.filament_map().clone();
                for (face, value) in input {
                    if face >= mesh.face_count() {
                        return Err("Indice della faccia fuori dai limiti del modello.".into());
                    }
                    if let Some(code) = value.as_str() {
                        map.set_code(face, code)?;
                    } else {
                        map.set(
                            face,
                            value
                                .as_u64()
                                .and_then(|x| x.try_into().ok())
                                .ok_or("Numero di filamento non valido.")?,
                        )?;
                    }
                }
                mesh.set_filament_paint(map)?;
                continue;
            }
            "support_paint" | "fuzzy_skin_paint" => {
                use orca_rust_core::mesh::PaintTarget;
                let target = if name == "support_paint" {
                    PaintTarget::Support
                } else {
                    PaintTarget::FuzzySkin
                };
                let paint = mesh.read_facet_paint(target, std::path::Path::new(&value))?;
                mesh.set_facet_paint(target, paint)?;
                continue;
            }
            "seam_paint" => {
                let paint = mesh.read_seam_paint(std::path::Path::new(&value))?;
                mesh.set_seam_paint(paint)?;
                continue;
            }
            "seam_center" | "seam_left" | "seam_right" | "seam_enforced" | "seam_blocked"
            | "seam_neutral" => {
                let target = match name.as_str() {
                    "seam_left" => SeamTarget::Left,
                    "seam_right" => SeamTarget::Right,
                    "seam_enforced" => SeamTarget::Enforced,
                    "seam_blocked" => SeamTarget::Blocked,
                    "seam_neutral" => SeamTarget::Neutral,
                    _ => SeamTarget::Center,
                };
                let coords = value
                    .split(',')
                    .map(|s| s.trim().parse::<f64>())
                    .collect::<Result<Vec<_>, _>>()
                    .unwrap_or_default();
                let &[a, b, c, x, y, z] = coords.as_slice() else {
                    return Err(format!("Per {key} specifica xmin,ymin,zmin,xmax,ymax,zmax"));
                };
                boxes.push(SeamBox {
                    min: [a, b, c],
                    max: [x, y, z],
                    target,
                });
                continue;
            }
            "switch_printer" => {
                switch = Some(value);
                continue;
            }
            "preset_vendor" => {
                if library.is_some() {
                    return Err("Indica un solo catalogo prima di --preset-library.".into());
                }
                library = Some(orca_rust_core::profile::PresetLibrary::from_vendor(&value)?);
                continue;
            }
            "preset_library" => {
                let text = std::fs::read_to_string(&value).map_err(|e| format!("{value}: {e}"))?;
                library.get_or_insert_default().add_json(&text)?;
                continue;
            }
            "material_plan" => {
                let text = std::fs::read_to_string(value).map_err(|e| e.to_string())?;
                materials = Some(
                    serde_json::from_str(&text).map_err(|e| format!("Profilo materiali: {e}"))?,
                );
                continue;
            }
            "profile" => {
                let text = std::fs::read_to_string(value).map_err(|e| e.to_string())?;
                profile = Profile::from_json(&text)?;
                continue;
            }
            "resolve_conflict" => {
                corrections.push(match value.as_str() {
                    "firmware" => ConflictChoice::Firmware,
                    "wipe" => ConflictChoice::Wipe,
                    "relative" => ConflictChoice::Relative,
                    "fan-defaults" => ConflictChoice::FanDefaults,
                    "fan-cap" => ConflictChoice::FanCap,
                    "bed-height" => ConflictChoice::BedHeight,
                    "layer-fit" => ConflictChoice::LayerFit,
                    "shrink-z-default" => ConflictChoice::ShrinkZDefault,
                    "shrink-z-xy" => ConflictChoice::ShrinkZFromXY,
                    "bed-first" => ConflictChoice::BedFirst,
                    "support-current"=>ConflictChoice::SupportCurrent,
                    "cut-default" => ConflictChoice::CutDefault,
                    "absolute" => ConflictChoice::Absolute,
                    _ => {
                        return Err(
                            "Usa --resolve-conflict firmware, wipe, relative, absolute, fan-defaults, fan-cap, cut-default, bed-height, layer-fit, shrink-z-default, shrink-z-xy, bed-first o support-current.".into(),
                        );
                    }
                });
                continue;
            }
            "walls" => "wall_loops",
            "density" => "sparse_infill_density",
            "angle" => "infill_direction",
            "top" => "top_shell_layers",
            "bottom" => "bottom_shell_layers",
            "pattern" => "sparse_infill_pattern",
            key if orca_rust_core::profile::integrations::supports(key)
                && !matches!(key, "plugins" | "post_process" | "slicing_pipeline_plugin") =>
            {
                return Err(format!("Impostare {key} nel file JSON tramite --profile."));
            }
            key if supported(key) => key,
            _ => return Err(format!("Opzione non supportata: {key}")),
        };
        changes.push((key.to_owned(), value));
    }
    if shared {
        library
            .as_mut()
            .ok_or("Indica --preset-vendor.")?
            .set_shared_filaments(true)?;
    }
    if auto_printer
        && (resin || mask_layer.is_some() || refresh || switch.is_some() || library.is_none())
    {
        return Err(
            "--auto-printer richiede una libreria di preset FFF e una nuova selezione.".into(),
        );
    }
    if resin || mask_layer.is_some() {
        if !corrections.is_empty()
            || resin && mask_layer.is_some()
            || arrange
            || orient.is_some()
            || explicit_xy
            || refresh
            || switch.is_some()
            || library.is_some()
            || materials.is_some()
            || simulation_dir.is_some()
            || export.is_some()
            || !boxes.is_empty()
        {
            return Err("Usa --sla-plan o --sla-mask-layer N separatamente con un modello centrato e un profilo piatto.".into());
        }
        for (key, value) in changes {
            profile.put(&key, &value);
        }
        let placed = mesh.oriented(pose)?;
        let plan = profile.resin_plan(placed.as_ref().unwrap_or(&mesh), mask_layer)?;
        eprintln!(
            "Anteprima SLA di un solido centrato. Supporti stimati. Nessun foro di drenaggio automatico."
        );
        if let Some(keys) = plan.report["ignored"].as_array()
            && !keys.is_empty()
        {
            eprintln!("Chiavi ignorate nel piano SLA: {}", plan.report["ignored"]);
        }
        if let Some(mask) = plan.mask {
            use image::ImageEncoder;
            image::codecs::png::PngEncoder::new(std::io::stdout().lock())
                .write_image(
                    &mask,
                    mask.width(),
                    mask.height(),
                    image::ExtendedColorType::L8,
                )
                .map_err(|e| e.to_string())?;
        } else {
            println!(
                "{}",
                serde_json::to_string_pretty(&plan.report).map_err(|e| e.to_string())?
            );
        }
        return Ok(());
    }
    if refresh || switch.is_some() {
        let lib = library
            .as_ref()
            .ok_or("Serve --preset-library per aggiornare il progetto.")?;
        if refresh {
            profile = lib.refresh(&profile)?;
        }
        if let Some(target) = switch {
            profile = lib.switch_printer(&profile, &target)?;
        }
        for (key, value) in changes {
            profile.edit_project(&key, &serde_json::Value::String(value).to_string())?;
        }
    } else {
        for (key, value) in changes {
            profile.put(&key, &value);
        }
        if let Some(library) = library {
            if auto_printer {
                let chosen = library.auto_printer(&profile)?;
                eprintln!("Stampante selezionata: {}", chosen.name);
                profile.put("printer_settings_id", &chosen.name);
                if let Some(material) = chosen.filament {
                    eprintln!("Filamento selezionato: {material}");
                    profile.put("filament_settings_id", &material);
                }
            }
            if a1
                && !auto_printer
                && ["printer_settings_id", "printer_model", "printer_variant"]
                    .iter()
                    .all(|key| profile.value(key).is_none())
            {
                profile.put(
                    "printer_settings_id",
                    orca_rust_core::profile::PresetLibrary::A1_STANDARD,
                );
            }
            profile = library.resolve(&profile)?;
        }
    }
    for choice in corrections {
        profile.resolve_conflict(choice)?;
        eprintln!("Correzione profilo: {}", choice.label());
    }
    let (mut motion, inactive) = profile.apply(&mut settings, &mut process, &mut walls)?;
    for warning in motion.details.preset_warnings() {
        eprintln!("Avviso preset: {warning}");
    }
    for (name, value) in motion.details.entries() {
        eprintln!("Profilo {name} = {}", value.join(", ").escape_default());
    }
    if motion.details.hardness() > 0 {
        eprintln!("Durezza ugello: {} HRC", motion.details.hardness());
    }
    if !inactive.is_empty() {
        eprintln!(
            "Chiavi senza effetto sulla simulazione: {}",
            inactive.join(", ")
        );
    }
    if !boxes.is_empty() {
        boxes.extend(mesh.seam_boxes().map(|(spec, _)| spec));
        mesh.set_seam_boxes(&boxes)?;
    }
    if let Some(mode) = orient {
        if manual_rotation {
            return Err("Usa --orient separatamente dalle rotazioni manuali.".into());
        }
        let choice = motion.auto_orientation(&mesh, mode)?;
        pose = choice.pose;
        eprintln!(
            "Orientamento {:?}, asse {:?}, costo {:.8}, appoggio {:.6}, sbalzi {:.6}, {} direzioni",
            mode, choice.up, choice.cost, choice.bottom, choice.overhang, choice.candidates
        );
    } else if !explicit_z && position.is_none() {
        pose.object[2] = motion.preferred_orientation;
    }
    if (center && arrange) || ((center || arrange) && explicit_xy) {
        return Err(
            "Scegli una sola opzione tra --center-on-bed, --arrange 1 e posizione XY esplicita."
                .into(),
        );
    }
    mesh.set_layer_ranges(ranges)?;
    let mut placed = mesh.oriented(pose)?;
    if keep_min && smoothing.is_none() {
        return Err("Per --keep-min serve --smooth-layer-height.".into());
    }
    if adaptive.is_some() || smoothing.is_some() || !brushes.is_empty() {
        let limits = motion.variable_heights(settings, process, walls);
        let target = placed.as_ref().unwrap_or(&mesh);
        let first = if motion.support.raft_layers > 0 {
            settings.height
        } else {
            motion.first_height.unwrap_or(settings.height)
        };
        let mut curve = match adaptive {
            Some(quality) => {
                limits.adaptive(target, first, settings.height, walls.nozzle, quality)?
            }
            None => match target
                .layer_height_profile()
                .filter(|p| p.matches(target.height(), first))
            {
                Some(profile) => profile.clone(),
                None => target.range_profile(first, settings.height)?,
            },
        };
        if let Some(radius) = smoothing {
            curve = limits.smooth(&curve, settings.height, walls.nozzle, radius, keep_min)?;
        }
        for brush in brushes {
            if let Some(edited) =
                limits.paint(&curve, target, settings.height, walls.nozzle, brush)?
            {
                curve = edited;
            }
        }
        if let Some(target) = &mut placed {
            target.set_layer_height_profile(Some(curve.clone()));
        }
        mesh.set_layer_height_profile(Some(curve));
    }
    if arrange {
        settings.position =
            motion.try_arranged_position(placed.as_ref().unwrap_or(&mesh), settings.volume)?;
    } else if center {
        settings.position = motion.bed.centered(
            placed.as_ref().unwrap_or(&mesh),
            settings.volume,
            motion.material.scale()[0],
        );
    }
    if let Some(path) = export {
        mesh.save_3mf(std::path::Path::new(&path), pose, settings.position)?;
        eprintln!("Salvato {path} con geometria e annotazioni, senza preset di stampa o G-code.");
        return Ok(());
    }
    if let Some(plan) = &materials {
        motion.bind_materials(plan)?;
    }
    let job = Job::prepare_profile(
        placed.as_ref().unwrap_or(&mesh),
        settings,
        process,
        walls,
        motion,
    )?;
    if materials.is_some() && (export.is_some() || simulation_dir.is_some()) {
        return Err("Il piano materiali richiede una chiamata separata dalle esportazioni.".into());
    }
    if let Some(profile) = materials {
        let plan = job.material_plan(&profile)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    if let Some(t) = job.tower_preview() {
        eprintln!(
            "Torre stimata {:.4} × {:.4} mm · bordo {:.4} mm · dislivello massimo {:.4} mm",
            t.width, t.depth, t.brim, t.allowed_rise
        );
    }
    if let Some(message) = job.warning() {
        eprintln!("{message}");
    }
    for role in [
        Role::Skirt,
        Role::Brim,
        Role::OuterWall,
        Role::InnerWall,
        Role::Gap,
        Role::Ironing,
        Role::Support,
        Role::SupportInterface,
        Role::SupportIroning,
        Role::Sparse,
        Role::Bridge,
        Role::Overhang,
        Role::InternalBridge,
        Role::Top,
        Role::Bottom,
        Role::Solid,
        Role::Travel,
        Role::Wipe,
        Role::SeamEntry,
        Role::SeamExit,
    ] {
        eprintln!("{}: {:.2} mm", role.label(), job.distance(role));
    }
    eprintln!("Strati simulati = {}", job.layers().len());
    if job.reports_time() {
        let estimate = job.estimate();
        eprintln!("Durata stimata [s] = {:.6}", estimate.seconds);
        eprintln!("Costo totale = {:.6}", estimate.total_cost);
    }
    if let Some(dir) = simulation_dir {
        let name = job.suggested_filename(Path::new(&input))?;
        let path = Path::new(&dir).join(&name);
        job.save_simulation(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("Nome G-code = {name}");
    } else {
        if job.has_filename_format() {
            match job.suggested_filename(Path::new(&input)) {
                Ok(name) => eprintln!("Nome G-code = {name}"),
                Err(why) => eprintln!("Nome G-code non disponibile: {why}"),
            }
        }
        if job.uses_3mf() {
            eprintln!(
                "Per il pacchetto .gcode.3mf usa --simulation-dir. Su stdout viene scritto il G-code di simulazione."
            );
        }
        print!("{}", job.simulation_gcode());
    }
    Ok(())
}
fn main() -> std::process::ExitCode {
    match inspect() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
