use std::collections::BTreeMap;
mod brim;
mod filaments;
pub use brim::BrimPoint;
mod heights;
mod infill;
mod orient;
pub use orient::{OrientMode, Orientation};
mod ranges;
pub use heights::LayerHeightProfile;
pub use infill::InfillVolume;
pub use ranges::{LayerRange, MAX_RANGES};
mod paint;
pub use filaments::FilamentMap;
mod threemf;
pub use paint::{PaintTarget, SeamBrush, SeamMap, SeamPaint};
pub use threemf::Model;

/// Rigid rotations in degrees around the center of the original bounding box.
/// Apply X, Y, Z to the STL, then rotate the placed part around the bed normal.
/// Only the last rotation defines the frame for model-aligned infill.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub object: [f64; 3],
    pub instance_z: f64,
}

pub(crate) fn rotation(degrees: f64) -> (f64, f64) {
    // Exact quarter turns keep horizontal faces on a single slicing plane.
    match degrees.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        angle => angle.to_radians().sin_cos(),
    }
}

pub type Point = [f64; 3];
pub type Triangle = [Point; 3];
const MAX_BYTES: usize = 64 * 1024 * 1024;
pub(crate) const MAX_FACES: usize = 500_000;

#[derive(Debug, Clone)]
pub struct Mesh {
    name: String,
    heights: Option<LayerHeightProfile>,
    ranges: Vec<LayerRange>,
    brim_points: Vec<BrimPoint>,
    faces: Vec<Triangle>,
    modifiers: Vec<Modifier>,
    paint: SeamMap,
    supports: SeamMap,
    support_volumes: Vec<(SupportVolumeKind, Vec<Triangle>)>,
    negative_volumes: Vec<Vec<Triangle>>,
    infill_volumes: Vec<InfillVolume>,
    fuzzy_skin: SeamMap,
    filaments: FilamentMap,
    bounds: geo::Rect,
    base: f64,
    pub(crate) instance_z: f64,
    pub(crate) shells: Option<Vec<u32>>,
}

/// A solid mask on the sampling planes of the printable object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportVolumeKind {
    Enforcer,
    Blocker,
}

impl Mesh {
    /// Replace the masks atomically. Coordinates are relative to the same
    /// origin as the body. Mask vertices never affect placement or bed fit.
    pub fn set_support_volumes(
        &mut self,
        volumes: Vec<(SupportVolumeKind, Vec<Triangle>)>,
    ) -> Result<(), String> {
        if volumes.len() + self.negative_volumes.len() + self.infill_volumes.len() > 4094
            || volumes.iter().map(|(_, faces)| faces.len()).sum::<usize>()
                + self.face_count()
                + self.negative_volumes.iter().map(Vec::len).sum::<usize>()
                + self
                    .infill_volumes
                    .iter()
                    .map(|v| v.faces.len())
                    .sum::<usize>()
                > MAX_FACES
        {
            return Err("Troppi volumi o facce di supporto.".into());
        }
        self.support_volumes = volumes
            .into_iter()
            .map(|(kind, faces)| Ok((kind, Self::validate(faces)?.faces)))
            .collect::<Result<_, String>>()?;
        Ok(())
    }

    pub fn support_volumes(
        &self,
    ) -> impl ExactSizeIterator<Item = (SupportVolumeKind, &[Triangle])> {
        self.support_volumes
            .iter()
            .map(|(kind, faces)| (*kind, faces.as_slice()))
    }

    /// Closed subtractive meshes, in the same coordinate system as the
    /// printable body. They do not contribute to bounds or face indices.
    pub fn negative_volumes(&self) -> impl ExactSizeIterator<Item = &[Triangle]> {
        self.negative_volumes.iter().map(Vec::as_slice)
    }

