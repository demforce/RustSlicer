//! Check local presets without a mesh. One JSON request and reply per line.
//! With --suggest machine|process|filament|combination, search the loaded library for matches.
use orca_rust_core::profile::{PresetLibrary, Profile};
use serde_json::{Value, json};
use std::io::{self, BufRead};

fn check(
    data: &str,
    library: Option<&PresetLibrary>,
    suggest: Option<&str>,
) -> Result<Value, String> {
    let mut profile = Profile::from_json(data)?;
    if let Some(library) = library {
        if let Some(kind) = suggest {
            let rows = library.suggest(kind, &profile)?;
            let matches = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "name":r.name,"filament":r.filament,"nozzle":r.nozzle,"height":r.height,"inactive":r.inactive,
                        "warnings":r.warnings
                    })
                })
                .collect::<Vec<_>>();
            return Ok(json!({"kind":kind,"matches":matches}));
        }
        profile = library.resolve(&profile)?;
    }
    let report = profile.check()?;
    let process = profile
        .value("print_settings_id")
        .and_then(|v| serde_json::from_str::<String>(&v).ok());
    let assignments: serde_json::Map<String, Value> = report
        .assignments
        .iter()
        .map(|(key, slot, actual)| ((*key).into(), json!({"configured":slot,"effective":actual})))
        .collect();
    Ok(
        json!({"print_settings_id":process,"assignments":assignments,"inactive":report.inactive, "warnings":report.warnings,
        "incompatible":report.incompatible, "plate":report.plate, "colour":report.colour,
        "tool":report.tool.map(|t|json!({"id":t.index+1,"count":t.count,"physical":t.physical,"printer_row":t.printer_row,"process_row":t.process_row})),
        "nozzle":report.nozzle,"height":report.height}),
    )
}

fn main() -> Result<(), String> {
    let mut library: Option<PresetLibrary> = None;
    let mut args = std::env::args_os().skip(1).peekable();
    let list = args.next_if(|arg| arg == "--list-presets").is_some();
    let history = args.next_if(|arg| arg == "--list-renames").is_some();
    let mut suggest = None;
    if args.next_if(|arg| arg == "--suggest").is_some() {
        suggest = args.next().and_then(|v| v.into_string().ok());
        if !matches!(
            suggest.as_deref(),
            Some("machine" | "process" | "filament" | "combination")
        ) || args.peek().is_none()
        {
            return Err(
                "Uso: preset_check --suggest machine|process|filament|combination libreria.json"
                    .into(),
            );
        }
    }
    let shared = args.next_if(|arg| arg == "--shared-filaments").is_some();
    if args.next_if(|arg| arg == "--bambu-a1").is_some() {
        library = Some(PresetLibrary::bambu_a1()?);
    } else if args.next_if(|arg| arg == "--preset-vendor").is_some() {
        let path = args.next().ok_or("Indica il catalogo del produttore.")?;
        library = Some(PresetLibrary::from_vendor(path)?);
    }
    for name in args {
        let data = std::fs::read_to_string(&name).map_err(|e| format!("{name:?}: {e}"))?;
        library.get_or_insert_default().add_json(&data)?;
    }
    if shared {
        library
            .as_mut()
            .ok_or("Indica --preset-vendor.")?
            .set_shared_filaments(true)?;
    }
    if list || history {
        let lib = library.ok_or("Specifica una libreria di preset.")?;
        let mut names = serde_json::Map::new();
        for kind in ["machine", "process", "filament"] {
            let rows = if history {
                json!(
                    lib.renames(kind)
                        .collect::<std::collections::BTreeMap<_, _>>()
                )
            } else {
                json!(lib.names(kind).collect::<Vec<_>>())
            };
            names.insert(kind.into(), rows);
        }
        println!("{}", Value::Object(names));
        return Ok(());
    }
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let result = check(&line, library.as_ref(), suggest.as_deref())
            .unwrap_or_else(|e| json!({"error":e}));
        println!("{result}");
    }
    Ok(())
}
