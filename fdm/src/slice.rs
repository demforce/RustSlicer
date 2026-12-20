mod brush;
pub use brush::{HeightAction, HeightBrush};
mod adaptive;
mod variable;
use crate::{
    mesh::{Mesh, Triangle},
    slicing::{Slicing, SlicingMode},
};
use geo::{
    BooleanOps, Intersects, MultiPolygon,
    algorithm::{
        bool_ops::unary_union,
        orient::{Direction, Orient},
    },
};
use rayon::prelude::*;
use std::collections::BTreeMap;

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

/// An omitted profile option retains the original partial final layer.
/// Fixed and precise modes instead select layers by their midplanes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LayerHeights {
    pub precise: Option<bool>,
    pub min: f64,
    pub max: f64,
}

impl Default for LayerHeights {
    fn default() -> Self {
        Self {
            precise: None,
            min: 0.07,
            max: 0.,
        }
    }
}

impl LayerHeights {
    pub const MAX_HEIGHT: f64 = crate::walls::WallSettings::MAX_NOZZLE;
    pub const RANGE: std::ops::RangeInclusive<f64> = 0.02..=Self::MAX_HEIGHT;

    pub(crate) fn validate(self) -> Result<(), String> {
        if !(0.0..=Self::MAX_HEIGHT).contains(&self.min)
            || !(0.0..=Self::MAX_HEIGHT).contains(&self.max)
            || (self.max > 0. && self.max < self.min)
        {
            return Err("Limiti di altezza strato non validi.".into());
        }
        Ok(())
    }

    fn adjustment(self, n: usize, extent: f64, first: f64, h: f64) -> f64 {
        // Constant layer heights allow a uniform correction over five layers.
        // Leave the first layer untouched and retain nominal heights if the
        // full correction cannot fit within the allowed range.
        if self.precise != Some(true) || n < 6 {
            return 0.;
        }
        let delta = (extent - first - (n - 1) as f64 * h) / 5.;
        let min = if self.min == 0. {
            0.07
        } else {
            self.min.max(0.01)
        };
        if (min.min(h) - 1e-9..=self.max.max(h) + 1e-9).contains(&(h + delta)) {
            delta
        } else {
            0.
        }
    }
}

pub fn contours(
    mesh: &Mesh,
    volume: Volume,
    offset: [f64; 2],
    height: f64,
) -> Result<Vec<Layer>, String> {
    let mut layers = Vec::new();
    let planes = plan_layers(
        mesh,
        volume,
        offset,
        height,
        height,
        LayerHeights::default(),
        LayerSpace::Plate(&crate::bed::Bed::default()),
    )?;
    visit_layers(mesh, offset, &planes, Slicing::default(), |layer, _, _| {
        layers.push(layer);
        Ok(())
    })?;
    if layers.iter().all(|l| l.contours.is_empty()) {
        return Err("Nessuna sezione stampabile trovata.".into());
    }
    Ok(layers)
}

// An exact horizontal edge belongs to the triangle below it. Compare in
// the same precision as binary STL and the reference slicing planes. Keep
// the original doubles for interpolation between distinct heights.
fn below(vertex: f64, plane: f64) -> bool {
    (vertex as f32) < plane as f32
}

pub(crate) struct Planes {
    samples: Vec<(f64, f64, f64, f64)>,
    pub nominal: f64,
    pub extent: f64,
    pub prism: bool,
}
fn is_prism(mesh: &Mesh, bottom: f64, top: f64) -> bool {
    // For a two-level extrusion every side projects to a single XY
    // segment. The diagonal seam moves with Z but the contour does not.
    mesh.triangles()
        .iter()
        .chain(mesh.negative_volumes().flatten())
        .all(|face| {
            let [a, b, c] = face.map(|p| p[2]);
            [a, b, c].iter().all(|&z| z == bottom || z == top)
                && (a == b && b == c || (0..3).any(|i| face[i][..2] == face[(i + 1) % 3][..2]))
        })
}

