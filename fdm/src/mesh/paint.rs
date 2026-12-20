//! Facet labels follow STL order, which is stable through pose and shrinkage
//! transforms. An empty table avoids allocating for unpainted meshes.
use super::{Mesh, Triangle};
use std::{collections::BTreeMap, io::Read, path::Path, sync::Arc};
mod brush;
pub use brush::SeamBrush;

// Keep the serialized form under 1 MiB, including the JSON envelope.
pub(super) const MAX_NODES: usize = 1_000_000;
const MAX_DEPTH: usize = 24;
const INVALID: &str = "Codice di pittura non valido.";
const TOO_LARGE: &str = "Suddivisione troppo complessa per la pittura delle facce.";

/// Independent Orca annotation streams with the same triangle subdivision format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaintTarget {
    #[default]
    Seam,
    Support,
    FuzzySkin,
}

impl PaintTarget {
    // Orca encodes only unpainted and selected facets for fuzzy skin.
    fn validate(self, map: &SeamMap) -> Result<(), String> {
        if self == Self::FuzzySkin
            && (map.colors.contains(&SeamPaint::Blocked) || map.detail.values().any(Node::blocked))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn key(self) -> &'static str {
        match self {
            Self::Seam => "paint_seam",
            Self::Support => "paint_supports",
            Self::FuzzySkin => "paint_fuzzy_skin",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SeamPaint {
    #[default]
    Clear,
    Enforced,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Leaf(SeamPaint),
    Split(Arc<Branch>),
}

#[derive(Debug, PartialEq, Eq)]
struct Branch {
    code: u8,
    children: Box<[Node]>,
    size: usize,
}

impl Node {
    fn blocked(&self) -> bool {
        match self {
            Self::Leaf(label) => *label == SeamPaint::Blocked,
            Self::Split(branch) => branch.children.iter().any(Self::blocked),
        }
    }

    fn size(&self) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Split(data) => data.size,
        }
    }

    fn branch(code: u8, children: Box<[Node]>) -> Self {
        let size = 1 + children.iter().map(Self::size).sum::<usize>();
        Self::Split(Arc::new(Branch {
            code,
            children,
            size,
        }))
    }

    // Orca stores children in natural order followed by the split nibble.
    // Read backwards to know the child count before allocating the branch.
    fn parse(
        bytes: &mut std::iter::Rev<std::slice::Iter<'_, u8>>,
        depth: usize,
    ) -> Result<Self, String> {
        let Some(&digit) = bytes.next() else {
            return Err(INVALID.into());
        };
        let code = match digit {
            b'0'..=b'9' => digit - b'0',
            b'A' => 10,
            _ => return Err(INVALID.into()),
        };
        Ok(match code {
            0 => Self::Leaf(SeamPaint::Clear),
            4 => Self::Leaf(SeamPaint::Enforced),
            8 => Self::Leaf(SeamPaint::Blocked),
            1 | 5 | 9 | 2 | 6 | 10 | 3 if depth < MAX_DEPTH => {
                let mut children = (0..=(code & 3))
                    .map(|_| Self::parse(bytes, depth + 1))
                    .collect::<Result<Vec<_>, _>>()?;
                children.reverse();
                Self::branch(code, children.into_boxed_slice())
            }
            _ => return Err(INVALID.into()),
        })
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Leaf(SeamPaint::Clear) => out.push('0'),
            Self::Leaf(SeamPaint::Enforced) => out.push('4'),
            Self::Leaf(SeamPaint::Blocked) => out.push('8'),
            Self::Split(b) => {
                for child in &b.children {
                    child.write(out);
                }
                out.push(b"0123456789A"[b.code as usize] as char);
            }
        }
    }

    fn visit(&self, t: Triangle, visitor: &mut impl FnMut(Triangle, SeamPaint)) {
        match self {
            Self::Leaf(c) => visitor(t, *c),
            Self::Split(b) => {
                for (child, part) in b.children.iter().zip(divide(t, b.code)) {
                    child.visit(part, visitor);
                }
            }
        }
    }
}

// One split bisects the edge opposite the special vertex. Two splits
// leave that edge intact. The four-way case has a central triangle.
pub(super) fn divide(mut t: Triangle, code: u8) -> [Triangle; 4] {
    t.rotate_left((code >> 2) as usize);
    let [a, b, c] = t;
    let [ab, bc, ca] =
        [(a, b), (b, c), (c, a)].map(|(p, q)| std::array::from_fn(|i| p[i].midpoint(q[i])));
    match code & 3 {
        1 => [[a, b, bc], [bc, c, a], t, t],
        2 => [[a, ab, ca], [ab, b, ca], [b, c, ca], t],
        3 => [[a, ab, ca], [ab, b, bc], [bc, c, ca], [ab, bc, ca]],
        _ => unreachable!(),
    }
}

/// A cheap snapshot for undo and for sharing paint with a placed mesh.
/// Only mixed faces need a tree. All coordinates derive from the current
/// triangle vertices, including after non-uniform shrink compensation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeamMap {
    colors: Arc<Vec<SeamPaint>>,
    detail: Arc<BTreeMap<usize, Node>>,
    extra: usize,
}

