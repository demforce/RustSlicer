//! Adapt solid beads and raster clipping to filleted bores.
//! Work in each corner's local frame, including on rotated parts.
use super::{Band, Track, walls};
use crate::job::bead_pitch;
use geo::{BoundingRect, Coord, IsConvex, Polygon};
use rstar::{RTree, primitives::GeomWithData};
use std::cell::OnceCell;
use std::f64::consts::{FRAC_PI_4, SQRT_2};
use walls::frame::{Corner, TOL, axes, norm, rectangle};

// A uniform rectangular frame has two trimmed parabolas at each
// inside corner. The focus is the corrected bore corner, the directrix
// the opposite exterior side. Sample before simplifying the printed wall.
#[derive(Clone, Copy)]
struct Frame {
    span: f64,
    transition: f64,
}

impl Frame {
    fn new(layer: &Band, wall: &Bore) -> Option<Self> {
        let s = &layer.section;
        // An island inside the opening can share its center. Locate the
        // parent from a point on the actual wall, inside the material.
        let index = s.layout.as_ref().map_or(0, |layout| {
            layout.island(&s.material, wall.outline.0[0].into())
        });
        let poly = s.material.0.get(index)?;
        let [hole] = poly.interiors() else {
            return None;
        };
        if s.walls.len() != 1 || s.reduced || walls::box_bounds(hole).is_none() {
            return None;
        }
        let (_, span) = rectangle(poly)?;
        Some(Self {
            span,
            transition: (s.options.wall_transition_angle.to_radians() * 0.5).atan(),
        })
    }

    fn sample(self, rect: geo::Rect, radius: f64, clearance: f64) -> Option<geo::LineString> {
        // At the bisector, the projected length is d * (sqrt(2) - 1).
        // A projected step x corresponds to polar angle 2 atan(x / d).
        // The offset between the focus and the bore is the same at
        // both sides of the strip. The half pitch exceeds the wall
        // radius by half this correction.
        let correction = 2. * (clearance - radius);
        let d = self.span - 2. * correction;
        let half = SQRT_2 - 1.;
        let n = (d * half / 0.8).round().max(1.) as usize;
        if d <= 0. || n > 128 {
            return None;
        }
        let mut points = Vec::with_capacity(8 * n + 8);
        let reach = radius + clearance;
        for (u, v) in [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)] {
            let center = Coord {
                x: if u > 0. {
                    rect.max().x - radius
                } else {
                    rect.min().x + radius
                },
                y: if v > 0. {
                    rect.max().y - radius
                } else {
                    rect.min().y + radius
                },
            };
            let start = points.len();
            // The directed Voronoi walk retains the end marking. A
            // start marking is emitted only before an interior sample.
            for (horizontal, end) in [(true, v > 0.), (false, u == v)] {
                let from = points.len();
                let mut add = |t: f64| {
                    let (sin, cos) = (2. * t.atan()).sin_cos();
                    let (x, y) = if horizontal { (cos, sin) } else { (sin, cos) };
                    points.push(
                        center
                            + Coord {
                                x: u * x * reach,
                                y: v * y * reach,
                            },
                    );
                };
                let step = half / n as f64;
                let mark = self.transition;
                for i in 0..n {
                    let t = step * i as f64;
                    add(t);
                    if (end || i > 0) && mark > t + TOL && mark < t + step - TOL {
                        add(mark);
                    }
                }
                if !horizontal {
                    points[from..].reverse();
                } else {
                    add(half);
                }
            }
            merge_marks(&mut points, start);
            if u != v {
                points[start..].reverse();
            }
        }
        points.push(points[0]);
        Some(geo::LineString::new(points))
    }
}

