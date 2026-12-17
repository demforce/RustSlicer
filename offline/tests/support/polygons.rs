//! Original 2 mm tall prisms, shared by integration tests and the STL generator.
use orca_rust_core::{mesh::Triangle, slice::Point2};
use std::f64::consts::TAU;

pub struct Prism {
    pub outer: Vec<Point2>,
    pub hole: Vec<Point2>,
}

fn solid(outer: Vec<Point2>) -> Prism {
    Prism {
        outer,
        hole: vec![],
    }
}

fn regular(n: usize, radius: f64, x: f64) -> Vec<Point2> {
    (0..n)
        .map(|i| {
            let angle = TAU * i as f64 / n as f64;
            [x + radius * angle.cos(), 16. + radius * angle.sin()]
        })
        .collect()
}

pub fn models() -> Vec<(&'static str, Vec<Prism>)> {
    vec![
        ("diamond", vec![solid(regular(4, 6., 16.))]),
        ("triangle", vec![solid(regular(3, 6., 16.))]),
        ("hexagon", vec![solid(regular(6, 6., 16.))]),
        ("cylinder", vec![solid(regular(64, 6., 16.))]),
        (
            "elbow",
            vec![solid(vec![
                [10., 10.],
                [22., 10.],
                [22., 14.],
                [14., 14.],
                [14., 22.],
                [10., 22.],
            ])],
        ),
        (
            "ring",
            vec![Prism {
                outer: regular(8, 6., 16.),
                hole: regular(8, 3., 16.),
            }],
        ),
        (
            "islands",
            vec![solid(regular(3, 4., 10.)), solid(regular(6, 4., 22.))],
        ),
    ]
}

fn quad(faces: &mut Vec<Triangle>, [a, b, c, d]: [[f64; 3]; 4]) {
    faces.extend([[a, b, c], [a, c, d]]);
}

pub fn stl(parts: &[Prism]) -> Vec<u8> {
    let mut faces = Vec::new();
    let bottom = |[x, y]: Point2| [x, y, 0.];
    let top = |[x, y]: Point2| [x, y, 2.];
    for part in parts {
        let p = &part.outer;
        for i in 0..p.len() {
            let j = (i + 1) % p.len();
            let (a, b) = (p[i], p[j]);
            quad(&mut faces, [bottom(a), bottom(b), top(b), top(a)]);
            if part.hole.is_empty() {
                // All solid fixtures are visible from their first vertex.
                if i > 0 && j != 0 {
                    faces.push([top(p[0]), top(a), top(b)]);
                    faces.push([bottom(p[0]), bottom(b), bottom(a)]);
                }
            } else {
                let (c, d) = (part.hole[j], part.hole[i]);
                quad(&mut faces, [bottom(c), bottom(d), top(d), top(c)]);
                quad(&mut faces, [top(a), top(b), top(c), top(d)]);
                quad(&mut faces, [bottom(d), bottom(c), bottom(b), bottom(a)]);
            }
        }
    }
    binary(faces)
}

// A square pedestal or a pocket with a horizontal transition halfway up.
// Mirroring the solid exercises exposed undersides as well as exposed tops.
pub fn terrace(recess: bool, inverted: bool) -> Vec<u8> {
    let square = |a, b, z| [[a, a, z], [b, a, z], [b, b, z], [a, b, z]];
    let base = square(10., 34., 0.);
    let outer = square(10., 34., 2.4);
    let inner = square(16., 28., 2.4);
    let cap = square(16., 28., 4.8);
    let rim = square(10., 34., 4.8);
    let mut faces = Vec::new();
    quad(&mut faces, [base[3], base[2], base[1], base[0]]);
    quad(&mut faces, if recess { inner } else { cap });
    for i in 0..4 {
        let j = (i + 1) % 4;
        quad(&mut faces, [base[i], base[j], outer[j], outer[i]]);
        if recess {
            quad(&mut faces, [outer[i], outer[j], rim[j], rim[i]]);
            quad(&mut faces, [rim[i], rim[j], cap[j], cap[i]]);
            quad(&mut faces, [inner[j], inner[i], cap[i], cap[j]]);
        } else {
            quad(&mut faces, [outer[i], outer[j], inner[j], inner[i]]);
            quad(&mut faces, [inner[i], inner[j], cap[j], cap[i]]);
        }
    }
    if inverted {
        for face in &mut faces {
            face.swap(0, 1);
            for p in face {
                p[2] = 4.8 - p[2];
            }
        }
    }
    binary(faces)
}

fn binary(faces: Vec<Triangle>) -> Vec<u8> {
    let mut data = vec![0; 80];
    data.extend((faces.len() as u32).to_le_bytes());
    for face in faces {
        data.extend([0; 12]);
        for x in face.into_iter().flatten() {
            data.extend((x as f32).to_le_bytes());
        }
        data.extend([0; 2]);
    }
    data
}
