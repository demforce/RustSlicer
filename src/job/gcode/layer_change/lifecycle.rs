//! Compile complete single-tool job hooks before exporting any simulation.
//! No movement, homing, mode switches, file operations or general macro calls.
use super::{Context, Expr, LayerChanges, Scope, Template, Token};
use crate::{
    job::{Job, Settings},
    mesh::Mesh,
    temperature::Temperature,
};
use std::{fmt::Write, sync::Arc};
mod camera;
mod klipper;
pub(in crate::job::gcode) use camera::Frame;
pub(super) use klipper::Bounds;

// Indices in KEYS and Scripts.
const FILE: usize = 0;
const START: usize = 1;
const FIRST: usize = 2;
const LAST: usize = 3;
const END: usize = 4;
const PHOTO: usize = 5;
const DETECT: usize = 6;
const BETWEEN: usize = 7;
const KEYS: [(&str, Scope); 8] = [
    ("file_start_gcode", Scope::File),
    ("machine_start_gcode", Scope::Start),
    ("filament_start_gcode", Scope::First),
    ("filament_end_gcode", Scope::Last),
    ("machine_end_gcode", Scope::Finish),
    ("time_lapse_gcode", Scope::Snapshot),
    ("wrapping_detection_gcode", Scope::Detection),
    ("printing_by_object_gcode", Scope::Between),
];
#[derive(Clone, Debug, Default)]
pub(super) struct Scripts([Option<Template>; 8]);

const LEGACY_LA: &str = "; Filament gcode LA 1.0";

// Older Prusa filament profiles emit both LA 1.5 and LA 1.0. Only
// explicitly labelled LA 1.0 lines use the legacy integer scale.
pub(super) fn legacy(line: &str, scope: Scope) -> bool {
    scope == Scope::First
        && line
            .strip_suffix(LEGACY_LA)
            .and_then(|s| s.trim_end().strip_prefix("M900 K"))
            .is_some_and(|k| {
                k.bytes().all(|b| b.is_ascii_digit()) && k.parse::<u8>().is_ok_and(|v| v <= 200)
            })
}

// A bare semicolon in these inline conditionals is an empty branch.
// Check every arm, including unselected ones, before lifting any command.
fn legacy_arms(mut body: &str, out: &mut String) -> Option<()> {
    loop {
        let (directive, tail) = body.strip_prefix('{')?.split_once('}')?;
        writeln!(out, "{{{directive}}}").ok()?;
        if directive == "endif" {
            return tail.is_empty().then_some(());
        }
        if !(directive.starts_with("if ") || directive.starts_with("elsif ") || directive == "else")
        {
            return None;
        }
        let (arm, _) = tail.split_once('{')?;
        if arm != ";" {
            let line = format!("{} {LEGACY_LA}", arm.trim());
            if !legacy(&line, Scope::First) {
                return None;
            }
            writeln!(out, "{line}").ok()?;
        }
        body = &tail[arm.len()..];
    }
}