// A transition near an existing sample creates a very short chord.
// Intersect the two neighboring chords to preserve both slopes. With
// two nearly coincident marks keep the bisector itself. Elsewhere,
// merge very close interior samples at their midpoint. Require a
// tenfold difference from both neighbors to protect regular samples.
fn merge_marks(points: &mut Vec<Coord>, start: usize) {
    let n = points.len() - start;
    let mid = start + n / 2;
    if n == 5
        && norm(points[mid - 1] - points[mid]).max(norm(points[mid + 1] - points[mid])) < 0.005
    {
        points.remove(mid + 1);
        points.remove(mid - 1);
        return;
    }
    let cross = |s: Coord, t: Coord| s.x * t.y - s.y * t.x;
    for i in (start + 1..points.len() - 2).rev() {
        let a = points[i - 1];
        let b = points[i + 2];
        let p = points[i] - a;
        let q = points[i + 1] - b;
        let limit = (0.1 * norm(p).min(norm(q))).min(0.02);
        let short = norm(points[i] - points[i + 1]);
        if short < limit {
            if n > 5 && short < 0.005 {
                points[i] = (points[i] + points[i + 1]) * 0.5;
                points.remove(i + 1);
                continue;
            }
            let det = cross(p, q);
            if det.abs() > TOL * TOL {
                let t = cross(b - a, q) / det;
                points[i] = a + p * t;
                points.remove(i + 1);
            }
        }
    }
}

// Only a square-cornered mask with all four sides at the expected
// distance from a rounded Arachne perimeter can inherit its turns.
// In particular, keep the geometry of holes reserved for solid fills.
struct Bore {
    outline: geo::LineString,
    bounds: geo::Rect,
    clearance: f64,
}

impl Bore {
    fn index(layer: &Band) -> RTree<GeomWithData<geo::Point, Self>> {
        let section = &layer.section;
        let walls = section.walls.last().into_iter().flatten();
        let centers = walls
            .filter_map(|track| {
                if track.points.len() <= 5
                    || !track.is_hole()
                    || track.widths.iter().any(|w| *w != track.widths[0])
                {
                    return None;
                }
                let wall_pitch = bead_pitch(track.widths[0], layer.thickness);
                let clearance = 0.5 * wall_pitch;
                let mut outline = geo::LineString::from(track.points.clone());
                if let Some((i, p)) = section.nominal_tangent {
                    outline.0[i] = p.into();
                    if i == 0 {
                        *outline.0.last_mut().unwrap() = p.into();
                    }
                }
                let bounds = outline.bounding_rect()?;
                Some(GeomWithData::new(
                    bounds.center().into(),
                    Self {
                        outline,
                        bounds,
                        clearance,
                    },
                ))
            })
            .collect();
        RTree::bulk_load(centers)
    }

    // For a single wall, the Arachne inner contour continues the
    // corner radii by half a pitch before the fill offset. Offsetting
    // each chord directly would shift the tangencies down the side.
    fn core(&self, frame: Option<Frame>) -> Option<geo::LineString> {
        let rect = self.bounds;
        let corners = axes(&rect.to_polygon().exterior().0);
        let radius = fitted_radius(self, &corners, 0.)?;
        if let Some(frame) = frame
            && let Some(outline) = frame.sample(rect, radius, self.clearance)
        {
            return Some(outline);
        }
        let mut core = self.outline.clone();
        for p in &mut core.0 {
            let center = Coord {
                x: p.x.clamp(rect.min().x + radius, rect.max().x - radius),
                y: p.y.clamp(rect.min().y + radius, rect.max().y - radius),
            };
            *p = *p + (*p - center) * (self.clearance / radius);
        }
        Some(core)
    }

    fn fit(
        &self,
        ring: &mut geo::LineString,
        rect: geo::Rect,
        inset: f64,
        radial: bool,
        frame: Option<Frame>,
    ) -> bool {
        let clearance = self.clearance + inset;
        let lo = self.bounds.min() - rect.min();
        let hi = rect.max() - self.bounds.max();
        if clearance <= 0.
            || [lo.x, lo.y, hi.x, hi.y]
                .iter()
                .any(|x| (x - clearance).abs() > 1e-5)
            || !self.outline.is_convex()
        {
            return false;
        }
        let (outline, offset) = if radial && let Some(core) = self.core(frame) {
            (core, inset)
        } else {
            (self.outline.clone(), clearance)
        };
        let wall = Polygon::new(outline, vec![]);
        let mut expanded = walls::inset(&geo::MultiPolygon(vec![wall]), -offset);
        crate::dimensions::clean_offset(&mut expanded);
        if let [poly] = expanded.0.as_slice()
            && poly.exterior().0.iter().all(|c| {
                c.x >= rect.min().x - 1e-5
                    && c.x <= rect.max().x + 1e-5
                    && c.y >= rect.min().y - 1e-5
                    && c.y <= rect.max().y + 1e-5
            })
        {
            *ring = poly.exterior().clone();
            ring.0.reverse();
            return true;
        }
        false
    }
}