impl Planes {
    /// Sampling grid in mesh coordinates for SLA cavity construction.
    /// Split at horizontal faces so that a step or an air gap between
    /// shells cannot disappear between two adjacent sample heights.
    pub(crate) fn hollow(mesh: &Mesh, pitch: f64, height: f64) -> Result<Self, String> {
        let bottom = mesh.base();
        let mut edges = std::collections::BTreeSet::new();
        for face in mesh
            .triangles()
            .iter()
            .chain(mesh.negative_volumes().flatten())
        {
            let z = face[0][2];
            if face[1][2] == z && face[2][2] == z {
                edges.insert(((z - bottom) * SCALE).round() as i64);
                if edges.len() > MAX_LAYERS {
                    return Err("Troppe sezioni per lo svuotamento SLA.".into());
                }
            }
        }
        let mut samples = Vec::new();
        let mut low = 0.;
        let prism = is_prism(mesh, bottom, bottom + height);
        for high in edges.into_iter().map(|z| z as f64 / SCALE).chain([height]) {
            let high = high.min(height);
            if high - low <= 1e-6 {
                continue;
            }
            let n = if prism {
                1
            } else {
                ((high - low) / pitch).ceil() as usize
            };
            if n > MAX_LAYERS - samples.len() {
                return Err("Troppe sezioni per lo svuotamento SLA.".into());
            }
            let h = (high - low) / n as f64;
            for i in 1..=n {
                let top = low + i as f64 * h;
                samples.push((bottom, top - h / 2., top, h));
            }
            low = high;
        }
        Ok(Self {
            samples,
            nominal: pitch,
            extent: height,
            prism,
        })
    }

    /// Sample the bottom of the model on the pad grid, independent of the
    /// thicker first exposure. A prism needs just one cross-section.
    pub(crate) fn footprint(mesh: &Mesh, step: f64, height: f64) -> Result<Self, String> {
        let bottom = mesh.base();
        let top = mesh
            .triangles()
            .iter()
            .flatten()
            .map(|p| p[2])
            .fold(bottom, f64::max);
        let extent = top - bottom;
        let prism = is_prism(mesh, bottom, top);
        let range = extent.min(height);
        let n = if prism {
            1
        } else {
            (range / step).ceil() as usize
        };
        if n == 0 || n > MAX_LAYERS {
            return Err("Troppi strati o impronta SLA vuota.".into());
        }
        // A horizontal face is assigned to the lower slice by the contour
        // engine, so sample just inside the mesh at the bottom boundary.
        let samples = (0..n)
            .map(|i| {
                let z = if prism {
                    extent * 0.5
                } else if i == 0 {
                    1e-10_f64.min(range * 0.5)
                } else {
                    i as f64 * step
                };
                (bottom, z, z, step)
            })
            .collect();
        Ok(Self {
            samples,
            nominal: step,
            extent,
            prism,
        })
    }

    /// SLA uses a fixed integer grid. Unlike the fused-filament path,
    /// only complete regular layers are scheduled after the first one.
    pub(crate) fn resin(
        mesh: &Mesh,
        first: f64,
        step: f64,
        limit: f64,
        lift: f64,
    ) -> Result<Self, String> {
        let bottom = mesh.base() - lift;
        let top = mesh
            .triangles()
            .iter()
            .flatten()
            .map(|p| p[2])
            .fold(bottom, f64::max);
        let extent = top - bottom;
        if extent <= 0. || extent > limit || first > limit || first * 0.5 >= extent {
            return Err("Altezza del modello o del primo strato SLA fuori volume.".into());
        }
        let scaled = |v: f64| (v * SCALE).round() as i64;
        let n = 1 + (scaled(extent) - scaled(first)).max(0) / scaled(step);
        if n > MAX_LAYERS as i64 {
            return Err("Troppi strati SLA.".into());
        }
        let samples = (0..n)
            .map(|i| {
                let h = if i == 0 { first } else { step };
                let top = (scaled(first) + i * scaled(step)) as f64 / SCALE;
                let mid = top as f32 - h as f32 / 2.;
                (bottom, f64::from(mid), top, h)
            })
            .collect();
        Ok(Self {
            samples,
            nominal: step,
            extent,
            prism: lift == 0. && is_prism(mesh, bottom, top),
        })
    }

    /// Keep the first layer centered to protect adhesion. Above it the
    /// sampling plane tracks the lower face, including precise-Z changes.
    pub fn contour(&mut self, minimum: f64) -> Result<(), String> {
        for (_, z, top, h) in self.samples.iter_mut().skip(1) {
            if minimum > *h + 1e-6 {
                return Err(
                    "Quota minima del profilo Z superiore allo spessore dello strato.".into(),
                );
            }
            *z = *top - *h + minimum.min(*h);
        }
        Ok(())
    }

