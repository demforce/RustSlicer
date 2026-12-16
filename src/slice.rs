use crate::job::Progress;
use crate::mesh::{Mesh, Triangle};
use rayon::prelude::*;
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
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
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
    tracked_contours(mesh, volume, offset, height, &Progress::default())
}
pub(crate) fn tracked_contours(
    mesh: &Mesh,
    volume: Volume,
    offset: Point2,
    height: f64,
    progress: &Progress,
) -> Result<Vec<Layer>, String> {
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
    // Do not create a microscopic final layer from STL float32 roundoff.
    let n = (((extent - 1e-5) / height).ceil() as usize).max(1);
    let layer_end = |i: usize| {
        if i + 1 == n {
            extent
        } else {
            (i + 1) as f64 * height
        }
    };
    if n > MAX_LAYERS {
        return Err("Troppi strati.".into());
    }
    progress.start(n);
    // Index actual cross-sections instead of testing every face at every height.
    let planes: Vec<_> = (0..n)
        .map(|i| {
            let start = i as f64 * height;
            bottom + (start + layer_end(i)) / 2.
        })
        .collect();
    // A horizontal facet exactly at slice height is part of the closed
    // solid. Include its material even if quantized STL z differs from
    // the f64 plane. At a step both one-sided sections may be needed.
    let mut coincident = vec![None::<f64>; n];
    let mut active = vec![Vec::new(); n];
    let mut pairs = 0;
    for (index, face) in mesh.triangles().iter().enumerate() {
        if index % 1024 == 0 {
            progress.check()?;
        }
        let lo = face.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let hi = face.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
        // Cap tolerance so a large world-space origin cannot merge
        // neighbouring layers when converting coordinates back to f32.
        const Z_EPS: f64 = 1e-5;
        let first = planes.partition_point(|&z| z < lo - Z_EPS);
        let end = planes.partition_point(|&z| z <= hi + Z_EPS);
        if lo == hi {
            for i in first..end {
                let z = planes[i];
                if z as f32 == lo as f32
                    && coincident[i].is_none_or(|old| (old - z).abs() > (lo - z).abs())
                {
                    coincident[i] = Some(lo);
                }
            }
            continue;
        }
        pairs += end - first;
        if pairs > MAX_TRIANGLE_LAYER_PAIRS {
            return Err("Troppe intersezioni fra triangoli e strati.".into());
        }
        for layer in &mut active[first..end] {
            layer.push(index as u32);
        }
    }
    let layers: Vec<Layer> = active
        .into_par_iter()
        .enumerate()
        .map(|(i, faces)| -> Result<Layer, String> {
            progress.check()?;
            let start = (i as f64) * height;
            let end = layer_end(i);
            let z = start + (end - start) / 2.;
            let paths = if let Some(h) = coincident[i] {
                let mut both = cut(mesh, &faces, h.next_down(), offset)?;
                both.extend(cut(mesh, &faces, h, offset)?);
                crate::geometry::normalize(&both)
                    .into_iter()
                    .flatten()
                    .map(|mut path| {
                        path.push(path[0]);
                        path
                    })
                    .collect()
            } else {
                cut(mesh, &faces, planes[i], offset)?
            };
            progress.tick();
            Ok(Layer {
                z,
                top: end,
                thickness: end - start,
                contours: paths,
            })
        })
        .collect::<Result<_, _>>()?;
    if layers.iter().all(|l| l.contours.is_empty()) {
        return Err("Nessuna sezione stampabile trovata.".into());
    }
    Ok(layers)
}

fn cut(mesh: &Mesh, faces: &[u32], plane: f64, offset: Point2) -> Result<Vec<Vec<Point2>>, String> {
    let mut next = BTreeMap::<Grid, Grid>::new();
    let mut has_incoming = BTreeSet::<Grid>::new();
    for &index in faces {
        let face = &mesh.triangles()[index as usize];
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
