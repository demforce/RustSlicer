//! Medial paths between opposing contour edges. All Voronoi inputs use the
//! same integer grid as the mesh sectioner. No tessellation of the whole bed.
use crate::slice::Point2;
use boostvoronoi::prelude::*;
use geo::{Area, Contains, Distance, Euclidean, Line, Polygon};
use i_overlay::{
    core::{fill_rule::FillRule, simplify::Simplify},
    i_float::int::point::IntPoint,
};
use std::collections::BTreeMap;

const SCALE: f64 = 1_000_000.;
type Key = [i32; 2];
fn key(p: Point2) -> Key {
    p.map(|x| (x * SCALE).round() as i32)
}
fn point(k: Key) -> Point2 {
    k.map(|x| f64::from(x) / SCALE)
}
pub(crate) fn length(a: Point2, b: Point2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
pub(crate) fn mix(a: Point2, b: Point2, t: f64) -> Point2 {
    std::array::from_fn(|i| a[i] + t * (b[i] - a[i]))
}

#[derive(Debug, Clone)]
pub(crate) struct Track {
    pub points: Vec<Point2>,
    pub widths: Vec<f64>,
}
impl Track {
    pub fn uniform(points: Vec<Point2>, width: f64) -> Self {
        Self {
            widths: vec![width; points.len() - 1],
            points,
        }
    }
    pub fn length(&self) -> f64 {
        self.points.windows(2).map(|p| length(p[0], p[1])).sum()
    }
    /// Only open, single-bead paths are subject to Arachne's length filter.
    pub fn keep_open_wall(&self, factor: f64, correction: f64) -> bool {
        if self.closed() || factor == 0. {
            return true;
        }
        // Orca measures its short-line cutoff in bead pitches. The
        // comparison includes the chord between the two open ends, but
        // that chord must never be added to the deposited path.
        let min_width = self.widths.iter().copied().fold(f64::INFINITY, f64::min);
        let chord = length(self.points[0], *self.points.last().unwrap());
        self.length() + chord + 1e-6 >= factor * (min_width - correction)
    }
    pub fn ramp(&mut self, b: Point2, w: f64, v: f64) {
        self.ramp_steps(b, w, v, ((w - v).abs() / 0.05).ceil() as usize);
    }
    // Preserve exact multiples of the 0.05 mm flow step when the
    // endpoints are known in integer grid units.
    pub fn ramp_steps(&mut self, b: Point2, w: f64, v: f64, steps: usize) {
        let a = *self.points.last().unwrap();
        let steps = steps.clamp(1, 64);
        for k in 0..steps {
            self.points.push(if k + 1 == steps {
                b
            } else {
                mix(a, b, (k + 1) as f64 / steps as f64)
            });
            // Match Orca's conservative flow at the wider end of
            // each short transition, independent of path direction.
            let end = if w > v { k } else { k + 1 };
            self.widths.push(w + (v - w) * end as f64 / steps as f64);
        }
    }
    pub fn reverse(&mut self) {
        self.points.reverse();
        self.widths.reverse();
    }
    pub fn is_hole(&self) -> bool {
        self.closed()
            && self
                .points
                .windows(2)
                .map(|p| p[0][0] * p[1][1] - p[1][0] * p[0][1])
                .sum::<f64>()
                < 0.
    }
    pub fn closed(&self) -> bool {
        self.points.first() == self.points.last()
    }
}

// A sliver along a recovered rib can collapse when snapped to the
// Voronoi grid. Cancel overlapping edges *on that grid* before submitting
// sites. The sweep requires segments to meet only at shared endpoints.
fn segment_sites(poly: &Polygon) -> Vec<[i32; 4]> {
    let contours: Vec<Vec<IntPoint>> = std::iter::once(poly.exterior())
        .chain(poly.interiors())
        .map(|ring| {
            ring.lines()
                .map(|line| {
                    let [x, y] = key(line.start.into());
                    IntPoint::new(x, y)
                })
                .collect()
        })
        .collect();
    let mut sites = Vec::new();
    for ring in contours
        .simplify(FillRule::EvenOdd, Default::default())
        .into_iter()
        .flatten()
    {
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            if a != b {
                sites.push([a.x, a.y, b.x, b.y]);
            }
        }
    }
    sites
}

