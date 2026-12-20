//! Fast path for a short segment strictly inside a support polygon.
use super::Region;
use geo::{Contains, Intersects, Line, Polygon};

// Without a boundary intersection the whole segment has the same
// containment as its start. Include the boundaries of holes. Delegate
// tangencies, crossings and endpoints on an edge to the usual DE-9IM
// predicate, which otherwise rebuilds a spatial index for every line.
fn touches(poly: &Polygon, line: &Line) -> bool {
    poly.exterior().intersects(line) || poly.interiors().iter().any(|ring| ring.intersects(line))
}

pub(super) fn inside(area: &Region, line: Line) -> bool {
    if line.start == line.end || area.iter().any(|poly| touches(poly, &line)) {
        area.contains(&line)
    } else {
        area.contains(&line.start)
    }
}

pub(super) fn inside_shell(poly: &Polygon, line: Line) -> bool {
    if line.start == line.end || touches(poly, &line) {
        poly.contains(&line)
    } else {
        poly.contains(&line.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{MultiPolygon, Rect};

    #[test]
    fn fast_containment_matches_full_relation_at_holes_tangencies_and_gaps() {
        let square = |lo, hi| Rect::new((lo, lo), (hi, hi)).to_polygon();
        let poly = Polygon::new(
            square(0., 10.).exterior().clone(),
            vec![square(3., 7.).exterior().clone()],
        );
        let area = MultiPolygon(vec![poly.clone(), square(11., 13.)]);
        for (start, end) in [
            ((1., 1.), (1., 1.)),       // coincident endpoints
            ((1., 1.), (9., 1.)),       // wholly inside
            ((-1., 1.), (-1., 10.)),    // wholly outside
            ((1., 1.), (9., 9.)),       // through the bore
            ((4., 4.), (5., 5.)),       // inside the bore
            ((0., 0.), (0., 10.)),      // boundary only
            ((0., 1.), (8., 1.)),       // one end on an edge
            ((1., 5.), (5., 1.)),       // just touches the bore
            ((3., 3.), (7., 3.)),       // on the bore
            ((11.5, 12.), (12.5, 12.)), // second component
            ((9., 9.), (12., 12.)),     // gap between components
        ] {
            for line in [Line::new(start, end), Line::new(end, start)] {
                assert_eq!(inside_shell(&poly, line), poly.contains(&line), "{line:?}");
                assert_eq!(inside(&area, line), area.contains(&line), "{line:?}");
            }
        }
    }
}
