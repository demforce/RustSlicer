use orca_rust_core::{
    job::{Job, WallMode},
    mesh::{Mesh, Transform},
    profile::{Preset, Profile},
};
use std::{ffi::OsString, io::Read, path::PathBuf};

const USAGE: &str = "Uso: cargo run --example inspect -- [--preset a1|generic | --profile file.json] [--variable-width] [--walls N] [--infill 0–100] [--top-layers N] [--bottom-layers N] [--center | --x mm --y mm] [--rotate-x gradi] [--rotate-y gradi] [--rotate-z gradi] [--scale percentuale] [--stats | --stats-json] [--price-per-kg EUR] <file.stl>";

#[derive(PartialEq, Clone, Copy)]
enum Report {
    Text,
    Json,
}

struct Options {
    report: Option<Report>,
    price: Option<f64>,
    profile: Profile,
    input: PathBuf,
    transform: Transform,
    // None selects centering on the active printer.
    offset: Option<[f64; 2]>,
}

fn decimal(value: Option<OsString>) -> Result<f64, String> {
    value
        .and_then(|v| v.into_string().ok()?.parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("Serve un numero finito. {USAGE}"))
}

fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Options, String> {
    let mut args = args.into_iter();
    let mut report = None;
    let mut price = None;
    let mut preset = None;
    let mut profile_path = None;
    let mut variable = false;
    let mut input = None;
    let mut center = false;
    let (mut x, mut y, mut scale) = (None, None, None);
    let mut rotation = [None; 3];
    let (mut walls, mut infill, mut top, mut bottom) = (None, None, None, None);
    let number = |value: Option<OsString>| -> Result<u8, String> {
        value
            .and_then(|v| v.into_string().ok()?.parse().ok())
            .ok_or_else(|| format!("Serve un numero intero. {USAGE}"))
    };
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--stats") if report.is_none() => report = Some(Report::Text),
            Some("--stats-json") if report.is_none() => report = Some(Report::Json),
            Some("--price-per-kg") if price.is_none() => {
                let v = decimal(args.next())?;
                if v < 0. {
                    return Err("Il prezzo non può essere negativo.".into());
                }
                price = Some(v);
            }
            Some("--preset") if preset.is_none() => {
                preset = Some(match args.next().as_deref().and_then(|v| v.to_str()) {
                    Some("a1") => Preset::A1,
                    Some("generic") => Preset::Generic,
                    _ => return Err("Stampante sconosciuta. Usa a1 o generic.".into()),
                });
            }
            Some("--profile") if profile_path.is_none() => {
                profile_path = Some(PathBuf::from(args.next().ok_or(USAGE)?));
            }
            Some("--center") if !center => center = true,
            Some("--x") if x.is_none() => x = Some(decimal(args.next())?),
            Some("--y") if y.is_none() => y = Some(decimal(args.next())?),
            Some("--scale") if scale.is_none() => scale = Some(decimal(args.next())?),
            Some("--rotate-x") if rotation[0].is_none() => {
                rotation[0] = Some(decimal(args.next())?)
            }
            Some("--rotate-y") if rotation[1].is_none() => {
                rotation[1] = Some(decimal(args.next())?)
            }
            Some("--rotate-z") if rotation[2].is_none() => {
                rotation[2] = Some(decimal(args.next())?)
            }
            Some("--walls") if walls.is_none() => walls = Some(number(args.next())?),
            Some("--infill") if infill.is_none() => infill = Some(number(args.next())?),
            Some("--top-layers") if top.is_none() => top = Some(number(args.next())?),
            Some("--bottom-layers") if bottom.is_none() => bottom = Some(number(args.next())?),
            Some("--variable-width") if !variable => variable = true,
            Some(s) if s.starts_with("--") => return Err(USAGE.into()),
            _ if input.is_none() => input = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    let input = input.ok_or(USAGE)?;
    let mut profile = match (preset, profile_path) {
        (Some(_), Some(_)) => return Err("Scegli solo una tra --preset e --profile.".into()),
        (_, Some(path)) => Profile::load(&path)?,
        (preset, None) => preset.unwrap_or(Preset::A1).profile(),
    };
    if variable {
        profile.process.wall_mode = WallMode::Variable;
    }
    let s = &mut profile.process;
    s.wall_count = walls.unwrap_or(s.wall_count);
    s.infill_density_percent = infill.unwrap_or(s.infill_density_percent);
    s.top_solid_layers = top.unwrap_or(s.top_solid_layers);
    s.bottom_solid_layers = bottom.unwrap_or(s.bottom_solid_layers);
    profile.validate()?;
    if center && (x.is_some() || y.is_some()) {
        return Err("Usa --center oppure gli spostamenti --x e --y.".into());
    }
    let transform = Transform {
        rotation_deg: rotation.map(|a| a.unwrap_or(0.)),
        scale_percent: scale.unwrap_or(100.),
    };
    transform.validate()?;
    Ok(Options {
        report: report.or(price.map(|_| Report::Text)),
        price,
        profile,
        input,
        transform,
        offset: (!center).then_some([x.unwrap_or(0.), y.unwrap_or(0.)]),
    })
}

