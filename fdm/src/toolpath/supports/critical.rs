//! Critical regions for automatic trees. Classify the raw overhang
//! before growing its contact back towards the previous layer.
use super::{Band, EPS, LIMIT, Region, walls};
use geo::{BooleanOps, BoundingRect, Buffer, CoordsIter, Intersects, Polygon};
use rstar::{
    AABB, PointDistance, RTree,
    primitives::{GeomWithData, Rectangle},
};

const MAX_HEIGHT: f64 = 16.;
const MIN_REACH: f64 = 3.;

// Measure from the boundary of the supported strip, not from its
// center. A long bridge can have every corner resting on that strip.
pub(super) fn cantilevers(exposed: &mut Region, support: &Region, margin: f64) {
    let band = support.buffer(margin);
    exposed.0.retain(|poly| {
        let landing = poly.intersection(&band);
        let edges = RTree::bulk_load(
            landing
                .iter()
                .flat_map(|p| std::iter::once(p.exterior()).chain(p.interiors()))
                .flat_map(|ring| ring.lines())
                .collect(),
        );
        edges.size() > 0
            && poly.exterior().points().any(|pt| {
                edges
                    .nearest_neighbor(&pt)
                    .is_some_and(|edge| edge.distance_2(&pt) > MIN_REACH.powi(2))
            })
    });
}

fn narrow(poly: &Polygon) -> bool {
    poly.bounding_rect()
        .is_some_and(|r| r.width().min(r.height()) <= 6. + EPS)
}

// One height per island in the last section. Retain the birth Z so
// runs of identical sections need no polygon operations or age updates.
pub(super) struct Tips {
    starts: Vec<Option<f64>>,
}

impl Tips {
    pub(super) fn new(first: &Band) -> Self {
        Self {
            starts: first
                .section
                .outline()
                .iter()
                .map(|p| narrow(p).then_some(first.top - first.thickness))
                .collect(),
        }
    }

    pub(super) fn advance(
        &mut self,
        previous: &Band,
        current: &Band,
        width: f64,
    ) -> Result<Region, String> {
        let lower = previous.section.outline();
        let bounds = RTree::bulk_load(
            lower
                .iter()
                .enumerate()
                .filter_map(|(i, poly)| {
                    let r = poly.bounding_rect()?;
                    Some(GeomWithData::new(
                        Rectangle::<[f64; 2]>::from_corners(r.min().into(), r.max().into()),
                        i,
                    ))
                })
                .collect(),
        );
        let mut next = Vec::new();
        let mut tips = Region::empty();
        let mut budget = 2_000_000usize;
        for poly in current.section.outline() {
            let margin = width * 0.1;
            let expanded = poly.buffer(margin);
            let Some(rect) = expanded.bounding_rect() else {
                next.push(None);
                continue;
            };
            let query = AABB::from_corners(rect.min().into(), rect.max().into());
            let mut parents = Region::empty();
            let mut floating = true;
            let mut start = None::<f64>;
            for entry in bounds.locate_in_envelope_intersecting(&query) {
                let below = &lower.0[entry.data];
                budget = budget.checked_sub(below.coords_count()).ok_or(LIMIT)?;
                if !expanded.intersects(below) {
                    continue;
                }
                floating = false;
                if let Some(z) = self.starts[entry.data]
                    && current.top - z <= MAX_HEIGHT + EPS
                    && poly.intersects(below)
                {
                    start = Some(start.map_or(z, |prev| prev.min(z)));
                    parents.0.push(below.clone());
                }
            }

            if floating && !poly.buffer(-margin).0.is_empty() {
                start = Some(current.top);
            } else if start.is_some() {
                let shared = poly.intersection(&parents);
                let well_supported = shared
                    .bounding_rect()
                    .is_none_or(|b| b.width().min(b.height()) > 6. + EPS);
                // Stop following a tip after a broad shoulder or a merger.
                if well_supported || grows_too_fast(poly, &parents, width) {
                    start = None;
                }
            }
            if let Some(z) = start {
                // Orca samples the first tenth of each half millimeter.
                let tenths = ((current.top - z) * 10. + EPS).floor() as usize;
                if tenths.is_multiple_of(5) {
                    tips.0.push(poly.clone());
                }
            }
            next.push(start);
        }
        self.starts = next;
        Ok(if tips.0.is_empty() {
            tips
        } else {
            tips.difference(&lower.buffer(0.0125))
        })
    }
}

fn grows_too_fast(poly: &Polygon, parents: &Region, width: f64) -> bool {
    let added = poly.difference(parents);
    if let (Some(a), Some(b)) = (added.bounding_rect(), parents.bounding_rect())
        && a.width() > b.width() + 5.
        && a.height() > b.height() + 5.
    {
        return true;
    }
    !walls::inset(&added, 5. * width).0.is_empty()
}
