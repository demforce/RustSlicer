//! Bridge a stepped through-hole at the change of diameter. Only the wall
//! planner sees the enlarged cutout. The nominal section stays intact for
//! support, shell projection, travel and the next layer's hole detection.
mod coverage;
mod direction;

use super::{Band, Geometry, Paths, Region, Role, Section, Surface, anchors::Grid};
use crate::{
    dimensions::{bevel_sharp, clean_offset, clean_ring},
    job::bead_pitch,
    surface::Counterbore,
    walls::{WallSettings, inset},
};
use geo::{
    BooleanOps, BoundingRect, Centroid, Contains, Coord, Intersects, IsConvex, LineString,
    MultiPolygon, Polygon,
    algorithm::orient::{Direction, Orient},
};
use rstar::{RTree, RTreeObject, primitives::GeomWithData};

pub(super) struct Transition<'a> {
    pub lower: &'a Section,
    pub surface: Surface,
    pub first: Counterbore,
}

impl Transition<'_> {
    pub(super) fn apply(
        self,
        geometry: &mut Geometry,
        options: WallSettings,
        width: f64,
        height: f64,
    ) {
        let mode = self.surface.external.counterbore;
        if mode == Counterbore::None {
            return;
        }
        geometry.bridge_counterbores(self.lower, self.surface, options, width, height);
        // PrintObject only adds recovered fill to a sacrificial region's
        // slices. Otherwise the pilot remains a hole in the bridge raster.
        if self.first != Counterbore::Sacrificial
            && mode == Counterbore::Sacrificial
            && let Some(plan) = &mut geometry.counterbores
        {
            for span in &mut plan.spans {
                span.area = span.area.intersection(&geometry.material);
                clean_offset(&mut span.area);
            }
        }
    }
}

pub(super) struct Plan {
    pub walls: Region,
    pub spans: Vec<Span>,
}

pub(super) struct Span {
    pub area: Region,
    angle: f64,
}

fn disk(ring: &LineString) -> Polygon {
    let mut ring = ring.clone();
    clean_ring(&mut ring);
    Polygon::new(ring, vec![]).orient(Direction::Default)
}

// A convex roof can be bridged on every chord that misses the small
// hole. In the scan frame, remove the shadow of that hole in one cut.
// As in BridgeDetector, sample coverage at a quarter of the wall pitch,
// starting at the edge of the half-cell-expanded pocket.
fn partial(
    pocket: &Polygon,
    bore: &Polygon,
    seat: &Region,
    angle: f64,
    pitch: f64,
    bead: f64,
) -> Region {
    let (sin, cos) = angle.to_radians().sin_cos();
    let normal = |p: &Coord| p.x * sin - p.y * cos;
    let bounds = |ring: &LineString| {
        ring.0
            .iter()
            .map(normal)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            })
    };
    let cell = pitch * 0.25;
    let origin = bounds(pocket.exterior()).0 - cell * 0.5;
    let (lo, hi) = bounds(bore.exterior());
    // A band is tested on its middle half. Its far probe is 3/4 of
    // a cell beyond its start, the expanded surface covers another
    // half cell. The raster later insets both strips by half a bead.
    let reach = 0.75 + 0.5;
    let left = origin + ((lo - origin) / cell + reach).floor() * cell;
    let right = origin + ((hi - origin) / cell - reach).ceil() * cell;
    let along = seat.0[0].exterior().0.iter().map(|p| p.x * cos + p.y * sin);
    let start = along.clone().fold(f64::INFINITY, f64::min) - pitch;
    let end = along.fold(f64::NEG_INFINITY, f64::max) + pitch;
    let xy = |x: f64, y: f64| (x * cos + y * sin, x * sin - y * cos);
    // Avoid joining across a small pilot or letting a narrow bridge
    // bead place its centerline inside the through-hole.
    let allowance = (0.5 * bead - super::EXPORT_STEP).clamp(0., (hi - lo) * 0.25);
    let a = left.min(lo + allowance);
    let b = right.max(hi - allowance);
    let shadow = Polygon::new(
        LineString::from(vec![xy(start, a), xy(end, a), xy(end, b), xy(start, b)]),
        vec![],
    );
    seat.difference(&shadow)
}