fn inspect() -> Result<(), String> {
    let Options {
        report,
        price,
        profile,
        input,
        transform,
        offset,
    } = parse_args(std::env::args_os().skip(1))?;
    let file = std::fs::File::open(input).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Serve un file STL regolare.".into());
    }
    let mut buffer = Vec::new();
    file.take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    let mesh = Mesh::from_stl(&buffer)?.transformed(transform)?;
    let position = offset.unwrap_or_else(|| profile.printer.volume_mm.center_offset(&mesh));
    let job = Job::prepare_with_profile(&mesh, &profile, position)?;
    for warning in job.warnings() {
        eprintln!("Avviso: {warning}");
    }
    let stats = job.estimate();
    let t = stats.total;
    let cost = price.map(|v| t.cost_eur(v));
    if cost.is_some_and(|c| !c.is_finite()) {
        return Err("Costo fuori intervallo.".into());
    }
    match report {
        Some(Report::Json) => {
            let mut json = serde_json::to_value(stats).map_err(|e| e.to_string())?;
            if let Some(v) = price {
                json["total"]["cost_eur"] = t.cost_eur(v).into();
                for (i, layer) in stats.layers.iter().enumerate() {
                    json["layers"][i]["cost_eur"] = layer.cost_eur(v).into();
                }
            }
            println!("{json}");
            return Ok(());
        }
        Some(Report::Text) => {
            eprintln!(
                "Simulazione · {} strati · movimento {:.2} s · filamento {:.3} m · {:.2} mm³ · {:.3} g · spostamenti XY {:.2} mm",
                stats.layers.len(),
                t.motion_seconds,
                t.filament_mm / 1000.,
                t.volume_mm3,
                t.weight_g,
                t.travel_mm
            );
            if let Some(c) = cost {
                eprintln!("Costo materiale {c:.4} €");
            }
        }
        None => {}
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Profile, String> {
        parse_args(s.split_whitespace().map(OsString::from)).map(|opts| opts.profile)
    }

    #[test]
    fn selects_profiles_and_overrides_wall_mode() {
        assert_eq!(parse("box.stl").unwrap(), Profile::default());
        assert_eq!(parse("--preset a1 box.stl").unwrap(), Profile::default());
        let mut generic = Preset::Generic.profile();
        assert_eq!(parse("--preset generic box.stl").unwrap(), generic);
        generic.process.wall_mode = WallMode::Variable;
        assert_eq!(
            parse("--variable-width --profile profiles/generic.json box.stl").unwrap(),
            generic
        );
    }

    #[test]
    fn overrides_profile_only_for_this_run() {
        let p = parse("--top-layers 0 --walls 5 --profile profiles/a1.json --infill 50 --bottom-layers 7 box.stl").unwrap().process;
        assert_eq!(
            (
                p.wall_count,
                p.infill_density_percent,
                p.top_solid_layers,
                p.bottom_solid_layers
            ),
            (5, 50, 0, 7)
        );
        assert_eq!(
            parse("--profile profiles/a1.json box.stl").unwrap(),
            Profile::default()
        );
    }

    #[test]
    fn placement_is_explicit_and_independent_of_profiles() {
        let options = |s: &str| parse_args(s.split_whitespace().map(OsString::from)).unwrap();
        assert_eq!(options("box.stl").offset, Some([0., 0.]));
        assert_eq!(
            options("--x -8.25 box.stl --y 75").offset,
            Some([-8.25, 75.])
        );
        let o = options("--center --rotate-x -90 --rotate-z 45 --rotate-y 15 --scale 125 box.stl");
        assert_eq!(o.offset, None);
        assert_eq!(o.transform.rotation_deg, [-90., 15., 45.]);
        assert_eq!(o.transform.scale_percent, 125.);
        assert_eq!(o.profile, Profile::default());
    }

    #[test]
    fn rejects_conflicts_and_incomplete_options() {
        for s in [
            "--preset a1 --profile profiles/a1.json box.stl",
            "--stats --stats-json box.stl",
            "--stats --stats box.stl",
            "--price-per-kg -1 box.stl",
            "--price-per-kg NaN box.stl",
            "--preset xyz box.stl",
            "--profile",
            "--preset generic",
            "--unknown box.stl",
            "--infill 101 box.stl",
            "--infill 10 --infill 20 box.stl",
            "--walls 0 box.stl",
            "--top-layers 21 box.stl",
            "--bottom-layers -1 box.stl",
            "box.stl --walls",
            "--scale 0 box.stl",
            "--scale 5 --scale 6 box.stl",
            "--center --x 0 box.stl",
            "--rotate-z NaN box.stl",
            "--rotate-y 90 --rotate-y 180 box.stl",
            "--x inf box.stl",
            "box.stl --rotate-x",
            "a.stl b.stl",
        ] {
            assert!(parse(s).is_err(), "{s}");
        }
    }
}