// Many preset authors put a directive and a command on the same line.
// Split only control directives. Never split the body of a comment or a
// quoted operand into a fresh command.
fn lines(text: &str, scope: Scope) -> Option<String> {
    if text.len() > 16384 {
        return None;
    }
    let mut out = String::new();
    let input = if scope == Scope::File {
        text.replace("\\n", "\n")
    } else {
        text.to_string()
    };
    for line in input.lines() {
        let mut rest = line.trim();
        if scope == Scope::First
            && rest.starts_with("{if ")
            && let Some(body) = rest.strip_suffix(LEGACY_LA)
        {
            legacy_arms(body.trim_end(), &mut out)?;
            continue;
        }
        // Some filament profiles choose a pressure advance value inline.
        // Lift each numeric arm to a complete, independently checked command.
        if let Some(prefix) = ["M572 S", "M900 K"]
            .into_iter()
            .find(|p| rest.strip_prefix(p).is_some_and(|s| s.starts_with("{if ")))
        {
            rest = &rest[prefix.len()..];
            loop {
                let (directive, tail) = rest.strip_prefix('{')?.split_once('}')?;
                if directive == "endif" {
                    writeln!(out, "{{endif}}").ok()?;
                    rest = tail.trim();
                    if !rest.is_empty() && !rest.starts_with(';') {
                        return None;
                    }
                    break;
                }
                if !(directive.starts_with("if ")
                    || directive.starts_with("elsif ")
                    || directive == "else")
                {
                    return None;
                }
                let (number, _) = tail.split_once('{')?;
                if !(0.0..=2.0).contains(&number.trim().parse::<f64>().ok()?) {
                    return None;
                }
                writeln!(out, "{{{directive}}}\n{prefix}{}", number.trim()).ok()?;
                rest = &tail[number.len()..];
            }
        }
        while !rest.is_empty() {
            // Optional tool arguments belong to this same macro call.
            if klipper::recognized(rest.split(';').next()?.trim(), scope) || rest.starts_with(';') {
                writeln!(out, "{rest}").ok()?;
                break;
            }
            if let Some(after) = rest.strip_prefix('{') {
                let (expr, tail) = after.split_once('}')?;
                let expr = expr.trim();
                if matches!(expr, "else" | "endif") {
                    writeln!(out, "{{{expr}}}").ok()?;
                } else if let Some(word) = ["if", "elsif"].into_iter().find(|word| {
                    expr.strip_prefix(word)
                        .is_some_and(|s| s.starts_with([' ', '\t', '(']))
                }) {
                    writeln!(out, "{{{word} {}}}", expr[word.len()..].trim()).ok()?;
                } else {
                    return None;
                }
                rest = tail.trim_start();
            } else {
                let cmd = rest.split(';').next()?;
                let cut = ["{else}", "{elsif ", "{elsif(", "{endif}"]
                    .iter()
                    .filter_map(|s| cmd.find(s))
                    .min()
                    .unwrap_or(rest.len());
                writeln!(out, "{}", &rest[..cut]).ok()?;
                rest = rest[cut..].trim_start();
            }
        }
    }
    Some(out)
}

impl LayerChanges {
    pub(crate) fn needs_mesh(&self) -> bool {
        self.before.footprint
            || self.after.footprint
            || self.job.as_ref().is_some_and(|job| {
                job.0.iter().flatten().any(|hook| {
                    hook.footprint || hook.tokens.iter().any(|t| matches!(t, Token::Bounds(..)))
                })
            })
    }

    pub fn is_job_key(key: &str) -> bool {
        KEYS.iter().any(|(name, _)| *name == key)
    }
    pub(super) fn set_job(&mut self, key: &str, text: &str) -> bool {
        let Some(index) = KEYS.iter().position(|(name, _)| *name == key) else {
            return false;
        };
        let scope = KEYS[index].1;
        let Some(template) = lines(text, scope).and_then(|s| Template::parse(&s, scope)) else {
            return false;
        };
        if template.tokens.is_empty() && index != END {
            if let Some(scripts) = &mut self.job {
                Arc::make_mut(scripts).0[index] = None;
            }
            return true;
        }
        Arc::make_mut(self.job.get_or_insert_with(Default::default)).0[index] = Some(template);
        true
    }
}

