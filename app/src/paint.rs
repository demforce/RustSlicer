//! Orthographic facet picking. Render the nearest triangle index per pixel
//! once per camera change. Painting reuses that buffer and never changes
//! print orientation, source triangle order or the STL on disk.
use eframe::egui::{self as ui, Color32};
use orca_rust_core::mesh::{
    FilamentMap, Mesh, PaintTarget, Point, Pose, SeamBrush, SeamMap, SeamPaint, Triangle,
};
use orca_rust_desktop::Session;
use std::{fs::OpenOptions, io::Write, path::Path};

const EMPTY: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq)]
struct Camera {
    angles: [f64; 2],
    pose: Pose,
    size: [usize; 2],
}

struct View {
    camera: Camera,
    ids: Vec<u32>,
    projection: Projection,
    hover: Option<usize>,
    texture: Option<ui::TextureHandle>,
}

struct Projection {
    basis: [f64; 4],
    origin: [f64; 2],
    scale: f64,
}

impl Projection {
    fn new(camera: Camera) -> Self {
        let [yaw, elevation] = camera.angles.map(f64::to_radians);
        let (s, c) = yaw.sin_cos();
        let (u, v) = elevation.sin_cos();
        Self {
            basis: [s, c, u, v],
            origin: [0.; 2],
            scale: 1.,
        }
    }

    fn project(&self, [x, y, z]: Point) -> Point {
        let [s, c, u, v] = self.basis;
        let depth = s * x - c * y;
        [
            c * x + s * y - self.origin[0],
            u * depth - v * z - self.origin[1],
            v * depth + u * z,
        ]
    }

    fn pixel(&self, p: Point) -> Point {
        let [x, y, z] = self.project(p);
        [x * self.scale, y * self.scale, z]
    }

    fn raster(&self, t: Triangle, [w, h]: [usize; 2], mut emit: impl FnMut(usize, f64)) {
        let [a, b, c] = t.map(|p| self.pixel(p));
        let (bx, by, cx, cy) = (b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]);
        let det = bx * cy - by * cx;
        if det.abs() < 1e-10 {
            return;
        }
        let range = |axis: usize, limit| {
            let lo = a[axis].min(b[axis]).min(c[axis]);
            let hi = a[axis].max(b[axis]).max(c[axis]);
            lo as usize..(hi.ceil() as usize).min(limit)
        };
        for y in range(1, h) {
            for x in range(0, w) {
                let (dx, dy) = (x as f64 + 0.5 - a[0], y as f64 + 0.5 - a[1]);
                let f = (dx * cy - dy * cx) / det;
                let g = (dy * bx - dx * by) / det;
                if f.min(g) < -1e-9 || f + g > 1. + 1e-9 {
                    continue;
                }
                let z = a[2] + f * (b[2] - a[2]) + g * (c[2] - a[2]);
                let j = y * w + x;

                emit(j, z);
            }
        }
    }
}

fn paint_color(color: SeamPaint) -> Color32 {
    match color {
        SeamPaint::Enforced => Color32::LIGHT_GREEN,
        SeamPaint::Blocked => Color32::LIGHT_RED,
        SeamPaint::Clear => Color32::from_rgb(146, 169, 193),
    }
}

impl View {
    fn new(mesh: &Mesh, camera: Camera) -> Self {
        let [w, h] = camera.size;
        let mut projection = Projection::new(camera);
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for &p in mesh.triangles().iter().flatten() {
            let q = projection.project(p);
            for i in 0..2 {
                min[i] = min[i].min(q[i]);
                max[i] = max[i].max(q[i]);
            }
        }
        let scale = 0.9 * (w as f64 / (max[0] - min[0])).min(h as f64 / (max[1] - min[1]));
        projection.scale = scale;
        projection.origin =
            std::array::from_fn(|i| min[i].midpoint(max[i]) - camera.size[i] as f64 / (2. * scale));
        let mut ids = vec![EMPTY; w * h];
        let mut depth = vec![f64::NEG_INFINITY; w * h];
        for (i, t) in mesh.triangles().iter().enumerate() {
            projection.raster(*t, camera.size, |j, z| {
                if z > depth[j] {
                    depth[j] = z;
                    ids[j] = i as u32;
                }
            });
        }
        Self {
            camera,
            ids,
            projection,
            hover: None,
            texture: None,
        }
    }

