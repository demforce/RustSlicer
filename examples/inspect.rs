use orca_rust_core::{job::Job, scene::Scene};
use std::io::Read;
fn inspect() -> Result<(), String> {
    let start = std::time::Instant::now();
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
    let scene = Scene::read(&buffer, "CLI")?;
    let mesh = scene.merged()?;
    let imported = start.elapsed();
    if let Some(target) = std::env::var_os("GEOMETRY_3MF") {
        use std::io::Write;
        let bytes = scene.export([0., 0.])?;
        std::fs::File::create_new(target)
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(|e| e.to_string())?;
    }
    let mut profile = orca_rust_core::profile::Profile::default();
    match std::env::args().nth(2).as_deref() {
        Some("a1") => profile = orca_rust_core::profile::Profile::a1_simulation(),
        Some("a1-adaptive") => {
            profile = orca_rust_core::profile::Profile::a1_simulation();
            profile.process.adaptive = true;
        }
        Some("classic") => profile.process = orca_rust_core::profile::Process::classic(),
        Some("gyroid") => profile.process.pattern = orca_rust_core::infill::Pattern::Gyroid,
        Some("grid") => profile.process.pattern = orca_rust_core::infill::Pattern::Grid,
        Some("tree") => profile.process.supports.mode = orca_rust_core::supports::Mode::Tree,
        Some("support") => profile.process.supports.mode = orca_rust_core::supports::Mode::Normal,
        None => {}
        _ => return Err("Processo sconosciuto".into()),
    }
    let mut settings = profile.settings();
    settings.position = mesh.centered_offset([settings.volume.x, settings.volume.y]);
    let job = Job::with_profile(&mesh, settings, profile)?;
    let planned = start.elapsed();
    let estimate = job.estimate();
    let stats = start.elapsed();
    eprintln!("{estimate:?}");
    print!("{}", job.simulation_gcode());
    eprintln!(
        "import={imported:?} plan={:?} estimate={:?} export={:?}",
        planned - imported,
        stats - planned,
        start.elapsed() - stats
    );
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