    /// Recompute the final printable layer before scheduling top shells.
    /// Most cuts never remove an entire layer. Check only the top plane
    /// first, and scan the rest only if that plane was fully subtracted.
    pub(crate) fn trim_subtracted_top(
        &mut self,
        mesh: &Mesh,
        offset: Point2,
        slicing: Slicing,
    ) -> Result<(), String> {
        let Some(&last) = self.samples.last() else {
            return Ok(());
        };
        if !mesh.negative_volumes().flatten().any(|face| {
            let [a, b, c] = face.map(|p| below(p[2] - last.0, last.1));
            a != b || b != c
        }) {
            return Ok(());
        }
        let top = Self {
            samples: vec![last],
            nominal: self.nominal,
            extent: self.extent,
            prism: true,
        };
        let mut removed = false;
        visit_layers(mesh, offset, &top, slicing, |layer, _, cut| {
            removed = cut.is_some() && layer.contours.is_empty();
            Ok(())
        })?;
        if removed {
            let (mut index, mut keep) = (0, 0);
            visit_layers(mesh, offset, self, slicing, |layer, _, _| {
                index += 1;
                if !layer.contours.is_empty() {
                    keep = index;
                }
                Ok(())
            })?;
            if keep == 0 {
                return Err("I volumi negativi eliminano tutto il modello.".into());
            }
            self.samples.truncate(keep);
            self.extent = self.samples[keep - 1].2;
        }
        Ok(())
    }

    /// Only trim a terminal run when the entire mesh above the cut,
    /// including every intersection, is narrower than one printable
    /// feature. This bound is monotone even for overhangs. Never drop
    /// an internal layer or turn an unprintable job into an empty one.
    pub fn trim_tip(&mut self, mesh: &Mesh, minimum: f64) -> usize {
        self.trim_end(mesh, minimum, false)
    }

    /// The leading edge of an inclined part can also be too narrow.
    /// Keep the original sampling heights to preserve the world placement.
    pub fn trim_lead(&mut self, mesh: &Mesh, minimum: f64) -> Self {
        let n = self.trim_end(mesh, minimum, true);
        Self {
            samples: self.samples.drain(..n).collect(),
            nominal: self.nominal,
            extent: self.extent,
            prism: self.prism,
        }
    }

    fn trim_end(&mut self, mesh: &Mesh, minimum: f64, lead: bool) -> usize {
        let n = self.len();
        if n < 2 {
            return 0;
        }
        let fits = |&(bottom, z, _, _): &(f64, f64, f64, f64)| {
            if !lead && below(self.extent, z) {
                return false;
            }
            if self.prism || minimum == 0. {
                return true;
            }
            let mut low = [f64::INFINITY; 2];
            let mut high = [f64::NEG_INFINITY; 2];
            for tri in mesh.triangles() {
                let vertices = tri
                    .iter()
                    .filter(|v| below(v[2] - bottom, z) == lead)
                    .map(|v| [v[0], v[1]]);
                let cut = facet_segment(tri, bottom, z, [0.; 2]);
                for p in vertices.chain(cut.into_iter().flatten()) {
                    for i in 0..2 {
                        low[i] = low[i].min(p[i]);
                        high[i] = high[i].max(p[i]);
                    }
                    if (0..2).all(|i| high[i] - low[i] + 1e-6 >= minimum) {
                        return true;
                    }
                }
            }
            false
        };
        if lead {
            if fits(&self.samples[0]) {
                return 0;
            }
            let skip = 1 + self.samples[1..n - 1].partition_point(|p| !fits(p));
            return skip;
        }
        if fits(&self.samples[n - 1]) {
            return 0;
        }
        let keep = 1 + self.samples[1..n - 1].partition_point(fits);
        self.samples.truncate(keep);
        n - keep
    }

    pub fn minimum_thickness(&self) -> f64 {
        self.samples
            .iter()
            .map(|p| p.3)
            .fold(self.nominal, f64::min)
    }

    pub(crate) fn range_samples(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        // PrintObjectSlice passes float sampling planes to slices_to_regions
        // while the range endpoints retain double precision.
        self.samples
            .iter()
            .map(|&(_, z, _, thickness)| (f64::from(z as f32), thickness))
    }
    pub fn mesh_z(&self, index: usize) -> f64 {
        self.samples[index].0 + self.samples[index].1
    }
    pub fn len(&self) -> usize {
        self.samples.len()
    }
    pub fn top(&self, index: usize) -> f64 {
        self.samples[index].2
    }
}

