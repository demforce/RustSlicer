//! Rings in the slicer are closed. i_overlay canonicalizes them into open
//! counterclockwise shells followed by clockwise holes.
use crate::slice::Point2;
use i_overlay::{
    core::{fill_rule::FillRule, overlay_rule::OverlayRule},
    float::{clip::FloatClip, simplify::SimplifyShape, single::SingleFloatOverlay},
    mesh::{
        outline::offset::OutlineOffset,
        style::{LineJoin, OutlineStyle},
    },
    string::clip::ClipRule,
};

pub type Path = Vec<Point2>;
pub type Region = Vec<Path>;
pub type Shapes = Vec<Region>;

pub fn normalize(paths: &[Path]) -> Shapes {
    paths.simplify_shape(FillRule::NonZero)
}
pub fn inset(shapes: &Shapes, amount: f64) -> Shapes {
    if shapes.is_empty() {
        return vec![];
    }
    shapes.outline(&OutlineStyle::new(-amount).line_join(LineJoin::Miter(0.5)))
}
/// Seal gaps narrower than twice the configured radius (morphological
/// closing). Intersecting offsets are merged before eroding back.
pub fn close_gaps(area: &Shapes, radius: f64) -> Shapes {
    if radius <= 0. || area.is_empty() {
        return area.clone();
    }
    let round = |d| OutlineStyle::new(d).line_join(LineJoin::Round(0.20));
    let expanded = area.outline(&round(radius));
    let closed = expanded.outline(&round(-radius));
    // Keep only significant additions. Overlaying two nearly coincident
    // boundaries directly can create isolated sub-micron slivers.
    let additions: Shapes = difference(&closed, area)
        .into_iter()
        .filter(|region| {
            let area2 = edges(&region[0])
                .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
                .sum::<f64>();
            area2.abs() > radius * radius * 2.
        })
        .collect();
    if additions.is_empty() {
        return area.clone();
    }
    let result = area.overlay(&additions, OverlayRule::Union, FillRule::NonZero);
    if result.len() > area.len() {
        area.clone()
    } else {
        result
    }
}
pub fn difference(a: &Shapes, b: &Shapes) -> Shapes {
    if a.is_empty() || b.is_empty() {
        return a.clone();
    }
    a.overlay(b, OverlayRule::Difference, FillRule::NonZero)
}
pub fn intersection(a: &Shapes, b: &Shapes) -> Shapes {
    if a.is_empty() || b.is_empty() {
        return vec![];
    }
    a.overlay(b, OverlayRule::Intersect, FillRule::NonZero)
}
pub fn clip(lines: &[Path], area: &Shapes) -> Vec<Path> {
    if area.is_empty() || lines.is_empty() {
        return vec![];
    }
    lines.clip_by(
        area,
        FillRule::NonZero,
        ClipRule {
            invert: false,
            boundary_included: true,
        },
    )
}
pub fn bounds(area: &Shapes) -> [Point2; 2] {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in area.iter().flatten().flatten() {
        for j in 0..2 {
            lo[j] = lo[j].min(p[j]);
            hi[j] = hi[j].max(p[j]);
        }
    }
    [lo, hi]
}
pub fn distance(a: Point2, b: Point2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
pub fn edges(path: &Path) -> impl Iterator<Item = (Point2, Point2)> + '_ {
    path.iter()
        .copied()
        .zip(path.iter().copied().cycle().skip(1))
}
pub fn contains(area: &Shapes, [x, y]: Point2) -> bool {
    area.iter()
        .flatten()
        .flat_map(edges)
        .fold(false, |inside, ([a, b], [c, d])| {
            inside ^ ((b > y) != (d > y) && x < a + (c - a) * (y - b) / (d - b))
        })
}

