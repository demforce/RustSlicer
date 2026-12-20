//! Where refinement stops, a chord can end on a coarser one. Bond such
//! T junctions before handing the free perimeter ends to the anchor planner.
use geo::{
    Coord, Intersects, Line, LineString, MultiLineString, Polygon,
    line_intersection::{LineIntersection, line_intersection},
};
use rstar::{RTree, RTreeObject, primitives::GeomWithData};

type Index = RTree<GeomWithData<Line, usize>>;

fn length(v: Coord) -> f64 {
    v.x.hypot(v.y)
}
fn dot(a: Coord, b: Coord) -> f64 {
    a.x * b.x + a.y * b.y
}
fn cross(a: Coord, b: Coord) -> f64 {
    a.x * b.y - a.y * b.x
}

fn joint(index: &Index, point: Coord, own: usize) -> Option<usize> {
    index
        .locate_within_distance(point.into(), 1e-6)
        .filter(|s| {
            let l = s.geom();
            s.data != own
                && length(point - l.start) > 0.0012
                && length(point - l.end) > 0.0012
                && dot(point - l.start, l.delta()) > 0.
                && dot(point - l.end, l.delta()) < 0.
        })
        .map(|s| s.data)
        .min()
}

struct Tip {
    support: usize,
    row: usize,
    end: usize,
    side: bool,
    at: f64,
    turn: Coord,
}

fn room(index: &Index, tip: &Tip, direction: Coord, wanted: f64, trim: f64) -> f64 {
    let edge = Line::new(tip.turn, tip.turn + direction * (wanted + 1.16 * trim));
    let mut available = wanted;
    for obstacle in index.locate_in_envelope_intersecting(&edge.envelope()) {
        if obstacle.data == tip.row {
            continue;
        }
        let line = *obstacle.geom();
        match line_intersection(edge, line) {
            Some(LineIntersection::SinglePoint { intersection, .. }) => {
                let mut d = dot(direction, intersection - tip.turn);
                if obstacle.data != usize::MAX {
                    d -= trim * cross(direction, line.delta()).abs()
                        / length(line.delta()).max(1e-9);
                }
                available = available.min(d.max(0.));
            }
            Some(LineIntersection::Collinear { .. }) => return 0.,
            None => (),
        }
    }
    available
}

pub(super) fn bond(
    clipped: MultiLineString,
    mask: &Polygon,
    bead: f64,
    anchor: f64,
    limit: f64,
) -> MultiLineString {
    if clipped.0.len() < 2 {
        return clipped;
    }
    let lines: Vec<_> = clipped
        .iter()
        .filter_map(|row| {
            let line = Line::new(*row.0.first()?, *row.0.last()?);
            (length(line.delta()) > 0.0001).then_some(line)
        })
        .collect();
    let mut index = Index::bulk_load(
        lines
            .iter()
            .enumerate()
            .map(|(i, &l)| GeomWithData::new(l, i))
            .collect(),
    );
    let mut ends: Vec<_> = lines.iter().map(|l| [l.start, l.end]).collect();
    let mut dropped = vec![false; lines.len()];
    let mut tips = vec![];
    let offset = 0.81 * bead;
    let trim = 0.375 * bead;
    let sine = 3_f64.sqrt() * 0.5;
    for (row, line) in lines.iter().enumerate() {
        let supports = ends[row].map(|p| joint(&index, p, row));
        let n = supports.iter().flatten().count();
        if n == 0 {
            continue;
        }
        let min = offset * (n as f64 / sine + if n == 2 { 0.5 } else { 1.5 }) + 0.0001;
        let size = length(line.delta());
        if size < min {
            dropped[row] = true;
            continue;
        }
        for (end, support) in supports.into_iter().enumerate() {
            let Some(support) = support else { continue };
            let p = ends[row][end];
            let unit = (ends[row][end ^ 1] - p) * (1. / size);
            if size <= min + offset {
                ends[row][end] = p + unit * (trim / sine);
            } else if limit > 0.0001 {
                let base = lines[support];
                let axis = base.delta() * (1. / length(base.delta()));
                let side = cross(axis, unit);
                if side.abs() < 0.5 {
                    continue;
                }
                let distance = (offset * side.signum() - cross(axis, p - base.start)) / side;
                tips.push(Tip {
                    support,
                    row,
                    end,
                    side: side > 0.,
                    at: dot(p - base.start, axis),
                    turn: p + unit * distance,
                });
            }
        }
    }
    tips.retain(|t| !dropped[t.support]);
    let mut bonds = vec![];
    if !tips.is_empty() {
        for edge in std::iter::once(mask.exterior())
            .chain(mask.interiors())
            .flat_map(|ring| ring.lines())
        {
            index.insert(GeomWithData::new(edge, usize::MAX));
        }
        tips.sort_unstable_by(|a, b| {
            (a.support, a.side)
                .cmp(&(b.support, b.side))
                .then_with(|| a.at.total_cmp(&b.at))
        });
        let mut used = vec![false; tips.len()];
        for (i, t) in tips.iter().enumerate() {
            if used[i] {
                continue;
            }
            if let Some(other) = tips.get(i + 1)
                && t.support == other.support
                && t.side == other.side
                && length(other.turn - t.turn) <= limit
            {
                let edge = Line::new(t.turn, other.turn);
                if !index
                    .locate_in_envelope_intersecting(&edge.envelope())
                    .any(|l| l.data != t.row && l.data != other.row && edge.intersects(l.geom()))
                {
                    ends[t.row][t.end] = t.turn;
                    ends[other.row][other.end] = other.turn;
                    used[i + 1] = true;
                    bonds.push(LineString(vec![t.turn, other.turn]));
                    index.insert(GeomWithData::new(edge, lines.len()));
                    continue;
                }
            }
            if anchor > 0.0001 {
                let wall = lines[t.support].delta();
                let axis = wall * (1. / length(wall));
                let forward = room(&index, t, axis, anchor, trim);
                let back = if forward < anchor - 0.0001 {
                    room(&index, t, axis * (-1.), anchor, trim)
                } else {
                    0.
                };
                let distance = if forward > back { forward } else { -back };
                if distance.abs() > 0.0001 {
                    ends[t.row][t.end] = t.turn;
                    let end = t.turn + axis * distance;
                    bonds.push(LineString(vec![t.turn, end]));
                    index.insert(GeomWithData::new(Line::new(t.turn, end), lines.len()));
                }
            }
        }
    }
    let mut paths: Vec<_> = ends
        .into_iter()
        .zip(dropped)
        .filter(|(_, drop)| !drop)
        .map(|([a, b], _)| LineString(vec![a, b]))
        .collect();
    paths.extend(bonds);
    MultiLineString(paths)
}