// Index contours once per changing layer. A guard around each pocket
// must encounter just that pocket and its pilot, with no islands, nearby
// holes or exterior edges under either end of a bridge.
struct Boundary<'a> {
    ring: &'a LineString,
    pilot: bool,
}

fn index<'a>(
    lower: &'a Region,
    current: &'a Region,
) -> RTree<GeomWithData<geo::Rect, Boundary<'a>>> {
    let mut bounds = Vec::new();
    for (layer, upper) in [(lower, false), (current, true)] {
        for p in layer {
            for (i, ring) in std::iter::once(p.exterior())
                .chain(p.interiors())
                .enumerate()
            {
                if let Some(rect) = ring.bounding_rect() {
                    bounds.push(GeomWithData::new(
                        rect,
                        Boundary {
                            ring,
                            pilot: upper && i > 0,
                        },
                    ));
                }
            }
        }
    }
    RTree::bulk_load(bounds)
}

// An oblique strip may end in an acute wedge. A mitered offset at
// that point can double back over a neighboring wall. Open only these
// tips, reserving the anchor plus room for a perimeter and its turn.
fn trim_tips(area: &mut Region, anchor: f64, width: f64) {
    for strip in &mut area.0 {
        let mut probe = strip.exterior().clone();
        bevel_sharp(&mut probe);
        if probe.0.len() == strip.exterior().0.len() {
            continue;
        }
        let margin = anchor + 0.75 * width;
        let mut shrunk = inset(&MultiPolygon(vec![strip.clone()]), margin);
        clean_offset(&mut shrunk);
        for p in &mut shrunk.0 {
            p.exterior_mut(bevel_sharp);
        }
        if let [part] = inset(&shrunk, -margin).0.as_slice() {
            *strip = part.clone();
        }
    }
}

