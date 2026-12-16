//! Built-in A1 model, optionally replaced at startup by the registered STEP mesh.
//! Freeze the selection before building any spatial index or render cache.
mod a1;
use crate::mesh::Triangle;
use std::sync::OnceLock;

pub const CONE_DEG: f64 = 53.13010235415598;
pub struct Face {
    pub vertices: Triangle,
    pub solid: u8,
}

struct Model {
    faces: Vec<Face>,
    registered: bool,
}
static MODEL: OnceLock<Model> = OnceLock::new();

pub fn faces() -> &'static [Face] {
    &MODEL
        .get_or_init(|| Model {
            faces: a1::generate(),
            registered: false,
        })
        .faces
}

pub fn registered() -> bool {
    MODEL.get().is_some_and(|m| m.registered)
}

pub fn label() -> &'static str {
    if registered() {
        "CAD da STEP"
    } else {
        "CAD integrato"
    }
}

fn decode(data: &[u8]) -> Option<Vec<Face>> {
    let mut data = data.strip_prefix(b"A1CAD01\0")?;
    if data.len() > 16 * 1024 * 1024 {
        return None;
    }
    let mut faces = Vec::with_capacity(data.len() / 36);
    for solid in 1..=24 {
        let (header, rest) = data.split_first_chunk::<4>()?;
        let count = u32::from_le_bytes(*header) as usize;
        if count == 0 || count > rest.len() / 36 {
            return None;
        }
        let (triangles, rest) = rest.split_at(count * 36);
        data = rest;
        let mut bottom = f64::INFINITY;
        for tri in triangles.as_chunks::<36>().0 {
            let mut vertices = [[0.; 3]; 3];
            for (p, bytes) in vertices.iter_mut().flatten().zip(tri.as_chunks::<4>().0) {
                *p = f64::from(f32::from_le_bytes(*bytes));
                if !p.is_finite() || p.abs() > 170. {
                    return None;
                }
            }
            for [x, y, z] in vertices {
                if !(-28.501..=34.501).contains(&x)
                    || !(-20.501..=72.001).contains(&y)
                    || !(-0.001..=166.401).contains(&z)
                {
                    return None;
                }
                bottom = bottom.min(z);
            }
            faces.push(Face { vertices, solid });
        }
        let expected = match solid {
            19 => 0.,
            22 => 2.7,
            23 => 5.4,
            _ => bottom,
        };
        if (bottom - expected).abs() > 0.001 {
            return None;
        }
    }
    data.is_empty().then_some(faces)
}

/// Accept only the reviewed A1 assembly. The checksum identifies the supported
/// registration and solid ordering. It isn't a digital signature.
pub fn install_registered(data: &[u8]) -> Result<(), &'static str> {
    if data.len() != 9_379_760 || crc32fast::hash(data) != 0x03581e21 {
        return Err("File CAD A1 non riconosciuto o danneggiato.");
    }
    let faces = decode(data).ok_or("Geometria CAD A1 non valida.")?;
    MODEL
        .set(Model {
            faces,
            registered: true,
        })
        .map_err(|_| "Profilo A1 già inizializzato.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_profiles_are_rejected() {
        assert!(install_registered(b"A1CAD01\0").is_err());
        assert!(decode(b"A1CAD01\0\xff\xff\xff\xff").is_none());
        assert!(decode(&[0; 80]).is_none());
    }
    #[test]
    fn generated_geometry_has_finite_registered_extents() {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut seen = [false; 24];
        for f in a1::generate() {
            seen[f.solid as usize - 1] = true;
            for p in f.vertices {
                for j in 0..3 {
                    assert!(p[j].is_finite());
                    lo[j] = lo[j].min(p[j]);
                    hi[j] = hi[j].max(p[j]);
                }
            }
        }
        assert!(seen.into_iter().all(|v| v));
        assert_eq!(lo, [-28.5, -20.5, 0.]);
        assert_eq!(hi, [34.5, 72., 166.4]);
    }
}
