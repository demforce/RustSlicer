use crate::mesh::{Mesh, Triangle};
use std::collections::{BTreeMap, BTreeSet};

pub type Point2 = [f64; 2];
type Grid = [i64; 2];
const SCALE: f64 = 1_000_000.;
const MAX_TRIANGLE_LAYER_PAIRS: usize = 30_000_000;
pub(crate) const MAX_LAYERS: usize = 5_000;
const SHAPE_ERROR: &str = "Contorni ambigui o aperti: slicing interrotto.";

#[derive(Debug)]
pub struct Layer {
    pub z: f64,
    pub top: f64,
    pub thickness: f64,
    pub contours: Vec<Vec<Point2>>,
}
#[derive(Clone, Copy, Debug)]
pub struct Volume {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub fn contours(
    mesh: &Mesh,
    volume: Volume,
    offset: [f64; 2],
    height: f64,
) -> Result<Vec<Layer>, String> {
    let (bottom, extent, n) = layout(mesh, volume, offset, height)?;
    let mut layers = Vec::with_capacity(n);
    for i in 0..n {
        let start = (i as f64) * height;
        let end = (((i + 1) as f64) * height).min(extent);
        let z = start + (end - start) / 2.;
        let plane = bottom + z;
        let paths = section(mesh, plane, offset)?;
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

pub(crate) fn layout(
    mesh: &Mesh,
    volume: Volume,
    offset: Point2,
    height: f64,
) -> Result<(f64, f64, usize), String> {
    if !height.is_finite()
        || !(0.02..=2.).contains(&height)
        || offset.iter().any(|x| !x.is_finite())
        || [volume.x, volume.y, volume.z]
            .iter()
            .any(|x| !x.is_finite() || *x <= 0. || *x > 1_000.)
    {
        return Err("Volume, posizione o altezza strato non validi.".into());
    }
    let mut bottom = f64::INFINITY;
    let mut top = f64::NEG_INFINITY;
    for &[a, b, c] in mesh.triangles() {
        for [x, y, z] in [a, b, c] {
            if !(0.0..=volume.x).contains(&(x + offset[0]))
                || !(0.0..=volume.y).contains(&(y + offset[1]))
            {
                return Err("Il modello esce dalla superficie del piatto.".into());
            }
            bottom = bottom.min(z);
            top = top.max(z);
        }
    }
    let extent = top - bottom;
    if extent <= 0. || extent > volume.z {
        return Err("Altezza del modello fuori volume.".into());
    }
    let n = ((extent / height - 1e-10).ceil() as usize).max(1);
    if n > MAX_LAYERS || mesh.face_count().saturating_mul(n) > MAX_TRIANGLE_LAYER_PAIRS {
        return Err("Modello o numero di strati oltre il limite di questa versione.".into());
    }
    Ok((bottom, extent, n))
}

pub(crate) fn section(mesh: &Mesh, plane: f64, offset: Point2) -> Result<Vec<Vec<Point2>>, String> {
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
    Ok(paths)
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
