mod support;
use orca_rust_core::{
    job::{Job, WallMode},
    profile::{A1_NOZZLES, Preset, Profile},
    slice::Volume,
};
use std::fs;

#[test]
fn presets_match_reference_files_and_have_distinct_build_volumes() {
    let a1 = Profile::default();
    let generic = Preset::Generic.profile();
    assert_eq!(a1, Profile::load("profiles/a1.json".as_ref()).unwrap());
    assert_eq!(
        generic,
        Profile::load("profiles/generic.json".as_ref()).unwrap()
    );
    assert_eq!(a1.printer.model, Preset::A1);
    assert_eq!(a1.printer.nozzle_mm, 0.4);
    assert_eq!(a1.printer.filament_mm, 1.75);
    assert_eq!(
        a1.printer.volume_mm,
        Volume {
            x: 256.,
            y: 256.,
            z: 256.
        }
    );
    assert_eq!(
        generic.printer.volume_mm,
        Volume {
            x: 220.,
            y: 220.,
            z: 250.
        }
    );
    let mesh = support::stock(2., false);
    for position in [[248., 0.], [0., 248.]] {
        assert!(Job::prepare_with_profile(&mesh, &a1, position).is_ok());
        assert!(Job::prepare_with_profile(&mesh, &generic, position).is_err());
    }
    assert!(Job::prepare_with_profile(&mesh, &a1, [248.01, 0.]).is_err());
    let mut tall = support::stock(251., false);
    assert!(Job::prepare_with_profile(&tall, &generic, [0., 0.]).is_err());
    assert!(Job::prepare_with_profile(&tall, &a1, [0., 0.]).is_ok());
    tall = support::stock(257., false);
    assert!(Job::prepare_with_profile(&tall, &a1, [0., 0.]).is_err());
}

#[test]
fn local_profile_roundtrip_and_existing_file_protection() {
    let mut p = Preset::Generic.profile();
    p.printer.name = "Prova – ugello largo".into();
    p.printer.nozzle_mm = 0.8;
    p.printer.volume_mm.x = 310.;
    p.printer.filament_mm = 2.85;
    p.process.layer_height_mm = 0.25;
    p.process.line_width_mm = 0.72;
    p.process.wall_mode = WallMode::Variable;
    p.process.extrusion_mm_s = 32.5;
    p.process.travel_mm_s = 91.;
    p.process.z_mm_s = 7.;
    let path = std::env::temp_dir().join(format!("orca-profile-{}.json", std::process::id()));
    p.save(&path).unwrap();
    assert!(Profile::default().save(&path).is_err());
    assert_eq!(Profile::load(&path).unwrap(), p);
    fs::remove_file(path).unwrap();
    let json = p.to_json().unwrap();
    for field in ["position", "zoom", "output", "mesh"] {
        assert!(!json.contains(field));
    }
}

