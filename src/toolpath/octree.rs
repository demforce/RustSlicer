//! Adaptive Cubic and Support Cubic. Build a sparse octree per connected
//! body, or a single shared tree when separate infills are disabled.
use super::{Band, Infill, LIMIT, Paths, Process, Region, anchors, internal, plane, walls};
use crate::{
    job::Settings,
    mesh::{Mesh, Point, Triangle},
};
use geo::{BooleanOps, MultiLineString, TriangulateEarcut};
use std::collections::{BTreeMap, VecDeque};

mod bundles;
mod hooks;
mod tree;
use tree::Tree;

#[derive(Default)]
pub(crate) struct Forest {
    trees: BTreeMap<usize, Tree>,
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn cross(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        a[j] * b[k] - a[k] * b[j]
    })
}

fn normal([a, b, c]: Triangle) -> Point {
    let v = cross(sub(b, a), sub(c, a));
    let norm = v[0].hypot(v[1]).hypot(v[2]);
    v.map(|d| d / norm)
}

impl Paths {
    // Match a shell to the sliced body by sampling just inside its faces.
    // The global shell numbering comes from STL manifold validation.
    fn shell_owner(&self, faces: &[Triangle], layers: &VecDeque<Band>, inset: f64) -> usize {
        let mut votes = BTreeMap::new();
        for &face in faces.iter().step_by((faces.len() / 8).max(1)) {
            let [a, b, c] = face;
            let n = normal(face);
            let p: Point = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3. - n[i] * inset);
            let mid = |layer: &Band| layer.top - layer.thickness * 0.5;
            let i = layers
                .partition_point(|layer| mid(layer) < p[2])
                .min(layers.len() - 1);
            let i = if i > 0 && p[2] - mid(&layers[i - 1]) < mid(&layers[i]) - p[2] {
                i - 1
            } else {
                i
            };
            if let Some(owner) = self
                .frames
                .owner_at(&layers[i], geo::Point::new(p[0], p[1]))
            {
                *votes.entry(owner).or_insert(0usize) += 1;
            }
        }
        votes
            .into_iter()
            .max_by_key(|&(_, count)| count)
            .map_or(0, |(id, _)| id)
    }

    pub(crate) fn prepare_octrees(
        &mut self,
        mesh: &Mesh,
        settings: Settings,
        p: Process,
        layers: &VecDeque<Band>,
        above: usize,
    ) -> Result<(), String> {
        let surface = self.surface;
        let nozzle = layers[0].section.options.nozzle;
        // Cell size follows the extrusion width, not the height-corrected
        // bead pitch. Automatic sizing uses the nozzle even for a fixed global width.
        let width = surface.sparse_width.unwrap_or(1.125 * nozzle);
        let edge = 600. * width * f64::from(surface.multiline) / f64::from(p.density);
        let bottom = mesh
            .triangles()
            .iter()
            .flatten()
            .map(|p| p[2])
            .fold(f64::INFINITY, f64::min);
        let [dx, dy] = settings.position;
        let mut parts = BTreeMap::<u32, Vec<Triangle>>::new();
        for (i, &tri) in mesh.triangles().iter().enumerate() {
            let shell = if self.frames.needs_bodies && surface.separated_infills {
                mesh.shells.as_ref().map_or(0, |ids| ids[i])
            } else {
                0
            };
            parts
                .entry(shell)
                .or_default()
                .push(tri.map(|[x, y, z]| [x + dx, y + dy, z - bottom]));
        }
        let mut bodies = BTreeMap::<usize, Vec<Triangle>>::new();
        if parts.len() == 1 {
            bodies.insert(0, parts.pop_first().unwrap().1);
        } else {
            for (_, mut part) in parts {
                let owner = self.shell_owner(&part, layers, settings.height);
                bodies.entry(owner).or_default().append(&mut part);
            }
        }
        let mut remaining = 1_000_000;
        for (id, faces) in bodies {
            let mut tree = Tree::new(faces.iter().flatten().copied(), edge);
            for face in faces {
                if p.pattern == Infill::AdaptiveCubic || normal(face)[2] > 0.707 {
                    tree.insert(face, &mut remaining)?;
                }
            }
            self.octrees.trees.insert(id, tree);
        }
        // Refine under the first solid layer of an internal roof. Use the
        // same shell projection as the bridge planner, before its support loop.
        if p.top > 0 || layers.iter().any(|b| b.extra_solid) {
            let count = layers.len();
            for i in usize::from(p.bottom).max(1)..count {
                let layer = &layers[i];
                if layer.top - layer.thickness + super::EPS < surface.bottom.thickness
                    && p.bottom > 0
                {
                    continue;
                }
                let later = layers.range(i + 1..(i + above + 1).min(count));
                if let Some(roof) = internal::roof(layer, later, count, p, surface) {
                    let z = layer.top - layer.thickness + self.raft_lift;
                    for patch in roof.iter() {
                        let id = self.frames.sparse_owner(layer, patch);
                        let key = self.octrees.key(id);
                        let tree = self.octrees.trees.get_mut(&key).unwrap();
                        for triangle in patch.earcut_triangles_iter() {
                            tree.insert(
                                triangle.to_array().map(|c| [c.x, c.y, z]),
                                &mut remaining,
                            )?;
                        }
                    }
                }
                if p.top > 0
                    && (i + usize::from(p.top) >= count
                        || layers[count - 1].top - layer.top + super::EPS < surface.top.thickness)
                {
                    break;
                }
            }
        }
        for tree in self.octrees.trees.values_mut() {
            tree.finish();
        }
        Ok(())
    }

    pub(super) fn cubic_sections(
        &mut self,
        layer: &Band,
        region: &Region,
        bead: f64,
        group: usize,
    ) -> Result<(), String> {
        let contours = layer.sparse_contours(region, bead, self.surface.overlap);
        let count = self.surface.multiline;
        let mut sliced = BTreeMap::new();
        let budget = self.remaining.saturating_mul(2).max(2048);
        for (source, inner) in region.iter().zip(contours.iter()) {
            let key = self.octrees.key(self.frames.sparse_owner(layer, source));
            let rows = match sliced.entry(key) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    let tree = &self.octrees.trees[&key];
                    let rows = tree.rows(layer.top + self.raft_lift, budget)?;
                    let lines = if count > 1 {
                        let paths = bundles::route(rows, group, bead, count, budget)?;
                        anchors::outlines(paths, count, bead, budget)?
                    } else {
                        rows
                    };
                    e.insert(lines)
                }
            };
            for mask in &inner.mask {
                let clipped = if mask.interiors().is_empty()
                    && let Some(rect) = walls::box_bounds(mask.exterior())
                {
                    MultiLineString(
                        rows.iter()
                            .flat_map(|l| plane::clip_box(l, rect).0)
                            .collect(),
                    )
                } else if count == 1 {
                    // A polygon clip can exchange arms at a crossing. Keep
                    // each family independent until T joints have been found.
                    let mut families = [vec![], vec![], vec![]];
                    for l in rows.iter() {
                        let d = l.0[1] - l.0[0];
                        let k = if d.y.abs() < 0.01 * d.x.abs() {
                            0
                        } else if d.x * d.y > 0. {
                            1
                        } else {
                            2
                        };
                        families[k].push(l.clone());
                    }
                    MultiLineString(
                        families
                            .into_iter()
                            .filter(|v| !v.is_empty())
                            .flat_map(|v| mask.clip(&MultiLineString(v), false).0)
                            .collect(),
                    )
                } else {
                    mask.clip(rows, false)
                };
                let clipped = if count == 1 {
                    let limit = self.surface.anchor_max.resolve(bead);
                    hooks::bond(
                        clipped,
                        mask,
                        bead,
                        self.surface.anchor.resolve(bead).min(limit),
                        limit,
                    )
                } else {
                    // Anchor neighboring copies from left to right with stable ties.
                    let mut paths = anchors::rejoin(clipped);
                    paths.sort_by_cached_key(|line| {
                        line.coords()
                            .map(|p| ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64))
                            .min()
                    });
                    MultiLineString(paths)
                };
                self.link_groups(
                    inner.boundary.as_ref().unwrap_or(source),
                    mask,
                    clipped,
                    count,
                    bead,
                    anchors::Strokes::InteriorTips,
                )?;
            }
        }
        Ok(())
    }
}

impl Forest {
    fn key(&self, id: usize) -> usize {
        if self.trees.contains_key(&id) {
            id
        } else {
            *self.trees.first_key_value().unwrap().0
        }
    }
}
