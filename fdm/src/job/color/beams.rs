//! Pairwise interlocking in the object's rotated coordinate system.
//! Mark touched voxels, dilate both shells with a prism, and remove cells
//! touching air before replacing each half-cell with its owner's material.
use super::{Settings, regions::Partition};
use crate::walls::inset;
use geo::{
    BooleanOps, BoundingRect, Contains, Coord, MapCoords, MultiPolygon as Shape, Point, Polygon,
    Rect, algorithm::bool_ops::unary_union,
};
use std::collections::{BTreeMap, BTreeSet};

type Cell = [i64; 3];
type Cells = BTreeSet<Cell>;
const LIMIT: &str = "La griglia degli incastri supera il limite di lavoro.";

struct Grid {
    center: Coord,
    size: f64,
    height: i64,
    sin: f64,
    cos: f64,
    work: usize,
}

impl Grid {
    fn new(center: Coord, c: Settings) -> Self {
        let (sin, cos) = c.orientation.to_radians().sin_cos();
        Self {
            center,
            size: 2. * c.beam_width,
            height: 2 * i64::from(c.layers),
            sin,
            cos,
            work: 16_000_000,
        }
    }
    fn local(&self, p: Coord) -> Coord {
        let q = p - self.center;
        Coord {
            x: q.x * self.cos - q.y * self.sin,
            y: q.x * self.sin + q.y * self.cos,
        }
    }
    fn world(&self, p: Coord) -> Coord {
        self.center
            + Coord {
                x: p.x * self.cos + p.y * self.sin,
                y: p.y * self.cos - p.x * self.sin,
            }
    }
    fn charge(&mut self, n: usize) -> Result<(), String> {
        self.work = self.work.checked_sub(n).ok_or(LIMIT)?;
        Ok(())
    }
    // Visit each intersected cell in crossing order, taking X first at a tie.
    fn walk(
        &mut self,
        a: Coord,
        b: Coord,
        z: i64,
        shift: f64,
        set: &mut Cells,
    ) -> Result<(), String> {
        let start = [a.x / self.size + shift, a.y / self.size + shift];
        let end = [b.x / self.size + shift, b.y / self.size + shift];
        let mut cell = start.map(|v| v.floor() as i64);
        let last = end.map(|v| v.floor() as i64);
        loop {
            self.charge(1)?;
            set.insert([cell[0], cell[1], z]);
            if set.len() > 500_000 {
                return Err(LIMIT.into());
            }
            if cell == last {
                break;
            }
            let step = |i: usize| {
                if cell[i] == last[i] {
                    f64::INFINITY
                } else {
                    (cell[i] as f64 + f64::from(end[i] > start[i]) - start[i]) / (end[i] - start[i])
                }
            };
            let axis = usize::from(step(1) < step(0));
            cell[axis] += if end[axis] > start[axis] { 1 } else { -1 };
        }
        Ok(())
    }
    fn shell(&mut self, shapes: &[Shape], k: u32, air: bool) -> Result<Cells, String> {
        let mut touches = Cells::new();
        let shift = if k.is_multiple_of(2) { 0.5 } else { 0. };
        let empty = Shape::empty();
        let mut prev = &empty;
        // Only the union gets a ghost top layer, to protect its exposed roof.
        for (i, current) in shapes.iter().chain(air.then_some(&empty)).enumerate() {
            let z = (i as i64 + if shift > 0. { self.height / 2 } else { 0 }) / self.height;
            for piece in current {
                for ring in std::iter::once(piece.exterior()).chain(piece.interiors()) {
                    for l in ring.lines() {
                        self.walk(l.start, l.end, z, shift, &mut touches)?;
                    }
                }
            }
            if prev != current {
                // Area samples are centered half a cell lower than the
                // contour walk, including the plane just below layer zero.
                let z = (i as i64 - if shift == 0. { self.height / 2 } else { 0 })
                    .div_euclid(self.height);
                let skin = prev.xor(current);
                let skin = inset(&inset(&skin, self.size / 2.), -self.size / 2.);
                for p in &skin {
                    let Some(b) = p.bounding_rect() else {
                        continue;
                    };
                    let coord = |x: f64| (x / self.size + shift).floor() as i64;
                    let xs = coord(b.min().x)..=coord(b.max().x);
                    let ys = coord(b.min().y)..=coord(b.max().y);
                    for y in ys {
                        for x in xs.clone() {
                            self.charge(1)?;
                            let center = |v: i64| (v as f64 + 0.5 - shift) * self.size;
                            if p.contains(&Point::new(center(x), center(y))) {
                                touches.insert([x, y, z]);
                                if touches.len() > 500_000 {
                                    return Err(LIMIT.into());
                                }
                            }
                        }
                    }
                }
            }
            prev = current;
        }
        let mut cells = Cells::new();
        if touches.is_empty() {
            return Ok(cells);
        }
        let side = k as usize;
        let size = side.checked_pow(3).ok_or(LIMIT)?;
        self.charge(size.checked_mul(touches.len()).ok_or(LIMIT)?)?;
        let half = i64::from(k) / 2;
        let range = -half..(i64::from(k) - half);
        let distance = |v: i64| {
            v.abs() * size as i64
                / if v < 0 {
                    half.max(1)
                } else {
                    (range.end - 1).max(1)
                }
        };
        for x in range.clone() {
            for y in range.clone() {
                if distance(x) + distance(y) > size as i64 {
                    continue;
                }
                for z in range.clone() {
                    for &[i, j, l] in &touches {
                        if l + z >= 0 {
                            cells.insert([x + i, y + j, z + l]);
                            if cells.len() > 500_000 {
                                return Err(LIMIT.into());
                            }
                        }
                    }
                }
            }
        }
        Ok(cells)
    }

