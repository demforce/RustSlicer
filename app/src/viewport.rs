use super::{ACCENT, DANGER, Studio, Toolhead, View, gpu, projection::Frame, shell, ui};
use solidcraft_theme::Tokens;
use solidcraft_ui_kit::view_compass::{self, Compass, ViewAction, ViewAxes};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use ui::{Color32, Rect, Stroke, vec2};

// Render adjoining facets without individual outline miters or AA seams.
fn facet(mesh: &mut ui::Mesh, vertices: &[ui::Pos2], color: Color32) {
    let start = mesh.vertices.len() as u32;
    for (i, &point) in vertices.iter().enumerate() {
        mesh.colored_vertex(point, color);
        if i >= 2 {
            mesh.add_triangle(start, start + i as u32 - 1, start + i as u32);
        }
    }
}

pub struct Camera {
    moving: Option<ui::Pos2>,
    yaw: f64,
    pitch: f64,
    pub pan: ui::Vec2,
    pub grid: bool,
    drag: view_compass::Drag,
    head: crate::cad_view::HeadView,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            moving: None,
            yaw: 0.72,
            pitch: 0.53,
            pan: ui::Vec2::ZERO,
            grid: true,
            drag: Default::default(),
            head: Default::default(),
        }
    }
}
impl Camera {
    pub fn reset_angles(&mut self) {
        self.yaw = Self::default().yaw;
        self.pitch = Self::default().pitch;
    }
    pub fn snap(&mut self, [x, y, z]: [f64; 3]) {
        self.pitch = z.asin();
        self.yaw = if z.abs() == 1. { 0. } else { x.atan2(-y) };
    }
    fn axes(&self) -> ViewAxes {
        let (s, c) = self.yaw.sin_cos();
        let (v, h) = self.pitch.sin_cos();
        ViewAxes {
            right: [c, s, 0.],
            up: [-s * v, c * v, h],
            back: [s * h, -c * h, v],
        }
    }
}

