//! Contact loops, solid upper interfaces, and final support ironing.
use super::{Layer, Paths, Region, Role, Support, TreeStyle, walls};
use crate::{
    job::Move,
    medial::{length, mix},
};
use geo::{BooleanOps, Polygon, algorithm::bool_ops::unary_union};
use rstar::RTree;
use std::f64::consts::TAU;

pub(super) fn exposed_contacts(layers: &mut [Layer]) {
    let mut index = 0;
    for i in 0..layers.len() {
        let (before, after) = layers.split_at_mut(i + 1);
        let layer = &mut before[i];
        if layer.footprint.0.is_empty() {
            continue;
        }
        layer.support_index = index;
        index += 1;
        if layer.contact.0.is_empty() {
            continue;
        }
        // A lower interface can be exposed at a ledge without being a
        // contact. Start with the original contact, then clip against the
        // final column and the support directly above it.
        layer.contact = layer
            .contact
            .intersection(&layer.footprint)
            .intersection(&layer.roof);
        if let Some(upper) = after.first()
            && !upper.footprint.0.is_empty()
        {
            layer.contact = layer.contact.difference(&upper.footprint);
        }
    }
}

pub(super) fn mark_short_paths(moves: &mut [Move], threshold: f64) {
    // The limit is a radius. A connected extrusion is one entity, even
    // when its G-code contains hundreds of short tessellated segments.
    for path in moves.chunk_by_mut(|a, b| a.role == b.role) {
        if matches!(path[0].role, Role::Support | Role::SupportInterface)
            && path.iter().map(|m| length(m.from, m.to)).sum::<f64>() <= TAU * threshold
        {
            for m in path {
                m.small_perimeter = true;
            }
        }
    }
}

impl Paths {
    pub(super) fn solid_support(
        &mut self,
        area: &Region,
        angle: f64,
        spacing: f64,
        role: Role,
    ) -> Result<(), String> {
        let region = walls::inset(area, spacing * 0.5);
        let start = self.moves.len();
        self.raster_rows(
            &region,
            angle,
            spacing,
            role,
            None,
            crate::toolpath::RasterLayout::SolidSupport,
        )?;
        // Connected turns stay half a pitch inside the boundary. Free
        // ends can use most of that clearance without leaving the mask.
        let extend = |a, b| mix(a, b, -0.45 * spacing / length(a, b));
        let paths = &mut self.moves[start..];
        for i in 0..paths.len() {
            if paths[i].role != role {
                continue;
            }
            let (a, b) = (paths[i].from, paths[i].to);
            if i > 0 && paths[i - 1].role == Role::Travel {
                let tip = extend(a, b);
                paths[i - 1].to = tip;
                paths[i].from = tip;
            }
            if i + 1 == paths.len() || paths[i + 1].role == Role::Travel {
                let tip = extend(b, a);
                paths[i].to = tip;
                if let Some(travel) = paths.get_mut(i + 1) {
                    travel.from = tip;
                } else {
                    self.last = tip;
                }
            }
        }
        Ok(())
    }

    pub(super) fn iron_contact(
        &mut self,
        layer: &Layer,
        angle: f64,
        opt: Support,
        bead: f64,
    ) -> Result<(), String> {
        let mut area = &layer.contact;
        let inset;
        if opt.tree.enabled && opt.tree.style != TreeStyle::Organic {
            inset = walls::inset(area, bead * 0.5);
            area = &inset;
        }
        let spacing = opt.iron_spacing.max(0.05);
        if opt.iron_concentric {
            self.concentric(area, spacing, Role::SupportIroning)
        } else {
            let rotation = 90. * (layer.support_index % 2) as f64;
            self.solid_support(area, angle + rotation, spacing, Role::SupportIroning)
        }
    }

    pub(super) fn contact_loop(&mut self, area: &Region) -> Result<Region, String> {
        let outline = walls::inset(area, 0.5 * self.nominal);
        let radius = 1.5 * self.nominal;
        let step = 3. * radius;
        let mut notches = Vec::<Polygon>::new();
        // Keep hexagonal relief cuts apart across nearby edges and holes.
        for poly in &outline {
            let mut placed = RTree::<[f64; 2]>::new();
            for ring in std::iter::once(poly.exterior()).chain(poly.interiors()) {
                for edge in ring.lines() {
                    let a = edge.start.into();
                    let b = edge.end.into();
                    let d = length(a, b);
                    if d < super::EPS {
                        continue;
                    }
                    let point = if placed
                        .nearest_neighbor(&a)
                        .is_some_and(|p| length(*p, a) < step)
                    {
                        if d <= step {
                            continue;
                        }
                        mix(a, b, step / d)
                    } else {
                        a
                    };
                    if placed
                        .nearest_neighbor(&point)
                        .is_some_and(|p| length(*p, point) < step - super::EPS)
                    {
                        continue;
                    }
                    placed.insert(point);
                    if notches.len() >= self.remaining / 6 {
                        return Err(super::LIMIT.into());
                    }
                    notches.push(Polygon::new(
                        (0..6)
                            .map(|k| {
                                let (s, c) = (k as f64 * TAU / 6.).sin_cos();
                                [point[0] + radius * c, point[1] + radius * s]
                            })
                            .collect(),
                        vec![],
                    ));
                }
            }
        }
        let loops = if notches.is_empty() {
            outline
        } else {
            outline.difference(&unary_union(&notches))
        };
        self.support_rings(&loops, Role::SupportInterface)?;
        Ok(walls::inset(&loops, 1.1 * radius))
    }
}