    fn masks(&self, cells: Cells) -> BTreeMap<i64, [Shape; 2]> {
        let mut groups = BTreeMap::<i64, [Vec<Polygon>; 2]>::new();
        for [i, j, z] in cells {
            let at = [i as f64 * self.size, j as f64 * self.size];
            for (axis, group) in groups.entry(z).or_default().iter_mut().enumerate() {
                let mut end = at.map(|x| x + self.size);
                end[axis] -= self.size / 2.;
                group.push(Rect::new(at, end).to_polygon());
            }
        }
        groups
            .into_iter()
            .map(|(z, masks)| {
                (
                    z,
                    masks.map(|rects| unary_union(&rects).map_coords(|p| self.world(p))),
                )
            })
            .collect()
    }
}

pub(super) fn apply(layers: &mut [Partition], center: Coord, cfg: Settings) -> Result<(), String> {
    let mut grid = Grid::new(center, cfg);
    // Keep offsets and rotated cell corners within the coordinate domain.
    if grid.size > 1e7 {
        return Err(LIMIT.into());
    }
    let mut points = 2_000_000usize;
    let slots: Vec<_> = layers
        .iter()
        .flat_map(|l| l.keys().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    for (j, &a) in slots.iter().enumerate() {
        for &b in &slots[j + 1..] {
            // The unassigned body uses the first extruder for its outer wall.
            if a == 0 && b == 1 {
                continue;
            }
            let rotated = |id| {
                layers
                    .iter()
                    .map(|l| {
                        l.get(&id)
                            .map_or_else(Shape::empty, |r| r.map_coords(|p| grid.local(p)))
                    })
                    .collect::<Vec<_>>()
            };
            let (left, right) = (rotated(a), rotated(b));
            let mut cells = grid.shell(&left, cfg.cells, false)?;
            let other = grid.shell(&right, cfg.cells, false)?;
            cells.retain(|p| other.contains(p));
            if cells.is_empty() {
                continue;
            }
            if cfg.avoid > 0 {
                let whole: Vec<_> = left.iter().zip(&right).map(|(x, y)| x.union(y)).collect();
                let air = grid.shell(&whole, cfg.avoid, true)?;
                cells.retain(|p| !air.contains(p));
            }
            let masks = grid.masks(cells);
            for (index, row) in layers.iter_mut().enumerate() {
                let group = index as i64 / grid.height;
                let Some(pair) = masks.get(&group) else {
                    continue;
                };
                let first = &pair[(index / cfg.layers as usize) % 2];
                // Obtain the other half of the same cells by shifting the
                // phase along the current beam axis.
                let axis = (index / cfg.layers as usize) % 2;
                let second = first.map_coords(|p| {
                    let mut q = grid.local(p);
                    if axis == 0 {
                        q.x += grid.size / 2.;
                    } else {
                        q.y += grid.size / 2.;
                    }
                    grid.world(q)
                });
                let x = row.remove(&a).unwrap_or_else(Shape::empty);
                let y = row.remove(&b).unwrap_or_else(Shape::empty);
                let body = x.union(&y);
                let x = x
                    .difference(&second)
                    .union(&body.intersection(first))
                    .intersection(&body);
                let y = body.difference(&x);
                for (id, region) in [(a, x), (b, y)] {
                    if !region.0.is_empty() {
                        use geo::CoordsIter;
                        points = points.checked_sub(region.coords_count()).ok_or(LIMIT)?;
                        row.insert(id, region);
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Area;
    fn halves() -> Vec<Partition> {
        let rect = |a, b| Shape::from(Rect::new([a, -8.], [b, 8.]).to_polygon());
        vec![BTreeMap::from([(0, rect(-8., 0.)), (2, rect(0., 8.))]); 12]
    }
    fn config() -> Settings {
        Settings {
            beams: true,
            beam_width: 1.,
            layers: 2,
            orientation: 0.,
            cells: 2,
            avoid: 0,
            ..Default::default()
        }
    }
    #[test]
    fn halves_change_axis_every_two_layers_and_preserve_the_union() {
        let mut rows = halves();
        apply(&mut rows, [0., 0.].into(), config()).unwrap();
        for (i, row) in rows.iter().enumerate() {
            let (a, b) = (&row[&0], &row[&2]);
            assert!((a.union(b).unsigned_area() - 256.).abs() < 1e-6);
            assert!(a.intersection(b).unsigned_area() < 1e-6);
            assert_eq!(a.contains(&Point::new(0.25, 1.25)), i % 4 < 2);
            assert_eq!(a.contains(&Point::new(1.25, 0.25)), i % 4 >= 2);
        }
    }
    #[test]
    fn wider_boundary_protection_keeps_external_skin_and_interior_beams() {
        let mut rows = halves();
        let mut cfg = config();
        cfg.avoid = 2;
        apply(&mut rows, [0., 0.].into(), cfg).unwrap();
        assert!(!rows[0][&0].contains(&Point::new(0.25, 1.25)));
        assert!(rows[4][&0].contains(&Point::new(0.25, 1.25)));
        assert!(!rows[4][&0].contains(&Point::new(0.25, 7.25)));
    }
    #[test]
    fn rotated_contacts_do_not_move_with_bed_coordinates_or_cover_a_third_region() {
        let run = |offset: Coord| {
            let mut rows = halves();
            for row in &mut rows {
                let island = Shape::from(Rect::new([-0.5, -0.5], [0.5, 0.5]).to_polygon());
                for shape in row.values_mut() {
                    *shape = shape.difference(&island).map_coords(|p| p + offset);
                }
            }
            apply(
                &mut rows,
                offset,
                Settings {
                    orientation: 35.,
                    ..config()
                },
            )
            .unwrap();
            let a = rows[5][&0].map_coords(|p| p - offset);
            let b = rows[5][&2].map_coords(|p| p - offset);
            assert!((a.union(&b).unsigned_area() - 255.).abs() < 1e-4);
            assert!(!a.contains(&Point::new(0., 0.)) && !b.contains(&Point::new(0., 0.)));
            a
        };
        let a = run([0., 0.].into());
        let b = run([51., 71.].into());
        assert!(a.xor(&b).unsigned_area() < 1e-4);
    }
    #[test]
    fn huge_kernel_is_rejected_without_allocating_its_cube() {
        let mut rows = halves();
        assert!(
            apply(
                &mut rows,
                [0., 0.].into(),
                Settings {
                    cells: i32::MAX as u32,
                    ..config()
                }
            )
            .is_err()
        );
    }
}
