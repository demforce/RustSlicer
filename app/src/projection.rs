use super::ui;
use orca_rust_core::{
    mesh::{Mesh, Point},
    slice::Point2,
};
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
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
        let across = if out[2].abs() < 0.01 {
            0.
        } else {
            -f64::from(delta.y) / (self.scale * out[2])
        };
        [along * r[0] - across * r[1], along * r[1] + across * r[0]]
    }
}
