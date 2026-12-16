//! Closed test solids for the advanced process panel.
use std::f64::consts::TAU;
type Point = [f64; 3];
#[derive(Default)]
struct Solid(Vec<[Point; 3]>);
impl Solid {
    fn quad(&mut self, a: Point, b: Point, c: Point, d: Point) {
        self.0.extend([[a, b, c], [a, c, d]]);
    }
    fn save(self, name: &str) {
        let mut stl = vec![0; 80];
        stl.extend((self.0.len() as u32).to_le_bytes());
        for t in self.0 {
            stl.extend([0; 12]);
            for v in t.into_iter().flatten() {
                stl.extend((v as f32).to_le_bytes())
            }
            stl.extend([0; 2]);
        }
        orca_rust_core::mesh::Mesh::from_stl(&stl).unwrap();
        std::fs::write(format!("samples/{name}.stl"), stl).unwrap();
    }
}
fn main() {
    let mut solid = Solid::default();
    let ring = |i: usize, z: f64, inner: bool| {
        let a = (i % 64) as f64 * TAU / 64.;
        let (y, x) = a.sin_cos();
        let r = if inner {
            4.
        } else {
            12. / x.abs().max(y.abs())
        };
        [12. + r * x, 12. + r * y, z]
    };
    for i in 0..64 {
        let [a, b, c, d] = [
            ring(i, 0., false),
            ring(i + 1, 0., false),
            ring(i + 1, 0., true),
            ring(i, 0., true),
        ];
        let [e, f, g, h] = [a, b, c, d].map(|[x, y, _]| [x, y, 5.]);
        solid.quad(a, b, f, e);
        solid.quad(c, d, h, g);
        solid.quad(d, c, b, a);
        solid.quad(e, f, g, h);
    }
    solid.save("polyhole");
    let mut solid = Solid::default();
    let path = [
        [0., 0.],
        [8., 0.],
        [8., 10.],
        [26., 10.],
        [26., 14.],
        [0., 14.],
    ];
    let pt = |i: usize, y: f64| [path[i][0], y, path[i][1]];
    for i in 0..6 {
        let j = (i + 1) % 6;
        solid.quad(pt(i, 0.), pt(i, 10.), pt(j, 10.), pt(j, 0.));
    }
    for [a, b, c, d] in [[0, 1, 2, 5], [2, 3, 4, 5]] {
        solid.quad(pt(a, 0.), pt(b, 0.), pt(c, 0.), pt(d, 0.));
        solid.quad(pt(d, 10.), pt(c, 10.), pt(b, 10.), pt(a, 10.));
    }
    solid.save("overhang");
}
