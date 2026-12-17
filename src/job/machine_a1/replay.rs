//! Decoder for this writer's A1 dialect only. Do not execute macros or infer
//! positions from conditional homing, calibration, purge and parking scripts.
use super::{BEGIN, END, Profile, boundary, firmware, machine_blocks, package};
use crate::{
    job::{
        Job, MAX_MOVES, Move, PrintLayer,
        clearance::Envelope,
        simulation::Simulation,
        toolpath::{Extrusion, Motion, Segment, diagonal_link},
    },
    machine::BAMBU,
};
use std::str::FromStr;
type Result<T> = std::result::Result<T, String>;
const BAD: &str = "G-code A1 non valido o formato non supportato.";
fn number<T: FromStr>(s: &str) -> Result<T> {
    s.parse().map_err(|_| BAD.into())
}
fn field(s: &str, letter: char) -> Result<f64> {
    let value: f64 = number(s.strip_prefix(letter).ok_or(BAD)?)?;
    if !value.is_finite() {
        return Err(BAD.into());
    }
    Ok(value)
}
// The only allowed unretracted travel is a single short lateral link
// between opposite raster strokes, optionally bracketed by a lift and descent.
enum Link {
    Lift,
    Across,
    Down,
    Direct,
}
struct Reader {
    pos: [f64; 3],
    layers: Vec<PrintLayer>,
    times: Vec<f64>,
    height: Option<f64>,
    accel: u32,
    retracted: bool,
    link: Option<Link>,
    elapsed: f64,
    deposits: usize,
    first_walls: Option<usize>,
    outline_end: usize,
    filament: f64,
}
impl Reader {
    fn movement(&mut self, raw: &str, p: &Profile, mode: Extrusion) -> Result<()> {
        let i = self.layers.len().checked_sub(1).ok_or(BAD)?;
        let l = &mut self.layers[i];
        let mut to = self.pos;
        let words: Vec<_> = raw.split_ascii_whitespace().collect();
        let (e, f) = match words.as_slice() {
            [e, f] if e.starts_with('E') => (field(e, 'E')?, f),
            [z, f] => {
                to[2] = field(z, 'Z')?;
                (0., f)
            }
            [x, y, z, tail @ ..] => {
                to = [field(x, 'X')?, field(y, 'Y')?, field(z, 'Z')?];
                match tail {
                    [e, f] => (field(e, 'E')?, f),
                    [f] => (0., f),
                    _ => return Err(BAD.into()),
                }
            }
            _ => return Err(BAD.into()),
        };
        let feed: u32 = number(f.strip_prefix('F').ok_or(BAD)?)?;
        if self.times.len() >= MAX_MOVES
            || to.iter().any(|v| !(0.0..=256.).contains(v))
            || feed == 0
            || self.accel == 0
        {
            return Err(BAD.into());
        }
        let mut line = Segment {
            from: self.pos,
            to,
            layer: i,
            motion: Motion::Travel,
        };
        let d = line.length();
        let mut thickness = 0.;
        let (speed, accel) = if d == 0. {
            if self.link.is_some()
                || self.height.is_some()
                || e != (if self.retracted {
                    p.retract
                } else {
                    -p.retract
                })
            {
                return Err("Retrazione A1 non bilanciata.".into());
            }
            self.retracted = !self.retracted;
            (if self.retracted { p.pull } else { p.push }, p.first_accel)
        } else if e == 0. {
            if self.height.is_some() || (line.xy() > 0. && self.pos[2] != to[2]) {
                return Err(BAD.into());
            }
            if !self.retracted {
                let lateral = to[0] == self.pos[0]
                    && to[1] > self.pos[1]
                    && line.xy() <= 0.400001
                    && line.xy() < p.minimum_travel;
                let start = l.moves.last().is_some_and(|m| m.extrude);
                self.link = Some(match self.link {
                    None if start && lateral => Link::Direct,
                    None if start && line.xy() == 0. && to[2] > self.pos[2] => Link::Lift,
                    Some(Link::Lift) if line.xy() > 0. && line.xy() < p.minimum_travel => {
                        Link::Across
                    }
                    Some(Link::Across) if line.xy() == 0. && to[2] < self.pos[2] => Link::Down,
                    _ => return Err(BAD.into()),
                });
            }
            (
                if line.xy() == 0. {
                    10.
                } else {
                    p.travel.min(100.)
                },
                p.accel,
            )
        } else {
            if let Some(link) = self.link.take() {
                let n = match link {
                    Link::Down => 4,
                    Link::Direct => 2,
                    _ => return Err(BAD.into()),
                };
                let prev = &l.moves[l.moves.len() - n];
                let start = [self.pos[0], self.pos[1]];
                let horizontal = prev.from[1] == prev.to[1]
                    && to[1] == self.pos[1]
                    && prev.to[0] == start[0]
                    && start[1] > prev.to[1]
                    && start[1] - prev.to[1] <= 0.400001
                    && (prev.to[0] - prev.from[0]) * (to[0] - start[0]) < 0.;
                let diagonal = n == 4
                    && diagonal_link(
                        [prev.from, prev.to, start, [to[0], to[1]]],
                        0.4,
                        p.minimum_travel,
                    );
                if !horizontal && !diagonal {
                    return Err(BAD.into());
                }
            }
            thickness = self.height.take().ok_or(BAD)?;
            if self.retracted
                || line.xy() == 0.
                || e <= 0.
                || !(0.079999..=0.280001).contains(&thickness)
            {
                return Err(BAD.into());
            }
            let expected = if i == 0 {
                0.2
            } else {
                ((self.pos[2] + to[2]) / 2. - 0.2) / i as f64
            };
            if (i == 0 && (self.pos[2] != 0.2 || to[2] != 0.2))
                || (expected - thickness).abs() > 0.000002
            {
                return Err("Spessore incompatibile con Z.".into());
            }
            line.motion = Motion::Deposit { height: thickness };
            let wall = self.deposits < self.outline_end;
            let filament =
                super::volume(line, 0.4, p.ratio, wall).selected(mode) / p.limits.filament_area;
            if (filament - e).abs() > 0.000001 {
                return Err("Estrusione A1 incoerente con la traiettoria.".into());
            }
            self.filament += e;
            self.deposits += 1;
            l.max_slope_deg = l
                .max_slope_deg
                .max((to[2] - self.pos[2]).abs().atan2(line.xy()).to_degrees());
            l.thickness = l.thickness.max(thickness);
            (40., if i == 0 { p.first_accel } else { p.accel })
        };
        let limit = p.limits.plan(line, e, speed, accel)?;
        if feed > limit.feed + 1 || self.accel > limit.acceleration + 1 {
            return Err("Limiti di velocità, portata o accelerazione A1 superati.".into());
        }
        l.z = l.z.max(to[2]);
        l.moves.push(Move {
            process: None,
            from: [self.pos[0], self.pos[1]],
            to: [to[0], to[1]],
            from_z: self.pos[2],
            to_z: to[2],
            extrude: thickness > 0.,
            thickness,
        });
        self.elapsed += (if d == 0. { e.abs() } else { d }) * 60. / feed as f64;
        self.times.push(self.elapsed);
        self.pos = to;
        Ok(())
    }
}

