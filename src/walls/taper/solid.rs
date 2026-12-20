//! Concentric internal solid in a tapered, four-sided pocket. Unlike a
//! perimeter, a solid line can use the entire width right up to the edge.
use super::{Band, Pass, Point2, Polygon, Rib, Track, WallSettings, band, solid_track};
use geo::Contains;

// FillConcentricInternal fixes this in millimeters, independently of
// both nozzle diameter and the perimeter transition setting.
pub(super) const INTERNAL_TRANSITION: f64 = 0.4;

impl Pass<'_> {
    fn solid_ring(&self) -> Option<Track> {
        let rib = self.rib;
        let side = rib.sides[0];
        let first = usize::from(rib.axis.x * side.y < rib.axis.y * side.x);
        let opts = WallSettings::default();
        let mut points = self.side(first, opts, false, None);
        points.extend(self.side(1 - first, opts, false, None).into_iter().rev());
        if self.bands[0].start == 0. {
            points.insert(0, *points.last()?);
        }
        let track = solid_track(&points)?;
        (track.closed() && track.widths.len() >= 3).then_some(track)
    }
}

pub(crate) fn tapered_solid(
    poly: &Polygon,
    pitch: f64,
    width: f64,
    nozzle: f64,
    angle: Option<f64>,
    overlap: f64,
    allow_clipped: bool,
) -> Option<Vec<Track>> {
    let (mut rib, clipped) = if let Some(rib) = Rib::with_aspect(poly, 1.) {
        (rib, false)
    } else {
        if !allow_clipped {
            return None;
        }
        let pocket = super::ClippedPocket::new(poly)?;
        let rib = pocket.rib;
        if (rib.radius - 0.3 * pitch).abs() > 1e-4 {
            return None;
        }
        let radius = rib.radius + rib.slope * rib.span;
        let minimum = 0.85 * nozzle;
        if pocket.pointed {
            // The terminal marker projects the last half bead back
            // onto the axis even when the cap is slightly pointed.
            let distance = pocket.half * pocket.cap_slope.hypot(1.);
            let end = rib.span + radius - distance;
            if end <= 0.
                || 2. * distance >= pitch * (1. + (2. * minimum / width - 1.).clamp(0.01, 0.99))
            {
                return None;
            }
            let mut line = [0., end].map(|x| {
                (
                    Point2::from(rib.center(x)),
                    (2. * (rib.radius + rib.slope * x)).max(minimum) + width - pitch,
                )
            });
            if rib.axis.x < -1e-5 || rib.axis.x.abs() <= 1e-5 && rib.axis.y > 0. {
                line.reverse();
            }
            let track = solid_track(&line)?;
            return track
                .keep_open_wall(0.5, width - pitch)
                .then_some(vec![track]);
        }
        if rib.slope > 5_f64.to_radians().sin() {
            let correction = width - pitch;
            let threshold = pitch * (1. + (2. * minimum / width - 1.).clamp(0.01, 0.99));
            let track = if 2. * radius < threshold {
                let opts = WallSettings::default();
                let (center, radius) = pocket
                    .solid_peak
                    .unwrap_or_else(|| (rib.center(rib.span), radius));
                super::center_loop(center, (2. * radius).max(minimum), correction, opts, true)
            } else if 2. * radius < pitch * (2. + (minimum / width).clamp(0.01, 0.99)) {
                let area =
                    super::super::inset(&geo::MultiPolygon(vec![poly.clone()]), 0.5 * radius);
                let [ring] = area.0.as_slice() else {
                    return None;
                };
                Track::uniform(
                    ring.exterior().0.iter().copied().map(Into::into).collect(),
                    radius + correction,
                )
            } else {
                return None;
            };
            return Some(vec![track]);
        }
        (rib, true)
    };

    let spacing = 2. * rib.radius;
    let maximum = spacing + 2. * rib.slope * rib.span;
    let minimum = 0.85 * nozzle;
    if !clipped && spacing < minimum || rib.slope > 5_f64.to_radians().sin() {
        return None;
    }
    let mut core = None;
    let limit = if angle.is_some() { 4. } else { 2. } * pitch;
    if maximum + 2. * overlap >= limit {
        // A straight taper still uses concentric beads if all its
        // possible raster chords in the opened area are short.
        let (sin, cos) = angle?.to_radians().sin_cos();
        let direction = cos * rib.axis.x + sin * rib.axis.y;
        let along = direction.abs();
        // Open by two pitches and grow back by three. Distances are
        // measured from the first three-way junction of the medial axis.
        let start = (2. * pitch - overlap - rib.radius) / rib.slope - 3. * pitch;
        let end = rib.span + (maximum / 2. + overlap) / super::dot(rib.axis, rib.caps[1]);
        let span = end - start - pitch + 2. * overlap;
        if maximum > 6. * pitch
            || (along < 1e-5 && maximum + 2. * overlap >= 4.)
            || (1e-5..1. - 1e-6).contains(&along)
        {
            return None;
        }
        if along >= 1. - 1e-6 && span >= 4. {
            core = Some(rib.split_core(
                [start, end],
                pitch,
                width,
                nozzle,
                overlap,
                geo::Coord {
                    x: -rib.axis.y,
                    y: rib.axis.x,
                } * direction.signum(),
            )?);
        }
    }
    let split = (2. * minimum / width - 1.).clamp(0.01, 0.99);
    let add = (minimum / width).clamp(0.01, 0.99);
    let at = |target, fraction| {
        band(
            (target - spacing) / (2. * rib.slope),
            fraction,
            INTERNAL_TRANSITION,
            rib.span,
        )
    };
    let mut tracks = Vec::new();
    let mut begin = 0.;
    let correction = width - pitch;
    let mut depth = 0;
    while begin < rib.span {
        let margin = pitch * depth as f64;
        let bands: [Band; 2] = [
            at(2. * margin + (1. + split) * pitch, split),
            at(2. * margin + (2. + add) * pitch, add),
        ];
        if begin > bands[0].start || bands[0].end > bands[1].start {
            return None;
        }
        let pass = Pass {
            rib: &rib,
            depth,
            bands: &bands,
            distribution: 1,
            margin,
            shift: 0.,
            correction,
            pitch,
            minimum: if depth == 0 { minimum } else { 0. },
        };
        if begin < bands[0].start {
            let mut line = [begin, bands[0].start]
                .map(|x| (Point2::from(rib.center(x)), pass.single_width(x)));
            if rib.axis.x < -1e-5 || rib.axis.x.abs() <= 1e-5 && rib.axis.y > 0. {
                line.reverse();
            }
            let axis = solid_track(&line)?;
            if axis.keep_open_wall(0.5, correction) {
                tracks.push(axis);
            }
        }
        if bands[0].end < rib.span {
            tracks.push(pass.solid_ring()?);
        }
        begin = bands[1].end;
        depth += 1;
    }
    if tracks.is_empty()
        || tracks
            .iter()
            .flat_map(|t| &t.points)
            .any(|&p| !poly.contains(&geo::Point::from(p)))
    {
        return None;
    }
    tracks.reverse();
    if let Some(core) = core {
        tracks.insert(0, core.raster);
        tracks.extend(core.edges);
    }
    Some(tracks)
}

