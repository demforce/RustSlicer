use eframe::egui as ui;
use geo::{BoundingRect, Polygon, TriangulateEarcut};
use orca_rust_desktop::plate::{self, View};
use std::{path::PathBuf, thread::JoinHandle, time::Duration};

type Paths = [Option<PathBuf>; 2];
struct Loaded {
    texture: Option<Result<ui::ColorImage, String>>,
    model: Option<Result<[View; 2], String>>,
}
struct Projection {
    min: [f64; 2],
    max: [f64; 2],
    texture: ui::TextureHandle,
}

#[derive(Default)]
pub(super) struct BedView {
    paths: Paths,
    pending: Option<JoinHandle<(Paths, Loaded)>>,
    texture: Option<ui::TextureHandle>,
    model: Option<[Projection; 2]>,
    hidden: bool,
    bambu: bool,
    errors: Vec<String>,
}

impl BedView {
    pub fn configure(&mut self, paths: Paths, bambu: bool) {
        self.bambu = bambu;
        if self.paths != paths {
            self.paths = paths;
            self.model = None;
            self.texture = None;
            self.errors.clear();
            self.hidden = false;
        }
    }

    fn load(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let paths = self.paths.clone();
        self.pending = Some(std::thread::spawn(move || {
            let texture = paths[0].as_ref().map(|path| plate::texture(path, 2048));
            let model = paths[1].as_ref().map(|path| plate::model(path, 1280));
            (paths, Loaded { texture, model })
        }));
    }

    fn finish(&mut self, ctx: &ui::Context) {
        let Some(task) = self.pending.take() else {
            return;
        };
        if !task.is_finished() {
            self.pending = Some(task);
            ctx.request_repaint_after(Duration::from_millis(70));
            return;
        }
        let Ok((paths, loaded)) = task.join() else {
            self.errors.push("Lettura del piatto interrotta.".into());
            return;
        };
        // A different profile may have been applied during rasterization.
        if paths != self.paths {
            return;
        }
        self.errors.clear();
        self.hidden = false;
        self.texture = match loaded.texture {
            Some(Ok(image)) => {
                Some(ctx.load_texture("plate artwork", image, ui::TextureOptions::LINEAR))
            }
            Some(Err(e)) => {
                self.errors.push(format!("Texture · {e}"));
                None
            }
            None => None,
        };
        self.model = match loaded.model {
            Some(Ok(views)) => Some(views.map(|v| Projection {
                texture: ctx.load_texture("plate STL", v.image, ui::TextureOptions::LINEAR),
                min: v.min,
                max: v.max,
            })),
            Some(Err(e)) => {
                self.errors.push(format!("Modello · {e}"));
                None
            }
            None => None,
        };
    }

    pub fn controls(&mut self, u: &mut ui::Ui, editor: &mut super::profiles::Editor) {
        self.finish(u.ctx());
        let present = self.paths.iter().any(Option::is_some);
        ui::CollapsingHeader::new("Aspetto del piatto")
            .default_open(present)
            .show(u, |u| {
                for (i, key) in ["Texture", "Modello"].iter().enumerate() {
                    if let Some(path) = &self.paths[i] {
                        let filename = path.file_name().unwrap_or_default().to_string_lossy();
                        u.add(ui::Label::new(format!("{key} · {filename}")).truncate())
                            .on_hover_text(path.display().to_string());
                    }
                }
                if self.pending.is_some() {
                    u.horizontal(|u| {
                        u.spinner();
                        u.label("Lettura risorse…");
                    });
                } else if present {
                    let visible = self.model.is_some() || self.texture.is_some();
                    u.horizontal(|u| {
                        let label = if visible {
                            "Ricarica"
                        } else {
                            "Carica risorse"
                        };
                        if u.button(label)
                            .on_hover_text(
                                "Controlla i percorsi prima di caricare i file del piatto.",
                            )
                            .clicked()
                        {
                            self.load();
                            u.ctx().request_repaint();
                        }
                        let toggle = if self.hidden { "Mostra" } else { "Nascondi" };
                        if visible && u.button(toggle).clicked() {
                            self.hidden = !self.hidden;
                        }
                    });
                }
                for error in &self.errors {
                    u.colored_label(ui::Color32::LIGHT_RED, error);
                }
                if u.small_button("Modifica percorsi nel profilo…").clicked() {
                    editor.edit_plate();
                }
                u.small("PNG, SVG e STL locali. Le risorse non modificano il taglio.");
            });
    }

    pub fn paint(
        &self,
        p: &ui::Painter,
        edge: &Polygon,
        top: bool,
        scale: f32,
        project: impl Fn(f64, f64, f64) -> ui::Pos2,
    ) {
        if self.hidden {
            return;
        }
        if let Some(model) = &self.model {
            let view = &model[usize::from(top)];
            let bounds = edge.bounding_rect().unwrap();
            let base = bounds.center();
            let mut shift = base;
            // Bed3D::update_model_offset uses a special origin on BBL meshes.
            if self.paths[1]
                .as_ref()
                .is_some_and(|s| s.to_string_lossy().contains("bbl-3dp-"))
            {
                shift = base - bounds.max() * 0.5;
            }
            let center = project(shift.x, shift.y, -0.45);
            let point = |[x, y]: [f64; 2]| center + ui::vec2(x as f32, y as f32) * scale;
            p.image(
                view.texture.id(),
                ui::Rect::from_min_max(point(view.min), point(view.max)),
                ui::Rect::from_min_max(ui::Pos2::ZERO, ui::pos2(1., 1.)),
                ui::Color32::WHITE,
            );
        }
        if let Some(texture) = &self.texture {
            p.add(ui::Shape::mesh(texture_mesh(
                edge,
                self.bambu,
                texture.id(),
                project,
            )));
        }
    }
}

