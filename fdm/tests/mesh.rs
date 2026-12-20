use orca_rust_core::mesh::Mesh;
const POINTS: [[f32; 3]; 4] = [[0., 0., 0.], [8., 0., 0.], [0., 8., 0.], [0., 0., 8.]];
const FACES: [[usize; 3]; 4] = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]];
fn binary(faces: &[[usize; 3]], points: [[f32; 3]; 4]) -> Vec<u8> {
    let mut out = vec![0; 80];
    out[..5].copy_from_slice(b"solid");
    out.extend((faces.len() as u32).to_le_bytes());
    for face in faces {
        out.extend([0; 12]);
        for i in face {
            for v in points[*i] {
                out.extend(v.to_le_bytes());
            }
        }
        out.extend([0; 2]);
    }
    out
}
#[test]
fn supports_binary_stl_even_with_solid_header() {
    assert_eq!(
        Mesh::from_stl(&binary(&FACES, POINTS))
            .unwrap()
            .face_count(),
        4
    );
}
#[test]
fn supports_ascii_stl() {
    let mut out = String::from("solid tetra\n");
    for face in FACES {
        out.push_str("facet normal 0 0 0\nouter loop\n");
        for i in face {
            let [x, y, z] = POINTS[i];
            out.push_str(&format!("vertex {x} {y} {z}\n"));
        }
        out.push_str("endloop\nendfacet\n");
    }
    out.push_str("endsolid tetra\n");
    assert_eq!(Mesh::from_stl(out.as_bytes()).unwrap().face_count(), 4);
}
#[test]
fn rejects_truncated_open_non_finite_repeated_and_degenerate() {
    let mut truncated = binary(&FACES, POINTS);
    truncated.pop();
    assert!(Mesh::from_stl(&truncated).is_err());
    assert!(Mesh::from_stl(&binary(&FACES[..3], POINTS)).is_err());
    let mut non_finite = POINTS;
    non_finite[0][0] = f32::NAN;
    assert!(Mesh::from_stl(&binary(&FACES, non_finite)).is_err());
    assert!(Mesh::from_stl(&binary(&[FACES[0], FACES[0], FACES[0], FACES[0]], POINTS)).is_err());
    let mut degenerate = POINTS;
    degenerate[1] = degenerate[0];
    assert!(Mesh::from_stl(&binary(&FACES, degenerate)).is_err());
}
