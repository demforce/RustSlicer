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

#[test]
fn fuzzy_skin_is_a_binary_channel_and_preserves_partial_triangles() {
    use orca_rust_core::mesh::PaintTarget::{FuzzySkin, Seam, Support};
    let read = |attrs| Model::from_bytes(&archive(&[(MAIN, &model(&part(1, attrs), BUILD))]));
    let mut m =
        read(r#"paint_fuzzy_skin="04043" paint_supports="8" paint_seam="4" paint_color="8""#)
            .unwrap()
            .mesh;
    let map = m.facet_map(FuzzySkin).clone();
    assert_eq!(map.split_faces().collect::<Vec<_>>(), [0]);
    let data = m.facet_paint_json(FuzzySkin);
    assert!(data.contains("paint_fuzzy_skin"));
    assert_eq!(
        m.decode_facet_paint(FuzzySkin, data.as_bytes()).unwrap(),
        map
    );
    assert!(m.decode_facet_paint(Seam, data.as_bytes()).is_err());
    assert!(
        m.set_facet_paint(FuzzySkin, m.facet_map(Support).clone())
            .is_err()
    );
    assert!(m.paint_facet(FuzzySkin, 0, SeamPaint::Blocked).is_err());
    assert_eq!(m.facet_map(FuzzySkin), &map);
    let pose = Pose {
        instance_z: 90.,
        ..Pose::default()
    };
    let loaded = Model::from_bytes(&m.to_3mf(pose, [20., 20.]).unwrap()).unwrap();
    let placed = loaded.mesh.oriented(loaded.pose).unwrap().unwrap();
    for channel in [FuzzySkin, Seam, Support] {
        assert_eq!(placed.facet_map(channel), m.facet_map(channel));
    }
    assert_eq!(placed.filament_map(), m.filament_map());
    for attr in [
        r#"paint_fuzzy_skin="8""#,
        r#"paint_fuzzy_skin="08043""#,
        r#"paint_fuzzy_skin="4" paint_fuzzy_skin="0""#,
        r#"paint_fuzzy_skin="3""#,
    ] {
        assert!(read(attr).is_err(), "{attr}");
    }
}

const HEIGHTS: &str = "Metadata/layer_heights_profile.txt";
const STEPS: &str = "object_id=1|0;0.2;0.2;0.2;0.2;0.1;1;0.1;1;0.25;2;0.25\n";

fn profiled(path: &str, profile: &str) -> Result<Mesh, String> {
    // The profile uses a one-based object index, not the XML resource ID.
    let root = model(&part(17, ""), r#"<item objectid="17"/>"#);
    Ok(Model::from_3mf(&archive(&[(MAIN, &root), (path, profile)]))?.mesh)
}

#[test]
fn variable_height_steps_follow_the_right_side_of_a_jump() {
    let expected = [
        0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1., 1.25, 1.5, 1.75, 2.,
    ];
    for path in [HEIGHTS, "Metadata/Slic3r_PE_layer_heights_profile.txt"] {
        let mesh = profiled(path, STEPS).unwrap();
        let data = mesh.to_3mf(Pose::default(), [10., 10.]).unwrap();
        let copy = Model::from_bytes(&data).unwrap();
        for model in [&mesh, &copy.mesh] {
            let code = job(model, [10., 10.]);
            let planes: Vec<f64> = code
                .lines()
                .filter_map(|line| line.strip_prefix("G1 Z"))
                .map(|s| s.split_whitespace().next().unwrap().parse().unwrap())
                .collect();
            assert_eq!(planes, expected);
            assert_eq!(code.matches(";HEIGHT:0.100000").count(), 8);
            assert_eq!(code.matches(";HEIGHT:0.250000").count(), 4);
        }
    }
}

#[test]
fn invalid_height_profiles_are_not_interpreted_as_printable_layers() {
    for s in [
        "object_id=1|0;0.2;1;0.1;2",
        "object_id=1|0;0.2;1;0;2;0.2",
        "object_id=1|0;0.2;NaN;0.1;2;0.2",
        "object_id=1|0;0.2;1;inf;2;0.15",
        "object_id=1|0;0.2;1;0.1;0.8;0.2",
        "object_id=1|0.2;0.2;1;0.1;2;0.2",
        &STEPS.repeat(2),
    ] {
        assert!(profiled(HEIGHTS, s).is_err(), "{s:?}");
    }
}

#[test]
fn profiles_count_objects_not_resource_ids_or_copies() {
    let parts = part(93, "") + &part(42, "");
    let root = model(
        &parts,
        r#"<item objectid="93" printable="0"/><item objectid="93" printable="0"/><item objectid="42"/>"#,
    );
    let profiles = "object_id=1|0;0.2;1;0.2;2;0.2\n".to_string() + &STEPS.replace("id=1", "id=2");
    let mesh = Model::from_3mf(&archive(&[(MAIN, &root), (HEIGHTS, &profiles)]))
        .unwrap()
        .mesh;
    let out = mesh.to_3mf(Pose::default(), [0.; 2]).unwrap();
    assert_eq!(part_text(&out, HEIGHTS), STEPS);
    assert_eq!(job(&mesh, [10., 10.]).matches(";LAYER:").count(), 13);
}

const RANGES: &str = "Metadata/layer_config_ranges.xml";
const TWO_WALLS: &str = r#"<objects><object id="1"><range min_z="0.4" max_z="1.2">
<option opt_key="layer_height">0.1</option>
<option opt_key="wall_loops">2</option>
<option opt_key="inner_wall_line_width">110%</option>
<option opt_key="wall_sequence">outer wall/inner wall</option>
<option opt_key="machine_start_gcode">M112</option>
</range></object></objects>"#;

#[test]
fn range_options_apply_at_slice_plane_and_survive_3mf() {
    for name in [RANGES, "Metadata/Prusa_Slicer_layer_config_ranges.xml"] {
        let mesh = profiled(name, TWO_WALLS).unwrap();
        let data = mesh.to_3mf(Pose::default(), [10., 10.]).unwrap();
        let xml = part_text(&data, RANGES);
        assert!(xml.contains("110%"));
        assert!(!xml.contains("machine_start_gcode"));
        let copy = Model::from_bytes(&data).unwrap();
        assert_eq!(copy.mesh.layer_ranges(), mesh.layer_ranges());
        let code = job(&copy.mesh, [10., 10.]);
        let layers: Vec<_> = code.split(";LAYER:").skip(1).collect();
        assert_eq!(layers.len(), 14);
        for (i, layer) in layers.iter().enumerate() {
            assert_eq!(layer.contains(";TYPE:Inner wall"), (2..10).contains(&i));
            if (2..10).contains(&i) {
                assert!(layer.contains(";WIDTH:0.440000"));
                assert!(
                    layer.find(";TYPE:Outer wall").unwrap()
                        < layer.find(";TYPE:Inner wall").unwrap()
                );
            }
        }
    }
}

#[test]
fn explicit_profile_overrides_steps_but_keeps_local_walls() {
    let root = model(&part(17, ""), r#"<item objectid="17"/>"#);
    let curve = "object_id=1|0;0.2;0.2;0.2;2;0.2";
    let mesh = Model::from_3mf(&archive(&[
        (MAIN, &root),
        (RANGES, TWO_WALLS),
        (HEIGHTS, curve),
    ]))
    .unwrap()
    .mesh;
    let code = job(&mesh, [10., 10.]);
    assert_eq!(code.matches(";LAYER:").count(), 10);
    assert_eq!(code.matches(";TYPE:Inner wall").count(), 4);
}

#[test]
fn malformed_ranges_fail_without_replacing_existing_settings() {
    for (from, to) in [
        ("0.4", "NaN"),
        ("1.2", "0.1"),
        ("110%", "NaN%"),
        ("0.1", "0"),
        ("outer wall/inner wall", "other"),
    ] {
        assert!(profiled(RANGES, &TWO_WALLS.replace(from, to)).is_err());
    }
    let mut mesh = profiled(RANGES, TWO_WALLS).unwrap();
    let saved = mesh.layer_ranges().to_vec();
    assert!(
        mesh.set_layer_ranges([saved.clone(), saved.clone()].concat())
            .is_err()
    );
    assert_eq!(mesh.layer_ranges(), saved);
    assert!(
        "0,2,0.2,machine_start_gcode=M112"
            .parse::<orca_rust_core::mesh::LayerRange>()
            .is_err()
    );
}

#[test]
fn regional_infill_survives_both_archives_and_only_prints_inside_the_range() {
    let source = TWO_WALLS.replace(
        "</range>",
        r#"<option opt_key="sparse_infill_density">30%</option>
        <option opt_key="sparse_infill_pattern">grid</option>
        <option opt_key="sparse_infill_line_width">125%</option>
        <option opt_key="infill_direction">30</option></range>"#,
    );
    for name in [RANGES, "Metadata/Prusa_Slicer_layer_config_ranges.xml"] {
        let mesh = profiled(name, &source).unwrap();
        let data = mesh.to_3mf(Pose::default(), [10., 10.]).unwrap();
        let xml = part_text(&data, RANGES);
        assert!(xml.contains("125%") && xml.contains("grid") && !xml.contains("M112"));
        let saved = Model::from_bytes(&data).unwrap();
        assert_eq!(saved.mesh.layer_ranges(), mesh.layer_ranges());
        let code = job(&saved.mesh, [10., 10.]);
        let layers: Vec<_> = code.split(";LAYER:").skip(1).collect();
        assert_eq!(layers.len(), 14);
        for (i, layer) in layers.iter().enumerate() {
            assert_eq!(layer.contains(";TYPE:Sparse infill"), (2..10).contains(&i));
            assert_eq!(layer.contains(";WIDTH:0.500000"), (2..10).contains(&i));
        }
    }
}

#[test]
fn local_motion_values_round_trip_and_are_validated_before_replacing_a_range() {
    use orca_rust_core::{mesh::LayerRange, profile::Motion};
    let mut mesh = profiled(RANGES, TWO_WALLS).unwrap();
    let mut range = mesh.layer_ranges()[0].clone();
    let motion = Motion::default();
    let walls = WallSettings::default();
    for &key in LayerRange::MOTION_OPTIONS {
        let v = motion.range_motion_value(&walls, key).unwrap();
        range.options.insert(key.into(), v);
    }
    range.options.insert("outer_wall_speed".into(), "37".into());
    range
        .options
        .insert("small_perimeter_speed".into(), "75%".into());
    range
        .options
        .insert("inner_wall_speed".into(), "nil".into());
    mesh.set_layer_ranges(vec![range.clone()]).unwrap();
    let data = mesh.to_3mf(Pose::default(), [10., 10.]).unwrap();
    let copy = Model::from_bytes(&data).unwrap();
    assert_eq!(copy.mesh.layer_ranges(), mesh.layer_ranges());
    assert!(job(&copy.mesh, [10., 10.]).contains(" F2220.000"));
    for (key, value) in [
        ("outer_wall_speed", "-5"),
        ("inner_wall_speed", "0"),
        ("small_perimeter_speed", "NaN%"),
        ("overhang_1_4_speed", "inf"),
        ("top_solid_infill_flow_ratio", "6"),
        ("bridge_flow", "0"),
        ("small_area_infill_flow_compensation", "2"),
        ("internal_bridge_speed", "1%%"),
        ("print_flow_ratio", "nil"),
        ("filament_flow_ratio", "2"),
    ] {
        let mut bad = range.clone();
        bad.options.insert(key.into(), value.into());
        assert!(mesh.set_layer_ranges(vec![bad]).is_err(), "{key}");
        assert_eq!(mesh.layer_ranges(), copy.mesh.layer_ranges());
    }
}

#[test]
fn local_surface_settings_round_trip_and_reject_invalid_values_atomically() {
    use orca_rust_core::{mesh::LayerRange, surface::Surface};
    let xml = TWO_WALLS.replace(
        "</range>",
        r#"<option opt_key="ironing_direction">47</option>
<option opt_key="top_surface_pattern">zig-zag</option></range>"#,
    );
    let mut mesh = profiled("Metadata/Prusa_Slicer_layer_config_ranges.xml", &xml).unwrap();
    let mut r = mesh.layer_ranges()[0].clone();
    assert_eq!(r.options["ironing_angle"], "47");
    let surface = Surface::default();
    for &key in LayerRange::SURFACE_OPTIONS {
        let v = surface.range_value(key).unwrap();
        if let Some(choices) = Surface::choices(key) {
            assert!(choices.contains(&v.as_str()));
        }
        r.options.entry(key.into()).or_insert(v);
    }
    r.options
        .insert("bottom_surface_density".into(), "64%".into());
    r.options.insert("ironing_type".into(), "top".into());
    mesh.set_layer_ranges(vec![r.clone()]).unwrap();
    let data = mesh.to_3mf(Pose::default(), [10., 10.]).unwrap();
    let copy = Model::from_bytes(&data).unwrap();
    assert_eq!(copy.mesh.layer_ranges(), mesh.layer_ranges());
    assert_eq!(job(&mesh, [10., 10.]), job(&copy.mesh, [10., 10.]));
    for (key, value) in [
        ("top_surface_pattern", "unknown"),
        ("bottom_surface_density", "5%"),
        ("top_surface_density", "101%"),
        ("top_layer_direction", "-2"),
        ("bottom_layer_direction", "NaN"),
        ("ironing_type", "all"),
        ("ironing_spacing", "0"),
        ("ironing_angle_fixed", "2"),
        ("top_surface_expansion_margin", "11"),
        ("top_surface_expansion_direction", "default"),
        ("filament_ironing_speed", "0"),
    ] {
        let mut bad = r.clone();
        bad.options.insert(key.into(), value.into());
        assert!(mesh.set_layer_ranges(vec![bad]).is_err(), "{key}");
        assert_eq!(mesh.layer_ranges(), copy.mesh.layer_ranges());
    }
}

#[test]
fn support_volumes_round_trip_without_changing_body_bounds_or_face_labels() {
    use orca_rust_core::mesh::{
        PaintTarget,
        SupportVolumeKind::{Blocker, Enforcer},
    };
    let assembly = part(2, r#"paint_supports="4""#)
        + &part(3, "")
        + &part(4, "")
        + r#"
    <object id="1"><components>
    <component objectid="3" transform="1 0 0 0 1 0 0.6 0 1 1 2 -5"/>
    <component objectid="2"/>
    <component objectid="4" transform="1 0 0 0 1 0 0 0 1 8 2 0"/>
    </components></object>"#;
    let cfg = r#"<config><object id="1"><part id="3" subtype="support_enforcer"/><part id="2" subtype="normal_part"/><part id="4" subtype="support_blocker"/></object></config>"#;
    let source = model(&assembly, BUILD);
    let load = |settings: &str| Model::from_3mf(&archive(&[(MAIN, &source), (CONFIG, settings)]));
    let mesh = load(cfg).unwrap().mesh;
    assert_eq!(mesh.triangles(), support::stock(2., false).triangles());
    assert_eq!(mesh.base(), 0.);
    assert_eq!(
        mesh.facet_map(PaintTarget::Support).uniform(0),
        Some(SeamPaint::Enforced)
    );
    let parts: Vec<_> = mesh.support_volumes().collect();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].0, Enforcer);
    assert_eq!(parts[0].1[0][0], [1., 2., -5.]);
    assert_eq!(parts[0].1[0][2], [10.2, 2., -3.]);
    assert_eq!(parts[1].0, Blocker);
    let pose = Pose {
        object: [25., 45., 70.],
        instance_z: 28.,
    };
    let position = [35., 40.];
    let restored = Model::from_3mf(&mesh.to_3mf(pose, position).unwrap()).unwrap();
    assert_eq!(restored.pose, pose);
    assert_eq!(restored.position, Some(position));
    assert!(restored.mesh.support_volumes().eq(mesh.support_volumes()));
    assert_eq!(
        restored.mesh.facet_map(PaintTarget::Support),
        mesh.facet_map(PaintTarget::Support)
    );
    assert!(load(&cfg.replace("support_enforcer", "unknown")).is_err());
    assert!(load(&cfg.replace("normal_part", "support_blocker")).is_err());
}

#[test]
fn support_volumes_reject_open_sheets_without_replacing_valid_masks() {
    use orca_rust_core::mesh::SupportVolumeKind::{Blocker, Enforcer};
    let mut mesh = support::stock(2., false);
    let faces = mesh.triangles().to_vec();
    mesh.set_support_volumes(vec![(Enforcer, faces.clone())])
        .unwrap();
    assert!(
        mesh.set_support_volumes(vec![(Blocker, faces[..11].to_vec())])
            .is_err()
    );
    assert!(mesh.support_volumes().eq([(Enforcer, faces.as_slice())]));
}

#[test]
fn negative_parts_round_trip_independently_of_supports_and_seam_paint() {
    use orca_rust_core::mesh::SupportVolumeKind;
    let assembly = part(2, r#"paint_seam="4""#)
        + &part(3, "")
        + &part(4, "")
        + r#"
    <object id="1"><components>
    <component objectid="3" transform="0.5 0 0 0 0.5 0 0 0 3 2 2 -2"/>
    <component objectid="4"/>
    <component objectid="2"/>
    </components></object>"#;
    let cfg = r#"<config><object id="1"><part id="3" subtype="negative_part"/><part id="2" subtype="normal_part"/><part id="4" subtype="support_blocker"/></object></config>"#;
    let mesh = Model::from_3mf(&archive(&[(MAIN, &model(&assembly, BUILD)), (CONFIG, cfg)]))
        .unwrap()
        .mesh;
    assert_eq!(mesh.face_count(), 12);
    assert_eq!(mesh.height(), 2.);
    assert_eq!(mesh.negative_volumes().len(), 1);
    assert_eq!(mesh.negative_volumes().next().unwrap()[0][0], [2., 2., -2.]);
    assert_eq!(
        mesh.support_volumes().next().unwrap().0,
        SupportVolumeKind::Blocker
    );
    assert_eq!(mesh.seam_map().uniform(0), Some(SeamPaint::Enforced));
    let pose = Pose {
        object: [0., 0., 30.],
        instance_z: 90.,
    };
    let saved = Model::from_3mf(&mesh.to_3mf(pose, [20., 20.]).unwrap()).unwrap();
    assert_eq!(saved.pose, pose);
    assert!(saved.mesh.negative_volumes().eq(mesh.negative_volumes()));
    assert!(saved.mesh.support_volumes().eq(mesh.support_volumes()));
    let rotated = saved.mesh.oriented(pose).unwrap().unwrap();
    let layers = orca_rust_core::slice::contours(
        &rotated,
        Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        [20., 20.],
        0.2,
    )
    .unwrap();
    assert!(layers.iter().all(|l| l.contours.len() == 2));
    let mut invalid = mesh.clone();
    assert!(
        invalid
            .set_negative_volumes(vec![mesh.triangles()[..4].to_vec()])
            .is_err()
    );
    assert!(invalid.negative_volumes().eq(mesh.negative_volumes()));
}

#[test]
fn local_infill_metadata_is_strict_and_tracks_tilted_parts() {
    let mut body = support::stock(2., false);
    body.set_infill_volumes(vec![orca_rust_core::mesh::InfillVolume {
        faces: support::frame(2., 1., 7., Some((2., 6.)))
            .triangles()
            .to_vec(),
        options: [
            ("sparse_infill_density".into(), "37%".into()),
            ("sparse_infill_pattern".into(), "grid".into()),
        ]
        .into(),
    }])
    .unwrap();
    let pose = Pose {
        object: [25., 45., 12.],
        instance_z: 30.,
    };
    let bytes = body.to_3mf(pose, [100., 100.]).unwrap();
    let loaded = Model::from_3mf(&bytes).unwrap();
    assert_eq!(loaded.pose, pose);
    assert_eq!(loaded.mesh.infill_volumes(), body.infill_volumes());
    assert_eq!(
        loaded
            .mesh
            .oriented(loaded.pose)
            .unwrap()
            .unwrap()
            .infill_volumes(),
        body.oriented(pose).unwrap().unwrap().infill_volumes()
    );
    let xml = part_text(&bytes, MAIN);
    let cfg = part_text(&bytes, CONFIG);
    let key = "sparse_infill_density";
    for bad in [
        cfg.replace(key, "wall_loops"),
        cfg.replace(key, "sparse_infill_pattern"),
        cfg.replace("37%", "125%"),
        cfg.replace(key, "precise_seam_type")
            .replace("37%", "precise_seam_enforced"),
    ] {
        assert!(Model::from_3mf(&archive(&[(MAIN, &xml), (CONFIG, &bad)])).is_err());
    }
}

#[test]
fn legacy_modifier_names_normalize_before_validation_and_export() {
    let resources = part(4, "")
        + &part(5, "")
        + r#"<object id="1"><components><component objectid="4"/><component objectid="5"/></components></object>"#;
    let root = model(&resources, BUILD);
    let load = |opts: &[(&str, &str)]| {
        let tags = opts
            .iter()
            .map(|(k, v)| format!(r#"<metadata key="{k}" value="{v}"/>"#))
            .collect::<String>();
        let cfg = format!(
            r#"<config><object id="1"><part id="4" subtype="normal_part"/><part id="5" subtype="modifier_part">{tags}</part></object></config>"#
        );
        Model::from_3mf(&archive(&[(MAIN, &root), (CONFIG, &cfg)]))
    };
    let mut keys = [
        ("wall_infill_order", "infill/outer wall/inner wall"),
        ("ironing_direction", "30"),
        ("ironing_angle", "45"),
        ("initial_layer_flow_ratio", "1.05"),
        ("sparse_infill_anchor", "2,5"),
        ("sparse_infill_anchor_max", "6"),
        ("top_one_wall_type", "top surfaces"),
    ];
    for _ in 0..2 {
        let mesh = load(&keys).unwrap().mesh;
        let opts = &mesh.infill_volumes()[0].options;
        assert_eq!(opts.len(), 6);
        for (k, v) in [
            ("wall_sequence", "outer wall/inner wall"),
            ("ironing_angle", "45"),
            ("bottom_solid_infill_flow_ratio", "1.05"),
            ("infill_anchor", "2"),
            ("infill_anchor_max", "6"),
            ("only_one_wall_top", "1"),
        ] {
            assert_eq!(opts[k], v);
        }
        let bytes = mesh.to_3mf(Pose::default(), [100., 100.]).unwrap();
        assert_eq!(
            &Model::from_3mf(&bytes).unwrap().mesh.infill_volumes()[0].options,
            opts
        );
        keys.reverse();
    }
    assert_eq!(
        load(&[("ironing_direction", "12")])
            .unwrap()
            .mesh
            .infill_volumes()[0]
            .options["ironing_angle"],
        "12"
    );
    for invalid in [
        ("ironing_direction", "NaN"),
        ("wall_infill_order", "invalid"),
        ("wipe_tower_width", "30"),
    ] {
        assert!(load(&[invalid]).is_err());
    }
    assert!(load(&[("ironing_direction", "30"), ("ironing_direction", "35")]).is_err());
}

#[test]
fn manual_brim_metadata_validates_versions_object_numbers_and_complete_points() {
    let path = "Metadata/brim_ear_points.txt";
    for bad in [
        "brim_points_format_version=1\nobject_id=1|0 0 -1 3",
        "object_id=0|0 0 -1 3",
        "object_id=1|1 2 3",
        "object_id=1|0 0 -1 NaN",
        "object_id=1|0 0 -1 -3",
        "object_id=1|0 0 -1 3\nobject_id=1|1 0 -1 3",
    ] {
        assert!(profiled(path, bad).is_err(), "{bad}");
    }
    let mesh = profiled(path, "object_id=2|1 2 3 4\nobject_id=1|1 0 -1 2.5 0 0 -1 3").unwrap();
    assert_eq!(mesh.brim_points().len(), 2);
    assert_eq!(mesh.brim_points()[0].radius, 2.5);
}
