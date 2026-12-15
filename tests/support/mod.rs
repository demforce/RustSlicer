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
    let hole = inner.is_some();
    let wall = inner.unwrap_or(2.);
    let (b, t) = (ring(0., 8., 0.), ring(0., 8., z));
    let (ib, it) = (ring(wall, 8. - wall, 0.), ring(wall, 8. - wall, z));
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

fn from_faces(faces: Vec<Triangle>) -> Mesh {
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

// The fixtures are convex or star-shaped about the origin of the cap fan.
#[allow(dead_code)]
pub fn prism(points: &[[f64; 2]]) -> Mesh {
    let at = |i: usize, z: f64| [points[i][0], points[i][1], z];
    let mut faces = Vec::new();
    for i in 0..points.len() {
        let j = (i + 1) % points.len();
        quad(&mut faces, [at(i, 0.), at(j, 0.), at(j, 2.), at(i, 2.)]);
    }
    for i in 1..points.len() - 1 {
        faces.push([at(0, 2.), at(i, 2.), at(i + 1, 2.)]);
        faces.push([at(0, 0.), at(i + 1, 0.), at(i, 0.)]);
    }
    from_faces(faces)
}