pub(super) fn decode(code: &str) -> Result<(Simulation, usize, f64)> {
    let (checked, sum) = code.rsplit_once("; ORCA_CRC32 ").ok_or(BAD)?;
    if sum != format!("{:08X}\n", crc32fast::hash(checked.as_bytes())) {
        return Err("Controllo CRC del G-code fallito.".into());
    }
    let legacy = checked.contains(super::LEGACY_BEGIN);
    let version = if legacy { 1 } else { 2 };
    let (prefix, rest) = checked
        .split_once(if legacy { super::LEGACY_BEGIN } else { BEGIN })
        .ok_or(BAD)?;
    let (body, suffix) = rest.split_once(END).ok_or(BAD)?;
    let mut lines = body.lines();
    let mode = match lines.next() {
        Some("; VOLUME_MODEL XY") => Extrusion::Projected,
        Some("; VOLUME_MODEL XYZ") => Extrusion::Spatial,
        _ => return Err(BAD.into()),
    };
    let mut r = Reader {
        pos: super::START_POSITION,
        layers: Vec::new(),
        times: Vec::new(),
        height: None,
        accel: 0,
        retracted: false,
        link: None,
        elapsed: 0.,
        deposits: 0,
        first_walls: None,
        outline_end: 0,
        filament: 0.,
    };
    let p = Profile::load()?;
    let mut head = BAMBU[0].with_cad(true)?.head;
    let mut fields = lines
        .next()
        .and_then(|s| s.strip_prefix("; ORCA_CLEARANCE "))
        .ok_or(BAD)?
        .split_ascii_whitespace();
    for value in [
        &mut head.clearance,
        &mut head.rod_height,
        &mut head.incidence_deg,
        &mut head.step_deg,
    ] {
        *value = number(fields.next().ok_or(BAD)?)?;
    }
    if fields.next().is_some() {
        return Err(BAD.into());
    }
    head.validate()?;
    if !legacy {
        let n = number(
            lines
                .next()
                .and_then(|l| l.strip_prefix("; ORCA_FIRST_WALLS "))
                .ok_or(BAD)?,
        )?;
        r.first_walls = Some(n);
        r.outline_end = n;
    }
    let mut commands = lines.peekable();
    let mut roof = Vec::new();
    let mut process = None;
    let mut outlines = vec![];
    if !legacy
        && let Some(n) = commands
            .peek()
            .and_then(|l| l.strip_prefix("; ORCA_VARIABLE_PATHS "))
    {
        let count: usize = number(n)?;
        if !(1..=1_000_000).contains(&count) {
            return Err(BAD.into());
        }
        commands.next();
        let data = commands
            .next()
            .and_then(|l| l.strip_prefix("; ORCA_PROCESS "))
            .ok_or(BAD)?;
        let plate = crate::process::Plate::from_json(data)?;
        plate.validate_a1()?;
        process = Some(Box::new(plate));
        for _ in 0..count {
            let face = commands
                .next()
                .and_then(|l| l.strip_prefix("; ORCA_FACE "))
                .ok_or(BAD)?;
            roof.push(serde_json::from_str::<crate::mesh::Triangle>(face).map_err(|_| BAD)?);
        }
    }
    if commands
        .peek()
        .is_some_and(|s| s.starts_with("; SURFACE_DROP_MM "))
    {
        commands.next();
    }
    for expected in [
        "G21",
        "G90",
        "M83",
        &format!("M190 S{}", p.bed),
        &format!("M109 S{}", p.hot),
    ] {
        if commands.next() != Some(expected) {
            return Err(BAD.into());
        }
    }
    let mut services = Vec::new();
    let mut recovery = Vec::new();
    let mut notifications = Vec::new();
    let mut fans = Vec::new();
    while let Some(line) = commands.next() {
        if line.len() > 256 {
            return Err(BAD.into());
        }
        if line == firmware::BEGIN && !legacy {
            if !r.retracted
                || r.layers.len() != services.len() + 1
                || !r.layers.last().is_some_and(|l| {
                    l.moves
                        .last()
                        .is_some_and(|m| m.from_z < m.to_z && m.from == m.to)
                })
            {
                return Err("Ingresso nel servizio A1 non valido.".into());
            }
            let mut raw = format!("{line}\n");
            loop {
                let next = commands.next().ok_or(BAD)?;
                if raw.len() + next.len() > 4096 {
                    return Err(BAD.into());
                }
                raw.push_str(next);
                raw.push('\n');
                if next == firmware::END {
                    break;
                }
            }
            services.push((r.pos, raw));
            r.accel = 1500;
        } else if line == "; CHANGE_LAYER" {
            if r.layers.len() >= crate::slice::MAX_LAYERS
                || r.retracted
                || r.link.is_some()
                || r.height.is_some()
            {
                return Err(BAD.into());
            }
            r.layers.push(PrintLayer {
                z: 0.,
                thickness: 0.,
                max_slope_deg: 0.,
                moves: Vec::new(),
            });
            if process.is_some() {
                let n: usize = number(
                    commands
                        .next()
                        .and_then(|l| l.strip_prefix("; ORCA_OUTLINES "))
                        .ok_or(BAD)?,
                )?;
                if n == 0 || n > MAX_MOVES {
                    return Err(BAD.into());
                }
                outlines.push(n);
                r.outline_end = r.deposits + n;
            }
        } else if let Some(h) = line.strip_prefix("; ORCA_HEIGHT ") {
            if r.height.replace(number(h)?).is_some() {
                return Err(BAD.into());
            }
        } else if let Some(a) = line.strip_prefix("M204 S") {
            r.accel = number(a)?;
        } else if let Some(words) = line.strip_prefix("G1 ") {
            r.movement(words, &p, mode)?;
        } else if let Some(pwm) = line.strip_prefix("M106 S") {
            let v = number::<f64>(pwm)?;
            if !(0.0..=255.).contains(&v) || (!legacy && v > 204.) {
                return Err(BAD.into());
            }
            fans.push((r.layers.len(), v));
        } else if !legacy && matches!(line, "M1003 S1" | "M1003 S0") {
            recovery.push((line, r.layers.len(), r.times.len()));
        } else if line == format!("M73 L{}", r.layers.len())
            || line == format!("M991 S0 P{}", r.layers.len().saturating_sub(1))
        {
            notifications.push(line);
        } else if line.starts_with("; ") {
            continue;
        } else {
            return Err(format!("Comando A1 inatteso · {line}"));
        }
    }
    if r.layers.is_empty()
        || r.layers.iter().any(|l| l.thickness == 0.)
        || !r.retracted
        || r.height.is_some()
    {
        return Err(BAD.into());
    }
    if r.first_walls
        .is_some_and(|n| n == 0 || n != r.layers[0].wall_deposits())
    {
        return Err("Perimetri del primo strato incoerenti.".into());
    }
    if process.is_some() {
        if r.layers
            .iter()
            .zip(outlines)
            .any(|(l, n)| l.wall_deposits() != n)
        {
            return Err("Contorni A1 incoerenti.".into());
        }
        crate::job::non_planar::check_replay(&roof, &r.layers, head, r.deposits)?;
    } else {
        // Legacy profiles repeat the exact same XY footprint.
        for pair in r.layers.windows(2) {
            let deposits = |i: usize| pair[i].moves.iter().filter(|m| m.extrude);
            let mut previous = deposits(0);
            for b in deposits(1) {
                let a = previous.next().ok_or(BAD)?;
                if a.from != b.from
                    || a.to != b.to
                    || [b.from_z - a.from_z, b.to_z - a.to_z]
                        .iter()
                        .any(|d| !(0.079998..=0.280002).contains(d))
                    || ((b.from_z - a.from_z + b.to_z - a.to_z) * 0.5 - b.thickness).abs()
                        > 0.000002
                {
                    return Err("Progressione tra strati A1 incoerente.".into());
                }
            }
            if previous.next().is_some() {
                return Err(BAD.into());
            }
        }
    }
    let job = Job {
        planar: None,
        process,
        layers: r.layers,
        width: 0.4,
        non_planar: true,
        limits: vec![],
        correction: None,
        cad_layers: None,
        roof: vec![],
        head: Some(head),
    };
    let (bounds, top) = boundary(&job)?;
    if !legacy {
        let n = job.layers.len();
        let wanted: Vec<_> = (0..n)
            .flat_map(|i| [format!("M73 L{}", i + 1), format!("M991 S0 P{i}")])
            .collect();
        let expected = if n > 1 {
            vec![
                ("M1003 S1", 2, job.layers[0].moves.len()),
                ("M1003 S0", n, r.times.len().checked_sub(2).ok_or(BAD)?),
            ]
        } else {
            vec![]
        };
        if recovery != expected
            || notifications != wanted
            || services.len() != n
            || fans.first() != Some(&(1, 0.))
            || fans.last() != Some(&(n, 0.))
        {
            return Err("Sequenza firmware A1 incompleta.".into());
        }
        for (i, (pos, raw)) in services.iter().enumerate() {
            let peak = job.layers[i]
                .moves
                .iter()
                .filter(|m| m.extrude)
                .map(|m| m.to_z.max(m.from_z))
                .fold(0., f64::max);
            if pos[2] + 1e-6 < peak + p.hop || *raw != firmware::service(i, bounds, *pos) {
                return Err("Servizio condizionale A1 incoerente.".into());
            }
        }
    }
    let (start, end) = machine_blocks(bounds, top);
    let (header, block) = prefix.split_once("; CONFIG_BLOCK_START\n").ok_or(BAD)?;
    if !header.starts_with(&format!(
        "; HEADER_BLOCK_START\n; Orca Rust A1 experimental v{version} · NOT HARDWARE VALIDATED\n"
    )) || header
        .lines()
        .any(|line| !line.is_empty() && !line.starts_with(';'))
        || block
            != format!(
                "{}; CONFIG_BLOCK_END\n\n; EXECUTABLE_BLOCK_START\n{start}",
                super::profile::config(job.process.as_deref())
            )
        || suffix != format!("{end}M73 P100 R0\n; EXECUTABLE_BLOCK_END\n")
        || !prefix.contains(&format!("; total layer number: {}\n", job.layers.len()))
    {
        return Err("Sequenze macchina A1 o metadati incoerenti.".into());
    }
    let sim = Simulation::from_replay(job, super::START_POSITION, r.times, &Envelope::new(head));
    Ok((sim, r.deposits, r.filament))
}

impl Simulation {
    /// Read and simulate the deposited part of an Orca Rust A1 G-code or 3MF.
    pub fn replay_a1(data: &[u8]) -> Result<Self> {
        let code = package::extract(data)?;
        Ok(decode(&code)?.0)
    }
}
