//! Project face annotations onto material regions or individual moves.
//! The material plan and preview use the same path assignments.
mod beams;
mod regions;
use super::{PrintLayer, Process, Role, bead_pitch};
use crate::{
    medial::{length, mix},
    mesh::{Mesh, Triangle},
    slice::{Planes, Point2, facet_segment},
};
pub(super) use regions::Regions;
use rstar::{
    AABB, PointDistance, RTree, RTreeObject,
    primitives::{GeomWithData, Line},
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub top: u32,
    pub bottom: u32,
    pub width: f64,
    pub depth: f64,
    pub shells: bool,
    pub beams: bool,
    pub beam_width: f64,
    pub orientation: f64,
    pub layers: u32,
    pub cells: u32,
    pub avoid: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            top: 0,
            bottom: 0,
            width: 0.,
            depth: 0.,
            shells: false,
            beams: false,
            beam_width: 0.8,
            orientation: 22.5,
            layers: 2,
            cells: 2,
            avoid: 2,
        }
    }
}

impl Settings {
    pub(crate) fn width_at(self, i: usize) -> f64 {
        if self.beams {
            0.
        } else if i.is_multiple_of(2) && self.depth > 0. {
            self.depth
        } else {
            self.width
        }
    }
    pub(crate) fn validate(self) -> Result<(), String> {
        if !(0.01..=f32::MAX as f64).contains(&self.beam_width)
            || !(0. ..=360.).contains(&self.orientation)
            || self.cells == 0
            || self.layers == 0
        {
            return Err("Parametri degli incastri a travi non validi.".into());
        }
        if [self.width, self.depth]
            .into_iter()
            .any(|x| !x.is_finite() || x < 0. || x > f32::MAX as f64)
        {
            return Err(
                "Larghezza e profondità della regione dipinta devono essere finite e non negative."
                    .into(),
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub movement: usize,
    /// Fraction of this move, ordered from start to end.
    pub range: [f64; 2],
    /// One-based filament index, as stored in the mesh.
    pub filament: u8,
}

#[derive(Clone, Copy)]
struct Face {
    t: Triangle,
    id: u8,
    determinant: f64,
}

fn cross(a: Point2, b: Point2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn xy(t: [f64; 3]) -> Point2 {
    [t[0], t[1]]
}

impl Face {
    fn new(t: Triangle, id: u8) -> Self {
        let [a, b, c] = t.map(xy);
        Self {
            t,
            id,
            determinant: cross(crate::coverage::sub(b, a), crate::coverage::sub(c, a)),
        }
    }
    fn height(self, p: Point2) -> Option<f64> {
        use crate::coverage::sub;
        let [a, b, c] = self.t;
        let v = sub(p, xy(a));
        let f = cross(v, sub(xy(c), xy(a))) / self.determinant;
        let g = cross(sub(xy(b), xy(a)), v) / self.determinant;
        (f >= -1e-9 && g >= -1e-9 && f + g <= 1. + 1e-9)
            .then_some(a[2] + f * (b[2] - a[2]) + g * (c[2] - a[2]))
    }
}
impl RTreeObject for Face {
    type Envelope = AABB<Point2>;
    fn envelope(&self) -> Self::Envelope {
        AABB::from_points(&self.t.map(xy))
    }
}

type Edge = GeomWithData<Line<Point2>, u8>;
struct Section<'a> {
    surfaces: &'a RTree<Face>,
    edges: RTree<Edge>,
    z: &'a [f64],
    layer: usize,
    penetration: [usize; 2],
    width: f64,
    inset: f64,
    project: bool,
}
const COMPLEX: &str = "La segmentazione supera il limite di lavoro per le facce dipinte.";

// Actual faces take priority over projected shells. Among overlapping
// projections Orca subtracts assigned regions in ascending filament order
// and restores the underlying material (zero) last.
fn priority(step: usize, id: u8) -> (bool, bool, u8, usize) {
    (step != 0, id == 0, id, step)
}

impl Section<'_> {
    fn sample(&self, p: Point2, work: &mut usize) -> Result<u8, String> {
        *work = work.checked_sub(1).ok_or(COMPLEX)?;
        let Some(edge) = self.edges.nearest_neighbor(&p) else {
            return Ok(0);
        };
        let d = edge.distance_2(&p).sqrt();
        let side = if self.width == 0. || d <= self.width + 1e-8 {
            edge.data
        } else {
            0
        };
        if !self.project {
            return Ok(side);
        }
        // Test the nearest surface in both vertical directions, including
        // clear faces to stop the projection at cavities or another shell.
        let z = self.z[self.layer];
        let mut near = [(f64::INFINITY, 0u8); 2];
        for face in self
            .surfaces
            .locate_in_envelope_intersecting(&AABB::from_point(p))
        {
            *work = work.checked_sub(1).ok_or(COMPLEX)?;
            if let Some(h) = face.height(p) {
                let dir = usize::from(h < z);
                let dist = (h - z).abs();
                if dist < near[dir].0 - 1e-9
                    || ((dist - near[dir].0).abs() < 1e-9 && face.id > near[dir].1)
                {
                    near[dir] = (dist, face.id);
                }
            }
        }
        let mut best = None;
        for (dir, (delta, id)) in near.into_iter().enumerate() {
            // The unpainted surface also projects: it restores the original
            // role's material over a colored side wall.
            if !delta.is_finite() {
                continue;
            }
            let step = if dir == 0 {
                self.z[self.layer + 1..].partition_point(|s| *s <= z + delta + 1e-8)
            } else {
                self.layer - self.z[..self.layer].partition_point(|s| *s < z - delta - 1e-8)
            };
            // Deeper projections are inset by one width plus one pitch on
            // each step, leaving the edge to its own perimeter material.
            if step < self.penetration[dir].max(1)
                && best.is_none_or(|(s, color)| priority(step, id) < priority(s, color))
                && d + 1e-8 >= step as f64 * self.inset
            {
                best = Some((step, id));
            }
        }
        Ok(best.map_or(side, |(_, id)| id))
    }

    fn trace(
        &self,
        j: usize,
        a: Point2,
        b: Point2,
        spans: &mut Vec<Span>,
        work: &mut usize,
    ) -> Result<(), String> {
        // Bracket transitions with samples no farther than 0.1 mm apart,
        // then refine just the boundaries instead of fragmenting every path.
        let count = (length(a, b) * 10.).ceil().max(1.) as usize;
        let mut start = 0.;
        let mut prev = 0.5 / count as f64;
        let mut slot = self.sample(mix(a, b, prev), work)?;
        for k in 1..count {
            let t = (k as f64 + 0.5) / count as f64;
            let next = self.sample(mix(a, b, t), work)?;
            if slot != next {
                let (mut lo, mut hi) = (prev, t);
                for _ in 0..14 {
                    let mid = lo.midpoint(hi);
                    if self.sample(mix(a, b, mid), work)? == slot {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let end = lo.midpoint(hi);
                if slot != 0 {
                    spans.push(Span {
                        movement: j,
                        filament: slot,
                        range: [start, end],
                    });
                }
                start = end;
                slot = next;
            }
            prev = t;
        }
        if slot != 0 {
            spans.push(Span {
                movement: j,
                filament: slot,
                range: [start, 1.],
            });
        }
        Ok(())
    }
}

pub(super) fn project(
    mesh: &Mesh,
    offset: Point2,
    planes: &Planes,
    layers: &[PrintLayer],
    p: Process,
    settings: Settings,
    width: f64,
) -> Result<Vec<Vec<Span>>, String> {
    if mesh.filament_map().is_empty() {
        return Ok(vec![]);
    }
    let mut budget = super::MAX_MOVES;
    let mut output = vec![vec![]; planes.len()];
    visit(mesh, offset, planes, p, settings, width, |section, work| {
        let i = section.layer;
        let layer = &layers[i];
        for (j, m) in layer.moves.iter().enumerate() {
            if m.extrude
                && !matches!(
                    m.role,
                    Role::Support
                        | Role::SupportInterface
                        | Role::SupportIroning
                        | Role::Brim
                        | Role::Skirt
                )
            {
                section.trace(j, m.from, m.to, &mut output[i], work)?;
                if output[i].len() > budget {
                    return Err(COMPLEX.into());
                }
            }
        }
        budget -= output[i].len();

        Ok(())
    })?;
    Ok(output)
}

fn visit(
    mesh: &Mesh,
    offset: Point2,
    planes: &Planes,
    p: Process,
    settings: Settings,
    width: f64,
    mut handle: impl FnMut(&Section<'_>, &mut usize) -> Result<(), String>,
) -> Result<(), String> {
    let n = planes.len();
    let z: Vec<_> = (0..n).map(|i| planes.mesh_z(i) - mesh.base()).collect();
    let depth = |v: u32, default: usize| if v == 0 { default } else { v as usize };
    let penetration = [depth(settings.top, p.top), depth(settings.bottom, p.bottom)];
    let mut surfaces = vec![];
    let mut sides = vec![];
    let mut starts = vec![vec![]; n + 1];
    let mut ends = vec![vec![]; n + 1];
    let mut projections = vec![[0i64; 2]; n + 1];
    let mut pairs = 0usize;
    for face in 0..mesh.face_count() {
        mesh.visit_filament_face(face, |triangle, id| {
            let t = triangle.map(|[x, y, h]| [x + offset[0], y + offset[1], h - mesh.base()]);
            let [a, b, c] = t.map(|v| v[2]);
            let low = a.min(b).min(c);
            let high = a.max(b).max(c);
            let first = z.partition_point(|v| (*v as f32) <= low as f32);
            let end = z.partition_point(|v| (*v as f32) <= high as f32);
            if first < end {
                starts[first].push(sides.len());
                ends[end].push(sides.len());
                pairs += end - first;
                sides.push((t, id));
            }
            let surface = Face::new(t, id);
            if surface.determinant.abs() > 1e-12 {
                surfaces.push(surface);
                let kind = usize::from(id != 0);
                let from = first.saturating_sub(penetration[0].max(1));
                let to = end.saturating_add(penetration[1].max(1)).min(n);
                projections[from][kind] += 1;
                projections[to][kind] -= 1;
            }
        });
        if pairs > 30_000_000 {
            return Err(COMPLEX.into());
        }
    }
    let surfaces = RTree::bulk_load(surfaces);
    let mut active = BTreeSet::<usize>::new();
    let mut work = 120_000_000;
    let mut projected = [0; 2];
    for i in 0..n {
        for id in &ends[i] {
            active.remove(id);
        }
        active.extend(&starts[i]);
        for (a, v) in projected.iter_mut().zip(projections[i]) {
            *a += v;
        }
        if projected[1] == 0 && !active.iter().any(|&k| sides[k].1 != 0) {
            continue;
        }
        let edges = active
            .iter()
            .filter_map(|&k| {
                let (t, id) = &sides[k];
                let [a, b] = facet_segment(t, 0., z[i], [0.; 2])?;
                Some(GeomWithData::new(Line::new(a, b), *id))
            })
            .collect();
        let section = Section {
            surfaces: &surfaces,
            edges: RTree::bulk_load(edges),
            z: &z,
            layer: i,
            penetration,
            width: settings.width_at(i),
            inset: width
                + bead_pitch(
                    width,
                    planes.top(i) - if i == 0 { 0. } else { planes.top(i - 1) },
                ),
            project: projected != [0, 0],
        };
        handle(&section, &mut work)?;
    }
    Ok(())
}
