//! Align paint targets in Z, keeping the projected seam on the active wall.
use super::super::{Band, STEP, Seam, angle, arms, penalty};
use super::{EPS, Paint, Perimeter, Point2, Priority, Start, Zone};
use crate::{
    slice::Planes,
    toolpath::{
        length,
        seams::{
            Key, key,
            spline::{Observation, fit},
        },
    },
};
use std::{
    collections::{BTreeMap, VecDeque},
    rc::Rc,
};

// Fit straight paint runs only. Never smooth through a corner, across an
// interrupted paint stroke, or between two nearby parallel wall loops.
struct Strip {
    ends: [Start; 2],
    point: Point2,
    turn: f64,
    sampled: bool,
}

fn straight(ring: &Perimeter, zones: &[Zone], band: &Band) -> Option<Strip> {
    if zones.iter().any(|z| z.rank != Priority::Enforced) {
        return None;
    }
    // Multiple paint islands on a straight side can merge or split
    // between layers. Select the most sampled interval just as in the
    // single-layer pass. Never interpolate across an unpainted gap.
    let step = STEP.max(ring.total / 65536.);
    let count = |z: &Zone| {
        let span = z.hi - z.lo;
        let mut n = ((span - super::super::GUARD) / step).ceil().max(1.) as usize;
        if !z.sampled && (span * 0.5 - (span * 0.5 / step).round() * step).abs() > EPS {
            n += 1;
        }
        n
    };
    let main = zones.iter().min_by_key(|z| std::cmp::Reverse(count(z)))?;
    if zones.len() > 1
        && (ring.path.is_hole()
            || band.section.options.seam == Seam::Back
            || zones.iter().any(|z| {
                ring.at(z.lo).edge != ring.at(main.lo).edge
                    || ring.at(z.hi).edge != ring.at(main.lo).edge
            }))
    {
        return None;
    }
    let Zone { lo, hi, .. } = main;
    let (a, b) = (ring.at(*lo), ring.at(*hi));
    let nozzle = band.section.options.nozzle;
    let [p, q] = [ring.path.points[a.edge], ring.path.points[a.edge + 1]];
    let same_edge = a.edge == b.edge || length(q, b.point) < EPS;
    let back = band.section.options.seam == Seam::Back;
    if !same_edge || (hi - lo - length(a.point, b.point)).abs() >= EPS {
        return None;
    }
    let hole = ring.path.is_hole();
    let mut point = if back {
        let dy = b.point[1] - a.point[1];
        if dy > EPS || dy.abs() <= EPS && hole {
            b.point
        } else {
            a.point
        }
    } else if main.sampled {
        // With no exact boundary, the middle candidate is the upper
        // median of the CCW sequence, even on an offset short stroke.
        let mid = (((hi - lo) / step).round() as usize).div_ceil(2) as f64 * step;
        ring.at(if hole {
            (hi - mid).max(*lo)
        } else {
            (lo + mid).min(*hi)
        })
        .point
    } else {
        crate::toolpath::seams::mix(a.point, b.point, 0.5)
    };
    let mut turn = 0.;
    let corners = [
        (a.point, p, a.edge),
        (b.point, q, (a.edge + 1) % ring.path.widths.len()),
    ];
    for (end, vertex, i) in corners {
        if length(end, vertex) < EPS && (!back || length(point, vertex) < EPS) {
            let t = angle(arms(ring.path, i, nozzle, None));
            if t.abs() > 55_f64.to_radians() {
                point = vertex;
                turn = t;
                if hole {
                    break;
                }
            }
        }
    }
    Some(Strip {
        ends: [a, b],
        point,
        turn,
        sampled: main.sampled,
    })
}

#[derive(Clone, Copy)]
struct Mark {
    point: Point2,
    turn: f64,
    enforced: bool,
}

// A stack may begin or end with a few entirely neutral layers. Continue
// an enforced sharp vertex there only if the actual wall is unchanged.
fn continue_corner(run: &mut [(usize, Option<Mark>)], bands: &VecDeque<Band>) {
    let Some(first) = run.iter().position(|v| v.1.is_some()) else {
        return;
    };
    let last = run.iter().rposition(|v| v.1.is_some()).unwrap();
    for (i, prefix) in [(first, true), (last, false)] {
        let Some(mut mark) = run[i].1 else { continue };
        if mark.turn == 0. {
            continue;
        }
        mark.enforced = false;
        let section = &bands[run[i].0].section;
        for j in 1..=if prefix { i } else { run.len() - i - 1 } {
            let (layer, target) = &mut run[if prefix { i - j } else { i + j }];
            if !Rc::ptr_eq(section, &bands[*layer].section) {
                break;
            }
            *target = Some(mark);
        }
    }
}

fn influence(ring: &Perimeter, edge: usize, point: Point2, nozzle: f64) -> f64 {
    let smooth = |v: f64| {
        let x = v.clamp(0., 1.);
        x * x * (3. - 2. * x)
    };
    let protect = nozzle.max(ring.path.widths[edge]);
    let mut strength = 0_f64;
    for i in [edge, (edge + 1) % ring.path.widths.len()] {
        let d = length(point, ring.path.points[i]);
        if d < 2. * protect {
            let deg = angle(arms(ring.path, i, nozzle, None)).abs().to_degrees();
            strength = strength.max(smooth((deg - 15.) / 15.) * smooth(2. - d / protect));
        }
    }
    0.4 * strength
}