pub(super) struct Bores<'a> {
    layer: &'a Band,
    sparse: bool,
    index: OnceCell<RTree<GeomWithData<geo::Point, Bore>>>,
}
impl<'a> Bores<'a> {
    pub(super) fn new(layer: &'a Band) -> Self {
        Self {
            layer,
            sparse: false,
            index: OnceCell::new(),
        }
    }

    pub(super) fn sparse(layer: &'a Band) -> Self {
        Self {
            sparse: true,
            ..Self::new(layer)
        }
    }

    fn nearest(&self, center: Coord) -> Option<&Bore> {
        self.index
            .get_or_init(|| Bore::index(self.layer))
            .nearest_neighbor(&center.into())
            .map(|entry| &entry.data)
    }

    pub(super) fn fit(&self, poly: &mut Polygon, overlap: f64, inset: f64) -> bool {
        let radial = self.layer.section.walls.len() == 1;
        let inset = inset - self.layer.section.overlap_pitch * overlap / 100.;
        let mut changed = false;
        poly.interiors_mut(|rings| {
            for ring in rings {
                if let Some(rect) = walls::box_bounds(ring)
                    && let Some(wall) = self.nearest(rect.center())
                {
                    let frame = if self.sparse && radial {
                        Frame::new(self.layer, wall)
                    } else {
                        None
                    };
                    changed |= wall.fit(ring, rect, inset, radial, frame);
                }
            }
        });
        changed
    }
}

// The segment Voronoi sweep visits sites in X order. A long rectangle
// can have interleaved X coordinates even when Y does not interleave.
pub(super) fn frame_overlap(poly: &Polygon) -> Option<bool> {
    rectangle(poly)?;
    interleaved(poly)
}

fn interleaved(poly: &Polygon) -> Option<bool> {
    let hole = poly.interiors()[0].bounding_rect()?;
    let inside = poly.exterior().0[..4]
        .iter()
        .filter(|p| p.x > hole.min().x + TOL && p.x < hole.max().x - TOL)
        .count();
    Some(inside == 2)
}

// The last branch of a segment sweep can leave one transition sample
// between a long straight side and the first parabolic chord. Simplify
// the short chord by intersecting its extension with the straight side.
// Return the nominal tangent for the independent infill offset.
pub(super) fn refine_tangent(
    material: &super::Region,
    walls: &mut [Vec<Track>],
    opts: walls::WallSettings,
    width: f64,
    correction: f64,
) -> Option<(usize, super::Point2)> {
    if opts.generator != walls::Generator::Arachne {
        return None;
    }
    let ([poly], [tracks]) = (&material.0[..], walls) else {
        return None;
    };
    if tracks.len() != 2 {
        return None;
    }
    let (corners, span) = rectangle(poly)?;
    if !interleaved(poly)? {
        return None;
    }
    let track = tracks.iter_mut().find(|t| t.is_hole())?;
    if track.widths.len() != 12 || track.widths.iter().any(|w| (*w - width).abs() > TOL) {
        return None;
    }
    let radius = 0.5 * width - correction;
    let depth = span - 2. * correction;
    if radius < TOL || depth < TOL {
        return None;
    }
    let steps = (depth * (SQRT_2 - 1.) / 0.8).round().max(1.);
    let first = 2. * ((SQRT_2 - 1.) / steps).atan();
    let mark = 2.
        * (opts.wall_transition_angle.to_radians() * 0.5)
            .atan()
            .atan();
    if mark >= first || 2. * radius * (mark * 0.5).sin() >= opts.wall_maximum_resolution {
        return None;
    }
    let shift = radius * (mark.sin() - (1. - mark.cos()) / ((mark + first) * 0.5).tan());
    if shift <= 0. || shift.hypot(radius) - radius > opts.wall_maximum_deviation {
        return None;
    }
    let corner = corners
        .iter()
        .max_by(|a, b| a.origin.x.total_cmp(&b.origin.x))?;
    let edge = span - 0.5 * width;
    let tangent = corner.at(edge, edge + radius);
    let i = track.points[..12]
        .iter()
        .position(|&p| norm(Coord::from(p) - tangent) < TOL)?;
    let old = track.points[i];
    track.points[i] = corner.at(edge, edge + radius - shift).into();
    if i == 0 {
        track.points[12] = track.points[0];
    }
    Some((i, old))
}

