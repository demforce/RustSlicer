//! Where the four narrow arms meet, a second bead can fit even when
//! every arm is still a single extrusion. Trace its boundary from the
//! contacts on the four spokes of the medial axis.
use super::{Arm, TOL, Track, WallSettings, merge_stem, norm};
use geo::{Contains, Coord, Polygon, Validation};
use std::f64::consts::SQRT_2;

#[derive(Clone, Copy)]
struct Contact {
    point: Coord,
    width: f64,
}

struct Spoke {
    axis: Coord,
    tip: Coord,
    end: Contact,
    shoulder: Contact,
    // Contacts between the center and the single-bead end, on the
    // clockwise side of this spoke. The other side is their reflection.
    side: Vec<Contact>,
}

struct Hub {
    center: Coord,
    radius: f64,
    threshold: f64,
    anchor: f64,
    length: f64,
    outset: f64,
    correction: f64,
}

impl Hub {
    fn spoke(&self, arm: &Arm, angle: f64) -> Option<Spoke> {
        let axis = Coord {
            x: arm.side.y,
            y: -arm.side.x,
        };
        let r = self.radius;
        let peak = r * SQRT_2;
        // The trailing point-point edges acquire an extra sample at
        // the angle marking. Interpolate the transition along each
        // straight piece, rather than assuming a constant radius.
        let marked = axis.y < -TOL || axis.y.abs() <= TOL && axis.x > 0.;
        let delta = if marked {
            (r * (0.5 * angle.to_radians()).tan() * 1e6).floor() * 1e-6
        } else {
            0.
        };
        let mark = r - delta;
        let local = if marked {
            (r.hypot(delta) * 1e6).floor() * 1e-6
        } else {
            r
        };
        if self.threshold <= 2. * local {
            return None;
        }
        let mid = mark * (peak - self.threshold * 0.5) / (peak - local);
        let start = mid + self.anchor * self.length;
        // Snap a transition end to a nearby one-bead node, following
        // SkeletalTrapezoidation::snap_dist. Keep the interpolated width
        // at the other nodes even when the end itself was snapped.
        let closest = if start < (r + mark) * 0.5 { mark } else { r };
        let end = if (start - closest).abs() < 0.02 {
            closest
        } else {
            start
        };
        if end < TOL || end + r >= norm(arm.tip - self.center) {
            return None;
        }
        let width = 2. * r.hypot((r - end).max(0.));
        let shoulder = if end < mark - TOL { mark } else { r.max(end) };
        let mut side = Vec::with_capacity(2);
        for (pos, dist) in [(r, r), (mark, local)]
            .into_iter()
            .take(if marked { 2 } else { 1 })
        {
            if pos >= end {
                continue;
            }
            let t = ((start - pos) / self.length).clamp(0., 1.);
            let offset = t * (0.5 * dist + self.outset);
            let scale = if offset < 0.005 { 0. } else { offset / dist };
            side.push(Contact {
                point: self.center + axis * (pos + (r - pos) * scale) - arm.side * (r * scale),
                width: (2. - t) * dist + self.correction,
            });
        }
        Some(Spoke {
            axis,
            tip: arm.tip,
            shoulder: Contact {
                point: self.center + axis * shoulder,
                width: 2. * r.hypot((r - shoulder).max(0.)) + self.correction,
            },
            end: Contact {
                point: self.center + axis * end,
                width: width + self.correction,
            },
            side,
        })
    }

    fn ring(&self, spokes: &[Spoke], opts: WallSettings) -> Option<Track> {
        let mut points = Vec::with_capacity(24);
        let corner = self.radius * 0.5 + self.outset / SQRT_2;
        for i in 0..4 {
            let from = &spokes[i];
            let to = &spokes[(i + 1) % 4];
            points.push(from.end);
            points.extend_from_slice(&from.side);
            points.push(Contact {
                point: self.center + (from.axis + to.axis) * corner,
                width: self.radius * SQRT_2 + self.correction,
            });
            for p in to.side.iter().rev() {
                let along = super::dot(p.point - self.center, to.axis);
                points.push(Contact {
                    point: self.center + (self.center - p.point) + to.axis * (2. * along),
                    width: p.width,
                });
            }
        }
        // Simplify before subdivision. Each removed vertex adds a signed
        // triangle to the area between the chain and the new chord.
        let mut kept = vec![points[0]];
        let mut area = 0.;
        for i in 1..=points.len() {
            let a = kept.last()?.point;
            let b = points[i % points.len()];
            let next = if i == points.len() {
                *kept.get(1)?
            } else {
                points[(i + 1) % points.len()]
            };
            let v = b.point - a;
            let chord = next.point - a;
            area += v.x * chord.y - v.y * chord.x;
            if kept.len() + points.len() + 1 - i > 3
                && (norm(v) < 0.005
                    || norm(v) < opts.wall_maximum_resolution
                        && area.abs() <= opts.wall_maximum_deviation * norm(chord))
            {
                continue;
            }
            kept.push(b);
            area = 0.;
        }
        if kept.len() < 4 {
            return None;
        }
        kept[0].point = kept.last()?.point;
        // Very short transitions and large angle settings can fold a
        // projected flank over its neighbor. Defer those to the sweep.
        let outline = Polygon::new(kept.iter().map(|p| p.point).collect(), vec![]);
        if !outline.is_valid() || !outline.contains(&self.center) {
            return None;
        }
        let mut track = Track::uniform(vec![kept[0].point.into()], kept[0].width);
        for pair in kept.windows(2) {
            if norm(pair[0].point - pair[1].point) < TOL {
                return None;
            }
            track.ramp(pair[1].point.into(), pair[0].width, pair[1].width);
        }
        track.reverse();
        Some(track)
    }
}

