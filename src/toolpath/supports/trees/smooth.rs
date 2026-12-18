//! Fair the path between fixed junctions before building the branch shells.
//! Each batch is ordered from the interface down towards the plate.
use super::{CrossSection, EPS, Point2, Rc, Space, Tree, length, pinned};
use geo::Line;

pub(super) fn branches(batch: &mut [CrossSection], spaces: &[Rc<Space>], tree: Tree, width: f64) {
    if batch.len() < 3 {
        return;
    }
    let mut incoming: Vec<_> = batch.iter().map(|w| vec![0u8; w.nodes.len()]).collect();
    for (layer, counts) in batch.iter().zip(incoming.iter_mut().skip(1)) {
        for &j in layer.links.iter().flatten() {
            counts[j] += 1;
        }
    }
    let mut path = Vec::new();
    let mut points = Vec::new();
    let mut buffer = Vec::new();
    for k in 0..batch.len() - 2 {
        for j in 0..batch[k].nodes.len() {
            if incoming[k][j] == 1 && !pinned(&batch[k].nodes[j]) {
                continue;
            }
            path.clear();
            path.push(j);
            let mut j = j;
            for i in k..batch.len() - 1 {
                let Some(child) = batch[i].links[j] else {
                    break;
                };
                j = child;
                path.push(j);
                if incoming[i + 1][j] != 1 || pinned(&batch[i + 1].nodes[j]) {
                    break;
                }
            }
            let n = path.len();
            if n < 3 {
                continue;
            }
            let chain = &mut batch[k..k + n];
            points.clear();
            points.extend(
                chain
                    .iter()
                    .zip(&path)
                    .map(|(w, &index)| w.nodes[index].center),
            );
            fair(&mut points, &mut buffer);
            // Averaging can cut across a corner or violate the angle limit
            // on a thinner layer. A failed check leaves the chain intact.
            let fits = chain
                .iter()
                .zip(&path)
                .enumerate()
                .skip(1)
                .all(|(i, (w, &index))| {
                    if length(points[i], points[i - 1]) > tree.reach(w.thickness, width) + EPS {
                        return false;
                    }
                    let p = w.nodes[index].center;
                    length(p, points[i]) < EPS
                        || super::super::segments::inside(
                            &spaces[w.index].centers,
                            Line::new(p, points[i]),
                        )
                });
            if fits {
                for ((w, &index), &p) in chain.iter_mut().zip(&path).zip(&points) {
                    w.nodes[index].center = p;
                }
            }
        }
    }
}

fn fair(points: &mut Vec<Point2>, buffer: &mut Vec<Point2>) {
    // Jacobi iterations use a snapshot so reversing a chain does not
    // change the smoothing direction. Leave both endpoints untouched.
    buffer.clone_from(points);
    for _ in 0..100 {
        for (next, t) in buffer[1..].iter_mut().zip(points.windows(3)) {
            *next = std::array::from_fn(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.);
        }
        std::mem::swap(points, buffer);
    }
}
