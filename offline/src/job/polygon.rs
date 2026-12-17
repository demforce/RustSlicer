use super::{MoveRole, Point2, TOO_THIN, Toolpath};
use crate::profile::ProcessSettings;
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, Contains, LineString, MultiLineString, MultiPolygon,
    Polygon,
    algorithm::{
        buffer::{BufferStyle, LineJoin},
        sweep::Intersections,
    },
    line_intersection::LineIntersection,
};

pub(super) const INVALID: &str =
    "Contorni non validi: intersezioni, contatti o annidamenti non supportati.";

// Each closed ring contributes one adjacent edge pair at each vertex. Any
// additional pair means a crossing or a touch, including between rings.
fn simple(rings: &[LineString]) -> bool {
    let count: usize = rings.iter().map(|r| r.lines().len()).sum();
    let edges = rings.iter().flat_map(|r| r.lines());
    let mut pairs = 0;
    for (_, _, hit) in Intersections::from_iter(edges) {
        pairs += 1;
        if pairs > count
            || !matches!(
                hit,
                LineIntersection::SinglePoint {
                    is_proper: false,
                    ..
                }
            )
        {
            return false;
        }
    }
    pairs == count
}

pub(super) fn regions(contours: Vec<Vec<Point2>>) -> Result<Vec<Polygon>, String> {
    let rings: Vec<LineString> = contours.into_iter().map(LineString::from).collect();
    if !simple(&rings) {
        return Err(INVALID.into());
    }
    let polygons: Vec<_> = rings.into_iter().map(|r| Polygon::new(r, vec![])).collect();
    let mut holes = vec![vec![]; polygons.len()];
    for (i, p) in polygons.iter().enumerate() {
        // With disjoint boundaries, one point determines containment of the ring.
        let mut parents = polygons
            .iter()
            .enumerate()
            .filter(|(j, q)| i != *j && q.contains(&p.exterior().0[0]));
        match parents.next() {
            None if p.signed_area() > 0. => (),
            Some((j, outer))
                if parents.next().is_none() && outer.signed_area() > 0. && p.signed_area() < 0. =>
            {
                holes[j].push(p.exterior().clone());
            }
            _ => return Err(INVALID.into()),
        }
    }
    Ok(polygons
        .into_iter()
        .zip(holes)
        .filter(|(p, _)| p.signed_area() > 0.)
        .map(|(p, h)| Polygon::new(p.into_inner().0, h))
        .collect())
}

fn offset(region: &Polygon, distance: f64) -> MultiPolygon {
    // Limit spikes at sharp corners. The miter parameter is an angle in radians.
    region.buffer_with_style(BufferStyle::new(distance).line_join(LineJoin::Miter(0.25)))
}

// A full inset must preserve all boundaries, including thin tabs that could
// disappear without changing the ring count. Allow for the buffer grid.
fn complete(part: &Polygon, shell: &MultiPolygon, depth: f64) -> bool {
    let [wall] = shell.0.as_slice() else {
        return false;
    };
    wall.interiors().len() == part.interiors().len()
        && part.contains(wall)
        && offset(wall, depth + 1e-5).contains(part)
}

fn walls(
    parts: &[Polygon],
    width: f64,
    count: u8,
    minimum: Option<f64>,
    path: &mut Toolpath,
) -> Result<(Vec<Polygon>, u8), String> {
    let mut interiors = Vec::new();
    let mut fewest = count;
    for part in parts {
        if let Some(min) = minimum
            && super::thin::emit(part, min, width, path)?
        {
            fewest = 1;
            continue;
        }
        let mut actual = 0;
        for n in 0..count {
            let depth = (f64::from(n) + 0.5) * width;
            let shell = offset(part, -depth);
            if !complete(part, &shell, depth) {
                if n == 0 {
                    return Err(TOO_THIN.into());
                }
                break;
            }
            // Opposing inner walls may have distinct centerlines but overlap
            // in a narrow neck. Check the full width before emitting any ring.
            if n > 0 {
                let edge = depth + width / 2. - 1e-5;
                if !complete(part, &offset(part, -edge), edge) {
                    break;
                }
            }
            let role = if n == 0 {
                MoveRole::OuterWall
            } else {
                MoveRole::InnerWall
            };
            for ring in shell.0[0].rings() {
                path.travel(ring.0[0].into())?;
                for p in &ring.0[1..] {
                    path.push((*p).into(), width, role)?;
                }
            }
            actual += 1;
        }
        fewest = fewest.min(actual);
        for fill in offset(part, -width * f64::from(actual)) {
            if !part.contains(&fill) {
                return Err(INVALID.into());
            }
            interiors.push(fill);
        }
    }
    Ok((interiors, fewest))
}

pub(super) fn paths(
    contours: Vec<Vec<Point2>>,
    width: f64,
    minimum: Option<f64>,
    path: &mut Toolpath,
) -> Result<(), String> {
    let (fills, _) = walls(&regions(contours)?, width, 1, minimum, path)?;
    for fill in fills {
        infill(&fill, width, 100, false, path)?;
    }
    Ok(())
}

