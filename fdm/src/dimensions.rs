//! XY corrections precede wall planning. Keep a second footprint only where
//! first-layer compensation must not affect adhesion or support detection.
mod conical;
use crate::{slice::Volume, walls};
pub use conical::ConicalOverhang;
pub(crate) use conical::Projection;
use geo::{
    Area, BooleanOps, BoundingRect, Coord, Line, LineString, MultiPolygon, Polygon, Simplify,
    Validation,
    algorithm::{
        bool_ops::unary_union,
        orient::{Direction, Orient},
    },
    line_intersection::{LineIntersection, line_intersection},
};
use rstar::{RTree, RTreeObject};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dimensions {
    pub slicing: crate::slicing::Slicing,
    pub overhang: ConicalOverhang,
    pub polyholes: crate::polyhole::Polyholes,
    pub contour: f64,
    pub hole: f64,
    pub foot: f64,
    pub layers: usize,
    pub density: f64,
    pub follow_brim: bool,
}

impl Default for Dimensions {
    fn default() -> Self {
        Self {
            slicing: Default::default(),
            overhang: Default::default(),
            polyholes: Default::default(),
            contour: 0.,
            hole: 0.,
            foot: 0.,
            layers: 1,
            density: 100.,
            follow_brim: false,
        }
    }
}

impl Dimensions {
    pub(crate) fn validate(self) -> Result<(), String> {
        self.slicing.validate()?;
        self.overhang.validate()?;
        self.polyholes.validate()?;
        if !self.contour.is_finite()
            || !self.hole.is_finite()
            || !self.foot.is_finite()
            || self.foot < 0.
            || self.layers == 0
            || !(50.0..=100.).contains(&self.density)
        {
            return Err("Compensazione dimensionale non valida.".into());
        }
        Ok(())
    }

    pub(crate) fn correction(self, index: usize, raised: bool, bed: Volume) -> Correction {
        let foot = if raised || index >= self.layers {
            0.
        } else {
            self.foot * ((self.layers - index) as f64 / self.layers as f64)
        };
        Correction {
            slicing: self.slicing,
            contour: self.contour,
            hole: self.hole,
            foot,
            bed: [bed.x, bed.y],
        }
    }

