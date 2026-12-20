//! Closed support modifiers in model coordinates, before object placement.
use orca_rust_core::mesh::{Point, Triangle};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Shape {
    Box,
    Slab,
    Cylinder,
    Disc,
    Cone,
    Sphere,
    Torus,
}

pub(super) fn bounds(faces: &[Triangle]) -> (Point, Point) {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for v in faces.iter().flatten() {
        for i in 0..3 {
            lo[i] = lo[i].min(v[i]);
            hi[i] = hi[i].max(v[i]);
        }
    }
    (
        std::array::from_fn(|i| lo[i].midpoint(hi[i])),
        std::array::from_fn(|i| hi[i] - lo[i]),
    )
}

// GUI_ObjectList.cpp, primitive_angle_step: 2 microns of radial error.
fn segments(radius: f64) -> usize {
    let step = (1. - (0.002 / radius).min(1.)).acos();
    ((PI / step).ceil() as usize).clamp(16, 720)
}

// Join consecutive rings of a radial profile, winding outwards. A zero
// radius is a single shared pole. Reuse points at both angular seams.
fn revolve(profile: &[(f64, f64)], n: usize) -> Result<Vec<Triangle>, String> {
    let count = profile
        .windows(2)
        .map(|p| usize::from(p[0].0 > 0.) + usize::from(p[1].0 > 0.))
        .sum::<usize>()
        * n;
    if count > 500_000 {
        return Err("Volume troppo dettagliato. Riduci il diametro.".into());
    }
    let mut faces = Vec::with_capacity(count);
    let directions: Vec<_> = (0..n)
        .map(|i| (TAU * i as f64 / n as f64).sin_cos())
        .collect();
    for pair in profile.windows(2) {
        let point = |k: usize, j: usize| {
            let (r, z) = pair[k];
            let (s, c) = directions[j];
            [r * c, r * s, z]
        };
        for i in 0..n {
            let j = (i + 1) % n;
            let (a, b, c, d) = (point(0, i), point(0, j), point(1, j), point(1, i));
            if pair[0].0 > 0. {
                faces.push([a, b, c]);
            }
            if pair[1].0 > 0. {
                faces.push([a, c, d]);
            }
        }
    }
    Ok(faces)
}

impl Shape {
    pub(super) fn dimensions(self) -> &'static [&'static str] {
        match self {
            Self::Box | Self::Slab => &["X", "Y", "Z"],
            Self::Sphere => &["Diametro"],
            Self::Cylinder | Self::Disc | Self::Cone => &["Diametro", "Altezza"],
            Self::Torus => &["Diametro interno", "Diametro tubo"],
        }
    }

    pub(super) fn triangles(self, size: Point) -> Result<Vec<Triangle>, String> {
        let [a, b, c] = size.map(|x| x * 0.5);
        let n = segments(a);
        match self {
            Self::Box | Self::Slab => {
                let bottom = [[-a, -b, -c], [a, -b, -c], [a, b, -c], [-a, b, -c]];
                let top = bottom.map(|[x, y, _]| [x, y, c]);
                let mut out = Vec::with_capacity(12);
                let mut quad = |[p, q, r, s]: [Point; 4]| out.extend([[p, q, r], [r, s, p]]);
                quad(top);
                quad([bottom[3], bottom[2], bottom[1], bottom[0]]);
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    quad([bottom[i], bottom[j], top[j], top[i]]);
                }
                Ok(out)
            }
            Self::Cylinder | Self::Disc => revolve(&[(0., -b), (a, -b), (a, b), (0., b)], n),
            Self::Cone => revolve(&[(0., -b), (a, -b), (0., b)], n),
            Self::Sphere => {
                let stacks = n.div_ceil(2);
                let mut profile = vec![(0., -a)];
                for i in 1..stacks {
                    let (s, c) = (PI * i as f64 / stacks as f64).sin_cos();
                    profile.push((a * s, -a * c));
                }
                profile.push((0., a));
                revolve(&profile, n)
            }
            Self::Torus => {
                let steps = segments(b);
                let mut profile: Vec<_> = (0..steps)
                    .map(|i| {
                        let (s, c) = (TAU * i as f64 / steps as f64).sin_cos();
                        (a + b + b * c, b * s)
                    })
                    .collect();
                profile.push(profile[0]);
                revolve(&profile, segments(a + 2. * b))
            }
        }
    }
}

// Existing meshes may have holes or inclined sides. Transform the
// vertices directly, with scaling before rotation about the box center.
pub(super) fn transform(
    faces: &mut [Triangle],
    pivot: Point,
    scale: Point,
    rotation: Point,
    center: Point,
) {
    if scale == [1.; 3] && rotation == [0.; 3] && pivot == center {
        return;
    }
    let axes = rotation.map(|angle| match angle.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        a => a.to_radians().sin_cos(),
    });
    for p in faces.iter_mut().flatten() {
        let mut v: Point = std::array::from_fn(|i| (p[i] - pivot[i]) * scale[i]);
        for (i, (s, c)) in axes.into_iter().enumerate() {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            (v[j], v[k]) = (c * v[j] - s * v[k], s * v[j] + c * v[k]);
        }
        *p = std::array::from_fn(|i| v[i] + center[i]);
    }
}
