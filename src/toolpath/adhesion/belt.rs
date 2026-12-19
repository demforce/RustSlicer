//! Inclined belt adhesion. Use true surface distances for the brim mask,
//! then cut it into horizontal strokes at the same Z grid as the object.
use super::{Band, Brim, LIMIT, Motion, Paths, PrintLayer, Region, Role, bead_pitch, supports};
use crate::{belt::Floor, slice::MAX_LAYERS};
use geo::{
    BooleanOps, BoundingRect, Buffer, Coord, CoordsIter, LineString, MapCoords, MultiLineString,
    Polygon, Rect, Translate,
    algorithm::{
        bool_ops::unary_union,
        orient::{Direction, Orient},
    },
};
use std::collections::VecDeque;

fn scale(region: &Region, axis: usize, factor: f64) -> Region {
    region.map_coords(|mut c| {
        if axis == 0 {
            c.x = (c.x * factor * 1e6).round() / 1e6
        } else {
            c.y = (c.y * factor * 1e6).round() / 1e6
        }
        c
    })
}

// Minkowski sum with a segment. Sweeping the edges as well as translating
// the polygon preserves the apron even when its length exceeds the island.
fn sweep(region: &Region, [x, y]: [f64; 2]) -> Region {
    if x == 0. && y == 0. {
        return region.clone();
    }
    let delta = Coord { x, y };
    let mut pieces = region.0.clone();
    pieces.extend(region.translate(x, y).0);
    for p in region {
        for line in p.exterior().lines() {
            let (a, b) = (line.start, line.end);
            if (b.x - a.x) * y == (b.y - a.y) * x {
                continue;
            }
            pieces.push(
                Polygon::new(LineString(vec![a, b, b + delta, a + delta, a]), vec![])
                    .orient(Direction::Default),
            );
        }
    }
    unary_union(&pieces)
}

fn offset(region: &Region, d: f64) -> Region {
    if d == 0. {
        region.clone()
    } else {
        region.buffer(d)
    }
}

fn mask(contact: &Region, floor: Floor, motion: &Motion, pitch: f64) -> Region {
    let a = motion.adhesion;
    let belt = motion.belt;
    let width = (a.width / (2. * pitch)).floor() * (2. * pitch);
    let mut ring = Region::empty();
    if a.brim != Brim::Inner {
        let contours = contact
            .iter()
            .map(|p| Polygon::new(p.exterior().clone(), vec![]))
            .collect::<Vec<_>>();
        let mut envelope = offset(&unary_union(&contours), a.gap);
        if width > 0. {
            envelope = envelope.buffer(width).buffer(-width);
        }
        let mut base = sweep(
            &envelope,
            floor.point(-floor.shear.signum() * belt.leading_brim, 0.),
        );
        if belt.extra_brim > 0. {
            let [x, y] = floor.point(0., belt.extra_brim);
            base = sweep(&base.translate(-x, -y), [2. * x, 2. * y]);
        }
        ring = offset(&base, width).difference(&envelope);
    }
    if width > 0. && matches!(a.brim, Brim::Inner | Brim::Both) {
        for hole in contact.iter().flat_map(|p| p.interiors()) {
            let inside = Polygon::new(hole.clone(), vec![]).orient(Direction::Default);
            let strip = inside
                .buffer(-a.gap)
                .difference(&inside.buffer(-a.gap - width));
            ring = ring.union(&strip);
        }
    }
    ring
}

pub(crate) struct Plan {
    floor: Floor,
    region: Region,
    bounds: Rect,
    inset: f64,
    pitch: f64,
    anchor: f64,
    work: usize,
}
impl Plan {
    pub fn build(
        bands: &VecDeque<Band>,
        leading: &[(f64, f64, Region)],
        floor: Floor,
        motion: &Motion,
        first_width: f64,
        outer: f64,
    ) -> Result<Option<Self>, String> {
        let mut patches = vec![];
        let mut first = None;
        let mut budget = 2_000_000usize;
        let visible = bands
            .iter()
            .map(|b| (b.top, b.thickness, b.section.outline()));
        for (z, h, model) in leading.iter().map(|(z, h, m)| (*z, *h, m)).chain(visible) {
            let contact = floor.clip(model, z - h, z);
            if !contact.0.is_empty() {
                budget = budget.checked_sub(contact.coords_count()).ok_or(LIMIT)?;
                first.get_or_insert(z);
                patches.extend(contact.0);
            }
        }
        let Some(first) = first else { return Ok(None) };
        let contact = unary_union(&patches);
        let Some(bounds) = contact.bounding_rect() else {
            return Ok(None);
        };
        let anchor = floor.along(if floor.shear > 0. {
            bounds.min()
        } else {
            bounds.max()
        });
        let stretch = floor.shear.hypot(1.);
        let pitch = bead_pitch(first_width, bands[0].thickness);
        let flat = mask(&scale(&contact, floor.axis, stretch), floor, motion, pitch);
        let mut region = scale(&flat, floor.axis, 1. / stretch);
        if motion.adhesion.brim == Brim::Leading {
            region = floor.clip(&region, f64::NEG_INFINITY, first);
        }
        let Some(bounds) = region.bounding_rect() else {
            return Ok(None);
        };
        Ok(Some(Self {
            floor,
            region,
            bounds,
            inset: outer / 2. - motion.dimensions.contour,
            pitch: (pitch / stretch * 1e6).floor().max(1.) / 1e6,
            anchor,
            work: 30_000_000,
        }))
    }

