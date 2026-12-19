mod support;
use orca_rust_core::{
    job::{Job, Process, Settings},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};
use std::path::Path;

fn prepare(data: Value) -> Result<Job, String> {
    let mut settings = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        position: [10., 10.],
        height: 0.2,
        width: 0.4,
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (motion, inactive) =
        Profile::from_json(&data.to_string())?.apply(&mut settings, &mut p, &mut w)?;
    if !inactive.is_empty() {
        return Err(format!("inactive: {inactive:?}"));
    }
    Job::prepare_profile(&support::stock(2., false), settings, p, w, motion)
}
#[test]
fn raster_blocks_decode_and_geometry_stays_identical() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let before = prepare(json!({})).unwrap();
    let job=prepare(json!({"thumbnails":["40x35","64x32/jpg, 96x48/PNG"],"thumbnails_format":"QOI", "filament_colour":"#F05435","gcode_skip_config_block":1})).unwrap();
    let text = job.simulation_gcode();
    assert_eq!(job.estimate().seconds, before.estimate().seconds);
    assert_eq!(
        text.split_once("G21\n").unwrap().1,
        before.simulation_gcode().split_once("G21\n").unwrap().1
    );
    let mut list = text.split("; THUMBNAIL_BLOCK_START\n\n;\n").skip(1);
    for (tag, w, h, format) in [
        ("thumbnail_QOI", 40, 35, image::ImageFormat::Qoi),
        ("thumbnail_JPG", 64, 32, image::ImageFormat::Jpeg),
        ("thumbnail", 96, 48, image::ImageFormat::Png),
    ] {
        let block = list.next().unwrap();
        let (header, rest) = block.split_once('\n').unwrap();
        let (bytes, _) = rest
            .split_once(&format!("; {tag} end\n; THUMBNAIL_BLOCK_END\n"))
            .unwrap();
        let encoded: String = bytes
            .lines()
            .map(|line| {
                assert!(line.len() <= 80);
                line.strip_prefix("; ").unwrap()
            })
            .collect();
        assert_eq!(header, format!("; {tag} begin {w}x{h} {}", encoded.len()));
        let raw = STANDARD.decode(encoded).unwrap();
        let image = image::load_from_memory_with_format(&raw, format)
            .unwrap()
            .to_rgba8();
        assert_eq!(image.dimensions(), (w, h));
        assert!(image.pixels().any(|p| p[0] > 110 && p[0] > p[1]));
        if format != image::ImageFormat::Jpeg {
            assert_eq!(image.get_pixel(0, 0)[3], 0);
        }
    }
    assert!(list.next().is_none());
}
#[test]
fn invalid_options_rejected_and_empty_lists_disable_images() {
    for s in [
        "1x0",
        "10x1000",
        "2x-1",
        "12x3/Z",
        "100x2/PNG\nG1 X1",
        "1x1,,2x2",
        "120x120/JPG/X",
    ] {
        assert!(prepare(json!({"thumbnails":s})).is_err(), "{s:?}");
    }
    for x in [json!(""), json!([]), json!([""])] {
        let job = prepare(json!({"thumbnails":x})).unwrap();
        assert!(!job.simulation_gcode().contains("THUMBNAIL_BLOCK"));
    }
    assert!(prepare(json!({"thumbnails":vec!["999x999"; 8]})).is_err());
    assert!(prepare(json!({"thumbnails_format":"JPEG"})).is_err());
    for pos in ["0,1.1", "NaN,0", "0,0,0", "12", "1,-1"] {
        assert!(prepare(json!({"best_object_pos":pos})).is_err());
    }
}
#[test]
fn firmware_formats_are_framed() {
    let code = prepare(json!({"thumbnails":"32x32/COLPIC/#30394F, 640x320/COLPIC, 25x20/BTT_TFT"}))
        .unwrap()
        .simulation_gcode();
    assert_eq!(code.matches(";gimage:").count(), 1);
    assert_eq!(code.matches(";simage:").count(), 1);
    let rows = code
        .split_once(";00190014\r\n")
        .unwrap()
        .1
        .split_once("; bigtree thumbnail end\r\n")
        .unwrap()
        .0;
    assert_eq!(rows.lines().count(), 20);
    assert!(rows.lines().all(|l| l.starts_with(';')
        && l.len() == 101
        && l[1..].bytes().all(|v| v.is_ascii_hexdigit())));
}
#[test]
fn bundle_round_trip_retains_simulation_geometry_and_preview() {
    use std::io::{Cursor, Read};
    let job = prepare(json!({"use_3mf":true,"thumbnails":"48x48/PNG"})).unwrap();
    assert_eq!(
        job.suggested_filename(Path::new("test.stl")).unwrap(),
        "test.simulation.gcode.3mf"
    );
    let file = job.simulation_file().unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(&file)).unwrap();
    let mut entry = |key: &str| {
        let mut bytes = Vec::new();
        archive
            .by_name(key)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        bytes
    };
    let code = entry("Metadata/plate_1.gcode");
    assert_eq!(code, job.simulation_gcode().as_bytes());
    assert_eq!(
        entry("Metadata/plate_1.gcode.md5"),
        format!("{:X}", md5::compute(code)).as_bytes()
    );
    let icon = image::load_from_memory(&entry("Metadata/plate_1.png")).unwrap();
    assert_eq!(icon.width(), 300);
    let model = orca_rust_core::mesh::Model::from_bytes(&file).unwrap();
    assert_eq!(
        model.mesh.face_count(),
        support::stock(2., false).face_count()
    );
    let text = prepare(json!({})).unwrap();
    assert_eq!(
        text.simulation_file().unwrap(),
        text.simulation_gcode().as_bytes()
    );
}
#[test]
fn bundle_suffix_is_portable_and_cannot_be_duplicated() {
    for name in ["x.gcode.3mf", "x.gcode", "x"] {
        let job = prepare(json!({"use_3mf":"1","filename_format":name})).unwrap();
        assert_eq!(
            job.suggested_filename(Path::new("box.stl")).unwrap(),
            "x.gcode.3mf"
        );
    }
}

