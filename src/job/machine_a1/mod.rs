//! Experimental single-plate output for the fixed Studio A1 / PLA Basic preset.
mod firmware;
mod package;
mod profile;
mod replay;
use super::{
    Job,
    simulation::Simulation,
    toolpath::{Extrusion, Motion, Timed, Trajectory, Volumes},
};
use profile::Profile;
use std::fmt::Write;

// End of the optional second calibration line. Without calibration Y is
// -0.5 instead. Both paths lift vertically before the first absolute XY.
const START_POSITION: [f64; 3] = [158., 1., 0.2];
const LEGACY_BEGIN: &str = "; ORCA_RUST_A1_MODEL_BEGIN v1\n";
const BEGIN: &str = "; ORCA_RUST_A1_MODEL_BEGIN v2\n";
const END: &str = "; ORCA_RUST_A1_MODEL_END\n";
const MAX_FILE: usize = 96 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Report {
    pub mode: Extrusion,
    pub volumes: Volumes,
    pub filament_mm: f64,
    pub grams: f64,
    pub peak_flow: f64,
    pub peak_z: f64,
    pub seconds: f64,
    pub first_seconds: f64,
    pub layers: usize,
    pub deposits: usize,
    pub first_wall_deposits: usize,
    pub bbox: [f64; 4],
    pub height: f64,
}

