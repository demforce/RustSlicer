//! Geometry and annotations from 3MF. Build-item placement stays
//! separate from part geometry, as for an STL loaded and rotated by hand.
use super::{
    MAX_BYTES, MAX_FACES, Mesh, Point, Pose, SeamBox, SeamMap, SeamTarget, Triangle, rotation,
};
use document::{Document, Link};
use matrix::Matrix;
use package::Package;
use settings::Roles;
use std::collections::{BTreeMap, BTreeSet};

mod brim;
mod document;
mod export;
mod matrix;
mod package;
mod placement;
mod ranges;
mod settings;
mod xml;

const HEIGHTS: &str = "Metadata/layer_heights_profile.txt";
const LEGACY_HEIGHTS: &str = "Metadata/Slic3r_PE_layer_heights_profile.txt";

fn read_heights(
    package: &mut Package<'_>,
    object_index: usize,
) -> Result<Option<super::LayerHeightProfile>, String> {
    let Some(path) = [HEIGHTS, LEGACY_HEIGHTS]
        .into_iter()
        .find(|p| package.has(p))
    else {
        return Ok(None);
    };
    let bytes = package.read(path)?;
    let invalid = "Profilo di altezza 3MF non valido.";
    let mut profile = None;
    for line in std::str::from_utf8(&bytes)
        .map_err(|_| invalid)?
        .lines()
        .filter(|l| !l.trim().is_empty())
    {
        // The metadata indexes model objects from one, independently of
        // XML resource IDs and the number of components in the object.
        let (id, values) = line.split_once('|').ok_or(invalid)?;
        let index = id
            .strip_prefix("object_id=")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&n| n > 0)
            .ok_or(invalid)?;
        if index == object_index {
            if profile.is_some() {
                return Err("Profilo di altezza 3MF duplicato.".into());
            }
            profile = Some(values.parse()?);
        }
    }
    Ok(profile)
}

#[derive(Debug)]
pub struct Model {
    pub mesh: Mesh,
    pub pose: Pose,
    /// XY offset on the bed. An STL inherits the caller's current offset.
    pub position: Option<[f64; 2]>,
}

impl Model {
    pub fn is_3mf(data: &[u8]) -> bool {
        // A binary STL may have an arbitrary header, including the ZIP
        // signature. Its fixed record size identifies it unambiguously.
        let stl = data.get(80..84).is_some_and(|b| {
            84 + 50 * u32::from_le_bytes(b.try_into().unwrap()) as u64 == data.len() as u64
        });
        !stl && data.starts_with(b"PK\x03\x04")
    }

    /// Prefer the project's object name, then the filename without its directory.
    pub fn from_file_bytes(data: &[u8], path: &std::path::Path) -> Result<Self, String> {
        let mut model = Self::from_bytes(data)?;
        if model.mesh.name.is_empty()
            && let Some(file) = path.file_name()
        {
            model.mesh.set_object_name(&file.to_string_lossy());
        }
        Ok(model)
    }

    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        if Self::is_3mf(data) {
            return Self::from_3mf(data);
        }
        Ok(Self {
            mesh: Mesh::from_stl(data)?,
            pose: Pose::default(),
            position: None,
        })
    }

    pub fn from_3mf(data: &[u8]) -> Result<Self, String> {
        let mut package = Package::open(data)?;
        let name = package.root()?;
        let mut root = Document::parse(&name, &package.read(&name)?)?;
        if root.items.len() != 1 {
            return Err("Il 3MF deve contenere una sola istanza stampabile.".into());
        }
        let item = root.items.pop().unwrap();
        let points = brim::read(&mut package, root.profile_index)?;
        let ranges = ranges::read(&mut package, root.profile_index)?;
        let heights = read_heights(&mut package, root.profile_index)?;
        let config = "Metadata/model_settings.config";
        let (roles, label) = if package.has(config) {
            settings::roles(&package.read(config)?, item.object)?
        } else {
            (Roles::new(), None)
        };
        let label = label.or_else(|| root.objects.get(&item.object)?.name.clone());
        let editable = root.restore(&item, &name, &roles);
        let (transform, instance_z, offset) = if editable.is_some() {
            (Matrix::ID, 0., [0.; 3])
        } else {
            item.transform.placement()
        };
        let object = if editable.is_none()
            && transform.0 == Matrix::ID.0
            && roles.values().any(Option::is_some)
        {
            root.common_rotation(&item, &name).unwrap_or_default()
        } else {
            [0.; 3]
        };
        let mut scene = Scene {
            package,
            documents: BTreeMap::from([(name, root)]),
            roles,
            used: BTreeSet::new(),
            remaining: 4096,
            triangles: MAX_FACES,
            digits: super::paint::MAX_NODES,
            faces: Vec::new(),
            paint: Vec::new(),
            supports: Vec::new(),
            fuzzy_skin: Vec::new(),
            colors: super::FilamentMap::default(),
            boxes: Vec::new(),
            support_volumes: Vec::new(),
            negative_volumes: Vec::new(),
            infill_volumes: Vec::new(),
        };
        scene.visit(&item, transform, 0)?;
        if scene.roles.keys().any(|key| !scene.used.contains(key)) {
            return Err("Riferimento a una parte 3MF mancante.".into());
        }
        let mut mesh = Mesh::validate(scene.faces)?;
        brim::restore(
            &mut mesh,
            points,
            editable.map_or(object, |p| p.pose.object),
            transform,
        )?;
        mesh.set_layer_height_profile(heights);
        mesh.set_layer_ranges(ranges)?;
        if let Some(label) = label {
            mesh.set_object_name(&label);
        }
        mesh.set_seam_boxes(&scene.boxes)?;
        mesh.set_support_volumes(scene.support_volumes)?;
        mesh.set_negative_volumes(scene.negative_volumes)?;
        mesh.set_infill_volumes(scene.infill_volumes)?;
        for (target, codes) in [
            (super::PaintTarget::Seam, scene.paint),
            (super::PaintTarget::Support, scene.supports),
            (super::PaintTarget::FuzzySkin, scene.fuzzy_skin),
        ] {
            let mut paint = SeamMap::default();
            for (face, code) in codes {
                paint.set_code(face, &code, mesh.face_count())?;
            }
            mesh.set_facet_paint(target, paint)?;
        }
        mesh.set_filament_paint(scene.colors)?;
        if let Some(hint) = editable {
            return Ok(Self {
                mesh,
                pose: hint.pose,
                position: Some(hint.xy),
            });
        }
        // Pose rotates around the bounding box center. 3MF rotates about
        // the origin, so translate the center by the same rotation.
        let center = mesh.bounds.center();
        let (s, c) = rotation(instance_z);
        let (mut x, mut y) = (
            offset[0] + (c - 1.) * center.x - s * center.y,
            offset[1] + s * center.x + (c - 1.) * center.y,
        );
        if object != [0.; 3] {
            let top = mesh
                .triangles()
                .iter()
                .flatten()
                .map(|p| p[2])
                .fold(mesh.base(), f64::max);
            let pivot = [center.x, center.y, mesh.base().midpoint(top)];
            let [u, v, _] = Matrix::xyz(object).apply(pivot);
            x += c * (u - center.x) - s * (v - center.y);
            y += s * (u - center.x) + c * (v - center.y);
        }
        Ok(Self {
            mesh,
            pose: Pose { object, instance_z },
            position: Some([x, y]),
        })
    }
}

