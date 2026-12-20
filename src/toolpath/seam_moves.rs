//! Small non-extruding strokes attached to the ends of external loops.
//! Plan these after island ordering and before routing the travel between loops.
use super::{Band, EPS, Move, Paths, Role, length, mix};
use crate::slice::Point2;
use geo::{Contains, Line, Point};
use rstar::{PointDistance, RTree};
use std::f64::consts::TAU;

fn sample(wall: &[Move], mut distance: f64, reverse: bool) -> Point2 {
    for i in 0..wall.len() {
        let (a, b) = if reverse {
            let m = &wall[wall.len() - i - 1];
            (m.to, m.from)
        } else {
            (wall[i].from, wall[i].to)
        };
        let d = length(a, b);
        if d >= distance && d > EPS {
            return mix(a, b, distance / d);
        }
        distance -= d;
    }
    wall[0].from
}

fn heading(origin: Point2, p: Point2) -> f64 {
    (p[1] - origin[1]).atan2(p[0] - origin[0])
}

// Split the interior angle into thirds. The material side includes the
// winding reversal of holes as well as requested print-direction changes.
fn turn(wall: &[Move], outgoing: Point2, incoming: Point2) -> Option<f64> {
    let origin = wall[0].from;
    if length(origin, outgoing) < EPS || length(origin, incoming) < EPS {
        return None;
    }
    let sign = if wall[0].material_right { -1. } else { 1. };
    let angle = ((heading(origin, incoming) - heading(origin, outgoing)) * sign).rem_euclid(TAU);
    (0.03..TAU - 0.03)
        .contains(&angle)
        .then_some(sign * angle / 3.)
}

fn ray(p: Point2, angle: f64, distance: f64) -> Point2 {
    [p[0] + distance * angle.cos(), p[1] + distance * angle.sin()]
}

fn exit(wall: &[Move], nozzle: f64) -> Option<Point2> {
    let origin = wall[0].from;
    let perimeter = wall.iter().map(|m| length(m.from, m.to)).sum::<f64>();
    let span = nozzle.min(perimeter * 0.25);
    let angle = turn(wall, sample(wall, span, false), sample(wall, span, true))?;
    let p = sample(wall, span.min(nozzle * 0.2), false);
    Some(ray(origin, heading(origin, p) + angle, length(origin, p)))
}

fn entry(wall: &[Move], nozzle: f64, inner: &RTree<Line>) -> Option<Point2> {
    let first = &wall[0];
    let last = wall.last()?;
    let incoming = if length(last.to, first.from) < EPS {
        last.from
    } else {
        last.to
    };
    let angle = turn(wall, first.to, incoming)?;
    let p = ray(
        first.from,
        heading(first.from, incoming) - angle,
        nozzle.min(first.width),
    );
    let point = Point::from(p);
    inner
        .nearest_neighbor(&point)
        .filter(|m| m.distance_2(&point) <= nozzle * nozzle)
        .map(|_| p)
}

impl Paths {
    pub(crate) fn seam_moves(
        &mut self,
        band: &Band,
        start: usize,
        loops: u8,
        base: crate::travel::WallWipe,
    ) -> Result<(), String> {
        let opts = band.section.options;
        let profile = |m: &Move, rates: &[crate::profile::Deposition]| {
            if m.local_rate == 0 {
                base
            } else {
                rates[usize::from(m.local_rate) - 1].wall_wipe
            }
        };
        let (mut entry_needed, mut exit_needed) = (false, false);
        for m in self.moves[start..]
            .iter()
            .filter(|m| m.seam && m.role == Role::OuterWall)
        {
            let w = profile(m, &self.local_fill.rates);
            entry_needed |= w.entry;
            exit_needed |= w.exit && w.loops.unwrap_or(loops) > 1;
        }
        if !entry_needed && !exit_needed {
            return Ok(());
        }
        let old = std::mem::take(&mut self.moves);
        let inner = entry_needed.then(|| {
            RTree::bulk_load(
                old[start..]
                    .iter()
                    .filter(|m| m.role == Role::InnerWall)
                    .map(|m| Line::new(m.from, m.to))
                    .collect(),
            )
        });
        self.moves.reserve(old.len());
        self.moves.extend_from_slice(&old[..start]);
        let mut i = start;
        while i < old.len() {
            let first = old[i];
            let mut end = i + 1;
            if first.seam {
                while end < old.len()
                    && !old[end].seam
                    && matches!(old[end].role, Role::OuterWall | Role::Overhang)
                {
                    end += 1;
                }
            }
            let wall = &old[i..end];
            let last = &old[end - 1];
            let supported =
                |a, b| length(a, b) > EPS && band.section.material.contains(&Line::new(a, b));
            let wipe = profile(&first, &self.local_fill.rates);
            let lead = if wipe.entry && wall.len() > 1 && first.role == Role::OuterWall {
                inner
                    .as_ref()
                    .and_then(|tree| entry(wall, opts.nozzle, tree))
                    .filter(|&p| supported(p, first.from))
            } else {
                None
            };
            let target = lead.unwrap_or(first.from);
            let from = self.moves.last().map_or(first.from, |m| m.to);
            if first.role == Role::Travel {
                self.moves.push(Move { from, ..first });
            } else {
                if length(from, target) > EPS {
                    if let Some(travel) = self.moves.last_mut().filter(|m| m.role == Role::Travel) {
                        travel.to = target;
                    } else {
                        self.charge(1)?;
                        self.moves.push(Move::transit(from, target, Role::Travel));
                    }
                }
                if let Some(p) = lead {
                    self.charge(1)?;
                    self.moves.push(Move {
                        local_rate: first.local_rate,
                        ..Move::transit(p, first.from, Role::SeamEntry)
                    });
                }
                self.moves.extend_from_slice(wall);
                if wall.len() > 1
                    && wipe.exit
                    && wipe.loops.unwrap_or(loops) > 1
                    && last.role == Role::OuterWall
                    && let Some(p) = exit(wall, opts.nozzle).filter(|&p| supported(last.to, p))
                {
                    self.charge(1)?;
                    self.moves.push(Move {
                        local_rate: last.local_rate,
                        ..Move::transit(last.to, p, Role::SeamExit)
                    });
                }
            }
            i = end;
        }
        if let Some(m) = self.moves.last() {
            self.last = m.to;
        }
        Ok(())
    }
}
