//! Single and multiple-bead strategies for narrow features.
//! Coordinates in mm except at the Voronoi boundary (integer nanometres).
use crate::profile::Process;
use crate::{
    geometry::{self as geo, Path, Region, Shapes, distance, edges, project},
    slice::Point2,
};
use boostvoronoi::prelude::Builder;
use std::collections::BTreeMap;

pub(crate) struct Beads {
    pub line: Path,
    pub widths: Vec<f64>,
}

fn mix(a: Point2, b: Point2, t: f64) -> Point2 {
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}
fn segment_length(path: &Path) -> f64 {
    path.windows(2).map(|p| distance(p[0], p[1])).sum()
}

fn covered(line: &Path, shape: &Shapes) -> bool {
    let actual: f64 = geo::clip(std::slice::from_ref(line), shape)
        .iter()
        .map(segment_length)
        .sum();
    (segment_length(line) - actual).abs() < 0.0001
}

/// For a uniform band, choose an integral number of beads and share the
/// error symmetrically. Verify the last offset is inside the band everywhere.
pub(crate) fn band(region: &Region, w: f64, min: f64, config: Process) -> Option<Vec<Beads>> {
    if region.len() != 2 {
        return None;
    }
    let mut area = 0.;
    let mut length = 0.;
    for (a, b) in region.iter().flat_map(edges) {
        area += a[0] * b[1] - a[1] * b[0];
        length += distance(a, b);
    }
    let depth = area.abs() / length;
    let count = (depth / w).round() as usize;
    if count < 2 || count > 2 * config.walls as usize {
        return None;
    }
    let width = depth / count as f64;
    if width < min || width > config.bead_max * w {
        return None;
    }
    let shape = vec![region.clone()];
    // Reject broad pockets, off-centre holes and local pinch points.
    if !geo::inset(&shape, depth * 0.51).is_empty() {
        return None;
    }
    let allowed = geo::inset(&shape, width * 0.46);
    let outer = vec![vec![region[0].clone()]];
    let mut result = vec![];
    for i in 0..count {
        let mut paths = geo::inset(&outer, (i as f64 + 0.5) * width);
        if paths.len() != 1 || paths[0].len() != 1 {
            return None;
        }
        let mut line = paths.pop()?.pop()?;
        line.push(line[0]);
        if !covered(&line, &allowed) {
            return None;
        }
        result.push(Beads {
            widths: vec![width; line.len() - 1],
            line,
        });
    }
    Some(result)
}

/// Redistribute a changing cross-section along a strip. A change of bead
/// count closes the preceding run. Adjacent runs share the same end plane.
pub(crate) fn strip(region: &Region, w: f64, min: f64, config: Process) -> Option<Vec<Beads>> {
    if region.len() != 1 {
        return None;
    }
    let ring = &region[0];
    let (a, b) =
        edges(ring).max_by(|&(a, b), &(c, d)| distance(a, b).total_cmp(&distance(c, d)))?;
    let len = distance(a, b);
    let (u, v) = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
    let rotated: Path = ring
        .iter()
        .map(|[x, y]| [x * u + y * v, y * u - x * v])
        .collect();
    let [[left, lo], [right, hi]] = geo::bounds(&vec![vec![rotated.clone()]]);
    if right - left < 3. * (hi - lo) || hi - lo > 2.5 * config.walls as f64 * w {
        return None;
    }
    let n = ((right - left) / (w * 0.5)).ceil() as usize;
    if n < 3 || n * rotated.len() > 400_000 {
        return None;
    }
    let point = |x: f64, y: f64| [x * u - y * v, x * v + y * u];
    let mut slices = vec![];
    for i in 0..=n {
        let x = left + w * 0.5 + (right - left - w) * i as f64 / n as f64;
        let mut crossings = edges(&rotated)
            .filter(|(a, b)| (a[0] > x) != (b[0] > x))
            .map(|([x0, y0], [x1, y1])| y0 + (x - x0) * (y1 - y0) / (x1 - x0));
        let (y0, y1) = (crossings.next()?, crossings.next()?);
        let d = (y1 - y0).abs();
        if crossings.next().is_some() || d < min || d > 2. * config.walls as f64 * w {
            return None;
        }
        slices.push((x, y0.min(y1), d));
    }
    let mut paths = vec![];
    let mut previous = 0;
    for pair in slices.windows(2) {
        let depth = (pair[0].2 + pair[1].2) * 0.5;
        let count = if previous > 0 && (depth / w - previous as f64).abs() < 0.5 + config.hysteresis
        {
            previous
        } else {
            ((depth / w).round() as usize).max(1)
        };
        let count = count.max((depth / (config.bead_max * w)).ceil() as usize);
        let width = depth / count as f64;
        if count > 2 * config.walls as usize || width < min - 1e-5 {
            return None;
        }
        if count != previous {
            for j in 0..count {
                let (x, y, d) = pair[0];
                paths.push(Beads {
                    line: vec![point(x, y + (j as f64 + 0.5) * d / count as f64)],
                    widths: vec![],
                });
            }
            previous = count;
        }
        let start = paths.len() - count;
        for (j, bead) in paths[start..].iter_mut().enumerate() {
            let (x, y, d) = pair[1];
            bead.line
                .push(point(x, y + (j as f64 + 0.5) * d / count as f64));
            bead.widths.push(width);
        }
    }
    let shape = vec![region.clone()];
    if !paths.iter().all(|p| covered(&p.line, &shape)) {
        return None;
    }
    for path in paths.iter_mut().skip(1).step_by(2) {
        path.line.reverse();
        path.widths.reverse();
    }
    Some(paths)
}