impl From<Vec<SeamPaint>> for SeamMap {
    fn from(colors: Vec<SeamPaint>) -> Self {
        Self {
            colors: Arc::new(colors),
            ..Self::default()
        }
    }
}

impl SeamMap {
    pub fn labels(&self) -> &[SeamPaint] {
        &self.colors
    }
    pub(super) fn append_at(
        &mut self,
        source: &Self,
        offset: usize,
        count: usize,
    ) -> Result<(), String> {
        for face in 0..source.colors.len() {
            if source.uniform(face) != Some(SeamPaint::Clear) {
                self.put(offset + face, source.root(face), count)?;
            }
        }
        Ok(())
    }

    pub(super) fn write_code(&self, face: usize, out: &mut String) {
        self.root(face).write(out)
    }

    pub(super) fn set_code(&mut self, face: usize, code: &str, count: usize) -> Result<(), String> {
        let mut bytes = code.as_bytes().iter().rev();
        let root = Node::parse(&mut bytes, 0)?;
        if bytes.next().is_some() {
            return Err(INVALID.into());
        }
        self.put(face, root, count)
    }

    pub fn split_faces(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.detail.keys().copied()
    }

    pub fn uniform(&self, face: usize) -> Option<SeamPaint> {
        if self.detail.contains_key(&face) {
            None
        } else {
            Some(self.colors.get(face).copied().unwrap_or_default())
        }
    }

    fn root(&self, face: usize) -> Node {
        self.detail
            .get(&face)
            .cloned()
            .unwrap_or_else(|| Node::Leaf(self.colors.get(face).copied().unwrap_or_default()))
    }

    fn put(&mut self, face: usize, root: Node, count: usize) -> Result<(), String> {
        let extra = self.extra + root.size() - self.root(face).size();
        if count + extra > MAX_NODES {
            return Err(TOO_LARGE.into());
        }
        self.extra = extra;
        if self.colors.is_empty() {
            Arc::make_mut(&mut self.colors).resize(count, SeamPaint::Clear);
        }
        match root {
            Node::Leaf(color) => {
                if !self.detail.is_empty() {
                    Arc::make_mut(&mut self.detail).remove(&face);
                }
                Arc::make_mut(&mut self.colors)[face] = color;
            }
            _ => {
                if self.colors[face] != SeamPaint::Clear {
                    Arc::make_mut(&mut self.colors)[face] = SeamPaint::Clear;
                }
                Arc::make_mut(&mut self.detail).insert(face, root);
            }
        }
        Ok(())
    }
}

impl Mesh {
    /// Uniform labels, with Clear for mixed faces. For lossless snapshots
    /// and replacements use seam_map. Empty means every face is clear.
    pub fn seam_paint(&self) -> &[SeamPaint] {
        &self.paint.colors
    }

    pub fn seam_map(&self) -> &SeamMap {
        &self.paint
    }

    pub fn facet_map(&self, target: PaintTarget) -> &SeamMap {
        match target {
            PaintTarget::Seam => &self.paint,
            PaintTarget::Support => &self.supports,
            PaintTarget::FuzzySkin => &self.fuzzy_skin,
        }
    }

    fn facet_map_mut(&mut self, target: PaintTarget) -> &mut SeamMap {
        match target {
            PaintTarget::Seam => &mut self.paint,
            PaintTarget::Support => &mut self.supports,
            PaintTarget::FuzzySkin => &mut self.fuzzy_skin,
        }
    }

    pub fn visit_seam_face(&self, face: usize, visitor: impl FnMut(Triangle, SeamPaint)) {
        self.visit_painted_face(PaintTarget::Seam, face, visitor);
    }

    pub fn visit_painted_face(
        &self,
        target: PaintTarget,
        face: usize,
        mut visitor: impl FnMut(Triangle, SeamPaint),
    ) {
        if let Some(&t) = self.faces.get(face) {
            self.facet_map(target).root(face).visit(t, &mut visitor);
        }
    }

    pub fn set_seam_paint(&mut self, paint: impl Into<SeamMap>) -> Result<(), String> {
        self.set_facet_paint(PaintTarget::Seam, paint)
    }

    pub fn set_facet_paint(
        &mut self,
        target: PaintTarget,
        paint: impl Into<SeamMap>,
    ) -> Result<(), String> {
        let paint = paint.into();
        if !paint.colors.is_empty() && paint.colors.len() != self.face_count() {
            return Err("Numero di facce incompatibile con il modello.".into());
        }
        target.validate(&paint)?;
        *self.facet_map_mut(target) =
            if paint.detail.is_empty() && paint.colors.iter().all(|&p| p == SeamPaint::Clear) {
                SeamMap::default()
            } else {
                paint
            };
        Ok(())
    }

    pub fn paint_face(&mut self, face: usize, color: SeamPaint) -> Result<(), String> {
        self.paint_facet(PaintTarget::Seam, face, color)
    }

