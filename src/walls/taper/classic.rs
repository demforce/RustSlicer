//! Classic on an isolated straight taper. Eroding the two long sides
//! by d subtracts d from every radius along their common bisector.
use super::{Polygon, Rib, Sequence, Track, WallSettings, dot, solid_track};

pub(in crate::walls) struct Shell {
    pub walls: Vec<Vec<Track>>,
    pub gaps: Vec<Track>,
    pub fill: Option<Polygon>,
}

impl Rib {
    // At the narrow end an opening of radius r replaces an acute tip
    // with a short cap. Its center lies r before the first tangent disk.
    fn tip(&self, inset: f64, radius: f64) -> f64 {
        (inset + radius - self.radius) / self.slope - radius
    }

    fn gap(
        &self,
        inset: f64,
        min_radius: f64,
        stop: Option<f64>,
        correction: f64,
        min_length: f64,
    ) -> Option<Track> {
        // ExPolygon::medial_axis records the diameters at the two
        // three-way contacts, then extends the line to the end caps
        // without changing those diameters. Filter only after extension.
        let near = self.radius - inset;
        let (end, far) = if let Some(x) = stop {
            // The next wall's tip cuts the bisector at right angles.
            (x, (near + x * self.slope) / (1. + self.slope))
        } else {
            let far = near + self.span * self.slope;
            (self.span + far / dot(self.axis, self.caps[1]), far)
        };
        if far < min_radius {
            return None;
        }
        let start = if near >= min_radius {
            near / dot(self.axis, self.caps[0])
        } else if near <= 0. && 2. * self.slope.powi(2) - 1. <= -0.999 {
            // Clipper2 squares a near reversal even on the inward
            // offset of a triangular gap. Intersect the lines from the
            // square's corners to the inset cap, then grow back by r.
            let apex = -near / self.slope;
            let r = min_radius;
            let cap = if stop.is_some() {
                end - r
            } else {
                end - r / dot(self.axis, self.caps[1])
            };
            let half = (near + cap * self.slope - r) / (1. - self.slope.powi(2)).sqrt();
            apex - 2. * r + (cap - apex + r) * r / (r + half)
        } else {
            self.tip(inset, min_radius)
        };
        if end - start < min_length.max(4. * far) {
            return None;
        }
        let mut points = [
            (
                self.center(start).into(),
                2. * near.max(min_radius) + correction,
            ),
            (self.center(end).into(), 2. * far + correction),
        ];
        // VariableWidth uses entry widths in the final group. Follow
        // the medial sweep before travel planning can reverse the path.
        if self.axis.x >= -1e-5 {
            points.reverse();
        }
        solid_track(&points)
    }
}

pub(in crate::walls) fn plan(
    poly: &Polygon,
    width: f64,
    correction: f64,
    loops: u8,
    opts: WallSettings,
    hollow: bool,
) -> Option<Shell> {
    let rib = Rib::new(poly)?;
    let outer = opts.outer_width.unwrap_or(width);
    let inner = opts.inner_width.unwrap_or(width);
    let pitch = inner - correction;
    let precise = opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
    let mut distance = (outer + inner) * 0.5 - if precise { 0. } else { correction };
    let mut inset = 0.5 * outer;
    let maximum = rib.radius + rib.span * rib.slope;
    // process_classic uses 40% overlap tolerance on the inner offset
    // and a fifth of the same fraction of the smaller width for gaps.
    let opening = 0.3 * pitch - 1e-6;
    let minimum = 0.06 * outer.min(inner);
    if loops == 0
        || rib.radius <= inset
        || rib.slope > (std::f64::consts::PI / 16.).sin()
        || distance + 2. * opening > 2. * pitch
        || maximum <= inset + 0.5 * distance
        || rib.radius >= inset + distance + opening + f64::from(loops - 1) * pitch
    {
        // A broad infill region or collapsed outer wall needs the
        // general planner, as do branches beyond the medial angle limit.
        return None;
    }
    let mut shell = Shell {
        walls: Vec::new(),
        gaps: Vec::new(),
        fill: None,
    };
    for depth in 0..loops {
        let bead = if depth == 0 { outer } else { inner };
        let cap = (depth > 0 && rib.radius < inset + opening).then(|| rib.tip(inset, opening));
        let ring = rib.clipped_offset(inset, cap, opts)?;
        shell.walls.push(vec![Track::uniform(
            ring.exterior().0.iter().copied().map(Into::into).collect(),
            bead,
        )]);
        if hollow && depth + 1 == loops {
            // Keep the gaps collected at earlier transitions, even if
            // the last loop only survives at the wide end of the taper.
            // A hollow object can still have solid top and bottom layers.
            if depth == 0 {
                return None;
            }
            shell.fill = crate::walls::inset(&geo::MultiPolygon(vec![ring]), pitch * 0.5)
                .0
                .pop();
            return Some(shell);
        }
        let next = inset + distance;
        let fits = maximum > next + opening;
        if !fits || rib.radius < next + opening {
            // Keep a half spacing on either side of the new wall,
            // including the 10 grid units used by the polygon difference.
            let stop = fits.then(|| rib.tip(next, opening) - 0.5 * distance - 1e-5);
            let gap = rib.gap(
                inset + 0.5 * distance,
                minimum,
                stop,
                correction,
                opts.filter_out_gap_fill,
            );
            if fits && depth + 1 == loops {
                // One extra offset detects the gap beyond the requested
                // wall count. A printed gap ends with a butt cap. Keep
                // the remaining fill half a pitch beyond that cap.
                let end = stop?;
                let margin = 0.5 * (bead - correction);
                shell.gaps.push(gap?);
                shell.fill = Some(rib.clipped_offset(inset + margin, Some(end + margin), opts)?);
                return Some(shell);
            }
            shell.gaps.extend(gap);
        }
        if !fits {
            return Some(shell);
        }
        inset = next;
        distance = pitch;
    }
    None
}