pub(crate) fn skeleton(
    poly: &Polygon,
    min: f64,
    max: f64,
    floor: f64,
    inset: f64,
    min_length: f64,
) -> Result<Vec<Track>, String> {
    // Boolean operations can leave near-collinear splinters. A disk of
    // the minimum diameter must fit before a medial site can be usable.
    if poly.unsigned_area() < std::f64::consts::FRAC_PI_4 * min.max(1e-5).powi(2) {
        return Ok(Vec::new());
    }
    let sites = segment_sites(poly);
    if sites.is_empty() {
        return Ok(Vec::new());
    }
    let failure = |_: BvError| "Impossibile calcolare l'asse mediano.".to_owned();
    let diagram = Builder::<i32>::default()
        .with_segments(sites.iter())
        .map_err(failure)?
        .build()
        .map_err(failure)?;
    let mut graph = BTreeMap::<Key, Vec<Key>>::new();
    let mut widths = BTreeMap::<Key, f64>::new();
    for e in diagram.edges() {
        let twin = e.twin().map_err(failure)?;
        if !e.is_primary() || e.id().usize() > twin.usize() {
            continue;
        }
        let (Some(a), Some(b)) = (e.vertex0(), diagram.edge(twin).map_err(failure)?.vertex0())
        else {
            continue;
        };
        let vertex = |i| {
            diagram
                .vertex(i)
                .map(|p| [p.x() / SCALE, p.y() / SCALE])
                .map_err(failure)
        };
        let (a, b) = (vertex(a)?, vertex(b)?);
        if length(a, b) < 1e-6 {
            continue;
        }
        let cell = diagram.cell(e.cell().map_err(failure)?).map_err(failure)?;
        let [x, y, u, v] = sites[cell.source_index().usize()];
        let site = Line::new(point([x, y]), point([u, v]));
        let diameter = |p: Point2| 2. * Euclidean.distance(&geo::Point::from(p), &site);
        let (da, db) = (diameter(a), diameter(b));
        // Exclude the short rays to convex corners. Keep shallow wedges.
        if da.min(db) < 1e-6 && (da - db).abs() > 0.7 * length(a, b) {
            continue;
        }
        if da.max(db) < min - 1e-6 || da.min(db) > max + 1e-6 {
            continue;
        }
        let (mut lo, mut hi) = (0., 1.);
        if (db - da).abs() > 1e-7 {
            let (s, t) = ((min - da) / (db - da), (max - da) / (db - da));
            lo = s.min(t).max(0.);
            hi = s.max(t).min(1.);
        }
        if hi <= lo {
            continue;
        }
        let (start, end) = (mix(a, b, lo), mix(a, b, hi));
        let (i, j) = (key(start), key(end));
        if i == j || !poly.contains(&Line::new(point(i), point(j))) {
            continue;
        }
        graph.entry(i).or_default().push(j);
        graph.entry(j).or_default().push(i);
        for (k, t) in [(i, lo), (j, hi)] {
            widths
                .entry(k)
                .or_insert((da + t * (db - da) - inset).max(floor));
        }
    }
    // Trace maximal chains from tips and junctions first, then closed cycles.
    let mut starts: Vec<_> = graph.keys().copied().collect();
    starts.sort_by_key(|k| graph[k].len() == 2);
    let mut paths = Vec::new();
    for start in starts {
        while !graph[&start].is_empty() {
            let mut here = start;
            let mut path = Track {
                points: vec![point(start)],
                widths: vec![],
            };
            while let Some(next) = graph.get_mut(&here).unwrap().pop() {
                let adjacent = graph.get_mut(&next).unwrap();
                let index = adjacent.iter().position(|&n| n == here).unwrap();
                adjacent.swap_remove(index);
                path.ramp(point(next), widths[&here], widths[&next]);
                here = next;
                if here == start || adjacent.len() != 1 {
                    break;
                }
            }
            if path.length() >= min_length {
                paths.push(path);
            }
        }
    }
    Ok(paths)
}

/// At a T junction the main bead can already cover the entire centreline
/// of a short spur. Extending both ends of that spur onto the adjacent
/// perimeter would send the nozzle back and forth over the same spot.
pub(crate) fn remove_covered_spurs(paths: &mut Vec<Track>) {
    if paths.len() < 2 {
        return;
    }
    let mut through = BTreeMap::new();
    for path in paths.iter() {
        let span = path.length();
        for (i, pair) in path.widths.windows(2).enumerate() {
            let radius = 0.5 * pair[0].min(pair[1]);
            if span > radius {
                through.insert(key(path.points[i + 1]), radius);
            }
        }
    }
    paths.retain(|path| {
        path.closed()
            || [path.points[0], *path.points.last().unwrap()]
                .iter()
                .all(|&end| {
                    through
                        .get(&key(end))
                        .is_none_or(|&radius| path.length() > radius)
                })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_grid_spikes_cancel_before_the_voronoi_sweep() {
        let rib = Polygon::new(
            geo::LineString::from(vec![
                (18.74999999, 18.75),
                (18.74999999, 10.416667),
                (18.75, 10.416667),
                (18.75, 14.427084),
                (27.083333, 14.427084),
                (27.083333, 14.739583),
                (18.75, 14.739583),
                (18.75, 18.75),
            ]),
            vec![],
        );
        assert_eq!(segment_sites(&rib).len(), 4);
        let paths = skeleton(&rib, 0.1, 1., 0.34, 0., 0.).unwrap();
        assert_eq!(paths.len(), 1);
        assert!((paths[0].length() - 8.020833).abs() < 0.000002);
    }

    #[test]
    fn only_trim_spurs_inside_the_through_bead() {
        let mut paths = vec![
            Track::uniform(vec![[0., 0.], [1., 0.], [2., 0.]], 0.4),
            Track::uniform(vec![[1., 0.15], [1., 0.]], 0.4),
            Track::uniform(vec![[1., 0.], [1., -0.21]], 0.4),
            Track::uniform(vec![[4., 0.], [4.1, 0.]], 0.4),
        ];
        remove_covered_spurs(&mut paths);
        assert_eq!(paths.len(), 3);
        assert_eq!(paths[1].points[1], [1., -0.21]);
        assert_eq!(paths[2].points[0], [4., 0.]);
    }
}
