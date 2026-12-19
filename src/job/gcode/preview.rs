//! CPU thumbnails, shared by the headless and desktop exports.
mod bundle;
mod firmware;
mod raster;
use super::Job;
use crate::{
    mesh::{Mesh, Triangle},
    profile::Details,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageEncoder, RgbaImage};
use std::fmt::Write;

pub(crate) const FORMATS: &[&str] = &["PNG", "JPG", "QOI", "BTT_TFT", "COLPIC"];
#[derive(Debug)]
struct Spec {
    w: u32,
    h: u32,
    format: String,
    background: Option<[u8; 3]>,
}

fn rgb(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#')?.get(..6)?;
    let v = u32::from_str_radix(digits, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn specs(text: &str, default: &str) -> Result<Vec<Spec>, String> {
    let mut list = Vec::new();
    if text.trim().is_empty() {
        return Ok(list);
    }
    let mut total = 0;
    for entry in text.split(',') {
        let bad = || {
            "thumbnails: usa LxA con valori da 1 a 999 e formato PNG, JPG, QOI, BTT_TFT o COLPIC."
                .to_owned()
        };
        let mut parts = entry.trim().split('/');
        let (x, y) = parts.next().unwrap().split_once('x').ok_or_else(bad)?;
        let parse = |s: &str| {
            s.trim()
                .parse::<u32>()
                .ok()
                .filter(|n| (1..1000).contains(n))
                .ok_or_else(bad)
        };
        let (w, h) = (parse(x)?, parse(y)?);
        total += w * h;
        if list.len() == 16 || total > 4_000_000 {
            return Err("thumbnails: massimo 16 immagini e 4 milioni di pixel.".into());
        }
        let format = parts
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(default)
            .to_ascii_uppercase();
        if !FORMATS.contains(&format.as_str()) {
            return Err(bad());
        }
        let background = match parts.next() {
            None => None,
            Some(s) if format == "COLPIC" && s.len() == 7 => Some(rgb(s).ok_or_else(bad)?),
            _ => return Err(bad()),
        };
        if parts.next().is_some() {
            return Err(bad());
        }
        list.push(Spec {
            w,
            h,
            format,
            background,
        });
    }
    Ok(list)
}

pub(crate) fn normalize(text: &str, default: &str) -> Result<String, String> {
    let mut out = String::new();
    for spec in specs(text, default)? {
        if !out.is_empty() {
            out.push_str(", ")
        }
        write!(out, "{}x{}/{}", spec.w, spec.h, spec.format).unwrap();
        if let Some([r, g, b]) = spec.background {
            write!(out, "/#{r:02X}{g:02X}{b:02X}").unwrap()
        }
    }
    Ok(out)
}

fn encode(image: &RgbaImage, format: &str) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    let (w, h) = image.dimensions();
    let rgba = image::ExtendedColorType::Rgba8;
    match format {
        "PNG" => image::codecs::png::PngEncoder::new(&mut data).write_image(image, w, h, rgba),
        "QOI" => image::codecs::qoi::QoiEncoder::new(&mut data).write_image(image, w, h, rgba),
        "JPG" => {
            let rgb: image::RgbImage = image::buffer::ConvertBuffer::convert(image);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 85).write_image(
                &rgb,
                w,
                h,
                image::ExtendedColorType::Rgb8,
            )
        }
        _ => unreachable!(),
    }
    .map_err(|e| format!("thumbnails: {e}"))?;
    Ok(data)
}

#[derive(Debug, Default)]
pub(in crate::job) struct Preview {
    pub(super) comments: String,
    bundle: Option<Bundle>,
}

#[derive(Debug)]
struct Bundle {
    faces: Vec<Triangle>,
    offset: [f64; 2],
    png: Vec<u8>,
}

impl Preview {
    pub(in crate::job) fn new(
        mesh: &Mesh,
        offset: [f64; 2],
        details: &Details,
    ) -> Result<Self, String> {
        let mut result = Self::default();
        let color = details.colour().and_then(rgb).unwrap_or([46, 165, 204]);
        let faces = mesh.triangles();
        let mut budget = 128_000_000usize;
        if details.get("use_3mf") == "1" {
            let icon = raster::render(faces, 300, 300, color, &mut budget)?;
            result.bundle = Some(Bundle {
                faces: faces.to_vec(),
                offset,
                png: encode(&icon, "PNG")?,
            });
        }
        if details.bambu() && details.get("gcode_skip_config_block") != "1" {
            return Ok(result);
        }
        let list = specs(details.get("thumbnails"), details.get("thumbnails_format"))?;
        let mut first = true;
        let output = &mut result.comments;
        for (i, spec) in list.iter().enumerate() {
            let (mut w, mut h) = (spec.w, spec.h);
            let format = spec.format.as_str();
            if format == "COLPIC" && w.max(h) > 512 {
                let long = w.max(h);
                w = (w * 512 / long).max(1);
                h = (h * 512 / long).max(1);
            }
            let image = raster::render(faces, w, h, color, &mut budget)?;
            match format {
                "BTT_TFT" => firmware::btt(&image, output, i + 1 == list.len()),
                "COLPIC" => {
                    firmware::colpic(
                        &image,
                        output,
                        first,
                        spec.background.unwrap_or([46, 51, 72]),
                    );
                    first = false;
                }
                _ => {
                    let tag = match format {
                        "JPG" => "thumbnail_JPG",
                        "QOI" => "thumbnail_QOI",
                        _ => "thumbnail",
                    };
                    let encoded = STANDARD.encode(encode(&image, format)?);
                    writeln!(
                        output,
                        "; THUMBNAIL_BLOCK_START\n\n;\n; {tag} begin {w}x{h} {}",
                        encoded.len()
                    )
                    .unwrap();
                    for row in encoded.as_bytes().chunks(78) {
                        writeln!(output, "; {}", std::str::from_utf8(row).unwrap()).unwrap();
                    }
                    writeln!(output, "; {tag} end\n; THUMBNAIL_BLOCK_END\n").unwrap();
                }
            }
        }
        Ok(result)
    }
}

impl Job {
    pub fn uses_3mf(&self) -> bool {
        self.preview.bundle.is_some()
    }

    /// Encode the simulated file. Plain G-code remains available separately,
    /// even when the profile requests a sliced 3MF archive.
    pub fn simulation_file(&self) -> std::io::Result<Vec<u8>> {
        let code = self.simulation_gcode();
        let Some(bundle) = &self.preview.bundle else {
            return Ok(code.into_bytes());
        };
        bundle.archive(self, code.as_bytes())
    }

    pub fn save_simulation(&self, path: &std::path::Path) -> std::io::Result<()> {
        use std::io::{Error, ErrorKind, Write};
        if self.uses_3mf()
            && !path
                .to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(".gcode.3mf")
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Per il profilo use_3mf indica un file .gcode.3mf.",
            ));
        }
        if !self.uses_3mf()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("3mf"))
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Attiva use_3mf per esportare un file .gcode.3mf.",
            ));
        }
        let bytes = self.simulation_file()?;
        let mut file = std::fs::File::create_new(path)?;
        file.write_all(&bytes)?;
        file.sync_all()
    }
}
