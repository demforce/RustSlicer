//! Write a new geometry-only archive, without copying any input ZIP entries.
use super::{
    MAX_BYTES, MAX_FACES, Matrix, Mesh, Point, Pose, SeamMap, SeamTarget, Triangle,
    placement::Placement,
};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufWriter, Cursor, Write},
    path::Path,
};
use zip::{ZipWriter, write::SimpleFileOptions};

const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
<Default Extension="config" ContentType="application/xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Default Extension="txt" ContentType="text/plain"/>
</Types>"#;
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Target="/3D/3dmodel.model" Id="rel1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#;

// Outward winding, with corners indexed by the three XYZ bits.
const BOX: [[usize; 3]; 12] = [
    [0, 2, 3],
    [0, 3, 1],
    [4, 5, 7],
    [4, 7, 6],
    [0, 1, 5],
    [0, 5, 4],
    [2, 6, 7],
    [2, 7, 3],
    [0, 4, 6],
    [0, 6, 2],
    [1, 3, 7],
    [1, 7, 5],
];

impl Mesh {
    /// Export the source mesh with the given editable pose and bed offset.
    /// Includes the object height profile, without printer presets or toolpaths.
    pub fn to_3mf(&self, pose: Pose, position: [f64; 2]) -> Result<Vec<u8>, String> {
        let count = self.seam_boxes().len()
            + self.support_volumes().len()
            + self.negative_volumes().len()
            + self.infill_volumes().len();
        let mask_faces = self
            .support_volumes()
            .map(|(_, faces)| faces.len())
            .chain(self.negative_volumes().map(<[_]>::len))
            .chain(self.infill_volumes().iter().map(|v| v.faces.len()))
            .sum::<usize>();
        if count > 4094
            || self.face_count() + self.seam_boxes().len() * BOX.len() + mask_faces > MAX_FACES
        {
            return Err("Troppe parti o facce per il 3MF.".into());
        }
        let placement = Placement { pose, xy: position };
        let matrices = placement
            .matrices(self.triangles())
            .ok_or("Posizione o angoli 3MF non validi.")?;
        for (spec, corners) in self.seam_boxes() {
            if *corners != spec.corners() {
                return Err(
                    "Esporta dalla mesh di origine, prima di applicare le rotazioni.".into(),
                );
            }
            let [x, y, z] = std::array::from_fn(|i| spec.max[i] - spec.min[i]);
            if (x * y).min(y * z).min(z * x) <= 1e-12 {
                return Err("Volume di giunzione troppo piccolo per il 3MF.".into());
            }
        }
        self.write_archive(count + 2, placement, matrices)
            .map_err(|e| e.to_string())
    }

