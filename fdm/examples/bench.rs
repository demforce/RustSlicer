use orca_rust_core::{
    job::{Job, Process, Settings},
    mesh::Model,
    profile::Profile,
    slice::{Volume, contours},
    walls::WallSettings,
};
use std::{hint::black_box, time::Instant};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let data = std::fs::read(&args[1]).unwrap();
    let model = Model::from_bytes(&data).unwrap();
    let mesh = model
        .mesh
        .oriented(model.pose)
        .unwrap()
        .unwrap_or(model.mesh);
    let repeats: usize = args[3].parse().unwrap();
    let mut s = Settings {
        volume: Volume {
            x: 220.,
            y: 220.,
            z: 250.,
        },
        position: model.position.unwrap_or_default(),
        height: 0.2,
        width: 0.4,
    };
    let mut walls = WallSettings::default();
    let mut process = Process::default();
    let custom;
    let profile = match args[2].as_str() {
        "profile" | "export" => {
            custom = std::fs::read_to_string(args.get(4).expect("profile JSON path")).unwrap();
            Some(custom.as_str())
        }
        "seams" => Some(include_str!("seams.json")),
        "hybrid" => Some(include_str!("hybrid.json")),
        _ => None,
    }
    .map(|json| {
        let (motion, ignored) = Profile::from_json(json)
            .unwrap()
            .apply(&mut s, &mut process, &mut walls)
            .unwrap();
        assert!(ignored.is_empty());
        motion
    });
    // Build the job once so export measures the in-memory G-code writer.
    let prepared = (args[2] == "export").then(|| {
        Job::prepare_profile(&mesh, s, process, walls, profile.as_ref().unwrap().clone()).unwrap()
    });
    let start = Instant::now();
    for _ in 0..repeats {
        match args[2].as_str() {
            "export" => {
                black_box(prepared.as_ref().unwrap().simulation_gcode());
            }
            "load" => {
                black_box(Model::from_bytes(black_box(&data)).unwrap());
            }
            "job" => {
                black_box(Job::prepare(&mesh, s).unwrap());
            }
            "seams" | "hybrid" | "profile" => {
                let motion = profile.as_ref().unwrap().clone();
                black_box(Job::prepare_profile(&mesh, s, process, walls, motion).unwrap());
            }
            "walls" => {
                let process = Process {
                    walls: 2,
                    ..Process::default()
                };
                black_box(Job::prepare_with(&mesh, s, process).unwrap());
            }
            "contours" => {
                black_box(contours(&mesh, s.volume, s.position, s.height).unwrap());
            }
            _ => panic!(
                "bench FILE load|job|walls|seams|hybrid|contours|profile|export REPEATS [profile.json]"
            ),
        }
    }
    let elapsed = start.elapsed().as_secs_f64() * 1e6 / repeats as f64;
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let peak = status
        .lines()
        .find(|line| line.starts_with("VmHWM:"))
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("0");
    println!("{} {} {elapsed:.2} us/run {peak} KiB", args[1], args[2]);
}
