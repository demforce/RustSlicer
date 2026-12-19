use super::{Bundle, Job, Mesh};
use std::io::{self, BufWriter, Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
<Default Extension="png" ContentType="image/png"/>
<Default Extension="config" ContentType="application/xml"/>
<Default Extension="gcode" ContentType="text/x.gcode"/>
<Default Extension="md5" ContentType="text/plain"/>
</Types>"#;
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Target="/3D/3dmodel.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
<Relationship Target="/Metadata/plate_1.png" Id="rel-2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail"/>
</Relationships>"#;
const PLATE: &str = r#"<config>
<object id="1"><metadata key="name" value="Simulazione"/><metadata key="extruder" value="1"/></object>
<plate><metadata key="plater_id" value="1"/>
<metadata key="plater_name" value="SIMULATION ONLY - NOT FOR PRINTERS"/>
<metadata key="gcode_file" value="Metadata/plate_1.gcode"/>
<metadata key="thumbnail_file" value="Metadata/plate_1.png"/>
<model_instance><metadata key="object_id" value="1"/><metadata key="instance_id" value="0"/><metadata key="identify_id" value="1"/></model_instance></plate></config>"#;
const LINK: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Target="/Metadata/plate_1.gcode" Id="rel-1" Type="http://schemas.bambulab.com/package/2021/gcode"/>
</Relationships>"#;

impl Bundle {
    pub(super) fn archive(&self, job: &Job, code: &[u8]) -> io::Result<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_level(Some(2));
        let info = format!(
            r#"<config><plate><metadata key="index" value="1"/>
<metadata key="nozzle_diameters" value="{}"/><metadata key="prediction" value="{:.0}"/>
<metadata key="weight" value="{:.3}"/><object identify_id="1" name="Simulazione" skipped="false"/>
<filament id="1" color="{}" used_m="{:.5}" used_g="{:.3}" nozzle_diameter="{}"/></plate></config>"#,
            job.nozzle,
            job.estimate().seconds,
            job.usage().mass_g,
            job.motion.details.colour().unwrap_or("#2EA5CC"),
            job.usage().length / 1000.,
            job.usage().mass_g,
            job.nozzle
        );
        // Orca's legacy sidecar is an uppercase checksum of the exact entry.
        let checksum = format!("{:X}", md5::compute(code));
        for (path, data) in [
            ("[Content_Types].xml", TYPES.as_bytes()),
            ("_rels/.rels", RELS.as_bytes()),
            ("Metadata/plate_1.png", &self.png),
            ("Metadata/plate_1.gcode.md5", checksum.as_bytes()),
            ("Metadata/plate_1.gcode", code),
            ("Metadata/model_settings.config", PLATE.as_bytes()),
            ("Metadata/_rels/model_settings.config.rels", LINK.as_bytes()),
            ("Metadata/slice_info.config", info.as_bytes()),
        ] {
            zip.start_file(path, options)?;
            zip.write_all(data)?;
        }
        zip.start_file("3D/3dmodel.model", options)?;
        {
            let mut out = BufWriter::with_capacity(65536, &mut zip);
            Mesh::write_slice_model(&mut out, &self.faces, self.offset)?;
            out.flush()?;
        }
        let data = zip.finish()?.into_inner();
        if data.len() > 64 * 1024 * 1024 {
            return Err(io::Error::other("Il 3MF supera 64 MiB."));
        }
        Ok(data)
    }
}