#[test]
fn arrange_uses_an_inset_and_clamps_to_room_without_affecting_center() {
    for (point, expected) in [
        (json!("0.25x0.75"), [21.5, 70.5]),
        (json!([0, 1]), [2., 90.]),
        (json!("0.5,0.5"), [46., 46.]),
    ] {
        let mut settings = Settings {
            volume: Volume {
                x: 100.,
                y: 100.,
                z: 40.,
            },
            position: [7., 11.],
            height: 0.2,
            width: 0.4,
        };
        let profile = Profile::from_json(&json!({"best_object_pos":point}).to_string()).unwrap();
        let (motion, ignored) = profile
            .apply(
                &mut settings,
                &mut Process::default(),
                &mut WallSettings::default(),
            )
            .unwrap();
        assert!(ignored.is_empty());
        assert_eq!(settings.position, [7., 11.]);
        let mesh = support::stock(2., false);
        assert_eq!(motion.bed.centered(&mesh, settings.volume, 1.), [46., 46.]);
        assert_eq!(motion.arranged_position(&mesh, settings.volume), expected);
    }
}

#[test]
fn supports_enlarge_the_hull_but_keep_the_same_fractional_target() {
    for (mode, edge) in [("normal(auto)", 7.), ("tree(auto)", 13.)] {
        let mut settings = Settings {
            volume: Volume {
                x: 100.,
                y: 100.,
                z: 40.,
            },
            position: [0., 0.],
            height: 0.2,
            width: 0.4,
        };
        let profile = Profile::from_json(
            &json!({"best_object_pos":"0.25,1","enable_support":1,"support_type":mode}).to_string(),
        )
        .unwrap();
        let (motion, _) = profile
            .apply(
                &mut settings,
                &mut Process::default(),
                &mut WallSettings::default(),
            )
            .unwrap();
        assert_eq!(
            motion.arranged_position(&support::stock(2., false), settings.volume),
            [21.5, 92. - edge]
        );
    }
}
