use super::{MAX_FILE, Output};
use crate::mesh::{Point, Triangle};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    io::{Cursor, Read, Write},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
const PLATE: &str = "Metadata/plate_1.gcode";
const HASH: &str = "Metadata/plate_1.gcode.md5";
type Result<T> = std::result::Result<T, String>;
fn err(e: impl ToString) -> String {
    e.to_string()
}

// Mirror the corrected top onto the bed and close just the boundary edges,
// including holes. The mesh is already in plate coordinates.
fn geometry(roof: &[Triangle]) -> Result<(String, usize, f64)> {
    let mut ids = BTreeMap::new();
    let mut vertices = Vec::new();
    let mut edges = BTreeSet::new();
    let mut triangles = Vec::new();
    let mut area = 0.;
    for t in roof {
        let [a, b, c] = *t;
        area += ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * 0.5;
        let [i, j, k] = t.map(|p| {
            *ids.entry(p.map(f64::to_bits)).or_insert_with(|| {
                let i = vertices.len();
                vertices.extend([p, [p[0], p[1], 0.]]);
                i
            })
        });
        triangles.extend([[i, j, k], [k + 1, j + 1, i + 1]]);
        for (u, v) in [(i, j), (j, k), (k, i)] {
            if !edges.remove(&(v, u)) && !edges.insert((u, v)) {
                return Err("Bordo 3MF non valido.".into());
            }
        }
    }
    for (u, v) in edges {
        triangles.extend([[v, u, u + 1], [v, u + 1, v + 1]]);
    }
    let count = triangles.len();
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:BambuStudio="http://schemas.bambulab.com/package/2021">
<metadata name="Application">Orca Rust A1</metadata>
<metadata name="BambuStudio:3mfVersion">1</metadata>
<resources><object id="1" type="model"><mesh><vertices>
"#,
    );
    for [x, y, z] in vertices {
        writeln!(xml, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#).unwrap();
    }
    xml.push_str("</vertices><triangles>\n");
    for [i, j, k] in triangles {
        writeln!(xml, r#"<triangle v1="{i}" v2="{j}" v3="{k}"/>"#).unwrap();
    }
    xml.push_str(r#"</triangles></mesh></object><object id="2" type="model"><components><component objectid="1"/></components></object></resources><build><item objectid="2"/></build></model>"#);
    Ok((xml, count, area))
}

impl Output {
    fn thumbnail(&self, size: usize) -> Result<Vec<u8>> {
        let [x, y, r, t] = self.report.bbox;
        let scale = size as f64 * 0.86 / (r - x).max(t - y);
        let point = |[u, v, z]: Point| {
            [
                (size as f64) * 0.5 + (u - (x + r) * 0.5) * scale,
                (size as f64) * 0.5 - (v - (y + t) * 0.5) * scale,
                z,
            ]
        };
        let mut pixels = [26, 34, 46].repeat(size * size);
        let cross = |a: Point, b: Point, p: Point| {
            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
        };
        for tri in &self.roof {
            let [a, b, c] = tri.map(point);
            let d = cross(a, b, c);
            if d >= 0. {
                continue;
            }
            let bounds = |i: usize| {
                (a[i].min(b[i]).min(c[i]) as usize)
                    ..((a[i].max(b[i]).max(c[i]).ceil() as usize).min(size))
            };
            for j in bounds(1) {
                for i in bounds(0) {
                    let p = [i as f64 + 0.5, j as f64 + 0.5, 0.];
                    let (u, v) = (cross(b, c, p) / d, cross(c, a, p) / d);
                    if u >= 0. && v >= 0. && u + v <= 1.0000001 {
                        let h = (u * a[2] + v * b[2] + (1. - u - v) * c[2]) / self.report.height;
                        let at = (j * size + i) * 3;
                        pixels[at..at + 3].copy_from_slice(&[
                            42,
                            (74. + 118. * h) as u8,
                            (105. + 149. * h) as u8,
                        ]);
                    }
                }
            }
        }
        let mut image = Vec::new();
        let mut encoder = png::Encoder::new(&mut image, size as u32, size as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .map_err(err)?
            .write_image_data(&pixels)
            .map_err(err)?;
        Ok(image)
    }

    pub fn three_mf(&self) -> Result<Vec<u8>> {
        let (geometry, count, area) = geometry(&self.roof)?;
        let r = &self.report;
        let metadata = serde_json::json!({"bbox_all":r.bbox,"bbox_objects":[{"area":area,"bbox":r.bbox,"id":2,"layer_height":0.2,"name":"OrcaRust-A1"}],"bed_type":"textured_plate","filament_colors":["#00AE42"],"filament_ids":[0],"first_extruder":0,"first_layer_time":r.first_seconds,"is_seq_print":false,"nozzle_diameter":0.4,"version":2});
        let model =
            include_str!("../../../profiles/a1/model.xml").replace("@count@", &count.to_string());
        let slice = include_str!("../../../profiles/a1/slice.xml")
            .replace("@prediction@", &r.seconds.ceil().to_string())
            .replace("@printer_model_id@", "N2S")
            .replace("@first_layer_time@", &format!("{:.3}", r.first_seconds))
            .replace("@weight@", &format!("{:.5}", r.grams))
            .replace("@used_g@", &format!("{:.5}", r.grams))
            .replace("@used_m@", &format!("{:.7}", r.filament_mm / 1000.))
            .replace("@layer_ranges@", &format!("0 {}", r.layers - 1));
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let mut append = |name: &str, data: &[u8]| -> Result<()> {
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .map_err(err)?;
            zip.write_all(data).map_err(err)
        };
        append(
            "[Content_Types].xml",
            include_bytes!("../../../profiles/a1/types.xml"),
        )?;
        append(
            "_rels/.rels",
            include_bytes!("../../../profiles/a1/root.xml"),
        )?;
        append("3D/3dmodel.model", geometry.as_bytes())?;
        append("Metadata/model_settings.config", model.as_bytes())?;
        append(
            "Metadata/_rels/model_settings.config.rels",
            include_bytes!("../../../profiles/a1/plate.xml"),
        )?;
        let project = include_bytes!("../../../profiles/a1/project.json");
        if let Some(p) = &self.process {
            let mut json: serde_json::Value = serde_json::from_slice(project).map_err(err)?;
            for (key, value) in super::profile::overrides(p) {
                json[key] = value.into();
            }
            append(
                "Metadata/project_settings.config",
                json.to_string().as_bytes(),
            )?;
        } else {
            append("Metadata/project_settings.config", project)?;
        }
        append("Metadata/slice_info.config", slice.as_bytes())?;
        append("Metadata/plate_1.json", metadata.to_string().as_bytes())?;
        append("Metadata/plate_1.png", &self.thumbnail(512)?)?;
        append("Metadata/plate_1_small.png", &self.thumbnail(128)?)?;
        append(PLATE, self.gcode.as_bytes())?;
        append(
            HASH,
            format!("{:X}", md5::compute(self.gcode.as_bytes())).as_bytes(),
        )?;
        let data = zip.finish().map_err(err)?.into_inner();
        if data.len() > MAX_FILE || extract(&data)?.as_bytes() != self.gcode.as_bytes() {
            return Err("G-code 3MF incoerente.".into());
        }
        Ok(data)
    }
}

pub(super) fn extract(data: &[u8]) -> Result<String> {
    if data.len() > MAX_FILE {
        return Err("File oltre 96 MiB.".into());
    }
    if !data.starts_with(b"PK") {
        return String::from_utf8(data.to_vec()).map_err(err);
    }
    let mut zip = ZipArchive::new(Cursor::new(data)).map_err(err)?;
    if zip.len() > 64 || zip.file_names().filter(|n| n.ends_with(".gcode")).count() != 1 {
        return Err("È ammessa una sola piastra.".into());
    }
    let mut read = |name: &str, max: usize| -> Result<String> {
        let file = zip.by_name(name).map_err(err)?;
        if file.size() > max as u64 {
            return Err("File 3MF troppo grande.".into());
        }
        let mut out = String::new();
        file.take(max as u64 + 1)
            .read_to_string(&mut out)
            .map_err(err)?;
        if out.len() > max {
            return Err("File 3MF oltre il limite.".into());
        }
        Ok(out)
    };
    let code = read(PLATE, MAX_FILE)?;
    if read(HASH, 32)? != format!("{:X}", md5::compute(code.as_bytes())) {
        return Err("MD5 del G-code 3MF errato.".into());
    }
    Ok(code)
}
