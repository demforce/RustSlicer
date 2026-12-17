//! Orthographic camera shared by mesh picking, the build plate and both GPU views.
use super::ui;
use orca_rust_core::{
    mesh::{Mesh, Point},
    slice::{Point2, Volume},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Iso,
    Top,
    Front,
    Side,
}

#[derive(Clone, Copy)]
pub struct Camera {
    pub yaw: f64,
    pub pitch: f64,
    pub target: Point,
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 35.,
            pitch: 35.264,
            target: [0.; 3],
            zoom: 1.,
        }
    }
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

pub fn model_center(mesh: &Mesh, position: Point2) -> Point {
    let b = mesh.bounds();
    let [x, y, _] = b.center();
    [x + position[0], y + position[1], b.size()[2] * 0.5]
}

impl Camera {
    pub fn preset(&mut self, view: View) {
        (self.yaw, self.pitch) = match view {
            View::Iso => (35., 35.264),
            View::Top => (0., 90.),
            View::Front => (0., 0.),
            View::Side => (90., 0.),
        };
    }

    pub fn orbit(&mut self, delta: ui::Vec2) {
        self.yaw = (self.yaw - f64::from(delta.x) * 0.4).rem_euclid(360.);
        self.pitch = (self.pitch + f64::from(delta.y) * 0.4).clamp(0., 90.);
    }

    pub fn axes(&self) -> [Point; 3] {
        let (s, c) = self.yaw.to_radians().sin_cos();
        let (p, q) = self.pitch.to_radians().sin_cos();
        [[c, s, 0.], [-s * p, c * p, q], [s * q, -c * q, p]]
    }

    pub fn fit(&mut self, rect: ui::Rect, volume: Volume, model: Option<(&Mesh, Point2)>) {
        let (size, margin) = if let Some((m, pos)) = model {
            self.target = model_center(m, pos);
            (m.bounds().size(), 0.76)
        } else {
            self.target = [volume.x / 2., volume.y / 2., 0.];
            ([volume.x, volume.y, 0.], 0.90)
        };
        let [right, up, _] = self.axes();
        let ratio =
            |axis: Point, points: f32| f64::from(points) / dot(size, axis.map(f64::abs)).max(1e-8);
        self.zoom = (margin * ratio(right, rect.width()).min(ratio(up, rect.height()))
            / base_scale(rect, volume))
        .clamp(0.000001, 1e6);
    }

    pub fn frame(&self, rect: ui::Rect, volume: Volume) -> Frame {
        Frame {
            rect,
            axes: self.axes(),
            target: self.target,
            scale: self.zoom * base_scale(rect, volume),
        }
    }

    pub fn pan(&mut self, delta: ui::Vec2, scale: f64) {
        let [right, up, _] = self.axes();
        for i in 0..3 {
            self.target[i] += (-right[i] * f64::from(delta.x) + up[i] * f64::from(delta.y)) / scale;
        }
    }
}

fn base_scale(rect: ui::Rect, v: Volume) -> f64 {
    f64::from(rect.width().min(rect.height()).max(1.)) / v.x.max(v.y)
}

pub struct Frame {
    pub rect: ui::Rect,
    pub axes: [Point; 3],
    pub target: Point,
    pub scale: f64,
}

impl Frame {
    pub fn project(&self, world: Point) -> ui::Pos2 {
        let v = sub(world, self.target);
        self.rect.center()
            + ui::vec2(
                (dot(v, self.axes[0]) * self.scale) as f32,
                (-dot(v, self.axes[1]) * self.scale) as f32,
            )
    }

    // Orthographic ray vs triangle: project onto the plane perpendicular to the
    // ray, then check barycentric signs. Only a yes/no hit is needed for one STL.
    pub fn hit(&self, m: &Mesh, pos: Point2, cursor: ui::Pos2) -> bool {
        let delta = cursor - self.rect.center();
        let [r, u, _] = self.axes;
        let origin = [
            self.target[0] - pos[0],
            self.target[1] - pos[1],
            self.target[2] + m.bounds().min[2],
        ];
        let xy = |p: Point| {
            let d = sub(p, origin);
            [
                dot(d, r) - f64::from(delta.x) / self.scale,
                dot(d, u) + f64::from(delta.y) / self.scale,
            ]
        };
        let cross = |a: Point2, b: Point2| a[0] * b[1] - a[1] * b[0];
        m.triangles().iter().any(|t| {
            let [a, b, c] = t.map(xy);
            let edges = [cross(a, b), cross(b, c), cross(c, a)];
            edges.iter().sum::<f64>().abs() > 1e-12
                && (edges.iter().all(|e| *e >= 0.) || edges.iter().all(|e| *e <= 0.))
        })
    }

    // Invert the projected XY plane. An edge-on view exposes only one axis.
    pub fn plate_delta(&self, delta: ui::Vec2) -> Point2 {
        let [r, _, out] = self.axes;
        let along = f64::from(delta.x) / self.scale;
        let across = if out[2] < 0.01 {
            0.
        } else {
            -f64::from(delta.y) / (self.scale * out[2])
        };
        [along * r[0] - across * r[1], along * r[1] + across * r[0]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support;

    #[test]
    fn camera_picking_misses_the_hole_and_recovers_plate_motion() {
        let mesh = support::stock(2., true);
        let vol = Volume {
            x: 256.,
            y: 256.,
            z: 256.,
        };
        let rect = ui::Rect::from_min_size(ui::pos2(5., 30.), ui::vec2(740., 480.));
        let pos = [30., 50.];
        let mut cam = Camera::default();
        cam.preset(View::Top);
        cam.fit(rect, vol, Some((&mesh, pos)));
        let f = cam.frame(rect, vol);
        assert!(!f.hit(&mesh, pos, rect.center()));
        assert!(f.hit(&mesh, pos, f.project([31., 51., 2.])));
        assert!(!f.hit(&mesh, pos, f.project([39., 54., 0.])));
        cam.orbit(ui::vec2(55., -100.));
        cam.pan(ui::vec2(12., -40.), f.scale);
        let f = cam.frame(rect, vol);
        let delta = f.plate_delta(f.project([36., 47., 0.]) - f.project([31., 51., 0.]));
        assert!((delta[0] - 5.).abs() < 1e-5 && (delta[1] + 4.).abs() < 1e-5);
    }
}
