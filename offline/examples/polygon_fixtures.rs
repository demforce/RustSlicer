#[path = "../tests/support/polygons.rs"]
mod polygons;

fn main() -> std::io::Result<()> {
    let dir = std::path::PathBuf::from(
        std::env::args_os()
            .nth(1)
            .unwrap_or_else(|| "fixtures".into()),
    );
    std::fs::create_dir_all(&dir)?;
    let taper = polygons::Prism {
        outer: vec![[10., 14.89], [22., 14.81], [22., 15.19], [10., 15.11]],
        hole: vec![],
    };
    for (name, parts) in polygons::models()
        .into_iter()
        .chain([("taper", vec![taper])])
    {
        std::fs::write(dir.join(format!("{name}.stl")), polygons::stl(&parts))?;
    }
    for (name, recess) in [("step", false), ("recess", true)] {
        std::fs::write(
            dir.join(format!("{name}.stl")),
            polygons::terrace(recess, false),
        )?;
    }
    Ok(())
}
