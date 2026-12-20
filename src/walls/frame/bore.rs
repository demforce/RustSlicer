//! Inner loops around a rectangular opening in a constant-width frame.
//! The two arcs at a corner use the same parabolic sites as the straight
//! webs. The step is measured along the directrix, not around the circle.
use super::{TOL, Track, WallSettings, axes, norm};
use geo::Coord;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, SQRT_2};

fn cross(a: Coord, b: Coord) -> f64 {
    a.x * b.y - a.y * b.x
}

// Simplify one quadrant in the generator's sweep direction. Carry twice
// the removed area forward until a sample survives. At the long straight
// side, intersect the final chord with the tangent instead of cutting the
// corner all the way to the following fillet.
fn simplify(samples: &[Coord], radius: f64, straight: f64, opts: &WallSettings) -> Vec<Coord> {
    let tol = opts.wall_maximum_deviation;
    let limit = opts.wall_maximum_resolution;
    let mut kept = vec![samples[0]];
    let mut area = 0.;
    for pair in samples[1..].windows(2) {
        let prev = *kept.last().unwrap();
        let (p, next) = (pair[0], pair[1]);
        area += cross(p - prev, next - prev);
        let len = norm(p - prev);
        if len < 0.005 || len < limit && area.abs() <= tol * norm(next - prev) {
            continue;
        }
        kept.push(p);
        area = 0.;
    }
    let end = Coord { x: 0., y: radius };
    if let [.., a, b] = kept.as_slice() {
        let next = Coord {
            x: -straight,
            y: radius,
        };
        let chord = *b - *a;
        let error = area + cross(end - *b, next - *b);
        if norm(end - *b) < limit && error.abs() <= tol * norm(next - *b) && chord.y > TOL {
            let at = *b + chord * ((radius - b.y) / chord.y);
            let d = norm(end - *b);
            if at.x > 0.
                && at.x < limit
                && norm(at - *b) < limit
                && cross(end - *b, at - *b).abs() <= tol * d
            {
                *kept.last_mut().unwrap() = at;
                return kept;
            }
        }
    }
    kept.push(end);
    kept
}

pub(in crate::walls) fn round(
    track: &Track,
    span: f64,
    radius: f64,
    opts: &WallSettings,
) -> Option<Track> {
    if !track.is_hole()
        || !super::super::rectangle(&track.points)
        || radius <= TOL
        || span <= 2. * radius
    {
        return None;
    }
    let vertices: [Coord; 4] = std::array::from_fn(|i| track.points[i].into());
    let corners = axes(&vertices);
    let divisions = (span * (SQRT_2 - 1.) / 0.8).round().max(1.) as usize;
    if divisions > 128 {
        return None;
    }
    let mark = 2.
        * (0.5 * opts.wall_transition_angle.to_radians())
            .atan()
            .atan();
    let mut base = vec![0., FRAC_PI_4, FRAC_PI_2];
    for i in 1..divisions {
        let angle = 2. * ((SQRT_2 - 1.) * i as f64 / divisions as f64).atan();
        base.extend([angle, FRAC_PI_2 - angle]);
    }
    let mut points = Vec::new();
    for (i, c) in corners.iter().enumerate() {
        let straight = norm(c.origin - vertices[(i + 3) % 4]) - 2. * radius;
        if straight <= 2. * opts.wall_maximum_resolution || c.u.x.abs().min(c.u.y.abs()) > TOL {
            return None;
        }
        let mut angles = base.clone();
        if mark > 0. && mark < FRAC_PI_4 {
            // A transition point is inserted only when its segment site
            // precedes the focus in the horizontal Voronoi sweep.
            if c.u.x.abs() > TOL || c.v.x > 0. {
                angles.push(FRAC_PI_2 - mark);
            }
            if c.v.x.abs() <= TOL && c.u.x < 0. {
                angles.push(mark);
            }
        }
        angles.sort_by(f64::total_cmp);
        let samples: Vec<_> = angles
            .iter()
            .map(|a| Coord {
                x: radius * a.cos(),
                y: radius * a.sin(),
            })
            .collect();
        let kept = simplify(&samples, radius, straight, opts);
        if kept.len() < 3 {
            return None;
        }
        points.extend(
            kept.iter()
                .rev()
                .map(|p| <[f64; 2]>::from(c.at(radius - p.x, radius - p.y))),
        );
    }
    points.push(points[0]);
    Some(Track::uniform(points, track.widths[0]))
}

/// The last pair can expand or narrow towards the bisector.
/// At the transition site half the parabolic rise goes to
/// the bore and half to the outline.
pub(in crate::walls) struct Transition {
    pub rise: f64,
    pub along: f64,
    pub radial: f64,
    pub bore_shift: f64,
    pub outline_shift: f64,
}

impl Transition {
    pub(in crate::walls) fn new(
        span: f64,
        radius: f64,
        delta: f64,
        opts: &WallSettings,
    ) -> Option<Self> {
        let branch = span * (SQRT_2 - 1.);
        let slope = (opts.wall_transition_angle.to_radians() * 0.5).atan();
        let x = span * slope;
        if branch >= 1.2 || x < 0.005 || x >= branch {
            return None;
        }
        let rise = 0.5 * x * slope;
        let angle = 2. * slope.atan();
        let marked = radius + 0.5 * rise;
        let (along, radial) = (marked * angle.sin(), marked * angle.cos());
        let apex = (radius + delta) / SQRT_2;
        if radial <= apex || along >= apex || radial >= radius {
            return None;
        }
        let bore_shift = along - (radius - radial) * (apex - along) / (radial - apex);
        let outline_shift = if delta > 0. {
            0.
        } else {
            x + (branch - x) * rise / (rise - 2. * delta)
        };
        let limit = opts.wall_maximum_resolution;
        let tol = opts.wall_maximum_deviation;
        // A transition must survive the simplifier on the short side,
        // while the opposite tangent intersection must remain admissible.
        let deviation =
            (along * (radius - apex) - apex * (radius - radial)).abs() / apex.hypot(radius - apex);
        (deviation > tol
            && radius - radial <= tol
            && 0.5 * rise <= tol
            && bore_shift > 0.
            && bore_shift < limit
            && along.hypot(radius - radial) < limit
            && outline_shift < limit)
            .then_some(Self {
                rise,
                along,
                radial,
                bore_shift,
                outline_shift,
            })
    }
}