impl Geometry {
    pub(crate) fn bridge_counterbores(
        &mut self,
        lower: &Section,
        surface: Surface,
        options: WallSettings,
        nominal: f64,
        height: f64,
    ) {
        let config = surface.external;
        let mode = config.counterbore;
        let previous = lower.outline();
        if self.material == *previous || self.material.iter().all(|p| p.interiors().is_empty()) {
            return;
        }
        let boundaries = index(previous, &self.material);
        let bead = surface.bridge_bead(
            false,
            options.nozzle,
            surface.internal_width.unwrap_or(nominal),
            height,
        );
        let pitch = bead_pitch(options.inner_width.unwrap_or(nominal), height);
        let width = options.outer_width.unwrap_or(nominal);
        let anchor = pitch.min(width);
        let mut spans = Vec::new();
        let mut cuts = Vec::new();
        for ring in previous.iter().flat_map(|p| p.interiors()) {
            let pocket = disk(ring);
            if !pocket.exterior().is_convex() {
                continue;
            }
            let Some(bounds) = pocket.bounding_rect() else {
                continue;
            };
            let mut candidates = boundaries
                .locate_in_envelope_intersecting(&bounds.envelope())
                .map(|b| &b.data)
                .filter(|b| b.pilot && bounds.contains(&b.ring.0[0]) && pocket.contains(b.ring));
            let Some(candidate) = candidates.next() else {
                continue;
            };
            if candidates.next().is_some() {
                continue;
            }
            let bore = disk(candidate.ring);
            let cavity = MultiPolygon(vec![pocket.clone()]);
            if !bore.exterior().is_convex() || !inset(&cavity, 2. * pitch).contains(&bore) {
                continue;
            }
            let guard = inset(&cavity, -anchor - width);
            let [rim] = guard.0.as_slice() else {
                continue;
            };
            if boundaries
                .locate_in_envelope_intersecting(&rim.envelope())
                .any(|b| {
                    let other = b.data.ring;
                    !std::ptr::eq(other, ring)
                        && !std::ptr::eq(other, candidate.ring)
                        && rim.intersects(other)
                })
            {
                continue;
            }
            let seat = inset(&cavity, -anchor);
            if seat.0.len() != 1 {
                continue;
            }
            let relative = surface.bridge.relative && config.angle > 0.;
            let mask_angle = if !relative && config.angle > 0. {
                config.angle.rem_euclid(180.)
            } else {
                match mode {
                    Counterbore::Partial => direction::partial_angle(&cavity, &bore, pitch),
                    Counterbore::Sacrificial => direction::minor_axis(&pocket),
                    Counterbore::None => return,
                }
            };
            let mut bands = if mode == Counterbore::Sacrificial {
                vec![Span {
                    area: seat,
                    angle: mask_angle,
                }]
            } else if (relative || config.angle == 0.)
                && let Some(parts) =
                    coverage::strips(&cavity, &bore, &seat, mask_angle, pitch, bead.spacing)
            {
                Vec::from(parts)
            } else {
                vec![Span {
                    area: partial(&pocket, &bore, &seat, mask_angle, pitch, bead.spacing),
                    angle: mask_angle,
                }]
            };
            let mut area = MultiPolygon(vec![]);
            for band in &mut bands {
                clean_offset(&mut band.area);
                if mode == Counterbore::Partial {
                    trim_tips(&mut band.area, anchor, width);
                    clean_offset(&mut band.area);
                }
                area.0.extend(band.area.0.iter().cloned());
                if relative {
                    band.angle = (band.angle + config.angle).rem_euclid(180.);
                    // Free ends can face the opening after rotation. Keep
                    // the nominal wall cut and clip only the bridge rows.
                    if mode == Counterbore::Partial {
                        band.area = band.area.difference(&bore);
                        clean_offset(&mut band.area);
                    }
                }
            }
            // Do not suppress the original wall if a band cannot carry
            // even one line of the configured bridge width.
            if bands.iter().any(|s| {
                s.area.0.is_empty() || inset(&s.area, 0.5 * bead.spacing).0.len() != s.area.0.len()
            }) {
                continue;
            }
            cuts.extend(cavity.union(&area));
            spans.extend(bands);
        }
        if !cuts.is_empty() {
            let mut walls = self.material.difference(&MultiPolygon(cuts));
            clean_offset(&mut walls);
            self.counterbores = Some(Plan { walls, spans });
        }
    }
}

impl Paths {
    pub(super) fn counterbore_rows(&mut self, layer: &Band) -> Result<(), String> {
        let s = &layer.section;
        let bead = self.surface.bridge_bead(
            false,
            s.options.nozzle,
            self.surface.internal_width.unwrap_or(self.nominal),
            layer.thickness,
        );
        let spacing = bead.spacing * 100. / self.surface.external.density;
        let center = self.frames.center();
        let old = self.nominal;
        self.nominal = bead.width;
        for span in &s.spans {
            let (sin, cos) = span.angle.to_radians().sin_cos();
            let shift = if self.surface.external.density == 100. {
                spacing * 0.5
            } else {
                0.
            };
            let origin = [center[0] - sin * shift, center[1] + cos * shift];
            let grid = Grid::model(origin, span.angle, spacing, bead.spacing);
            for part in &span.area {
                let start = self.moves.len();
                self.face_rows(part, &grid, Role::Bridge, true)?;
                // At low density a model-aligned grid can miss an entire
                // strip. Center a single stroke inside its feasible inset.
                if self.moves.len() == start {
                    let inner = inset(&MultiPolygon(vec![part.clone()]), 0.5 * bead.spacing);
                    if let Some(p) = inner.centroid() {
                        let local = Grid::model(p.0.into(), span.angle, spacing, bead.spacing);
                        self.face_rows(part, &local, Role::Bridge, true)?;
                    }
                    if self.moves.len() == start {
                        return Err("Impossibile creare un ponte sulla lamatura.".into());
                    }
                }
            }
            if self.surface.external.second {
                self.second
                    .push((Role::Bridge, span.area.clone(), span.angle));
            }
        }
        self.nominal = old;
        Ok(())
    }
}
