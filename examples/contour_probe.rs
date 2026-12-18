#[path = "../tests/support/polygons.rs"]
mod polygons;

use orca_rust_core::{
    mesh::Mesh,
    process::{Order, Plate},
};
use std::{fs, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args_os()
        .nth(1)
        .ok_or("Usage: contour_probe <output-dir>")?;
    let dir = Path::new(&dir);
    fs::create_dir_all(dir)?;
    for (name, parts) in polygons::models() {
        if ["elbow", "ring", "islands"].contains(&name) {
            fs::write(dir.join(format!("{name}.stl")), polygons::stl(&parts))?;
        }
    }
    for name in ["elbow", "ring", "islands"] {
        let mesh = Mesh::from_stl(&fs::read(dir.join(format!("{name}.stl")))?)?;
        let p = Plate {
            width: 0.4,
            height: 0.2,
            walls: 3,
            precise: false,
            order: Order::Inside,
            polyholes: false,
            ..Default::default()
        };
        let plan = p.slice(Some(&mesh))?;
        fs::write(dir.join(format!("{name}.workshop.gcode")), plan.gcode()?)?;
        println!(
            "{name} layers={} extrusion_segments={}",
            plan.layers.len(),
            plan.layers
                .iter()
                .flat_map(|l| &l.lines)
                .filter(|m| m.filament > 0.0)
                .count()
        );
    }
    Ok(())
}
