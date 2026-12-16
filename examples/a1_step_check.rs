//! Replay an existing laboratory file using the private, registered A1 STEP mesh.
use orca_rust_core::{cad, job::simulation::Simulation};
use std::fs;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let head = args.next().ok_or("Specificare head.bin")?;
    cad::install_registered(&fs::read(head)?)?;
    let files: Vec<_> = args.collect();
    if files.is_empty() {
        return Err("Nessun file da verificare".into());
    }
    for path in files {
        let sim = Simulation::replay_a1(&fs::read(&path)?)?;
        println!(
            "{} | {} | {} layers | {} moves | {} alerts",
            std::path::Path::new(&path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            cad::label(),
            sim.layer_count(),
            sim.steps().len(),
            sim.alerts().len()
        );
        if let Some(alert) = sim.alerts().first() {
            return Err(alert.message.clone().into());
        }
    }
    Ok(())
}
