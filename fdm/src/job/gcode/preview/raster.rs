use crate::mesh::{Point, Triangle};
use image::{Rgba, RgbaImage};

// Orthographic front-right view. The third coordinate is depth toward
// the viewer, independent of the thumbnail dimensions or bed position.
fn project([x, y, z]: Point) -> Point {
    let side = 0.6 * x - 0.8 * y;
    [
        0.8 * x + 0.6 * y,
        0.6 * side - 0.8 * z,
        0.8 * side + 0.6 * z,
    ]
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn render(
    faces: &[Triangle],
    w: u32,
    h: u32,
    colour: [u8; 3],
    budget: &mut usize,
) -> Result<RgbaImage, String> {
    let aa = if w.max(h) <= 320 { 2 } else { 1 };
    let (width, height) = (w * aa, h * aa);
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for point in faces.iter().flatten() {
        let p = project(*point);
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let scale = 0.9 * (width as f64 / (hi[0] - lo[0])).min(height as f64 / (hi[1] - lo[1]));
    let screen = |p| {
        let [x, y, z] = project(p);
        [
            (x - lo[0].midpoint(hi[0])) * scale + 0.5 * width as f64,
            (y - lo[1].midpoint(hi[1])) * scale + 0.5 * height as f64,
            z * scale,
        ]
    };
    let mut image = RgbaImage::new(width, height);
    let mut depth = vec![f64::NEG_INFINITY; (width * height) as usize];
    for triangle in faces {
        let [a, b, c] = triangle.map(screen);
        let (u, v) = (sub(b, a), sub(c, a));
        let [nx, ny, nz] = cross(u, v);
        if nz.abs() < 1e-12 {
            continue;
        }
        let bounds = |i: usize, limit: u32| {
            let low = a[i].min(b[i]).min(c[i]).floor() as u32;
            let high = a[i].max(b[i]).max(c[i]).ceil() as u32;
            low.min(limit)..high.min(limit)
        };
        let xs = bounds(0, width);
        let ys = bounds(1, height);
        *budget = budget.checked_sub(xs.len() * ys.len()).ok_or(
            "thumbnails: modello troppo complesso, riduci risoluzione o numero delle immagini.",
        )?;
        // Use the visible side of either winding. A small diffuse component
        // keeps vertical walls legible even with very dark filament.
        let light =
            ((-0.38 * nx - 0.75 * ny + 0.54 * nz) * nz.signum() / nx.hypot(ny).hypot(nz)).max(0.);
        let [r, g, b] =
            colour.map(|k| (k as f64 * (0.50 + 0.48 * light) + light * 24.).round() as u8);
        for y in ys {
            for x in xs.clone() {
                let dx = x as f64 + 0.5 - a[0];
                let dy = y as f64 + 0.5 - a[1];
                let s = (dx * v[1] - dy * v[0]) / nz;
                let t = (u[0] * dy - u[1] * dx) / nz;
                if s.min(t) < -1e-10 || s + t > 1. + 1e-10 {
                    continue;
                }
                let z = a[2] + s * u[2] + t * v[2];
                let d = &mut depth[(y * width + x) as usize];
                if z > *d {
                    *d = z;
                    image.put_pixel(x, y, Rgba([r, g, b, 255]));
                }
            }
        }
    }
    if aa == 1 {
        return Ok(image);
    }
    // Average only covered samples for straight-alpha output.
    Ok(RgbaImage::from_fn(w, h, |x, y| {
        let mut count = 0u16;
        let mut rgb = [0u16; 3];
        for i in 0..4 {
            let p = image.get_pixel(2 * x + i % 2, 2 * y + i / 2);
            if p[3] != 0 {
                count += 1;
                for k in 0..3 {
                    rgb[k] += u16::from(p[k]);
                }
            }
        }
        let [r, g, b] = rgb.map(|k| (k / count.max(1)) as u8);
        Rgba([r, g, b, ((count * 255 + 2) / 4) as u8])
    }))
}
