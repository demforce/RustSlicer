//! Read a local Orca vendor manifest and its declared preset documents.
//! A JSON preset alone is never permission to follow file references.
use super::{FILAMENT, MACHINE, PROCESS, PresetLibrary, Values, string};
use serde_json::Value;
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

const COMMON: &str = "OrcaFilamentLibrary.json";

impl PresetLibrary {
    /// Texture and STL declared for each model of the local vendor.
    pub fn bed_files(&self) -> impl Iterator<Item = (&str, &[Option<PathBuf>; 2])> {
        self.bed_files
            .iter()
            .map(|(name, files)| (name.as_str(), files))
    }

    /// A custom file overrides just its own vendor default. Resolve paths
    /// here but defer every asset read to a separate viewer action.
    pub fn bed_paths(
        &self,
        details: &crate::profile::Details,
        directory: &Path,
    ) -> [Option<PathBuf>; 2] {
        let custom = details.bed_assets();
        let fallback = self.bed_files.get(details.get("printer_model"));
        std::array::from_fn(|i| {
            if custom[i].is_empty() {
                fallback.and_then(|files| files[i].clone())
            } else {
                Some(directory.join(custom[i]))
            }
        })
    }

    /// Load one explicit vendor manifest. Use an adjacent shared filament
    /// catalog as a separate base, never as additional selectable vendor names.
    pub fn from_vendor(manifest: impl AsRef<Path>) -> Result<Self, String> {
        let path = manifest.as_ref();
        let mut budget = 128 * 1024 * 1024;
        let mut library = read_vendor(path, &mut budget)?;
        let common = path.with_file_name(COMMON);
        if path.file_name() != common.file_name()
            && common.try_exists().map_err(|e| e.to_string())?
        {
            library.filament_base = Some(Box::new(read_vendor(&common, &mut budget)?));
        }
        Ok(library)
    }
}

fn document(path: &Path, budget: &mut usize) -> Result<Values, String> {
    let error = |msg: &str| format!("{}: {msg}", path.display());
    let meta = fs::symlink_metadata(path).map_err(|e| error(&e.to_string()))?;
    if !meta.is_file() {
        return Err(error("serve un file JSON regolare."));
    }
    let mut data = Vec::new();
    let limit = (*budget).min(4 * 1024 * 1024);
    fs::File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut data))
        .map_err(|e| error(&e.to_string()))?;
    if data.len() > limit {
        return Err(error("catalogo troppo grande."));
    }
    *budget -= data.len();
    serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))
        .map_err(|e| error(&e.to_string()))
}

fn read_vendor(path: &Path, budget: &mut usize) -> Result<PresetLibrary, String> {
    if path.extension().is_none_or(|ext| ext != "json") {
        return Err("Indica il file JSON del produttore.".into());
    }
    let manifest = document(path, budget)?;
    let root = path.with_extension("");
    let mut items = Vec::new();
    for kind in [MACHINE, PROCESS, FILAMENT] {
        let key = format!("{kind}_list");
        let Some(entries) = manifest.get(&key) else {
            continue;
        };
        let entries = entries
            .as_array()
            .ok_or_else(|| format!("{key}: elenco non valido."))?;
        if entries.len() + items.len() > 16384 {
            return Err("Troppi preset nel catalogo.".into());
        }
        for entry in entries {
            let row = listed(&root, kind, kind, entry, budget)?;
            items.push(Value::Object(row));
        }
    }
    if items.is_empty() {
        return Err("Il catalogo non contiene preset.".into());
    }
    let mut library = PresetLibrary::default();
    library.add_items(items)?;
    // Machine-model metadata is optional. A damaged thumbnail catalog must
    // not make working printer/process presets unusable.
    if let Some(entries) = manifest.get("machine_model_list").and_then(Value::as_array) {
        let mut metadata_budget = 16 * 1024 * 1024;
        for entry in entries.iter().take(16384) {
            let Ok(row) = listed(&root, MACHINE, "machine_model", entry, &mut metadata_budget)
            else {
                continue;
            };
            let name = string(&row, "name")?;
            if name.is_empty() {
                continue;
            }
            if let Ok(value) = string(&row, "default_bed_type")
                && let Some(plate) = crate::temperature::Plate::from_default(value)
            {
                library.model_plates.insert(name.to_owned(), plate);
            }
            let files = ["bed_texture", "bed_model"].map(|key| {
                let raw = string(&row, key).ok()?;
                if raw.contains(['/', '\\', ':']) || Path::new(raw).file_name()?.to_str()? != raw {
                    return None;
                }
                Some(root.join(raw))
            });
            library.bed_files.insert(name.to_owned(), files);
        }
    }
    Ok(library)
}

fn listed(
    root: &Path,
    kind: &str,
    expected: &str,
    entry: &Value,
    budget: &mut usize,
) -> Result<Values, String> {
    let item = entry.as_object().ok_or("Voce di catalogo non valida.")?;
    let name = string(item, "name")?;
    let raw = string(item, "sub_path")?;
    let relative = Path::new(raw);
    if raw.contains(['\\', ':'])
        || !relative.starts_with(kind)
        || relative.extension().is_none_or(|ext| ext != "json")
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(format!("sub_path non valido: {raw}"));
    }
    let file = root.join(relative);
    // Reject symlinked directories, including the vendor root.
    for dir in file.ancestors().skip(1).take_while(|p| p.starts_with(root)) {
        if !fs::symlink_metadata(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .is_dir()
        {
            return Err(format!(
                "Cartella del catalogo non valida: {}",
                dir.display()
            ));
        }
    }
    let row = document(&file, budget)?;
    if string(&row, "name")? != name || string(&row, "type")? != expected {
        return Err(format!("Nome o tipo diverso dal catalogo in {raw}."));
    }
    Ok(row)
}
