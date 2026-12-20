//! Geometry-only 3MF Core. Flatten component transforms within each build item.
use crate::mesh::{Mesh, Point, Transform, Triangle};
use roxmltree::Node;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Read, Write},
    sync::Arc,
};
const LIMIT: usize = 64 * 1024 * 1024;
type Res<T> = Result<T, String>;
#[derive(Clone, Debug)]
pub struct Item {
    pub id: u32,
    pub name: String,
    pub mesh: Arc<Mesh>,
    source: Arc<Mesh>,
    pub transform: Transform,
    pub shift: Point,
}
impl Item {
    pub fn set_transform(&mut self, transform: Transform) -> Res<()> {
        let base = self.bounds()[0][2];
        self.mesh = Arc::new(self.source.transformed(transform)?);
        self.shift[2] = base - self.mesh.bounds().min[2];
        self.transform = transform;
        Ok(())
    }

    pub fn bounds(&self) -> [Point; 2] {
        [self.mesh.bounds().min, self.mesh.bounds().max]
            .map(|p| std::array::from_fn(|k| p[k] + self.shift[k]))
    }
    pub fn place(&mut self, xy: [f64; 2]) {
        let a = self.mesh.bounds().min;
        self.shift = [xy[0] - a[0], xy[1] - a[1], -a[2]];
    }
}
#[derive(Default, Clone, Debug)]
pub struct Scene {
    pub items: Vec<Item>,
    next: u32,
}
impl Scene {
    pub fn push(&mut self, name: String, mesh: Arc<Mesh>, shift: Point) -> Res<()> {
        if name.len() > 1024 {
            return Err("Nome oggetto troppo lungo".into());
        }
        if self.items.len() >= 1024
            || self
                .items
                .iter()
                .map(|i| i.mesh.face_count())
                .sum::<usize>()
                + mesh.face_count()
                > 500000
        {
            return Err("Scena oltre 1024 istanze o 500.000 facce".into());
        }
        self.next += 1;
        self.items.push(Item {
            id: self.next,
            name,
            source: mesh.clone(),
            transform: Transform::default(),
            mesh,
            shift,
        });
        Ok(())
    }
    pub fn duplicate(&mut self, index: usize) -> Res<()> {
        let item = self.items.get(index).ok_or("Oggetto assente")?.clone();
        self.push(format!("{} · copia", item.name), item.mesh, item.shift)?;
        let copy = self.items.last_mut().unwrap();
        copy.source = item.source;
        copy.transform = item.transform;
        Ok(())
    }
    pub fn read(bytes: &[u8], name: &str) -> Res<Self> {
        if bytes.len() > LIMIT {
            return Err("File oltre 64 MiB".into());
        }
        if bytes.starts_with(b"PK") {
            return decode(bytes);
        }
        let mut scene = Self::default();
        scene.push(name.into(), Arc::new(Mesh::from_stl(bytes)?), [0.; 3])?;
        Ok(scene)
    }
    pub fn merged(&self) -> Res<Mesh> {
        if let [item] = self.items.as_slice()
            && item.shift == [0.; 3]
        {
            return Ok((*item.mesh).clone());
        }
        let mut faces = vec![];
        for (n, item) in self.items.iter().enumerate() {
            let [a, b] = item.bounds();
            for other in &self.items[..n] {
                let [c, d] = other.bounds();
                if (0..3).all(|k| a[k] < d[k] && c[k] < b[k]) {
                    return Err(format!(
                        "Ingombri sovrapposti: {} e {}",
                        item.name, other.name
                    ));
                }
            }
            if faces.len() + item.mesh.face_count() > 500000
                || item.shift.iter().any(|v| !v.is_finite() || v.abs() > 2e6)
            {
                return Err("Scena fuori limite".into());
            }
            faces.extend(
                item.mesh
                    .triangles()
                    .iter()
                    .map(|t| t.map(|p| std::array::from_fn(|k| p[k] + item.shift[k]))),
            );
        }
        if faces.is_empty() {
            return Err("Scena vuota".into());
        }
        Mesh::validate(faces)
    }
    pub fn arrange(&mut self, size: [f64; 2], gap: f64, excluded: &[[[f64; 2]; 2]]) -> Res<()> {
        if !(0.1..=100.).contains(&gap) || size.iter().any(|x| !x.is_finite() || *x <= 0.) {
            return Err("Margine o volume non valido".into());
        }
        let mut tmp = self.clone();
        let (mut x, mut y, mut row) = (gap, gap, 0f64);
        for item in &mut tmp.items {
            let [a, b] = item.bounds();
            let (w, h) = (b[0] - a[0], b[1] - a[1]);
            loop {
                if x + w + gap > size[0] {
                    x = gap;
                    y += row + gap;
                    row = 0.;
                }
                if x + w + gap > size[0] || y + h + gap > size[1] {
                    return Err(format!("Non entra: {}", item.name));
                }
                if let Some([_, end]) = excluded.iter().find(|[a, b]| {
                    x + w + gap > a[0] && x < b[0] + gap && y + h + gap > a[1] && y < b[1] + gap
                }) {
                    x = end[0] + gap;
                    continue;
                }
                item.place([x, y]);
                x += w + gap;
                row = row.max(h);
                break;
            }
        }
        *self = tmp;
        Ok(())
    }
    /// The FDM reader accepts one printable build item. Keep all transformed
    /// shells in the same mesh so their relative positions survive import.
    pub fn export_for_fdm(&self, offset: [f64; 2]) -> Res<Vec<u8>> {
        if self.items.len() == 1 {
            return self.export(offset);
        }
        let mut scene = Self::default();
        scene.push("Piatto FDM".into(), Arc::new(self.merged()?), [0.; 3])?;
        scene.export(offset)
    }

