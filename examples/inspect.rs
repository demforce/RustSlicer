use orca_rust_core::{
    job::{Job, Settings},
    mesh::Mesh,
    slice::Volume,
};
use std::io::Read;
fn inspect() -> Result<(), String> {
    let input = std::env::args_os()
        .nth(1)
        .ok_or("Uso: cargo run --example inspect -- <file.stl>")?;
    let file = std::fs::File::open(input).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Serve un file STL regolare.".into());
    }
    let mut buffer = Vec::new();
    file.take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    let mesh = Mesh::from_stl(&buffer)?;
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
    let job = Job::prepare(&mesh, settings)?;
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
