//! Reconstruct the surviving raster between two narrow arms. A pocket
//! too thin to print separately is expanded with its own miter before it
//! is merged. Even a small tip can change the spacing of the whole fill.
use super::{Region, TOL, walls};
use crate::dimensions;
use geo::{Area, BooleanOps, BoundingRect, Coord, MultiPolygon, Polygon};

fn span(scan: &Polygon, y: f64) -> Option<(f64, f64)> {
    let mut hits = scan.exterior().lines().filter_map(|line| {
        let (a, b) = (line.start, line.end);
        ((a.y <= y) != (b.y <= y)).then(|| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
    });
    let (a, b) = (hits.next()?, hits.next()?);
    hits.next().is_none().then_some((a.min(b), a.max(b)))
}

fn extend(points: &mut Vec<Coord>, x: f64, y: f64, pitch: f64) {
    let halfway = y + pitch * 0.5;
    if let Some(&last) = points.last() {
        // If adjacent ends are farther apart than two pitches, join
        // their half-pitch rectangles instead of cutting the corner.
        if (x - last.x).abs() >= 3_f64.sqrt() * pitch {
            points.push(Coord {
                x: last.x,
                y: halfway,
            });
            points.push(Coord { x, y: halfway });
        }
    } else {
        points.push(Coord { x, y: halfway });
    }
    points.push(Coord { x, y });
}

pub(super) fn restore(
    scan: &Polygon,
    original: &Region,
    regular: &Region,
    pitch: f64,
) -> Option<Region> {
    let bounds = regular.bounding_rect()?;
    let count = bounds.height() / pitch;
    if !(4.0..=512.0).contains(&count) || (count - count.round()).abs() > TOL / pitch {
        return None;
    }
    let half = pitch * 0.5;
    let mut left = Vec::new();
    let mut right = Vec::new();
    for i in 1..count.round() as usize {
        let y = bounds.max().y - i as f64 * pitch;
        let (a, b) = span(scan, y)?;
        // Cross flat boundaries by a few grid units. Coincident edges
        // on a rotated mesh otherwise leave near-zero-width strips,
        // whose miter tips can accidentally set the raster spacing.
        extend(&mut left, a - half - TOL, y, pitch);
        extend(&mut right, b + half + TOL, y, pitch);
    }
    for side in [&mut left, &mut right] {
        let p = *side.last()?;
        side.push(Coord {
            x: p.x,
            y: p.y - half,
        });
    }
    left.extend(right.into_iter().rev());
    let raster = Polygon::new(left.into(), vec![]);
    let mut gaps = original.difference(&raster);
    dimensions::clean_offset(&mut gaps);
    let mut result = None;
    for gap in gaps {
        // Both outer arms are reserved for the concentric fill.
        let b = gap.bounding_rect()?;
        if b.min().y < bounds.min().y - TOL
            || b.max().y > bounds.max().y + TOL
            || gap.unsigned_area() <= TOL * (b.width() + b.height())
        {
            continue;
        }
        let mut pocket = MultiPolygon(vec![gap]);
        if !walls::inset(&pocket, half).0.is_empty() {
            continue;
        }
        pocket.0[0].exterior_mut(dimensions::bevel_sharp);
        let mut expanded = walls::inset(&pocket, -half);
        dimensions::clean_offset(&mut expanded);
        let clipped = expanded.intersection(original);
        let Some(reach) = clipped.bounding_rect() else {
            continue;
        };
        if reach.max().y > bounds.max().y + TOL || reach.min().y < bounds.min().y - TOL {
            result = Some(result.as_ref().unwrap_or(regular).union(&clipped));
        }
    }
    result
}
