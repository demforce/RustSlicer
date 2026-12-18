//! Reinforce overhanging infill from its supported side. The wall plan is
//! layer-local: identical sections above different supports must not share it.
use super::{Band, EPS, LIMIT, Paths, Region, tops::clip_wall};
use crate::{
    bridge::{Bead, Mask},
    dimensions::clean_offset,
    job::Role,
    medial::{Track, length, skeleton},
    slice::Point2,
    walls::inset,
};
use geo::{Area, BooleanOps, Contains, ConvexHull, Line, MultiLineString, MultiPolygon};

pub(super) struct Extra {
    pub fill: Region,
    pub claimed: Region,
    paths: Vec<Track>,
    width: f64,
}

// Minimize the total projection of floating edges onto the normal to
// a candidate bridge. With undirected edges sorted by angle, the cross
// products have one sign change. Prefix sums avoid a quadratic search.
fn unsupported_ends(lines: &MultiLineString) -> f64 {
    let mut edges = Vec::new();
    let mut total = [0., 0.];
    for edge in lines.iter().flat_map(|ring| ring.lines()) {
        let d = edge.delta();
        let (x, y) = if d.y < 0. || d.y == 0. && d.x < 0. {
            (-d.x, -d.y)
        } else {
            (d.x, d.y)
        };
        let len = x.hypot(y);
        if len <= EPS {
            continue;
        }
        edges.push((y.atan2(x), x, y, len));
        total[0] += x;
        total[1] += y;
    }
    edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut best = f64::INFINITY;
    for (_, x, y, len) in edges {
        best = best.min((x * total[1] - y * total[0]).abs() / len);
        total[0] -= 2. * x;
        total[1] -= 2. * y;
    }
    if best.is_finite() { best } else { 0. }
}

fn bridgeable(span: &Region, land: &Region, supported: &Region) -> bool {
    if land.0.is_empty()
        || span.difference(&land.convex_hull()).unsigned_area() >= 0.2 * span.unsigned_area()
    {
        return false;
    }
    let rings = MultiLineString(
        span.iter()
            .flat_map(|p| std::iter::once(p.exterior()).chain(p.interiors()))
            .cloned()
            .collect(),
    );
    let perimeter: f64 = rings
        .iter()
        .flat_map(|r| r.lines())
        .map(|l| length(l.start.into(), l.end.into()))
        .sum();
    let floating = inset(supported, -0.0001).clip(&rings, true);
    unsupported_ends(&floating) < 0.2 * perimeter
}

// Open strokes begin on the anchor, then advance by one pitch towards
// the edge. For a closed ring, start on supported material if available.
fn order(mut paths: Vec<Track>, support: &Mask, cover: &Region, pitch: f64) -> Vec<Track> {
    let anchored =
        |t: &Track| support.contains(t.points[0]) || support.contains(*t.points.last().unwrap());
    for path in &mut paths {
        if path.closed()
            && !anchored(path)
            && let Some(i) = path.points.iter().position(|&p| support.contains(p))
        {
            path.points.pop();
            path.points.rotate_left(i);
            path.points.push(path.points[0]);
        }
    }
    if !paths.first().is_some_and(|p| p.closed() && anchored(p)) {
        paths.reverse();
    }
    paths.sort_by_key(|p| !anchored(p));
    let mut out: Vec<Track> = Vec::new();
    for mut path in paths {
        if let Some(last) = out.last_mut() {
            let from = *last.points.last().unwrap();
            if path.closed() && !anchored(&path) {
                path.points.pop();
                let start = path
                    .points
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| length(**a, from).total_cmp(&length(**b, from)))
                    .unwrap()
                    .0;
                path.points.rotate_left(start);
                path.points.push(path.points[0]);
            } else if length(*path.points.last().unwrap(), from) < length(path.points[0], from) {
                path.reverse();
            }
            let to = path.points[0];
            let d = length(from, to);
            if d < 2. * pitch && (d < EPS || cover.contains(&Line::new(from, to))) {
                if d >= EPS {
                    last.points.push(to);
                    last.widths.push(path.widths[0]);
                }
                last.points.extend_from_slice(&path.points[1..]);
                last.widths.extend(path.widths);
                continue;
            }
        }
        // A travel breaks continuity. A one-ended anchor takes precedence
        // over the nearest endpoint when the stroke cannot be connected.
        if !support.contains(path.points[0]) && anchored(&path) {
            path.reverse();
        }
        out.push(path);
    }
    out.retain(|p| p.length() > 3. * pitch);
    out
}

fn clipped_passes(region: &Region, clip: &Mask, width: f64, paths: &mut Vec<Track>) {
    for p in region {
        for ring in std::iter::once(p.exterior()).chain(p.interiors()) {
            let track = Track::uniform(ring.0.iter().copied().map(Point2::from).collect(), width);
            paths.extend(clip_wall(&track, clip, true, true).1);
        }
    }
}

