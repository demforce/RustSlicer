mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    mesh::Mesh,
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};
use support::stock;

const SETTINGS: Settings = Settings {
    volume: Volume {
        x: 100.,
        y: 100.,
        z: 100.,
    },
    position: [10.; 2],
    height: 0.2,
    width: 0.4,
};
const WALL: &str = "18.5x14,19.5x14,19.5x24,18.5x24";
fn slice(mesh: &Mesh, profile: Value) -> Result<Job, String> {
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, ignored) =
        Profile::from_json(&profile.to_string())?.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty());
    Job::prepare_profile(mesh, s, p, w, motion)
}

fn islands() -> Mesh {
    let mut faces = stock(2., false).triangles().to_vec();
    faces.extend(
        stock(2., false)
            .triangles()
            .iter()
            .map(|t| t.map(|[x, y, z]| [x + 10., y + 10., z])),
    );
    support::from_faces(faces)
}

#[test]
fn shared_and_individual_options_resolve_the_active_single_nozzle() {
    let mesh = stock(1., false);
    let blocked = "12x12,15x12,15x15,12x15";
    let p = json!({"bed_exclude_volume_mode":"per_extruder","bed_exclude_volumes":blocked,"extruder_bed_exclude_volumes":[WALL]});
    assert!(slice(&mesh, p.clone()).is_ok());
    for mode in ["shared", "toolhead_offset"] {
        let mut p = p.clone();
        p["bed_exclude_volume_mode"] = json!(mode);
        assert!(slice(&mesh, p).err().unwrap().contains("collisione 1"));
    }
    let p =
        json!({"bed_exclude_volume_mode":"per_extruder","extruder_bed_exclude_volumes":[blocked]});
    assert!(slice(&mesh, p).err().unwrap().contains("collisione 1"));
}