#[test]
fn profile_validation_is_shared_by_json_and_core() {
    assert!(Profile::from_json("{").is_err());
    assert!(Profile::from_json("{}").is_err());
    let mut profile = Profile::default();
    for nozzle in A1_NOZZLES {
        profile.printer.nozzle_mm = nozzle;
        assert!(profile.validate().is_ok());
    }
    let json = profile.to_json().unwrap();
    for (field, value) in [
        ("/printer/nozzle_mm", "0.5"),
        ("/printer/name", r#""""#),
        ("/printer/volume_mm/y", "220"),
        ("/printer/filament_mm", "0"),
        ("/process/wall_mode", r#""unknown""#),
        ("/process/line_width_mm", "0.1"),
        ("/process/layer_height_mm", "0.9"),
        ("/process/extrusion_mm_s", "-5"),
        ("/process/travel_mm_s", "0"),
        ("/process/z_mm_s", "0"),
        ("/process/wall_count", "0"),
        ("/process/wall_count", "11"),
        ("/process/infill_density_percent", "101"),
        ("/process/top_solid_layers", "-1"),
        ("/process/bottom_solid_layers", "21"),
        ("/version", "1"),
        ("/version", "4"),
        ("/estimation/density_g_cm3", "0"),
        ("/estimation/travel_accel_mm_s2", "-10"),
        ("/estimation/z_accel_mm_s2", "0"),
        ("/estimation/extrusion_accel_mm_s2", "0"),
        ("/estimation/junction_deviation_mm", "-1"),
    ] {
        let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
        *bad.pointer_mut(field).unwrap() = serde_json::from_str(value).unwrap();
        assert!(Profile::from_json(&bad.to_string()).is_err(), "{field}");
    }
    profile.process.z_mm_s = f64::NAN;
    assert!(profile.to_json().is_err());
    assert!(Job::prepare_with_profile(&support::stock(2., false), &profile, [0., 0.]).is_err());
}

#[test]
fn job_snapshots_process_speeds_and_filament_for_variable_width() {
    let mesh = support::stock_inner(2., Some(0.3));
    let mut p = Profile::default();
    p.printer.filament_mm = 2.85;
    p.process.wall_mode = WallMode::Variable;
    p.process.layer_height_mm = 0.25;
    p.process.extrusion_mm_s = 32.5;
    p.process.travel_mm_s = 89.;
    p.process.z_mm_s = 8.;
    let job = Job::prepare_with_profile(&mesh, &p, [0., 0.]).unwrap();
    assert_eq!(job.layers().len(), 8);
    assert_eq!(job.profile(), &p);
    p.printer.filament_mm = 1.75;
    p.process.travel_mm_s = 12.;
    let code = job.simulation_gcode();
    assert!(code.starts_with("; SIMULATION ONLY"));
    assert!(code.contains("G1 Z0.250000 F480\n"));
    let mut lines = code.lines().filter(|l| l.starts_with("G1 X"));
    for m in job.layers().iter().flat_map(|l| &l.moves) {
        let line = lines.next().unwrap();
        if m.extrude {
            let distance = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
            let expected =
                distance * m.width * 0.25 / (std::f64::consts::PI * (2.85_f64 / 2.).powi(2));
            assert!(line.ends_with(&format!(" E{expected:.7} F1950")));
        } else {
            assert!(line.ends_with(" F5340") && !line.contains(" E"));
        }
    }
    assert!(lines.next().is_none());
    assert!(
        !code
            .lines()
            .any(|l| l.starts_with("M10") || l.starts_with("G28"))
    );
}

#[test]
fn old_profile_upgrades_without_changing_the_raster() {
    let a1 = Profile::default();
    let s = a1.process;
    assert_eq!(
        (
            a1.version,
            s.wall_count,
            s.infill_density_percent,
            s.top_solid_layers,
            s.bottom_solid_layers
        ),
        (3, 2, 15, 3, 3)
    );
    let mut old = serde_json::to_value(&a1).unwrap();
    old.as_object_mut().unwrap().remove("estimation");
    assert!(Profile::from_json(&old.to_string()).is_err());
    old["version"] = 2.into();
    assert_eq!(Profile::from_json(&old.to_string()).unwrap(), a1);
    for field in [
        "wall_count",
        "infill_density_percent",
        "top_solid_layers",
        "bottom_solid_layers",
    ] {
        old["process"].as_object_mut().unwrap().remove(field);
    }
    assert!(Profile::from_json(&old.to_string()).is_err());
    old["version"] = 1.into();
    let migrated = Profile::from_json(&old.to_string()).unwrap();
    assert_eq!(migrated.version, 3);
    assert_eq!(
        Profile::from_json(&migrated.to_json().unwrap()).unwrap(),
        migrated
    );
    let mesh = support::stock(2., true);
    let legacy = Job::prepare(&mesh, a1.settings([0., 0.])).unwrap();
    assert_eq!(
        Job::prepare_with_profile(&mesh, &migrated, [0., 0.])
            .unwrap()
            .simulation_gcode(),
        legacy.simulation_gcode()
    );
}