// Recover the common radius from the tangencies of the actual innermost
// wall. The width and the first perimeter's precise inset can both vary.
fn radius(bores: &Bores, corners: &[Corner; 4], span: f64) -> Option<f64> {
    let wall = bores.nearest((corners[0].origin + corners[2].origin) * 0.5)?;
    fitted_radius(wall, corners, span + wall.clearance).map(|r| r + wall.clearance)
}

fn fitted_radius(wall: &Bore, corners: &[Corner; 4], edge: f64) -> Option<f64> {
    let points = || wall.outline.0.iter().copied();
    let c = &corners[0];
    let reach = points()
        .filter_map(|p| {
            let d = p - c.origin;
            ((d.x * c.u.x + d.y * c.u.y - edge).abs() < TOL).then_some(d.x * c.v.x + d.y * c.v.y)
        })
        .reduce(f64::min)?;
    if reach <= edge + TOL {
        return None;
    }
    for (i, c) in corners.iter().enumerate() {
        if norm(c.origin - corners[(i + 1) % 4].origin) <= 2. * reach + TOL
            || !points().any(|p| norm(p - c.at(edge, reach)) < TOL)
            || !points().any(|p| norm(p - c.at(reach, edge)) < TOL)
        {
            return None;
        }
    }
    // Reject chamfers or clipped turns with the same four side offsets.
    let far = corners[2].origin;
    for p in points() {
        let distance = |axis| (reach - dot(p - c.origin, axis).min(dot(far - p, axis))).max(0.);
        if (distance(c.u).hypot(distance(c.v)) - (reach - edge)).abs() > TOL {
            return None;
        }
    }
    Some(reach - edge)
}

pub(super) fn split(
    bores: &Bores,
    poly: &Polygon,
    width: f64,
    pitch: f64,
    height: f64,
) -> Option<Vec<Track>> {
    let opts = bores.layer.section.options;
    if opts.generator != walls::Generator::Arachne || poly.interiors().len() != 1 {
        return None;
    }
    let (corners, span) = rectangle(poly)?;
    // Orca's concentric solid infill uses a separate 85% minimum bead.
    let threshold = pitch * (1. + (2. * 0.85 * opts.nozzle / width - 1.).clamp(0.01, 0.99));
    let third = 2. * pitch + threshold * 0.5;
    let single = span < threshold;
    let triple = span >= third;
    let fourth = 2. * pitch + threshold;
    if span < 0.5 * pitch || span >= fourth {
        return None;
    }
    let radius = radius(bores, &corners, span)?;
    let reach = radius + span;
    // The disk touching both outside faces and the inner arc has radius r
    // such that sqrt(2) * (reach - r) = radius + r. Its diameter must fit
    // a pair at the peak, with up to two short middle beads.
    let r = (SQRT_2 * reach - radius) / (1. + SQRT_2);
    let correction = width - pitch;
    let middle = 2. * r >= third;
    let flat = if triple {
        width
    } else if single {
        span + correction
    } else {
        span * 0.5 + correction
    };
    let paired_core = 2. * r >= fourth;
    if triple && paired_core {
        return None;
    }
    let peak = if middle { width } else { r + correction };
    if 2. * r < threshold || 2. * r >= 2. * pitch + third || flat.min(peak) < height {
        return None;
    }
    let outer = (peak - correction) * 0.5;
    // Sample the taper symmetrically. Split the end intervals between
    // adjacent constant-width runs, so a tiny excess over one width step
    // doesn't force two short, under-extruded segments at the junction.
    let delta = (flat - peak) * 0.5;
    let shift = delta.clamp(-0.025, 0.025);
    let taper = flat - shift;

    let shape = Beads {
        span,
        radius,
        reach,
        r,
        flat,
        peak,
        taper,
        outer,
    };
    let mut tracks = Vec::with_capacity(8);
    if single {
        shape.forks(&corners, threshold, &mut tracks);
    } else {
        shape.pair(&corners, pitch, paired_core, triple, &mut tracks);
    }
    if middle {
        shape.core(
            &corners,
            Core {
                pitch,
                correction,
                third,
                height,
                triple,
                paired_core,
            },
            &mut tracks,
        )?;
    }
    Some(tracks)
}

