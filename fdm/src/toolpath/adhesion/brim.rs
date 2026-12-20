mod concentric;

use super::{Adhesion, Brim, LIMIT, Motion, Region, Settings, perimeter};
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, Centroid, Contains, LineString, MultiPolygon, Polygon,
    Simplify, Validation, Winding,
    algorithm::{
        bool_ops::unary_union,
        orient::{Direction, Orient},
    },
};

// Approximate a single volume group with neutral adhesion and Orca's
// fallback thermal length. Integrate the second moments about the centroid
// so translating a part has no effect on automatic brim selection.
fn automatic(p: &Polygon, height: f64, speed: f64) -> f64 {
    let Some(c) = p.centroid() else { return 0. };
    let mut xx = 0.;
    let mut yy = 0.;
    for ring in std::iter::once(p.exterior()).chain(p.interiors()) {
        for l in ring.lines() {
            let a = l.start - c.0;
            let b = l.end - c.0;
            let f = (a.x * b.y - b.x * a.y) / 12.;
            xx += f * (a.y * a.y + a.y * b.y + b.y * b.y);
            yy += f * (a.x * a.x + a.x * b.x + b.x * b.x);
        }
    }
    let b = p.bounding_rect().unwrap();
    let diagonal = b.width().hypot(b.height());
    let bending =
        height.powi(2) * speed / 1920. * (b.height() / xx.abs()).max(b.width() / yy.abs());
    let thermal = diagonal * 8. / 200. * height.min(30.) / 30.;
    let mut width = bending.max(thermal).min(18.).min(1.5 * diagonal);
    if width < 5. && width < 1.5 * diagonal {
        width = if height > 10. && p.unsigned_area() < 1.1 * perimeter(p.exterior()) {
            5.
        } else {
            0.
        };
    }
    width.min(b.width().max(b.height()))
}

fn ears(ring: &LineString, a: Adhesion, radius: f64, inner: bool) -> Region {
    if radius <= 0. {
        return MultiPolygon::empty();
    }
    let simple = ring.simplify(a.ears_length);
    let points = if simple.0.len() >= 5 {
        &simple.0
    } else {
        &ring.0
    };
    let n = points.len() - 1;
    let mut discs = vec![];
    for i in 0..n {
        let p = points[i];
        let u = p - points[(i + n - 1) % n];
        let v = points[(i + 1) % n] - p;
        let turn = (u.x * v.y - u.y * v.x)
            .atan2(u.x * v.x + u.y * v.y)
            .to_degrees();
        // Both outer boundaries and holes are oriented with material on
        // the left. The inside of a hole gets ears at re-entrant corners.
        if turn > 0. && 180. - turn <= a.ears_angle {
            let disc = geo::Point(p).buffer(radius);
            discs.extend(disc.0);
        }
    }
    if inner && a.outer_only || discs.is_empty() {
        MultiPolygon::empty()
    } else {
        unary_union(&discs)
    }
}

pub(super) struct Mask {
    pub region: Region,
    intact: Option<Band>,
}

struct Band {
    outline: LineString,
    pairs: usize,
    gap: f64,
}

impl Mask {
    pub fn claim(&mut self, claimed: &mut Region) {
        self.intact = None;
        self.region = self.region.difference(&*claimed);
        *claimed = claimed.union(&self.region);
    }
}