/// A long core survives the 4 mm chord filter. Trace the regular strokes
/// together and leave a new, perpendicular cap for the concentric part.
/// Restrict this construction to a single connected band of axial chords.
struct Core {
    raster: Track,
    edges: Vec<Track>,
}

impl Rib {
    fn split_core(
        &mut self,
        bounds: [f64; 2],
        pitch: f64,
        width: f64,
        nozzle: f64,
        overlap: f64,
        normal: geo::Coord,
    ) -> Option<Core> {
        let [start, end] = bounds;
        if super::dot(self.caps[1], self.axis) < 1. - 1e-8
            || start < self.radius + pitch
            || overlap >= pitch * 0.5
        {
            return None;
        }
        let cos = (1. - self.slope.powi(2)).sqrt();
        let half = (self.radius + self.slope * end + overlap) / cos;
        let inset = pitch * 0.5 - overlap;
        let left =
            |y: f64, margin: f64| (y.abs() * cos + margin - self.radius - overlap) / self.slope;
        let point = |x, y| Point2::from(self.center(x) + normal * y);
        let probes = (2. * half / pitch).ceil() as usize;
        let chord = |i: usize| left(half - i as f64 * pitch, inset).max(start + inset);
        let last = (1..probes)
            .rev()
            .find(|&i| chord(i) + pitch < end - inset)?;
        if last < 3 || chord(1) + pitch >= end - inset {
            return None;
        }
        // A trace still open at the last probe ends on the probe.
        // Otherwise it extends half a cell to the next empty probe.
        // A receding final chord leaves a side branch alongside
        // the core, just as a gap in the sequence of probes does.
        let open = last + 1 == probes && chord(last) <= chord(last - 1);
        let rows = if open { last } else { last - 1 };
        // At a step (adjacent probes at least two pitches apart),
        // merge a disconnected strip narrower than a bead back into
        // the raster. Its full extent then sets the adjusted spacing.
        let boundary = (last as f64 + 0.5) * pitch - half;
        let merge = last + 1 < probes
            && (chord(1) - chord(2)).hypot(pitch) >= 2. * pitch
            && boundary > (self.radius + self.slope * start + overlap) / cos
            && half - boundary < pitch;
        let step = if open {
            pitch * (1. + 0.5 / rows as f64)
        } else if merge {
            2. * half / (rows + 2) as f64
        } else {
            pitch
        };
        let top = half - step * if open { 0.5 } else { 1.5 };
        let bottom = top - step * (rows - 1) as f64;
        let mut points = Vec::with_capacity(rows * 2);
        // Keep connected turns on the inner contour. The two free
        // ends can run out to the outer contour.
        let trim = pitch * 0.05;
        for i in 0..rows {
            let y = bottom + i as f64 * step;
            let forward = (rows - i).is_multiple_of(2);
            let mut x = [start, end - 0.5 * pitch];
            if i == 0 {
                if forward {
                    x[0] -= pitch * 0.5 - trim;
                } else {
                    x[1] = end - trim;
                }
            }
            if i + 1 == rows {
                x[0] -= pitch * 0.5 - trim;
            }
            x[0] = x[0].max(left(y, trim));
            if x[1] - x[0] < pitch || (i + 1 < rows && x[0] > start + pitch) {
                return None;
            }
            if !forward {
                x.reverse();
            }
            points.extend(x.map(|a| point(a, y)));
        }
        let raster = Track::uniform(points, width + step - pitch);
        let mut edges = Vec::new();
        // The narrow remainder alongside a row has a straight medial
        // line between that row's boundary and the sloped outer wall.
        let mut edge = |y: f64, limit: f64, stepped: bool| {
            let inner = y.abs();
            let threshold = left(inner, overlap + 0.25 * nozzle);
            let a = if stepped { start } else { start.max(threshold) };
            let b = limit.min(end - overlap - 0.5 * (half - inner - overlap));
            if b - a < pitch * 0.5 {
                return;
            }
            let junction = |x: f64, distance: f64| {
                let outer = (self.radius + self.slope * x) / cos;
                let w = (outer - distance).max(0.85 * nozzle) + width - pitch;
                (point(x, y.signum() * (outer + distance) * 0.5), w)
            };
            let mut line = Vec::with_capacity(4);
            // At a step, continue along the preceding half-cell until
            // the remaining strip can hold a minimum feature.
            if stepped && threshold > a {
                line.push(junction(a, inner - pitch * 0.5));
                line.push(junction(threshold.min(b), inner - pitch * 0.5));
            }
            if threshold < b {
                line.push(junction(a.max(threshold), inner));
                line.push(junction(b, inner));
            }
            if y > 0. {
                line.reverse();
            }
            if let Some(track) = solid_track(&line) {
                edges.push(track);
            }
        };
        if open {
            edge(half - last as f64 * pitch, end, true);
        } else {
            if !merge {
                edge(bottom, end, false);
            }
            if chord(1) > start + inset {
                // A step closes where the two adjacent probes no longer
                // admit a diagonal connection.
                edge(top, chord(1) + 3_f64.sqrt() * pitch, false);
            }
        }
        self.span = (start - self.radius) / (1. + self.slope);
        self.caps[1] = self.axis;
        Some(Core { raster, edges })
    }
}