impl Studio {
    pub(super) fn viewport(&mut self, u: &mut ui::Ui) {
        let rect = u.available_rect_before_wrap();
        let t = Tokens::get();
        let nav = Rect::from_center_size(rect.center_bottom() - vec2(0., 19.), vec2(221., 36.));
        let centre = rect.right_top() + vec2(-59., 59.);
        let hover = u
            .input(|i| i.pointer.hover_pos())
            .filter(|p| u.rect_contains_pointer(rect) && !nav.contains(*p));
        let (pressed, down, cursor, dragging, ctrl) = u.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
                i.pointer.is_decidedly_dragging(),
                i.modifiers.ctrl,
            )
        });
        if !down {
            self.camera.moving = None;
        }
        if self.view == View::Prepare
            && !self.session.non_planar()
            && let Some(mesh) = self.session.mesh()
        {
            let axes = self.camera.axes();
            let span = mesh
                .bounds()
                .size()
                .into_iter()
                .fold(0., f64::max)
                .max(0.01);
            let scale = f64::from(
                (rect.width().min(rect.height() - 35.) * 0.73 * self.zoom / span as f32).max(0.001),
            );
            let mut s = self.session.settings();
            let [x, y, _] = mesh.bounds().center();
            let frame = Frame {
                rect: rect.translate(self.camera.pan - vec2(0., 12.)),
                axes: [axes.right, axes.up, axes.back],
                scale,
                target: [
                    x + s.position[0],
                    y + s.position[1],
                    mesh.bounds().size()[2] / 2.,
                ],
            };
            if pressed
                && !ctrl
                && let Some(at) = hover
                && at.distance(centre) > 60.
                && frame.hit(mesh, s.position, at)
            {
                self.camera.moving = Some(at);
            }
            if dragging && let (Some(last), Some(pos)) = (self.camera.moving, cursor) {
                let shift = frame.plate_delta(pos - last);
                self.camera.moving = Some(pos);
                if shift != [0.; 2] {
                    let [dx, dy] = shift;
                    let delta = frame.project([dx, dy, 0.]) - frame.project([0.; 3]);
                    self.camera.pan += delta;
                    s.position[0] += dx;
                    s.position[1] += dy;
                    self.session.set_settings(s);
                    self.clear_preview();
                }
            }
        }
        let orbit = view_compass::orbit(
            u,
            &mut self.camera.drag,
            hover.is_some() && self.camera.moving.is_none(),
            |p| rect.contains(p) && !nav.contains(p),
        );
        if let Some(step) = orbit.step {
            self.camera.yaw -= step.dx * 0.008;
            self.camera.pitch = (self.camera.pitch + step.dy * 0.008).clamp(-FRAC_PI_2, FRAC_PI_2);
        }
        let zoom = if self.view == View::Simulation {
            &mut self.sim_zoom
        } else {
            &mut self.zoom
        };
        if hover.is_some() {
            u.input(|i| {
                if i.pointer.secondary_down() || i.pointer.middle_down() {
                    self.camera.pan += i.pointer.delta();
                }
                *zoom = (*zoom * (i.smooth_scroll_delta.y * 0.003).exp() * i.zoom_delta())
                    .clamp(0.1, 12.);
            });
        }
        self.scene(u);
        let compass = Compass {
            clip: rect,
            centre,
            axes: self.camera.axes(),
            hover,
            orbiting: orbit.orbiting,
            snap_hint: false,
            home_label: "Vista iniziale".into(),
            turn_around_label: None,
        };
        if let Some(action) = view_compass::show(u, &compass) {
            match action {
                ViewAction::Home => self.command("home"),
                ViewAction::Snap { direction, .. } => self.camera.snap(direction),
                ViewAction::TurnAround => self.camera.yaw += PI,
            }
        }
        t.container_rect(u.painter(), nav, t.radius_lg, t.overlay, t.border);
        let mut bar = u.new_child(
            ui::UiBuilder::new()
                .max_rect(nav.shrink(5.))
                .id_salt("navigation"),
        );
        bar.horizontal_centered(|u| {
            u.spacing_mut().item_spacing.x = 6.;
            for (id, label) in [
                ("minus", "Riduci"),
                ("plus", "Ingrandisci"),
                ("fit", "Adatta"),
                ("home", "Vista iniziale"),
                ("top", "Vista dall’alto"),
                ("grid", "Griglia"),
            ] {
                if shell::tool(u, id, label) {
                    self.command(id);
                }
            }
        });
    }

    fn scene(&mut self, u: &ui::Ui) {
        let rect = u.available_rect_before_wrap();
        let p = u.painter_at(rect);
        let mut s = self.session.settings();
        if self.session.non_planar() {
            s.volume = self.session.machine().volume;
        }
        let axes = self.camera.axes();
        let center = rect.center() + self.camera.pan - vec2(0., 12.);
        let mut zmin = 0.;
        let (mut focus, span) = if self.view != View::Prepare
            && let Some(sim) = self.session.simulation()
        {
            sim.bounds()
        } else if let Some(mesh) = self.session.mesh() {
            let min = mesh.bounds().min;
            let max = mesh.bounds().max;
            zmin = min[2];
            let offset = [s.position[0], s.position[1], -zmin];
            (
                std::array::from_fn(|i| (min[i] + max[i]) * 0.5 + offset[i]),
                (0..3).map(|i| max[i] - min[i]).fold(0., f64::max),
            )
        } else {
            (
                [s.volume.x / 2., s.volume.y / 2., 0.],
                s.volume.x.max(s.volume.y),
            )
        };
        let zoom = if self.view == View::Simulation {
            self.sim_zoom
        } else {
            self.zoom
        };
        let cad = self.session.non_planar()
            && self.session.machine().head.cad
            && self.show_head
            && self.view != View::Prepare;
        let span = if cad { span.max(157.) } else { span };
        let scale = (rect.width().min(rect.height() - 35.) * 0.73 * zoom / span.max(0.01) as f32)
            .max(0.001);
        if self.view == View::Simulation
            && let Some(sim) = self.session.simulation()
        {
            let point = sim.frame(self.player.time).position;
            let limit = f64::from(rect.width().min(rect.height() - 35.) / scale) * 0.35;
            for j in 0..3 {
                focus[j] = focus[j].clamp(point[j] - limit, point[j] + limit);
            }
        }
        if cad {
            // Centre the whole head at fit zoom. Zooming in follows the tip.
            let point = if self.view == View::Simulation {
                self.session
                    .simulation()
                    .unwrap()
                    .frame(self.player.time)
                    .position
            } else {
                let m = &self.session.job().unwrap().layers()[self.layer].moves[self.movement];
                [m.to[0], m.to[1], m.to_z]
            };
            let factor = f64::from((2. - zoom).clamp(0., 1.));
            if span <= 157. || zoom > 1. {
                for j in 0..3 {
                    focus[j] = point[j] + factor * (focus[j] - point[j] + [0., 20., 76.][j]);
                }
            }
        }
        let project = |x: f64, y: f64, z: f64| {
            let ([a, b], _) = axes.pose([x - focus[0], y - focus[1], z - focus[2]]);
            center + vec2(a as f32, b as f32) * scale
        };
        let grid = Stroke::new(1., Color32::from_rgb(125, 155, 190));
        if self.camera.grid {
            let unit = 2_f64.powf((36. / f64::from(scale)).log2().round());
            let n = ((rect.size().length() + self.camera.pan.length()) / (unit as f32 * scale))
                .ceil()
                .min(150.) as i32;
            let [x, y, _] = focus;
            let extent = f64::from(n) * unit;
            for j in -n..=n {
                let dx = (x / unit).round() as i32 + j;
                let dy = (y / unit).round() as i32 + j;
                let line = |i: i32| {
                    Stroke::new(
                        1.,
                        Color32::from_white_alpha(if i % 5 == 0 { 16 } else { 7 }),
                    )
                };
                let a = f64::from(dx) * unit;
                let b = f64::from(dy) * unit;
                p.line_segment(
                    [project(a, y - extent, 0.), project(a, y + extent, 0.)],
                    line(dx),
                );
                p.line_segment(
                    [project(x - extent, b, 0.), project(x + extent, b, 0.)],
                    line(dy),
                );
            }
            let (w, h) = (s.volume.x, s.volume.y);
            p.add(ui::Shape::closed_line(
                vec![
                    project(0., 0., 0.),
                    project(w, 0., 0.),
                    project(w, h, 0.),
                    project(0., h, 0.),
                ],
                grid,
            ));
        }
        if self.view != View::Simulation
            && !self.session.non_planar()
            && let Some(g) = &self.graphics
            && let Some(mesh) = self.session.mesh()
        {
            let plan = self
                .session
                .job()
                .and_then(|j| j.planar())
                .filter(|_| self.view == View::Layers);
            let pan = center - rect.center();
            let target = std::array::from_fn(|i| {
                focus[i]
                    + (axes.up[i] * f64::from(pan.y) - axes.right[i] * f64::from(pan.x))
                        / f64::from(scale)
            });
            let frame = Frame {
                rect,
                axes: [axes.right, axes.up, axes.back],
                target,
                scale: f64::from(scale),
            };
            let style = gpu::Style {
                origin: if plan.is_some() { [0.; 3] } else { focus },
                depth_span: 8. * span.max(1000.),
                layer: self.layer,
                isolate: self.isolate,
                travel: self.show_travel,
                color: if self.session.placement_error().is_some() {
                    DANGER
                } else {
                    Color32::from_rgb(89, 210, 187)
                },
            };
            let slot = if plan.is_some() {
                &mut self.paths
            } else {
                &mut self.model
            };
            slot.get_or_insert_with(|| gpu::Geometry::upload(g, mesh, plan))
                .paint(g, &p, &frame, style);
            return;
        }
        if self.view == View::Simulation
            && let Some(sim) = self.session.simulation()
        {
            let frame = sim.frame(self.player.time);
            let active = self.player.active(sim);
            let layer = sim.steps()[frame.step].layer;
            let screen = |[x, y, z]: [f64; 3]| project(x, y, z);
            let width = (s.width as f32 * scale).max(1.);
            // Soft contact shadow at the base, kept off the unprinted plate.
            if frame.step >= sim.layer_steps(0).end && axes.back[2] > 0.05 {
                let (middle, _) = sim.bounds();
                let base = project(middle[0], middle[1], 0.);
                for i in 0..14 {
                    let r = span as f32 * scale * (0.5 + i as f32 * 0.016);
                    let ry = r * axes.back[2] as f32;
                    p.add(ui::Shape::ellipse_filled(
                        base + vec2(0., 6.),
                        vec2(r, ry),
                        Color32::from_black_alpha(8),
                    ));
                }
            }
            let mut material = ui::Mesh::default();
            let mut travel = Vec::new();
            for (i, from, to) in sim.visible(frame) {
                let step = &sim.steps()[i];
                if let Some([top, bottom]) = sim.ribbon(i, from, to) {
                    let color = if let Some(m) = sim.planar_move(i) {
                        super::role_color(m.role)
                    } else if step.layer == layer {
                        Color32::from_rgb(109, 189, 255)
                    } else {
                        Color32::from_rgb(150, 176, 207)
                    };
                    let mut quad = |points: [[f64; 3]; 4], tint| {
                        facet(&mut material, &points.map(screen), tint);
                    };
                    let face = if axes.back[2] >= 0. { top } else { bottom };
                    quad(face, color);
                    // Subtle edge shading distinguishes adjacent strands.
                    let edge = std::array::from_fn::<_, 4, _>(|j| {
                        let other = if j < 2 { 1 - j } else { 5 - j };
                        std::array::from_fn(|k| face[j][k] * 0.91 + face[other][k] * 0.09)
                    });
                    quad(
                        [face[0], face[3], edge[3], edge[0]],
                        color.lerp_to_gamma(Color32::BLACK, 0.20),
                    );
                    quad(
                        [face[1], face[2], edge[2], edge[1]],
                        color.lerp_to_gamma(Color32::WHITE, 0.22),
                    );

                    for k in 0..4 {
                        let j = (k + 1) % 4;
                        let dx = top[j][0] - top[k][0];
                        let dy = top[j][1] - top[k][1];
                        if axes.back[0] * dy > axes.back[1] * dx {
                            let tint = color.lerp_to_gamma(
                                Color32::BLACK,
                                if dx.abs() > dy.abs() { 0.22 } else { 0.45 },
                            );
                            quad([top[k], top[j], bottom[j], bottom[k]], tint);
                            let seam = |i: usize| {
                                std::array::from_fn(|a| bottom[i][a] * 0.85 + top[i][a] * 0.15)
                            };
                            quad(
                                [seam(k), seam(j), bottom[j], bottom[k]],
                                tint.lerp_to_gamma(Color32::BLACK, 0.19),
                            );
                        }
                    }
                } else if self.show_travel && step.layer == layer {
                    travel.push([screen(from), screen(to)]);
                }
            }
            if !material.is_empty() {
                p.add(ui::Shape::mesh(material));
            }
            for line in travel {
                p.line_segment(
                    line,
                    ui::Stroke::new(1., ui::Color32::from_rgb(123, 155, 194)),
                );
            }
            if let Some(alert) = active {
                if let Some(i) = alert.obstacle {
                    p.line_segment(
                        [screen(sim.from(i)), screen(sim.steps()[i].to)],
                        ui::Stroke::new(width + 2., DANGER),
                    );
                }
                p.line_segment(
                    [
                        screen(sim.from(alert.step)),
                        screen(sim.steps()[alert.step].to),
                    ],
                    ui::Stroke::new(2., DANGER),
                );
                p.circle_stroke(
                    screen(sim.frame(alert.time).position),
                    10.,
                    ui::Stroke::new(2., DANGER),
                );
            }
            if cad {
                self.camera
                    .head
                    .draw(&p, axes, screen(frame.position), scale, active.is_some());
            } else {
                draw_head(
                    &p,
                    project,
                    axes,
                    frame.position,
                    self.session.machine().head,
                    self.show_head,
                    active.is_some(),
                );
            }
        } else if self.view == View::Layers
            && let Some(job) = self.session.job()
        {
            for m in &job.layers()[self.layer].moves {
                if m.extrude || self.show_travel {
                    let stroke = if m.extrude {
                        ui::Stroke::new((s.width as f32 * scale).max(1.0), ACCENT)
                    } else {
                        grid
                    };
                    p.line_segment(
                        [
                            project(m.from[0], m.from[1], m.from_z),
                            project(m.to[0], m.to[1], m.to_z),
                        ],
                        stroke,
                    );
                }
            }
            if job.is_non_planar() && self.show_head {
                let m = &job.layers()[self.layer].moves[self.movement];
                if cad {
                    self.camera.head.draw(
                        &p,
                        axes,
                        project(m.to[0], m.to[1], m.to_z),
                        scale,
                        false,
                    );
                } else {
                    draw_head(
                        &p,
                        project,
                        axes,
                        [m.to[0], m.to[1], m.to_z],
                        self.session.machine().head,
                        true,
                        false,
                    );
                }
            }
        } else if let Some(m) = self.session.mesh() {
            // Signed volume also handles STL files with globally reversed normals.
            let winding = m
                .triangles()
                .iter()
                .map(|&[a, b, c]| {
                    a[0] * (b[1] * c[2] - b[2] * c[1])
                        + a[1] * (b[2] * c[0] - b[0] * c[2])
                        + a[2] * (b[0] * c[1] - b[1] * c[0])
                })
                .sum::<f64>()
                .signum();
            let mut faces = Vec::new();
            for tri in m
                .triangles()
                .iter()
                .step_by(m.face_count().div_ceil(40_000).max(1))
            {
                let [a, b, c] = *tri;
                let (x, y, z) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
                let (u, v, w) = (c[0] - a[0], c[1] - a[1], c[2] - a[2]);
                let n = [y * w - z * v, z * u - x * w, x * v - y * u];
                if axes.pose(n).1 * winding <= 0. {
                    continue;
                }
                let length = n[0].hypot(n[1]).hypot(n[2]);
                let light = ((n[2] * 0.84 - n[1] * 0.48 - n[0] * 0.23) / length).abs();
                let depth = tri.iter().map(|&v| axes.pose(v).1).sum::<f64>();
                let vertices =
                    tri.map(|[x, y, z]| project(x + s.position[0], y + s.position[1], z - zmin));
                faces.push((depth, vertices, light));
            }
            faces.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut solid = ui::Mesh::default();
            for (_, v, light) in faces {
                let c = Color32::from_rgb(90, 109, 137)
                    .lerp_to_gamma(Color32::from_rgb(226, 233, 242), light as f32);
                facet(&mut solid, &v, c);
            }
            if !solid.is_empty() {
                p.add(ui::Shape::mesh(solid));
            }
        } else {
            p.text(
                center - vec2(0., 14.),
                ui::Align2::CENTER_CENTER,
                "Trascina un modello STL sul piatto",
                solidcraft_ui_kit::type_face::semibold(18.),
                Tokens::get().text,
            );
            p.text(
                center + vec2(0., 15.),
                ui::Align2::CENTER_CENTER,
                "Oppure scegli Demo A1 nella barra dei comandi",
                ui::FontId::proportional(14.),
                Tokens::get().text_dim,
            );
        }
    }
}

