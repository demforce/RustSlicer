use super::{
    MAX_FACES, Matrix, Point, Triangle, package,
    xml::{attr, id, walk},
};
use quick_xml::{XmlVersion, events::BytesStart};
use std::{collections::BTreeMap, rc::Rc, str::FromStr};

#[derive(Clone)]
pub(super) struct Link {
    pub file: String,
    pub object: u32,
    pub transform: Matrix,
}

#[derive(Default)]
pub(super) struct Part {
    pub name: Option<String>,
    pub faces: Vec<Triangle>,
    pub paint: Vec<(usize, String)>,
    pub supports: Vec<(usize, String)>,
    pub fuzzy_skin: Vec<(usize, String)>,
    pub colors: Vec<(usize, String)>,
    pub children: Vec<Link>,
}

#[derive(Default)]
pub(super) struct Document {
    pub objects: BTreeMap<u32, Rc<Part>>,
    pub items: Vec<Link>,
    pub profile_index: usize,
    pub hint: Option<super::placement::Placement>,
}

const INVALID: &str = "Geometria 3MF non valida.";

// The mesh accounts for most XML elements. Parse each triple in one
// attribute scan, and copy a paint code only on an annotated face.
fn triple<T: FromStr>(
    tag: &BytesStart,
    keys: [&[u8]; 3],
    mut paint: Option<&mut String>,
    mut color: Option<&mut String>,
    mut supports: Option<&mut String>,
    mut fuzzy_skin: Option<&mut String>,
) -> Result<[T; 3], String> {
    let mut fields = [None, None, None];
    for a in tag.attributes() {
        let a = a.map_err(|_| INVALID)?;
        let key = a.key.as_ref();
        if let Some(i) = keys.iter().position(|k| *k == key) {
            let text = std::str::from_utf8(&a.value).map_err(|_| INVALID)?;
            fields[i] = Some(text.parse().map_err(|_| INVALID)?);
        } else if matches!(key, b"paint_seam" | b"slic3rpe:custom_seam") {
            let code = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_| INVALID)?;
            paint.take().ok_or(INVALID)?.push_str(&code);
        } else if matches!(key, b"paint_supports" | b"slic3rpe:custom_supports") {
            let code = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_| INVALID)?;
            supports.take().ok_or(INVALID)?.push_str(&code);
        } else if key == b"paint_fuzzy_skin" {
            let code = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_| INVALID)?;
            fuzzy_skin.take().ok_or(INVALID)?.push_str(&code);
        } else if matches!(key, b"paint_color" | b"slic3rpe:mmu_segmentation") {
            let code = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_| INVALID)?;
            color.take().ok_or(INVALID)?.push_str(&code);
        }
    }
    let [Some(a), Some(b), Some(c)] = fields else {
        return Err(INVALID.into());
    };
    Ok([a, b, c])
}