fn passes(
    cover: &Region,
    span: &Region,
    land: &Region,
    bead: &Bead,
    budget: &mut usize,
) -> Result<(Vec<Track>, Region), String> {
    let p = bead.spacing;
    let expanded = inset(cover, -1.1 * p);
    let clip = Mask::new(&inset(cover, 0.1 * p));
    let mut ring = inset(&inset(cover, -0.1 * p).union(land), 0.6 * p);
    let mut paths = Vec::new();
    let mut continuation = 2;
    while !ring.0.is_empty() {
        use geo::CoordsIter;
        *budget = budget.checked_sub(ring.coords_count()).ok_or(LIMIT)?;
        clean_offset(&mut ring);
        // Keep the buttress on the supported side fixed while shrinking
        // the free sides. The clip turns the result into open U shapes.
        let mut next = inset(&ring.union(land), p).intersection(&expanded);
        if next.unsigned_area() >= ring.unsigned_area() - EPS {
            next = MultiPolygon(vec![]);
        }
        if next.0.is_empty() {
            let mut gap = inset(&ring, 0.3 * p);
            if gap.0.is_empty() {
                gap = inset(&ring, -0.5 * p);
            } else {
                clipped_passes(&ring, &clip, bead.width, &mut paths);
            }
            clean_offset(&mut gap);
            for patch in &gap {
                for mut track in skeleton(patch, 0.75 * bead.width, 3. * p, bead.width, 0., 0.)? {
                    track.widths.fill(bead.width);
                    paths.extend(clip_wall(&track, &clip, true, true).1);
                }
            }
            ring = next;
            break;
        }
        clipped_passes(&ring, &clip, bead.width, &mut paths);
        ring = next;
        if ring.intersection(span).unsigned_area() < EPS {
            if continuation == 0 {
                break;
            }
            continuation -= 1;
        }
    }
    let unfilled = inset(&ring, -0.5 * p).union(land);
    Ok((paths, cover.difference(&unfilled)))
}

impl Paths {
    pub(super) fn extra_perimeters(
        &self,
        current: &Band,
        previous: Option<&Region>,
        walls: u8,
        last: bool,
    ) -> Result<Option<Extra>, String> {
        let s = &current.section;
        let ext = self.surface.external;
        if !ext.extra_perimeters || !ext.detect_walls || walls == 0 || s.fill.0.is_empty() {
            return Ok(None);
        }
        let Some(lower) =
            previous.filter(|lower| !std::ptr::eq(*lower, &s.material) && **lower != s.material)
        else {
            return Ok(None);
        };
        let nozzle = s.options.nozzle;
        let bead = self.surface.bridge_bead(
            false,
            nozzle,
            s.options.inner_width.unwrap_or(self.nominal),
            current.thickness,
        );
        let overlap = if last {
            self.surface.face_overlap
        } else {
            self.surface.overlap
        };
        let area = s.expand(&s.fill, overlap, None);
        let support = inset(lower, -0.5 * nozzle);
        let free = area.difference(&support);
        if free.unsigned_area() < EPS {
            return Ok(None);
        }
        let supported = area.intersection(&support);
        let reach = (bead.spacing * (1. + f64::from(walls))).min(3.) + 0.1 * bead.width;
        let backing = supported.difference(&inset(&free, -reach));
        let mask = Mask::new(&support);
        let mut paths = Vec::new();
        let mut claimed = MultiPolygon(vec![]);
        let mut budget = self.remaining;
        for island in area.difference(&backing) {
            let cover = MultiPolygon(vec![island]);
            let span = free.intersection(&cover);
            if span.unsigned_area() < EPS || cover.intersection(&supported).unsigned_area() < EPS {
                continue;
            }
            let land = inset(&cover, -1.1 * bead.spacing).intersection(&backing);
            if bridgeable(&span, &land, &supported) {
                continue;
            }
            let (tracks, patch) = passes(&cover, &span, &land, &bead, &mut budget)?;
            let ordered = order(tracks, &mask, &cover, bead.spacing);
            if ordered.is_empty() {
                continue;
            }
            paths.extend(ordered);
            // The patches belong to disjoint cover islands.
            claimed.0.extend(patch);
        }
        if paths.is_empty() {
            return Ok(None);
        }
        let mut fill = s.fill.difference(&claimed);
        clean_offset(&mut fill);
        Ok(Some(Extra {
            paths,
            fill,
            // Include numerical slivers along the outer overlap boundary.
            claimed: inset(&claimed, -EPS),
            width: bead.width,
        }))
    }

    pub(super) fn emit_extra(&mut self, plan: Option<&Extra>) -> Result<(), String> {
        let Some(plan) = plan else { return Ok(()) };
        let old = self.nominal;
        self.nominal = plan.width;
        for path in &plan.paths {
            self.push(path.points[0], Role::Travel)?;
            for &p in &path.points[1..] {
                self.push(p, Role::Overhang)?;
            }
        }
        self.nominal = old;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{LineString, Rect};

    #[test]
    fn projection_is_independent_of_edge_direction() {
        let lines = MultiLineString(vec![
            LineString::from(vec![(0., 0.), (3., 4.), (6., 8.)]),
            LineString::from(vec![(6., 8.), (3., 4.)]),
        ]);
        assert!(unsupported_ends(&lines) < EPS);
        let mut bent = lines;
        bent.0.push(LineString::from(vec![(0., 0.), (-4., 3.)]));
        assert!((unsupported_ends(&bent) - 5.).abs() < EPS);
    }

    #[test]
    fn a_connector_may_not_cross_a_void_in_the_roof() {
        let rect = |a, b| Rect::new((a, 0.), (b, 4.)).to_polygon();
        let cover = MultiPolygon(vec![rect(0., 2.), rect(2.2, 4.)]);
        let mask = Mask::new(&cover);
        let paths = vec![
            Track::uniform(vec![[0.1, 2.], [1.9, 2.]], 0.4),
            Track::uniform(vec![[2.3, 2.], [3.9, 2.]], 0.4),
        ];
        assert_eq!(order(paths, &mask, &cover, 0.36).len(), 2);
    }

    #[test]
    fn concentric_growth_obeys_the_move_budget() {
        let region = MultiPolygon(vec![Rect::new((0., 0.), (12., 8.)).to_polygon()]);
        let bead = Bead {
            width: 0.4,
            spacing: 0.36,
        };
        let mut budget = 8;
        assert_eq!(
            passes(&region, &region, &MultiPolygon(vec![]), &bead, &mut budget).unwrap_err(),
            LIMIT
        );
    }
}