type Key = [i64; 2];
fn key(p: Point2) -> Key {
    p.map(|v| (v * 1e5).round() as i64)
}

/// Walk the undirected primary Voronoi edges once, ending at junctions
/// rather than relying on iteration order. Remaining degree-two cycles
/// are closed annuli.
fn trails(segments: Vec<(Point2, Point2, f64)>, min_len: f64) -> Vec<Beads> {
    let mut pairs = std::collections::BTreeSet::new();
    let segments: Vec<_> = segments
        .into_iter()
        .filter(|&(p, q, _)| {
            let (a, b) = (key(p), key(q));
            a != b && pairs.insert((a.min(b), a.max(b)))
        })
        .collect();
    let mut incident = BTreeMap::<Key, Vec<usize>>::new();
    for (i, &(p, q, _)) in segments.iter().enumerate() {
        for pt in [p, q] {
            incident.entry(key(pt)).or_default().push(i)
        }
    }
    let mut used = vec![false; segments.len()];
    let mut paths = vec![];
    for cycle in [false, true] {
        for (start, list) in &incident {
            if (list.len() == 2) != cycle {
                continue;
            }
            for &first in list {
                if used[first] {
                    continue;
                }
                let (mut current, mut edge) = (*start, first);
                let mut path = Beads {
                    line: vec![],
                    widths: vec![],
                };
                while !used[edge] {
                    let (a, b, w) = segments[edge];
                    let (from, to) = if key(a) == current { (a, b) } else { (b, a) };
                    if path.line.is_empty() {
                        path.line.push(from)
                    }
                    path.line.push(to);
                    path.widths.push(w);
                    used[edge] = true;
                    current = key(to);
                    let next = &incident[&current];
                    if next.len() != 2 {
                        break;
                    }
                    edge = if next[0] == edge { next[1] } else { next[0] };
                }
                if segment_length(&path.line) >= min_len {
                    paths.push(path)
                }
            }
        }
    }
    paths
}