    pub fn export(&self, offset: [f64; 2]) -> Res<Vec<u8>> {
        let base = self.merged()?.bounds().min[2];
        if offset.iter().any(|x| !x.is_finite()) {
            return Err(err("Posizione non valida"));
        }
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8"?><model unit="millimeter" xml:lang="it-IT" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><resources>"#,
        );
        let mut build = String::new();
        for i in &self.items {
            use std::fmt::Write;
            let id = i.id;
            let name = i
                .name
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('"', "&quot;")
                .replace('>', "&gt;");
            let [x, y, z] = i.shift;
            write!(
                build,
                r#"<item objectid="{id}" transform="1 0 0 0 1 0 0 0 1 {} {} {}"/>"#,
                x + offset[0],
                y + offset[1],
                z - base
            )
            .unwrap();
            write!(
                xml,
                r#"<object id="{id}" type="model" name="{name}"><mesh><vertices>"#
            )
            .unwrap();
            let mut vertices = BTreeMap::new();
            let mut triangles = String::new();
            for t in i.mesh.triangles() {
                let [a, b, c] = t.map(|p| {
                    let n = vertices.len();
                    *vertices.entry(p.map(f64::to_bits)).or_insert_with(|| {
                        let [x, y, z] = p;
                        write!(xml, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#).unwrap();
                        n
                    })
                });
                write!(triangles, r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#).unwrap();
                if xml.len() + triangles.len() > LIMIT - 4096 {
                    return Err("3MF oltre 64 MiB".into());
                }
            }
            xml.push_str("</vertices><triangles>");
            xml.push_str(&triangles);
            xml.push_str("</triangles></mesh></object>");
        }
        xml.push_str("</resources><build>");
        xml.push_str(&build);
        xml.push_str("</build></model>");
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (path, content) in [
            (
                "[Content_Types].xml",
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/3dmodel.model"/></Relationships>"#,
            ),
            ("3D/3dmodel.model", &xml),
        ] {
            writer
                .start_file(path, zip::write::SimpleFileOptions::default())
                .map_err(err)?;
            writer.write_all(content.as_bytes()).map_err(err)?;
        }
        let bytes = writer.finish().map_err(err)?.into_inner();
        decode(&bytes)?;
        Ok(bytes)
    }
}
fn err(e: impl std::fmt::Display) -> String {
    format!("3MF: {e}")
}
fn child<'a, 'b>(n: Node<'a, 'b>, tag: &str) -> Res<Node<'a, 'b>> {
    let mut iter = n.children().filter(|x| x.has_tag_name(tag));
    let result = iter.next().ok_or_else(|| err(tag))?;
    if iter.next().is_some() {
        return Err(err("Elemento duplicato"));
    }
    Ok(result)
}
fn attr<T: std::str::FromStr>(n: Node, key: &str) -> Res<T> {
    n.attribute(key)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| err(key))
}
fn matrix(n: Node) -> Res<[f64; 12]> {
    let s = n
        .attribute("transform")
        .unwrap_or("1 0 0 0 1 0 0 0 1 0 0 0");
    let mut m = [0.; 12];
    let mut nums = s.split_whitespace();
    for x in &mut m {
        *x = nums
            .next()
            .ok_or(err("Matrice"))?
            .parse::<f64>()
            .map_err(err)?;
        if !x.is_finite() {
            return Err(err("Matrice non finita"));
        }
    }
    if nums.next().is_some() {
        return Err(err("Matrice lunga"));
    }
    if determinant(&m).abs() < 1e-18 {
        return Err(err("Matrice singolare"));
    }
    Ok(m)
}
fn determinant(m: &[f64; 12]) -> f64 {
    m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
        + m[2] * (m[3] * m[7] - m[4] * m[6])
}
fn transform(mut t: Triangle, m: [f64; 12]) -> Triangle {
    if determinant(&m) < 0. {
        t.swap(1, 2)
    }
    t.map(|p| std::array::from_fn(|k| m[9 + k] + p[0] * m[k] + p[1] * m[k + 3] + p[2] * m[k + 6]))
}
fn parse_xml(s: &str) -> Res<roxmltree::Document<'_>> {
    let doc = roxmltree::Document::parse_with_options(
        s,
        roxmltree::ParsingOptions {
            nodes_limit: 1_200_000,
            ..Default::default()
        },
    )
    .map_err(err)?;
    if doc.descendants().any(|n| {
        n.ancestors().take(34).count() > 32
            || n.attribute("TargetMode") == Some("External")
            || n.attributes().any(|a| a.name() == "path")
    }) {
        return Err(err("Profondità o riferimento esterno"));
    }
    Ok(doc)
}
/// A machine archive must pass the replay checks, even if it also has model data.
pub fn has_gcode(bytes: &[u8]) -> Res<bool> {
    let zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(err)?;
    Ok(zip
        .file_names()
        .any(|name| name.to_ascii_lowercase().ends_with(".gcode")))
}
fn decode(bytes: &[u8]) -> Res<Scene> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(err)?;
    if zip.len() > 256 {
        return Err(err("Troppi elementi"));
    }
    let mut left = LIMIT;
    let mut parts = BTreeMap::new();
    let mut root = None;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(err)?;
        let name = f.name().to_owned();
        if f.enclosed_name().is_none()
            || name.contains(['\\', ':'])
            || name.split('/').any(|p| p == "..")
            || f.size() > left as u64
        {
            return Err(err("Percorso o dimensioni"));
        }
        let mut buf = Vec::new();
        f.take(left as u64 + 1).read_to_end(&mut buf).map_err(err)?;
        left = left
            .checked_sub(buf.len())
            .ok_or(err("Archivio troppo grande"))?;
        if name.to_ascii_lowercase().ends_with(".gcode") {
            return Err(err("Il pacchetto contiene G-code. Usa la rilettura A1."));
        }
        if name.ends_with(".rels") {
            let doc = parse_xml(std::str::from_utf8(&buf).map_err(err)?)?;
            for n in doc.descendants().filter(|n| n.has_tag_name("Relationship")) {
                let target = n.attribute("Target").ok_or(err("Target"))?;
                if target.contains([':', '\\']) || target.contains("..") {
                    return Err(err("Target esterno"));
                }
                if name == "_rels/.rels"
                    && n.attribute("Type").unwrap_or("").ends_with("/3dmodel")
                    && root
                        .replace(target.trim_start_matches('/').to_owned())
                        .is_some()
                {
                    return Err(err("Più modelli principali"));
                }
            }
        }
        if name.ends_with(".model") || name == "[Content_Types].xml" {
            parts.insert(name, buf);
        }
    }
    parse_xml(
        std::str::from_utf8(
            parts
                .get("[Content_Types].xml")
                .ok_or(err("Tipi mancanti"))?,
        )
        .map_err(err)?,
    )?;
    let doc = parse_xml(
        std::str::from_utf8(
            parts
                .get(&root.ok_or(err("Relazione mancante"))?)
                .ok_or(err("Modello mancante"))?,
        )
        .map_err(err)?,
    )?;
    let model = doc.root_element();
    if !model.has_tag_name((
        "http://schemas.microsoft.com/3dmanufacturing/core/2015/02",
        "model",
    )) || model.attribute("requiredextensions").is_some()
    {
        return Err(err("Modello o estensioni non supportati"));
    }
    let unit = match model.attribute("unit").unwrap_or("millimeter") {
        "millimeter" => 1.,
        "micron" => 0.001,
        "centimeter" => 10.,
        "meter" => 1000.,
        "inch" => 25.4,
        "foot" => 304.8,
        _ => return Err(err("Unità")),
    };
    let mut resources = BTreeMap::<u32, (String, Vec<Triangle>, usize)>::new();
    let mut total = 0;
    for obj in child(model, "resources")?
        .children()
        .filter(|n| n.has_tag_name("object"))
    {
        let id = attr::<u32>(obj, "id")?;
        if id == 0 || resources.contains_key(&id) {
            return Err(err("ID duplicato o zero"));
        }
        if obj.attribute("name").is_some_and(|s| s.len() > 1024) {
            return Err(err("Nome oggetto troppo lungo"));
        }
        let mut faces = vec![];
        let mut depth = 1;
        if obj
            .children()
            .filter(|n| n.has_tag_name("mesh") || n.has_tag_name("components"))
            .count()
            != 1
        {
            return Err(err("Risorsa ambigua"));
        }
        if let Ok(mesh) = child(obj, "mesh") {
            let vertices = child(mesh, "vertices")?
                .children()
                .filter(|n| n.has_tag_name("vertex"))
                .map(|n| Ok([attr(n, "x")?, attr(n, "y")?, attr(n, "z")?]))
                .collect::<Res<Vec<Point>>>()?;
            if vertices.iter().flatten().any(|v| !v.is_finite()) {
                return Err(err("Vertice non finito"));
            }
            for n in child(mesh, "triangles")?
                .children()
                .filter(|n| n.has_tag_name("triangle"))
            {
                let at = |k| {
                    vertices
                        .get(attr::<usize>(n, k)?)
                        .copied()
                        .ok_or(err("Indice"))
                };
                let [a, b, c] = [at("v1")?, at("v2")?, at("v3")?];
                if a == b || b == c || a == c {
                    return Err(err("Faccia collassata"));
                }
                faces.push([a, b, c]);
            }
        } else {
            for n in child(obj, "components")?
                .children()
                .filter(|n| n.has_tag_name("component"))
            {
                let (_, source, level) = resources
                    .get(&attr::<u32>(n, "objectid")?)
                    .ok_or(err("Componente ciclico, successivo o assente"))?;
                depth = depth.max(level + 1);
                if depth > 32 || total + faces.len() + source.len() > 1_000_000 {
                    return Err(err("Assemblaggio eccessivo"));
                }
                let m = matrix(n)?;
                faces.extend(source.iter().map(|&t| transform(t, m)));
            }
        }
        total += faces.len();
        if faces.is_empty() || faces.len() > 500000 || total > 1_000_000 {
            return Err(err("Risorsa vuota o eccessiva"));
        }
        resources.insert(
            id,
            (
                obj.attribute("name").unwrap_or("Oggetto").to_owned(),
                faces,
                depth,
            ),
        );
    }
    let mut scene = Scene::default();
    let mut seen = BTreeSet::new();
    scene.next = resources.keys().copied().max().unwrap_or_default();
    if scene.next > i32::MAX as u32 {
        return Err(err("ID fuori intervallo"));
    }
    for n in child(model, "build")?
        .children()
        .filter(|n| n.has_tag_name("item"))
    {
        let id = attr::<u32>(n, "objectid")?;
        let (name, faces, _) = resources.get(&id).ok_or(err("Risorsa assente"))?;
        let m = matrix(n)?;
        let tris = faces
            .iter()
            .map(|&t| transform(t, m).map(|p| p.map(|v| v * unit)))
            .collect();
        scene.push(name.clone(), Arc::new(Mesh::validate(tris)?), [0.; 3])?;
        if seen.insert(id) {
            scene.items.last_mut().unwrap().id = id
        }
        scene.next = scene.next.max(id);
        if scene.next > i32::MAX as u32 {
            return Err(err("ID fuori intervallo"));
        }
    }
    if scene.items.is_empty() {
        return Err(err("Build vuota"));
    }
    Ok(scene)
}