    /// The apron can precede all slices. Keep only nonempty strips, ordered
    /// from downhill to uphill. Their Z is rebased with the model afterwards.
    pub fn prologue(
        &mut self,
        paths: &mut Paths,
        bands: &VecDeque<Band>,
    ) -> Result<Vec<PrintLayer>, String> {
        let mut out = vec![];
        let h = bands[0].thickness;
        let top = bands[0].top;
        let u = self.floor.along(if self.floor.shear > 0. {
            self.bounds.min()
        } else {
            self.bounds.max()
        });
        let count = ((top - self.floor.z(u)) / h + 1.).ceil().max(0.) as usize;
        if count > MAX_LAYERS {
            return Err("Brim sul nastro troppo lungo.".into());
        }
        for i in (1..=count).rev() {
            let z = top - i as f64 * h;
            self.emit(paths, z, h, None, None)?;
            if !paths.moves.is_empty() {
                out.push(PrintLayer::from_paths(z, h, paths)?);
            }
        }
        if out.len() + bands.len() > MAX_LAYERS {
            return Err("Troppi strati compreso il brim sul nastro.".into());
        }
        Ok(out)
    }

    pub fn layer(
        &mut self,
        paths: &mut Paths,
        band: &Band,
        support: Option<&supports::Layer>,
    ) -> Result<(), String> {
        self.emit(
            paths,
            band.top,
            band.thickness,
            Some(band.section.outline()),
            support.map(|s| &s.footprint),
        )
    }

    fn emit(
        &mut self,
        paths: &mut Paths,
        z: f64,
        h: f64,
        model: Option<&Region>,
        support: Option<&Region>,
    ) -> Result<(), String> {
        let f = self.floor;
        let stretch = f.shear.hypot(1.);
        let width = h / f.shear.abs() * stretch;
        let clearance = (h / 2. + self.inset * f.shear.abs()).max(h * 0.1);
        let pitch = self.pitch * stretch;
        let mut strokes = vec![];
        if width <= 1.5 * pitch + 1e-4 {
            strokes.push((f.cutoff(z - clearance), clearance, width));
        } else {
            // Half-open integer lattice shared by every layer and island.
            let (a, b) = (f.cutoff(z - h), f.cutoff(z));
            let scaled = |v: f64| (v * 1e6).round() as i64;
            let (lo, hi) = (scaled(a.min(b)), scaled(a.max(b)));
            let step = scaled(self.pitch);
            let anchor = scaled(self.anchor);
            let mut u = anchor + (lo - anchor).div_euclid(step) * step;
            if u < lo {
                u += step;
            }
            let mut previous = None;
            while u < hi {
                let pos = u as f64 / 1e6;
                let gap = (z - f.z(pos)).min(h).max(clearance);
                let at = f.cutoff(z - gap);
                if previous.is_none_or(|p: f64| (p - at).abs() >= self.pitch / 2.) {
                    strokes.push((at, gap, pitch));
                    previous = Some(at);
                }
                u += step;
            }
        }
        let min = self.bounds.min();
        let max = self.bounds.max();
        let (lo, hi) = if f.axis == 0 {
            (min.y, max.y)
        } else {
            (min.x, max.x)
        };
        let saved = paths.nominal;
        for (u, gap, spacing) in strokes {
            let u = (u * 1e6).round() / 1e6;
            if u < f.along(min) || u > f.along(max) {
                continue;
            }
            let line = LineString::from(vec![f.point(u, lo - 1.), f.point(u, hi + 1.)]);
            let mut pieces = MultiLineString(vec![line]);
            for (area, invert) in [(Some(&self.region), false), (model, true), (support, true)] {
                if let Some(area) = area
                    && !area.0.is_empty()
                {
                    self.work = self.work.checked_sub(area.coords_count()).ok_or(LIMIT)?;
                    pieces = area.clip(&pieces, invert);
                }
            }
            // Cross-section = surface pitch × nozzle clearance. Reuse the
            // variable-height bead path for preview, consumption and export.
            paths.nominal = spacing - bead_pitch(0., gap);
            for stroke in pieces {
                let (Some(a), Some(b)) = (stroke.0.first(), stroke.0.last()) else {
                    continue;
                };
                let (a, b) = if (*a - *b).x.abs() + (*a - *b).y.abs() < 1e-5 {
                    continue;
                } else if super::length(paths.last, (*a).into())
                    <= super::length(paths.last, (*b).into())
                {
                    (a, b)
                } else {
                    (b, a)
                };
                paths.push((*a).into(), Role::Travel)?;
                paths.push((*b).into(), Role::Brim)?;
                paths.moves.last_mut().unwrap().extra_height = (gap - h) as f32;
            }
        }
        paths.nominal = saved;
        Ok(())
    }
}
