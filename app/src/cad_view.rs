//! Orthographic depth buffer. The rigid tool translates between frames, so only
//! camera rotation requires rasterising the STEP triangles again.
use eframe::egui::{self as ui, Color32, Pos2, Vec2, vec2};
use orca_rust_core::cad::FACES;
use solidcraft_ui_kit::view_compass::ViewAxes;
use std::cell::RefCell;

struct Render {
    axes: ViewAxes,
    texture: ui::TextureHandle,
    origin: Vec2,
    size: Vec2,
}

#[derive(Default)]
pub struct HeadView(RefCell<Option<Render>>);

impl HeadView {
    pub fn draw(&self, p: &ui::Painter, axes: ViewAxes, tip: Pos2, scale: f32, danger: bool) {
        let mut cache = self.0.borrow_mut();
        if cache.as_ref().is_none_or(|image| image.axes != axes) {
            let (image, origin, size) = rasterize(axes);
            let texture = p
                .ctx()
                .load_texture("Testina A1", image, ui::TextureOptions::LINEAR);
            *cache = Some(Render {
                axes,
                texture,
                origin,
                size,
            });
        }
        let r = cache.as_ref().unwrap();
        let tint = if danger {
            Color32::from_rgba_unmultiplied(255, 135, 125, 118)
        } else {
            Color32::from_white_alpha((440. / scale).clamp(72., 215.) as u8)
        };
        p.image(
            r.texture.id(),
            ui::Rect::from_min_size(tip + r.origin * scale, r.size * scale),
            ui::Rect::from_min_max(Pos2::ZERO, ui::pos2(1., 1.)),
            tint,
        );
        p.circle_filled(tip, 3., if danger { crate::DANGER } else { Color32::GOLD });
    }
}

fn rasterize(axes: ViewAxes) -> (ui::ColorImage, Vec2, Vec2) {
    let density = 7.;
    let project = |v| {
        let ([x, y], z) = axes.pose(v);
        (vec2(x as f32, y as f32) * density, z as f32)
    };
    let mut low = Vec2::INFINITY;
    let mut high = -low;
    for face in FACES.iter() {
        for v in face.vertices {
            let (q, _) = project(v);
            low = low.min(q);
            high = high.max(q);
        }
    }
    low -= Vec2::splat(1.);
    let size = high - low + Vec2::splat(2.);
    let (w, h) = (size.x as usize, size.y as usize);
    let mut image = ui::ColorImage::filled([w, h], Color32::TRANSPARENT);
    let mut depth = vec![f32::NEG_INFINITY; w * h];
    for face in FACES.iter() {
        let [(a, za), (b, zb), (c, zc)] = face.vertices.map(project);
        let (u, v) = (b - a, c - a);
        let det = u.x * v.y - u.y * v.x;
        if det >= -1e-8 {
            continue;
        }
        let min = a.min(b).min(c) - low;
        let max = a.max(b).max(c) - low;
        let dx = ((zb - za) * v.y - (zc - za) * u.y) / det;
        let dy = ((zc - za) * u.x - (zb - za) * v.x) / det;
        let light = ((0.68 + 0.38 * dx + 0.62 * dy) / (1. + dx * dx + dy * dy).sqrt()).max(0.);
        let rgb = match face.solid {
            19 => [255., 188., 82.],
            22 => [86., 99., 121.],
            23 => [91., 159., 222.],
            7 | 8 | 12 | 20 | 24 => [115., 135., 157.],
            _ => [220., 232., 243.],
        }
        .map(|c| (c * (0.46 + 0.54 * light)) as u8);
        let opacity = if face.solid == 23 { 165 } else { 255 };
        let color = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], opacity);
        for y in min.y.ceil() as usize..=max.y as usize {
            for x in min.x.ceil() as usize..=max.x as usize {
                let q = vec2(x as f32, y as f32) + low - a;
                let b = (q.x * v.y - q.y * v.x) / det;
                let c = (u.x * q.y - u.y * q.x) / det;
                if b < -1e-5 || c < -1e-5 || b + c > 1.00001 {
                    continue;
                }
                let z = za + dx * q.x + dy * q.y;
                let i = y * w + x;
                if z > depth[i] {
                    depth[i] = z;
                    image.pixels[i] = color;
                }
            }
        }
    }
    (image, low / density, vec2(w as f32, h as f32) / density)
}
