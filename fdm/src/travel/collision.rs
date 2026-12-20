//! Route the final travel chain, after wipe endpoints and hop heights are known.
//! The entry and exit of a chain are fixed. Its retraction remains a single
//! event even if the detour adds several legs.
use super::{Lift, Motion, Move, Point2, PrintLayer, Role, Volume, length};
use crate::{bed::Bed, job::Moves};
use geo::{BooleanOps, Coord, CoordsIter, Intersects, Line, MultiPolygon, Rect, Relate};
use std::collections::HashMap;

struct Space {
    free: MultiPolygon,
    cache: HashMap<([u64; 2], [u64; 2]), Vec<Point2>>,
}

impl Space {
    fn path(
        &mut self,
        start: Point2,
        end: Point2,
        effort: &mut usize,
    ) -> Result<&[Point2], String> {
        let key = (start.map(f64::to_bits), end.map(f64::to_bits));
        if self.cache.len() >= 256 {
            self.cache.clear();
        }
        let entry = self.cache.entry(key);
        if let std::collections::hash_map::Entry::Occupied(e) = entry {
            return Ok(e.into_mut());
        }
        let no_path = "Nessun percorso libero tra i volumi di collisione.";
        let area = self
            .free
            .iter()
            .find(|p| p.intersects(&Coord::from(start)) && p.intersects(&Coord::from(end)))
            .ok_or(no_path)?;
        // A shortest polygonal route bends only at vertices. A* tests
        // visibility lazily. Prefer the right-hand side for symmetric ties.
        let mut nodes = vec![start, end];
        let count = area.coords_count();
        for ring in std::iter::once(area.exterior()).chain(area.interiors()) {
            nodes.extend(ring.0.iter().skip(1).copied().map(Point2::from));
        }
        let side = |p: Point2| {
            (end[0] - start[0]) * (p[1] - start[1]) - (end[1] - start[1]) * (p[0] - start[0])
        };
        nodes[2..].sort_by(|&a, &b| side(a).total_cmp(&side(b)));
        let mut cost = vec![f64::INFINITY; nodes.len()];
        let mut previous = vec![0; nodes.len()];
        let mut done = vec![false; nodes.len()];
        cost[0] = 0.;
        let score = |i: usize, d: f64| ((d + length(nodes[i], end)) * 1e7).round();
        loop {
            let from = (0..nodes.len())
                .filter(|&i| !done[i] && cost[i].is_finite())
                .min_by(|&a, &b| score(a, cost[a]).total_cmp(&score(b, cost[b])))
                .ok_or(no_path)?;
            if from == 1 {
                break;
            }
            done[from] = true;
            for to in 1..nodes.len() {
                if done[to] {
                    continue;
                }
                let distance = cost[from] + length(nodes[from], nodes[to]);
                if distance + 1e-8 >= cost[to] {
                    continue;
                }
                *effort = effort
                    .checked_sub(count)
                    .ok_or("Deviazione attorno ai volumi di collisione troppo complessa.")?;
                let line = Line::new(nodes[from], nodes[to]);
                if line.start != line.end && area.relate(&line).is_covers() {
                    previous[to] = from;
                    cost[to] = distance;
                }
            }
        }
        let mut path = vec![end];
        let mut at = previous[1];
        while at != 0 {
            path.push(nodes[at]);
            at = previous[at];
        }
        path.reverse();
        Ok(entry.or_insert(path))
    }
}

struct Routes<'a> {
    plate: &'a Bed,
    volume: Volume,
    margin: f64,
    spaces: HashMap<u64, Space>,
    effort: usize,
    remaining: usize,
}

