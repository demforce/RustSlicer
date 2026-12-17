use orca_rust_core::{
    job::{Job, Settings},
    machine::BAMBU,
    scene::Scene,
    slice::Volume,
};
use std::io::Read;
fn inspect() -> Result<(), String> {
    if !std::env::args_os()
        .skip(1)
        .any(|s| s == "--non-planar" || s == "--classic")
    {
        return orca_rust_core::planar::cli::inspect_with(|bytes| {
            Scene::read(bytes, "Modello")?.merged()
        });
    }
    const USAGE: &str = "Uso: cargo run --example inspect -- <file.stl|file.3mf> [--classic | --non-planar [modello] [--max-drop mm]]";
    let mut args = std::env::args_os().skip(1).peekable();
    let input = args.next().ok_or(USAGE)?;
    let machine = match args.next() {
        Some(arg) if arg == "--classic" && args.next().is_none() => None,
        None => None,
        Some(arg) if arg == "--non-planar" => {
            let mut selected = BAMBU[0];
            if args.peek().is_some_and(|s| s != "--max-drop") {
                let name = args.next().unwrap();
                selected = *BAMBU
                    .iter()
                    .find(|m| name == m.name)
                    .ok_or("Modello Bambu Lab sconosciuto.")?;
            }
            if let Some(flag) = args.next() {
                if flag != "--max-drop" {
                    return Err(USAGE.into());
                }
                selected.max_drop = args
                    .next()
                    .ok_or(USAGE)?
                    .to_str()
                    .ok_or(USAGE)?
                    .parse()
                    .map_err(|_| USAGE)?;
                if args.next().is_some() {
                    return Err(USAGE.into());
                }
            }
            Some(selected)
        }
        _ => return Err(USAGE.into()),
    };
    let file = std::fs::File::open(input).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Serve un file regolare.".into());
    }
    let mut buffer = Vec::new();
    file.take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    let mesh = Scene::read(&buffer, "Modello")?.merged()?;
    let settings = Settings {
        volume: Volume {
            x: 220.,
            y: 220.,
            z: 250.,
        },
        position: [0., 0.],
        height: 0.2,
        width: 0.4,
    };
    let job = if let Some(machine) = machine {
        machine.prepare(&mesh, settings)?
    } else {
        Job::prepare(&mesh, settings)?
    };
    if let Some(c) = job.correction() {
        eprintln!(
            "Superficie modificata. Triangoli corretti {}, appiattiti {}. Riduzione Z massima {:.6} mm.",
            c.faces, c.flat, c.max_drop
        );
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
