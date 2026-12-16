//! Vertical clearance to the union of the registered solids. A printed column
//! must stop below the lowest downward surface at its XY position.
use super::clearance::{Plane, hit};
use crate::{
    cad::{Face, faces},
    mesh::{Point, Triangle},
};
use std::sync::LazyLock;

fn name(id: u8) -> &'static str {
    static NAMES: LazyLock<Vec<String>> = LazyLock::new(|| {
        (0..=24)
            .map(|id| match id {
                19 => "CAD 19 · ugello".into(),
                22 => "CAD 22 · hotend".into(),
                23 => "CAD 23 · corpo inferiore".into(),
                _ => format!("CAD {id}"),
            })
            .collect()
    });
    &NAMES[id as usize]
}

struct Bounds {
    lo: Point,
    hi: Point,
}
impl Bounds {
    fn new(points: impl Iterator<Item = Point>) -> Self {
        let mut b = Self {
            lo: [f64::INFINITY; 3],
            hi: [f64::NEG_INFINITY; 3],
        };
        for p in points {
            for (j, v) in p.into_iter().enumerate() {
                b.lo[j] = b.lo[j].min(v);
                b.hi[j] = b.hi[j].max(v);
            }
        }
        b
    }
    fn overlaps(&self, other: &Self) -> bool {
        (0..2).all(|j| self.lo[j] <= other.hi[j] && other.lo[j] <= self.hi[j])
    }
}
struct Node {
    bounds: Bounds,
    children: Option<Box<[Node; 2]>>,
    leaves: Vec<usize>,
}
impl Node {
    fn build(ids: &mut [usize]) -> Self {
        let bounds = Bounds::new(ids.iter().flat_map(|&i| faces()[i].vertices));
        if ids.len() <= 8 {
            return Self {
                bounds,
                children: None,
                leaves: ids.to_vec(),
            };
        }
        let size = |j: usize| bounds.hi[j] - bounds.lo[j];
        let axis = (0..3).max_by(|&a, &b| size(a).total_cmp(&size(b))).unwrap();
        let center = |i: usize| faces()[i].vertices.iter().map(|p| p[axis]).sum::<f64>();
        let mid = ids.len() / 2;
        ids.select_nth_unstable_by(mid, |&a, &b| center(a).total_cmp(&center(b)));
        let (a, b) = ids.split_at_mut(mid);
        Self {
            bounds,
            children: Some(Box::new([Self::build(a), Self::build(b)])),
            leaves: Vec::new(),
        }
    }

    fn visit<T>(
        &self,
        state: &mut T,
        accept: &impl Fn(&T, &Bounds) -> bool,
        test: &mut impl FnMut(&mut T, &Face) -> bool,
    ) -> bool {
        if !accept(state, &self.bounds) {
            return false;
        }
        if let Some(children) = &self.children {
            children.iter().any(|c| c.visit(state, accept, test))
        } else {
            self.leaves.iter().any(|&i| test(state, &faces()[i]))
        }
    }
}

fn normal([a, b, c]: Triangle) -> Point {
    std::array::from_fn(|j| {
        let (k, l) = ((j + 1) % 3, (j + 2) % 3);
        (b[k] - a[k]) * (c[l] - a[l]) - (b[l] - a[l]) * (c[k] - a[k])
    })
}

static ROOT: LazyLock<Node> = LazyLock::new(|| {
    let mut ids = faces()
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            // The extrusion tip and its cone have a separate contact rule.
            let tip = f.solid == 19 && f.vertices.iter().any(|p| p[2] < 1.999999);
            (!tip && normal(f.vertices)[2] < 0.).then_some(i)
        })
        .collect::<Vec<_>>();
    Node::build(&mut ids)
});

pub(super) fn dimensions() -> (f64, f64) {
    let b = &ROOT.bounds;
    (b.lo[2], b.hi[0].max(b.hi[1]).max(-b.lo[0]).max(-b.lo[1]))
}

// A clockwise XY triangle extruded upwards from its sloping underside.
fn planes(t: Triangle) -> [Plane; 4] {
    std::array::from_fn(|i| {
        let a = t[i % 3];
        let b = t[(i + 1) % 3];
        let n = if i == 3 {
            normal(t)
        } else {
            [a[1] - b[1], b[0] - a[0], 0.]
        };
        (n, n[0] * a[0] + n[1] * a[1] + n[2] * a[2])
    })
}