// The same cross-section applies to all four corners. Dimensions in
// the local frame start at the outer corner and increase inward.
struct Beads {
    span: f64,
    radius: f64,
    reach: f64,
    r: f64,
    flat: f64,
    peak: f64,
    taper: f64,
    outer: f64,
}

struct Core {
    pitch: f64,
    correction: f64,
    third: f64,
    height: f64,
    triple: bool,
    paired_core: bool,
}

impl Beads {
    fn pair(
        &self,
        corners: &[Corner; 4],
        pitch: f64,
        paired_core: bool,
        triple: bool,
        tracks: &mut Vec<Track>,
    ) {
        let Self {
            span,
            radius,
            reach,
            r,
            flat,
            peak,
            taper,
            outer,
        } = *self;
        // With two straight beads there are two independent contours.
        // On the bore side, keep a chord between the two fillet tangencies.
        for bore in [false, true] {
            let offset = if triple { pitch * 0.5 } else { span * 0.25 };
            let side = if bore { span - offset } else { offset };
            if triple && !bore {
                // A constant outer contour has no width changes at
                // tangencies. Keep each side as a single stroke.
                let mut points: Vec<_> = corners.iter().map(|c| c.at(side, side).into()).collect();
                points.push(points[0]);
                tracks.push(Track::uniform(points, flat));
                continue;
            }
            let mut path = Track::uniform(vec![corners[0].at(reach, side).into()], flat);
            for (i, c) in corners.iter().enumerate() {
                if bore {
                    let center = reach - (radius + outer) / SQRT_2;
                    if paired_core && radius > 2. * pitch + TOL {
                        // Limit chord sag on the larger turns so the taper
                        // clears the wall and reaches nominal pitch before
                        // the middle pair starts.
                        let (sin, cos) = (FRAC_PI_4 * 0.5).sin_cos();
                        let near = reach - (radius + outer) * cos;
                        let far = reach - (radius + outer) * sin;
                        path.ramp(c.at(far, near).into(), taper, peak);
                        path.ramp(c.at(center, center).into(), peak, peak);
                        path.ramp(c.at(near, far).into(), peak, peak);
                    } else {
                        path.ramp(c.at(center, center).into(), taper, peak);
                    }
                } else {
                    path.ramp(c.at(r, outer).into(), taper, peak);
                    path.ramp(c.at(outer, outer).into(), peak, peak);
                    path.ramp(c.at(outer, r).into(), peak, peak);
                }
                path.ramp(c.at(side, reach).into(), peak, taper);
                path.ramp(corners[(i + 1) % 4].at(reach, side).into(), flat, flat);
            }
            tracks.push(path);
        }
    }

