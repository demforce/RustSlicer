//! Circular screen-space brush swept between two samples. Splitting
//! refines only the annotation. No new vertices enter the STL topology.
use super::{MAX_DEPTH, MAX_NODES, Mesh, Node, SeamMap, SeamPaint, TOO_LARGE, Triangle, divide};
use crate::{mesh::Point, slice::Point2};
use geo::{Distance, Euclidean, Line};

/// Project points onto an orthographic plane in millimetres. A stationary
/// brush (from == to) paints a disk. A drag paints a capsule.
#[derive(Clone, Copy, Debug)]
pub struct SeamBrush {
    pub from: Point2,
    pub to: Point2,
    pub radius: f64,
    pub color: SeamPaint,
}

impl SeamBrush {
    pub fn contains(&self, p: Point2) -> bool {
        Euclidean.distance(&Line::new(self.from, self.to), &geo::Point::from(p)) <= self.radius
    }

    fn intersects(&self, uv: [Point2; 3]) -> bool {
        let t = geo::Triangle::from(uv);
        Euclidean.distance(&t, &Line::new(self.from, self.to)) <= self.radius
    }

    fn division(&self, t: Triangle) -> Option<u8> {
        let limit = (self.radius / 5.).min(0.05).powi(2);
        let mut count = 0;
        let mut selected = 0;
        let mut kept = 0;
        for i in 0..3 {
            let a = t[(i + 1) % 3];
            let b = t[(i + 2) % 3];
            if (0..3).map(|j| (a[j] - b[j]).powi(2)).sum::<f64>() > limit {
                count += 1;
                selected = i as u8;
            } else {
                kept = i as u8;
            }
        }
        match count {
            0 => None,
            1 => Some(1 + 4 * selected),
            2 => Some(2 + 4 * kept),
            _ => Some(3),
        }
    }
}

struct Stroke<'a> {
    brush: SeamBrush,
    project: &'a dyn Fn(Point) -> Point2,
    visible: &'a dyn Fn(usize, Point2) -> bool,
    remaining: usize,
}

impl Stroke<'_> {
    fn edit(
        &mut self,
        face: usize,
        t: Triangle,
        old: &Node,
        depth: usize,
    ) -> Result<Option<Node>, String> {
        self.remaining = self.remaining.checked_sub(1).ok_or(TOO_LARGE)?;
        let leaf = Node::Leaf(self.brush.color);
        if *old == leaf {
            return Ok(None);
        }
        let uv = t.map(self.project);
        if !uv.iter().flatten().all(|v| v.is_finite()) {
            return Err("Proiezione del pennello non valida.".into());
        }
        let inside = uv.iter().filter(|&&p| self.brush.contains(p)).count();
        if inside == 3 {
            let center = std::array::from_fn(|i| (uv[0][i] + uv[1][i] + uv[2][i]) / 3.);
            return Ok((self.visible)(face, center).then_some(leaf));
        }
        if inside == 0 && !self.brush.intersects(uv) {
            return Ok(None);
        }
        let code = match old {
            Node::Split(branch) => branch.code,
            Node::Leaf(_) => {
                let Some(code) = self.brush.division(t) else {
                    return Ok(None);
                };
                code
            }
        };
        if depth >= MAX_DEPTH {
            return Err(TOO_LARGE.into());
        }
        let mut changed = false;
        let count = (code & 3) as usize + 1;
        let mut children = Vec::with_capacity(count);
        for (i, part) in divide(t, code).into_iter().take(count).enumerate() {
            let prev = match old {
                Node::Leaf(_) => old,
                Node::Split(branch) => &branch.children[i],
            };
            let child = if let Some(new) = self.edit(face, part, prev, depth + 1)? {
                changed = true;
                new
            } else {
                prev.clone()
            };
            children.push(child);
        }
        if !changed {
            return Ok(None);
        }
        if matches!(children[0], Node::Leaf(_)) && children.iter().all(|n| n == &children[0]) {
            return Ok(children.pop());
        }
        Ok(Some(Node::branch(code, children.into_boxed_slice())))
    }
}

impl Mesh {
    /// Build an atomic edit on candidate faces. The caller supplies both
    /// the projection and a visibility test for the center of each leaf.
    pub fn paint_stroke(
        &self,
        brush: SeamBrush,
        faces: impl IntoIterator<Item = usize>,
        project: impl Fn(Point) -> Point2,
        visible: impl Fn(usize, Point2) -> bool,
    ) -> Result<Option<SeamMap>, String> {
        self.facet_stroke(super::PaintTarget::Seam, brush, faces, project, visible)
    }

    pub fn facet_stroke(
        &self,
        target: super::PaintTarget,
        brush: SeamBrush,
        faces: impl IntoIterator<Item = usize>,
        project: impl Fn(Point) -> Point2,
        visible: impl Fn(usize, Point2) -> bool,
    ) -> Result<Option<SeamMap>, String> {
        let paint = self.facet_map(target);
        if target == super::PaintTarget::FuzzySkin && brush.color == SeamPaint::Blocked
            || !(0.05..=1000.).contains(&brush.radius)
            || !brush.from.into_iter().chain(brush.to).all(f64::is_finite)
        {
            return Err("Pennello non valido.".into());
        }
        let mut stroke = Stroke {
            brush,
            project: &project,
            visible: &visible,
            remaining: 2 * MAX_NODES,
        };
        let mut edited = None;
        for face in faces {
            let &t = self
                .faces
                .get(face)
                .ok_or("Indice della faccia fuori dai limiti dello STL.")?;
            if let Some(new) = stroke.edit(face, t, &paint.root(face), 0)? {
                edited
                    .get_or_insert_with(|| paint.clone())
                    .put(face, new, self.face_count())?;
            }
        }
        Ok(edited)
    }
}
