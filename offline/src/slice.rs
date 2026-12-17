use crate::mesh::{Mesh, Triangle};
use std::collections::{BTreeMap, BTreeSet};

pub type Point2 = [f64; 2];
type Grid = [i64; 2];
const SCALE: f64 = 1_000_000.;
const MAX_TRIANGLE_LAYER_PAIRS: usize = 30_000_000;
const MAX_LAYERS: usize = 5_000;
const SHAPE_ERROR: &str = "Contorni ambigui o aperti: slicing interrotto.";

#[derive(Debug)]
pub struct Layer {
    pub z: f64,
    pub top: f64,
    pub thickness: f64,
    pub contours: Vec<Vec<Point2>>,
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Volume {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Volume {
    pub fn is_valid(self) -> bool {
        [self.x, self.y, self.z]
            .iter()
            .all(|v| v.is_finite() && *v > 0. && *v <= 1_000.)
    }

    /// Translation of the transformed bounding box to the plate center.
    pub fn center_offset(self, mesh: &Mesh) -> Point2 {
        let [x, y, _] = mesh.bounds().center();
        [self.x / 2. - x, self.y / 2. - y]
    }

    /// Validate the positioned mesh and return its original base Z and height.
    pub fn check_placement(self, mesh: &Mesh, offset: Point2) -> Result<(f64, f64), String> {
        if !self.is_valid() || offset.iter().any(|x| !x.is_finite()) {
            return Err("Volume o posizione non validi.".into());
        }
        let bounds = mesh.bounds();
        for (i, limit) in [self.x, self.y].into_iter().enumerate() {
            if bounds.min[i] + offset[i] < 0. || bounds.max[i] + offset[i] > limit {
                return Err("Il modello esce dalla superficie del piatto.".into());
            }
        }
        let bottom = bounds.min[2];
        let extent = bounds.max[2] - bottom;
        if extent <= 0. || extent > self.z {
            return Err("Altezza del modello fuori volume.".into());
        }
        Ok((bottom, extent))
    }
}

pub fn contours(
    mesh: &Mesh,
    volume: Volume,
    offset: [f64; 2],
    height: f64,
) -> Result<Vec<Layer>, String> {
    if !(0.02..=2.).contains(&height) {
        return Err("Altezza strato non valida.".into());
    }
    let (bottom, extent) = volume.check_placement(mesh, offset)?;
    // Binary STL coordinates are f32. An exact multiple of the requested
    // height can round just above the last layer (e.g. 4.8 mm at 0.2 mm).
    let count = extent / height;
    let n = ((count - count * f64::from(f32::EPSILON) / 2.).ceil() as usize).max(1);
    if n > MAX_LAYERS || mesh.face_count().saturating_mul(n) > MAX_TRIANGLE_LAYER_PAIRS {
        return Err("Modello o numero di strati oltre il limite di questa versione.".into());
    }
    let mut layers = Vec::with_capacity(n);
    for i in 0..n {
        let start = (i as f64) * height;
        let end = if i + 1 == n {
            extent
        } else {
            (i + 1) as f64 * height
        };
        let z = start + (end - start) / 2.;
        let plane = bottom + z;
        let mut next = BTreeMap::<Grid, Grid>::new();
        let mut has_incoming = BTreeSet::<Grid>::new();
        for face in mesh.triangles() {
            if let Some((a, b)) = intersect(face, plane, offset)
                && (next.insert(a, b).is_some() || !has_incoming.insert(b))
            {
                return Err(SHAPE_ERROR.into());
            }
        }
        let mut paths = Vec::new();
        while let Some((&start, _)) = next.first_key_value() {
            let mut here = start;
            let mut ring = Vec::new();
            loop {
                ring.push(here);
                here = next.remove(&here).ok_or(SHAPE_ERROR)?;
                if here == start {
                    break;
                }
            }
            let mut linear = Vec::new();
            for j in 0..ring.len() {
                let a = ring[(j + ring.len() - 1) % ring.len()];
                let b = ring[j];
                let c = ring[(j + 1) % ring.len()];
                let [ux, uy] = [b[0] - a[0], b[1] - a[1]].map(i128::from);
                let [vx, vy] = [c[0] - b[0], c[1] - b[1]].map(i128::from);
                // Rounding to the grid can introduce a one-micron kink.
                if (ux * vy - uy * vx).abs() > (ux.abs() + uy.abs() + vx.abs() + vy.abs())
                    || ux * vx + uy * vy < 0
                {
                    linear.push(b.map(|x| x as f64 / SCALE));
                }
            }
            if linear.len() < 3 {
                return Err(SHAPE_ERROR.into());
            }
            linear.push(linear[0]);
            paths.push(linear);
        }
        layers.push(Layer {
            z,
            top: end,
            thickness: end - start,
            contours: paths,
        });
    }
    if layers.iter().all(|l| l.contours.is_empty()) {
        return Err("Nessuna sezione stampabile trovata.".into());
    }
    Ok(layers)
}

fn intersect(t: &Triangle, z: f64, offset: [f64; 2]) -> Option<(Grid, Grid)> {
    let (mut up, mut down) = (None, None);
    for i in 0..3 {
        let (p, q) = (t[i], t[(i + 1) % 3]);
        if (p[2] <= z) == (q[2] <= z) {
            continue;
        }
        let rising = p[2] < q[2];
        let (a, b) = if rising { (p, q) } else { (q, p) };
        let ratio = (z - a[2]) / (b[2] - a[2]);
        let xy = std::array::from_fn(|j| {
            ((a[j] + (b[j] - a[j]) * ratio + offset[j]) * SCALE).round() as i64
        });
        if rising {
            up = Some(xy);
        } else {
            down = Some(xy);
        }
    }
    match (down, up) {
        (Some(a), Some(b)) if a != b => Some((a, b)),
        _ => None,
    }
}
