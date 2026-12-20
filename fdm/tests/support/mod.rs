use orca_rust_core::mesh::{Mesh, Triangle};
fn quad(out: &mut Vec<Triangle>, v: [[f64; 3]; 4]) {
    out.push([v[0], v[1], v[2]]);
    out.push([v[0], v[2], v[3]]);
}
fn ring(min: f64, max: f64, z: f64) -> [[f64; 3]; 4] {
    [[min, min, z], [max, min, z], [max, max, z], [min, max, z]]
}
pub fn stock(z: f64, hole: bool) -> Mesh {
    stock_inner(z, hole.then_some(2.))
}
pub fn stock_inner(z: f64, inner: Option<f64>) -> Mesh {
    frame(z, 0., 8., inner.map(|wall| (wall, 8. - wall)))
}
pub fn frame(z: f64, lo: f64, hi: f64, inner: Option<(f64, f64)>) -> Mesh {
    let hole = inner.is_some();
    let (start, end) = inner.unwrap_or((lo, hi));
    let (b, t) = (ring(lo, hi, 0.), ring(lo, hi, z));
    let (ib, it) = (ring(start, end, 0.), ring(start, end, z));
    let mut faces = Vec::new();
    for i in 0..4 {
        let j = (i + 1) % 4;
        quad(&mut faces, [b[i], b[j], t[j], t[i]]);
        if hole {
            quad(&mut faces, [ib[j], ib[i], it[i], it[j]]);
            quad(&mut faces, [t[i], t[j], it[j], it[i]]);
            quad(&mut faces, [b[j], b[i], ib[i], ib[j]]);
        }
    }
    if !hole {
        quad(&mut faces, t);
        quad(&mut faces, [b[3], b[2], b[1], b[0]]);
    }
    from_faces(faces)
}

pub fn from_faces(faces: Vec<Triangle>) -> Mesh {
    let mut stl = vec![0; 80];
    stl.extend((faces.len() as u32).to_le_bytes());
    for face in faces {
        stl.extend([0; 12]);
        for x in face.into_iter().flatten() {
            stl.extend((x as f32).to_le_bytes());
        }
        stl.extend([0; 2]);
    }
    Mesh::from_stl(&stl).unwrap()
}

#[allow(dead_code)]
pub fn loft(rings: Vec<Vec<[f64; 3]>>, center: [f64; 2]) -> Vec<Triangle> {
    let mut faces = Vec::new();
    for pair in rings.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        for i in 0..a.len() {
            let j = (i + 1) % a.len();
            faces.extend([[a[i], a[j], b[j]], [a[i], b[j], b[i]]]);
        }
    }
    for (ring, base) in [(&rings[0], true), (rings.last().unwrap(), false)] {
        for i in 0..ring.len() {
            let mut face = [
                [center[0], center[1], ring[i][2]],
                ring[i],
                ring[(i + 1) % ring.len()],
            ];
            if base {
                face.reverse();
            }
            faces.push(face);
        }
    }
    faces
}
