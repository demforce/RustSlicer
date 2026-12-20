//! Aligned seams on an isolated, repeated four-spoke junction. The
//! open walls and the loop have coincident seam candidates. Which wall
//! owns the hit depends on the order in which the candidates are visited.
use super::grid::{Cross, GRID, V, cap, cross_outline, miters, norm, projections, rounded};
use super::{Band, Choice, Mesh, Plan, Point2, Start, Track, angle, candidate_arms, key, length};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy)]
struct Site {
    point: Point2,
    ring: bool,
}

// Match the lower-median partition in OrcaSlicer's KDTreeIndirect.hpp.
// An unstable selection with a different pivot policy would change the
// order of equal coordinates. The third axis is constant in one layer.
fn partition(sites: &mut [Site], axis: usize, k: usize) {
    let coordinate = |p: Site| if axis == 2 { 0. } else { p.point[axis] };
    let (mut lo, mut hi) = (0, sites.len() - 1);
    while lo < hi {
        let middle = (lo + hi) / 2;
        for (i, j) in [(lo, middle), (lo, hi), (middle, hi)] {
            if coordinate(sites[i]) > coordinate(sites[j]) {
                sites.swap(i, j);
            }
        }
        if hi - lo <= 2 {
            break;
        }
        let pivot = coordinate(sites[middle]);
        sites.swap(middle, hi - 1);
        let (mut i, mut j) = (lo, hi - 1);
        loop {
            i += 1;
            while coordinate(sites[i]) < pivot {
                i += 1;
            }
            j -= 1;
            while i < j && coordinate(sites[j]) > pivot {
                j -= 1;
            }
            if i >= j {
                break;
            }
            sites.swap(i, j);
        }
        sites.swap(i, hi - 1);
        match k.cmp(&i) {
            std::cmp::Ordering::Less => hi = i - 1,
            std::cmp::Ordering::Greater => lo = i + 1,
            std::cmp::Ordering::Equal => break,
        }
    }
}

// Only exact ties matter. Visit both children in search order and
// collect the matching owners directly, without allocating a tree.
fn visit(sites: &mut [Site], axis: usize, emit: &mut impl FnMut(Site)) {
    if sites.is_empty() {
        return;
    }
    let middle = (sites.len() - 1) / 2;
    partition(sites, axis, middle);
    let (left, right) = sites.split_at_mut(middle);
    emit(right[0]);
    let next = (axis + 1) % 3;
    visit(left, next, emit);
    visit(&mut right[1..], next, emit);
}

// PerimeterGenerator visits the nearer neighboring tip after the
// loop. Compare on the same integer grid as the skeleton. At equal
// distances keep the clockwise order in which the spokes were built.
fn spoke_order(band: &Band, mesh: &Mesh, offset: Point2, arms: &[Track]) -> Option<[usize; 4]> {
    let oblique = !super::on_axis(arms[1].points[0], arms[1].points[1]);
    let Cross {
        points: p,
        entry: i,
        origin,
        ..
    } = cross_outline(band, mesh, offset, arms[1].points[0], oblique)?;
    if oblique {
        let opts = band.section.options;
        let width = opts.outer_width.unwrap_or(band.section.plan.0);
        let mut points = p;
        points.rotate_left(i);
        if let Some(order) =
            crate::walls::spoke_order(points, arms, origin, width, band.thickness, opts)
        {
            return Some(order);
        }
    }
    let v = miters(p);
    let opposite = cap(&p, &v, (i + 6) % 12);
    let prev = cap(&p, &v, (i + 9) % 12);
    let next = cap(&p, &v, (i + 3) % 12);
    for (point, k) in [(prev, 0), (next, 3), (opposite, 2), (cap(&p, &v, i), 1)] {
        let tip = V::from(arms[k].points[0]);
        if norm(origin + point / GRID - tip) > 0.0001 {
            return None;
        }
    }
    // Project the leading contact to the axis between the two tips.
    // Motion along the spoke during a transition is perpendicular to
    // this axis, so it need not be reconstructed for the comparison.
    let start = rounded(projections(&p, i)[0]);
    let adjacent = if norm(next - start) < norm(prev - start) {
        [3, 0]
    } else {
        [0, 3]
    };
    // A displaced crossing can bring the opposite tip inside both
    // adjacent ones. For this comparison use the actual transition end.
    let distance = |k: usize| length(arms[1].points[1], arms[k].points[0]);
    let [a, b] = adjacent;
    Some(if distance(2) < distance(0).min(distance(3)) {
        [1, 2, a, b]
    } else {
        [1, a, 2, b]
    })
}

// Each width change splits the extrusion into two paths sharing a
// candidate. Reversing the open paths above the base reverses both
// occurrences of each contact.
fn append(sites: &mut Vec<Site>, track: &Track, ring: bool, reverse: bool) {
    let first = sites.len();
    for (j, &point) in track.points.iter().enumerate() {
        let site = Site { point, ring };
        sites.push(site);
        if (1..track.widths.len()).contains(&j)
            && (track.widths[j] - track.widths[j - 1]).abs() > 1e-5
        {
            sites.push(site);
        }
    }
    if reverse {
        sites[first..].reverse();
    }
}

fn owners<const N: usize>(sites: &mut [Site], path: &Track, last: bool) -> [bool; N] {
    let mut owner = [None; N];
    visit(sites, 0, &mut |s| {
        for (hit, &v) in owner.iter_mut().zip(&path.points) {
            if s.point == v && (last || hit.is_none()) {
                *hit = Some(s.ring);
            }
        }
    });
    owner.map(|hit| hit.unwrap_or(true))
}

