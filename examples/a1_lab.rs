//! Offline regression artifacts only. Never connect to a printer.
use orca_rust_core::{
    job::{Settings, simulation::Simulation, toolpath::Extrusion},
    machine::BAMBU,
    mesh::Mesh,
    models::{Sample, Shape},
};
use std::{fs, path::PathBuf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Specifica una nuova cartella")?,
    );
    fs::create_dir(&dir)?;
    let machine = BAMBU[0].with_cad(true)?;
    let mut cases = Vec::new();
    if std::env::args_os()
        .nth(2)
        .is_some_and(|s| s == "--controls")
    {
        cases.push(("Diagonal".into(), Sample::default().stl()?));
        for (name, data) in [
            ("Cube", include_bytes!("../samples/cube.stl").as_slice()),
            ("Hole", include_bytes!("../samples/hole.stl").as_slice()),
            ("Ridge", include_bytes!("../samples/ridge.stl").as_slice()),
        ] {
            cases.push((name.to_owned(), data.to_vec()));
        }
        for (name, relief) in [("Flat", 0.), ("Gentle", 0.1)] {
            cases.push((
                name.to_owned(),
                Sample {
                    base: 2. - relief,
                    relief,
                    ..Default::default()
                }
                .stl()?,
            ));
        }
    }
    for shape in Shape::ALL {
        let sample = Sample {
            shape,
            ..Default::default()
        };
        cases.push((format!("{shape:?}"), sample.stl()?));
    }
    let sandwich = std::env::args_os().any(|arg| arg == "--sandwich");
    for (case, stl) in cases {
        fs::write(dir.join(format!("{case}.stl")), &stl)?;
        let mesh = Mesh::from_stl(&stl)?;
        let position = std::array::from_fn(|i| {
            let (lo, hi) = mesh
                .triangles()
                .iter()
                .flatten()
                .map(|p| p[i])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                    (lo.min(v), hi.max(v))
                });
            128. - (lo + hi) / 2.
        });
        let settings = Settings {
            volume: machine.volume,
            position,
            width: 0.4,
            height: 0.2,
        };
        let sim = if sandwich || std::env::args_os().any(|arg| arg == "--advanced") {
            use orca_rust_core::process::{Fill, Plate};
            let plate = if sandwich {
                Plate {
                    skins: 2,
                    fill: Fill::Grid,
                    density: 30.,
                    ..Plate::a1_cad()
                }
            } else {
                Plate {
                    walls: 1,
                    skins: 3,
                    density: 100.,
                    fill: if case == "Diagonal" {
                        Fill::Diagonal
                    } else {
                        Fill::Raster
                    },
                    ..Plate::a1_cad()
                }
            };
            Simulation::prepare_a1_process(&mesh, &plate, machine)?
        } else if case == "Diagonal" {
            Simulation::a1_diagonal_test(&mesh, settings)?
        } else {
            Simulation::prepare(&mesh, settings, Some(machine))?
        };
        for mode in [Extrusion::Projected, Extrusion::Spatial] {
            let output = sim.export_a1(mode)?;
            let name = format!("{case}-{mode:?}.experimental.gcode");
            let data = output.three_mf()?;
            let replay = Simulation::replay_a1(&data)?;
            if !replay.alerts().is_empty() || replay.layer_count() != sim.layer_count() {
                return Err(format!("Verifica del file {name} fallita").into());
            }
            println!(
                "{name} · {} layers · {} moves · {:.3} mm · {} alerts",
                replay.layer_count(),
                replay.steps().len(),
                output.report().filament_mm,
                replay.alerts().len()
            );
            fs::write(dir.join(&name), output.gcode())?;
            fs::write(dir.join(format!("{name}.3mf")), data)?;
        }
    }
    Ok(())
}