    fn forks(&self, corners: &[Corner; 4], threshold: f64, tracks: &mut Vec<Track>) {
        let Self {
            span,
            radius,
            reach,
            r,
            flat,
            peak,
            taper,
            outer,
        } = *self;
        let half = span * 0.5;
        let center = radius + half;
        // Start the tapered fork at the first tangency of the transition
        // angle, before the maximal disk reaches the two-bead threshold.
        let angle = 5_f64
            .to_radians()
            .min(((reach - threshold * 0.5) / (radius + threshold * 0.5)).acos() * 0.5);
        let side = reach - center * angle.cos();
        let turn = reach - center * angle.sin();
        let (sin, cos) = (FRAC_PI_4 - angle * 0.5).sin_cos();
        let inner = radius + outer;
        let (a, b) = (reach - inner * cos, reach - inner * sin);
        for (i, c) in corners.iter().enumerate() {
            let prev = &corners[(i + 3) % 4];
            // The straight span ends at a fork. Keep the corner as its own
            // closed path for loop clipping and pressure averaging, even
            // though the two share a point and require no intervening travel.
            tracks.push(Track::uniform(
                vec![
                    prev.at(side, turn).into(),
                    prev.at(half, reach).into(),
                    c.at(reach, half).into(),
                    c.at(turn, side).into(),
                ],
                flat,
            ));
            let mut path = Track::uniform(vec![c.at(turn, side).into()], flat);
            path.ramp(c.at(r, outer).into(), taper, peak);
            path.ramp(c.at(outer, outer).into(), peak, peak);
            path.ramp(c.at(outer, r).into(), peak, peak);
            path.ramp(c.at(side, turn).into(), peak, taper);
            path.ramp(c.at(a, b).into(), taper, peak);
            path.ramp(c.at(b, a).into(), peak, peak);
            path.ramp(c.at(turn, side).into(), peak, taper);
            tracks.push(path);
        }
    }

    fn core(&self, corners: &[Corner; 4], core: Core, tracks: &mut Vec<Track>) -> Option<()> {
        let Self {
            span,
            radius,
            reach,
            r,
            ..
        } = *self;
        let Core {
            pitch,
            correction,
            third,
            height,
            triple,
            paired_core,
        } = core;
        // Follow the centre of disks touching the fillet and one outside
        // face. End the branch when the diameter drops below three beads.
        let x = third * 0.5;
        let y = reach - ((radius + x).powi(2) - (reach - x).powi(2)).max(0.).sqrt();
        let mid = 2. * (r - pitch) + correction;
        let tip = (third - 2. * pitch + correction).max(height);
        if mid < height {
            return None;
        }
        if triple {
            let side = span * 0.5;
            let base = span - 2. * pitch + correction;
            if base < height {
                return None;
            }
            let mut path = Track::uniform(vec![corners[0].at(reach, side).into()], base);
            for (i, c) in corners.iter().enumerate() {
                path.ramp(c.at(r, r).into(), base, mid);
                path.ramp(c.at(side, reach).into(), mid, base);
                path.ramp(corners[(i + 1) % 4].at(reach, side).into(), base, base);
            }
            tracks.push(path);
        } else if paired_core {
            // The middle bead itself splits. The two paths meet where
            // the third bead ends and share the residual disk at the apex.
            let bead = r - pitch;
            let turn = pitch + bead * 0.5;
            // The closed pair must finish before the two outer tapers
            // converge. Limit it to the central 45 degrees of the turn.
            let y = y.min(reach - (radius + turn) * (FRAC_PI_4 * 0.5).sin());
            let inside = reach - (radius + turn) / SQRT_2;
            if bead + correction < height || y <= turn {
                return None;
            }
            for c in corners {
                let junction = c.at(turn, y).into();
                tracks.push(Track::uniform(
                    vec![
                        junction,
                        c.at(turn, turn).into(),
                        c.at(y, turn).into(),
                        c.at(inside, inside).into(),
                        junction,
                    ],
                    bead + correction,
                ));
            }
        } else if (x - r).hypot(y - r) > TOL {
            for c in corners {
                let mut path = Track::uniform(vec![c.at(x, y).into()], tip);
                path.ramp(c.at(r, r).into(), tip, mid);
                path.ramp(c.at(y, x).into(), mid, tip);
                tracks.push(path);
            }
        }

        Some(())
    }
}

// In connected monotonic fill, the first and last split rows may follow
// the same inner contour back to the other side of a bore. This is safe
// only if no neighbouring row crosses that portion of the contour.
pub(super) struct Caps {
    ring: Polygon,
    normal: Coord,
    along: Coord,
    low: f64,
    high: f64,
}

fn dot(a: Coord, b: Coord) -> f64 {
    a.x * b.x + a.y * b.y
}

