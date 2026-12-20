//! Create or edit seam, support and fuzzy skin annotations from circular strokes in an orthographic
//! projection. Face IDs are one-based in the source mesh. Output is JSON or a new 3MF.
use orca_rust_core::mesh::{Model, PaintTarget, SeamBrush, SeamPaint};
use std::{io::Read, path::Path};

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or(
        "Uso: paint <file.stl|file.3mf> --plane=xz --enforce=x1,z1,x2,z2,raggio,faccia,...",
    )?;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Serve un file STL o 3MF regolare.".into());
    }
    let mut data = Vec::new();
    file.take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    let Model {
        mut mesh,
        pose,
        position,
    } = Model::from_bytes(&data)?;
    let mut export = None;
    let mut target = PaintTarget::Seam;
    let mut axes = [0, 2];
    for flag in args {
        let (key, value) = flag
            .to_str()
            .and_then(|s| s.split_once('='))
            .ok_or("Usa --opzione=valore.")?;
        let color = match key {
            "--export-3mf" => {
                if export.replace(value.to_owned()).is_some() {
                    return Err("Specifica un solo file 3MF di uscita.".into());
                }
                continue;
            }
            "--plane" => {
                axes = match value {
                    "xy" => [0, 1],
                    "xz" => [0, 2],
                    "yz" => [1, 2],
                    _ => return Err("Proiezioni ammesse: xy, xz, yz.".into()),
                };
                continue;
            }
            "--target" => {
                target = match value {
                    "seam" => PaintTarget::Seam,
                    "supports" => PaintTarget::Support,
                    "fuzzy-skin" => PaintTarget::FuzzySkin,
                    _ => return Err("Scegli seam, supports o fuzzy-skin.".into()),
                };
                continue;
            }
            "--seam-paint" | "--support-paint" | "--fuzzy-skin-paint" => {
                target = match key {
                    "--support-paint" => PaintTarget::Support,
                    "--fuzzy-skin-paint" => PaintTarget::FuzzySkin,
                    _ => PaintTarget::Seam,
                };
                let paint = mesh.read_facet_paint(target, Path::new(value))?;
                mesh.set_facet_paint(target, paint)?;
                continue;
            }
            "--enforce" => SeamPaint::Enforced,
            "--block" if target == PaintTarget::FuzzySkin => {
                return Err("Usa --enforce o --erase per la superficie ruvida.".into());
            }
            "--block" => SeamPaint::Blocked,
            "--erase" => SeamPaint::Clear,
            _ => return Err(format!("Opzione sconosciuta: {key}")),
        };
        let mut fields = value.split(',').map(str::trim);
        let mut coord = || {
            fields
                .next()
                .and_then(|s| s.parse::<f64>().ok())
                .ok_or("Pennello non valido.")
        };
        let brush = SeamBrush {
            from: [coord()?, coord()?],
            to: [coord()?, coord()?],
            radius: coord()?,
            color,
        };
        let faces = fields
            .map(|s| {
                s.parse::<usize>()
                    .ok()
                    .and_then(|k| k.checked_sub(1))
                    .ok_or("Faccia non valida.")
            })
            .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
        if faces.is_empty() {
            return Err("Indica almeno una faccia a partire da 1.".into());
        }
        if let Some(map) =
            mesh.facet_stroke(target, brush, faces, |p| axes.map(|i| p[i]), |_, _| true)?
        {
            mesh.set_facet_paint(target, map)?;
        }
    }
    if let Some(path) = export {
        return mesh.save_3mf(Path::new(&path), pose, position.unwrap_or_default());
    }
    println!("{}", mesh.facet_paint_json(target));
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