    pub fn paint_facet(
        &mut self,
        target: PaintTarget,
        face: usize,
        color: SeamPaint,
    ) -> Result<(), String> {
        if face >= self.face_count() {
            return Err("Indice della faccia fuori dai limiti del modello.".into());
        }
        if target == PaintTarget::FuzzySkin && color == SeamPaint::Blocked {
            return Err(INVALID.into());
        }
        if self.facet_map(target).uniform(face) == Some(color) {
            return Ok(());
        }
        let count = self.face_count();
        self.facet_map_mut(target)
            .put(face, Node::Leaf(color), count)
    }

    // FNV-1a detects accidental attachment to another mesh with the same
    // face count, including after reordering. Always use the source mesh.
    fn signature(&self) -> String {
        let hash = self
            .faces
            .iter()
            .flatten()
            .flatten()
            .flat_map(|x| x.to_le_bytes())
            .fold(0xcbf29ce484222325u64, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
            });
        format!("{hash:016x}")
    }

    /// Concatenate the self-delimiting Orca paint_seam codes in STL order.
    pub fn seam_paint_json(&self) -> String {
        self.facet_paint_json(PaintTarget::Seam)
    }

    pub fn facet_paint_json(&self, target: PaintTarget) -> String {
        let map = self.facet_map(target);
        let mut codes = String::with_capacity(self.face_count() + map.extra);
        for i in 0..self.face_count() {
            map.write_code(i, &mut codes);
        }
        serde_json::json!({"stl_fnv64":self.signature(),(target.key()):codes}).to_string()
    }

    pub fn read_seam_paint(&self, path: &Path) -> Result<SeamMap, String> {
        self.read_facet_paint(PaintTarget::Seam, path)
    }

    pub fn read_facet_paint(&self, target: PaintTarget, path: &Path) -> Result<SeamMap, String> {
        const LIMIT: u64 = 1 << 20;
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("Indica un file JSON regolare.".into());
        }
        let mut data = Vec::new();
        file.take(LIMIT + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() as u64 > LIMIT {
            return Err("Il file di pittura supera 1 MiB.".into());
        }
        self.decode_facet_paint(target, &data)
    }

    pub fn decode_seam_paint(&self, data: &[u8]) -> Result<SeamMap, String> {
        self.decode_facet_paint(PaintTarget::Seam, data)
    }

    pub fn decode_facet_paint(&self, target: PaintTarget, data: &[u8]) -> Result<SeamMap, String> {
        let json: serde_json::Value = serde_json::from_slice(data).map_err(|e| e.to_string())?;
        let codes = json[target.key()]
            .as_str()
            .ok_or_else(|| format!("Manca {}.", target.key()))?;
        if codes.len() < self.face_count() || json["stl_fnv64"] != self.signature() {
            return Err(
                "La pittura appartiene a un altro modello o a un diverso ordine delle facce."
                    .into(),
            );
        }
        if codes.len() > MAX_NODES {
            return Err(TOO_LARGE.into());
        }
        let mut paint = SeamMap::default();
        let mut bytes = codes.as_bytes().iter().rev();
        for face in (0..self.face_count()).rev() {
            let root = Node::parse(&mut bytes, 0)?;
            if root != Node::Leaf(SeamPaint::Clear) {
                paint.put(face, root, self.face_count())?;
            }
        }
        if bytes.next().is_some() {
            return Err(INVALID.into());
        }
        target.validate(&paint)?;
        Ok(paint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FACE: Triangle = [[0., 0., 0.], [8., 0., 0.], [0., 8., 0.]];

    #[test]
    fn every_split_preserves_winding_area_and_serialization_order() {
        for digit in b"15926A3" {
            let code = (*digit as char).to_digit(16).unwrap() as u8;
            let n = (code & 3) as usize + 1;
            let mut size = 0.;
            for (i, [a, b, c]) in divide(FACE, code).into_iter().take(n).enumerate() {
                let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
                assert!(area > 0.);
                size += area;
                let mut text = vec![b'0'; n];
                text[i] = b'4';
                text.push(*digit);
                let node = Node::parse(&mut text.iter().rev(), 0).unwrap();
                let mut output = String::new();
                node.write(&mut output);
                assert_eq!(output.as_bytes(), text);
                let mut selected = vec![];
                node.visit(FACE, &mut |t, c| {
                    if c == SeamPaint::Enforced {
                        selected.push(t)
                    }
                });
                assert_eq!(selected, vec![[a, b, c]]);
            }
            assert_eq!(size, 64.);
        }
    }

    #[test]
    fn nested_split_respects_rotated_special_vertex() {
        let root = Node::parse(&mut b"0485341".iter().rev(), 0);
        assert!(root.is_err());
        let root = Node::parse(&mut b"40851".iter().rev(), 0).unwrap();
        let mut leaves = Vec::new();
        root.visit(FACE, &mut |t, c| leaves.push((t, c)));
        assert_eq!(leaves.len(), 3);
        assert_eq!(
            leaves[0],
            (
                [[0., 0., 0.], [8., 0., 0.], [4., 4., 0.]],
                SeamPaint::Enforced
            )
        );
        assert_eq!(
            leaves[2],
            (
                [[2., 2., 0.], [4., 4., 0.], [0., 8., 0.]],
                SeamPaint::Blocked
            )
        );
    }
}