    pub fn set_negative_volumes(&mut self, volumes: Vec<Vec<Triangle>>) -> Result<(), String> {
        if volumes.len() + self.support_volumes.len() + self.infill_volumes.len() > 4094
            || self.face_count()
                + volumes.iter().map(Vec::len).sum::<usize>()
                + self
                    .support_volumes()
                    .map(|(_, faces)| faces.len())
                    .sum::<usize>()
                + self
                    .infill_volumes
                    .iter()
                    .map(|v| v.faces.len())
                    .sum::<usize>()
                > MAX_FACES
        {
            return Err("Troppi volumi o facce di sottrazione.".into());
        }
        self.negative_volumes = volumes
            .into_iter()
            .map(|faces| Self::validate(faces).map(|m| m.faces))
            .collect::<Result<_, String>>()?;
        Ok(())
    }

    fn transform_negatives(&self, transform: impl Fn(Point) -> Point) -> Vec<Vec<Triangle>> {
        self.negative_volumes()
            .map(|part| part.iter().map(|face| face.map(&transform)).collect())
            .collect()
    }

    fn transform_support_volumes(
        &self,
        transform: impl Fn(Point) -> Point,
    ) -> Vec<(SupportVolumeKind, Vec<Triangle>)> {
        self.support_volumes()
            .map(|(kind, faces)| {
                (
                    kind,
                    faces.iter().map(|face| face.map(&transform)).collect(),
                )
            })
            .collect()
    }
}

/// Exact seam positions (measured counterclockwise) and priority areas.
/// Exact positions take precedence over all area preferences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeamTarget {
    Left,
    Center,
    Right,
    Enforced,
    Blocked,
    Neutral,
}
impl SeamTarget {
    pub(crate) fn exact(self) -> bool {
        matches!(self, Self::Left | Self::Center | Self::Right)
    }
}

/// A seam constraint in the model's coordinate system at attachment time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeamBox {
    pub min: Point,
    pub max: Point,
    pub target: SeamTarget,
}

impl SeamBox {
    fn corners(self) -> [Point; 8] {
        std::array::from_fn(|bits: usize| {
            std::array::from_fn(|i| {
                if bits & (1 << i) == 0 {
                    self.min[i]
                } else {
                    self.max[i]
                }
            })
        })
    }
}

#[derive(Debug, Clone)]
struct Modifier {
    spec: SeamBox,
    corners: [Point; 8],
}

impl Mesh {
    /// Replace the ordered set atomically. Attach before orienting the part
    /// so the same rigid transform acts on the mesh and the constraints.
    pub fn set_seam_boxes(&mut self, boxes: &[SeamBox]) -> Result<(), String> {
        self.modifiers = boxes
            .iter()
            .map(|&spec| {
                if !(0..3).all(|i| {
                    spec.min[i] >= -1e6 && spec.max[i] <= 1e6 && spec.max[i] - spec.min[i] >= 1e-6
                }) {
                    return Err(
                        "Volume di giunzione non valido. Controlla minimi e massimi XYZ.".into(),
                    );
                }
                let corners = spec.corners();
                Ok(Modifier { spec, corners })
            })
            .collect::<Result<_, String>>()?;
        Ok(())
    }

    /// Original specification and current vertices indexed by XYZ bits.
    pub fn seam_boxes(&self) -> impl ExactSizeIterator<Item = (SeamBox, &[Point; 8])> {
        self.modifiers.iter().map(|m| (m.spec, &m.corners))
    }

    fn transform_modifiers(&self, transform: impl Fn(Point) -> Point) -> Vec<Modifier> {
        self.seam_boxes()
            .map(|(spec, vertices)| Modifier {
                spec,
                corners: vertices.map(&transform),
            })
            .collect()
    }
}

impl Mesh {
    pub fn from_stl(data: &[u8]) -> Result<Self, String> {
        Self::validate(Self::read_stl(data)?)
    }