fn draw_head(
    p: &ui::Painter,
    project: impl Fn(f64, f64, f64) -> ui::Pos2,
    axes: ViewAxes,
    [x, y, z]: [f64; 3],
    h: Toolhead,
    body: bool,
    danger: bool,
) {
    let color = if danger { DANGER } else { ui::Color32::GOLD };
    if body {
        for part in h.parts() {
            let vertices = part
                .corners()
                .map(|[dx, dy, dz]| project(x + dx, y + dy, z + dz));
            for i in 0..8 {
                for bit in [1, 2, 4] {
                    if i & bit == 0 {
                        p.line_segment(
                            [vertices[i], vertices[i | bit]],
                            ui::Stroke::new(1., color.gamma_multiply(0.65)),
                        );
                    }
                }
            }
        }
    }
    // The compact marker keeps the deposition point visible. The optional
    // envelope uses the actual configured cone and component extents.
    let tip = h.tip_diameter / 2.;
    let cone = (h.cone_deg / 2.).to_radians().tan();
    let height = h.nozzle_height.min(1.22);
    let radius = tip + height * cone;
    let ring = |r: f64, dz: f64, a: f64| project(x + r * a.cos(), y + r * a.sin(), z + dz);
    if body {
        for j in 0..12 {
            let a = TAU * f64::from(j) / 12.;
            let b = a + TAU / 12.;
            let r = tip + h.nozzle_height * cone;
            let v = ring(r, h.nozzle_height, a);
            let line = Stroke::new(1., color.gamma_multiply(0.7));
            p.line_segment([v, ring(r, h.nozzle_height, b)], line);
            p.line_segment([v, ring(tip, 0., a)], line);
        }
    }
    let surface = |r: f64, r2: f64, a: f64, b: f64, sides: u32, metal: Color32| {
        let mut faces = Vec::new();
        for j in 0..sides {
            let angle = TAU / f64::from(sides);
            let start = f64::from(j) * angle;
            let end = start + angle;
            let mid = (start + end) * 0.5;
            let depth = mid.cos() * axes.back[0] + mid.sin() * axes.back[1];
            let brightness = (mid + 1.68).cos().max(0.);
            let base = metal.lerp_to_gamma(Color32::BLACK, 0.5 * (1. - brightness as f32));
            let ink = base.lerp_to_gamma(Color32::WHITE, 0.5 * brightness.powi(15) as f32);
            faces.push((
                depth,
                vec![
                    ring(r, a, start),
                    ring(r, a, end),
                    ring(r2, b, end),
                    ring(r2, b, start),
                ],
                ink,
            ));
        }
        faces.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut shell = ui::Mesh::default();
        for (_, v, ink) in faces {
            facet(&mut shell, &v, ink);
        }
        p.add(ui::Shape::mesh(shell));
        let lid = (0..sides)
            .map(|j| ring(r2, b, TAU * f64::from(j) / f64::from(sides)))
            .collect();
        if axes.back[2] > 0.01 {
            p.add(ui::Shape::convex_polygon(lid, metal, Stroke::NONE));
        }
    };
    let brass = if danger {
        DANGER
    } else {
        Color32::from_rgb(240, 175, 79)
    };
    surface(tip, radius, 0., height, 32, brass);
    surface(
        radius * 1.22,
        radius * 1.22,
        height,
        height + 0.68,
        6,
        brass,
    );
    surface(
        radius * 0.8,
        radius * 0.8,
        height + 0.68,
        height + 1.06,
        24,
        Color32::from_rgb(166, 181, 205),
    );
    p.circle_filled(project(x, y, z), 3.5, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapping_centres_each_axis_and_keeps_others_orthogonal() {
        let mut camera = Camera::default();
        for (_, axis) in view_compass::AXES {
            camera.snap(axis);
            let axes = camera.axes();
            let ([x, y], depth) = axes.pose(axis);
            assert!(x.abs() < 1e-10 && y.abs() < 1e-10 && (depth - 1.).abs() < 1e-10);
            assert!(axes.pose(axes.up).0[0].abs() < 1e-10);
        }
    }
}
