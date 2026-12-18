//! Read only referenced parts from memory. Never unpack to the filesystem,
//! follow external relationships, or consume embedded printer commands.
use super::{
    MAX_BYTES,
    xml::{attr, required, walk},
};
use std::io::{Cursor, Read};
use zip::ZipArchive;

pub(super) struct Package<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    remaining: usize,
}

pub(super) fn path(source: &str, target: &str) -> Result<String, String> {
    let base = source.rsplit_once('/').map_or("", |(base, _)| base);
    let key = if let Some(root) = target.strip_prefix('/') {
        root.to_string()
    } else if base.is_empty() {
        target.to_string()
    } else {
        format!("{base}/{target}")
    };
    if key.len() > 1024
        || key.contains([':', '\\', '\0', '?', '#'])
        || key.split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return Err("Percorso interno 3MF non valido.".into());
    }
    Ok(key)
}

impl<'a> Package<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, String> {
        if data.len() > MAX_BYTES {
            return Err("Il 3MF supera 64 MiB.".into());
        }
        let zip = ZipArchive::new(Cursor::new(data)).map_err(|_| "Archivio 3MF non valido.")?;
        if zip.len() > 4096 {
            return Err("Troppi file nel 3MF.".into());
        }
        Ok(Self {
            zip,
            remaining: 2 * MAX_BYTES,
        })
    }
    pub fn has(&self, path: &str) -> bool {
        self.zip.index_for_name(path).is_some()
    }
    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, String> {
        let part = self
            .zip
            .by_name(path)
            .map_err(|_| format!("File 3MF mancante o illeggibile: {path}"))?;
        let limit = self.remaining;
        let size = part.size();
        if size > limit as u64 {
            return Err("I dati 3MF superano 128 MiB.".into());
        }
        let mut buf = Vec::with_capacity((size as usize).min(1 << 20));
        part.take(size + 1)
            .read_to_end(&mut buf)
            .map_err(|_| "Lettura del 3MF non riuscita.")?;
        if buf.len() as u64 != size {
            return Err("Dimensione file 3MF incoerente.".into());
        }
        self.remaining -= buf.len();
        Ok(buf)
    }
    pub fn root(&mut self) -> Result<String, String> {
        if !self.has("_rels/.rels") {
            return Ok("3D/3dmodel.model".into());
        }
        let mut main = None;
        walk(
            &self.read("_rels/.rels")?,
            b"Relationships",
            |parent, name, tag| {
                if parent == b"Relationships"
                    && name == b"Relationship"
                    && required(tag, b"Type")?.ends_with("/3dmodel")
                {
                    if main.is_some()
                        || attr(tag, b"TargetMode")?
                            .as_deref()
                            .is_some_and(|s| s != "Internal")
                    {
                        return Err("Relazione principale 3MF non valida.".into());
                    }
                    main = Some(path("", &required(tag, b"Target")?)?);
                }
                Ok(())
            },
        )?;
        main.ok_or_else(|| "Modello principale 3MF mancante.".into())
    }
}
