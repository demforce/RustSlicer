//! Optional Z contouring for exposed walls, top surfaces and ironing.
//! The layer schedule remains planar. Only the section plane and the
//! deposition moves change, leaving retractions and supports independent.
use crate::{
    job::Role,
    medial::{length, mix},
    mesh::{Mesh, Point, Triangle},
    slice::Point2,
    toolpath::{Band, Paths},
};
use rstar::{AABB, RTree, RTreeObject};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContourZ {
    pub enabled: bool,
    /// Sampling height above the previous layer, in mm.
    pub minimum: f64,
    /// Degrees above horizontal. Zero leaves wall edges unadjusted.
    pub wall_angle: f64,
    pub fixed_direction: bool,
}

impl Default for ContourZ {
    fn default() -> Self {
        Self {
            enabled: false,
            minimum: 0.05,
            wall_angle: 35.,
            fixed_direction: false,
        }
    }
}

impl ContourZ {
    pub(crate) fn validate(self) -> Result<(), String> {
        if !(0.0..=90.).contains(&self.wall_angle) || !(0.0..=100.).contains(&self.minimum) {
            return Err("Angolo o quota minima del profilo Z non validi.".into());
        }
        Ok(())
    }

    pub(crate) fn fixed(self) -> bool {
        self.enabled && self.fixed_direction
    }

    pub(crate) fn rotation(self, index: usize) -> f64 {
        if self.fixed() {
            0.
        } else {
            90. * (index % 2) as f64
        }
    }
}

// PrintObjectSlice uses one sampling offset for every region, including
// layers outside the modifier. Preserve the individual limits for ContourZ.
// Before slicing, bounds identify possible parents of an overlapping volume.
pub(crate) fn sampling_minimum(mesh: &Mesh, base: ContourZ, ranges: bool) -> Option<f64> {
    use rstar::Envelope;
    let mut minimum = base.enabled.then_some(base.minimum);
    let mut parents = Vec::<(AABB<Point>, bool, f64)>::new();
    let mut register = |bounds: AABB<Point>,
                        options: &std::collections::BTreeMap<String, String>,
                        volume: bool| {
        let enabled = options
            .get("zaa_enabled")
            .map(|v| matches!(v.as_str(), "1" | "true"));
        let height = options.get("zaa_min_z").map(|v| v.parse::<f64>().unwrap());
        if enabled.is_none() && height.is_none() {
            return;
        }
        let mut active = base.enabled;
        let mut offset = base.minimum;
        if volume {
            for &(area, on, z) in &parents {
                if bounds.intersects(&area) {
                    active |= on;
                    if on || enabled == Some(true) {
                        offset = offset.min(z);
                    }
                }
            }
        }
        let active = enabled.unwrap_or(active);
        let offset = height.unwrap_or(offset);
        if active {
            minimum = Some(minimum.map_or(offset, |z| z.min(offset)));
        }
        parents.push((bounds, active, offset));
    };
    if ranges {
        for range in mesh.layer_ranges() {
            register(
                AABB::from_corners(
                    [f64::MIN, f64::MIN, mesh.base() + range.start],
                    [f64::MAX, f64::MAX, mesh.base() + range.end],
                ),
                &range.options,
                false,
            );
        }
    }
    for volume in mesh.infill_volumes() {
        if volume.options.contains_key("zaa_enabled") || volume.options.contains_key("zaa_min_z") {
            register(
                AABB::from_points(volume.faces.iter().flatten()),
                &volume.options,
                true,
            );
        }
    }
    minimum
}

// Barycentric coordinates of a vertical ray in the projected triangle.
// Each face is indexed once, even if it spans many layers.
struct Facet {
    bounds: AABB<Point>,
    origin: Point,
    u: Point,
    v: Point,
    sin: f64,
}

impl RTreeObject for Facet {
    type Envelope = AABB<Point>;
    fn envelope(&self) -> Self::Envelope {
        self.bounds
    }
}

impl Facet {
    fn new([a, b, c]: Triangle) -> Option<Self> {
        let [x, y, z] = a;
        let (bx, by, bz) = (b[0] - x, b[1] - y, b[2] - z);
        let (cx, cy, cz) = (c[0] - x, c[1] - y, c[2] - z);
        let det = bx * cy - by * cx;
        if det == 0. {
            return None;
        }
        let horizontal = (by * cz - bz * cy).hypot(bz * cx - bx * cz);
        Some(Self {
            bounds: AABB::from_points([a, b, c].iter()),
            origin: a,
            u: [cy / det, -cx / det, bz],
            v: [-by / det, bx / det, cz],
            sin: horizontal / horizontal.hypot(det),
        })
    }

    fn height(&self, [x, y]: Point2) -> Option<f64> {
        let (x, y) = (x - self.origin[0], y - self.origin[1]);
        let u = self.u[0] * x + self.u[1] * y;
        let v = self.v[0] * x + self.v[1] * y;
        (u >= -1e-9 && v >= -1e-9 && u + v <= 1. + 1e-9)
            .then(|| self.origin[2] + u * self.u[2] + v * self.v[2])
    }
}

pub(crate) struct Index {
    facets: RTree<Facet>,
    position: Point2,
    minimum: f64,
}

