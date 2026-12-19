mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    mesh::{Mesh, Model, Pose, SeamPaint, SeamTarget},
    slice::Volume,
    walls::WallSettings,
};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn archive(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for &(path, data) in parts {
        output
            .start_file(path, SimpleFileOptions::default())
            .unwrap();
        output.write_all(data.as_bytes()).unwrap();
    }
    output.finish().unwrap().into_inner()
}

fn part(id: u32, color: &str) -> String {
    use std::fmt::Write as _;
    let mesh = support::stock(2., false);
    let mut data = format!(r#"<object id="{id}"><mesh><vertices>"#);
    for [x, y, z] in mesh.triangles().iter().flatten() {
        write!(data, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#).unwrap();
    }
    data.push_str("</vertices><triangles>");
    for i in 0..mesh.face_count() {
        let attr = if i == 0 { color } else { "" };
        write!(
            data,
            r#"<triangle v1="{}" v2="{}" v3="{}" {attr}/>"#,
            i * 3,
            i * 3 + 1,
            i * 3 + 2
        )
        .unwrap();
    }
    data + "</triangles></mesh></object>"
}

fn model(resources: &str, items: &str) -> String {
    format!(
        r#"<model unit="millimeter"><resources>{resources}</resources><build>{items}</build></model>"#
    )
}
const MAIN: &str = "3D/3dmodel.model";
const BUILD: &str = r#"<item objectid="1"/>"#;
const CONFIG: &str = "Metadata/model_settings.config";

fn job(mesh: &Mesh, position: [f64; 2]) -> String {
    Job::prepare_configured(
        mesh,
        Settings {
            volume: Volume {
                x: 100.,
                y: 100.,
                z: 40.,
            },
            position,
            height: 0.2,
            width: 0.4,
        },
        Process {
            walls: 1,
            top: 0,
            bottom: 0,
            density: 0,
            ..Default::default()
        },
        WallSettings {
            seam_gap: 0.,
            ..Default::default()
        },
    )
    .unwrap()
    .simulation_gcode()
}

#[test]
fn mixed_faces_survive_deflate_and_build_rotation() {
    let source = part(1, r#"paint_seam="40851""#);
    let root = model(
        &source,
        r#"<item objectid="1" transform="0 1 0 -1 0 0 0 0 1 24 12 3"/>"#,
    );
    let data = archive(&[
        (MAIN, &root),
        (
            "Metadata/project_settings.config",
            r#"{"layer_height":"0.4","machine_start_gcode":"G28"}"#,
        ),
    ]);
    let m = Model::from_bytes(&data).unwrap();
    assert_eq!(m.position, Some([16., 12.]));
    assert_eq!(m.pose.instance_z, 90.);
    let mut original = support::stock(2., false);
    let code = original
        .seam_paint_json()
        .replace("000000000000", "4085100000000000");
    original
        .set_seam_paint(original.decode_seam_paint(code.as_bytes()).unwrap())
        .unwrap();
    assert_eq!(m.mesh.seam_map(), original.seam_map());
    let placed = m.mesh.oriented(m.pose).unwrap().unwrap();
    assert_eq!(
        job(&placed, m.position.unwrap()),
        job(
            &original
                .oriented(Pose {
                    instance_z: 90.,
                    ..Default::default()
                })
                .unwrap()
                .unwrap(),
            [16., 12.]
        )
    );
}

#[test]
fn components_follow_relative_paths_units_and_object_scoped_roles() {
    let rels = r#"<Relationships><Relationship Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/Custom/root.model"/></Relationships>"#;
    let root = model(
        r#"<object id="1"><components>
    <component objectid="4" p:path="parts/a.model" transform="1 0 0 0 1 0 0 0 1 1 0 0"/>
    <component objectid="5" p:path="/Custom/parts/a.model" transform="0.5 0 0 0 0.25 0 0 0 1 2 7 0"/>
    </components></object>"#,
        BUILD,
    );
    let sub = model(&(part(4, r#"slic3rpe:custom_seam="4""#) + &part(5, "")), "")
        .replace("millimeter", "centimeter");
    let cfg = r#"<config><object id="1"><part id="4" subtype="normal_part"/><part id="5" subtype="modifier_part"><metadata key="precise_seam_type" value="precise_seam_blocked"/></part></object><object id="88"><part id="4" subtype="negative_part"/></object></config>"#;
    let m = Model::from_3mf(&archive(&[
        ("_rels/.rels", rels),
        ("Custom/root.model", &root),
        ("Custom/parts/a.model", &sub),
        (CONFIG, cfg),
    ]))
    .unwrap();
    assert_eq!(m.mesh.face_count(), 12);
    assert_eq!(m.mesh.seam_map().uniform(0), Some(SeamPaint::Enforced));
    let (spec, _) = m.mesh.seam_boxes().next().unwrap();
    assert_eq!(spec.target, SeamTarget::Blocked);
    assert_eq!(spec.min, [2., 7., 0.]);
    assert_eq!(spec.max, [42., 27., 20.]);
    assert!(
        m.mesh
            .triangles()
            .iter()
            .flatten()
            .any(|&p| p == [81., 80., 20.])
    );
}

#[test]
fn repeated_parts_and_nested_transforms_keep_face_order() {
    let resources = part(2, r#"paint_seam="8""#)
        + r#"
    <object id="3"><components><component objectid="2" transform="1 0 0 0 1 0 0 0 1 10 0 0"/></components></object>
    <object id="1"><components><component objectid="2"/><component objectid="3" transform="2 0 0 0 1 0 0 0 1 0 0 0"/></components></object>"#;
    let m = Model::from_3mf(&archive(&[(
        MAIN,
        &model(
            &resources,
            &format!(r#"{BUILD}<item objectid="2" printable="0"/>"#),
        ),
    )]))
    .unwrap();
    assert_eq!(m.mesh.face_count(), 24);
    assert_eq!(m.mesh.seam_map().uniform(12), Some(SeamPaint::Blocked));
    assert_eq!(m.mesh.triangles()[12][0], [20., 0., 0.]);
    assert_eq!(m.mesh.triangles()[12][1], [36., 0., 0.]);
}

#[test]
fn invalid_packages_cannot_turn_missing_modifiers_into_solids() {
    let resource = part(1, "");
    let root = model(&resource, BUILD);
    for bad in [
        root.replace("v2=\"1\"", "v2=\"99\""),
        root.replace("millimeter", "lightyear"),
        format!("<!DOCTYPE model>{root}"),
        root.replace(BUILD, &BUILD.repeat(2)),
        root.replace(BUILD, ""),
        root.replace("objectid=\"1\"", "objectid=\"0\""),
        root.replace("x=\"0\"", "x=\"NaN\""),
        root.replace("objectid=\"1\"", r#"objectid="1" transform="1 0 0""#),
        root.replace(
            "objectid=\"1\"",
            r#"objectid="1" transform="1 0 0 0 0 0 0 0 1 0 0 0""#,
        ),
        root.replace("</model>", ""),
        root.replace("v1=\"0\"", r#"v1="0" paint_seam="484""#),
        model(
            r#"<object id="1"><components><component objectid="1"/></components></object>"#,
            BUILD,
        ),
        model(
            r#"<object id="1"><components><component objectid="2" p:path="../foo.model"/></components></object>"#,
            BUILD,
        ),
        model(
            r#"<object id="1"><components><component objectid="2" p:path="https://example.org/a"/></components></object>"#,
            BUILD,
        ),
        model(&resource.repeat(2), BUILD),
    ] {
        assert!(
            Model::from_bytes(&archive(&[(MAIN, &bad)])).is_err(),
            "{bad}"
        );
    }
    for role in [
        "modifier_part",
        "negative_part",
        "support_enforcer",
        "unknown",
    ] {
        let cfg =
            format!(r#"<config><object id="1"><part id="1" subtype="{role}"/></object></config>"#);
        assert!(Model::from_bytes(&archive(&[(MAIN, &root), (CONFIG, &cfg)])).is_err());
    }
    let external = r#"<Relationships><Relationship Type="a/3dmodel" Target="3D/3dmodel.model" TargetMode="External"/></Relationships>"#;
    assert!(Model::from_bytes(&archive(&[(MAIN, &root), ("_rels/.rels", external)])).is_err());
    assert!(Model::from_bytes(b"PK\x03\x04").is_err());
}

#[test]
fn zip_signature_in_a_binary_stl_header_is_not_a_3mf() {
    let mesh = support::stock(2., false);
    let mut bytes = vec![0; 80];
    bytes[..4].copy_from_slice(b"PK\x03\x04");
    bytes.extend((mesh.face_count() as u32).to_le_bytes());
    for face in mesh.triangles() {
        bytes.extend([0; 12]);
        for x in face.iter().flatten() {
            bytes.extend((*x as f32).to_le_bytes());
        }
        bytes.extend([0; 2]);
    }
    let m = Model::from_bytes(&bytes).unwrap();
    assert!(m.position.is_none());
    assert_eq!(m.mesh.triangles(), mesh.triangles());
}

#[test]
fn build_item_scale_tilt_and_offset_apply_in_the_right_order() {
    let root = model(
        &part(1, ""),
        r#"<item objectid="1" transform="0 2 0 0 0 3 4 0 0 21 32 10"/>"#,
    );
    let imported = Model::from_3mf(&archive(&[(MAIN, &root)])).unwrap();
    let [x, y] = imported.position.unwrap();
    let mesh = imported.mesh.oriented(imported.pose).unwrap().unwrap();
    let original = support::stock(2., false);
    for (&[a, b, c], &[u, v, w]) in original
        .triangles()
        .iter()
        .flatten()
        .zip(mesh.triangles().iter().flatten())
    {
        assert_eq!(
            [u + x, v + y, w - mesh.base()],
            [21. + 4. * c, 32. + 2. * a, 3. * b]
        );
    }
}

#[test]
fn invalid_roles_and_misplaced_elements_are_not_sliced_as_models() {
    let root = model(&part(1, ""), BUILD);
    for bad in [
        root.replace("<object ", r#"<object type="support" "#),
        root.replace("<item ", r#"<item printable="maybe" "#),
        root.replace("<triangles>", "<extra><triangles>")
            .replace("</triangles>", "</triangles></extra>"),
    ] {
        assert!(Model::from_3mf(&archive(&[(MAIN, &bad)])).is_err());
    }
    let cfg = r#"<config><object id="1"><part id="2" subtype="modifier_part"><metadata key="precise_seam_type" value="precise_seam_right"/></part></object></config>"#;
    assert!(Model::from_3mf(&archive(&[(MAIN, &root), (CONFIG, cfg)])).is_err());
}

fn part_text(bytes: &[u8], name: &str) -> String {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn export_restores_every_box_role_and_source_paint_before_tilt() {
    use orca_rust_core::mesh::SeamBox;
    let mut mesh = Model::from_3mf(include_bytes!("../examples/seams.3mf"))
        .unwrap()
        .mesh;
    let roles = [
        SeamTarget::Left,
        SeamTarget::Center,
        SeamTarget::Right,
        SeamTarget::Blocked,
        SeamTarget::Neutral,
        SeamTarget::Enforced,
    ];
    let boxes: Vec<_> = roles
        .into_iter()
        .enumerate()
        .map(|(i, target)| SeamBox {
            min: [i as f64, -6.125, -3.25],
            max: [i as f64 + 0.8, 3.42, 4.],
            target,
        })
        .collect();
    mesh.set_seam_boxes(&boxes).unwrap();
    mesh.paint_face(4, SeamPaint::Blocked).unwrap();
    let pose = Pose {
        object: [15.2, 35., -87.125],
        instance_z: 275.,
    };
    let position = [87.75, 121.6];
    let bytes = mesh.to_3mf(pose, position).unwrap();
    assert_eq!(bytes, mesh.to_3mf(pose, position).unwrap());
    let saved = Model::from_bytes(&bytes).unwrap();
    assert_eq!(saved.position, Some(position));
    assert_eq!(saved.pose, pose);
    assert_eq!(saved.mesh.triangles(), mesh.triangles());
    assert_eq!(saved.mesh.seam_paint_json(), mesh.seam_paint_json());
    assert!(saved.mesh.seam_boxes().eq(mesh.seam_boxes()));
    assert_eq!(
        bytes,
        saved
            .mesh
            .to_3mf(saved.pose, saved.position.unwrap())
            .unwrap()
    );
}

#[test]
fn standard_3mf_transforms_alone_reproduce_the_placed_geometry() {
    let source = support::stock(2.5, true);
    let xy = [83.7, 62.2];
    for pose in [
        Pose {
            object: [27.5, -68., 123.],
            instance_z: 25.5,
        },
        Pose {
            object: [90., 0., 0.],
            instance_z: -180.,
        },
        Pose {
            object: [0., 0., 90.],
            instance_z: -36.,
        },
    ] {
        let placed = source.oriented(pose).unwrap().unwrap();
        let data = source.to_3mf(pose, xy).unwrap();
        let model = part_text(&data, MAIN).replace("rs:placement=", "rs:unknown=");
        let result = Model::from_3mf(&archive(&[(MAIN, &model)])).unwrap();
        let imported = result.mesh.oriented(result.pose).unwrap().unwrap();
        let uv = result.position.unwrap();
        for (a, b) in placed
            .triangles()
            .iter()
            .flatten()
            .zip(imported.triangles().iter().flatten())
        {
            for i in 0..2 {
                assert!((a[i] + xy[i] - b[i] - uv[i]).abs() < 1e-10);
            }
            assert!((a[2] - placed.base() - b[2] + imported.base()).abs() < 1e-10);
        }
    }
}

#[test]
fn stale_pose_hint_never_overrides_an_edited_3mf_matrix() {
    let mesh = support::stock(2., false);
    let bytes = mesh.to_3mf(Pose::default(), [30., 40.]).unwrap();
    let model = part_text(&bytes, MAIN);
    let changed = model.replacen("30.0 40.0 0.0", "76.0 74.0 0.0", 1);
    let result = Model::from_3mf(&archive(&[(MAIN, &changed)])).unwrap();
    assert_eq!(result.position, Some([76., 74.]));
    let changed = model.replace("rs:placement=\"0.0 0.0 0.0", "rs:placement=\"0.0 0.0 45.0");
    assert_ne!(model, changed);
    let result = Model::from_3mf(&archive(&[(MAIN, &changed)])).unwrap();
    assert_eq!(result.pose, Pose::default());
}

#[test]
fn geometry_export_does_not_forward_project_payloads_or_commands() {
    let xml = model(&part(1, r#"paint_seam="8""#), BUILD);
    let data = archive(&[
        (MAIN, &xml),
        (
            "Metadata/project_settings.config",
            r#"{"machine_start_gcode":"G28"}"#,
        ),
        ("Metadata/plate_1.gcode", "G28"),
    ]);
    let mesh = Model::from_3mf(&data).unwrap().mesh;
    let out = mesh.to_3mf(Pose::default(), [0.; 2]).unwrap();
    let zip = zip::ZipArchive::new(Cursor::new(&out)).unwrap();
    let mut names: Vec<_> = zip.file_names().collect();
    names.sort();
    assert_eq!(names, [MAIN, CONFIG, "[Content_Types].xml", "_rels/.rels"]);
    assert!(!part_text(&out, CONFIG).contains("G28"));
    assert_eq!(
        Model::from_bytes(&out).unwrap().mesh.seam_map(),
        mesh.seam_map()
    );
    assert!(mesh.to_3mf(Pose::default(), [f64::NAN, 0.]).is_err());
    assert!(
        mesh.to_3mf(
            Pose {
                instance_z: f64::INFINITY,
                ..Pose::default()
            },
            [0.; 2]
        )
        .is_err()
    );
}

#[test]
fn shared_component_tilt_survives_without_private_attributes() {
    use orca_rust_core::mesh::SeamBox;
    let mut source = support::stock(2., false);
    source
        .set_seam_boxes(&[SeamBox {
            min: [3., 6., -1.],
            max: [7., 9., 1.5],
            target: SeamTarget::Left,
        }])
        .unwrap();
    let xy = [83.7, 62.2];
    for angles in [
        [20., -45., 30.],
        [70., 90., 135.],
        [0., -90., 0.],
        [0., 0., 25.],
    ] {
        let pose = Pose {
            object: angles,
            instance_z: 28.,
        };
        let placed = source.oriented(pose).unwrap().unwrap();
        let data = source.to_3mf(pose, xy).unwrap();
        let model = part_text(&data, MAIN).replace("rs:placement=", "rs:unknown=");
        let cfg = part_text(&data, CONFIG);
        let result = Model::from_3mf(&archive(&[(MAIN, &model), (CONFIG, &cfg)])).unwrap();
        let imported = result.mesh.oriented(result.pose).unwrap().unwrap();
        let uv = result.position.unwrap();
        let body_and_box = |mesh: &Mesh, offset: [f64; 2]| {
            mesh.triangles()
                .iter()
                .flatten()
                .chain(mesh.seam_boxes().next().unwrap().1)
                .map(|&[x, y, z]| [x + offset[0], y + offset[1], z - mesh.base()])
                .collect::<Vec<_>>()
        };
        for (a, b) in body_and_box(&placed, xy)
            .into_iter()
            .zip(body_and_box(&imported, uv))
        {
            assert!(
                a.into_iter().zip(b).all(|(u, v)| (u - v).abs() < 1e-9),
                "{a:?} {b:?}"
            );
        }
    }
}

#[test]
fn signed_zeros_share_a_vertex_and_transformed_boxes_need_the_source_mesh() {
    use orca_rust_core::mesh::SeamBox;
    let mut triangles = support::stock(2., false).triangles().to_vec();
    triangles[0][0][0] = -0.;
    let mut source = support::from_faces(triangles);
    let bytes = source.to_3mf(Pose::default(), [0.; 2]).unwrap();
    assert_eq!(part_text(&bytes, MAIN).matches("<vertex ").count(), 8);
    let mut spec = SeamBox {
        min: [0.; 3],
        max: [1e-6, 1e-6, 2.],
        target: SeamTarget::Left,
    };
    source.set_seam_boxes(&[spec]).unwrap();
    assert!(source.to_3mf(Pose::default(), [0.; 2]).is_err());
    spec.max = [1.; 3];
    source.set_seam_boxes(&[spec]).unwrap();
    let pose = Pose {
        instance_z: 25.,
        ..Default::default()
    };
    let placed = source.oriented(pose).unwrap().unwrap();
    assert!(placed.to_3mf(Pose::default(), [0.; 2]).is_err());
}

#[test]
fn segmentation_alias_is_independent_from_seam_and_duplicates_fail() {
    let read = |attr| Model::from_3mf(&archive(&[(MAIN, &model(&part(1, attr), BUILD))]));
    let m = read(r#"slic3rpe:mmu_segmentation="0FC" paint_seam="8""#).unwrap();
    assert_eq!(m.mesh.filament_map().code(0), Some("0FC"));
    assert_eq!(m.mesh.seam_map().uniform(0), Some(SeamPaint::Blocked));
    assert!(read(r#"slic3rpe:mmu_segmentation="8" paint_color="4""#).is_err());
    assert!(read(r#"paint_color="FFC""#).is_err());
}

#[test]
fn support_paint_round_trips_independently_of_seams_and_materials() {
    use orca_rust_core::mesh::PaintTarget::{Seam, Support};
    for attr in ["paint_supports", "slic3rpe:custom_supports"] {
        let body = part(
            1,
            &format!(r#"{attr}="40851" paint_seam="8" paint_color="4""#),
        );
        let m = Model::from_bytes(&archive(&[(MAIN, &model(&body, BUILD))]))
            .unwrap()
            .mesh;
        assert_eq!(m.facet_map(Support).split_faces().collect::<Vec<_>>(), [0]);
        assert_eq!(m.seam_map().uniform(0), Some(SeamPaint::Blocked));
        assert_eq!(m.filament_map().code(0), Some("4"));
        let data = m.facet_paint_json(Support);
        assert!(m.decode_facet_paint(Seam, data.as_bytes()).is_err());
        assert_eq!(
            &m.decode_facet_paint(Support, data.as_bytes()).unwrap(),
            m.facet_map(Support)
        );
        let pose = Pose {
            instance_z: 90.,
            ..Default::default()
        };
        let output = Model::from_bytes(&m.to_3mf(pose, [20., 20.]).unwrap()).unwrap();
        let placed = output.mesh.oriented(output.pose).unwrap().unwrap();
        assert_eq!(placed.facet_map(Support), m.facet_map(Support));
        assert_eq!(placed.seam_map(), m.seam_map());
        assert_eq!(placed.filament_map(), m.filament_map());
    }
    for attrs in [
        r#"paint_supports="8" slic3rpe:custom_supports="4""#,
        r#"paint_supports="43""#,
    ] {
        assert!(Model::from_bytes(&archive(&[(MAIN, &model(&part(1, attrs), BUILD))])).is_err());
    }
}
