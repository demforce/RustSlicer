//! Slice a local plate manifest with explicit XY translations.
use orca_rust_core::{
    job::{
        Process, Settings,
        plate::{Instance, Plate},
    },
    mesh::Model,
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use std::{io::Read, path::Path};

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Serve un file regolare.".into());
    }
    let mut buffer = vec![];
    file.take(limit + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    if buffer.len() as u64 > limit {
        return Err("File troppo grande.".into());
    }
    Ok(buffer)
}

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or("Uso: plate piatto.json [--report]")?;
    let report = match args.next() {
        None => false,
        Some(a) if a == "--report" && args.next().is_none() => true,
        _ => return Err("Opzione sconosciuta.".into()),
    };
    let path = Path::new(&path);
    let json: serde_json::Value =
        serde_json::from_slice(&read(path, 2 * 1024 * 1024)?).map_err(|e| e.to_string())?;
    let objects = json["objects"]
        .as_array()
        .filter(|v| (1..=64).contains(&v.len()))
        .ok_or("Indica da 1 a 64 oggetti in objects.")?;
    let profile = if let Some(v) = json.get("profile") {
        Profile::from_json(&v.to_string())?
    } else {
        Profile::default()
    };
    let mut settings = Settings {
        volume: Volume {
            x: 220.,
            y: 220.,
            z: 250.,
        },
        position: [0.; 2],
        height: 0.2,
        width: 0.4,
    };
    let mut process = Process::default();
    let mut walls = WallSettings::default();
    let (mut motion, inactive) = profile.apply(&mut settings, &mut process, &mut walls)?;
    if !inactive.is_empty() {
        eprintln!("Opzioni inattive: {}", inactive.join(", "));
    }
    if motion.details.manual_filament_conflict() {
        return Err("Filamento incompatibile con l’estrusore 1.".into());
    }
    let mut placed = vec![];
    let mut faces = 0;
    for o in objects {
        let file = path
            .parent()
            .unwrap()
            .join(o["file"].as_str().ok_or("Manca il percorso file.")?);
        let position: [f64; 2] = serde_json::from_value(o["position"].clone())
            .map_err(|_| "Indica la traslazione position in millimetri [X,Y].")?;
        let Model {
            mesh,
            mut pose,
            position: original,
        } = Model::from_file_bytes(&read(&file, 64 * 1024 * 1024)?, &file)?;
        faces += mesh.face_count();
        if faces > 500_000 {
            return Err("Troppi triangoli sul piatto.".into());
        }
        if original.is_none() {
            pose.object[2] = motion.preferred_orientation;
        }
        if let Some(angle) = o.get("rotate") {
            pose.object[2] = angle.as_f64().ok_or("Angolo non valido.")?;
        }
        let mesh = mesh.oriented(pose)?.unwrap_or(mesh);
        placed.push((mesh, position));
    }
    let parts: Vec<_> = placed
        .iter()
        .map(|(mesh, position)| Instance {
            mesh,
            position: *position,
        })
        .collect();
    if report && let Some(materials) = json.get("materials") {
        motion.bind_materials(materials)?;
    }
    let plate = Plate::prepare(&parts, settings, process, walls, motion)?;
    if report && let Some(materials) = json.get("materials") {
        let plans = plate
            .passes()
            .iter()
            .map(|job| job.material_plan(materials))
            .collect::<Result<Vec<_>, _>>()?;
        let mut output = plate.report();
        output["materials"] = serde_json::Value::Array(plans);
        println!("{output}");
    } else if report {
        println!("{}", plate.report())
    } else {
        print!("{}", plate.simulation_gcode())
    }
    Ok(())
}
fn main() {
    if let Err(why) = run() {
        eprintln!("{why}");
        std::process::exit(1)
    }
}