pub(super) fn contact(
    faces: &[Triangle],
    mut path: [Point; 2],
    clearance: f64,
) -> Option<&'static str> {
    for p in &mut path {
        p[2] -= clearance;
    }
    let bounds = Bounds::new(
        faces
            .iter()
            .flatten()
            .flat_map(|p| path.map(|q| std::array::from_fn(|j| p[j] - q[j]))),
    );
    let mut result = None;
    ROOT.visit(
        &mut result,
        &|_, b| b.lo[2] <= bounds.hi[2] && b.overlaps(&bounds),
        &mut |result, f| {
            let region = planes(f.vertices);
            if faces.iter().any(|&t| hit(t, path, &region, 0.)) {
                *result = Some(name(f.solid));
                true
            } else {
                false
            }
        },
    );
    result
}

// Clip the actual underside against the finite set of displacements on
// this roof facet. On each clipped edge the ratio of gap to uphill run
// is fractional linear, so its minimum occurs at a vertex.
pub(super) fn restrict(slope: &mut super::LocalSlope, hull: &[[f64; 2]; 6], margin: f64) {
    let dir = slope.uphill;
    let bounds = Bounds::new(hull.iter().map(|&[x, y]| [x, y, 0.]));
    let accept = |&(best, _): &(f64, Option<u8>), b: &Bounds| {
        let run: f64 = (0..2)
            .map(|j| (dir[j] * b.lo[j]).max(dir[j] * b.hi[j]))
            .sum();
        b.lo[2] - margin < run * best && b.overlaps(&bounds)
    };
    let mut result = (slope.limit.to_radians().tan(), None);
    let mut poly = Vec::with_capacity(10);
    let mut next = Vec::with_capacity(10);
    ROOT.visit(&mut result, &accept, &mut |result, f| {
        poly.clear();
        poly.extend(f.vertices);
        for i in 0..6 {
            let a = hull[i];
            let b = hull[(i + 1) % 6];
            let side = |p: Point| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            let Some(mut p) = poly.last().copied() else {
                return false;
            };
            next.clear();
            for &q in &poly {
                let (u, v) = (side(p), side(q));
                if (u >= 0.) != (v >= 0.) {
                    next.push(std::array::from_fn(|j| {
                        p[j] + (q[j] - p[j]) * (u / (u - v))
                    }));
                }
                if v >= 0. {
                    next.push(q);
                }
                p = q;
            }
            std::mem::swap(&mut poly, &mut next);
        }
        for &[x, y, z] in &poly {
            let run = dir[0] * x + dir[1] * y;
            if z - margin < result.0 * run {
                *result = ((z - margin) / run, Some(f.solid));
            }
        }
        false
    });
    if let (ratio, Some(id)) = result {
        slope.limit = ratio.atan().to_degrees();
        slope.component = name(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_hotend_and_duct_have_distinct_local_clearances() {
        let local = |x: f64, y: f64, z: f64| {
            let obstacle = [[[x, y, z], [x + 0.02, y, z], [x, y + 0.02, z]]];
            contact(&obstacle, [[0.; 3]; 2], 0.2)
        };
        assert_eq!(local(3., 0., 2.4), None);
        assert_eq!(local(3., 0., 2.6), Some(name(22)));
        assert_eq!(local(9., -11., 5.4), None);
        assert_eq!(local(16., -11., 5.4), Some(name(23)));
        assert_eq!(local(25., 69., 5.4), None);
        assert_eq!(local(0., 69., 5.4), Some(name(23)));
    }
    #[test]
    fn mid_move_and_clearance_under_rear_housing() {
        let path = [[-50., 0., 0.], [50., 0., 0.]];
        let obstacle = |z| [[[-0.1, 55., z], [0.1, 55., z], [0., 55.1, z]]];
        assert_eq!(contact(&obstacle(5.25), path, 0.2), Some(name(23)));
        assert_eq!(contact(&obstacle(5.25), path, 0.), None);
        for p in path {
            assert_eq!(contact(&obstacle(5.25), [p, p], 0.2), None);
        }
        assert_eq!(contact(&obstacle(5.25), [[0., 110., 0.]; 2], 0.2), None);
        assert!((dimensions().0 - 2.7).abs() < 0.001, "{:?}", dimensions());
    }
}