pub(super) fn plan(
    arms: &[Arm],
    center: Coord,
    radius: f64,
    nominal: f64,
    correction: f64,
    opts: WallSettings,
) -> Option<Vec<Track>> {
    let outer = opts.outer_width.unwrap_or(nominal);
    let pitch = outer - correction;
    let floor = opts.min_bead_width * opts.nozzle / 100.;
    let split = (2. * floor / outer - 1.).clamp(0.01, 0.99);
    let precise = opts.precise_outer_wall && opts.sequence == super::Sequence::InnerOuter;
    let hub = Hub {
        center,
        radius,
        threshold: pitch * (1. + split),
        length: opts.wall_transition_length * opts.nozzle / 100.,
        anchor: 1. - split,
        outset: if precise { correction * 0.5 } else { 0. },
        correction,
    };
    let stitch = opts.inner_width.unwrap_or(nominal) - correction - 1e-6;
    if hub.length <= TOL
        || radius * 2. < floor
        || radius * SQRT_2 >= pitch + stitch * 0.5
        || radius * SQRT_2 + correction < correction / (1. - std::f64::consts::FRAC_PI_4)
    {
        return None;
    }
    let east = super::last_cap(arms, radius);
    let spokes: Vec<_> = (0..4)
        .map(|i| hub.spoke(&arms[(east + 4 - i) % 4], opts.wall_transition_angle))
        .collect::<Option<_>>()?;
    let mut paths = vec![hub.ring(&spokes, opts)?];

    // Join neighboring open ends only if their separation is smaller
    // than one inner pitch (WallToolPaths::stitchToolPaths).
    for (i, j) in [(1, 0), (2, 3)] {
        let (a, b) = (&spokes[i], &spokes[j]);
        if norm(a.end.point - b.end.point) < stitch {
            // On the incoming leg, a marked contact may be merged into
            // the long straight run. On exit, simplify the short turn
            // before joining the long straight section.
            let entry_run = norm(a.shoulder.point - center);
            let delta = entry_run - norm(a.end.point - center);
            let approach = norm(a.tip - center) - radius;
            let shoulder = a.shoulder.width - correction;
            let end = a.end.width - correction;
            let keep = if entry_run < radius - TOL {
                // A shortened transition can end between the mark and
                // the center. Simplify the two contacts in travel order.
                let first = radius - entry_run;
                merge_stem(approach, first, 2. * radius, shoulder)
                    && !super::merge_contact(approach + first, delta, 2. * radius, shoulder, end)
            } else {
                delta > TOL && !merge_stem(approach, delta, shoulder, end)
            };
            let entry = if keep { a.shoulder } else { a.end };
            let mut arm = Track::uniform(vec![a.tip.into(), entry.point.into()], entry.width);
            // Compare the signed area skipped by both corners against
            // the chord, including the contact just removed on entry.
            let chord = norm(entry.point - b.shoulder.point);
            let area = norm(entry.point - center) * norm(b.shoulder.point - center)
                - norm(a.end.point - center) * norm(b.end.point - center);
            let exit = if norm(entry.point - b.end.point) >= opts.wall_maximum_resolution {
                b.end
            } else if area.abs() <= opts.wall_maximum_deviation * chord {
                b.shoulder
            } else if merge_stem(
                norm(b.tip - b.shoulder.point),
                norm(b.shoulder.point - b.end.point),
                b.shoulder.width - correction,
                b.end.width - correction,
            ) {
                // A collinear shoulder can disappear without shifting
                // the corner. Keep its predecessor's width on the exit.
                b.end
            } else {
                // The long leg forces an intersection at the corner
                // with the width of the outgoing shoulder.
                Contact {
                    point: b.end.point,
                    width: b.shoulder.width,
                }
            };
            arm.ramp(exit.point.into(), entry.width, exit.width);
            arm.ramp(b.tip.into(), exit.width, exit.width);
            paths.push(arm);
        } else {
            for s in [a, b] {
                paths.push(Track::uniform(
                    vec![s.tip.into(), s.end.point.into()],
                    s.end.width,
                ));
            }
        }
    }
    Some(paths)
}