/// Voronoi cells refer back to the two generating boundary segments.
/// Filter corner bisectors and the exterior, and sample the local diameter
/// between opposite contacts. This also handles curved and forked tracks.
pub(crate) fn skeleton(region: &Region, w: f64, min: f64, config: Process) -> Vec<Beads> {
    let shape = vec![region.clone()];
    let [[x, y], [xx, yy]] = geo::bounds(&shape);
    let cutoff = w * config.feature - 1e-6;
    if (xx - x).min(yy - y) < cutoff {
        return vec![];
    }
    let boundary: Vec<_> = region.iter().flat_map(edges).collect();
    if boundary.len() > 2000 {
        return vec![];
    }
    // A diagonal sliver can have a large bounding box but no room for
    // even one medial disk. Reject it before quantization folds its two
    // sides onto each other and creates overlapping Voronoi sites.
    let twice_area = boundary
        .iter()
        .map(|(a, b)| (a[0] - x) * (b[1] - y) - (b[0] - x) * (a[1] - y))
        .sum::<f64>()
        .abs();
    if twice_area < std::f64::consts::FRAC_PI_2 * cutoff.powi(2)
        || geo::inset(&shape, cutoff * 0.49).is_empty()
    {
        return vec![];
    }
    const SCALE: f64 = 1e6;
    let sites: Vec<_> = boundary
        .iter()
        .map(|&(a, b)| [a[0], a[1], b[0], b[1]].map(|x| (x * SCALE).round() as i32))
        .collect();
    if sites.iter().any(|e| e[0..2] == e[2..4]) {
        return vec![];
    }
    let Ok(vd) = Builder::<i32>::default()
        .with_segments(&sites)
        .and_then(|b| b.build())
    else {
        return vec![];
    };
    let mut segments = vec![];
    let mut samples = 0;
    for e in vd.edges() {
        let Ok(twin) = e.twin() else { continue };
        if !e.is_primary() || twin.usize() < e.id().usize() {
            continue;
        }
        let Ok([x0, y0, x1, y1]) = vd.edge_as_line(e.id()) else {
            continue;
        };
        let (a, b) = ([x0 / SCALE, y0 / SCALE], [x1 / SCALE, y1 / SCALE]);
        let length = distance(a, b);
        if !length.is_finite() || length < 1e-5 || length > (xx - x).hypot(yy - y) + 1e-5 {
            continue;
        }
        let source = |edge| {
            vd.edge_get_cell(edge)
                .and_then(|id| vd.cell(id))
                .ok()
                .and_then(|cell| boundary.get(cell.source_index().usize()))
                .copied()
        };
        let (Some((p, q)), Some((r, s))) = (source(e.id()), source(twin)) else {
            continue;
        };
        let n = (length / (w * 0.35)).ceil() as usize;
        samples += n;
        if samples > 50000 {
            return vec![];
        }
        for j in 0..n {
            let at = |k: usize| mix(a, b, k as f64 / n as f64);
            let (from, to) = (at(j), at(j + 1));
            let m = mix(from, to, 0.5);
            let (l, h) = (project(m, p, q), project(m, r, s));
            let diameter = distance(m, l) + distance(m, h);
            if diameter < cutoff
                || diameter > w * (config.bead_max + 0.16)
                || distance(l, h) < 0.80 * diameter
                || !geo::contains(&shape, m)
            {
                continue;
            }
            segments.push((from, to, diameter.clamp(min, config.bead_max * w)));
        }
    }
    let mut paths = trails(segments, w * 0.25);
    paths.retain(|p| covered(&p.line, &shape));
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn taper_transitions_from_one_to_three_beads() {
        let r = vec![vec![[0., 0.], [12., 0.], [12., 1.16], [0., 0.30]]];
        let tracks = strip(&r, 0.4, 0.26, Process::default()).unwrap();
        assert_eq!(tracks.len(), 6);
        for b in tracks {
            assert_eq!(b.widths.len() + 1, b.line.len());
            assert!(b.widths.iter().all(|v| (0.26..=0.545).contains(v)));
        }
    }
    #[test]
    fn medial_axis_reaches_all_arms_of_a_fork() {
        let r = vec![vec![
            [0., 0.],
            [6., 0.],
            [6., 0.3],
            [3.15, 0.3],
            [3.15, 5.],
            [2.85, 5.],
            [2.85, 0.3],
            [0., 0.3],
        ]];
        let tracks = skeleton(&r, 0.4, 0.26, Process::default());
        for target in [[0.15, 0.15], [5.85, 0.15], [3., 4.85]] {
            assert!(
                tracks
                    .iter()
                    .flat_map(|b| &b.line)
                    .any(|&p| distance(p, target) < 0.2)
            );
        }
        assert!(
            tracks
                .iter()
                .flat_map(|b| &b.line)
                .all(|&p| geo::contains(&vec![r.clone()], p))
        );
    }
    #[test]
    fn curved_track_does_not_cross_the_bore() {
        let arc = |radius: f64, i: usize| {
            let t = i as f64 * std::f64::consts::PI / 40.;
            [radius * t.cos(), radius * t.sin()]
        };
        let r = vec![
            (0..=40)
                .map(|i| arc(5., i))
                .chain((0..=40).rev().map(|i| arc(4.7, i)))
                .collect(),
        ];
        let tracks = skeleton(&r, 0.4, 0.26, Process::default());
        let len: f64 = tracks.iter().map(|b| segment_length(&b.line)).sum();
        assert!(len > 14. && len < 16., "{len}");
        assert!(
            tracks
                .iter()
                .flat_map(|b| &b.line)
                .all(|&p| (4.75..4.95).contains(&distance(p, [0., 0.])))
        );
    }
    #[test]
    fn tiny_sliver_is_not_a_supported_wall() {
        assert!(
            skeleton(
                &vec![vec![[0., 0.], [1., 0.], [0.5, 0.02]]],
                0.4,
                0.26,
                Process::default()
            )
            .is_empty()
        );
    }
    #[test]
    fn diagonal_offset_residue_has_no_printable_medial_disk() {
        // Both XY spans exceed the cutoff, but the strip is sub-micron.
        let sliver = vec![vec![
            [124.396, 119.883],
            [124.190, 119.894],
            [126.125, 119.786],
            [125.910, 119.798],
        ]];
        assert!(skeleton(&sliver, 0.42, 0.273, Process::default()).is_empty());
    }
    #[test]
    fn cyclic_tracks_are_closed_exactly_once() {
        let r = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        let paths = trails(edges(&r).map(|(a, b)| (a, b, 0.4)).collect(), 0.1);
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].line.len(), 5);
        assert_eq!(paths[0].line.first(), paths[0].line.last());
    }
}

#[test]
fn no_fattening_of_offset_residues() {
    let r = vec![vec![[0., 0.], [2., 0.], [2., 0.12], [0., 0.12]]];
    assert!(skeleton(&r, 0.4, 0.26, Process::default()).is_empty());
}