impl Document {
    pub fn parse(file: &str, bytes: &[u8]) -> Result<Self, String> {
        let mut data = Self::default();
        let mut current = None;
        let mut vertices: Vec<Point> = Vec::new();
        let mut unit = 1.;
        let mut triangles = 0;
        let mut links = 0;
        let mut object_indices = BTreeMap::new();
        let mut code = String::new();
        let mut supports = String::new();
        let mut fuzzy_skin = String::new();
        let mut color = String::new();
        let mut digits = 0;
        let mut mesh = false;
        walk(bytes, b"model", |parent, name, tag| {
            match (parent, name) {
                (b"", b"model") => {
                    unit = match attr(tag, b"unit")?.as_deref().unwrap_or("millimeter") {
                        "millimeter" => 1.,
                        "micron" => 0.001,
                        "centimeter" => 10.,
                        "meter" => 1000.,
                        "inch" => 25.4,
                        "foot" => 304.8,
                        _ => return Err("Unità 3MF non supportata.".into()),
                    };
                }
                (b"model/resources", b"object") => {
                    if !matches!(
                        attr(tag, b"type")?.as_deref(),
                        None | Some("model" | "other" | "")
                    ) {
                        return Err("Tipo di oggetto 3MF non supportato.".into());
                    }
                    let key = id(tag, b"id")?;
                    let part = Part {
                        name: attr(tag, b"name")?.map(|n| n.into_owned()),
                        ..Part::default()
                    };
                    if data.objects.len() >= 4096
                        || data.objects.insert(key, Rc::new(part)).is_some()
                    {
                        return Err("Oggetti 3MF eccessivi o duplicati.".into());
                    }
                    current = Some(key);
                    vertices.clear();
                    mesh = false;
                }
                (b"model/resources/object", b"mesh") => {
                    if mesh || current.is_none() {
                        return Err(INVALID.into());
                    }
                    mesh = true;
                }
                (b"model/resources/object/mesh/vertices", b"vertex") if mesh => {
                    if vertices.len() >= 3 * MAX_FACES {
                        return Err("Troppi vertici 3MF.".into());
                    }
                    let point = triple::<f64>(tag, [b"x", b"y", b"z"], None, None, None, None)?
                        .map(|x| x * unit);
                    if !point.into_iter().all(f64::is_finite) {
                        return Err(INVALID.into());
                    }
                    vertices.push(point);
                }
                (b"model/resources/object/mesh/triangles", b"triangle") if mesh => {
                    triangles += 1;
                    if triangles > MAX_FACES {
                        return Err("Troppe facce nel 3MF.".into());
                    }
                    code.clear();
                    color.clear();
                    supports.clear();
                    fuzzy_skin.clear();
                    let indices = triple::<usize>(
                        tag,
                        [b"v1", b"v2", b"v3"],
                        Some(&mut code),
                        Some(&mut color),
                        Some(&mut supports),
                        Some(&mut fuzzy_skin),
                    )?;
                    if indices.iter().any(|&i| i >= vertices.len()) {
                        return Err("Indice di vertice 3MF non valido.".into());
                    }
                    let part = data.part(current)?;
                    for (label, stream) in [
                        (&mut code, &mut part.paint),
                        (&mut color, &mut part.colors),
                        (&mut supports, &mut part.supports),
                        (&mut fuzzy_skin, &mut part.fuzzy_skin),
                    ] {
                        if !label.is_empty() && label != "0" {
                            digits += label.len();
                            if digits > super::super::paint::MAX_NODES {
                                return Err("Pittura 3MF troppo complessa.".into());
                            }
                            stream.push((part.faces.len(), std::mem::take(label)));
                        }
                    }
                    part.faces.push(indices.map(|i| vertices[i]));
                }
                (b"model/resources/object/components", b"component")
                | (b"model/build", b"item") => {
                    links += 1;
                    if links > 4096 {
                        return Err("Troppi componenti 3MF.".into());
                    }
                    let dest = match attr(tag, b"path")? {
                        Some(path) => package::path(file, &path)?,
                        None => file.into(),
                    };
                    let link = Link {
                        file: dest,
                        object: id(tag, b"objectid")?,
                        transform: Matrix::parse(attr(tag, b"transform")?.as_deref(), unit)?,
                    };
                    if name == b"item" {
                        // Model objects are numbered on their first build
                        // occurrence, including non-printable instances.
                        let next = object_indices.len() + 1;
                        let index = *object_indices
                            .entry((link.file.clone(), link.object))
                            .or_insert(next);
                        match attr(tag, b"printable")?.as_deref() {
                            Some("0" | "false") => {}
                            Some("1" | "true") | None => {
                                data.hint = tag
                                    .try_get_attribute("rs:placement")
                                    .map_err(|_| INVALID)?
                                    .and_then(|a| {
                                        std::str::from_utf8(&a.value)
                                            .ok()
                                            .and_then(super::placement::Placement::parse)
                                    });
                                data.profile_index = index;
                                data.items.push(link);
                            }
                            _ => return Err("Attributo printable non valido.".into()),
                        }
                    } else {
                        data.part(current)?.children.push(link);
                    }
                }
                (_, b"object" | b"component" | b"mesh" | b"vertex" | b"triangle" | b"item") => {
                    return Err(INVALID.into());
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(data)
    }

    fn part(&mut self, key: Option<u32>) -> Result<&mut Part, String> {
        self.objects
            .get_mut(&key.ok_or(INVALID)?)
            .and_then(Rc::get_mut)
            .ok_or_else(|| INVALID.into())
    }
}