    fn write_archive(
        &self,
        root: usize,
        placement: Placement,
        matrices: (Matrix, Matrix),
    ) -> io::Result<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_level(Some(2));
        zip.start_file("[Content_Types].xml", options)?;
        zip.write_all(TYPES.as_bytes())?;
        zip.start_file("_rels/.rels", options)?;
        zip.write_all(RELS.as_bytes())?;
        zip.start_file("3D/3dmodel.model", options)?;
        {
            let mut out = BufWriter::with_capacity(65536, &mut zip);
            self.write_model(&mut out, root, placement, matrices)?;
            out.flush()?;
        }
        zip.start_file("Metadata/model_settings.config", options)?;
        self.write_roles(&mut zip, root)?;
        if !self.brim_points().is_empty() {
            zip.start_file(super::brim::PATH, options)?;
            super::brim::write(&mut zip, self, matrices.0)?;
        }
        if !self.layer_ranges().is_empty() {
            zip.start_file(super::ranges::PATH, options)?;
            super::ranges::write(&mut zip, self.layer_ranges())?;
        }
        if let Some(profile) = self.layer_height_profile() {
            zip.start_file(super::HEIGHTS, options)?;
            writeln!(zip, "object_id=1|{profile}")?;
        }
        let archive = zip.finish_into_readable()?;
        if archive
            .decompressed_size()
            .is_none_or(|n| n > 2 * MAX_BYTES as u128)
        {
            return Err(io::Error::other("I dati 3MF superano 128 MiB."));
        }
        let data = archive.into_inner().into_inner();
        if data.len() > MAX_BYTES {
            return Err(io::Error::other("Il 3MF supera 64 MiB."));
        }
        Ok(data)
    }

    /// Save a new 3MF, never overwriting an existing file.
    pub fn save_3mf(&self, path: &Path, pose: Pose, position: [f64; 2]) -> Result<(), String> {
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("3mf"))
        {
            return Err("Indica un nuovo file con estensione .3mf.".into());
        }
        let data = self.to_3mf(pose, position)?;
        let mut file =
            File::create_new(path).map_err(|e| format!("Impossibile creare il 3MF: {e}"))?;
        file.write_all(&data)
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("Scrittura 3MF non riuscita: {e}"))
    }

    fn write_model(
        &self,
        out: &mut impl Write,
        root: usize,
        placement: Placement,
        (part, item): (Matrix, Matrix),
    ) -> io::Result<()> {
        writeln!(
            out,
            r#"<model unit="millimeter" xml:lang="it-IT" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:rs="urn:rustslicer:placement:1">
<metadata name="Application">RustSlicer-{}</metadata>
<resources>"#,
            env!("CARGO_PKG_VERSION")
        )?;
        object(
            out,
            1,
            self.triangles(),
            self.seam_map(),
            self.facet_map(crate::mesh::PaintTarget::Support),
            self.facet_map(crate::mesh::PaintTarget::FuzzySkin),
            self.filament_map(),
        )?;
        for (i, (_, corners)) in self.seam_boxes().enumerate() {
            let faces = BOX.map(|face| face.map(|v| corners[v]));
            object(
                out,
                i + 2,
                &faces,
                &SeamMap::default(),
                &SeamMap::default(),
                &SeamMap::default(),
                &Default::default(),
            )?;
        }
        for (i, faces) in self
            .support_volumes()
            .map(|(_, f)| f)
            .chain(self.negative_volumes())
            .chain(self.infill_volumes().iter().map(|v| v.faces.as_slice()))
            .enumerate()
        {
            object(
                out,
                i + 2 + self.seam_boxes().len(),
                faces,
                &SeamMap::default(),
                &SeamMap::default(),
                &SeamMap::default(),
                &Default::default(),
            )?;
        }
        writeln!(out, r#"<object id="{root}" type="model"><components>"#)?;
        for i in 1..root {
            writeln!(out, r#"<component objectid="{i}" transform="{part}"/>"#)?;
        }
        let [x, y, z] = placement.pose.object;
        let angle = placement.pose.instance_z;
        let [u, v] = placement.xy;
        writeln!(
            out,
            r#"</components></object></resources>
<build><item objectid="{root}" transform="{item}" rs:placement="{x:?} {y:?} {z:?} {angle:?} {u:?} {v:?}"/></build></model>"#
        )
    }

    fn write_roles(&self, out: &mut impl Write, root: usize) -> io::Result<()> {
        let label = quick_xml::escape::escape(self.object_name());
        writeln!(
            out,
            r#"<config><object id="{root}"><metadata key="name" value="{label}"/><metadata key="extruder" value="1"/>
<part id="1" subtype="normal_part"><metadata key="name" value="Corpo"/></part>"#
        )?;
        for (i, (spec, _)) in self.seam_boxes().enumerate() {
            let kind = match spec.target {
                SeamTarget::Left => "left",
                SeamTarget::Center => "center",
                SeamTarget::Right => "right",
                SeamTarget::Blocked => "blocked",
                SeamTarget::Enforced => "enforced",
                SeamTarget::Neutral => "neutral",
            };
            writeln!(
                out,
                r#"<part id="{}" subtype="modifier_part"><metadata key="name" value="Giunzione {}"/><metadata key="precise_seam_type" value="precise_seam_{kind}"/></part>"#,
                i + 2,
                i + 1
            )?;
        }
        for (i, (kind, _)) in self.support_volumes().enumerate() {
            use crate::mesh::SupportVolumeKind;
            let subtype = match kind {
                SupportVolumeKind::Enforcer => "support_enforcer",
                SupportVolumeKind::Blocker => "support_blocker",
            };
            writeln!(
                out,
                r#"<part id="{}" subtype="{subtype}"><metadata key="name" value="Supporto {}"/></part>"#,
                i + 2 + self.seam_boxes().len(),
                i + 1
            )?;
        }
        for i in 0..self.negative_volumes().len() {
            writeln!(
                out,
                r#"<part id="{}" subtype="negative_part"><metadata key="name" value="Sottrazione {}"/></part>"#,
                i + 2 + self.seam_boxes().len() + self.support_volumes().len(),
                i + 1
            )?;
        }
        for (i, v) in self.infill_volumes().iter().enumerate() {
            let id = root - self.infill_volumes().len() + i;
            writeln!(
                out,
                r#"<part id="{id}" subtype="modifier_part"><metadata key="name" value="Riempimento {}"/>"#,
                i + 1
            )?;
            for (key, value) in &v.options {
                let value = quick_xml::escape::escape(value);
                writeln!(out, r#"<metadata key="{key}" value="{value}"/>"#)?;
            }
            writeln!(out, "</part>")?;
        }
        writeln!(
            out,
            r#"</object><plate><metadata key="plater_id" value="1"/><model_instance>
<metadata key="object_id" value="{root}"/><metadata key="instance_id" value="0"/><metadata key="identify_id" value="1"/>
</model_instance></plate></config>"#
        )
    }
}

impl std::fmt::Display for Matrix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, v) in self.0.iter().flatten().enumerate() {
            if i != 0 {
                f.write_str(" ")?;
            }
            write!(f, "{v:?}")?;
        }
        Ok(())
    }
}