struct Scene<'a> {
    package: Package<'a>,
    documents: BTreeMap<String, Document>,
    roles: Roles,
    used: BTreeSet<u32>,
    remaining: usize,
    triangles: usize,
    digits: usize,
    faces: Vec<Triangle>,
    paint: Vec<(usize, String)>,
    supports: Vec<(usize, String)>,
    fuzzy_skin: Vec<(usize, String)>,
    colors: super::FilamentMap,
    boxes: Vec<SeamBox>,
    support_volumes: Vec<(super::SupportVolumeKind, Vec<Triangle>)>,
    negative_volumes: Vec<Vec<Triangle>>,
    infill_volumes: Vec<super::InfillVolume>,
}

impl Scene<'_> {
    fn visit(&mut self, link: &Link, transform: Matrix, depth: usize) -> Result<(), String> {
        if depth >= 32 || self.remaining == 0 {
            return Err("Componenti 3MF ciclici o troppo complessi.".into());
        }
        self.remaining -= 1;
        if !self.documents.contains_key(&link.file) {
            let bytes = self.package.read(&link.file)?;
            self.documents
                .insert(link.file.clone(), Document::parse(&link.file, &bytes)?);
        }
        let part = self.documents[&link.file]
            .objects
            .get(&link.object)
            .ok_or("Oggetto 3MF mancante.")?
            .clone();
        if !part.children.is_empty() {
            if !part.faces.is_empty() {
                return Err("Oggetto 3MF con mesh e componenti.".into());
            }
            for child in &part.children {
                self.visit(child, transform.compose(child.transform), depth + 1)?;
            }
            return Ok(());
        }
        if part.faces.is_empty() {
            return Err("Parte 3MF priva di triangoli.".into());
        }
        self.triangles = self
            .triangles
            .checked_sub(part.faces.len())
            .ok_or("Troppe facce nel 3MF.")?;
        let identity = transform.0 == Matrix::ID.0;
        let faces = part.faces.iter().map(|t| {
            if identity {
                *t
            } else {
                t.map(|v| transform.apply(v))
            }
        });
        self.used.insert(link.object);
        if let Some(Some(target)) = self.roles.get(&link.object) {
            match target {
                settings::Modifier::Infill(options) => {
                    self.infill_volumes.push(super::InfillVolume {
                        options: options.clone(),
                        faces: faces.collect(),
                    })
                }
                settings::Modifier::Negative => self.negative_volumes.push(faces.collect()),
                settings::Modifier::Seam(t) => {
                    self.boxes.push(settings::seam_box(faces.collect(), *t)?)
                }
                settings::Modifier::Support(kind) => {
                    self.support_volumes.push((*kind, faces.collect()))
                }
            }
        } else {
            for (source, dest) in [
                (&part.paint, &mut self.paint),
                (&part.supports, &mut self.supports),
                (&part.fuzzy_skin, &mut self.fuzzy_skin),
            ] {
                for (i, code) in source {
                    self.digits = self
                        .digits
                        .checked_sub(code.len())
                        .ok_or("Pittura 3MF troppo complessa.")?;
                    dest.push((self.faces.len() + i, code.clone()));
                }
            }
            for (i, code) in &part.colors {
                self.digits = self
                    .digits
                    .checked_sub(code.len())
                    .ok_or("Pittura 3MF troppo complessa.")?;
                self.colors.set_code(self.faces.len() + i, code)?;
            }
            self.faces.extend(faces);
        }
        Ok(())
    }
}