impl Routes<'_> {
    fn detour(&mut self, legs: &[Move], mask: u64) -> Result<Option<Vec<Move>>, String> {
        if legs.is_empty() || mask == 0 {
            return Ok(None);
        }
        let blocked = legs.iter().any(|m| {
            let line = Line::new(m.from, m.to);
            self.plate
                .collisions()
                .iter()
                .enumerate()
                .any(|(i, c)| mask & (1 << i) != 0 && c.hits(&line, self.margin))
        });
        if !blocked {
            return Ok(None);
        }
        let space = self.spaces.entry(mask).or_insert_with(|| Space {
            free: self
                .plate
                .outline(self.volume)
                .difference(&self.plate.obstacles(mask, self.margin)),
            cache: HashMap::new(),
        });
        let mut cursor = legs[0].from;
        let points = space.path(cursor, legs.last().unwrap().to, &mut self.effort)?;
        self.remaining = self
            .remaining
            .checked_sub(points.len().saturating_sub(legs.len()))
            .ok_or("Troppi movimenti per evitare i volumi di collisione.")?;
        let path = points
            .iter()
            .map(|&to| {
                let leg = Move::transit(cursor, to, Role::Travel);
                cursor = to;
                leg
            })
            .collect();
        Ok(Some(path))
    }
}

pub(super) fn plan(
    layers: &mut [PrintLayer],
    motion: &Motion,
    volume: Volume,
    nozzle: f64,
    remaining: usize,
) -> Result<(), String> {
    let plate = &motion.bed;
    if plate.collisions().is_empty() {
        return Ok(());
    }
    let mut routes = Routes {
        plate,
        volume,
        margin: (nozzle * 0.1).max(0.05),
        spaces: HashMap::new(),
        effort: 20_000_000,
        remaining,
    };
    for (index, layer) in layers.iter_mut().enumerate() {
        let mut pulls = layer.retractions.clone();
        let mut events = pulls.iter_mut().peekable();
        let mut output = Vec::new();
        let mut copied = 0;
        let z = layer.z + motion.gcode.z_offset;
        for (j, step) in layer.steps() {
            let pull = events.next_if(|p| p.before == j);
            let lift = pull.as_ref().map_or(Lift::None, |p| p.lift);
            let m = &step[0];
            if m.extrude {
                let base = layer.z - layer.thickness - f64::from(m.extra_height);
                let line = Line::new(m.from, m.to);
                if let Some(k) = plate
                    .collisions()
                    .iter()
                    .position(|c| c.active(base, layer.z) && c.hits(&line, 0.5 * m.width - 1e-6))
                {
                    return Err(format!(
                        "{} sullo strato {} interseca il volume di collisione {}.",
                        m.role.label(),
                        index + 1,
                        k + 1
                    ));
                }
            }
            if !m.role.travel() && pull.is_none() {
                continue;
            }
            let lo = step.iter().take_while(|m| m.role == Role::Wipe).count();
            let legs = if m.role.travel() { &step[lo..] } else { &[] };
            let high = if lift == Lift::None {
                z
            } else {
                z + motion.retraction.hop
            };
            let mask = plate.mask(z, high);
            let replacement = routes
                .detour(legs, mask)
                .map_err(|e| format!("Strato {}. {e}", index + 1))?;
            if let Some(p) = pull {
                p.before = output.len() + (j - copied);
                // A slope follows the first leg. If it changed, lift
                // vertically instead of following the old (blocked) leg.
                if replacement.is_some() && matches!(lift, Lift::Slope { .. }) {
                    p.lift = Lift::Normal;
                }
                if let Lift::Spiral { center, .. } = lift {
                    let r = length(center, legs[0].from) + routes.margin;
                    let square = Rect::new(center.map(|x| x - r), center.map(|x| x + r));
                    if plate
                        .collisions()
                        .iter()
                        .any(|c| c.active(z, high) && c.bounds.intersects(&square))
                    {
                        p.lift = Lift::Normal;
                    }
                }
            }
            if let Some(via) = replacement {
                output.extend_from_slice(&layer.moves[copied..j + lo]);
                output.extend(via);
                copied = j + step.len();
            }
        }
        if copied != 0 {
            output.extend_from_slice(&layer.moves[copied..]);
            layer.moves = Moves(output.into());
        }
        layer.retractions = pulls;
    }
    Ok(())
}
