//! Replay an unnumbered OrcaSlicer reference export for export_benchmark.py.
use orca_rust_core::{dynamics::Flavor, job::gcode::Estimate, profile::Motion};
use std::io::Read;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [option, path] = args.as_slice()
        && option == "--flush-matrix"
    {
        let profile = serde_json::from_slice(&std::fs::read(path)?)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&Estimate::flush_matrix(&profile)?)?
        );
        return Ok(());
    }
    let mut code = String::new();
    std::io::stdin().read_to_string(&mut code)?;
    match args.as_slice() {
        [] => println!("{:.6}", Estimate::motion_seconds(&Motion::default(), &code)),
        [option] if option == "--reprapfirmware" || option == "--klipper" => {
            let mut motion = Motion::default();
            motion.dynamics.flavor = if option == "--klipper" {
                Flavor::Klipper
            } else {
                // M203 axis limits are in mm/min for RepRapFirmware.
                Flavor::RepRapFirmware
            };
            println!("{:.6}", Estimate::motion_seconds(&motion, &code));
        }
        [option, path] if option == "--order" => {
            let profile = serde_json::from_slice(&std::fs::read(path)?)?;
            let layers:Vec<Vec<usize>>=serde_json::from_str(&code)?;
            println!("{}", serde_json::to_string_pretty(&Estimate::filament_order(&profile,&layers)?)?);
        }
        [option, path] if option == "--transitions" => {
            let profile = serde_json::from_slice(&std::fs::read(path)?)?;
            let report = Estimate::transitions(&profile, &code)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        _ => return Err("Uso: estimate [--reprapfirmware | --klipper | --transitions profilo.json] < riferimento.gcode oppure estimate --flush-matrix profilo.json o estimate --order profilo.json < strati.json".into()),
    }
    Ok(())
}