impl Paint<'_> {
    pub fn align(&mut self, bands: &VecDeque<Band>, planes: &Planes) {
        let back = bands[0].section.options.seam == Seam::Back;
        let count: usize = bands
            .iter()
            .flat_map(|b| b.section.walls.first().into_iter().flatten())
            .map(|p| p.widths.len())
            .sum();
        if count > crate::job::MAX_MOVES {
            return;
        }
        let mut runs: BTreeMap<Key, Vec<(usize, Option<Mark>)>> = BTreeMap::new();
        for b in bands {
            let Some(paths) = b.section.walls.first() else {
                continue;
            };
            for path in paths.iter().filter(|p| p.closed()) {
                let ring = Perimeter::new(path);
                let z = planes.mesh_z(b.index);
                let zones = self.zones(&ring, z);
                let mark = straight(&ring, &zones, b).map(|strip| Mark {
                    point: strip.point,
                    turn: strip.turn,
                    enforced: true,
                });
                if mark.is_some() || (zones.is_empty() && b.section.options.seam == Seam::Aligned) {
                    runs.entry(key(0, path)).or_default().push((b.index, mark));
                }
            }
        }
        let limit = 4. * bands[0].section.options.nozzle;
        for (k, mut run) in runs {
            for group in run.chunk_by_mut(|(i, _), (j, _)| *j == i + 1) {
                continue_corner(group, bands);
            }
            let run = run
                .into_iter()
                .filter_map(|(i, mark)| Some((i, mark?)))
                .collect::<Vec<_>>();
            for part in run.chunk_by(|(i, a), (j, b)| {
                let reach = if a.enforced && b.enforced && (a.turn != 0. || b.turn != 0.) {
                    3. * limit
                } else {
                    limit
                };
                *j == i + 1 && length(a.point, b.point) < reach
            }) {
                if part.len() < 6 || !part.iter().any(|(_, v)| v.enforced) {
                    continue;
                }
                if part
                    .iter()
                    .all(|(_, p)| length(p.point, part[0].1.point) < EPS)
                {
                    // Reuse a single projection. Otherwise a constant
                    // seam straddling a rounding boundary can open a
                    // loop by one unit in the G-code coordinate grid.
                    for (i, _) in part {
                        self.fitted.insert((*i, k), part[0].1.point);
                    }
                    continue;
                }
                let span: f64 = part
                    .windows(2)
                    .map(|w| {
                        length(w[0].1.point, w[1].1.point)
                            .hypot(planes.mesh_z(w[1].0) - planes.mesh_z(w[0].0))
                    })
                    .sum();
                let observations = part
                    .iter()
                    .map(|(i, v)| Observation {
                        point: v.point,
                        z: planes.mesh_z(*i),
                        weight: if v.enforced { 3. } else { 0. } + 1. / (0.1 + penalty(v.turn)),
                    })
                    .collect::<Vec<_>>();
                let segments = (span * if back { 0.3 } else { 1. } / 4.) as usize;
                if let Some(targets) = fit(&observations, segments) {
                    for ((i, mark), p) in part.iter().zip(targets) {
                        self.fitted
                            .insert((*i, k), if mark.turn != 0. { mark.point } else { p });
                    }
                }
            }
        }
    }

    pub(in crate::toolpath::seams::precise::zones) fn fitted_start(
        &self,
        ring: &Perimeter,
        zones: &[Zone],
        band: &Band,
    ) -> Option<Start> {
        let target = *self.fitted.get(&(band.index, key(0, ring.path)))?;
        // A ledge may have rebuilt this wall after fitting. Always use
        // the live endpoints to constrain the normal projection.
        if zones.is_empty() {
            let i = ring.path.points.iter().position(|&p| p == target)?;
            return Some(Start::vertex(ring.path, i));
        }
        let strip = straight(ring, zones, band)?;
        let [a, b] = strip.ends;
        if strip.turn != 0. || length(target, strip.point) < EPS {
            return Some(Start::project_edge(
                ring.path,
                a.edge,
                if strip.turn != 0. {
                    strip.point
                } else {
                    target
                },
            ));
        }
        let target = crate::toolpath::seams::mix(
            target,
            strip.point,
            influence(ring, a.edge, strip.point, band.section.options.nozzle),
        );
        if strip.sampled {
            // The nearest 3D samples bound the stroke only to one
            // sampling step. Allow that much slack, on this edge only.
            let projected = Start::project_edge(ring.path, a.edge, target);
            if length(projected.point, a.point) < STEP || length(projected.point, b.point) < STEP {
                return Some(projected);
            }
        }
        if length(a.point, b.point) < EPS {
            return Some(a);
        }
        let d = [b.point[0] - a.point[0], b.point[1] - a.point[1]];
        let t = ((target[0] - a.point[0]) * d[0] + (target[1] - a.point[1]) * d[1])
            / (d[0] * d[0] + d[1] * d[1]);
        if t <= 0. {
            Some(a)
        } else if t >= 1. {
            Some(b)
        } else {
            Some(Start {
                edge: a.edge,
                point: crate::toolpath::seams::mix(a.point, b.point, t),
            })
        }
    }
}
