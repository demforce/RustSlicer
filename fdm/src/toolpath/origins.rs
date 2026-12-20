//! Identify connected bodies from neighboring material sections. Two islands
//! can share a center even when they first meet above the surface being filled.
use super::{Band, Pattern, Role, plane::Fill};
use crate::{
    mesh::Mesh,
    profile::Motion,
    slice::Point2,
    slicing::INVALID,
    surface::{Center, Plane},
};
use geo::{Area, BooleanOps, BoundingRect, Coord, Polygon, Rect};
use std::collections::VecDeque;

pub(crate) struct Frames {
    pub needs_bodies: bool,
    pub(super) resolution: f64,
    assembly: Rect,
    separated: bool,
    starts: Vec<usize>,
    bodies: Vec<Rect>,
    owners: Vec<usize>,
}

fn merge(a: Rect, b: Rect) -> Rect {
    Rect::new(
        (a.min().x.min(b.min().x), a.min().y.min(b.min().y)),
        (a.max().x.max(b.max().x), a.max().y.max(b.max().y)),
    )
}

fn find(parents: &mut [usize], mut id: usize) -> usize {
    while parents[id] != id {
        parents[id] = parents[parents[id]];
        id = parents[id];
    }
    id
}

impl Frames {
    pub(super) fn single(assembly: Rect, resolution: f64) -> Self {
        Self {
            needs_bodies: false,
            resolution,
            assembly,
            separated: false,
            starts: Vec::new(),
            bodies: Vec::new(),
            owners: Vec::new(),
        }
    }

    pub(crate) fn new(
        mesh: &Mesh,
        offset: Point2,
        separated: bool,
        motion: &Motion,
        mut surfaces: impl Iterator<Item = crate::surface::Surface>,
    ) -> Self {
        let surface = motion.surface;
        let resolution = motion.dimensions.slicing.resolution;
        let mut frames = Self::single(
            mesh.xy_bounds(offset),
            if resolution > 0. { resolution } else { 0.01 },
        );
        if mesh.shells.is_some() {
            frames.separated = surface.separated_infills && separated;
            frames.needs_bodies = separated
                || mesh.infill_volumes().iter().any(|v| {
                    v.options.iter().any(|(key, value)| match key.as_str() {
                        "center_of_surface_pattern" => value == "each_model",
                        "top_surface_pattern"
                        | "bottom_surface_pattern"
                        | "internal_solid_infill_pattern" => {
                            matches!(value.as_str(), "archimedeanchords" | "octagramspiral")
                        }
                        _ => false,
                    })
                })
                || surfaces.any(|surface| {
                    surface.center == Center::Model
                        && [
                            surface.top.pattern,
                            surface.bottom.pattern,
                            surface.internal,
                        ]
                        .iter()
                        .any(|v| matches!(v, Pattern::Plane(Plane::Archimedean | Plane::Octagram)))
                });
        }
        frames
    }

    pub(crate) fn separate(&mut self, active: bool) {
        self.separated = self.needs_bodies && active;
    }

    pub(super) fn center(&self) -> Point2 {
        self.assembly.center().into()
    }

    pub(crate) fn index(&mut self, layers: &VecDeque<Band>) -> Result<(), String> {
        let mut parents = vec![];
        for (i, layer) in layers.iter().enumerate() {
            if i > 0 && std::rc::Rc::ptr_eq(&layers[i - 1].section, &layer.section) {
                self.starts.push(self.starts[i - 1]);
                continue;
            }
            self.starts.push(parents.len());
            for poly in &layer.section.material {
                let bounds = poly.bounding_rect().ok_or(INVALID)?;
                let id = parents.len();
                parents.push(id);
                self.bodies.push(bounds);
                if i == 0 {
                    continue;
                }
                let previous = &layers[i - 1].section;
                let mut join = |island: usize| {
                    let b = find(&mut parents, self.starts[i - 1] + island);
                    if b == id {
                        return;
                    }
                    let lower = &previous.material.0[island];
                    // Projected outlines alone can join disconnected parts.
                    // Require shared area on neighboring slices, excluding
                    // contacts at just a corner or along a single edge.
                    if poly == lower || poly.intersection(lower).unsigned_area() > 0. {
                        parents[b] = id;
                        self.bodies[id] = merge(self.bodies[id], self.bodies[b]);
                    }
                };
                if let Some(layout) = &previous.layout {
                    for j in layout.candidates(bounds) {
                        join(j);
                    }
                } else if !previous.material.0.is_empty() {
                    join(0);
                }
            }
        }
        for i in 0..parents.len() {
            let id = find(&mut parents, i);
            self.bodies[i] = self.bodies[id];
            parents[i] = id;
        }
        self.owners = parents;
        Ok(())
    }