// A narrow annulus needs one bead, not two overlapping perimeters.
// For a constant-thickness band 2A/P is its width. Reject nonuniform
// candidates if any part of the resulting centreline leaves the material.
pub fn thin_path(region: &Region, min: f64, max: f64) -> Option<(Path, f64)> {
    let mut area2 = 0.;
    let mut perimeter = 0.;
    for (a, b) in region.iter().flat_map(edges) {
        area2 += a[0] * b[1] - a[1] * b[0];
        perimeter += distance(a, b);
    }
    let shape = vec![region.clone()];
    let (path, width) = match region.len() {
        2 => {
            let width = area2.abs() / perimeter;
            if !(min - 1e-5..=max).contains(&width) {
                return None;
            }
            let mut center = inset(&vec![vec![region[0].clone()]], width / 2.);
            if center.len() != 1 {
                return None;
            }
            let mut path = center.pop()?.pop()?;
            path.push(path[0]);
            (path, width)
        }
        1 if region[0].len() == 4 => {
            let p = &region[0];
            let j = usize::from(distance(p[0], p[1]) < distance(p[1], p[2]));
            let mid = |i: usize| std::array::from_fn(|k| (p[i % 4][k] + p[(i + 1) % 4][k]) * 0.5);
            let width = distance(p[j + 1], p[j + 2]);
            if (width - distance(p[(j + 3) % 4], p[j])).abs() > 1e-5 {
                return None;
            }
            let (a, b): (Point2, Point2) = (mid(j + 1), mid(j + 3));
            let t = width * 0.5 / distance(a, b);
            if t >= 0.5 || !(min - 1e-5..=max).contains(&width) {
                return None;
            }
            let at = |s: f64| std::array::from_fn(|i| a[i] + s * (b[i] - a[i]));
            (vec![at(t), at(1. - t)], width)
        }
        _ => return None,
    };
    let allowed = inset(&shape, width * 0.47);
    if allowed.is_empty() {
        return None;
    }
    let outside = path.clip_by(
        &allowed,
        FillRule::NonZero,
        ClipRule {
            invert: true,
            boundary_included: false,
        },
    );
    (outside.is_empty()).then_some((path, width))
}