    // Only the internal solid infill is thinned, starting on layer two.
    pub(crate) fn solid_density(self, index: usize) -> f64 {
        if index == 0 || index > self.layers || self.density == 100. {
            100.
        } else {
            100. - (100. - self.density) * ((self.layers - index + 1) as f64 / self.layers as f64)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Correction {
    pub slicing: crate::slicing::Slicing,
    contour: f64,
    hole: f64,
    foot: f64,
    bed: [f64; 2],
}

impl Correction {
    pub fn apply(
        self,
        mut material: MultiPolygon,
        min_width: f64,
    ) -> Result<(MultiPolygon, Option<MultiPolygon>), String> {
        if self.contour != 0. || self.hole != 0. {
            let span = self.bed[0].max(self.bed[1]);
            if self.contour.abs().max(self.hole.abs()) > span {
                return Err("Compensazione XY maggiore del piatto.".into());
            }
            // Upstream grows boundaries before shrinking them. A growing
            // contour may merge islands or a growing hole may open a slot.
            for (c, h) in [
                (self.contour.max(0.), self.hole.max(0.)),
                (self.contour.min(0.), self.hole.min(0.)),
            ] {
                if c != 0. || h != 0. {
                    material = resize(&material, c, h);
                }
            }
            clean_offset(&mut material);
            let bounds = material
                .bounding_rect()
                .ok_or("La compensazione XY elimina la sezione.")?;
            if bounds.min().x < -1e-6
                || bounds.min().y < -1e-6
                || bounds.max().x > self.bed[0] + 1e-6
                || bounds.max().y > self.bed[1] + 1e-6
            {
                return Err("La compensazione XY esce dal piatto.".into());
            }
        }
        if self.foot <= 0. {
            return Ok((material, None));
        }
        let mut budget = 1_000_000;
        let mut corrected = Vec::with_capacity(material.0.len());
        for p in &material {
            corrected.push(protect_thin_walls(p, self.foot, min_width, &mut budget)?);
        }
        let mut corrected = MultiPolygon(corrected);
        clean_offset(&mut corrected);
        Ok((corrected, Some(material)))
    }
}

// A miter limit of 3 bevels angles below 2 asin(1/3). Seed a tiny
// flat edge on the bisector so the offset grows by one step there,
// instead of extending each tangent to the maximum miter length.
pub(crate) fn bevel_sharp(ring: &mut LineString) {
    let n = ring.0.len().saturating_sub(1);
    let mut out = vec![];
    for i in 0..n {
        let v = ring.0[i];
        let a = ring.0[(i + n - 1) % n] - v;
        let b = ring.0[(i + 1) % n] - v;
        let x = a.x.hypot(a.y);
        let y = b.x.hypot(b.y);
        if x > 0.0001 && y > 0.0001 && a.x * b.x + a.y * b.y > 7. / 9. * x * y {
            if out.is_empty() {
                out.extend_from_slice(&ring.0[..i]);
            }
            out.push(v + a * (0.00001 / x));
            out.push(v + b * (0.00001 / y));
        } else if !out.is_empty() {
            out.push(v);
        }
    }
    if out.len() > n {
        out.push(out[0]);
        ring.0 = out;
    }
}

// Miter joins may emit their two tangent points as well as the actual
// vertex. Repeated offsets on those near-collinear triples can produce
// slivers smaller than the medial-axis integer grid. Include the closing
// edge, where ordinary open-line simplification preserves a spurious start.
pub(crate) fn clean_ring(ring: &mut LineString) {
    if ring.0.len() <= 4 {
        return;
    }
    let mut reduced = ring.simplify(0.000002);
    let n = reduced.0.len() - 1;
    if n > 3 {
        let (a, b, c) = (reduced.0[n - 1], reduced.0[0], reduced.0[1]);
        let (d, e) = (b - a, c - b);
        if d.x * e.x + d.y * e.y >= 0.
            && (d.x * e.y - d.y * e.x).abs() <= 0.000002 * (c.x - a.x).hypot(c.y - a.y)
        {
            reduced.0.pop();
            reduced.0[0] = a;
        }
    }
    if reduced.0.len() >= 4 {
        *ring = reduced;
    }
}
pub(crate) fn clean_offset(region: &mut MultiPolygon) {
    for p in &mut region.0 {
        p.exterior_mut(clean_ring);
        p.interiors_mut(|rings| rings.iter_mut().for_each(clean_ring));
    }
}

fn resize(original: &MultiPolygon, contour: f64, hole: f64) -> MultiPolygon {
    let offset = |r: &LineString, amount: f64| {
        let region = MultiPolygon(vec![Polygon::new(r.clone(), vec![])]);
        if amount == 0. {
            region
        } else {
            walls::inset(&region, -amount)
        }
    };
    let mut parts = vec![];
    for p in original {
        let outside = offset(p.exterior(), contour);
        let holes: Vec<_> = p
            .interiors()
            .iter()
            .flat_map(|ring| offset(ring, hole).0)
            .collect();
        if holes.is_empty() {
            parts.extend(outside.0);
        } else {
            parts.extend(outside.difference(&unary_union(&holes)).0);
        }
    }
    unary_union(&parts).orient(Direction::Default)
}

fn protect_thin_walls(
    p: &Polygon,
    amount: f64,
    min_width: f64,
    budget: &mut usize,
) -> Result<Polygon, String> {
    let reach = min_width + 2. * amount;
    let bounds = p.bounding_rect().unwrap();
    if bounds.width().min(bounds.height()) < reach + 1e-4 || p.unsigned_area() < 5. * reach * reach
    {
        return Ok(p.clone());
    }
    let original = MultiPolygon(vec![p.clone()]);
    // A solid rectangle has no local restrictions after the size check.
    if p.interiors().is_empty() && walls::box_bounds(p.exterior()).is_some() {
        return Ok(walls::inset(&original, amount)
            .0
            .pop()
            .unwrap_or_else(|| p.clone()));
    }
    // A very thin frame can have long diagonal sight lines in the corners
    // even though no part of it can accommodate two external bead centers.
    if walls::inset(&original, min_width * 0.5).0.is_empty() {
        return Ok(p.clone());
    }
    let rings = || std::iter::once(p.exterior()).chain(p.interiors());
    let edges = RTree::bulk_load(rings().flat_map(|r| r.lines()).collect());
    let mut result = Vec::new();
    let mut uniform = true;
    for ring in rings() {
        let mut samples = vec![];
        for line in ring.lines() {
            let d = line.delta();
            let len = d.x.hypot(d.y);
            if len < 1e-9 {
                continue;
            }
            let n = (len / 0.5).ceil() as usize;
            *budget = budget
                .checked_sub(n)
                .ok_or("Troppi campioni per compensare lo strato.")?;
            let normal = Coord {
                x: -d.y / len,
                y: d.x / len,
            };
            for i in 0..n {
                let start = line.start + d * (i as f64 / n as f64);
                let center = start + d * (0.5 / n as f64);
                let ray = Line::new(center, center + normal * reach);
                let mut offset = amount;
                for other in edges.locate_in_envelope_intersecting(&ray.envelope()) {
                    if *other == line {
                        continue;
                    }
                    if let Some(LineIntersection::SinglePoint { intersection, .. }) =
                        line_intersection(ray, *other)
                    {
                        let v = intersection - center;
                        offset = offset.min(((v.x.hypot(v.y) - min_width) * 0.5).max(0.));
                    }
                }
                uniform &= offset >= amount - 1e-7;
                samples.push((start, normal, offset));
            }
        }
        if samples.len() < 3 {
            return Ok(p.clone());
        }
        // A vertex belongs to both neighboring spans. Ease the transition
        // into a narrow rib without ever increasing its local shrinkage.
        let n = samples.len();
        let mut offsets: Vec<_> = (0..n)
            .map(|i| samples[i].2.min(samples[(i + n - 1) % n].2))
            .collect();
        // The narrow end of a taper can reach the protected width
        // between two sample centers. Evaluate the distance at the
        // vertex itself before smoothing, as in contour_distance2.
        if let Some(width) = walls::flank_width(p) {
            for (i, offset) in offsets.iter_mut().enumerate() {
                let (point, normal, _) = samples[i];
                if normal == samples[(i + n - 1) % n].1
                    && let Some(chord) = width(point, normal)
                {
                    *offset = (0.5 * (chord - min_width)).clamp(0., amount);
                    uniform &= *offset >= amount - 1e-7;
                }
            }
        }
        if offsets.iter().any(|d| *d < amount) {
            let mut next = offsets.clone();
            for _ in 0..3 {
                for (i, d) in offsets.iter().enumerate() {
                    let adjacent = (offsets[(i + n - 1) % n] + offsets[(i + 1) % n]) * 0.5;
                    next[i] = d.min(0.7 * d + 0.3 * adjacent);
                }
                std::mem::swap(&mut offsets, &mut next);
            }
        }
        let mut shifted = Vec::with_capacity(n + 1);
        for (i, &(point, b, _)) in samples.iter().enumerate() {
            let a = samples[(i + n - 1) % n].1;
            let denom = (1. + a.x * b.x + a.y * b.y).max(0.5);
            shifted.push(point + (a + b) * (offsets[i] / denom));
        }
        shifted.push(shifted[0]);
        result.push(LineString(shifted).simplify(0.0001));
    }
    if uniform {
        let mut inset = walls::inset(&original, amount);
        if inset.0.len() == 1 {
            return Ok(inset.0.pop().unwrap());
        }
    } else {
        let mut rings = result.into_iter();
        let adjusted = Polygon::new(rings.next().unwrap(), rings.collect());
        if adjusted.is_valid() && adjusted.difference(p).unsigned_area() <= 1e-7 {
            return Ok(adjusted);
        }
    }
    Ok(p.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{Contains, Point, Rect, polygon};

    #[test]
    fn compensation_preserves_the_tip_of_an_attached_rib() {
        let p = polygon![
            (x:0.,y:0.),(x:8.,y:0.),(x:8.,y:3.85),(x:16.,y:3.85),
            (x:16.,y:4.15),(x:8.,y:4.15),(x:8.,y:8.),(x:0.,y:8.),
        ];
        let result = protect_thin_walls(&p, 0.2, 0.76, &mut 1000).unwrap();
        assert!(result.contains(&Point::new(15.95, 4.)));
        assert!(!result.contains(&Point::new(0.1, 4.)));
        assert!(result.contains(&Point::new(0.25, 4.)));
        assert!(result.difference(&p).unsigned_area() < 1e-7);
        assert!(protect_thin_walls(&p, 0.2, 0.76, &mut 5).is_err());
    }

    #[test]
    fn growth_unions_touching_islands_and_shrinkage_can_close_a_hole() {
        let block = |x: f64| Rect::new((x, 0.), (x + 3., 3.)).to_polygon();
        let original = MultiPolygon(vec![block(0.), block(3.2)]);
        let grown = resize(&original, 0.2, 0.);
        assert_eq!(grown.0.len(), 1);
        assert!((grown.unsigned_area() - 6.6 * 3.4).abs() < 1e-6);
        let frame = block(0.).difference(&Rect::new((1., 1.), (2., 2.)).to_polygon());
        let solid = resize(&frame, 0., -0.6);
        assert!((solid.unsigned_area() - 9.).abs() < 1e-6);
    }
}