pub(super) fn layer(
    sections: &[MultiPolygon],
    i: usize,
    process: ProcessSettings,
    minimum: Option<f64>,
    path: &mut Toolpath,
) -> Result<u8, String> {
    let width = process.line_width_mm;
    let (fills, actual) = walls(&sections[i].0, width, process.wall_count, minimum, path)?;
    let vertical = i % 2 == 1;
    let density = process.infill_density_percent;
    let below = usize::from(process.bottom_solid_layers);
    let above = usize::from(process.top_solid_layers);

    // A point is interior only when there is material at that XY in every
    // requested layer above and below. Missing neighbors count as open air.
    let all_solid = density == 100 || i < below || i + above >= sections.len();
    if all_solid {
        for fill in fills {
            infill(&fill, width, 100, vertical, path)?;
        }
    } else if !fills.is_empty() {
        let fill = MultiPolygon(fills);
        let mut interior = fill.clone();
        for j in i - below..=i + above {
            if sections[j] != sections[i] {
                interior = interior.intersection(&sections[j]);
                if interior.0.is_empty() {
                    break;
                }
            }
        }
        // Subtract once so overlapping top and bottom skins never double-print.
        if interior != fill {
            for solid in fill.difference(&interior) {
                infill(&solid, width, 100, vertical, path)?;
            }
        }
        for sparse in interior {
            infill(&sparse, width, density, vertical, path)?;
        }
    }
    Ok(actual)
}

fn infill(
    fill: &Polygon,
    width: f64,
    density: u8,
    vertical: bool,
    path: &mut Toolpath,
) -> Result<(), String> {
    if density == 0 {
        return Ok(());
    }
    let bounds = fill.bounding_rect().ok_or(INVALID)?;
    let (low, high, start_axis, end_axis) = if vertical {
        (
            bounds.min().x,
            bounds.max().x,
            bounds.min().y,
            bounds.max().y,
        )
    } else {
        (
            bounds.min().y,
            bounds.max().y,
            bounds.min().x,
            bounds.max().x,
        )
    };
    let point = |axis, row| if vertical { [row, axis] } else { [axis, row] };
    let span = high - low;
    let (rows, pitch, margin, role) = if density == 100 {
        let rows = (span / width).ceil() as usize;
        let pitch = span / rows as f64;
        (rows, pitch, 0., MoveRole::SolidInfill)
    } else {
        let pitch = width * 100. / f64::from(density);
        let rows = (span / pitch).round().max(1.) as usize;
        (
            rows,
            pitch,
            (span - rows as f64 * pitch) / 2.,
            MoveRole::SparseInfill,
        )
    };
    // Bound the number of row/edge intersections held at once for comb-like parts.
    let batch = (65_536 / fill.rings().map(|r| r.0.len()).sum::<usize>()).max(1);
    for start in (0..rows).step_by(batch) {
        let lines = MultiLineString(
            (start..(start + batch).min(rows))
                .map(|i| {
                    let row = low + margin + (i as f64 + 0.5) * pitch;
                    LineString::from(vec![point(start_axis, row), point(end_axis, row)])
                })
                .collect(),
        );
        let mut spans = Vec::new();
        for line in fill.clip(&lines, false) {
            if let (Some(a), Some(b)) = (line.0.first(), line.0.last()) {
                let (row, a, b) = if vertical {
                    (a.x, a.y, b.y)
                } else {
                    (a.y, a.x, b.x)
                };
                if (a - b).abs() > 1e-6 {
                    spans.push([row, a.min(b), a.max(b)]);
                }
            }
        }
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        for [row, a, b] in spans {
            path.travel(point(a, row))?;
            path.push(point(b, row), width, role)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slice::Volume;

    fn run(rings: Vec<Vec<Point2>>) -> Result<Toolpath, String> {
        let mut path = Toolpath::new(Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        });
        paths(rings, 0.4, None, &mut path)?;
        Ok(path)
    }

    #[test]
    fn rejects_crossings_touching_and_inconsistent_winding() {
        let outer = vec![[1., 1.], [9., 1.], [5., 9.], [1., 1.]];
        let hole = vec![[3., 2.], [5., 6.], [7., 2.], [3., 2.]];
        let island = vec![[4., 3.], [6., 3.], [5., 4.], [4., 3.]];
        for rings in [
            vec![vec![[1., 1.], [9., 9.], [1., 9.], [9., 1.], [1., 1.]]],
            vec![outer.clone(), vec![[5., 1.], [4., 2.], [6., 2.], [5., 1.]]],
            vec![outer.clone(), vec![[5., 0.], [4., 2.], [6., 2.], [5., 0.]]],
            vec![outer.clone(), hole.clone(), island],
            vec![outer.clone(), hole.iter().rev().copied().collect()],
            vec![hole.clone()],
        ] {
            assert!(matches!(run(rings), Err(e) if e == INVALID));
        }
        assert!(run(vec![hole, outer]).is_ok());
    }

    #[test]
    fn rejects_collapsed_or_split_perimeters() {
        for ring in [
            vec![[1., 1.], [5., 1.], [2., 1.25], [1., 1.]],
            vec![
                [1., 1.],
                [4., 1.],
                [4., 2.],
                [6., 2.],
                [6., 1.],
                [9., 1.],
                [9., 5.],
                [6., 5.],
                [6., 2.3],
                [4., 2.3],
                [4., 5.],
                [1., 5.],
                [1., 1.],
            ],
            vec![
                [1., 1.],
                [4., 1.],
                [4., 2.],
                [6., 2.],
                [6., 2.3],
                [4., 2.3],
                [4., 5.],
                [1., 5.],
                [1., 1.],
            ],
        ] {
            assert!(
                matches!(run(vec![ring.clone()]), Err(e) if e == TOO_THIN),
                "{ring:?}"
            );
        }
    }
}