impl Caps {
    pub(super) fn new(poly: &Polygon, angle: f64, bead: f64) -> Option<Self> {
        let [hole] = poly.interiors() else {
            return None;
        };
        let outer = walls::box_bounds(poly.exterior())?;
        let (sin, cos) = angle.to_radians().sin_cos();
        if sin.abs().min(cos.abs()) > TOL || !hole.is_convex() {
            return None;
        }
        let along = Coord { x: cos, y: sin };
        let normal = Coord { x: -sin, y: cos };
        let mut expanded = walls::inset(
            &geo::MultiPolygon(vec![Polygon::new(hole.clone(), vec![])]),
            -0.5 * bead,
        );
        crate::dimensions::clean_offset(&mut expanded);
        let ring = expanded.0.pop()?;
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for &p in &ring.exterior().0 {
            if (p.x - outer.min().x)
                .min(outer.max().x - p.x)
                .min(p.y - outer.min().y)
                .min(outer.max().y - p.y)
                < 0.5 * bead + TOL
            {
                return None;
            }
            let y = dot(normal, p);
            low = low.min(y);
            high = high.max(y);
        }
        Some(Self {
            ring,
            normal,
            along,
            low,
            high,
        })
    }

    pub(super) fn route(&self, scan: f64, pitch: f64) -> Option<Vec<crate::slice::Point2>> {
        if scan - pitch >= self.low && scan + pitch <= self.high {
            return None;
        }
        let mut hits = Vec::with_capacity(2);
        for line in self.ring.exterior().lines() {
            let from = dot(self.normal, line.start);
            let to = dot(self.normal, line.end);
            if (from <= scan) != (to <= scan) {
                hits.push(line.start + (line.end - line.start) * ((scan - from) / (to - from)));
            }
        }
        let [mut a, mut b] = *hits.as_slice() else {
            return None;
        };
        if dot(self.along, b - a) < 0. {
            std::mem::swap(&mut a, &mut b);
        }
        let via = super::supports::link(&self.ring, a.into(), b.into(), f64::INFINITY)?;
        if via
            .iter()
            .any(|p| (dot(self.normal, Coord::from(*p)) - scan).abs() >= pitch)
        {
            return None;
        }
        let mut route = vec![a.into()];
        route.extend(via);
        route.push(b.into());
        Some(route)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bore_sampling_preserves_tangents_and_the_transition_mark() {
        let bounds = geo::Rect::new((10., 10.), (16., 15.));
        let sample = |span, angle: f64| {
            Frame {
                span,
                transition: (0.5 * angle.to_radians()).atan(),
            }
            .sample(bounds, 0.16, 0.18)
            .unwrap()
        };
        let short = sample(2., 10.);
        let wide = sample(3., 10.);
        // At these widths the 0.8 mm projected step adds one sample
        // to each of the eight branches on the wider frame.
        for (curve, n) in [(&short, 16), (&wide, 24)] {
            assert_eq!(curve.lines().count(), n);
            assert!(curve.is_convex());
            let rect = curve.bounding_rect().unwrap();
            assert!(norm(rect.min() - Coord { x: 9.82, y: 9.82 }) < TOL);
            assert!(norm(rect.max() - Coord { x: 16.18, y: 15.18 }) < TOL);
            assert!(curve.lines().all(|l| norm(l.end - l.start) > TOL));
        }
        let mark = 2. * (0.5 * 10_f64.to_radians()).atan().atan();
        let expected = Coord {
            x: 15.84 + 0.34 * mark.cos(),
            y: 14.84 + 0.34 * mark.sin(),
        };
        assert!(short.0.iter().any(|p| norm(*p - expected) < TOL));
        assert!(sample(2., 20.).0.iter().all(|p| norm(*p - expected) > TOL));
        assert_eq!(sample(2., 0.).lines().count(), 12);
        // Keep both straight chords around an isolated short transition.
        let merged = sample(2., 47.);
        assert!(merged.is_convex());
        assert_eq!(merged.lines().count(), 14);
        assert_eq!(sample(2., 50.).lines().count(), 12);
        // A second parabola interval brings the transition close to
        // an interior sample instead of the bisector.
        for angle in [25., 26.] {
            let curve = sample(3.5, angle);
            assert!(curve.is_convex());
            assert_eq!(curve.lines().count(), 20);
        }
        assert_eq!(sample(3.5, 28.).lines().count(), 28);
    }
}