pub(crate) enum LayerSpace<'a> {
    Plate(&'a crate::bed::Bed),
    Belt(&'a crate::belt::Frame),
}

pub(crate) fn plan_layers(
    mesh: &Mesh,
    volume: Volume,
    offset: Point2,
    height: f64,
    first_height: f64,
    heights: LayerHeights,
    space: LayerSpace,
) -> Result<Planes, String> {
    if !LayerHeights::RANGE.contains(&first_height)
        || !height.is_finite()
        || !LayerHeights::RANGE.contains(&height)
        || offset.iter().any(|x| !x.is_finite())
        || !volume.z.is_finite()
        || volume.z <= 0.
        || volume.z > 214_700.
        || !(volume.x > 0. && volume.x <= 1000.)
        || !(volume.y > 0.
            && volume.y
                <= if matches!(space, LayerSpace::Belt(_)) {
                    crate::bed::BELT_LENGTH_LIMIT
                } else {
                    1000.
                })
    {
        return Err("Volume, posizione o altezza strato non validi.".into());
    }
    // Inclined slicing checks the unrotated part before planning layers.
    let lead = match space {
        LayerSpace::Plate(bed) => {
            bed.check_model(mesh, volume, offset, false)?;
            0.
        }
        LayerSpace::Belt(frame) => frame.lead(mesh, offset),
    };
    // Omit empty leading layers, retaining the phase of the slicing grid
    // anchored at the lowest floor. Sample at the center of a full bead.
    let (start_z, first_height) = if lead > 0. {
        if lead < first_height / 2. {
            (-lead, first_height - lead)
        } else {
            let start = (first_height - lead + height / 2.).rem_euclid(height) - height / 2.;
            (start, start + height)
        }
    } else {
        (0., first_height)
    };
    let bottom = mesh.base();
    let top = mesh
        .triangles()
        .iter()
        .flatten()
        .map(|p| p[2])
        .fold(bottom, f64::max);
    let extent = top - bottom;
    if extent <= 0. || extent > volume.z {
        return Err("Altezza del modello fuori volume.".into());
    }
    // A changed pose or first layer invalidates an imported curve. In
    // that case Orca falls back to nominal layers selected by midpoint.
    let variable = mesh.variable_layers() && matches!(space, LayerSpace::Plate(_));
    let curve = if variable {
        let generated;
        let profile = if let Some(p) = mesh
            .layer_height_profile()
            .filter(|p| p.matches(extent, first_height))
        {
            Some(p)
        } else if !mesh.layer_ranges().is_empty() && extent > first_height {
            generated = mesh.range_profile_at(extent, first_height, height)?;
            Some(&generated)
        } else {
            None
        };
        profile
            .map(|p| p.boundaries(extent, first_height, height, heights))
            .transpose()?
    } else {
        None
    };
    let partial = heights.precise.is_none() && !variable;
    let n = if let Some(tops) = &curve {
        tops.len()
    } else if partial {
        // An STL top such as 0.2 mm can round just above the nominal
        // plane. Use the same precision as the intersection sweep so
        // this rounding cannot create a second, nearly zero-height layer.
        let full = 1 + ((extent - first_height) / height).floor() as usize;
        let last = first_height + (full - 1) as f64 * height;
        full + usize::from(below(last, extent))
    } else {
        // Orca advances Z by addition. At an exact half-height boundary
        // repeated addition and index multiplication can differ by one
        // ULP and therefore by an entire layer before height correction.
        let mut z = first_height;
        let mut count = 1;
        while z + 0.5 * height < extent && count <= MAX_LAYERS {
            count += 1;
            z += height;
        }
        count
    };
    if n > MAX_LAYERS {
        return Err("Troppi strati.".into());
    }
    let delta = heights.adjustment(n, extent, first_height, height);
    let boundary = |i: usize| {
        if let Some(tops) = &curve {
            return tops[i];
        }
        let nominal = first_height + i as f64 * height;
        if partial {
            nominal.min(extent)
        } else {
            nominal + (i + 1).saturating_sub(n.saturating_sub(5)) as f64 * delta
        }
    };
    if boundary(n - 1) > volume.z + 1e-9 {
        return Err("Ultimo strato fuori dal volume di stampa.".into());
    }
    let planes: Vec<_> = (0..n)
        .map(|i| {
            let start = if i == 0 { start_z } else { boundary(i - 1) };
            let end = boundary(i);
            let mid = start + (end - start) / 2.;
            let z = if i == 0 && mid >= extent {
                extent * 0.5
            } else {
                mid.min(extent)
            };
            (bottom, z, end, end - start)
        })
        .collect();
    let prism = is_prism(mesh, bottom, top);
    Ok(Planes {
        prism,
        samples: planes,
        nominal: height,
        extent,
    })
}

impl Planes {
    fn active_planes(&self, face: &Triangle) -> (usize, usize) {
        let planes = &self.samples;
        let bottom = planes[0].0;
        let [a, b, c] = face.map(|p| p[2]);
        if a == b && b == c {
            return (0, 0);
        }
        let index = |z: f64| planes.partition_point(|p| !below(z - bottom, p.1));
        (index(a.min(b).min(c)), index(a.max(b).max(c)))
    }

    /// Use the body's planes and base, even for an offset or tilted mask.
    /// The body's prism shortcut does not apply to a modifier. Bound the
    /// total number of intersections across all volumes and painted faces.
    pub(crate) fn visit_mask(
        &self,
        faces: &[Triangle],
        offset: Point2,
        budget: &mut usize,
        first_layer: usize,
        mut visit: impl FnMut(usize, Layer) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut active = BTreeMap::<usize, Vec<usize>>::new();
        for (id, face) in faces.iter().enumerate() {
            let (start, end) = self.active_planes(face);
            let start = start.max(first_layer);
            if start >= end {
                continue;
            }
            *budget = budget
                .checked_sub(end - start)
                .ok_or("Troppe intersezioni nei volumi modificatori.")?;
            for i in start..end {
                active.entry(i).or_default().push(id);
            }
        }
        for (i, ids) in active {
            let layer = section(faces, &ids, self.samples[i], offset)?;
            if !layer.contours.is_empty() {
                visit(i, layer)?;
            }
        }
        Ok(())
    }
}

// Subtract each volume's actual section after the selected winding and
// closing rules have been applied to the body. Return both the new loops
// (cache key) and the resolved material so a later CloseHoles pass cannot
// fill a deliberately cut bore. Keep the unmodified path allocation-free.
pub(crate) fn visit_layers(
    mesh: &Mesh,
    offset: Point2,
    plan: &Planes,
    slicing: Slicing,
    mut visit: impl FnMut(Layer, usize, Option<MultiPolygon>) -> Result<(), String>,
) -> Result<(), String> {
    if mesh.negative_volumes().len() == 0 {
        return visit_raw(mesh, offset, plan, |layer, n| visit(layer, n, None));
    }
    let mut budget = 2_000_000;
    let mut masks = BTreeMap::<usize, Vec<geo::Polygon>>::new();
    let cutter = Slicing {
        mode: SlicingMode::Regular,
        closing_radius: Some(0.),
        resolution: slicing.resolution,
    };
    for faces in mesh.negative_volumes() {
        plan.visit_mask(faces, offset, &mut budget, 0, |i, layer| {
            masks
                .entry(i)
                .or_default()
                .extend(cutter.material(&layer.contours)?.0);
            Ok(())
        })?;
    }
    let mut index = 0;
    visit_raw(mesh, offset, plan, |mut layer, n| {
        let mask = masks.remove(&index);
        index += 1;
        if let Some(parts) = mask
            && !layer.contours.is_empty()
        {
            let body = slicing.material(&layer.contours)?;
            let cut = unary_union(&parts);
            if !body.intersects(&cut) {
                return visit(layer, n, None);
            }
            let remaining = body.difference(&cut).orient(Direction::Default);
            if remaining != body {
                layer.contours = remaining
                    .iter()
                    .flat_map(|poly| std::iter::once(poly.exterior()).chain(poly.interiors()))
                    .map(|ring| ring.0.iter().map(|p| [p.x, p.y]).collect())
                    .collect();
                return visit(layer, n, Some(remaining));
            }
        }
        visit(layer, n, None)
    })
}

// Sweep half-open triangle Z intervals over the actual sampling planes, including
// the midpoint of the final partial layer. No per-triangle/per-layer index.
fn visit_raw(
    mesh: &Mesh,
    offset: Point2,
    plan: &Planes,
    mut visit: impl FnMut(Layer, usize) -> Result<(), String>,
) -> Result<(), String> {
    let planes = &plan.samples;
    let n = planes.len();
    let mut starts = vec![Vec::new(); n];
    let mut ends = vec![Vec::new(); n + 1];
    let mut work = 0;
    for (id, face) in mesh.triangles().iter().enumerate() {
        let (first, end) = plan.active_planes(face);
        if first < end {
            work += end - first;
            if work > MAX_TRIANGLE_LAYER_PAIRS {
                return Err("Troppe intersezioni fra triangoli e strati.".into());
            }
            starts[first].push(id);
            ends[end].push(id);
        }
    }
    if plan.prism {
        let template = section(mesh.triangles(), &starts[0], planes[0], offset)?;
        for &(_, z, top, thickness) in planes {
            visit(
                Layer {
                    z,
                    top,
                    thickness,
                    contours: template.contours.clone(),
                },
                n,
            )?;
        }
        return Ok(());
    }
    let mut active = Vec::new();
    let mut slots = vec![0usize; mesh.face_count()];
    let mut batch = Vec::new();
    let mut count = 0;
    for (i, &sample) in planes.iter().enumerate() {
        for &id in &ends[i] {
            let slot = slots[id];
            active.swap_remove(slot);
            if slot < active.len() {
                slots[active[slot]] = slot;
            }
        }
        for &id in &starts[i] {
            slots[id] = active.len();
            active.push(id);
        }
        if work < 16000 {
            visit(section(mesh.triangles(), &active, sample, offset)?, n)?;
            continue;
        }
        count += active.len();
        batch.push((sample, active.clone()));
        if batch.len() == 64 || count >= 64000 || i + 1 == n {
            let results: Vec<_> = batch
                .par_iter()
                .map(|(sample, ids)| section(mesh.triangles(), ids, *sample, offset))
                .collect();
            for layer in results {
                visit(layer?, n)?;
            }
            batch.clear();
            count = 0;
        }
    }
    Ok(())
}

/// One raw section for placing manual brim discs in oriented mesh coordinates.
/// This deliberately excludes print offsets and process compensation.
pub fn brim_contours(mesh: &Mesh, height: f64) -> Result<Vec<Vec<Point2>>, String> {
    if !height.is_finite() || height <= 0. {
        return Err("Altezza del primo strato non valida.".into());
    }
    let h = height.min(mesh.height());
    let ids = (0..mesh.face_count()).collect::<Vec<_>>();
    Ok(section(
        mesh.triangles(),
        &ids,
        (mesh.base(), 0.5 * h, h, h),
        [0.; 2],
    )?
    .contours)
}

fn section(
    faces: &[Triangle],
    ids: &[usize],
    (bottom, z, top, thickness): (f64, f64, f64, f64),
    offset: Point2,
) -> Result<Layer, String> {
    let mut next = BTreeMap::<Grid, Grid>::new();
    for &id in ids {
        let face = &faces[id];
        if let Some((a, b)) = intersect(face, bottom, z, offset)
            && next.insert(a, b).is_some()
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
    Ok(Layer {
        z,
        top,
        thickness,
        contours: paths,
    })
}

fn intersect(t: &Triangle, bottom: f64, z: f64, offset: [f64; 2]) -> Option<(Grid, Grid)> {
    let [a, b] =
        facet_segment(t, bottom, z, offset)?.map(|p| p.map(|x| (x * SCALE).round() as i64));
    (a != b).then_some((a, b))
}

/// Section in bed coordinates before topology grid quantization. Project
/// paint boundaries at full precision so a stationary point on a rotated
/// edge does not oscillate by a grid unit between layers.
pub(crate) fn facet_segment(
    t: &Triangle,
    bottom: f64,
    z: f64,
    offset: Point2,
) -> Option<[Point2; 2]> {
    let (mut up, mut down) = (None, None);
    for i in 0..3 {
        let (p, q) = (t[i], t[(i + 1) % 3]);
        if below(p[2] - bottom, z) == below(q[2] - bottom, z) {
            continue;
        }
        let rising = p[2] < q[2];
        let (a, b) = if rising { (p, q) } else { (q, p) };
        let ratio = if (b[2] - bottom) as f32 == z as f32 {
            1.
        } else {
            (z - (a[2] - bottom)) / (b[2] - a[2])
        };
        let xy = std::array::from_fn(|j| a[j] + (b[j] - a[j]) * ratio + offset[j]);
        if rising {
            up = Some(xy);
        } else {
            down = Some(xy);
        }
    }
    match (down, up) {
        (Some(a), Some(b)) if a != b => Some([a, b]),
        _ => None,
    }
}
