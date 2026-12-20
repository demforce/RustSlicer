use super::{
    Package,
    xml::{id, required, walk_values},
};
use crate::mesh::{LayerRange, MAX_RANGES};
use std::io::{self, Write};

pub(super) const PATH: &str = "Metadata/layer_config_ranges.xml";
const LEGACY: &str = "Metadata/Prusa_Slicer_layer_config_ranges.xml";

pub(super) fn read(package: &mut Package<'_>, index: usize) -> Result<Vec<LayerRange>, String> {
    let Some(path) = [PATH, LEGACY].into_iter().find(|p| package.has(p)) else {
        return Ok(Vec::new());
    };
    let mut ranges = Vec::<LayerRange>::new();
    let mut selected = false;
    let mut seen = false;
    let invalid = "Intervalli Z del 3MF non validi.";
    walk_values(
        &package.read(path)?,
        b"objects",
        Some(b"option"),
        |parent, name, tag, text| {
            match (parent, name) {
                (b"", b"objects") => {}
                (b"objects", b"object") => {
                    selected = id(tag, b"id")? as usize == index;
                    if selected && seen {
                        return Err(invalid.into());
                    }
                    seen |= selected;
                }
                _ if !selected => {}
                (b"objects/object", b"range") => {
                    if ranges.len() >= MAX_RANGES {
                        return Err(invalid.into());
                    }
                    let z = |key| {
                        required(tag, key)?
                            .parse::<f64>()
                            .map_err(|_| invalid.to_string())
                    };
                    ranges.push(LayerRange {
                        start: z(b"min_z")?,
                        end: z(b"max_z")?,
                        ..Default::default()
                    });
                }
                (b"objects/object/range", b"option") => {
                    let key = required(tag, b"opt_key")?;
                    let key = if key == "ironing_direction" {
                        "ironing_angle"
                    } else {
                        &key
                    };
                    if LayerRange::supported(key) {
                        ranges.last_mut().ok_or(invalid)?.set(key, text.trim())?;
                    }
                }
                _ => return Err(invalid.into()),
            }
            Ok(())
        },
    )?;
    Ok(ranges)
}

pub(super) fn write(out: &mut impl Write, ranges: &[LayerRange]) -> io::Result<()> {
    writeln!(out, r#"<objects><object id="1">"#)?;
    for r in ranges {
        writeln!(out, r#"<range min_z="{}" max_z="{}">"#, r.start, r.end)?;
        writeln!(
            out,
            r#"<option opt_key="layer_height">{}</option>"#,
            r.height
        )?;
        if let Some(n) = r.walls {
            writeln!(out, r#"<option opt_key="wall_loops">{n}</option>"#)?;
        }
        for (k, v) in &r.options {
            writeln!(
                out,
                r#"<option opt_key="{k}">{}</option>"#,
                quick_xml::escape::escape(v.as_str())
            )?;
        }
        writeln!(out, "</range>")?;
    }
    writeln!(out, "</object></objects>")
}
