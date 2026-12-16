//! Independent dimensional model in the nozzle frame. The lower shroud is
//! lofted from its footprint and edge radius. Upper accessories are envelopes.
use super::Face;
use crate::mesh::Point;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

type Ring = Vec<Point>;
struct Model(Vec<Face>);

impl Model {
    fn triangle(&mut self, solid: u8, a: Point, b: Point, c: Point) {
        self.0.push(Face {
            solid,
            vertices: [a, b, c],
        });
    }

    // Corresponding counterclockwise convex sections, ordered bottom to top.
    fn loft(&mut self, id: u8, rings: &[Ring]) {
        let first = &rings[0];
        let last = rings.last().unwrap();
        let n = first.len();
        for j in 2..n {
            self.triangle(id, first[0], first[j], first[j - 1]);
            self.triangle(id, last[0], last[j - 1], last[j]);
        }
        for pair in rings.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            for i in 0..n {
                let j = (i + 1) % n;
                self.triangle(id, a[i], a[j], b[j]);
                self.triangle(id, a[i], b[j], b[i]);
            }
        }
    }

    fn block(&mut self, id: u8, lo: Point, hi: Point, r: f64) {
        self.loft(
            id,
            &[lo[2], hi[2]].map(|z| rounded([lo[0], lo[1], hi[0], hi[1]], z, r)),
        );
    }

    fn column(&mut self, id: u8, x: f64, y: f64, z: f64, top: f64, r: f64) {
        self.loft(id, &[z, top].map(|h| circle(x, y, h, r)));
    }

    fn shroud(&mut self) {
        // A 2 mm rolled edge around the underside. Two tapered arms leave
        // an opening at the front. The blower reaches furthest towards +Y.
        let mut back = Vec::new();
        let mut arms = [Vec::new(), Vec::new()];
        for i in 0..=32 {
            let angle = f64::from(i) * FRAC_PI_2 / 32.;
            let d = 2. * angle.sin();
            let z = 5.4 + 2. * (1. - angle.cos());
            let r = 26.5 + d;
            let mut ring = vec![[-r, 15.5, z], [r, 15.5, z]];
            for j in 0..=128 {
                let a = PI * f64::from(j) / 128.;
                ring.push([r * a.cos(), 43.5 + r * a.sin(), z]);
            }
            back.push(ring);
            // The inner wall slopes inwards near the lower air outlet.
            let inside = (12.25 - 1.35 * (z - 5.4)).max(9.55);
            let front = -15.7156 - d.max(0.001);
            let mut wing = vec![[inside, front, z], [23.23, front, z]];
            for j in 1..=16 {
                let a = 1.466 * f64::from(j) / 16.;
                wing.push([
                    23.23 + d.max(0.001) * a.sin(),
                    -15.7156 - d.max(0.001) * a.cos(),
                    z,
                ]);
            }
            wing.extend([[r, 15.5, z], [inside, 15.5, z]]);
            arms[0].push(
                wing.iter()
                    .rev()
                    .map(|&[x, y, z]| [-x, y, z])
                    .collect::<Ring>(),
            );
            arms[1].push(wing);
        }
        let extend = |rings: &mut Vec<Ring>, z: f64| {
            rings.push(
                rings
                    .last()
                    .unwrap()
                    .iter()
                    .map(|&[x, y, _]| [x, y, z])
                    .collect(),
            );
        };
        extend(&mut back, 20.4);
        self.loft(23, &back);
        for mut arm in arms {
            extend(&mut arm, 12.);
            let mut top = arm.last().unwrap().clone();
            for p in &mut top {
                p[1] = 15.5 + (p[1] - 15.5) * 0.27;
                p[2] = 21.;
            }
            arm.push(top);
            self.loft(23, &arm);
        }
        for x in [-27.5, 27.5] {
            self.block(23, [x - 1., 15.5, 20.4], [x + 1., 27.9, 30.4], 0.5);
        }
        self.column(8, 0., 43.5, 20.4, 22., 18.);
        for i in 0..6 {
            let x = f64::from(i) * 4. - 10.;
            self.block(20, [x - 0.8, 31., 22.], [x + 0.8, 56., 22.6], 0.6);
        }
    }

    fn hotend(&mut self) {
        // The cone has a 1 mm terminal diameter. Collision handling of the
        // extrusion zone uses a separate circumscribed analytic cone.
        self.loft(
            19,
            &[
                circle(0., 0., 0., 0.5),
                circle(0., 0., 2., 1.5),
                circle(0., 0., 3., 1.5),
            ],
        );
        self.loft(
            19,
            &[
                rounded([-2.5, -2.5, 2.5, 4.], 3., 1.),
                rounded([-5., -2.5, 5., 5.1], 5.5, 1.),
                rounded([-5., -2.5, 5., 5.1], 29., 1.),
            ],
        );
        self.loft(
            22,
            &[
                rounded([-4.75, -4.8, 4.75, 5.7], 2.7, 0.5),
                rounded([-7.75, -7.8, 7.75, 8.7], 5.7, 1.),
                rounded([-7.75, -7.8, 7.75, 10.2], 7.2, 1.),
                rounded([-7.75, -7.8, 7.75, 10.2], 12., 1.),
                rounded([-11.5, -8.8, 11.5, 10.2], 18., 1.),
                rounded([-11.5, -8.8, 11.5, 10.2], 28., 1.),
            ],
        );
        self.block(20, [-8.325, -10.5, 29.], [8.325, 10.5, 49.5], 1.);
        for i in 0..5 {
            let z = 30. + f64::from(i) * 3.;
            self.block(18, [-9., -11., z], [9., 10.5, z + 1.], 0.75);
        }
    }

    fn carriage(&mut self) {
        self.block(21, [-26.5, 10., 24.4], [26.5, 26., 100.], 2.);
        self.block(2, [-26.5, -15., 26.4], [26.5, 12., 100.4], 3.);
        self.block(17, [-27.5, -5.5, 28.4], [-26.5, 17.5, 51.4], 0.4);
        self.block(7, [23., -5., 41.4], [34.5, 5.4, 94.4], 2.);
        self.block(8, [-16.5, 19.5, 26.4], [16.5, 31.5, 54.4], 2.);
        self.block(21, [-18.5, 25., 54.4], [18.5, 58.6, 100.], 3.);
        self.block(21, [-26.5, 45., 69.], [26.5, 68.5, 102.], 3.);
        self.block(21, [-10.5, 41., 102.], [10.5, 61., 116.], 3.);
        self.column(21, 0., 0., 100.4, 107.8, 9.);
        self.column(21, 0., 0., 107.8, 150.4, 7.5);
        for (i, (x, y)) in [(-3.5, 3.5), (-3.5, -3.5), (3.5, -3.5), (3.5, 3.5)]
            .into_iter()
            .enumerate()
        {
            self.column(3 + i as u8, x, y, 150.4, 152.9, 3.25);
        }
        // Front indicator and recessed spokes, axis towards -Y.
        for (id, r, y, end) in [
            (1, 11.5, 14.9, 19.),
            (12, 9.75, 19., 19.8),
            (15, 2.5, 19.8, 20.5),
        ] {
            self.loft(
                id,
                &[y, end].map(|d| {
                    circle(6., 65.9, d, r)
                        .iter()
                        .map(|&[x, z, h]| [x, -h, z])
                        .collect()
                }),
            );
        }
        for (i, angle) in (0..6).map(|k| TAU * f64::from(k) / 6.).enumerate() {
            let (x, z) = (6. + 6.75 * angle.cos(), 65.9 + 6.75 * angle.sin());
            self.loft(
                [9, 10, 11, 13, 14, 16][i],
                &[19.8, 20.5].map(|d| {
                    circle(x, z, d, 1.45)
                        .iter()
                        .map(|&[x, z, h]| [x, -h, z])
                        .collect()
                }),
            );
        }
        // Strain relief and a quarter bend of the stationary cable.
        self.column(24, 0., 54., 116., 126., 6.);
        self.column(24, 0., 54., 126., 144., 2.5);
        let mut cable = Vec::new();
        for j in 0..=24 {
            let a = FRAC_PI_2 * f64::from(j) / 24.;
            cable.push(
                circle(0., 54., 0., 2.5)
                    .iter()
                    .map(|&[x, y, _]| [19.9 + (x - 19.9) * a.cos(), y, 144. + (19.9 - x) * a.sin()])
                    .collect::<Ring>(),
            );
        }
        cable.push(
            cable
                .last()
                .unwrap()
                .iter()
                .map(|&[_, y, z]| [25., y, z])
                .collect(),
        );
        self.loft(24, &cable);
    }
}

fn circle(x: f64, y: f64, z: f64, r: f64) -> Ring {
    (0..64)
        .map(|j| {
            let a = TAU * f64::from(j) / 64.;
            [x + r * a.cos(), y + r * a.sin(), z]
        })
        .collect()
}
fn rounded([l, b, r, t]: [f64; 4], z: f64, rad: f64) -> Ring {
    let mut ring = Vec::new();
    for (i, [x, y]) in [
        [r - rad, t - rad],
        [l + rad, t - rad],
        [l + rad, b + rad],
        [r - rad, b + rad],
    ]
    .into_iter()
    .enumerate()
    {
        for j in 0..=8 {
            let a = FRAC_PI_2 * (i as f64 + f64::from(j) / 8.);
            ring.push([x + rad * a.cos(), y + rad * a.sin(), z]);
        }
    }
    ring
}

pub(super) fn generate() -> Vec<Face> {
    let mut model = Model(Vec::new());
    model.hotend();
    model.shroud();
    model.carriage();
    model.0
}
