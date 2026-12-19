//! Exercise the real catalog reader and viewer on a local OrcaSlicer distribution.
use orca_rust_core::profile::PresetLibrary;
use orca_rust_desktop::plate::{model, texture};
use std::{collections::BTreeMap, path::PathBuf};

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let catalogs = PathBuf::from(
        args.next()
            .ok_or("Indica la cartella dei cataloghi JSON.")?,
    );
    let resources = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| catalogs.clone());
    let mut files = std::fs::read_dir(catalogs)
        .map_err(|e| e.to_string())?
        .map(|e| e.map(|v| v.path()).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    files.sort();
    let mut results = BTreeMap::new();
    let mut total = 0;
    let mut failed = 0;
    println!("vendor\tmodel\tresource\tfile\tstatus");
    for path in files {
        if path.extension().is_none_or(|e| e != "json")
            || path.file_name().unwrap() == "blacklist.json"
        {
            continue;
        }
        let vendor = path.file_stem().unwrap().to_string_lossy();
        let library = PresetLibrary::from_vendor(&path)?;
        for (printer, assets) in library.bed_files() {
            total += 1;
            for (i, key) in ["bed_texture", "bed_model"].into_iter().enumerate() {
                let Some(file) = &assets[i] else {
                    println!("{vendor}\t{printer}\t{key}\t\tmissing_key");
                    continue;
                };
                let name = file.file_name().unwrap().to_string_lossy();
                let full = resources.join(vendor.as_ref()).join(name.as_ref());
                let result = results.entry((i, full.clone())).or_insert_with(|| {
                    if i == 0 {
                        texture(&full, 192).map(|s| s.pixels.iter().any(|c| c.a() > 0))
                    } else {
                        model(&full, 192).map(|_| true)
                    }
                });
                let status = match result {
                    Ok(true) => "ok".to_owned(),
                    Ok(false) => "transparent".to_owned(),
                    Err(msg) => format!("error {}", msg.replace(['\n', '\r', '\t'], " ")),
                };
                failed += usize::from(status != "ok");
                println!("{vendor}\t{printer}\t{key}\t{name}\t{status}");
            }
        }
    }
    eprintln!(
        "{total} models, {} distinct assets, {failed} unsuccessful references",
        results.len()
    );
    if total == 0 || failed > 0 {
        return Err("Verificare il rapporto delle risorse.".into());
    }
    Ok(())
}
