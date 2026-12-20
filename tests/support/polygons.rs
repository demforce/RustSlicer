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
