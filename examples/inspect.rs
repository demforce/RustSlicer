use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::{Model, SeamBox, SeamTarget},
    profile::{Profile, supported},
    slice::Volume,
    walls::WallSettings,
};
use std::io::Read;
fn inspect() -> Result<(), String> {
    let input = std::env::args_os()
        .nth(1)
        .ok_or("Uso: cargo run --example inspect -- <file.stl|file.3mf>")?;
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
        eprintln!("3MF: geometria e giunzioni importate. Profilo di stampa incorporato ignorato.");
    }
    let mut boxes = Vec::new();
    let mut export = None;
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
    let mut profile = Profile::default();
    let mut changes = Vec::new();
    let mut center = false;
    let mut arrange = false;
    let mut explicit_z = false;
    let mut explicit_xy = false;
    let mut args = std::env::args_os().skip(2);
    while let Some(flag) = args.next() {
        let flag = flag
            .to_str()
            .and_then(|f| f.strip_prefix("--"))
            .ok_or("Opzione non valida")?;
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
            "arrange" => {
                arrange = match value.as_str() {
                    "0" => false,
                    "1" => true,
                    _ => return Err("Per --arrange usa 0 o 1.".into()),
                };
                continue;
            }
            "export_3mf" => {
                if export.replace(value).is_some() {
                    return Err("Specifica un solo file 3MF di uscita.".into());
                }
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
            "profile" => {
                let text = std::fs::read_to_string(value).map_err(|e| e.to_string())?;
                profile = Profile::from_json(&text)?;
                continue;
            }
            "walls" => "wall_loops",
            "density" => "sparse_infill_density",
            "angle" => "infill_direction",
            "top" => "top_shell_layers",
            "bottom" => "bottom_shell_layers",
            "pattern" => "sparse_infill_pattern",
            key if supported(key) => key,
            _ => return Err(format!("Opzione non supportata: {key}")),
        };
        changes.push((key.to_owned(), value));
    }
    for (key, value) in changes {
        profile.put(&key, &value);
    }
    let (motion, inactive) = profile.apply(&mut settings, &mut process, &mut walls)?;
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
    if !explicit_z && position.is_none() {
        pose.object[2] = motion.preferred_orientation;
    }
    if (center && arrange) || ((center || arrange) && explicit_xy) {
        return Err(
            "Scegli una sola opzione tra --center-on-bed, --arrange 1 e posizione XY esplicita."
                .into(),
        );
    }
    let placed = mesh.oriented(pose)?;
    if arrange {
        settings.position =
            motion.arranged_position(placed.as_ref().unwrap_or(&mesh), settings.volume);
    } else if center {
        settings.position = motion.bed.centered(
            placed.as_ref().unwrap_or(&mesh),
            settings.volume,
            motion.material.scale()[0],
        );
    }
    if let Some(path) = export {
        mesh.save_3mf(std::path::Path::new(&path), pose, settings.position)?;
        eprintln!("Salvato {path} con geometria e giunzioni, senza profili o G-code.");
        return Ok(());
    }
    let job = Job::prepare_profile(
        placed.as_ref().unwrap_or(&mesh),
        settings,
        process,
        walls,
        motion,
    )?;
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
    print!("{}", job.simulation_gcode());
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
