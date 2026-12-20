//! Compile complete single-tool job hooks before exporting any simulation.
//! Machine start and end hooks allow bounded moves, including purge arcs and helical parking.
use super::{Context, Expr, LayerChanges, Scope, Template, Token};
use crate::{
    job::{Job, Settings},
    mesh::Mesh,
    temperature::Temperature,
};
use std::{fmt::Write, sync::Arc};
mod camera;
mod filament;
pub(super) mod first_purge;
mod klipper;
pub(super) mod linear;
mod parking;
mod priming;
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

// Resolve only complete, matching guard/heater pairs. A single logical
// filament uses slot zero, even when its physical nozzle is remapped.
// Validate inactive slots as strictly as the active one.
fn guarded_heaters(text: &str, scope: Scope) -> Option<String> {
    let mut out = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some(slot) = line
            .strip_prefix("{if is_extruder_used[")
            .and_then(|s| s.strip_suffix("]}"))
        else {
            writeln!(out, "{line}").ok()?;
            continue;
        };
        let mut next = lines.clone();
        let cmd = next.next()?.trim();
        let Some((op @ ("M104" | "M109"), args)) = cmd.split_once(' ') else {
            writeln!(out, "{line}").ok()?;
            continue;
        };
        if next.next() != Some("{endif}") || !args.starts_with('T') {
            writeln!(out, "{line}").ok()?;
            continue;
        }
        if let Ok(id) = slot.parse::<u8>() {
            if id >= 64 || slot != id.to_string() {
                return None;
            }
            let valid = match (scope, op) {
                (Scope::Start, "M104" | "M109") => {
                    args == format!("T{id} S{{nozzle_temperature_initial_layer[{id}]}}")
                }
                (Scope::Finish, "M104") => args == format!("T{id} S0"),
                _ => false,
            };
            if !valid {
                return None;
            }
            if id == 0 {
                writeln!(out, "{cmd}").ok()?;
            }
        } else if scope == Scope::Finish && op == "M104" && slot.starts_with("(initial_extruder %")
        {
            // Snapmaker's adjacent even/odd pair, with initial_extruder=0.
            let id = (0..=1).find(|i| slot == format!("(initial_extruder % 2 == 0 ? min(initial_extruder + {i}, 63) : max(initial_extruder - (1-{i}), 0))"))?;
            if args != format!("T{{{slot}}} S0") {
                return None;
            }
            if id == 0 {
                writeln!(out, "M104 T0 S0").ok()?;
            }
        } else {
            writeln!(out, "{line}").ok()?;
            continue;
        }
        lines = next;
    }
    Some(out)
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
    let mut input = input.lines();
    while let Some(line) = input.next() {
        let mut rest = line.trim();
        if scope == Scope::First
            && rest == "{if(initial_extruder != current_extruder || layer_z > first_layer_height)}"
            && input.clone().next()?.trim() == "{if (layer_z +0.4  < printable_height) }"
        {
            parking::later_filament(&mut input)?;
            continue;
        }
        if scope == Scope::Start
            && let Some(test) = rest.strip_prefix("M221 S{if ")
        {
            let condition = test.strip_suffix("}100{else}95{endif}")?;
            if condition.contains(['{', '}', ';']) {
                return None;
            }
            writeln!(
                out,
                "{{if {condition}}}\nM221 S100\n{{else}}\nM221 S95\n{{endif}}"
            )
            .ok()?;
            continue;
        }
        if scope == Scope::Finish && parking::expand(rest, &mut out)? {
            continue;
        }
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
                if scope == Scope::Start
                    && matches!(cmd.split_ascii_whitespace().next(), Some("G0" | "G1"))
                    && cmd.contains("{if ")
                {
                    writeln!(out, "{rest}").ok()?;
                    break;
                }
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
    if matches!(scope, Scope::Start | Scope::Finish) && out.contains("{if is_extruder_used[") {
        out = guarded_heaters(&out, scope)?;
    }
    if scope == Scope::Start {
        priming::sequence(&out)?;
    } else if scope == Scope::Finish {
        parking::sequence(&out)?;
    }
    if matches!(scope, Scope::First | Scope::Last) {
        filament::sequence(&out, scope)?;
    }
    if scope == Scope::Snapshot && out.lines().any(|line| line.starts_with("M5001 ")) {
        camera::capture(&out)?;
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
    if matches!(scope, Scope::First | Scope::Last) {
        // Creality's quoted space is literal output, not a quoted command.
        if cmd == "\" \"" || matches!(cmd, "G4 P400" | "T1") {
            return Some(0);
        }
        if cmd.starts_with("G1 ") {
            let movement = match cmd {
                "G1 X[first_layer_print_min_0] Y[first_layer_print_min_1]" => {
                    "G1 X{first_layer_print_min[0]} Y{first_layer_print_min[1]}"
                }
                _ => cmd,
            };
            linear::compile(movement, scope, tokens)?;
            return Some(cmd.len());
        }
    }
    if scope == Scope::Snapshot && cmd.starts_with("M5001 ") {
        // The entire guarded sequence has already matched camera::capture.
        return Some(0);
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
        && matches!(
            cmd,
            "G1 E-{retraction_length[0]} F{retraction_speed[0]*60}"
                | "G1 E-{retraction_length[0]} F{retraction_speed[0]*60} S0"
        )
    {
        // Keep the literal minus sign even when the profile disables retraction.
        tokens.extend([
            Token::Text("G1 E-".into()),
            Token::Axis('E', Expr::parse("retraction_length[0]", scope)?, true),
            Token::Text(" F".into()),
            Token::Axis('F', Expr::parse("retraction_speed[0]*60", scope)?, false),
        ]);
        if cmd.ends_with(" S0") {
            tokens.push(Token::Text(" S0".into()));
        }
        return Some(cmd.len());
    }
    if scope == Scope::Finish && cmd == "G1" {
        // Only the complete Vyper park may omit all movement words.
        return Some(0);
    }
    if scope == Scope::Start && cmd == priming::HEIGHT {
        tokens.extend([
            Token::Text("G0 Z".into()),
            Token::Axis('Z', Expr::parse("initial_layer_print_height", scope)?, true),
            Token::Text(" F600".into()),
        ]);
        return Some(cmd.len());
    }
    if scope == Scope::Start && cmd == "M104 S{nozzle_temperature[0]} T1" {
        tokens.extend([
            Token::Text("M104 S".into()),
            Token::Heater(
                Expr::parse("nozzle_temperature[0]", scope)?,
                Temperature::MAX,
            ),
            Token::Text(" T1".into()),
        ]);
        return Some(cmd.len());
    }
    // A Goofoo startup travel uses U+00A0 between words. Validate its
    // literal axes as usual but keep the original separators in the file.
    if scope == Scope::Start && cmd.starts_with("G1\u{a0}") {
        if cmd.contains(['{', '[']) {
            return None;
        }
        linear::compile(&cmd.replace('\u{a0}', " "), scope, &mut Vec::new())?;
        return Some(0);
    }
    if scope == Scope::Finish && parking::fixed(cmd) {
        return Some(0);
    }
    if scope == Scope::Start
        && (priming::descent(cmd)
            || priming::wipe(cmd)
            || linear::feed_only(cmd)
            || linear::negative_origin(cmd)
            || cmd == "G4 S0")
    {
        return Some(0);
    }
    if matches!(scope, Scope::Start | Scope::Finish)
        && matches!(cmd.split_ascii_whitespace().next(), Some("G0" | "G1"))
    {
        linear::compile(cmd, scope, tokens)?;
        return Some(cmd.len());
    }
    if scope == Scope::Start && matches!(cmd.split_ascii_whitespace().next(), Some("G2" | "G3")) {
        linear::purge_arc(cmd)?;
        return Some(0);
    }
    if scope == Scope::Finish && matches!(cmd.split_ascii_whitespace().next(), Some("G2" | "G3")) {
        linear::helix(cmd, tokens)?;
        return Some(cmd.len());
    }

    if scope == Scope::Start
        && cmd
            == r#"M98 P"start_print.g" A[first_layer_bed_temperature] B"[filament_type]" C[first_layer_temperature] D[nozzle_diameter] E{first_layer_print_min[0]} F{first_layer_print_max[0]} H{first_layer_print_min[1]} J{first_layer_print_max[1]}"#
    {
        // Only a fixed filename is allowed. The material must be a
        // single keyword even though the macro surrounds it with quotes.
        tokens.extend([
            Token::Text("M98 P\"start_print.g\" A".into()),
            Token::Heater(Expr::parse("first_layer_bed_temperature", scope)?, 300),
            Token::Text(" B\"".into()),
            Token::Keyword(Expr::parse("filament_type", scope)?),
            Token::Text("\" C".into()),
            Token::Heater(
                Expr::parse("first_layer_temperature", scope)?,
                Temperature::MAX,
            ),
            Token::Text(" D".into()),
            Token::Eval(Expr::parse("nozzle_diameter", scope)?),
            Token::Text(" E".into()),
            Token::Bounds(Bounds::FirstMin, 0),
            Token::Text(" F".into()),
            Token::Bounds(Bounds::FirstMax, 0),
            Token::Text(" H".into()),
            Token::Bounds(Bounds::FirstMin, 1),
            Token::Text(" J".into()),
            Token::Bounds(Bounds::FirstMax, 1),
        ]);
        return Some(cmd.len());
    }
    if scope == Scope::Start && priming::fixed(cmd) {
        return Some(0);
    }
    if scope == Scope::Finish
        && matches!(
            cmd,
            "M84"
                | "M84 X Y E"
                | "M18"
                | "M77"
                | "P0 S1"
                | "M106 P6 S0"
                | "G92 E1"
                | "G28 X0 Y0"
                | "M221 T0 S100"
                | "M1002"
                | "M211 S1"
                | "M355 S0"
                | "M0"
                | "G92 E0"
                | "G92 E0.0"
                | "G90"
                | "G91"
                | "M83"
                | "G28"
                | "G28 X Y"
                | "G28 X"
                | "G28 Y"
                | "TURN_OFF_HEATERS"
                | "G180 S9"
                | "M749"
                | "M204 S5000"
                | "M203 Z18000"
                | "M204 P3000.00 R3000.00 T3000.00"
                | "G4"
                | "M300"
                | "M220 S100"
                | "M221 S100"
                | "M107 T0"
                | "M106 S0 P2"
                | "M106 S0 P3"
                | "M106 P101 S0"
                | "M104 S0 T0"
                | "M104 S0 T1"
                | "M104 S0 T2"
                | "M806 S0"
                | "M572 S0"
                | "M900 K0"
                | "M593 X T2 F0"
                | "M593 Y T2 F0"
                | "SET_VELOCITY_LIMIT ACCEL=2000 ACCEL_TO_DECEL=1000"
                | "MMU_END"
                | "_SP_PRINT_END"
                | "print_end"
        )
    {
        return Some(0);
    }
    // The rendered branch is checked against the selected extrusion mode below.
    if scope == Scope::Start
        && matches!(
            cmd,
            "T[initial_no_support_extruder]"
                | "M117"
                | "G90"
                | "G92 E0"
                | "M83"
                | "M82"
                | "CANCEL_POWEROFF"
        )
    {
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
        if scope == Scope::Start
            && text == "[bed_temperature_initial_layer[initial_no_support_extruder]]"
        {
            return Expr::parse("bed_temperature_initial_layer", scope);
        }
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
    if scope == Scope::Start && cmd == "M900 K[pressure_advance] T0" {
        tokens.extend([
            Token::Text("M900 K".into()),
            Token::Advance(Expr::parse("pressure_advance", scope)?),
            Token::Text(" T0".into()),
        ]);
        return Some(cmd.len());
    }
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
    if scope == Scope::Start && matches!(prefix, "M104 T{initial_tool}" | "M109 T{initial_tool}") {
        tokens.push(Token::Text(format!("{} T0 S", &prefix[..4])));
        tokens.push(Token::Heater(parameter(value)?, Temperature::MAX));
        return Some(cmd.len());
    }
    if scope == Scope::Start
        && (matches!(prefix, "M104" | "M109") || cmd == "M140 S[bed_temperature_initial_layer] T0")
        && let Some((degrees, "0" | "[initial_extruder]")) = value.split_once(" T")
    {
        tokens.extend([
            Token::Text(format!("{prefix} S")),
            Token::Heater(
                parameter(degrees)?,
                if prefix == "M140" {
                    300
                } else {
                    Temperature::MAX
                },
            ),
            Token::Text(" T0".into()),
        ]);
        return Some(cmd.len());
    }
    // Some multi-heater presets specify literal preheat targets for
    // each heater. These targets do not select a tool or change paths.
    if scope == Scope::First
        && matches!(prefix, "M104" | "M109")
        && let Some((degrees, tool)) = value.split_once(" T")
    {
        if !matches!(tool, "0" | "1" | "2") || !degrees.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        tokens.extend([
            Token::Text(format!("{prefix} S")),
            Token::Heater(parameter(degrees)?, Temperature::MAX),
            Token::Text(format!(" T{tool}")),
        ]);
        return Some(cmd.len());
    }
    let token = match prefix {
        // Raise3D Pro3 right-head hooks name heater T1 explicitly.
        // Orca falls back to slot zero when only one filament is loaded.
        // Keep T1 in the command, without selecting a second print tool.
        "M109 T1" if scope == Scope::Before => {
            let source = match value {
                "{nozzle_temperature_initial_layer[1]}" => "nozzle_temperature_initial_layer",
                "{nozzle_temperature[1]}" => "nozzle_temperature",
                _ => return None,
            };
            Token::Heater(Expr::parse(source, scope)?, Temperature::MAX)
        }
        "M106" | "M106 P0" | "M106 P1" | "M106 P2" | "M106 P3" | "M106 P10" => {
            Token::Fan(parameter(value)?)
        }
        "M104" | "M109" | "M104 T0" | "M109 T0" | "M141" | "M191" | "G10" => {
            Token::Heater(parameter(value)?, Temperature::MAX)
        }
        // With one filament the missing second bed target falls back to the first.
        "M140"
            if scope == Scope::Before
                && matches!(
                    value,
                    "{max(bed_temperature[0], bed_temperature[1])}" | "{bed_temperature[1]}"
                ) =>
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
    pub(crate) priming: bool,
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
            if slot == END {
                // Extruder::retract emits G92 E0 after the terminal wipe in
                // absolute mode. The intervening filament hook cannot move E.
                parking::check(
                    &out,
                    ctx.motion.gcode.relative,
                    ctx.motion.retraction.enabled(),
                )?;
            }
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
        let machine = scripts.render(START, &initial, &mut budget)?;
        let mut program = Program {
            between: if self.object_index > 0 {
                scripts.render(BETWEEN, &initial, &mut budget)?
            } else {
                String::new()
            },
            priming: priming::check(&machine, self.motion.gcode.relative)?,
            machine,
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
