//! Viewer-only resources. A plate mesh is never part of the printable model.
use eframe::egui::{Color32, ColorImage};
use orca_rust_core::mesh::{Mesh, Point, Triangle};
use resvg::{tiny_skia, usvg};
use std::{
    fs,
    io::{Cursor, Read},
    path::Path,
};

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let error = |e: std::io::Error| e.to_string();
    let meta = fs::symlink_metadata(path).map_err(error)?;
    if !meta.is_file() {
        return Err("Indica un file regolare.".into());
    }
    let mut bytes = Vec::new();
    if meta.len() <= limit {
        fs::File::open(path)
            .map_err(error)?
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(error)?;
        if bytes.len() as u64 <= limit {
            return Ok(bytes);
        }
    }
    Err(format!("File del piatto oltre {} MiB.", limit >> 20))
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

pub fn texture(path: &Path, resolution: u32) -> Result<ColorImage, String> {
    let size = resolution.clamp(1, 2048);
    match extension(path).as_str() {
        "png" => {
            let bytes = read(path, 32 << 20)?;
            let mut reader =
                image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(128 << 20);
            reader.limits(limits);
            let mut image = reader.decode().map_err(|e| e.to_string())?;
            if image.width().max(image.height()) > size {
                image = image.thumbnail(size, size);
            }
            Ok(ColorImage::from_rgba_unmultiplied(
                [image.width() as usize, image.height() as usize],
                image.to_rgba8().as_raw(),
            ))
        }
        "svg" => svg(&read(path, 4 << 20)?, size),
        _ => Err("Scegli una texture PNG o SVG.".into()),
    }
}

fn svg(bytes: &[u8], size: u32) -> Result<ColorImage, String> {
    let source = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    // Only the selected vector document is an input. SVG images and
    // external references must never cause secondary file reads.
    let mut options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    if source.contains("<text") {
        options.fontdb_mut().load_system_fonts();
    }
    let tree = usvg::Tree::from_str(source, &options).map_err(|e| e.to_string())?;
    let extent = tree.size();
    let scale = size as f32 / extent.width().max(extent.height());
    let dims = tiny_skia::Size::from_wh(extent.width() * scale, extent.height() * scale)
        .ok_or("Dimensioni SVG non valide.")?
        .to_int_size();
    let mut canvas =
        tiny_skia::Pixmap::new(dims.width(), dims.height()).ok_or("Texture troppo grande.")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut canvas.as_mut(),
    );
    Ok(ColorImage::from_rgba_premultiplied(
        [dims.width() as usize, dims.height() as usize],
        canvas.data(),
    ))
}

/// Same projection as the toolpath viewer, in millimetres from the bed centre.
pub fn project([x, y, z]: Point, top: bool) -> [f64; 2] {
    if top {
        [x, -y]
    } else {
        [x - 0.44 * y, 0.32 * x + 0.65 * y - z]
    }
}

pub struct View {
    pub min: [f64; 2],
    pub max: [f64; 2],
    pub image: ColorImage,
}

pub fn model(path: &Path, resolution: u32) -> Result<[View; 2], String> {
    if extension(path) != "stl" {
        return Err("Scegli un modello STL del piatto.".into());
    }
    let faces = Mesh::display_stl(&read(path, 64 << 20)?)?;
    let size = resolution.clamp(1, 1536);
    Ok([raster(&faces, false, size)?, raster(&faces, true, size)?])
}

fn shade([a, b, c]: Triangle) -> Color32 {
    let [x, y, z] = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let [u, v, w] = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let [i, j, k] = [y * w - z * v, z * u - x * w, x * v - y * u];
    let light = (0.45 * i - 0.32 * j + 0.83 * k).abs() / (i * i + j * j + k * k).sqrt().max(1e-12);
    let gray = (32. + 36. * light) as u8;
    Color32::from_rgb(gray, gray + 9, gray + 19)
}

