use crate::{
    job::{Move, TOO_MANY_MOVES, TOO_THIN, append},
    slice::{Point2, SCALE},
};
use i_overlay::{
    core::{fill_rule::FillRule, overlay::Overlay, overlay_rule::OverlayRule},
    i_float::int::{angle::Angle, point::IntPoint},
    i_shape::int::shape::{IntContour, IntShape, IntShapes},
    mesh::int::{
        outline::offset::IntOutlineOffset,
        style::{IntLineJoin, IntOutlineStyle},
    },
};

const MAX_SECTION_POINTS: usize = 40_000;
pub(crate) const RASTER_BUDGET: usize = 40_000_000;
const INVALID: &str = "Contorni sovrapposti, degeneri o con orientamento incoerente.";
const TOO_COMPLEX: &str = "Sezione poligonale oltre i limiti di questa versione.";
const MIN_LINE: f64 = 1e-6;
// Angle uses one unsigned 32-bit revolution; cap miters at a 15° interior angle.
const MITER_LIMIT: Angle = Angle::from_bits(((1_u64 << 32) / 24) as u32);

pub(crate) fn moves_for_layer(
    rings: &[Vec<Point2>],
    width: f64,
    last: &mut Point2,
    motion_budget: usize,
    raster_budget: &mut usize,
) -> Result<Vec<Move>, String> {
    let regions = material_regions(rings)?;
    let mut moves = Vec::new();
    for region in &regions {
        let shell = inset(region, width / 2.)?;
        if shell.is_empty() {
            return Err(TOO_THIN.into());
        }
        for ring in shell.iter().flatten() {
            let start = point(ring[0]);
            append(&mut moves, last, start, false);
            for &p in &ring[1..] {
                append(&mut moves, last, point(p), true);
            }
            append(&mut moves, last, start, true);
            check_moves(&moves, motion_budget)?;
        }
        for fill in inset(region, width)? {
            raster(&fill, width, &mut moves, last, motion_budget, raster_budget)?;
        }
    }
    Ok(moves)
}

fn material_regions(rings: &[Vec<Point2>]) -> Result<IntShapes<i64>, String> {
    let count = rings.iter().map(Vec::len).sum::<usize>();
    if count > MAX_SECTION_POINTS {
        return Err(TOO_COMPLEX.into());
    }
    let input = rings
        .iter()
        .map(|ring| {
            let points = ring
                .strip_suffix(&[*ring.first().ok_or(INVALID)?])
                .ok_or(INVALID)?;
            let points: IntContour<i64> = points
                .iter()
                .map(|p| {
                    IntPoint::new((p[0] * SCALE).round() as i64, (p[1] * SCALE).round() as i64)
                })
                .collect();
            if points.len() < 3 || double_area(&points) == 0 {
                return Err(INVALID);
            }
            Ok(points)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let regions = Overlay::from_subj(&input).overlay(OverlayRule::Subject, FillRule::Positive);
    // Compare signed areas on the same integer grid: don't silently reinterpret
    // inverted shells, holes outside material, or overlapping filled components.
    let before = input.iter().map(|ring| double_area(ring)).sum::<i128>();
    let after = regions
        .iter()
        .flatten()
        .map(|ring| double_area(ring))
        .sum::<i128>();
    if regions.is_empty() || before != after || after <= 0 {
        return Err(INVALID.into());
    }
    Ok(regions)
}

fn double_area(ring: &[IntPoint<i64>]) -> i128 {
    edges(ring)
        .map(|(a, b)| a.x as i128 * b.y as i128 - a.y as i128 * b.x as i128)
        .sum()
}

fn inset(region: &IntShape<i64>, amount: f64) -> Result<IntShapes<i64>, String> {
    let style = IntOutlineStyle::new(-(amount * SCALE).round() as i64)
        .line_join(IntLineJoin::Miter(MITER_LIMIT));
    region.validate_outline(&style).map_err(|_| TOO_COMPLEX)?;
    let shapes = region.outline(&style).map_err(|_| TOO_COMPLEX)?;
    let count = shapes.iter().flatten().map(Vec::len).sum::<usize>();
    if count > MAX_SECTION_POINTS {
        return Err(TOO_COMPLEX.into());
    }
    Ok(shapes)
}

fn point(p: IntPoint<i64>) -> Point2 {
    [p.x as f64 / SCALE, p.y as f64 / SCALE]
}

fn raster(
    shape: &IntShape<i64>,
    width: f64,
    moves: &mut Vec<Move>,
    last: &mut Point2,
    motion_budget: usize,
    raster_budget: &mut usize,
) -> Result<(), String> {
    let Some(outer) = shape.first() else {
        return Ok(());
    };
    let Some(lo) = outer.iter().map(|p| p.y).min() else {
        return Ok(());
    };
    let Some(hi) = outer.iter().map(|p| p.y).max() else {
        return Ok(());
    };
    let rows = (((hi - lo) as f64 / SCALE) / width).ceil() as usize;
    if rows == 0 {
        return Ok(());
    }
    let input_edges = shape.iter().map(Vec::len).sum::<usize>();
    *raster_budget = raster_budget
        .checked_sub(rows.saturating_mul(input_edges))
        .ok_or(TOO_COMPLEX)?;
    let pitch = (hi - lo) as f64 / rows as f64;
    let mut crossings = Vec::new();
    for i in 0..rows {
        let y = lo as f64 + (i as f64 + 0.5) * pitch;
        crossings.clear();
        for (a, b) in shape.iter().flat_map(|ring| edges(ring)) {
            if (a.y as f64 <= y) != (b.y as f64 <= y) {
                let t = (y - a.y as f64) / (b.y - a.y) as f64;
                crossings.push(a.x as f64 + (b.x - a.x) as f64 * t);
            }
        }
        crossings.sort_unstable_by(f64::total_cmp);
        let pairs = crossings.chunks_exact(2);
        if !pairs.remainder().is_empty() {
            return Err(INVALID.into());
        }
        for span in pairs {
            let [x0, x1] = [span[0] / SCALE, span[1] / SCALE];
            if x1 - x0 > MIN_LINE {
                append(moves, last, [x0, y / SCALE], false);
                append(moves, last, [x1, y / SCALE], true);
                check_moves(moves, motion_budget)?;
            }
        }
    }
    Ok(())
}

fn edges<T: Copy>(path: &[T]) -> impl Iterator<Item = (T, T)> + '_ {
    path.iter()
        .copied()
        .zip(path.iter().copied().cycle().skip(1))
}

fn check_moves(moves: &[Move], budget: usize) -> Result<(), String> {
    if moves.len() > budget {
        Err(TOO_MANY_MOVES.into())
    } else {
        Ok(())
    }
}