// Return the number of bytes consumed by a typed command. Any suffix
// passed to the generic interpolator is a message or a comment.
pub(super) fn command(cmd: &str, scope: Scope, tokens: &mut Vec<Token>) -> Option<usize> {
    if cmd.is_empty() || cmd.starts_with("M117 ") || cmd.starts_with("M118 ") {
        return Some(0);
    }
    if scope == Scope::Start
        && cmd
            == "G9111 bedTemp=[first_layer_bed_temperature] extruderTemp=[first_layer_temperature[initial_tool]]"
    {
        tokens.extend([
            Token::Text("G9111 bedTemp=".into()),
            Token::Heater(Expr::parse("first_layer_bed_temperature", scope)?, 300),
            Token::Text(" extruderTemp=".into()),
            Token::Heater(
                Expr::parse("first_layer_temperature[initial_tool]", scope)?,
                Temperature::MAX,
            ),
        ]);
        return Some(cmd.len());
    }
    if scope == Scope::First {
        if let Some(time) = cmd.strip_prefix("SET_PRESSURE_ADVANCE EXTRUDER=extruder SMOOTH_TIME=")
        {
            return (time.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                && (0.0..=1.0).contains(&time.parse::<f64>().ok()?))
            .then_some(0);
        }
        if matches!(
            cmd,
            "M573 R"
                | "MAX_FAN LINK_AUX=0"
                | "MAX_FAN LINK_AUX=1"
                | "M1002 gcode_claim_action : 29"
        ) {
            return Some(0);
        }
    }
    if scope == Scope::Finish
        && matches!(cmd, "M84" | "M0" | "G92 E0" | "MMU_END" | "_SP_PRINT_END")
    {
        return Some(0);
    }
    if scope == Scope::Start && cmd == "M117" {
        return Some(0);
    }
    if klipper::recognized(cmd, scope) {
        klipper::compile(cmd, scope, tokens)?;
        return Some(cmd.len());
    }
    if matches!(scope, Scope::Start | Scope::First)
        && matches!(
            cmd,
            "T0" | "T[initial_extruder]"
                | "T{initial_extruder}"
                | "T[initial_tool]"
                | "T{initial_tool}"
        )
    {
        return Some(0);
    }
    if scope == Scope::Between && cmd == "G92 E0" {
        return Some(0);
    }
    if scope == Scope::File {
        return None;
    }
    if matches!(
        cmd,
        "M400"
            | "M107"
            | "M106"
            | "SET_FAN_SPEED FAN=filter_fan SPEED=0"
            | "SET_FAN_SPEED FAN=filter_fan SPEED=1"
            | "M145 P0"
            | "M145 P1"
            | "M142 P1 R35 S40"
            | "M142 P1 R35 S40 U0.3 V0.5"
            | "M142 P6 R30 S40 U0.3 V0.8"
    ) || (scope == Scope::Snapshot
        && matches!(cmd, "TIMELAPSE_TAKE_FRAME" | "M240" | "M971 S11 C11 O0"))
    {
        return Some(0);
    }
    let parameter = |text: &str| {
        let source = if let Some(inner) = text.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            inner
        } else if let Some(inner) = text.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if !inner
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
            {
                return None;
            }
            inner
        } else if text.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            text
        } else {
            return None;
        };
        Expr::parse(source, scope)
    };
    for prefix in [
        "M572 S",
        "M572 D0 S",
        "M900 K",
        "SET_PRESSURE_ADVANCE ADVANCE=",
    ] {
        if let Some(value) = cmd.strip_prefix(prefix) {
            tokens.push(Token::Text(prefix.into()));
            tokens.push(Token::Advance(parameter(value)?));
            return Some(cmd.len());
        }
    }
    let (prefix, value) = cmd.split_once(" S")?;
    let token = match prefix {
        "M106" | "M106 P0" | "M106 P1" | "M106 P2" | "M106 P3" | "M106 P10" => {
            Token::Fan(parameter(value)?)
        }
        "M104" | "M109" | "M104 T0" | "M109 T0" | "M141" | "M191" | "G10" => {
            Token::Heater(parameter(value)?, Temperature::MAX)
        }
        // With one filament the missing second bed target falls back to the first.
        "M140"
            if scope == Scope::Before
                && value == "{max(bed_temperature[0], bed_temperature[1])}" =>
        {
            Token::Heater(Expr::parse("bed_temperature", scope)?, 300)
        }
        "M140 T0" | "M140 T1" | "M140 T2" | "M140 T3"
            if matches!(scope, Scope::Before | Scope::Layer) =>
        {
            Token::Heater(parameter(value)?, 300)
        }
        "M142" | "M140" | "M190" => Token::Heater(parameter(value)?, 300),
        _ => return None,
    };
    tokens.push(Token::Text(format!("{prefix} S")));
    tokens.push(token);
    Some(cmd.len())
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Report {
    Seconds,
    Day,
    Hour,
    Minute,
    Second,
    Length,
    Weight,
    Cost,
    Time,
}
impl Report {
    pub(super) fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "print_time_total_sec" => Self::Seconds,
            "print_time_day" => Self::Day,
            "print_time_hour" => Self::Hour,
            "print_time_minute" => Self::Minute,
            "print_time_sec" => Self::Second,
            "used_filament_length" | "used_filament" => Self::Length,
            "total_weight" => Self::Weight,
            "total_cost" => Self::Cost,
            "print_time" | "normal_print_time" => Self::Time,
            _ => return None,
        })
    }
    pub(super) fn write(self, out: &mut String, job: &Job) {
        let seconds = || job.estimate().seconds as u64;
        match self {
            Self::Seconds => write!(out, "{:.2}", job.estimate().seconds),
            Self::Day => write!(out, "{}", seconds() / 86400),
            Self::Hour => write!(out, "{}", seconds() / 3600 % 24),
            Self::Minute => write!(out, "{}", seconds() / 60 % 60),
            Self::Second => write!(out, "{}", seconds() % 60),
            Self::Length => write!(out, "{:.2}", job.usage().length / 1000.),
            Self::Weight => write!(out, "{:.2}", job.usage().mass_g),
            Self::Cost => write!(out, "{:.2}", job.estimate().total_cost),
            Self::Time => write!(out, "{}", job.estimate().short_time()),
        }
        .unwrap()
    }
}