    // A clipped fill patch belongs to the material island with the
    // largest intersection. Only evaluate polygon overlaps for ambiguous
    // bounding boxes (e.g. a second part inside the hole of a frame).
    fn body_index(&self, layer: &Band, mask: &Polygon) -> Option<usize> {
        if self.starts.is_empty() {
            return None;
        }
        let start = self.starts[layer.index];
        let section = &layer.section;
        let Some(layout) = &section.layout else {
            return if section.material.0.is_empty() {
                None
            } else {
                Some(start)
            };
        };
        let bounds = mask.bounding_rect()?;
        let mut candidates = layout.candidates(bounds);
        let first = candidates.next()?;
        let Some(next) = candidates.next() else {
            return Some(start + first);
        };
        let mut best = 0.;
        let mut owner = usize::MAX;
        for i in [first, next].into_iter().chain(candidates) {
            let area = section.material.0[i].intersection(mask).unsigned_area();
            if area > best || area > 0. && area == best && i < owner {
                owner = i;
                best = area;
            }
        }
        if owner == usize::MAX {
            None
        } else {
            Some(start + owner)
        }
    }

    fn body(&self, layer: &Band, mask: &Polygon) -> Rect {
        self.body_index(layer, mask)
            .map_or(self.assembly, |i| self.bodies[i])
    }

    pub(super) fn sparse_owner(&self, layer: &Band, mask: &Polygon) -> usize {
        if self.separated {
            self.body_index(layer, mask)
                .map_or(0, |i| self.owners[i] + 1)
        } else {
            0
        }
    }

    pub(super) fn owner_at(&self, layer: &Band, p: geo::Point) -> Option<usize> {
        use geo::Contains;
        if !self.separated || self.starts.is_empty() {
            return Some(0);
        }
        let section = &layer.section;
        let contains = |i: usize| section.material.0[i].contains(&p);
        let island = if let Some(layout) = &section.layout {
            layout
                .candidates(Rect::new(p.0, p.0))
                .filter(|&i| contains(i))
                .min()?
        } else if section.material.0.is_empty() || !contains(0) {
            return None;
        } else {
            0
        };
        Some(self.owners[self.starts[layer.index] + island] + 1)
    }

    pub(super) fn sparse_center(&self, layer: &Band, mask: &Polygon) -> Point2 {
        self.sparse_bounds(layer, mask).center().into()
    }

    pub(super) fn sparse_bounds(&self, layer: &Band, mask: &Polygon) -> Rect {
        if self.separated {
            self.body(layer, mask)
        } else {
            self.assembly
        }
    }

    // Work in the rotated pattern frame, then place the origin back on
    // the bed. The Hilbert lattice starts at the lower corner of the box.
    pub(super) fn origin(
        &self,
        layer: &Band,
        mask: &Polygon,
        fill: Fill,
        scope: Center,
        x: Coord,
        y: Coord,
    ) -> Coord {
        let dot = |a: Coord, b: Coord| a.x * b.x + a.y * b.y;
        let scope = match fill.role {
            Role::Sparse => Center::Model,
            Role::Top | Role::Bottom => scope,
            _ => Center::Surface,
        };
        if scope == Center::Surface {
            let rect = mask
                .exterior()
                .0
                .iter()
                .map(|&p| {
                    let q = (dot(p, x), dot(p, y));
                    Rect::new(q, q)
                })
                .reduce(merge)
                .unwrap();
            let pad = fill.bead + 0.0001;
            let at = if fill.curve == Plane::Hilbert {
                rect.min() - Coord { x: pad, y: pad }
            } else {
                rect.center()
            };
            return x * at.x + y * at.y;
        }
        let by_body = if fill.role == Role::Sparse {
            self.separated
        } else {
            scope == Center::Model && fill.curve != Plane::Hilbert
        };
        let rect = if by_body {
            self.body(layer, mask)
        } else {
            self.assembly
        };
        if fill.curve == Plane::Hilbert {
            let half = |axis: Coord| {
                if scope == Center::Assembly {
                    rect.width().max(rect.height()) * std::f64::consts::FRAC_1_SQRT_2
                } else {
                    (rect.width() * axis.x.abs() + rect.height() * axis.y.abs()) * 0.5
                }
            };
            return rect.center() - x * half(x) - y * half(y);
        }
        rect.center()
    }
}