struct Span<'a> {
    index: &'a Index,
    floor: f64,
    top: f64,
    ceiling: f64,
    low: f64,
    high: f64,
    radius: f64,
    wall: bool,
    slope: f64,
}

impl Span<'_> {
    fn offset(&self, p: Point2, local: Option<&[&Facet]>) -> f64 {
        let [x, y] = [p[0] - self.index.position[0], p[1] - self.index.position[1]];
        let ray = AABB::from_corners([x, y, self.floor], [x, y, self.ceiling]);
        let mut nearest = f64::INFINITY;
        let mut slope = 0.;
        let probe = |face: &Facet| {
            if let Some(z) = face.height([x, y])
                && z > self.floor
                && z <= self.ceiling
                && z < nearest
            {
                nearest = z;
                slope = face.sin;
            }
        };
        if let Some(faces) = local {
            faces.iter().copied().for_each(probe);
        } else {
            self.index
                .facets
                .locate_in_envelope_intersecting(&ray)
                .for_each(probe);
        }
        let mut d = nearest - self.top;
        if self.wall && slope > self.slope && d > self.low {
            d = (d - self.radius * slope).max(self.low);
        }
        if d > self.high + 0.03 || (self.wall && d > 0.) || d.abs() < 1e-6 {
            return 0.;
        }
        d.clamp(self.low, self.high)
    }
}

impl Index {
    pub fn new(mesh: &Mesh, position: Point2, minimum: f64) -> Self {
        let facets = RTree::bulk_load(
            mesh.triangles()
                .iter()
                .copied()
                .filter_map(Facet::new)
                .collect(),
        );
        Self {
            facets,
            position,
            minimum,
        }
    }

    pub fn layer(
        &self,
        paths: &mut Paths,
        start: usize,
        band: &Band,
        plane: f64,
        print_z: f64,
        limit: f64,
    ) -> Result<(), String> {
        if band.index == 0 {
            return Ok(());
        }
        let input = paths.moves.split_off(start);
        paths.remaining += input.len();
        let h = band.thickness;
        let top = plane + h - self.minimum;
        let mut samples = Vec::new();
        let mut local = Vec::with_capacity(9);
        for m in input {
            let settings = if m.local_rate == 0 {
                paths.surface.contour
            } else {
                paths.local_fill.rates[usize::from(m.local_rate) - 1]
                    .surface
                    .contour
            };
            let wall = matches!(m.role, Role::InnerWall | Role::OuterWall);
            let iron = m.role == Role::Ironing;
            if !settings.enabled
                || !(wall || iron || m.role == Role::Top)
                || m.scarf.is_some()
                || m.spiral.is_some()
            {
                paths.charge(1)?;
                paths.moves.push(m);
                continue;
            }
            if settings.minimum > h + 1e-6 {
                return Err(
                    "Quota minima del profilo Z superiore allo spessore dello strato.".into(),
                );
            }
            let radius = if wall { 0.5 * m.width } else { 0. };
            let high = if iron { h } else { settings.minimum };
            let span = Span {
                index: self,
                floor: plane,
                top,
                ceiling: top + radius + high + 0.03,
                low: if iron { -h - 0.1 } else { settings.minimum - h },
                high,
                radius,
                wall,
                slope: if wall && settings.wall_angle > 0. {
                    settings.wall_angle.to_radians().sin()
                } else {
                    1.
                },
            };
            let [x, y] = self.position;
            let bounds = AABB::from_corners(
                [m.from[0] - x, m.from[1] - y, plane],
                [m.to[0] - x, m.to[1] - y, span.ceiling],
            );
            // On a broad facet all samples share a very small candidate
            // list. Bound the direct search for highly tessellated models.
            local.clear();
            local.extend(self.facets.locate_in_envelope_intersecting(&bounds).take(9));
            if local.is_empty() {
                paths.charge(1)?;
                paths.moves.push(m);
                continue;
            }
            let len = length(m.from, m.to);
            let count = (len / 0.1).ceil().max(1.) as usize;
            samples.clear();
            // The samples of a single move lie in a vertical plane. Use
            // distance along XY and offset in Z for the collinearity test.
            for i in 0..=count {
                let t = i as f64 / count as f64;
                let p = if i == count {
                    m.to
                } else {
                    mix(m.from, m.to, t)
                };
                let z = span.offset(p, (local.len() <= 8).then_some(local.as_slice()));
                if z != 0. && (print_z + z < 0.1 - 1e-6 || print_z + z > limit + 1e-6) {
                    return Err("Profilo Z fuori dal volume di stampa o sotto 0,1 mm.".into());
                }
                let n = samples.len();
                if n >= 2 {
                    let (a, u): (f64, f64) = samples[n - 2];
                    let (b, v) = samples[n - 1];
                    let dx = (b - a) * len;
                    let dz = v - u;
                    if (dx * (z - u) - dz * (t - a) * len).abs() < 1e-4 * dx.hypot(dz) {
                        samples.pop();
                    }
                }
                samples.push((t, z));
            }
            paths.charge(samples.len() - 1)?;
            for w in samples.windows(2) {
                let mut part = m.section(w[0].0, w[1].0);
                part.contour = [w[0].1 as f32, w[1].1 as f32];
                paths.moves.push(part);
            }
        }
        Ok(())
    }
}