// A simplified hub may keep one flank sample per spoke between
// the four contacts. Larger rings need full visibility scoring.
const MAX_RING_EDGES: usize = 8;

fn anchor(path: &Track, arms: &[Track], order: [usize; 4], base: bool) -> bool {
    // Hub::plan emits the incoming pair first, then the opposite
    // pair. In the seam search the leading spoke precedes the loop.
    let mut sites = Vec::with_capacity(8 + 2 * path.widths.len());
    for i in order {
        append(&mut sites, &arms[i], false, base == (i == 1));
        if i == 1 {
            append(&mut sites, path, true, false);
        }
    }
    let ring = owners::<MAX_RING_EDGES>(&mut sites, path, base);
    let n = path.widths.len();
    if base {
        // place_seam takes the last equal-distance hit and stops at
        // two consecutive matches. Distinct spokes can never match.
        !ring[0] && !(0..n).any(|i| ring[i] && ring[(i + 1) % n])
    } else {
        // find_next_seam_in_layer keeps the first equal-distance hit.
        // A hit on the ring continues the leading spoke's seam string.
        ring[0]
    }
}

// One stitched turn and two separate spokes. On the plain side the
// two width changes give each contact two consecutive seam candidates.
// Only resolve this layout when the other side has one shared contact.
fn mixed(path: &Track, turn: &Track, far: &Track, near: &Track) -> Option<[usize; 2]> {
    let [_, entry, exit, _] = turn.points.as_slice() else {
        return None;
    };
    let [a, b, c, d, _] = path.points.as_slice() else {
        return None;
    };
    let [x, y, z, w] = path.widths.as_slice() else {
        return None;
    };
    if far.points.len() != 2
        || near.points.len() != 2
        || super::on_axis(far.points[0], far.points[1])
        || far.points[1] != *c
        || near.points[1] != *b
        || (*entry == *d) == (*exit == *a)
        || (x - y).abs() <= 1e-5
        || (y - z).abs() <= 1e-5
        || (z - w).abs() > 1e-5
    {
        return None;
    }
    // Traverse the free tips in travel order, starting at the loop exit.
    let first = if length(*a, near.points[0]) <= length(*a, far.points[0]) {
        1
    } else {
        2
    };
    let order = if first == 1 { [near, far] } else { [far, near] };
    Some([true, false].map(|base| {
        let mut sites = Vec::with_capacity(16);
        append(&mut sites, turn, false, !base);
        append(&mut sites, path, true, false);
        for arm in order {
            append(&mut sites, arm, false, !base);
        }
        let ring = owners::<4>(&mut sites, path, true);
        // Approximate the aligned seam string by the first free arm
        // when the stitched turn shares the start. Otherwise the first
        // duplicated contact wins if an open arm owns it, subject to
        // the adjacent contact on the base.
        if base && *exit == *a {
            first
        } else if !ring[1] && (!base || !ring[2]) {
            1
        } else {
            2
        }
    }))
}

pub(super) fn plan(bands: &VecDeque<Band>, mesh: &Mesh, offset: Point2) -> Option<Plan> {
    let section = &bands[0].section;
    let [paths] = section.walls.as_slice() else {
        return None;
    };
    let [path, arms @ ..] = paths.as_slice() else {
        return None;
    };
    let nozzle = section.options.nozzle;
    if !(3..=4).contains(&arms.len())
        || !(4..=MAX_RING_EDGES).contains(&path.widths.len())
        || !path.closed()
        || path.is_hole()
        || path.length() > 6. * nozzle
        || section.material.0.len() != 1
        || section.layout.is_some()
        || arms.iter().any(Track::closed)
        || bands.len() < 6
        || !bands
            .iter()
            .all(|b| std::rc::Rc::ptr_eq(section, &b.section))
    {
        return None;
    }
    let starts = if let [turn, far, near] = arms {
        // Restrict the shortcut to the same isolated cross outline as
        // the four-spoke case, with no placement or hole modifiers.
        cross_outline(&bands[0], mesh, offset, turn.points[0], false)?;
        mixed(path, turn, far, near)?.map(|i| Start::vertex(path, i))
    } else {
        if arms.iter().any(|a| a.points.len() != 2) || arms[1].points[1] != path.points[0] {
            return None;
        }
        // With no shared hit, rank the corners using the duplicated closing
        // endpoint. Every point on this prism is supported by the same wall.
        let turn = |i| angle(candidate_arms(path, i, nozzle, Some(0))).abs();
        // Keep the first corner in sweep order when the angles differ
        // by less than the grid uncertainty at the two ends of an arm.
        let mut corner = 0;
        let mut best = turn(0);
        for i in 1..path.widths.len() {
            let score = turn(i);
            if score > best + 2. / (GRID * nozzle) {
                corner = i;
                best = score;
            }
        }
        let order = spoke_order(&bands[0], mesh, offset, arms)?;
        [true, false].map(|base| {
            let i = if anchor(path, arms, order, base) {
                0
            } else {
                corner
            };
            Start::vertex(path, i)
        })
    };
    let k = key(0, path);
    Some(Plan {
        layers: (0..bands.len())
            .map(|z| BTreeMap::from([(k, Choice::Fixed(starts[usize::from(z != 0)]))]))
            .collect(),
        ..Plan::default()
    })
}
