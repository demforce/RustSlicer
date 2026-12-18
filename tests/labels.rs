mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    mesh::{Mesh, Model, Pose},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};

fn export(mesh: &Mesh, profile: Value) -> Result<String, String> {
    let mut s = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 40.,
        },
        position: [10., 20.],
        height: 0.2,
        width: 0.4,
    };
    let mut p = Process::default();
    let mut w = WallSettings::default();
    let (motion, ignored) =
        Profile::from_json(&profile.to_string())?.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty());
    let job = Job::prepare_profile(mesh, s, p, w, motion)?;
    Ok(job.simulation_gcode())
}

#[test]
fn markers_do_not_change_motion_and_skip_adhesion() {
    let mut mesh = support::stock(0.6, true);
    mesh.set_object_name("Wing (left)! #2.stl");
    let mut options = json!({"gcode_flavor":"klipper","skirt_loops":1,"skirt_height":2,
        "brim_type":"outer_only","brim_width":1,"retraction_length":0.8,"wipe":true,
        "enable_arc_fitting":1,"fan_speedup_time":0.5});
    let original = export(&mesh, options.clone()).unwrap();
    options["gcode_label_objects"] = json!(true);
    options["exclude_object"] = json!("1");
    let code = export(&mesh, options).unwrap();
    let id = "Wing_left_2.stl_id_0_copy_0";
    assert!(code.contains(&format!("EXCLUDE_OBJECT_DEFINE NAME={id} CENTER=14,24 POLYGON=[[10,20],[18,20],[18,28],[10,28],[10,20]]\n")));
    assert_eq!(
        code.matches("; printing object Wing (left)! #2.stl id:0 copy 0")
            .count(),
        3
    );
    for layer in code.split("; printing object ").skip(1) {
        let start = layer
            .find(&format!("EXCLUDE_OBJECT_START NAME={id}"))
            .unwrap();
        let end = layer
            .find(&format!("EXCLUDE_OBJECT_END NAME={id}"))
            .unwrap();
        assert!(start < end);
        assert!(layer[start..end].contains(";TYPE:Outer wall"));
        assert!(layer.find("; stop printing object").unwrap() < end);
        assert!(!layer[start..end].contains(";TYPE:Skirt"));
        assert!(!layer[start..end].contains(";TYPE:Brim"));
    }
    assert!(code.contains(";TYPE:Brim") && code.contains(";TYPE:Skirt"));
    let stripped = code
        .split_inclusive('\n')
        .filter(|l| !l.starts_with("EXCLUDE_OBJECT_") && !l.contains("printing object "))
        .collect::<String>();
    assert_eq!(stripped, original);
}

#[test]
fn commands_are_flavor_specific_and_independent_from_comments() {
    let mesh = support::stock(0.4, false);
    for flavor in ["marlin", "marlin2", "reprapfirmware", "repetier"] {
        let code = export(
            &mesh,
            json!({"gcode_flavor":flavor,"exclude_object":true,"gcode_label_objects":0}),
        )
        .unwrap();
        assert!(!code.contains("printing object") && !code.contains("EXCLUDE_OBJECT"));
        if flavor == "repetier" {
            assert!(!code.contains("M486"));
            continue;
        }
        assert_eq!(code.matches("M486 S0").count(), 3);
        assert_eq!(code.matches("M486 S-1").count(), 3);
        assert!(code.contains(if flavor == "reprapfirmware" {
            "M486 S0 A\"Modello_id_0_copy_0\"\nM486 S-1"
        } else {
            "M486 S0\nM486 AModello_id_0_copy_0\nM486 S-1"
        }));
    }
    let code = export(
        &mesh,
        json!({"gcode_label_objects":true,"exclude_object":false,"gcode_comments":false}),
    )
    .unwrap();
    assert_eq!(code.matches("printing object Modello").count(), 4);
    assert!(!code.contains("M486"));
}

#[test]
fn convex_footprint_respects_tolerance_and_placement() {
    let rings = [0., 0.4]
        .into_iter()
        .map(|z| {
            (0..64)
                .map(|i| {
                    let (s, c) = (std::f64::consts::TAU * i as f64 / 64.).sin_cos();
                    [10. + 8. * c, 10. + 8. * s, z]
                })
                .collect()
        })
        .collect();
    let mesh = support::from_faces(support::loft(rings, [10., 10.]));
    let outline = |t: f64| {
        let code = export(
            &mesh,
            json!({"gcode_flavor":"klipper","exclude_object":true,"exclude_object_tolerance":t}),
        )?;
        let data = code
            .split_once("CENTER=20,30 POLYGON=")
            .unwrap()
            .1
            .lines()
            .next()
            .unwrap();
        let points: Vec<[f64; 2]> = serde_json::from_str(data).unwrap();
        assert_eq!(points.first(), points.last());
        Ok::<_, String>(points.len() - 1)
    };
    assert_eq!(outline(0.).unwrap(), 64);
    assert_eq!(outline(0.1).unwrap(), 32);
    assert_eq!(outline(1.).unwrap(), 8);
    assert_eq!(outline(5.).unwrap(), 4);
    for t in [-0.01, 5.01] {
        assert!(outline(t).unwrap_err().contains("exclude_object_tolerance"));
    }
}

#[test]
fn names_survive_3mf_and_cannot_inject_commands() {
    let mut mesh = support::stock(0.4, false);
    mesh.set_object_name("Gear & <L> \"A\"\r\nM112; \u{2028}G28");
    let pose = Pose {
        instance_z: 45.,
        ..Default::default()
    };
    let bytes = mesh.to_3mf(pose, [10., 20.]).unwrap();
    let model = Model::from_file_bytes(&bytes, std::path::Path::new("other.3mf")).unwrap();
    let placed = model.mesh.oriented(model.pose).unwrap().unwrap();
    assert_eq!(mesh.object_name(), placed.object_name());
    let code = export(
        &placed,
        json!({"gcode_label_objects":true,"gcode_flavor":"klipper","exclude_object":true}),
    )
    .unwrap();
    assert!(code.contains("; printing object Gear & <L> \"A\"  M112;  G28 id:0 copy 0"));
    assert!(code.contains("EXCLUDE_OBJECT_DEFINE NAME=Gear_L_A_M112_G28_id_0_copy_0 CENTER=14,24 POLYGON=[[8.343146,24],[14,18.343146]"));
    assert!(!code.contains("\nM112") && !code.contains("\nG28"));
}
