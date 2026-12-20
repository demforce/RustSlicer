//! Start hollow tree branches on a short internal anchor. Outer shells
//! follow the anchored wall and leave a small opening at the seam.
use super::{Band, Layer, Paths, Region, Role, Support, bead_pitch, walls};
use crate::{
    dimensions::clean_offset,
    medial::{Track, length, mix},
    slice::Point2,
};
use geo::{
    Area, Buffer, CoordsIter, Line, LineString, Polygon, Simplify,
    orient::{Direction, Orient},
};
use rayon::prelude::*;
use rstar::{
    RTree,
    primitives::{GeomWithData, Line as Edge},
};
use std::collections::VecDeque;

type Guide = GeomWithData<Edge<Point2>, (usize, usize)>;

fn rings(poly: &Polygon) -> impl Iterator<Item = &LineString> {
    std::iter::once(poly.exterior()).chain(poly.interiors())
}

// Walk backwards from the seam so the first move is always inside
// the branch. Stop before returning to the starting segment.
fn anchor(
    seam: Point2,
    poly: &Polygon,
    guides: &[&LineString],
    index: &RTree<Guide>,
    width: f64,
    pitch: f64,
) -> Vec<Point2> {
    let Some(edge) = index.nearest_neighbor(&seam) else {
        return Vec::new();
    };
    let foot = edge.geom().nearest_point(&seam);
    let distance = length(seam, foot);
    let mut left = 6. * pitch - distance;
    if distance >= 3. * width
        || left <= 0.
        || !super::segments::inside_shell(poly, Line::new(mix(seam, foot, 1e-4), foot))
    {
        return Vec::new();
    }
    let (ring, start) = edge.data;
    let points = &guides[ring].0;
    let n = points.len() - 1;
    let mut path = vec![foot];
    let mut prev = foot;
    for offset in 0..n {
        let p = points[(start + n - offset) % n].into();
        let d = length(prev, p);
        if d >= left {
            path.push(mix(prev, p, left / d));
            break;
        }
        path.push(p);
        left -= d;
        prev = p;
    }
    path
}

struct Tracer<F> {
    nominal: f64,
    push: F,
}

impl<F, E> Tracer<F>
where
    F: FnMut(Point2, Role) -> Result<(), E>,
{
    fn branch_wall(&mut self, shell: &Polygon, pitch: f64, anchored: bool) -> Result<(), E> {
        let core = if anchored {
            // The rounded necks contain many nearly coincident chords.
            // Their inward offsets all intersect near the arc center.
            // Decimate only the anchor guide input, keeping the actual
            // wall and connector containment check at full resolution.
            let guide = shell.simplify((0.01 * self.nominal).min(0.005));
            walls::inset(&Region::from(guide), self.nominal).orient(Direction::Default)
        } else {
            Region::empty()
        };
        let guides: Vec<_> = core.iter().flat_map(rings).collect();
        let index = RTree::bulk_load(
            guides
                .iter()
                .enumerate()
                .flat_map(|(i, ring)| {
                    ring.lines().enumerate().map(move |(j, e)| {
                        GeomWithData::new(Edge::new(e.start.into(), e.end.into()), (i, j))
                    })
                })
                .collect(),
        );
        for ring in rings(shell) {
            if ring.0.len() < 4 {
                continue;
            }
            let mut wall = Track::uniform(
                ring.0.iter().copied().map(Into::into).collect(),
                self.nominal,
            );
            if anchored {
                wall.reverse();
            }
            walls::trim_end(&mut wall, 0.15 * pitch);
            let lead = if anchored {
                wall.reverse();
                anchor(wall.points[0], shell, &guides, &index, self.nominal, pitch)
            } else {
                Vec::new()
            };
            for (i, p) in lead.into_iter().rev().chain(wall.points).enumerate() {
                (self.push)(p, if i == 0 { Role::Travel } else { Role::Support })?;
            }
        }
        Ok(())
    }

    fn trace(&mut self, region: &Region, count: u8, pitch: f64) -> Result<(), E> {
        for outer in &region.orient(Direction::Default) {
            let double = count == 2
                || (count == 0 && outer.unsigned_area() > std::f64::consts::PI * 2.5_f64.powi(2));
            if double {
                // A second wall needs room on both sides of its center.
                // Reopen after erosion, splitting narrow necks into islands.
                let mut necks = walls::inset(&Region::from(outer.clone()), 1.5 * self.nominal);
                // Miter joins leave almost collinear tangent points. A
                // round join on those tiny edges creates clusters of
                // intersecting arcs. Clean only the intermediate offset.
                clean_offset(&mut necks);
                let inner = necks.buffer(0.5 * self.nominal);
                if !inner.0.is_empty() {
                    for shell in &inner.orient(Direction::Default) {
                        self.branch_wall(shell, pitch, true)?;
                    }
                    self.branch_wall(outer, pitch, false)?;
                    continue;
                }
            }
            self.branch_wall(outer, pitch, true)?;
        }
        Ok(())
    }
}

// A batch stores destinations only. The previous nozzle position, tiny
// segment filter and move budget remain in the serial Paths::push call.
pub(crate) struct Prepared(Vec<(Point2, Role)>);

impl Prepared {
    fn build(layer: &Layer, width: f64, pitch: f64, count: u8) -> Option<Self> {
        if layer.footprint.0.is_empty()
            || !layer.solid_base.0.is_empty()
            || !layer.roof.0.is_empty()
            || !layer.floor.0.is_empty()
            || layer.footprint.coords_count() > 4096
        {
            return None;
        }
        let region = walls::inset(&layer.footprint, width * 0.5);
        let mut moves = Vec::new();
        // Very large layers fall back to streaming. Cap the speculative
        // buffer independently of the job's actual movement allowance.
        let mut tracer = Tracer {
            nominal: width,
            push: |p, role| {
                if moves.len() == 8192 {
                    return Err(());
                }
                moves.push((p, role));
                Ok(())
            },
        };
        tracer.trace(&region, count, pitch).ok()?;
        Some(Self(moves))
    }

    pub(super) fn emit(self, paths: &mut Paths) -> Result<(), String> {
        for (point, role) in self.0 {
            paths.push(point, role)?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Batch(VecDeque<Option<Prepared>>);

impl Batch {
    pub(crate) fn take<'a>(
        &mut self,
        rest: &[Layer],
        bands: impl Iterator<Item = &'a Band>,
        width: f64,
        opt: Support,
    ) -> Option<Prepared> {
        if !opt.tree.enabled || opt.filled_branches() || rayon::current_num_threads() == 1 {
            return None;
        }
        if self.0.is_empty() {
            let width = opt.width.unwrap_or(width);
            let work: Vec<_> = rest
                .iter()
                .zip(bands)
                .take(16)
                .map(|(layer, b)| (layer, b.index, bead_pitch(width, b.thickness)))
                .collect();
            if work.len() < 2 {
                return None;
            }
            self.0 = work
                .into_par_iter()
                .map(|(layer, i, pitch)| {
                    if i == 0 {
                        None
                    } else {
                        Prepared::build(layer, width, pitch, opt.tree.walls)
                    }
                })
                .collect();
        }
        self.0.pop_front().flatten()
    }
}

impl Paths {
    pub(super) fn hollow_branches(
        &mut self,
        region: &Region,
        count: u8,
        pitch: f64,
    ) -> Result<(), String> {
        let mut tracer = Tracer {
            nominal: self.nominal,
            push: |p, role| self.push(p, role),
        };
        tracer.trace(region, count, pitch)
    }
}