#[test]
fn open_height_ranges_and_multiple_prisms_are_clamped_and_ordered() {
    let mut p = Profile::default();
    p.put(
        "bed_exclude_volumes",
        &format!("..0.75;points={WALL} | 0.8..;POLYGON={WALL}\n -1..300;{WALL}"),
    );
    p.put("printable_height", "2");
    let (mut s, mut process, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    let (motion, ignored) = p.apply(&mut s, &mut process, &mut w).unwrap();
    assert!(ignored.is_empty());
    let v = motion.bed.collisions();
    assert_eq!(v.len(), 3);
    assert_eq!(
        v.iter().map(|p| (p.bottom, p.top)).collect::<Vec<_>>(),
        [(0., 0.75), (0.8, 2.), (0., 2.)]
    );
    assert!(v[0].active(0.75, 1.));
    assert!(!v[0].active(0.76, 1.));
}

#[test]
fn invalid_volume_definitions_fail_atomically() {
    let (mut s, mut p, mut w) = (SETTINGS, Process::default(), WallSettings::default());
    for spec in [
        "|",
        "2..1",
        "a..b",
        "NaN..2",
        "1..1",
        "101..",
        "..-1",
        "1..2;1..3",
        "0x0,3x4",
        "2x0,2x4,2x5",
        "0x0,2x3,0x2,1x0",
        "2x3,nanx4,4x1",
    ] {
        let mut profile = Profile::default();
        profile.put(
            "bed_exclude_volumes",
            &format!(
                "{WALL}|{spec}{}",
                if spec.contains("..") {
                    format!(";{WALL}")
                } else {
                    String::new()
                }
            ),
        );
        if spec == "|" {
            profile.put("bed_exclude_volumes", spec);
        }
        profile.put("wall_loops", "3");
        assert!(profile.apply(&mut s, &mut p, &mut w).is_err(), "{spec}");
        assert_eq!(p, Process::default());
    }
    for value in [
        json!({"bed_exclude_volume_mode":"invalid"}),
        json!({"extruder_bed_exclude_volumes":[WALL,WALL]}),
        json!({"bed_exclude_volumes":vec![WALL;65].join("|")}),
    ] {
        assert!(slice(&stock(2., false), value).is_err());
    }
}

#[test]
fn fully_enclosed_prism_differs_from_a_through_hole_and_a_clear_upper_interval() {
    let profile = json!({"bed_exclude_volumes":"0.51..0.59;13x13,15x13,15x15,13x15"});
    assert!(
        slice(&stock(2., false), profile.clone())
            .err()
            .unwrap()
            .contains("modello")
    );
    assert!(slice(&stock(2., true), profile.clone()).is_ok());
    assert!(slice(&stock(0.4, false), profile).is_ok());
    let side = json!({"bed_exclude_volumes":"0.51..0.59;8x11,12x11,12x12,8x12"});
    assert!(
        slice(&stock(2., false), side)
            .err()
            .unwrap()
            .contains("modello")
    );
}

#[test]
fn calibrated_height_and_raft_shift_affect_placement() {
    let mut profile = json!({"bed_exclude_volumes":"2.1..2.2;11x11,17x11,17x17,11x17"});
    let mesh = stock(2., false);
    assert!(slice(&mesh, profile.clone()).is_ok());
    profile["filament_shrinkage_compensation_z"] = json!("90%");
    assert!(
        slice(&mesh, profile.clone())
            .err()
            .unwrap()
            .contains("modello")
    );
    profile["filament_shrinkage_compensation_z"] = json!("100%");
    profile["raft_layers"] = json!(3);
    assert!(slice(&mesh, profile).err().unwrap().contains("modello"));
}

#[test]
fn an_active_interval_changes_travel_only_and_releases_at_its_top() {
    let mut profile: Value =
        serde_json::from_str(include_str!("../examples/collision.json")).unwrap();
    let mesh = islands();
    let job = slice(&mesh, profile.clone()).unwrap();
    profile["bed_exclude_volumes"] = json!("");
    let plain = slice(&mesh, profile).unwrap();
    for (i, (a, b)) in job.layers().iter().zip(plain.layers()).enumerate() {
        let extrusions = |l: &orca_rust_core::job::PrintLayer| {
            l.moves
                .iter()
                .filter(|m| m.extrude)
                .map(|m| (m.from, m.to, m.width))
                .collect::<Vec<_>>()
        };
        assert_eq!(extrusions(a), extrusions(b));
        let extra = a.moves.len() - b.moves.len();
        assert_eq!(extra, if (2..5).contains(&i) { 4 } else { 0 });
        assert!(a.moves.windows(2).all(|p| p[0].to == p[1].from));
    }
    assert!(job.simulation_gcode().contains("X18.450000 Y13.950000"));
    assert_eq!(job.usage().length, plain.usage().length);
}

#[test]
fn unreachable_destination_does_not_emit_a_crossing_move() {
    let profile = json!({"bed_exclude_volumes":"0.5..1.1;18.5x0,19.5x0,19.5x100,18.5x100"});
    assert!(
        slice(&islands(), profile)
            .err()
            .unwrap()
            .contains("Nessun percorso libero")
    );
}

#[test]
fn added_legs_preserve_retractions_wipes_and_lift_endpoints() {
    let mesh = islands();
    for kind in ["Normal Lift", "Spiral Lift", "Slope Lift"] {
        let profile = json!({"bed_exclude_volumes":format!("2.1..2.5;{WALL}"),"z_hop_types":kind,"retraction_length":0.8,"z_hop":0.4,"wipe":1,"wipe_distance":0.5,"retraction_minimum_travel":1,"enable_arc_fitting":1});
        let job = slice(&mesh, profile).unwrap();
        let last = job.layers().last().unwrap();
        assert!(last.moves.iter().any(|m| m.role == Role::Wipe));
        assert!(
            last.moves
                .iter()
                .any(|m| m.role == Role::Travel && (m.to[0] - 18.45).abs() < 0.001)
        );
        for pull in &last.retractions {
            assert!(matches!(
                last.moves[pull.before].role,
                Role::Travel | Role::Wipe
            ));
        }
        let code = job.simulation_gcode();
        assert!(code.contains(";WIPE_START"));
    }
}

#[test]
fn clipping_the_brim_depends_on_actual_first_layer_thickness() {
    let mesh = stock(2., false);
    let mut profile = json!({"brim_width":4,"brim_type":"outer_only","bed_exclude_volumes":"0.25..0.35;4x3,9x3,9x25,4x25"});
    let full = slice(&mesh, profile.clone()).unwrap();
    profile["initial_layer_print_height"] = json!(0.3);
    let clipped = slice(&mesh, profile).unwrap();
    let near = |j: &Job| {
        j.layers()[0]
            .moves
            .iter()
            .filter(|m| m.role == Role::Brim)
            .map(|m| m.from[0].min(m.to[0]))
            .fold(f64::INFINITY, f64::min)
    };
    assert!(near(&full) < 8.);
    assert!(near(&clipped) > 9.19);
}