    fn dab(
        &self,
        mesh: &Mesh,
        target: PaintTarget,
        brush: SeamBrush,
    ) -> Result<Option<SeamMap>, String> {
        let scale = self.projection.scale;
        let [w, h] = self.camera.size;
        let range = |i: usize, limit: usize| {
            let (a, b) = (brush.from[i], brush.to[i]);
            ((a.min(b) - brush.radius) * scale) as usize
                ..(((a.max(b) + brush.radius) * scale).ceil() as usize).min(limit)
        };
        let mut faces = std::collections::BTreeSet::new();
        for y in range(1, h) {
            for x in range(0, w) {
                let id = self.ids[y * w + x];
                if id != EMPTY {
                    faces.insert(id as usize);
                }
            }
        }
        mesh.facet_stroke(
            target,
            brush,
            faces,
            |p| {
                let [x, y, _] = self.projection.project(p);
                [x, y]
            },
            |id, [x, y]| {
                let (x, y) = ((scale * x) as usize, (scale * y) as usize);
                x < w && y < h && self.ids[y * w + x] == id as u32
            },
        )
    }

    fn image(&self, mesh: &Mesh, channel: Option<PaintTarget>) -> ui::ColorImage {
        let materials = channel.is_none();
        let target = channel.unwrap_or_default();
        let paint = mesh.facet_map(target).labels();
        let w = self.camera.size[0];
        let mut pixels: Vec<_> = self
            .ids
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                if id == EMPTY {
                    return Color32::from_rgb(17, 23, 32);
                }
                if self.hover == Some(id as usize) {
                    return Color32::GOLD;
                }
                if (i % w > 0 && self.ids[i - 1] != id) || (i >= w && self.ids[i - w] != id) {
                    return Color32::from_rgb(56, 74, 90);
                }
                if materials {
                    return paint_color(SeamPaint::Clear);
                }
                paint_color(paint.get(id as usize).copied().unwrap_or_default())
            })
            .collect();
        if materials {
            for id in mesh.filament_map().faces() {
                if self.hover == Some(id) {
                    continue;
                }
                mesh.visit_filament_face(id, |t, slot| {
                    if slot != 0 {
                        self.projection.raster(t, self.camera.size, |j, _| {
                            if self.ids[j] == id as u32 {
                                pixels[j] = filament_color(slot);
                            }
                        });
                    }
                });
            }
            return ui::ColorImage::new(self.camera.size, pixels);
        }
        for id in mesh.facet_map(target).split_faces() {
            if self.hover == Some(id) {
                continue;
            }
            mesh.visit_painted_face(target, id, |t, c| {
                if c != SeamPaint::Clear {
                    self.projection.raster(t, self.camera.size, |j, _| {
                        if self.ids[j] == id as u32 {
                            pixels[j] = paint_color(c);
                        }
                    });
                }
            });
        }
        ui::ColorImage::new(self.camera.size, pixels)
    }
}

pub fn filament_color(slot: u8) -> Color32 {
    ui::ecolor::Hsva::new((f32::from(slot) * 0.618_034).fract(), 0.76, 0.98, 1.).into()
}

pub struct Editor {
    channel: Option<PaintTarget>,
    support_history: Vec<SeamMap>,
    support_file: String,
    fuzzy_history: Vec<SeamMap>,
    fuzzy_file: String,
    slot: u8,
    colors: Vec<FilamentMap>,
    pub open: bool,
    angles: [f64; 2],
    brush: SeamPaint,
    view: Option<View>,
    file: String,
    history: Vec<SeamMap>,
    circle: bool,
    radius: f64,
    last: Option<[f64; 2]>,
    stroke: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            channel: Some(PaintTarget::Seam),
            support_history: Vec::new(),
            support_file: "supporti.json".into(),
            fuzzy_history: Vec::new(),
            fuzzy_file: "superficie-ruvida.json".into(),
            slot: 2,
            colors: Vec::new(),
            open: false,
            angles: [30., 20.],
            brush: SeamPaint::Enforced,
            view: None,
            file: "giunzioni.json".into(),
            history: Vec::new(),
            circle: false,
            radius: 1.,
            last: None,
            stroke: false,
        }
    }
}

fn remember<T>(history: &mut Vec<T>, map: T) {
    if history.len() >= 16 {
        history.remove(0);
    }
    history.push(map);
}

