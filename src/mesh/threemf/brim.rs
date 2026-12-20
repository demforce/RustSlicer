//! Orca indexes objects from one, independently of XML resource IDs.
//! Coordinates are relative to the center of the unplaced model object.
use super::{Matrix, Mesh, Package, Point};
use crate::mesh::{
    BrimPoint,
    brim::{INVALID, LIMIT},
};
use std::io::{self, Write};

pub(super) const PATH: &str = "Metadata/brim_ear_points.txt";
const HEADER: &str = "brim_points_format_version=0";

pub(super) fn read(package: &mut Package<'_>, index: usize) -> Result<Vec<BrimPoint>, String> {
    if !package.has(PATH) {
        return Ok(Vec::new());
    }
    let bytes = package.read(PATH)?;
    let mut points = Vec::new();
    let mut found = false;
    for (i, line) in std::str::from_utf8(&bytes)
        .map_err(|_| INVALID)?
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
    {
        if i == 0 && line == HEADER {
            continue;
        }
        let (id, values) = line.split_once('|').ok_or(INVALID)?;
        let id = id
            .strip_prefix("object_id=")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&n| n > 0)
            .ok_or(INVALID)?;
        if id != index {
            continue;
        }
        if found {
            return Err(INVALID.into());
        }
        found = true;
        let mut fields = values
            .split_ascii_whitespace()
            .map(|s| s.parse::<f64>().map_err(|_| INVALID));
        while let Some(x) = fields.next() {
            if points.len() >= LIMIT {
                return Err(INVALID.into());
            }
            let mut next = || fields.next().ok_or(INVALID)?;
            points.push(BrimPoint {
                position: [x?, next()?, next()?],
                radius: next()?,
            });
        }
        if points.is_empty() {
            return Err(INVALID.into());
        }
    }
    Ok(points)
}

// Only the component rotation belongs to the object. Build translations
// and the instance rotation are applied later, just as for triangle vertices.
fn center(mesh: &Mesh, rotation: Matrix) -> Point {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &p in mesh.triangles().iter().flatten() {
        let q = rotation.apply(p);
        for i in 0..3 {
            lo[i] = lo[i].min(q[i]);
            hi[i] = hi[i].max(q[i]);
        }
    }
    std::array::from_fn(|i| lo[i].midpoint(hi[i]))
}

pub(super) fn restore(
    mesh: &mut Mesh,
    mut points: Vec<BrimPoint>,
    angles: Point,
    transform: Matrix,
) -> Result<(), String> {
    if points.is_empty() {
        return Ok(());
    }
    let frame = Matrix::xyz(angles);
    let pivot = center(mesh, frame);
    for p in &mut points {
        let q = transform.apply(p.position);
        let [u, v, w] = std::array::from_fn(|i| q[i] + pivot[i]);
        p.position = std::array::from_fn(|i| {
            let [x, y, z] = frame.0[i];
            u * x + v * y + w * z
        });
    }
    mesh.set_brim_points(points)
}

pub(super) fn write(out: &mut impl Write, mesh: &Mesh, mut part: Matrix) -> io::Result<()> {
    part.0[3] = [0.; 3];
    let pivot = center(mesh, part);
    write!(out, "{HEADER}\nobject_id=1|")?;
    for (i, p) in mesh.brim_points().iter().enumerate() {
        if i > 0 {
            write!(out, " ")?
        }
        let q = part.apply(p.position);
        let [x, y, z] = std::array::from_fn(|i| q[i] - pivot[i]);
        write!(out, "{x} {y} {z} {}", p.radius)?;
    }
    writeln!(out)
}
