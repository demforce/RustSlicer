//! Internal helper for scripts/a1_compare.py. Stdout contains only the model.
use orca_rust_core::{
    job::{Job, Settings},
    machine::BAMBU,
    mesh::Mesh,
};
use std::io::Read;

fn main() -> Result<(), String> {
    let path = std::env::args_os().nth(1).ok_or("Serve uno STL.")?;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buffer = Vec::new();
    file.take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    let mesh = Mesh::from_stl(&buffer)?;
    let position = std::array::from_fn(|axis| {
        let coords = mesh.triangles().iter().flatten().map(|p| p[axis]);
        let low = coords.clone().fold(f64::INFINITY, f64::min);
        let high = coords.fold(f64::NEG_INFINITY, f64::max);
        128. - (low + high) / 2.
    });
    let job = Job::prepare(
        &mesh,
        Settings {
            volume: BAMBU[0].volume,
            position,
            height: 0.2,
            width: 0.4,
        },
    )?;
    let config =
        std::io::read_to_string(std::io::stdin().take(1024 * 1024)).map_err(|e| e.to_string())?;
    print!("{}", job.a1_planar_body(&config)?);
    Ok(())
}