#[derive(Debug)]
pub struct Output {
    process: Option<Box<crate::process::Plate>>,
    roof: Vec<crate::mesh::Triangle>,
    gcode: String,
    report: Report,
}
impl Output {
    pub fn gcode(&self) -> &str {
        &self.gcode
    }
    pub fn report(&self) -> &Report {
        &self.report
    }
}
fn decimal(v: f64) -> String {
    format!("{v:.6}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

fn machine_blocks(bbox: [f64; 4], height: f64) -> (String, String) {
    let [x, y, r, t] = bbox;
    let start = profile::START
        .replace("@X@", &decimal(x))
        .replace("@Y@", &decimal(y))
        .replace("@W@", &decimal(r - x))
        .replace("@D@", &decimal(t - y));
    let end = profile::END
        .replace("@CY@", &decimal((y + t) * 0.5))
        .replace("@LIFT@", &decimal(height + 0.4))
        .replace("@HIGH@", &decimal(height + 100.))
        .replace("@PARK@", &decimal(height + 98.));
    (start, end)
}

fn boundary(job: &Job) -> Result<([f64; 4], f64), String> {
    let mut b = [256., 256., 0., 0.];
    let mut h = 0_f64;
    for l in &job.layers {
        for m in l.moves.iter().filter(|m| m.extrude) {
            for [x, y] in [m.from, m.to] {
                b[0] = f64::min(b[0], x - 0.2);
                b[1] = f64::min(b[1], y - 0.2);
                b[2] = f64::max(b[2], x + 0.2);
                b[3] = f64::max(b[3], y + 0.2);
            }
            h = h.max(m.from_z).max(m.to_z);
        }
    }
    // Leave the front calibration lines clear. The embedded Studio ending
    // implements the max_layer_z + 100 < 256 branch only.
    if b[0] < 0. || b[1] < 5. || b[2] > 256. || b[3] > 256. || !(0.2..155.999999).contains(&h) {
        return Err("A1 · Pezzo fuori piatto, vicino alle linee di calibrazione (Y < 5 mm) o troppo alto per la sequenza finale (Z < 156 mm).".into());
    }
    let round = |v: f64| (v * 1e6).round() / 1e6;
    Ok((b.map(round), round(h)))
}

// Free outlines use a rectangular core and two semicircular
// sides. Full-density raster amounts integrate the occupied strip instead.
fn volume(line: super::toolpath::Segment, width: f64, ratio: f64, outline: bool) -> Volumes {
    let effective = match line.motion {
        Motion::Deposit { height } if outline => {
            width - height * (1. - std::f64::consts::FRAC_PI_4)
        }
        _ => width,
    };
    line.volumes(effective, ratio)
}

fn program(job: &Job, p: &Profile, mode: Extrusion) -> Result<(Vec<Timed>, Report), String> {
    let (bbox, height) = boundary(job)?;
    let mut report = Report {
        mode,
        bbox,
        height,
        layers: job.layers.len(),
        volumes: Volumes::default(),
        filament_mm: 0.,
        grams: 0.,
        peak_flow: 0.,
        peak_z: 0.,
        seconds: 0.,
        first_seconds: 0.,
        deposits: 0,
        first_wall_deposits: job.layers[0].wall_deposits(),
    };
    let trajectory = Trajectory::from_job(job, START_POSITION, p.hop, p.minimum_travel)?;
    let mut distances = vec![0.; job.layers.len()];
    for line in &trajectory.segments {
        if matches!(line.motion, Motion::Deposit { .. }) {
            distances[line.layer] += line.length();
        }
    }
    let mut result = Vec::with_capacity(trajectory.segments.len());
    let mut feeds = job
        .layers
        .iter()
        .flat_map(|l| &l.moves)
        .filter(|m| m.extrude);
    let mut outline_end = 0;
    let mut current = None;
    for line in trajectory.segments {
        if current != Some(line.layer) {
            current = Some(line.layer);
            outline_end = report.deposits
                + if line.layer == 0 || job.process.is_some() {
                    job.layers[line.layer].wall_deposits()
                } else {
                    0
                };
        }
        let v = volume(line, job.width, p.ratio, report.deposits < outline_end);
        let (e, speed, accel) = match line.motion {
            Motion::Deposit { height } => {
                if !(0.079999..=0.280001).contains(&height) {
                    return Err("Spessore A1 fuori intervallo.".into());
                }
                report.volumes.spatial += v.spatial;
                report.volumes.projected += v.projected;
                report.deposits += 1;
                let (max, accel) = if line.layer == 0 {
                    (p.first_speed, p.first_accel)
                } else {
                    (p.speed, p.accel)
                };
                let cap = feeds
                    .next()
                    .ok_or("Deposito senza percorso")?
                    .process
                    .map_or(40., |(_, speed)| speed);
                let speed = max
                    .min(cap)
                    .min((distances[line.layer] / p.cooling).max(p.min_speed));
                (v.selected(mode) / p.limits.filament_area, speed, accel)
            }
            Motion::Travel => (
                0.,
                if line.xy() == 0. {
                    10.
                } else {
                    p.travel
                        .min(100.)
                        .min(job.process.as_ref().map_or(100., |p| p.travel))
                },
                p.accel,
            ),
            Motion::Retract => (-p.retract, p.pull, p.first_accel),
            Motion::Prime => (p.retract, p.push, p.first_accel),
        };
        let e = (e * 1e8).round() / 1e8;
        if e == 0. && line.motion != Motion::Travel {
            return Err("Tratto troppo corto per il dosaggio.".into());
        }
        // A common conservative layer acceleration avoids oscillating
        // M204 on every short link, without exceeding any axis limit.
        let cap = if line.layer == 0 {
            p.first_accel
        } else {
            p.limits.accel[2]
        };
        let m = p.limits.plan(line, e, speed, accel.min(cap))?;
        let time = m.seconds();
        if matches!(line.motion, Motion::Deposit { .. }) {
            report.filament_mm += m.e;
            report.peak_flow = report.peak_flow.max(m.e * p.limits.filament_area / time);
        }
        report.peak_z = report.peak_z.max((line.to[2] - line.from[2]).abs() / time);
        report.seconds += time;
        if line.layer == 0 {
            report.first_seconds += time;
        }
        result.push(m);
    }
    report.grams = report.filament_mm * p.limits.filament_area * p.density / 1000.;
    Ok((result, report))
}

fn render(job: &Job, p: &Profile, moves: &[Timed], r: &Report) -> Result<String, String> {
    let (start, end) = machine_blocks(r.bbox, r.height);
    let minutes = r.seconds as u64 / 60;
    let seconds = r.seconds as u64 % 60;
    let mode = match r.mode {
        Extrusion::Projected => "XY",
        Extrusion::Spatial => "XYZ",
    };
    let mut out = format!(
        "; HEADER_BLOCK_START\n; Orca Rust A1 experimental v2 · NOT HARDWARE VALIDATED\n; model printing time: {minutes}m {seconds}s\n; total layer number: {}\n; total filament length [mm] : {:.5}\n; total filament volume [cm^3] : {:.6}\n; total filament weight [g] : {:.5}\n; filament_density: {}\n; filament_diameter: 1.75\n; max_z_height: {:.6}\n; filament: 1\n; HEADER_BLOCK_END\n\n; CONFIG_BLOCK_START\n{}; CONFIG_BLOCK_END\n\n; EXECUTABLE_BLOCK_START\n{start}{BEGIN}; VOLUME_MODEL {mode}\n",
        r.layers,
        r.filament_mm,
        r.filament_mm * p.limits.filament_area / 1000.,
        r.grams,
        p.density,
        r.height,
        profile::config(job.process.as_deref())
    );
    let head = job.head.ok_or("Testina mancante")?;
    writeln!(
        out,
        "; ORCA_CLEARANCE {} {} {} {}",
        head.clearance, head.rod_height, head.incidence_deg, head.step_deg
    )
    .unwrap();
    writeln!(out, "; ORCA_FIRST_WALLS {}", r.first_wall_deposits).unwrap();
    if let Some(plate) = &job.process {
        writeln!(out, "; ORCA_VARIABLE_PATHS {}", job.roof.len()).unwrap();
        writeln!(
            out,
            "; ORCA_PROCESS {}",
            serde_json::to_string(plate).map_err(|e| e.to_string())?
        )
        .unwrap();
        for t in &job.roof {
            writeln!(
                out,
                "; ORCA_FACE {}",
                serde_json::to_string(t).map_err(|e| e.to_string())?
            )
            .unwrap();
        }
    }
    if let Some(c) = job.correction {
        writeln!(out, "; SURFACE_DROP_MM {:.6}", c.max_drop).unwrap();
    }
    writeln!(out, "G21\nG90\nM83\nM190 S{}\nM109 S{}", p.bed, p.hot).unwrap();
    let mut layer = None;
    let mut accel = 0;
    let events = firmware::Events::plan(moves, p)?;
    let mut last_fan = None;
    for (index, m) in moves.iter().enumerate() {
        let i = m.line.layer;
        if layer != Some(i) {
            layer = Some(i);
            let l = &job.layers[i];
            let top = l
                .moves
                .iter()
                .filter(|m| m.extrude)
                .map(|m| m.from_z.max(m.to_z))
                .fold(0., f64::max);
            out.push_str("; CHANGE_LAYER\n");
            if job.process.is_some() {
                writeln!(out, "; ORCA_OUTLINES {}", l.wall_deposits()).unwrap();
            }
            writeln!(out,"; Z_HEIGHT: {top:.6}\n; LAYER_HEIGHT: {:.6}\n; layer num/total_layer_count: {}/{}\nM73 L{}\nM991 S0 P{i}",l.thickness,i+1,r.layers,i+1).unwrap();
            let fan = &events[i].fan;
            if last_fan != Some(fan) {
                writeln!(out, "M106 S{fan}").unwrap();
                last_fan = Some(fan);
            }
            if i == 1 {
                out.push_str("M1003 S1\n");
            }
        }
        if r.layers > 1 && index + 2 == moves.len() {
            out.push_str("M1003 S0\n");
        }
        if accel != m.acceleration {
            accel = m.acceleration;
            writeln!(out, "M204 S{accel}").unwrap();
        }
        let [x, y, z] = m.line.to;
        match m.line.motion {
            Motion::Retract | Motion::Prime => write!(out, "G1 E{:.8}", m.e),
            Motion::Travel if m.line.xy() == 0. => write!(out, "G1 Z{z:.6}"),
            Motion::Travel => write!(out, "G1 X{x:.6} Y{y:.6} Z{z:.6}"),
            Motion::Deposit { height } => write!(
                out,
                "; ORCA_HEIGHT {height:.9}\nG1 X{x:.6} Y{y:.6} Z{z:.6} E{:.8}",
                m.e
            ),
        }
        .unwrap();
        writeln!(out, " F{}", m.feed).unwrap();
        if events[i].service_at == index {
            out.push_str(&firmware::service(i, r.bbox, m.line.to));
            accel = 1500;
        }
        if out.len() > MAX_FILE - 8192 {
            return Err("G-code A1 oltre il limite di 96 MiB.".into());
        }
    }
    write!(
        out,
        "M106 S0\n{END}{end}M73 P100 R0\n; EXECUTABLE_BLOCK_END\n"
    )
    .unwrap();
    let checksum = crc32fast::hash(out.as_bytes());
    writeln!(out, "; ORCA_CRC32 {checksum:08X}").unwrap();
    Ok(out)
}

impl Simulation {
    pub fn export_a1(&self, mode: Extrusion) -> Result<Output, String> {
        let job = self
            .exportable()
            .ok_or("Esportazione bloccata dagli avvisi di collisione.")?;
        if job.cad_layers.is_none()
            || job.width != 0.4
            || (job.layers[0].thickness - 0.2).abs() > 1e-8
            || job.roof.is_empty()
        {
            return Err(
                "Richiesta simulazione non planare A1 CAD, primo strato 0,20 mm e linea 0,40 mm."
                    .into(),
            );
        }
        let profile = Profile::load()?;
        let (moves, report) = program(job, &profile, mode)?;
        let gcode = render(job, &profile, &moves, &report)?;
        let (replay, count, filament) = replay::decode(&gcode)?;
        if count != report.deposits
            || (report.filament_mm - filament).abs() > 1e-6
            || replay.layer_count() != report.layers
        {
            return Err("Il percorso esportato differisce dal piano.".into());
        }
        if let Some(a) = replay.alerts().first() {
            return Err(format!("Rilettura A1 · {}", a.message));
        }
        Ok(Output {
            process: job.process.clone(),
            gcode,
            report,
            roof: job.roof.clone(),
        })
    }
}
