//! Normal supports are filtered by the XY extent of connected overhangs
//! on consecutive layers. A series of small ledges can form a wide ramp.
use super::{Band, EPS, LIMIT, Region, combine, walls};
use geo::{Area, BoundingRect, Buffer, CoordsIter, Distance, Euclidean, Intersects, Polygon};
use rstar::{AABB, RTree, RTreeObject};
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq)]
struct Bounds {
    index: usize,
    envelope: AABB<[f64; 2]>,
}

impl RTreeObject for Bounds {
    type Envelope = AABB<[f64; 2]>;
    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

struct Group {
    expanded: Region,
    last: usize,
    protected: bool,
}

impl Group {
    fn bounds(&self, index: usize) -> Bounds {
        let r = self.expanded.bounding_rect().unwrap();
        Bounds {
            index,
            envelope: AABB::from_corners(r.min().into(), r.max().into()),
        }
    }

    fn keep(&self, width: f64) -> bool {
        self.protected
            || walls::inset(&self.expanded, width)
                .bounding_rect()
                .is_some_and(|r| r.width().min(r.height()) + EPS >= 2. * width)
    }
}

// Protect thin cantilevers reaching more than 3 mm beyond the supported
// edge, and small printable islands that start entirely in mid-air.
fn protected(poly: &Polygon, lower: &Region, width: f64) -> bool {
    let Some(bounds) = poly.bounding_rect() else {
        return false;
    };
    let reach = width + 0.1;
    if bounds.width().max(bounds.height()) > 3.
        && Euclidean.distance(poly, lower) <= reach
        && poly
            .exterior()
            .points()
            .any(|pt| Euclidean.distance(&pt, lower) > reach + 3.)
    {
        return true;
    }
    poly.unsigned_area() < 36.
        && !poly.intersects(lower)
        && !poly.buffer(width * 0.5).intersects(lower)
        && !poly.buffer(-width * 0.5).0.is_empty()
}

pub(super) fn filter(
    patches: &mut [Region],
    bands: &VecDeque<Band>,
    width: f64,
) -> Result<(), String> {
    let mut groups = Vec::<Group>::new();
    let mut assignments = Vec::new();
    let mut active = Vec::new();
    let mut budget = 2_000_000usize;
    for (i, patch) in patches.iter().enumerate().skip(1) {
        if patch.0.is_empty() {
            active.clear();
            continue;
        }
        let mut tree = RTree::bulk_load(
            active
                .drain(..)
                .map(|id: usize| groups[id].bounds(id))
                .collect(),
        );
        let lower = bands[i - 1].section.outline();
        for poly in patch {
            let expanded = walls::inset(&Region::new(vec![poly.clone()]), -width);
            budget = budget.checked_sub(expanded.coords_count()).ok_or(LIMIT)?;
            let Some(rect) = expanded.bounding_rect() else {
                return Err("Contorno non valido nel filtro dei supporti.".into());
            };
            let envelope = AABB::from_corners(rect.min().into(), rect.max().into());
            // Use the first matching group, independent of R-tree ordering.
            let previous = tree
                .locate_in_envelope_intersecting(&envelope)
                .filter(|b| groups[b.index].expanded.intersects(&expanded))
                .min_by_key(|b| b.index)
                .copied();
            let id = if let Some(old) = previous {
                tree.remove(&old);
                let group = &mut groups[old.index];
                combine(&mut group.expanded, &expanded);
                if group.last != i {
                    active.push(old.index);
                }
                group.last = i;
                old.index
            } else {
                let id = groups.len();
                groups.push(Group {
                    expanded,
                    protected: false,
                    last: i,
                });
                active.push(id);
                id
            };
            let group = &mut groups[id];
            group.protected = group.protected || protected(poly, lower, width);
            tree.insert(group.bounds(id));
            assignments.push(id);
        }
    }

    let keep: Vec<_> = groups.iter().map(|g| g.keep(width)).collect();
    let mut ids = assignments.into_iter();
    for patch in patches.iter_mut().skip(1) {
        patch.0.retain(|_| keep[ids.next().unwrap()]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::section;
    use super::*;
    use geo::Rect;

    #[test]
    fn small_steps_share_support_only_across_consecutive_layers() {
        let bands: VecDeque<_> = (0..5).map(|i| section(i, 5. + 0.3 * i as f64)).collect();
        let patches: Vec<_> = (0..5)
            .map(|i| {
                let x = 5. + (i as f64 - 1.) * 0.3;
                Region::new(vec![Rect::new((x, 2.), (x + 0.3, 4.)).to_polygon()])
            })
            .collect();
        let mut connected = patches.clone();
        filter(&mut connected, &bands, 0.4).unwrap();
        assert_eq!(connected, patches);
        let mut split = patches;
        split[2] = Region::empty();
        filter(&mut split, &bands, 0.4).unwrap();
        assert!(split[1..].iter().all(|p| p.0.is_empty()));
    }

    #[test]
    fn a_thin_cantilever_and_an_isolated_tip_survive_the_filter() {
        let bands: VecDeque<_> = (0..2).map(|i| section(i, 5.)).collect();
        let mut patches = vec![
            Region::empty(),
            Region::new(vec![
                Rect::new((5., 2.), (10., 2.25)).to_polygon(),
                Rect::new((8., 5.), (8.6, 5.6)).to_polygon(),
                Rect::new((5., 7.), (5.5, 9.)).to_polygon(),
            ]),
        ];
        filter(&mut patches, &bands, 0.4).unwrap();
        assert_eq!(patches[1].0.len(), 2);
        assert!(
            patches[1]
                .iter()
                .all(|p| p.bounding_rect().unwrap().max().x > 8.)
        );
    }
}