fn cross(a: Point, b: Point, x: f64, y: f64) -> f64 {
    (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
}

// Cache both orthographic views. Along either viewing ray a higher Z is
// nearer, so coincident facets are independent of the order in the STL.
fn raster(faces: &[Triangle], top: bool, size: u32) -> Result<View, String> {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for point in faces.iter().flatten() {
        let xy = project(*point, top);
        for k in 0..2 {
            min[k] = min[k].min(xy[k]);
            max[k] = max[k].max(xy[k]);
        }
    }
    let w = max[0] - min[0];
    let h = max[1] - min[1];
    if w.min(h) < 1e-6 {
        return Err("Proiezione STL senza superficie.".into());
    }
    let scale = f64::from(size) / w.max(h);
    let [width, height] = [w, h].map(|span| (span * scale).ceil() as usize);
    let mut image = ColorImage::filled([width, height], Color32::TRANSPARENT);
    let mut depth = vec![f64::NEG_INFINITY; width * height];
    // Bound the work on pathological files with many overlapping faces.
    let mut budget = 160_000_000usize;
    for &face in faces {
        let [a, b, c] = face.map(|p| {
            let [x, y] = project(p, top);
            [
                (x - min[0]) / w * width as f64,
                (y - min[1]) / h * height as f64,
                p[2],
            ]
        });
        let area = cross(a, b, c[0], c[1]);
        if area.abs() < 1e-10 {
            continue;
        }
        let bounds = |i: usize, n: usize| {
            let lo = a[i].min(b[i]).min(c[i]).floor() as usize;
            let hi = a[i].max(b[i]).max(c[i]).ceil() as usize;
            lo.min(n)..hi.min(n)
        };
        let xs = bounds(0, width);
        let ys = bounds(1, height);
        budget = budget
            .checked_sub(xs.len() * ys.len())
            .ok_or("Modello del piatto troppo complesso.")?;
        let color = shade(face);
        for y in ys {
            for x in xs.clone() {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let u = cross(b, c, px, py) / area;
                let v = cross(c, a, px, py) / area;
                let t = 1. - u - v;
                if u.min(v).min(t) < -1e-9 {
                    continue;
                }
                let z = u * a[2] + v * b[2] + t * c[2];
                let idx = y * width + x;
                if z > depth[idx] {
                    image.pixels[idx] = color;
                    depth[idx] = z;
                }
            }
        }
    }
    if image.pixels.iter().all(|p| p.a() == 0) {
        return Err("Nessuna faccia visibile nel modello del piatto.".into());
    }
    Ok(View { min, max, image })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loader_preserves_scale_and_transparency() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/plates");
        let svg = texture(&folder.join("desk.svg"), 220).unwrap();
        assert_eq!(svg.size, [220, 220]);
        assert_eq!(svg[(109, 9)], Color32::from_rgb(102, 213, 187));
        let [angled, top] = model(&folder.join("desk.stl"), 300).unwrap();
        assert_eq!(top.min, [-115., -115.]);
        assert_eq!(top.max, [115., 115.]);
        assert_eq!(top.image.size, [300, 300]);
        assert!(top.image.pixels.iter().all(|c| c.a() == 255));
        assert!(angled.image.pixels.iter().any(|c| c.a() == 0));
        assert!(angled.max[0] > top.max[0]);
        assert!(model(&folder.join("desk.svg"), 32).is_err());
        assert!(texture(&folder.join("desk.stl"), 32).is_err());
    }

    #[test]
    fn nearer_surface_wins_regardless_of_triangle_order() {
        let dark = [[0., 0., 0.], [8., 0., 0.], [0., 8., 0.]];
        let front = [[0., 0., 1.], [8., 0., 8.], [0., 8., 1.]];
        assert_ne!(shade(front), shade(dark));
        for faces in [[dark, front], [front, dark]] {
            let view = raster(&faces, true, 8).unwrap();
            assert_eq!(view.image[(1, 6)], shade(front));
            assert_eq!(view.image[(6, 1)], Color32::TRANSPARENT);
        }
    }

    #[test]
    fn local_png_and_unresolved_svg_references() {
        let path = std::env::temp_dir().join(format!("plate-{}.PNG", std::process::id()));
        image::RgbaImage::from_pixel(5, 2, image::Rgba([255, 0, 0, 128]))
            .save(&path)
            .unwrap();
        let artwork = texture(&path, 64).unwrap();
        assert_eq!(artwork.size, [5, 2]);
        assert_eq!(artwork[(2, 0)].a(), 128);
        let source = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="5" height="2"><image width="5" height="2" xlink:href="{}"/></svg>"#,
            path.display()
        );
        let img = svg(source.as_bytes(), 5).unwrap();
        assert!(img.pixels.iter().all(|p| p.a() == 0));
        fs::remove_file(&path).unwrap();
        assert!(texture(&path, 64).is_err());
        assert!(svg(b"not an svg", 10).is_err());
    }
}