fn object(
    out: &mut impl Write,
    id: usize,
    faces: &[Triangle],
    paint: &SeamMap,
    supports: &SeamMap,
    fuzzy_skin: &SeamMap,
    colors: &crate::mesh::FilamentMap,
) -> io::Result<()> {
    writeln!(out, r#"<object id="{id}" type="model"><mesh><vertices>"#)?;
    // Index in encounter order. Never reorder painted triangles or their vertices.
    let mut ids = HashMap::with_capacity(faces.len() / 2 + 2);
    let mut triangles = Vec::with_capacity(faces.len());
    for face in faces {
        let mut indices = [0; 3];
        for (slot, &point) in indices.iter_mut().zip(face) {
            let next = ids.len();
            let key = Mesh::vertex_key(point);
            *slot = *ids.entry(key).or_insert(next);
            if *slot == next {
                let [x, y, z]: Point = point;
                writeln!(out, r#"<vertex x="{x:?}" y="{y:?}" z="{z:?}"/>"#)?;
            }
        }
        triangles.push(indices);
    }
    writeln!(out, "</vertices><triangles>")?;
    // Import and export share a single limit for all annotation streams.
    let mut digits = 0;
    let mut code = String::new();
    for (i, [a, b, c]) in triangles.into_iter().enumerate() {
        write!(out, r#"<triangle v1="{a}" v2="{b}" v3="{c}""#)?;
        if let Some(code) = colors.code(i) {
            digits += code.len();
            write!(out, r#" paint_color="{code}""#)?;
        }
        for (name, paint) in [
            ("paint_seam", paint),
            ("paint_supports", supports),
            ("paint_fuzzy_skin", fuzzy_skin),
        ] {
            if paint.uniform(i) != Some(crate::mesh::SeamPaint::Clear) {
                code.clear();
                paint.write_code(i, &mut code);
                digits += code.len();
                write!(out, r#" {name}="{code}""#)?;
            }
        }
        if digits > super::super::paint::MAX_NODES {
            return Err(io::Error::other("Pittura 3MF troppo complessa."));
        }
        writeln!(out, "/>")?;
    }
    writeln!(out, "</triangles></mesh></object>")
}

impl Mesh {
    // Sliced exports describe the one placed, compensated body. The geometry
    // project exporter above owns the separate editable modifiers and pose.
    pub(crate) fn write_slice_model(
        out: &mut impl Write,
        faces: &[Triangle],
        [x, y]: [f64; 2],
    ) -> io::Result<()> {
        let z = -faces
            .iter()
            .flatten()
            .map(|p| p[2])
            .fold(f64::INFINITY, f64::min);
        writeln!(
            out,
            r#"<model unit="millimeter" xml:lang="it-IT" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
<metadata name="Application">RustSlicer-{}</metadata>
<metadata name="Title">SIMULATION ONLY - NOT FOR PRINTERS</metadata><resources>"#,
            env!("CARGO_PKG_VERSION")
        )?;
        object(
            out,
            1,
            faces,
            &SeamMap::default(),
            &SeamMap::default(),
            &SeamMap::default(),
            &Default::default(),
        )?;
        writeln!(
            out,
            r#"</resources><build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 {x} {y} {z}"/></build></model>"#
        )
    }
}
