//! Optional A1 STEP tessellation in millimetres, registered at the nozzle tip.
use crate::mesh::Triangle;
use std::sync::LazyLock;

pub const CONE_DEG: f64 = 53.13010235415598;
pub const AVAILABLE: bool = cfg!(local_a1);
#[cfg(local_a1)]
const ASSET: &[u8] = include_bytes!("../local-a1/head.bin");
#[cfg(not(local_a1))]
const ASSET: &[u8] = &[];

pub struct Face {
    pub vertices: Triangle,
    pub solid: u8,
}

pub static FACES: LazyLock<Vec<Face>> = LazyLock::new(|| {
    if !AVAILABLE {
        return Vec::new();
    }
    let mut data = ASSET.strip_prefix(b"A1CAD01\0").expect("Formato CAD A1");
    let mut faces = Vec::with_capacity(data.len() / 36);
    for solid in 1..=24 {
        let count = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
        assert!(count > 0);
        data = &data[4..];
        for _ in 0..count {
            let vertices = std::array::from_fn(|_| {
                std::array::from_fn(|_| {
                    let x = f32::from_le_bytes(data[..4].try_into().unwrap());
                    data = &data[4..];
                    f64::from(x)
                })
            });
            faces.push(Face { vertices, solid });
        }
    }
    assert!(data.is_empty());
    faces
});