    /// A decorative bed STL may contain open sheets. Keep these out of the
    /// validated, manifold Mesh type used for slicing.
    pub fn display_stl(data: &[u8]) -> Result<Vec<Triangle>, String> {
        let faces = Self::read_stl(data)?;
        if faces.is_empty()
            || faces
                .iter()
                .flatten()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 1e6)
        {
            return Err("STL del piatto vuoto o con coordinate non valide.".into());
        }
        Ok(faces)
    }

    fn read_stl(data: &[u8]) -> Result<Vec<Triangle>, String> {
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
        Ok(faces)
    }

    pub fn object_name(&self) -> &str {
        if self.name.is_empty() {
            "Modello"
        } else {
            &self.name
        }
    }

    /// Keep a bounded, single-line name for object comments and 3MF metadata.
    pub fn set_object_name(&mut self, value: &str) {
        self.name = value
            .trim()
            .chars()
            .take(256)
            .map(|c| {
                if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{fffe}' | '\u{ffff}')
                {
                    ' '
                } else {
                    c
                }
            })
            .collect();
    }

    pub fn face_count(&self) -> usize {
        self.faces.len()
    }
    /// Closed, counterclockwise hull of the placed model without modifiers.
    pub(crate) fn projected_hull(&self, [dx, dy]: [f64; 2]) -> Vec<geo::Coord> {
        use geo::{Coord, algorithm::convex_hull::quick_hull};
        let mut points: Vec<_> = self
            .triangles()
            .iter()
            .flatten()
            .map(|&[x, y, _]| Coord {
                x: x + dx,
                y: y + dy,
            })
            .collect();
        quick_hull(&mut points).0
    }
    pub(crate) fn xy_bounds(&self, position: [f64; 2]) -> geo::Rect {
        let shift = geo::Coord::from(position);
        geo::Rect::new(self.bounds.min() + shift, self.bounds.max() + shift)
    }

    pub fn height(&self) -> f64 {
        self.faces
            .iter()
            .flatten()
            .map(|p| p[2])
            .fold(self.base, f64::max)
            - self.base
    }

    pub fn base(&self) -> f64 {
        self.base
    }

    /// Reuse the input (None) for an unchanged pose. Rigid transforms
    /// preserve face connectivity and winding, so no edge table is needed.
    pub fn oriented(&self, pose: Pose) -> Result<Option<Self>, String> {
        if !pose.instance_z.is_finite() || !pose.object.iter().all(|v| v.is_finite()) {
            return Err("Angolo di rotazione non valido.".into());
        }
        let [x, y, z] = pose.object.map(|v| v % 360.);
        let instance = pose.instance_z % 360.;
        if [x, y, z, instance] == [0.; 4] {
            return Ok(None);
        }
        let (sx, cx) = rotation(x);
        let (sy, cy) = rotation(y);
        let (sz, cz) = rotation(z + instance);
        let center = self.bounds.center();
        let mid = if x == 0. && y == 0. {
            // A placement edit leaves all Z coordinates unchanged.
            0.
        } else {
            let top = self
                .faces
                .iter()
                .flatten()
                .map(|p| p[2])
                .fold(self.base, f64::max);
            self.base.midpoint(top)
        };
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let mut base = f64::INFINITY;
        let transform = |[x, y, z]: Point| {
            let (x, y, z) = (x - center.x, y - center.y, z - mid);
            let (y, z) = (cx * y - sx * z, sx * y + cx * z);
            let (x, z) = (cy * x + sy * z, cy * z - sy * x);
            [
                center.x + cz * x - sz * y,
                center.y + sz * x + cz * y,
                z + mid,
            ]
        };
        let faces = self
            .faces
            .iter()
            .map(|t| {
                t.map(|v| {
                    let p = transform(v);
                    for i in 0..2 {
                        lo[i] = lo[i].min(p[i]);
                        hi[i] = hi[i].max(p[i]);
                    }
                    base = base.min(p[2]);
                    p
                })
            })
            .collect();
        // Preserve the sign at ±180 degrees, as in atan2(sin, cos).
        let total = (self.instance_z + instance) % 360.;
        let instance_z = if total.abs() > 180. {
            total - 360. * total.signum()
        } else {
            total
        };
        Ok(Some(Self {
            faces,
            name: self.name.clone(),
            heights: self.heights.clone(),
            ranges: self.ranges.clone(),
            brim_points: self.transform_brim(transform),
            modifiers: self.transform_modifiers(transform),
            paint: self.paint.clone(),
            supports: self.supports.clone(),
            support_volumes: self.transform_support_volumes(transform),
            negative_volumes: self.transform_negatives(transform),
            infill_volumes: self.transform_infill(transform),
            fuzzy_skin: self.fuzzy_skin.clone(),
            filaments: self.filaments.clone(),
            bounds: geo::Rect::new(lo, hi),
            base,
            instance_z,
            shells: self.shells.clone(),
        }))
    }

    /// Scale local coordinates before bed placement. A positive scale
    /// preserves winding, topology and the per-face shell identifiers.
    pub(crate) fn compensated(&self, scale: Point) -> Option<Self> {
        if scale == [1.; 3] {
            return None;
        }
        let transform = |[x, y, z]: Point| [x * scale[0], y * scale[1], (z - self.base) * scale[2]];
        let faces = self.faces.iter().map(|t| t.map(transform)).collect();
        Some(Self {
            faces,
            name: self.name.clone(),
            heights: self.heights.as_ref().map(|h| h.compensated(scale[2])),
            ranges: self
                .ranges
                .iter()
                .cloned()
                .map(|mut r| {
                    r.start *= scale[2];
                    r.end *= scale[2];
                    r
                })
                .collect(),
            brim_points: self.transform_brim(transform),
            modifiers: self.transform_modifiers(transform),
            paint: self.paint.clone(),
            supports: self.supports.clone(),
            support_volumes: self.transform_support_volumes(transform),
            negative_volumes: self.transform_negatives(transform),
            infill_volumes: self.transform_infill(transform),
            fuzzy_skin: self.fuzzy_skin.clone(),
            filaments: self.filaments.clone(),
            bounds: geo::Rect::new(
                [
                    self.bounds.min().x * scale[0],
                    self.bounds.min().y * scale[1],
                ],
                [
                    self.bounds.max().x * scale[0],
                    self.bounds.max().y * scale[1],
                ],
            ),
            base: 0.,
            instance_z: self.instance_z,
            shells: self.shells.clone(),
        })
    }

    pub fn triangles(&self) -> &[Triangle] {
        &self.faces
    }

    // Signed zero denotes the same vertex both in the manifold check
    // and when indexing triangles for 3MF.
    fn vertex_key(p: Point) -> [u64; 3] {
        p.map(|x| if x == 0. { 0 } else { x.to_bits() })
    }

    // The positions are bed coordinates, so compensate the translation
    // before applying the common material scale to the assembled mesh.
    pub(crate) fn assemble(
        parts: &[crate::job::plate::Instance<'_>],
        scale: Point,
    ) -> Result<Self, String> {
        let count = parts.iter().map(|p| p.mesh.face_count()).sum();
        let mut faces = Vec::with_capacity(count);
        let mut paint = SeamMap::default();
        let mut supports = SeamMap::default();
        let mut fuzzy_skin = SeamMap::default();
        let mut filaments = FilamentMap::default();
        let mut points = Vec::new();
        for part in parts {
            let m = part.mesh;
            if m.heights != parts[0].mesh.heights || m.ranges != parts[0].mesh.ranges {
                return Err("Profili di altezza diversi richiedono la stampa per oggetto.".into());
            }
            if !m.infill_volumes.is_empty() {
                return Err(
                    "I modificatori di riempimento richiedono la stampa per oggetto.".into(),
                );
            }
            if !m.negative_volumes.is_empty() {
                return Err("I volumi negativi richiedono la stampa per oggetto.".into());
            }
            if !m.support_volumes.is_empty() {
                return Err("I volumi di supporto richiedono la stampa per oggetto.".into());
            }
            if !m.modifiers.is_empty() {
                return Err("I volumi di giunzione richiedono la stampa per oggetto.".into());
            }
            let [dx, dy] = part.position;
            paint.append_at(&m.paint, faces.len(), count)?;
            supports.append_at(&m.supports, faces.len(), count)?;
            fuzzy_skin.append_at(&m.fuzzy_skin, faces.len(), count)?;
            filaments.append_at(&m.filaments, faces.len())?;
            let place = |[x, y, z]: Point| [x + dx / scale[0], y + dy / scale[1], z - m.base];
            if points.len() + m.brim_points.len() > brim::LIMIT {
                return Err(brim::INVALID.into());
            }
            points.extend(m.transform_brim(place));
            faces.extend(m.faces.iter().map(|t| t.map(place)));
        }
        let mut mesh = Self::validate(faces)?;
        mesh.name = "Piatto".into();
        mesh.set_brim_points(points)?;
        mesh.ranges = parts
            .first()
            .map(|p| p.mesh.ranges.clone())
            .unwrap_or_default();
        mesh.heights = parts.first().and_then(|p| p.mesh.heights.clone());
        mesh.paint = paint;
        mesh.supports = supports;
        mesh.fuzzy_skin = fuzzy_skin;
        mesh.filaments = filaments;
        Ok(mesh)
    }

    fn validate(faces: Vec<Triangle>) -> Result<Self, String> {
        if faces.is_empty() {
            return Err("Il modello non contiene facce.".into());
        }
        type Key = [u64; 3];
        let key = Self::vertex_key;
        // Each closed edge joins exactly two faces. Record the first face
        // while checking winding so we can skip 3D island tracking on a
        // single shell without rebuilding the edge table at slice time.
        const MANIFOLD: &str =
            "La mesh è aperta, non manifold o ha facce con orientamento incoerente.";
        let mut edges = BTreeMap::<(Key, Key), Option<(u32, bool)>>::new();
        let mut parents: Vec<_> = (0..faces.len() as u32).collect();
        let mut shells = faces.len();
        let mut base = f64::INFINITY;
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let mut unique = std::collections::BTreeSet::new();
        for (i, [a, b, c]) in faces.iter().copied().enumerate() {
            if [a, b, c]
                .into_iter()
                .flatten()
                .any(|x| !x.is_finite() || x.abs() > 1e6)
            {
                return Err("Coordinate della mesh non valide.".into());
            }
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            if cross.iter().map(|x| x * x).sum::<f64>() <= 1e-24 {
                return Err("Il modello contiene una faccia degenere.".into());
            }
            for p in [a, b, c] {
                base = base.min(p[2]);
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let [a, b, c] = [key(a), key(b), key(c)];
            let mut face = [a, b, c];
            face.sort_unstable();
            if !unique.insert(face) {
                return Err("Il modello contiene facce duplicate.".into());
            }
            for (p, q) in [(a, b), (b, c), (c, a)] {
                use std::collections::btree_map::Entry;
                let edge = (p.min(q), p.max(q));
                match edges.entry(edge) {
                    Entry::Vacant(slot) => {
                        slot.insert(Some((i as u32, p < q)));
                    }
                    Entry::Occupied(mut slot) => {
                        let (other, forward) = slot.get_mut().take().ok_or(MANIFOLD)?;
                        if forward == (p < q) {
                            return Err(MANIFOLD.into());
                        }
                        let a = root(&mut parents, i);
                        let b = root(&mut parents, other as usize);
                        if a != b {
                            parents[b] = a as u32;
                            shells -= 1;
                        }
                    }
                }
            }
        }
        if edges.values().any(Option::is_some) {
            return Err(MANIFOLD.into());
        }
        Ok(Self {
            faces,
            bounds: geo::Rect::new(lo, hi),
            base,
            name: String::new(),
            heights: None,
            ranges: Vec::new(),
            brim_points: Vec::new(),
            modifiers: Vec::new(),
            paint: SeamMap::default(),
            supports: SeamMap::default(),
            support_volumes: Vec::new(),
            negative_volumes: Vec::new(),
            infill_volumes: Vec::new(),
            fuzzy_skin: SeamMap::default(),
            filaments: FilamentMap::default(),
            instance_z: 0.,
            shells: (shells > 1).then(|| {
                for i in 0..parents.len() {
                    parents[i] = root(&mut parents, i) as u32;
                }
                parents
            }),
        })
    }
}

fn root(parents: &mut [u32], mut i: usize) -> usize {
    while parents[i] as usize != i {
        parents[i] = parents[parents[i] as usize];
        i = parents[i] as usize;
    }
    i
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
