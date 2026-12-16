use std::collections::BTreeMap;

pub type Point = [f64; 3];
pub type Triangle = [Point; 3];
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_FACES: usize = 500_000;

#[derive(Debug)]
pub struct Mesh(Vec<Triangle>, [Point; 2]);

impl Mesh {
    pub fn from_stl(data: &[u8]) -> Result<Self, String> {
        if data.len() > MAX_BYTES {
            return Err("File STL troppo grande.".into());
        }
        let count = data
            .get(80..84)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
        let faces = match count {
            Some(n)
                if 50usize.checked_mul(n).and_then(|b| b.checked_add(84)) == Some(data.len()) =>
            {
                if n > MAX_FACES {
                    return Err("Troppe facce nello STL.".into());
                }
                data[84..]
                    .chunks_exact(50)
                    .map(|r| {
                        std::array::from_fn(|p| {
                            std::array::from_fn(|axis| {
                                let j = 12 + 12 * p + 4 * axis;
                                f32::from_le_bytes(r[j..j + 4].try_into().unwrap()) as f64
                            })
                        })
                    })
                    .collect()
            }
            _ => parse_ascii(data)?,
        };
        Self::validate(faces)
    }

    pub fn face_count(&self) -> usize {
        self.0.len()
    }
    pub fn triangles(&self) -> &[Triangle] {
        &self.0
    }

    pub(crate) fn validate(mut faces: Vec<Triangle>) -> Result<Self, String> {
        // Collapsed edges in quantized STL carry no surface. Keep collinear
        // seam triangles with three distinct vertices for edge pairing, then
        // let the plane intersection discard any zero-length segments.
        if faces
            .iter()
            .flatten()
            .flatten()
            .any(|x| !x.is_finite() || x.abs() > 1e6)
        {
            return Err("Coordinate STL non valide.".into());
        }
        faces.retain(|[a, b, c]| a != b && b != c && a != c);
        if faces.is_empty() {
            return Err("Lo STL non contiene facce.".into());
        }
        type Key = [u64; 3];
        let key = |p: Point| -> Key { p.map(|x| if x == 0. { 0 } else { x.to_bits() }) };
        let mut edges = BTreeMap::<(Key, Key), (u32, i32)>::new();
        let mut has_surface = false;
        let mut unique = std::collections::BTreeSet::new();
        for [a, b, c] in faces.iter().copied() {
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            has_surface |= cross.iter().map(|x| x * x).sum::<f64>() > 1e-24;
            let [a, b, c] = [key(a), key(b), key(c)];
            let mut face = [a, b, c];
            face.sort_unstable();
            if !unique.insert(face) {
                return Err("Lo STL contiene facce duplicate.".into());
            }
            for (p, q) in [(a, b), (b, c), (c, a)] {
                let (edge, dir) = if p < q { ((p, q), 1) } else { ((q, p), -1) };
                let (n, d) = edges.entry(edge).or_default();
                *n += 1;
                *d += dir;
            }
        }
        if !has_surface || edges.values().any(|&(n, d)| n != 2 || d != 0) {
            return Err(
                "La mesh è aperta, non manifold o ha facce con orientamento incoerente.".into(),
            );
        }
        Ok(Self::from_valid(faces))
    }
}
fn parse_ascii(data: &[u8]) -> Result<Vec<Triangle>, String> {
    let bad = || "STL troncato o sintassi ASCII non valida.".to_owned();
    let input = std::str::from_utf8(data).map_err(|_| bad())?;
    let mut lines = input.lines().map(str::trim).filter(|s| !s.is_empty());
    let header = lines.next().ok_or_else(bad)?;
    if header.split_whitespace().next() != Some("solid") {
        return Err(bad());
    }
    let mut faces = Vec::new();
    while let Some(line) = lines.next() {
        let tokens: Vec<_> = line.split_whitespace().collect();
        if tokens.first() == Some(&"endsolid") {
            return if lines.next().is_none() {
                Ok(faces)
            } else {
                Err(bad())
            };
        }
        if tokens.len() != 5
            || tokens[..2] != ["facet", "normal"]
            || tokens[2..]
                .iter()
                .any(|s| !s.parse::<f64>().is_ok_and(f64::is_finite))
        {
            return Err(bad());
        }
        if faces.len() == MAX_FACES {
            return Err("Troppe facce nello STL.".into());
        }
        faces.push(parse_facet(&mut lines)?);
    }
    Err(bad())
}
fn parse_facet<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Result<Triangle, String> {
    let bad = || "Faccia STL ASCII incompleta o non valida.".to_owned();
    if lines
        .next()
        .map(|s| s.split_whitespace().eq(["outer", "loop"]))
        != Some(true)
    {
        return Err(bad());
    }
    let mut face = [[0.; 3]; 3];
    for p in &mut face {
        let mut t = lines.next().ok_or_else(bad)?.split_whitespace();
        if t.next() != Some("vertex") {
            return Err(bad());
        }
        for x in p {
            *x = t.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
        }
        if t.next().is_some() {
            return Err(bad());
        }
    }
    if lines.next() != Some("endloop") || lines.next() != Some("endfacet") {
        return Err(bad());
    }
    Ok(face)
}

impl Mesh {
    pub fn bounds(&self) -> [Point; 2] {
        self.1
    }

    pub(crate) fn from_valid(faces: Vec<Triangle>) -> Self {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in faces.iter().flatten() {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        Self(faces, [min, max])
    }

    pub fn centered_offset(&self, plate: [f64; 2]) -> [f64; 2] {
        let [lo, hi] = self.bounds();
        std::array::from_fn(|i| (plate[i] - hi[i] - lo[i]) * 0.5)
    }

    /// Uniform positive scale and XYZ rotations about the bounding box centre.
    pub fn transformed(&self, degrees: Point, scale: f64) -> Result<Self, String> {
        if !(0.001..=1000.).contains(&scale)
            || degrees.iter().any(|a| !a.is_finite() || a.abs() > 3600.)
        {
            return Err("Trasformazione non valida.".into());
        }
        let [lo, hi] = self.bounds();
        let center: Point = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5);
        let angles = degrees.map(|a| a.to_radians().sin_cos());
        let transform = |p: Point| {
            let mut v: Point = std::array::from_fn(|i| (p[i] - center[i]) * scale);
            for (i, (s, c)) in angles.into_iter().enumerate() {
                let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                (v[j], v[k]) = (v[j] * c - v[k] * s, v[j] * s + v[k] * c);
            }
            std::array::from_fn(|i| center[i] + v[i])
        };
        Ok(Self::from_valid(
            self.0.iter().map(|t| t.map(transform)).collect(),
        ))
    }
}

impl Mesh {
    /// Binary STL of the current transform. Place the base on the XY plane.
    pub fn write_stl(
        &self,
        out: &mut impl std::io::Write,
        offset: [f64; 2],
    ) -> std::io::Result<()> {
        if !offset.iter().all(|v| v.is_finite() && v.abs() <= 1e6) {
            return Err(std::io::Error::other("Posizione non valida."));
        }
        let base = self.bounds()[0][2];
        out.write_all(&[0; 80])?;
        out.write_all(&(self.face_count() as u32).to_le_bytes())?;
        for tri in self.triangles() {
            out.write_all(&[0; 12])?;
            for &[x, y, z] in tri {
                for v in [x + offset[0], y + offset[1], z - base] {
                    out.write_all(&(v as f32).to_le_bytes())?;
                }
            }
            out.write_all(&[0; 2])?;
        }
        Ok(())
    }
}