impl Editor {
    pub fn show(
        &mut self,
        u: &mut ui::Ui,
        session: &mut Session,
    ) -> Result<Option<String>, String> {
        let mut message = None;
        let mut changed = false;
        let previous = self.channel;
        u.horizontal_wrapped(|u| {
            u.selectable_value(&mut self.channel, Some(PaintTarget::Seam), "Giunzioni");
            u.selectable_value(&mut self.channel, Some(PaintTarget::Support), "Supporti");
            u.selectable_value(
                &mut self.channel,
                Some(PaintTarget::FuzzySkin),
                "Superficie ruvida",
            );
            u.selectable_value(&mut self.channel, None, "Filamenti");
        });
        if self.channel != previous {
            self.view = None;
            self.circle = false;
            self.stroke = false;
            self.last = None;
        }
        let target = self.channel.unwrap_or_default();
        let (history, file) = match target {
            PaintTarget::Support => {
                u.small("Dipingi la parte inferiore degli sbalzi. Attiva Genera supporti e scegli Manuali per limitare i contatti alle zone forzate.");
                (&mut self.support_history, &mut self.support_file)
            }
            PaintTarget::FuzzySkin => {
                use orca_rust_core::fuzzy::Scope;
                if self.brush == SeamPaint::Blocked {
                    self.brush = SeamPaint::Enforced;
                }
                let mut walls = session.walls();
                if walls.fuzzy.scope != Scope::Painted {
                    u.horizontal_wrapped(|u| {
                        u.small(if walls.fuzzy.scope == Scope::Off {
                            "Superficie ruvida disattivata."
                        } else {
                            "Il profilo applica la rugosità anche fuori dalle zone dipinte."
                        });
                        if u.button("Usa solo le zone dipinte").clicked() {
                            walls.fuzzy.scope = Scope::Painted;
                            session.set_walls(walls);
                            changed = true;
                        }
                    });
                } else {
                    u.small("Solo le pareti esterne dipinte in verde saranno ruvide. Tasto destro per cancellare.");
                }
                (&mut self.fuzzy_history, &mut self.fuzzy_file)
            }
            PaintTarget::Seam => (&mut self.history, &mut self.file),
        };
        u.horizontal_wrapped(|u| {
            if self.channel.is_none() {
                u.add(ui::Slider::new(&mut self.slot, 1..=32).text("Filamento"));
                u.colored_label(filament_color(self.slot), "██");
                if u.add_enabled(!self.colors.is_empty(), ui::Button::new("Annulla"))
                    .clicked()
                {
                    session.set_filament_paint(self.colors.pop().unwrap())?;
                    changed = true;
                }
                if u.button("Cancella colori").clicked() {
                    remember(
                        &mut self.colors,
                        session.source_mesh().unwrap().filament_map().clone(),
                    );
                    session.set_filament_paint(FilamentMap::default())?;
                    changed = true;
                }
            } else {
                for (brush, label, color) in [
                    (
                        SeamPaint::Enforced,
                        if target == PaintTarget::FuzzySkin {
                            "Dipingi"
                        } else {
                            "Forza"
                        },
                        Color32::LIGHT_GREEN,
                    ),
                    (SeamPaint::Blocked, "Blocca", Color32::LIGHT_RED),
                    (SeamPaint::Clear, "Gomma", Color32::LIGHT_BLUE),
                ] {
                    if target == PaintTarget::FuzzySkin && brush == SeamPaint::Blocked {
                        continue;
                    }
                    u.selectable_value(
                        &mut self.brush,
                        brush,
                        ui::RichText::new(label).color(color),
                    );
                }
                if u.add_enabled(!history.is_empty(), ui::Button::new("Annulla"))
                    .clicked()
                {
                    session.set_facet_paint(target, history.pop().unwrap())?;
                    changed = true;
                }
                if u.button("Cancella tutto").clicked() {
                    remember(
                        history,
                        session.source_mesh().unwrap().facet_map(target).clone(),
                    );
                    session.set_facet_paint(target, Vec::new())?;
                    changed = true;
                }
            }
            if u.button("Fine").clicked() {
                self.open = false;
            }
            Ok::<_, String>(())
        })
        .inner?;
        u.horizontal_wrapped(|u| {
            if self.channel.is_none() {
                u.small(
                    "Facce intere · Colori indicativi per numero di filamento · Salva nel 3MF.",
                );
                return;
            }
            u.selectable_value(&mut self.circle, false, "Faccia intera");
            u.selectable_value(&mut self.circle, true, "Cerchio");
            if self.circle {
                u.add(
                    ui::Slider::new(&mut self.radius, 0.1..=20.)
                        .logarithmic(true)
                        .text("Raggio")
                        .suffix(" mm"),
                );
            }
        });
        u.small("Trascina per dipingere. Tasto destro per cancellare. Le rotazioni qui cambiano solo la vista.");
        u.horizontal_wrapped(|u| {
            u.add(
                ui::Slider::new(&mut self.angles[0], -180.0..=180.)
                    .text("Vista")
                    .suffix("°"),
            );
            u.add(
                ui::Slider::new(&mut self.angles[1], -90.0..=90.)
                    .text("Altezza")
                    .suffix("°"),
            );
        });
        u.horizontal_wrapped(|u| {
            if self.channel.is_none() {
                return Ok(());
            }
            u.text_edit_singleline(file);
            let file = Path::new(file.trim());
            if u.button("Apri pittura").clicked() {
                let labels = session
                    .source_mesh()
                    .unwrap()
                    .read_facet_paint(target, file)?;
                remember(
                    history,
                    session.source_mesh().unwrap().facet_map(target).clone(),
                );
                session.set_facet_paint(target, labels)?;
                changed = true;
            }
            if u.button("Salva nuovo JSON").clicked() {
                let text = session.source_mesh().unwrap().facet_paint_json(target);
                OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(file)
                    .and_then(|mut f| f.write_all(text.as_bytes()))
                    .map_err(|e| e.to_string())?;
                message = Some("Pittura salvata.".into());
            }
            Ok::<_, String>(())
        })
        .inner?;
        let size = u.available_size();
        if size.x < 2. || size.y < 2. {
            return Ok(message);
        }
        let (rect, response) = u.allocate_exact_size(size, ui::Sense::click_and_drag());
        let res = (1024. / size.x.max(size.y)).min(1.);
        let camera = Camera {
            pose: session.pose(),
            angles: self.angles,
            size: [size.x, size.y].map(|d| (res * d).round().max(1.) as usize),
        };
        if self.view.as_ref().is_none_or(|v| v.camera != camera) {
            self.last = None;
            self.view = Some(View::new(session.mesh().unwrap(), camera));
        }
        let view = self.view.as_mut().unwrap();
        let [w, h] = camera.size;
        let pointer = response
            .interact_pointer_pos()
            .or_else(|| response.hover_pos())
            .filter(|pos| rect.contains(*pos));
        let pos = pointer.map(|pos| {
            let uv = (pos - rect.min) / size;
            [f64::from(uv.x) * w as f64, f64::from(uv.y) * h as f64]
        });
        let hit = pos.and_then(|[x, y]| {
            let id = view.ids[(y as usize).min(h - 1) * w + (x as usize).min(w - 1)];
            (id != EMPTY).then_some(id as usize)
        });
        let hover = hit.filter(|_| !self.circle);
        let primary = ui::PointerButton::Primary;
        let secondary = ui::PointerButton::Secondary;
        let button = |b| response.clicked_by(b) || response.dragged_by(b);
        let erase = button(secondary);
        if (!button(primary) && !erase) || hit.is_none() {
            self.stroke = false;
            self.last = None;
        } else if let (Some(i), Some(p)) = (hit, pos) {
            let color = if erase { SeamPaint::Clear } else { self.brush };
            let mesh = session.mesh().unwrap();
            if self.channel.is_none() {
                let mut map = mesh.filament_map().clone();
                map.set(i, if erase { 0 } else { self.slot })?;
                if mesh.filament_map() != &map {
                    if !self.stroke {
                        remember(&mut self.colors, mesh.filament_map().clone());
                    }
                    session.set_filament_paint(map)?;
                    self.stroke = response.dragged();
                    changed = true;
                }
            } else if self.circle {
                let to = p.map(|x| x / view.projection.scale);
                let brush = SeamBrush {
                    from: self.last.unwrap_or(to),
                    to,
                    radius: self.radius,
                    color,
                };
                if self.last != Some(to)
                    && let Some(map) = view.dab(mesh, target, brush)?
                {
                    if !self.stroke {
                        remember(
                            history,
                            session.source_mesh().unwrap().facet_map(target).clone(),
                        );
                    }
                    session.set_facet_paint(target, map)?;
                    self.stroke = response.dragged();
                    changed = true;
                }
                self.last = response.dragged().then_some(to);
            } else if mesh.facet_map(target).uniform(i) != Some(color) {
                if !self.stroke {
                    remember(
                        history,
                        session.source_mesh().unwrap().facet_map(target).clone(),
                    );
                }
                self.stroke = response.dragged();
                session.paint_facet(target, i, color)?;
                changed = true;
            }
        }
        if changed || hover != view.hover || view.texture.is_none() {
            view.hover = hover;
            let image = view.image(session.mesh().unwrap(), self.channel);
            let opts = ui::TextureOptions::NEAREST;
            if let Some(texture) = &mut view.texture {
                texture.set(image, opts);
            } else {
                view.texture = Some(u.ctx().load_texture("seam-paint", image, opts));
            }
        }
        u.painter().image(
            view.texture.as_ref().unwrap().id(),
            rect,
            ui::Rect::from_min_max(ui::Pos2::ZERO, ui::pos2(1., 1.)),
            Color32::WHITE,
        );
        if self.circle
            && let Some(cursor) = pointer
        {
            let r = (self.radius * view.projection.scale) as f32 / res;
            let painter = u.painter_at(rect);
            painter.circle_stroke(cursor, r, ui::Stroke::new(3., Color32::BLACK));
            painter.circle_stroke(cursor, r, ui::Stroke::new(1.5, paint_color(self.brush)));
        }
        if let Some(i) = hit {
            let mesh = session.mesh().unwrap();
            let label = if self.channel.is_none() {
                let mut slots = std::collections::BTreeSet::new();
                mesh.visit_filament_face(i, |_, slot| {
                    slots.insert(slot);
                });
                if slots.len() > 1 {
                    "suddivisa".into()
                } else if slots.contains(&0) {
                    "libera".into()
                } else {
                    format!("filamento {}", slots.first().unwrap())
                }
            } else {
                match mesh.facet_map(target).uniform(i) {
                    Some(SeamPaint::Enforced) if target == PaintTarget::FuzzySkin => "ruvida",
                    Some(SeamPaint::Enforced) => "forzata",
                    Some(SeamPaint::Blocked) => "bloccata",
                    Some(SeamPaint::Clear) => "libera",
                    None => "suddivisa",
                }
                .to_owned()
            };
            u.painter().text(
                rect.left_top() + ui::vec2(8., 6.),
                ui::Align2::LEFT_TOP,
                format!("Faccia {} · {label}", i + 1),
                ui::FontId::proportional(14.),
                Color32::WHITE,
            );
        }
        if changed {
            message = Some("Pittura aggiornata. Affetta per aggiornare l’anteprima.".into());
        }
        Ok(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    mod support {
        include!("../../tests/support/mod.rs");
    }

    #[test]
    fn primary_click_paints_a_visible_face_and_secondary_erases() {
        click_and_erase(Some(PaintTarget::Seam));
    }

    #[test]
    fn primary_click_paints_a_filament_and_secondary_restores_the_default() {
        click_and_erase(None);
    }

    #[test]
    fn support_click_and_erase_leave_the_seam_channel_unchanged() {
        click_and_erase(Some(PaintTarget::Support));
    }

    #[test]
    fn fuzzy_skin_is_painted_and_erased_independently() {
        click_and_erase(Some(PaintTarget::FuzzySkin));
    }

    fn click_and_erase(channel: Option<PaintTarget>) {
        let materials = channel.is_none();
        let target = channel.unwrap_or_default();
        let ctx = ui::Context::default();
        let mut editor = Editor {
            channel,
            angles: [0., 0.],
            ..Default::default()
        };
        let mut session = super::super::Studio::new().session;
        let mesh = support::stock(8., false);
        let mut stl = vec![0; 80];
        stl.extend((mesh.face_count() as u32).to_le_bytes());
        for tri in mesh.triangles() {
            stl.extend([0; 12]);
            for x in tri.iter().flatten() {
                stl.extend((*x as f32).to_le_bytes());
            }
            stl.extend([0; 2]);
        }
        session.import(&stl).unwrap();
        let pos = ui::pos2(350., 340.);
        let mut render = |events| {
            let data = ui::RawInput {
                screen_rect: Some(ui::Rect::from_min_size(
                    ui::Pos2::ZERO,
                    ui::vec2(800., 600.),
                )),
                events,
                ..Default::default()
            };
            let _ = ctx.run(data, |c| {
                ui::CentralPanel::default().show(c, |u| {
                    editor.show(u, &mut session).unwrap();
                });
            });
            let m = session.mesh().unwrap();
            assert_eq!(
                m.filament_map(),
                session.source_mesh().unwrap().filament_map()
            );
            assert_eq!(
                m.facet_map(target),
                session.source_mesh().unwrap().facet_map(target)
            );
            if target != PaintTarget::Seam {
                assert!(m.seam_paint().is_empty());
            }
            (
                m.facet_map(target).labels().to_vec(),
                m.filament_map().clone(),
            )
        };
        render(Vec::new());
        for (button, count) in [
            (ui::PointerButton::Primary, 1),
            (ui::PointerButton::Secondary, 0),
        ] {
            let click = |pressed| ui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Default::default(),
            };
            render(vec![ui::Event::PointerMoved(pos), click(true)]);
            let (labels, colors) = render(vec![click(false)]);
            assert_eq!(colors.faces().count(), if materials { count } else { 0 });
            for i in colors.faces() {
                assert!(i < 2);
                assert_eq!(colors.code(i), Some("8"));
            }
            assert_eq!(
                labels.iter().filter(|&&c| c == SeamPaint::Enforced).count(),
                if materials { 0 } else { count }
            );
            assert!(labels.iter().skip(2).all(|&c| c == SeamPaint::Clear));
        }
    }

    #[test]
    fn circular_brush_crosses_a_shared_edge_and_repaints_visible_pixels_only() {
        let mut mesh = support::stock(2., false);
        let view = View::new(
            &mesh,
            Camera {
                angles: [0., 0.],
                pose: Pose::default(),
                size: [160, 160],
            },
        );
        let [x, y, _] = view.projection.project([4., 0., 1.]);
        let brush = SeamBrush {
            from: [x - 1., y],
            to: [x + 1., y],
            radius: 0.65,
            color: SeamPaint::Blocked,
        };
        let empty = view.image(&mesh, Some(PaintTarget::Seam));
        let painted = view.dab(&mesh, PaintTarget::Seam, brush).unwrap().unwrap();
        assert_eq!(painted.split_faces().collect::<Vec<_>>(), [0, 1]);
        mesh.set_seam_paint(painted).unwrap();
        let image = view.image(&mesh, Some(PaintTarget::Seam));
        for x in [57, 70, 90, 103] {
            assert_eq!(image.pixels[80 * 160 + x], Color32::LIGHT_RED);
        }
        assert_eq!(image.pixels[80 * 160 + 37], empty.pixels[80 * 160 + 37]);
        let erased = view
            .dab(
                &mesh,
                PaintTarget::Seam,
                SeamBrush {
                    color: SeamPaint::Clear,
                    ..brush
                },
            )
            .unwrap()
            .unwrap();
        mesh.set_seam_paint(erased).unwrap();
        assert_eq!(
            view.image(&mesh, Some(PaintTarget::Seam)).pixels,
            empty.pixels
        );
    }

    #[test]
    fn orbit_picks_frontmost_faces_and_leaves_the_bore_empty() {
        let mut mesh = support::stock(2., true);
        mesh.set_seam_paint(vec![SeamPaint::Enforced; 32]).unwrap();
        let view = |angles| {
            View::new(
                &mesh,
                Camera {
                    angles,
                    pose: Pose::default(),
                    size: [160, 160],
                },
            )
        };
        let front = view([0., 0.]);
        let back = view([180., 0.]);
        let top = view([0., 90.]);
        for i in [80 * 160 + 40, 80 * 160 + 120] {
            assert!(matches!(front.ids[i], 0 | 1));
            assert!(matches!(back.ids[i], 16 | 17));
        }
        assert_eq!(top.ids[80 * 160 + 80], EMPTY);
        assert_ne!(top.ids[80 * 160 + 24], EMPTY);
        assert_eq!(front.ids[0], EMPTY);
        assert_eq!(
            front.image(&mesh, Some(PaintTarget::Seam)).pixels[80 * 160 + 40],
            Color32::LIGHT_GREEN
        );
    }
}
