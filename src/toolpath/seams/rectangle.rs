//! Aligned seams on an isolated, rotated rectangular prism. At equal
//! visibility even one grid unit in a corner can change the winning turn.
//! Reconstruct just the four scoring sites once, never the printed beads.
use super::grid::{
    GRID, Quad, V, cap, cost, cross, dot, inset, miters, norm, outline, scaled, truncated,
};
use super::{Band, Generator, Mesh, Point2, Seam, length};
use crate::walls::Sequence;

const INDICES: [usize; 4] = [0, 1, 2, 3];

// The radius stored at a skeletal node is the distance to the last
// incident segment in sweep order. Projection and radius both truncate.
fn radius(p: Quad, i: usize, center: V) -> f64 {
    let (a, b) = [i, (i + 1) % 4, (i + 3) % 4]
        .map(|edge| {
            let (a, b) = (p[edge], p[(edge + 1) % 4]);
            if (a.x, a.y) < (b.x, b.y) {
                (a, b)
            } else {
                (b, a)
            }
        })
        .into_iter()
        .max_by(|&(a, b), &(c, d)| {
            a.x.total_cmp(&c.x)
                .then(a.y.total_cmp(&c.y))
                .then_with(|| cross(d - c, b - a).total_cmp(&0.))
        })
        .unwrap();
    let v = b - a;
    let foot = truncated(a + v * (dot(center - a, v) / dot(v, v)));
    norm(center - foot).trunc()
}

// For a rectangle the two end nodes of the medial axis are the
// intersections of the bisectors at either end of each shorter side.
fn junctions(p: Quad, bead: f64) -> Option<Quad> {
    let v = miters(p);
    let first = usize::from(norm(p[1] - p[0]) > norm(p[2] - p[1]));
    let mut wall = p;
    for i in [first, first + 2] {
        let j = (i + 1) % 4;
        let center = cap(&p, &v, i);
        let r = radius(p, i, center);
        if r <= bead {
            return None;
        }
        for k in [i, j] {
            wall[k] = center + truncated((p[k] - center) * (r - bead) / r);
        }
    }
    Some(wall)
}

pub(super) fn target(mesh: &Mesh, band: &Band, position: Point2) -> Option<Point2> {
    let opts = band.section.options;
    if opts.seam != Seam::Aligned || mesh.instance_z % 90. == 0. {
        return None;
    }
    let [outer] = band.section.walls.first()?.as_slice() else {
        return None;
    };
    let width = *outer.widths.first()?;
    if !outer.closed()
        || !crate::walls::rectangle(&outer.points)
        || outer.widths.iter().any(|w| *w != width)
    {
        return None;
    }

    // Undo placement before applying TriangleMeshSlicer's float matrix.
    // Test the result against the live wall below to reject other shapes,
    // extra object rotations or compensation. At a non-axial rotation
    // the rightmost vertex is a corner even on a subdivided box.
    let bounds = mesh.xy_bounds([0., 0.]);
    let center = bounds.center();
    let &[x, y, _] = mesh
        .triangles()
        .iter()
        .flatten()
        .find(|p| p[0] == bounds.max().x)?;
    let (x, y) = (x - center.x, y - center.y);
    let (s, c) = crate::mesh::rotation(mesh.instance_z);
    let (w, h) = ((c * x + s * y).abs() as f32, (c * y - s * x).abs() as f32);
    if w.min(h) <= width as f32 || (w - h).abs() < 0.001 {
        return None;
    }
    let (s, c) = (s as f32 * GRID as f32, c as f32 * GRID as f32);
    let p = [(w, -h), (w, h), (-w, h), (-w, -h)].map(|(x, y)| V {
        x: (f64::from(c * x - s * y) + 0.5).floor(),
        y: (f64::from(c * y + s * x) + 0.5).floor(),
    });
    let half = (scaled(width) / 2.).floor();
    let (outline, sites) = match opts.generator {
        Generator::Classic => (p, inset(p, half)),
        Generator::Arachne => {
            let pitch = scaled(crate::job::bead_pitch(width, band.thickness));
            let precise = opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
            let delta = scaled(width) - pitch;
            let q = outline(
                p,
                if precise { delta } else { delta / 2. },
                opts.wall_maximum_deviation,
            );
            let r = (pitch / 2.).floor();
            let bead = if precise { r - (half - r) } else { r };
            (q, junctions(q, bead)?)
        }
    };
    let origin = center + V::from(position);
    let points = sites.map(|site| Point2::from(origin + site / GRID));
    if points
        .iter()
        .any(|&a| !outer.points.iter().any(|&b| length(a, b) < 0.0001))
    {
        return None;
    }

    // Break ties in the generator's sweep order, before bead projection.
    let rear = INDICES
        .into_iter()
        .max_by_key(|&i| (outline[i].y as i64, outline[i].x as i64))?;
    let first = if opts.generator == Generator::Arachne && outline[rear].x >= 0. {
        rear
    } else {
        INDICES
            .into_iter()
            .max_by_key(|&i| (outline[i].x as i64, outline[i].y as i64))?
    };
    let scores = INDICES.map(|i| cost(sites, i));
    let best = INDICES
        .into_iter()
        .map(|i| (first + i) % 4)
        .min_by(|&i, &j| scores[i].total_cmp(&scores[j]))?;
    Some(points[best])
}
