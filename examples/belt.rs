//! Map one JSON request per line from slicer coordinates to machine XYZ.
use orca_rust_core::{
    job::{Process, Settings},
    profile::Profile,
    slice::Volume,
    walls::WallSettings,
};
use std::io::{self, BufRead};

fn main() -> Result<(), String> {
    for line in io::stdin().lock().lines() {
        let data: serde_json::Value =
            serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let mut settings = Settings {
            volume: Volume {
                x: 220.,
                y: 220.,
                z: 250.,
            },
            position: [0.; 2],
            height: 0.2,
            width: 0.4,
        };
        let (motion, inactive) = Profile::from_json(&data["profile"].to_string())?.apply(
            &mut settings,
            &mut Process::default(),
            &mut WallSettings::default(),
        )?;
        if !inactive.is_empty() {
            return Err(format!("Opzioni inattive: {inactive:?}"));
        }
        let point = |key: &str| {
            serde_json::from_value::<[f64; 3]>(data[key].clone()).map_err(|e| e.to_string())
        };
        let frame = motion.belt.frame(point("max")?);
        println!("{}", serde_json::json!(frame.to_machine(point("point")?)));
    }
    Ok(())
}