fn texture_mesh(
    edge: &Polygon,
    bambu: bool,
    id: ui::TextureId,
    project: impl Fn(f64, f64, f64) -> ui::Pos2,
) -> ui::Mesh {
    // PartPlate::generate_logo_polygon extends the front edge of a
    // four-corner Bambu plate, without changing its printable area.
    let mut logo;
    let edge = if bambu && edge.exterior().0.len() == 5 {
        logo = edge.clone();
        let bottom = edge.bounding_rect().unwrap().min().y;
        logo.exterior_mut(|ring| {
            for q in &mut ring.0 {
                if q.y == bottom {
                    q.y -= 12.;
                }
            }
        });
        &logo
    } else {
        edge
    };
    let b = edge.bounding_rect().unwrap();
    let raw = edge.earcut_triangles_raw();
    let mut mesh = ui::Mesh::with_texture(id);
    mesh.vertices = raw
        .vertices
        .chunks_exact(2)
        .map(|p| {
            let (x, y) = (p[0], p[1]);
            ui::epaint::Vertex {
                pos: project(x, y, 0.),
                uv: ui::pos2(
                    ((x - b.min().x) / b.width()) as f32,
                    ((b.max().y - y) / b.height()) as f32,
                ),
                color: ui::Color32::WHITE,
            }
        })
        .collect();
    mesh.indices = raw.triangle_indices.into_iter().map(|i| i as u32).collect();
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::polygon;

    #[test]
    fn texture_follows_concave_boundaries_and_negative_origins() {
        let poly = polygon![(x:-4.,y:-3.),(x:4.,y:-3.),(x:4.,y:0.),(x:0.,y:0.),(x:0.,y:3.),(x:-4.,y:3.),(x:-4.,y:-3.)];
        let mesh = texture_mesh(&poly, false, ui::TextureId::default(), |x, y, _| {
            ui::pos2(x as f32, y as f32)
        });
        assert!(mesh.is_valid());
        let area: f32 = mesh
            .indices
            .chunks_exact(3)
            .map(|indices| {
                let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[indices[i] as usize].pos);
                ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() * 0.5
            })
            .sum();
        assert_eq!(area, 36.);
        for v in mesh.vertices {
            assert_eq!(v.uv, ui::pos2((v.pos.x + 4.) / 8., (3. - v.pos.y) / 6.));
        }
    }

    #[test]
    fn logo_extension_leaves_machine_bounds_alone() {
        let edge = geo::Rect::new((0., 0.), (200., 200.)).to_polygon();
        let mesh = texture_mesh(&edge, true, ui::TextureId::default(), |x, y, _| {
            ui::pos2(x as f32, y as f32)
        });
        assert!(mesh.vertices.iter().any(|v| v.pos.y == -12.));
        assert_eq!(edge.bounding_rect().unwrap().min().y, 0.);
    }

    #[test]
    fn stale_results_are_discarded_and_failed_stl_keeps_texture() {
        let ctx = ui::Context::default();
        let mut bed = BedView::default();
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/plates");
        let paths = [Some(base.join("desk.svg")), Some(base.join("missing.stl"))];
        let finish = |bed: &mut BedView| {
            while !bed.pending.as_ref().unwrap().is_finished() {
                std::thread::sleep(Duration::from_millis(5));
            }
            bed.finish(&ctx);
        };
        bed.configure(paths.clone(), false);
        bed.load();
        bed.configure([None, None], false);
        finish(&mut bed);
        assert!(bed.texture.is_none() && bed.errors.is_empty());
        bed.configure(paths, false);
        bed.load();
        finish(&mut bed);
        assert!(bed.texture.is_some() && bed.model.is_none());
        assert_eq!(bed.errors.len(), 1);
        let id = bed.texture.as_ref().unwrap().id();
        let edge = geo::Rect::new((0., 0.), (200., 200.)).to_polygon();
        for top in [true, false] {
            let out = ctx.run(ui::RawInput::default(), |ctx| {
                bed.paint(&ctx.debug_painter(), &edge, top, 1., |x, y, z| {
                    let [a, b] = plate::project([x, y, z], top);
                    ui::pos2(a as f32 + 150., b as f32 + 250.)
                });
            });
            assert!(ctx.tessellate(out.shapes, out.pixels_per_point).iter().any(
                |p| matches!(&p.primitive,ui::epaint::Primitive::Mesh(m) if m.texture_id==id)
            ));
        }
        bed.configure([None, None], false);
        assert!(bed.texture.is_none() && bed.errors.is_empty());
    }
}