/// Sample a tapered, unbranched strip in coordinates along its longest edge.
/// A second interval means a fork or a hole, which needs a different strategy.
pub fn tapered(region: &Region, min: f64, max: f64) -> Option<(Path, Vec<f64>)> {
    if region.len() != 1 {
        return None;
    }
    let ring = &region[0];
    let (a, b) =
        edges(ring).max_by(|&(a, b), &(c, d)| distance(a, b).total_cmp(&distance(c, d)))?;
    let len = distance(a, b);
    let (c, s) = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
    let rotated: Path = ring
        .iter()
        .map(|&[x, y]| [x * c + y * s, y * c - x * s])
        .collect();
    let lo = rotated.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let hi = rotated
        .iter()
        .map(|p| p[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let n = ((hi - lo) / min).ceil() as usize;
    if n < 3 || n * rotated.len() > 1_000_000 {
        return None;
    }
    let mut path = vec![];
    let mut widths = vec![];
    let mut prev = None;
    for i in 0..=n {
        let x = lo + min * 0.5 + (hi - lo - min) * i as f64 / n as f64;
        let mut crossings = edges(&rotated)
            .filter(|(a, b)| (a[0] > x) != (b[0] > x))
            .map(|([u, v], [p, q])| v + (x - u) * (q - v) / (p - u));
        let (y0, y1) = (crossings.next()?, crossings.next()?);
        let width = (y1 - y0).abs();
        if crossings.next().is_some() || width > max {
            return None;
        }
        if width < min - 1e-5 {
            if path.is_empty() {
                continue;
            }
            break;
        }
        let y = (y0 + y1) / 2.;
        path.push([c * x - s * y, s * x + c * y]);
        if let Some(last) = prev {
            widths.push((last + width) * 0.5)
        }
        prev = Some(width);
    }
    if path.len() < 2 {
        return None;
    }
    let shape = vec![region.clone()];
    let inside = inset(&shape, min * 0.46);
    if inside.is_empty()
        || !path
            .clip_by(
                &inside,
                FillRule::NonZero,
                ClipRule {
                    invert: true,
                    boundary_included: false,
                },
            )
            .is_empty()
    {
        return None;
    }
    Some((path, widths))
}

pub fn project(p: Point2, a: Point2, b: Point2) -> Point2 {
    let (u, v) = (b[0] - a[0], b[1] - a[1]);
    let len = u * u + v * v;
    if len == 0. {
        return a;
    }
    let t = (((p[0] - a[0]) * u + (p[1] - a[1]) * v) / len).clamp(0., 1.);
    [a[0] + u * t, a[1] + v * t]
}
fn sq_distance(p: Point2, q: Point2) -> f64 {
    (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)
}

/// Iterative Douglas-Peucker over both halves of a closed ring.
/// Give up on pathological inputs rather than doing quadratic work.
pub(crate) fn simplify_ring(ring: &Path, error: f64) -> Path {
    let n = ring.len();
    if n < 6 {
        return ring.clone();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    let mut stack = vec![(0, n)];
    let mut scans = 0;
    while let Some((i, j)) = stack.pop() {
        scans += j - i;
        if scans > 64 * n {
            return ring.clone();
        }
        let mut worst = error * error;
        let mut index = None;
        let (a, b) = (ring[i], ring[j % n]);
        for (k, &p) in ring.iter().enumerate().take(j).skip(i + 1) {
            let d = sq_distance(project(p, a, b), p);
            if d > worst {
                worst = d;
                index = Some(k);
            }
        }
        if let Some(k) = index {
            keep[k] = true;
            stack.extend([(i, k), (k, j)]);
        }
    }
    let path: Path = ring
        .iter()
        .zip(keep)
        .filter_map(|(&p, keep)| keep.then_some(p))
        .collect();
    if path.len() < 3 { ring.clone() } else { path }
}

/// Keep topology and winding intact. If simplification creates intersections,
/// removes an island or opens a hole, use the unsimplified section.
pub(crate) fn compact(area: Shapes, error: f64) -> Shapes {
    if !area.iter().flatten().any(|r| r.len() > 12) {
        return area;
    }
    let reduced: Shapes = area
        .iter()
        .map(|region| region.iter().map(|r| simplify_ring(r, error)).collect())
        .collect();
    let signature = |shapes: &Shapes| {
        let mut sizes = shapes
            .iter()
            .map(|region| {
                let mut s = region.iter().map(Vec::len).collect::<Vec<_>>();
                s[1..].sort_unstable();
                s
            })
            .collect::<Vec<_>>();
        sizes.sort_unstable();
        sizes
    };
    let normalized = reduced.simplify_shape(FillRule::NonZero);
    if signature(&normalized) == signature(&reduced) {
        reduced
    } else {
        area
    }
}

pub(crate) fn regular_ring(ring: &Path) -> bool {
    let [lo, hi] = bounds(&vec![vec![ring.clone()]]);
    let center = [(hi[0] + lo[0]) * 0.5, (hi[1] + lo[1]) * 0.5];
    let radius = distance(center, ring[0]);
    ring.iter()
        .all(|p| (distance(center, *p) - radius).abs() < 0.001)
}

/// Use facet centres on smooth convex arcs. Bound the chord error, retain
/// sharp corners and leave concave boundaries and hole clearances alone.
pub(crate) fn facet_centres(ring: &Path, width: f64) -> Path {
    let n = ring.len();
    if n < 12 {
        return ring.clone();
    }
    let mid = |a: Point2, b: Point2| [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
    let mut result = Vec::with_capacity(n);
    let mut chord = vec![false; n];
    for i in 0..n {
        let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        let (u, v) = (distance(a, b), distance(b, c));
        let turn = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        let dot = (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]);
        chord[i] = turn > 0.
            && dot > 0.
            && turn <= dot * 20_f64.to_radians().tan()
            && u.max(v) <= 4. * width
            && u.min(v) >= u.max(v) * 0.20
            && distance(b, project(b, mid(a, b), mid(b, c))) <= (0.03 * width).min(0.012);
    }
    for i in 0..n {
        if !chord[i] {
            result.push(ring[i]);
        }
        let j = (i + 1) % n;
        if chord[i] || chord[j] {
            result.push(mid(ring[i], ring[j]));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curved_end_is_smoothed_locally_without_cutting_square_corners() {
        let arc = (0..=48).map(|i| {
            let t = i as f64 * std::f64::consts::PI / 48.;
            [10. * t.cos(), 10. * t.sin()]
        });
        let ring: Path = arc.chain([[-10., -4.], [10., -4.]]).collect();
        let smoothed = facet_centres(&ring, 0.4);
        assert!(smoothed.contains(&[-10., -4.]) && smoothed.contains(&[10., -4.]));
        assert!(!smoothed.contains(&ring[24]));
        for p in ring {
            assert!(edges(&smoothed).any(|(a, b)| distance(p, project(p, a, b)) <= 0.012));
        }
    }
}