#[derive(Debug, Default)]
pub(crate) struct Program {
    pub(crate) between: String,
    pub(crate) file: String,
    pub(crate) machine: String,
    pub(crate) filament: String,
    pub(crate) end_filament: String,
    pub(crate) end_machine: Option<String>,
    pub(crate) layers: Vec<Events>,
}

#[derive(Debug, Default)]
pub(crate) struct Events {
    pub(crate) early: String,
    pub(crate) before_paths: String,
    pub(crate) photo: Option<(usize, String)>,
}

impl Scripts {
    fn render(&self, slot: usize, ctx: &Context, budget: &mut usize) -> Result<String, String> {
        let mut out = String::new();
        if let Some(template) = &self.0[slot] {
            template
                .write(&mut out, ctx)
                .map_err(|why| format!("{}, strato {}: {why}", KEYS[slot].0, ctx.index))?;
            if ctx.motion.dynamics.flavor != crate::dynamics::Flavor::RepRapFirmware
                && out.lines().any(|line| line.starts_with("G10 S"))
            {
                return Err(format!("{}: G10 S richiede RepRapFirmware.", KEYS[slot].0));
            }
            if out.len() > 16_384 {
                return Err(format!("{}: espansione oltre 16 KiB", KEYS[slot].0));
            }
            *budget = budget
                .checked_sub(out.len())
                .ok_or("Gli script di avvio, fine e acquisizione superano 16 MiB.")?;
        }
        Ok(out)
    }
}

impl Job {
    pub(in crate::job) fn prepare_program(
        &mut self,
        mesh: &Mesh,
        s: Settings,
    ) -> Result<(), String> {
        let Some(scripts) = self.motion.layer_changes.job.clone() else {
            return Ok(());
        };
        let frame = Frame::new(self, mesh, s);
        let mut budget = 16 * 1024 * 1024;
        let initial = Context {
            index: -1,
            z: 0.,
            frame: Some(&frame),
            ..self.change_context(0)
        };
        let last = Context {
            frame: Some(&frame),
            ..self.change_context(self.layers.len() - 1)
        };
        let mut program = Program {
            between: if self.object_index > 0 {
                scripts.render(BETWEEN, &initial, &mut budget)?
            } else {
                String::new()
            },
            machine: scripts.render(START, &initial, &mut budget)?,
            filament: scripts.render(FIRST, &initial, &mut budget)?,
            end_filament: scripts.render(LAST, &last, &mut budget)?,
            end_machine: scripts.0[END]
                .as_ref()
                .map(|_| scripts.render(END, &last, &mut budget))
                .transpose()?,
            ..Default::default()
        };
        if scripts.0[PHOTO..=DETECT]
            .iter()
            .flatten()
            .any(|t| !t.tokens.is_empty())
        {
            for i in 0..self.physical_layers {
                let ctx = Context {
                    frame: Some(&frame),
                    ..self.change_context(i)
                };
                program.layers.push(scripts.events(&ctx, &mut budget)?);
            }
        }
        self.program = program;
        // File statistics must see final commands. The header itself never
        // participates in motion planning or in the line-indexed M73 pass.
        let ctx = Context {
            frame: Some(&frame),
            index: -1,
            z: 0.,
            ..self.change_context(0)
        };
        self.program.file = scripts.render(FILE, &ctx, &mut budget)?;
        Ok(())
    }
}