pub(super) fn area(
    model: &Region,
    discs: &[super::painted::Disc],
    support: Option<&Region>,
    s: Settings,
    motion: &Motion,
    height: f64,
    pitch: f64,
) -> Mask {
    let a = motion.adhesion;
    let speed = motion
        .speed
        .iter()
        .copied()
        .fold(motion.support.speed, f64::max);
    let mut candidates = super::painted::patches(discs, model, a, pitch);
    let mut intact = None;
    if a.brim != Brim::Painted {
        for p in &model.orient(Direction::Default) {
            let requested = if a.brim == Brim::Auto {
                automatic(p, height, speed)
            } else {
                a.width
            };
            let pairs = (requested / (2. * pitch) + 1e-8).floor() as usize;
            let width = pairs as f64 * (2. * pitch);
            if pairs == 0 {
                continue;
            }
            let radius = width - a.gap - pitch;
            if a.brim != Brim::Inner {
                let solid = Polygon::new(p.exterior().clone(), vec![]);
                let inner = solid.buffer(a.gap);
                let outer = if a.brim == Brim::Ears {
                    let mut patches = vec![];
                    for polygon in &inner.orient(Direction::Default) {
                        patches.extend(ears(polygon.exterior(), a, radius, false).0);
                    }
                    MultiPolygon(patches)
                } else {
                    solid.buffer(width + a.gap)
                };
                if model.0.len() == 1
                    && p.interiors().is_empty()
                    && support.is_none()
                    && p.exterior().0.len() <= 128
                    && matches!(a.brim, Brim::Auto | Brim::Outer | Brim::Both)
                {
                    intact = Some(Band {
                        outline: p.exterior().clone(),
                        pairs,
                        gap: a.gap,
                    });
                }
                candidates.extend(outer.difference(&inner).0);
            }
            if matches!(a.brim, Brim::Both | Brim::Inner | Brim::Ears) {
                for ring in p.interiors() {
                    let hole = Polygon::new(ring.clone(), vec![]);
                    let inside = hole.buffer(-a.gap);
                    let band = if a.brim == Brim::Ears {
                        inside.intersection(&ears(ring, a, radius, true))
                    } else {
                        inside.difference(&hole.buffer(-width - a.gap))
                    };
                    candidates.extend(band.0);
                }
            }
        }
    }
    if candidates.is_empty() {
        return Mask {
            region: MultiPolygon::empty(),
            intact: None,
        };
    }
    // The first loop runs half a pitch from the edge of the brim mask.
    let width = motion.first_width.unwrap_or(s.width);
    let clearance = 0.5 * (width - pitch).max(0.) + 0.001;
    let bed = motion.bed.printable(s.volume, clearance);
    let mask = motion.bed.mask(0., motion.first_height.unwrap_or(s.height));
    let clipped = motion.bed.clip(&bed, mask, clearance);
    let mut area = unary_union(&candidates)
        .intersection(clipped.as_ref())
        .difference(&model.buffer(a.gap));
    if let Some(base) = support {
        area = area.difference(base);
    }
    // A bounding box containing every round join must fit without
    // crossing a bed exclusion. Otherwise plan from the clipped mask.
    let intact = intact.filter(|band| {
        let bounds = band.outline.bounding_rect().unwrap();
        let delta = 2. * band.pairs as f64 * pitch + band.gap;
        let pad = geo::Coord { x: delta, y: delta };
        clipped.contains(&geo::Rect::new(bounds.min() - pad, bounds.max() + pad).to_polygon())
    });
    Mask {
        region: area,
        intact,
    }
}

pub(super) fn loops(mask: Mask, pitch: f64, mut budget: usize) -> Result<Vec<LineString>, String> {
    if let Some(band) = mask.intact
        && let Some(loops) = concentric::loops(band, pitch, budget)
    {
        return Ok(loops);
    }
    let mut area = mask.region;
    let mut loops = vec![];
    area = area.buffer(-pitch * 0.5);
    while !area.0.is_empty() {
        for p in &area {
            for ring in std::iter::once(p.exterior()).chain(p.interiors()) {
                budget = budget.checked_sub(ring.0.len()).ok_or(LIMIT)?;
                // ClipperUtils::traverse_pt_outside_in reverses holes
                // for printing, leaving the mask winding intact.
                let mut path = ring.simplify(0.0125);
                path.make_ccw_winding();
                loops.push(path);
            }
        }
        // Opening removes slivers too narrow to carry the next pair of
        // lines. Each pass visits both boundaries of the remaining band.
        // Repeated round joins multiply nearly collinear points, notably
        // on wide brims printed with a 0.2 mm nozzle. Bound the error
        // accumulated across a band well below the output simplification.
        if area.iter().any(|p| {
            std::iter::once(p.exterior())
                .chain(p.interiors())
                .any(|r| r.0.len() > 512)
        }) {
            let reduced = area.simplify(0.00005);
            if reduced.is_valid() {
                area = reduced;
            }
        }
        area = area.buffer(-pitch * 1.3).buffer(pitch * 0.3);
    }
    loops.sort_by_cached_key(|ring| std::cmp::Reverse((perimeter(ring) * 1e6) as u64));
    Ok(loops)
}
