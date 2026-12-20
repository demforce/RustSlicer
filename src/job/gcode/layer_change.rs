//! Bounded interpolation for the offline simulator. Accept only complete
//! templates in the supported language. No general expression evaluation,
//! unrestricted motion commands or arbitrary macro calls.
mod change;
pub(super) use change::ChangeTemplate;
mod expr;
pub(super) mod lifecycle;
mod roles;
use crate::dynamics::LayerLoad;
use expr::Expr;
use std::{fmt::Write, sync::Arc};

#[derive(Debug, Clone, Default)]
pub struct LayerChanges {
    // The path planner disables implicit retractions. Orca's script
    // parameter still defaults to 0.8 unless explicitly set, even to zero.
    pub(crate) has_retraction_length: bool,
    before: Template,
    after: Template,
    pause: Template,
    custom: Template,
    pauses: Arc<[usize]>,
    custom_layers: Arc<[usize]>,
    roles: Option<Arc<[Template; 3]>>,
    job: Option<Arc<lifecycle::Scripts>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Change,
    Before,
    Layer,
    Role,
    Event,
    File,
    Start,
    First,
    Last,
    Finish,
    Snapshot,
    Detection,
    Between,
}
impl Scope {
    fn lifecycle(self) -> bool {
        matches!(
            self,
            Self::File
                | Self::Start
                | Self::First
                | Self::Last
                | Self::Finish
                | Self::Snapshot
                | Self::Detection
                | Self::Between
        )
    }
    fn setup(self) -> bool {
        matches!(self, Self::File | Self::Start)
    }
}

#[derive(Debug, Clone, Default)]
struct Template {
    tokens: Arc<[Token]>,
    reset: bool,
    footprint: bool,
}

#[derive(Debug, Clone)]
enum Token {
    Text(String),
    If(Expr),
    ElseIf(Expr),
    Else,
    End,
    Eval(Expr),
    Fan(Expr),
    Heater(Expr, u16),
    Axis(char, Expr, bool),
    LegacyWidth,
    Report(lifecycle::Report),
    Bounds(lifecycle::Bounds, usize),
    Advance(Expr),
    Keyword(Expr),
    Flag(Expr),
    Index,
    Number,
    Count,
    Z,
    Accumulated,
    Volume,
    Table(Table),
    Previous,
    Limit,
    RoundedLimit,
}

#[derive(Debug, Clone)]
struct Table {
    by_mass: bool,
    rows: Box<[[f64; 2]]>,
}

impl Table {
    fn parse(name: &str) -> Option<Self> {
        let body = name.strip_prefix("interpolate_table(")?.strip_suffix(')')?;
        let (axis, mut pairs) = body.split_once(',')?;
        let by_mass = match axis.trim() {
            "extruded_weight_total" => true,
            "layer_z" => false,
            _ => return None,
        };
        let mut rows = Vec::new();
        loop {
            let (pair, next) = pairs.trim().strip_prefix('(')?.split_once(')')?;
            let (x, y) = pair.split_once(',')?;
            let point = [x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?];
            if point
                .iter()
                .any(|v| !(0.0..=f64::from(i32::MAX)).contains(v))
            {
                return None;
            }
            rows.push(point);
            if next.trim().is_empty() {
                break;
            }
            pairs = next.trim().strip_prefix(',')?;
        }
        if rows.len() < 2 || rows.windows(2).any(|p| p[0][0] > p[1][0]) {
            return None;
        }
        Some(Self {
            by_mass,
            rows: rows.into(),
        })
    }

    fn interpolate(&self, z: f64, mass: f64) -> Option<f64> {
        let x = if self.by_mass { mass } else { z };
        let first = self.rows[0];
        let last = self.rows[self.rows.len() - 1];
        if x < first[0] {
            return (x > first[0] - 1e-4).then_some(first[1]);
        }
        if x > last[0] {
            return (x < last[0] + 1e-4).then_some(last[1]);
        }
        let i = self.rows.partition_point(|p| p[0] < x);
        let [b, high] = self.rows[i];
        if x == b {
            return Some(high);
        }
        let [a, low] = self.rows[i - 1];
        Some(if b - a < 1e-4 {
            (low + high) * 0.5
        } else {
            low + (high - low) * ((x - a) / (b - a))
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Context<'a> {
    pub role: &'static str,
    pub previous_role: &'static str,
    pub motion: &'a crate::profile::Motion,
    pub nozzle: f64,
    pub index: i32,
    pub job: &'a crate::job::Job,
    pub frame: Option<&'a lifecycle::Frame>,
    pub inline: bool,
    pub layers: usize,
    pub z: f64,
    pub load: Option<LayerLoad>,
}

impl LayerChanges {
    /// Orca Print::validate recognises standalone zero resets, including
    /// G92E.0 and G92 E0. Returns whether both letters are uppercase.
    pub(crate) fn reset_case(line: &str) -> Option<bool> {
        let cmd = line.split(';').next()?.trim_matches([' ', '\t']);
        let axis = cmd
            .strip_prefix(['G', 'g'])?
            .strip_prefix("92")?
            .trim_start_matches([' ', '\t']);
        let number = axis.strip_prefix(['E', 'e'])?;
        let fraction = if let Some(tail) = number.strip_prefix('0') {
            if tail.is_empty() {
                ""
            } else {
                tail.strip_prefix('.')?
            }
        } else {
            number.strip_prefix('.').filter(|s| !s.is_empty())?
        };
        fraction
            .bytes()
            .all(|b| b == b'0')
            .then(|| cmd.starts_with('G') && axis.starts_with('E'))
    }

    pub(crate) fn schedule(&mut self, key: &str, v: &serde_json::Value) -> Result<(), String> {
        let invalid =
            || format!("{key}: usa al massimo 512 numeri di strato distinti, a partire da 1.");
        let parse = |s: &str| {
            s.trim()
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=1_000_000).contains(n))
                .ok_or_else(invalid)
        };
        let mut layers = match v {
            serde_json::Value::String(s) if s.trim().is_empty() => vec![],
            serde_json::Value::String(s) => s
                .split(',')
                .take(513)
                .map(parse)
                .collect::<Result<Vec<_>, _>>()?,
            serde_json::Value::Array(a) => a
                .iter()
                .take(513)
                .map(|n| parse(n.as_str().unwrap_or(&n.to_string())))
                .collect::<Result<Vec<_>, _>>()?,
            _ => vec![parse(&v.to_string())?],
        };
        layers.sort_unstable();
        if layers.len() > 512 || layers.windows(2).any(|p| p[0] == p[1]) {
            return Err(invalid());
        }
        if key == "pause_layers" {
            self.pauses = layers.into()
        } else {
            self.custom_layers = layers.into()
        }
        Ok(())
    }
    pub(super) fn validate_events(&self, total: usize) -> Result<(), String> {
        for (layers, script, key) in [
            (&self.pauses, &self.pause, "machine_pause_gcode"),
            (&self.custom_layers, &self.custom, "template_custom_gcode"),
        ] {
            if let Some(last) = layers.last() {
                if *last > total {
                    return Err(format!("{key}: strato {last} oltre il totale di {total}."));
                }
                if script.tokens.is_empty() {
                    return Err(format!("{key}: manca uno script supportato."));
                }
            }
        }
        Ok(())
    }
    fn events(&self, out: &mut String, info: &Context) -> Result<(), String> {
        for (layers, script, tag) in [
            (&self.pauses, &self.pause, ";PAUSE_PRINT"),
            (&self.custom_layers, &self.custom, ";CUSTOM_GCODE"),
        ] {
            if layers.binary_search(&((info.index + 1) as usize)).is_ok() {
                writeln!(out, "{tag}").unwrap();
                script
                    .write(out, info)
                    .map_err(|why| format!("{tag}, strato {}: {why}", info.index + 1))?;
            }
        }
        Ok(())
    }

    pub(crate) fn set(&mut self, key: &str, text: &str) -> bool {
        let (slot, scope) = match key {
            "machine_pause_gcode" => (&mut self.pause, Scope::Event),
            "template_custom_gcode" => (&mut self.custom, Scope::Event),
            "before_layer_change_gcode" => (&mut self.before, Scope::Before),
            "layer_change_gcode" => (&mut self.after, Scope::Layer),
            _ if Self::is_job_key(key) => return self.set_job(key, text),
            _ => return self.set_role(key, text),
        };
        let Some(template) = Template::parse(text, scope) else {
            return false;
        };
        *slot = template;
        true
    }

    pub(crate) fn resets_e(&self) -> bool {
        self.before.reset || self.after.reset
    }

    pub(super) fn needs_load(&self) -> bool {
        self.before
            .tokens
            .iter()
            .chain(self.after.tokens.iter())
            .chain(self.pause.tokens.iter())
            .chain(self.custom.tokens.iter())
            .any(|t| {
                matches!(
                    t,
                    Token::Accumulated
                        | Token::Volume
                        | Token::Table(_)
                        | Token::Previous
                        | Token::Limit
                        | Token::RoundedLimit
                )
            })
    }

    pub(crate) fn needs_check(&self) -> bool {
        !self.pauses.is_empty()
            || !self.custom_layers.is_empty()
            || self
                .before
                .tokens
                .iter()
                .chain(self.after.tokens.iter())
                .any(|t| {
                    matches!(
                        t,
                        Token::If(_)
                            | Token::Eval(_)
                            | Token::Fan(_)
                            | Token::Heater(..)
                            | Token::Table(_)
                    )
                })
    }

    pub(super) fn check(&self, out: &mut String, info: &Context) -> Result<(), String> {
        for (name, template) in [
            ("before_layer_change_gcode", &self.before),
            ("layer_change_gcode", &self.after),
        ] {
            out.clear();
            template
                .write(out, info)
                .map_err(|why| format!("{name}, strato {}: {why}", info.index + 1))?;
        }
        out.clear();
        self.events(out, info)
    }

    pub(super) fn before(&self, out: &mut String, info: &Context) {
        self.before
            .write(out, info)
            .expect("preflighted layer change");
    }

    pub(super) fn after(&self, out: &mut String, info: &Context) {
        self.after
            .write(out, info)
            .expect("preflighted layer change");
        self.events(out, info).expect("preflighted events");
    }
}

const MAX_DEPTH: usize = 16;

// These notifications have a closed grammar. The normal interpolator
// renders the layer index, total, mass and Z after this check.
fn layer_index(s: &str) -> bool {
    matches!(
        s,
        "[layer_num]" | "{layer_num}" | "{layer_num+1}" | "{layer_num + 1}"
    )
}

fn layer_notification(command: &str) -> bool {
    if let Some(args) = command.strip_prefix("SET_PRINT_STATS_INFO ") {
        let current = |s: &str| s.strip_prefix("CURRENT_LAYER=").is_some_and(layer_index);
        return [
            "TOTAL_LAYER={total_layer_count}",
            "TOTAL_LAYER=[total_layer_count]",
        ]
        .into_iter()
        .any(|total| {
            args == total
                || current(args)
                || args
                    .strip_prefix(total)
                    .and_then(|s| s.strip_prefix(' '))
                    .is_some_and(current)
                || args
                    .strip_suffix(total)
                    .and_then(|s| s.strip_suffix(' '))
                    .is_some_and(current)
        });
    }
    matches!(
        command,
        "LOG_Z"
            | "LOG_RESUME"
            | "LOG_EXTR"
            | "_MMU_UPDATE_HEIGHT"
            | "M1007 L1"
            | "M74 W[extruded_weight_total]"
            | "M74 W{extruded_weight_total}"
            | "TIMELAPSE_TAKE_FRAME"
            | "DEFECT_DETECTION_DETECT"
            | "_BEFORE_LAYER_CHANGE"
            | "_AFTER_LAYER_CHANGE Z={layer_z}"
            | "_AFTER_LAYER_CHANGE Z=[layer_z]"
    ) || command
        .strip_prefix("_ON_LAYER_CHANGE LAYER=")
        .is_some_and(layer_index)
}

// Normalize a single inline layer condition, including the common case
// where the final directive follows the comment on a heater command.
// The inner line still passes through the ordinary command allowlist.
fn layer_lines(text: &str) -> Option<String> {
    let mut out = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(body) = line
            .strip_prefix("{if ")
            .and_then(|s| s.strip_suffix("{endif}"))
        {
            let (expr, cmd) = body.split_once('}')?;
            writeln!(out, "{{if {expr}}}\n{cmd}\n{{endif}}").ok()?;
        } else {
            writeln!(out, "{line}").ok()?;
        }
    }
    Some(out)
}

// Keep comment directives in a separate stack so they cannot suppress
// commands or close the surrounding template's control flow.
fn control(source: &str, scope: Scope, stack: &mut Vec<bool>, limit: usize) -> Option<Token> {
    let source = source.trim();
    let argument = |op| {
        source
            .strip_prefix(op)
            .filter(|s| s.starts_with([' ', '\t', '(']))
    };
    if source == "endif" {
        stack.pop()?;
        Some(Token::End)
    } else if source == "else" && !*stack.last()? {
        *stack.last_mut()? = true;
        Some(Token::Else)
    } else if let Some(expr) = argument("if")
        && stack.len() < limit
    {
        stack.push(false);
        Some(Token::If(Expr::parse(expr, scope)?))
    } else if let Some(expr) = argument("elsif")
        && !*stack.last()?
    {
        Some(Token::ElseIf(Expr::parse(expr, scope)?))
    } else {
        None
    }
}

impl Template {
    fn parse(text: &str, scope: Scope) -> Option<Self> {
        if text.len() > (if scope.lifecycle() { 16_384 } else { 4096 }) {
            return None;
        }
        let expanded;
        let layer = matches!(scope, Scope::Before | Scope::Layer);
        let text = if layer && text.contains("{endif}") {
            expanded = layer_lines(text)?;
            &expanded
        } else {
            text
        };
        let mut tokens = Vec::new();
        let mut reset = false;
        let mut seen_else = Vec::<bool>::new();
        let mut comments = Vec::<bool>::new();
        let mut skip_first = false;
        let mut first_layer_path = false;
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            if line.chars().any(|c| c.is_control() && c != '\t') {
                return None;
            }
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let command = line.split(';').next()?.trim();
            let comment = (layer || scope.lifecycle()) && line.starts_with(';');
            if !comment && !comments.is_empty() {
                return None;
            }
            // Both the Vivedino lift and Anycubic purge must be the
            // only motion block in this hook and run only on layer zero.
            if scope == Scope::Before
                && seen_else.is_empty()
                && matches!(
                    command,
                    "{if layer_num <= 0}" | "{if layer_num == 0}" | "{if layer_num==0}"
                )
                && let Some(next) = lines.clone().next()
                && matches!(next.trim(), "G91" | "M204 P500")
            {
                if first_layer_path {
                    return None;
                }
                let block = if next.trim() == "G91" {
                    lines.next()?;
                    let lift = lines.next()?.trim();
                    lifecycle::linear::first_lift(lift)?;
                    if lines.next()?.trim() != "G90" || lines.next()?.trim() != "{endif}" {
                        return None;
                    }
                    format!("G91\n{lift}\nG90\n")
                } else {
                    lifecycle::first_purge::compile(line, &mut lines)?
                };
                tokens.extend([
                    Token::If(Expr::parse("layer_num == 0", scope)?),
                    Token::Text(block),
                    Token::End,
                ]);
                first_layer_path = true;
                continue;
            }
            if let Some(directive) = command.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                // A few presets skip the redundant E reset on layer zero.
                skip_first = seen_else.is_empty() && directive.trim() == "if layer_num != 0";
                tokens.push(control(directive, scope, &mut seen_else, MAX_DEPTH)?);
                continue;
            }
            let mut rest = line;
            if lifecycle::legacy(line, scope) {
                tokens.push(Token::Text(format!("{line}\n")));
                continue;
            }
            if scope.lifecycle()
                || (layer
                    && command.split_once(" S").is_some_and(|(prefix, _)| {
                        matches!(
                            prefix,
                            "M104"
                                | "M109"
                                | "M104 T0"
                                | "M109 T0"
                                | "M109 T1"
                                | "M140"
                                | "M140 T0"
                                | "M140 T1"
                                | "M140 T2"
                                | "M140 T3"
                                | "M190"
                                | "M141"
                                | "M191"
                        )
                    }))
            {
                rest = &line[lifecycle::command(command, scope, &mut tokens)?..];
            } else if scope == Scope::Role
                && let Some(prefix) = ["M900 K", "M572 D0 S", "SET_PRESSURE_ADVANCE ADVANCE="]
                    .into_iter()
                    .find(|s| command.starts_with(s))
            {
                let value = &command[prefix.len()..];
                if let Some(source) = value.strip_prefix('{').and_then(|v| v.strip_suffix('}')) {
                    tokens.push(Token::Text(prefix.into()));
                    tokens.push(Token::Advance(Expr::parse(source, scope)?));
                    rest = &line[command.len()..];
                } else if !value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                    || !(0.0..=2.).contains(&value.parse::<f64>().ok()?)
                {
                    return None;
                }
            } else {
                match command {
                    "" => {}
                    "M0" | "M25" | "M600" | "M601" | "PAUSE" | "M10710 S0" | "M400 U1"
                    | "M2000" | "M600 B10" | "M226" | "G4 P10"
                        if scope == Scope::Event => {}
                    _ if matches!(scope, Scope::Before | Scope::Layer)
                        && (command == "T0" || layer_notification(command)) => {}
                    _ if matches!(scope, Scope::Before | Scope::Layer)
                        && (seen_else.is_empty() || skip_first)
                        && LayerChanges::reset_case(command) == Some(true) =>
                    {
                        reset = true
                    }
                    "M622.1 S0"
                    | "M1002 judge_flag ventobox_replace_aux1_fan_flag"
                    | "M622 J0"
                    | "M623"
                    | "M142 P1 R30 S40 U{max_additional_fan/100.0} V1.0 O45"
                    | "M142 P1 R40 S45 U{max_additional_fan/100.0} V0.5 O50"
                    | "M142 P1 R45 S50 U{max_additional_fan/100.0} V0.5 O50"
                    | "M142 P1 R50 S55 U{max_additional_fan/100.0} V0.5 O55" => {}
                    _ if command.starts_with("M106 P") => {
                        let (port, speed) = command[6..].split_once(" S")?;
                        if !matches!(port, "2" | "3" | "10") {
                            return None;
                        }
                        let source = if speed.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                            speed
                        } else {
                            speed.strip_prefix('{')?.strip_suffix('}')?
                        };
                        tokens.push(Token::Text(format!("M106 P{port} S")));
                        tokens.push(Token::Fan(Expr::parse(source, scope)?));
                        rest = &line[command.len()..];
                    }
                    "M201 N1 Y[curr_y_acceleration_limit]" if scope == Scope::Layer => {}
                    _ if command
                        .strip_prefix("M201 X{")
                        .and_then(|s| s.strip_suffix('}'))
                        .and_then(|s| s.split_once("} Y{"))
                        .is_some_and(|(x, y)| {
                            Table::parse(x).is_some() && Table::parse(y).is_some()
                        }) => {}
                    _ if ["M73 L", "M991 S0 P", "SET_PRINT_STATS_INFO CURRENT_LAYER="]
                        .iter()
                        .any(|prefix| command.strip_prefix(prefix).is_some_and(layer_index)) => {}
                    "M201 Y[curr_y_acceleration_limit]"
                    | "M201 Y{curr_y_acceleration_limit}"
                    | "M201 Y{round(curr_y_acceleration_limit)}"
                        if scope == Scope::Layer => {}
                    _ if command.starts_with("M117 ") || command.starts_with("M118 ") => {}
                    _ => return None,
                }
            }
            while let Some(i) = rest.find(['[', '{', ']', '}']) {
                let (prefix, field) = rest.split_at(i);
                let close = match field.as_bytes()[0] {
                    b'[' => ']',
                    b'{' => '}',
                    _ => return None,
                };
                if !prefix.is_empty() {
                    tokens.push(Token::Text(prefix.to_owned()));
                }
                let (name, next) = field[1..].split_once(close)?;
                if comment
                    && close == '}'
                    && let Some(token) =
                        control(name, scope, &mut comments, MAX_DEPTH - seen_else.len())
                {
                    tokens.push(token);
                    rest = next;
                    continue;
                }
                if scope.setup()
                    && matches!(
                        name.trim(),
                        "layer_num" | "layer_z" | "max_layer_z" | "layer_num+1" | "layer_num + 1"
                    )
                {
                    return None;
                }
                if scope == Scope::Start && close == ']' && name == "line_width" {
                    tokens.push(Token::LegacyWidth);
                    rest = next;
                    continue;
                }
                if scope == Scope::File
                    && let Some(field) = lifecycle::Report::parse(name.trim())
                {
                    tokens.push(Token::Report(field));
                    rest = next;
                    continue;
                }
                if scope.lifecycle()
                    && close == '}'
                    && let Some(field) = lifecycle::Bounds::parse(name.trim())
                {
                    tokens.push(field);
                    rest = next;
                    continue;
                }
                tokens.push(match name.trim() {
                    "layer_num" => Token::Index,
                    "total_layer_count" => Token::Count,
                    "layer_z" => Token::Z,
                    "max_layer_z" if scope != Scope::Role => Token::Z,
                    "layer_num+1" | "layer_num + 1" if close == '}' => Token::Number,
                    "extruded_weight_total" if !scope.lifecycle() && scope != Scope::Role => {
                        Token::Accumulated
                    }
                    "extruded_volume_total" if !scope.lifecycle() && scope != Scope::Role => {
                        Token::Volume
                    }
                    table
                        if !scope.lifecycle()
                            && scope != Scope::Role
                            && close == '}'
                            && table.starts_with("interpolate_table(") =>
                    {
                        Token::Table(Table::parse(table)?)
                    }
                    _ if scope == Scope::Layer && name == "curr_accumulated_mass" => {
                        Token::Accumulated
                    }
                    _ if scope == Scope::Layer
                        && matches!(name, "previous_layer_mass" | "curr_layer_mass") =>
                    {
                        Token::Previous
                    }
                    _ if scope == Scope::Layer && name == "curr_y_acceleration_limit" => {
                        Token::Limit
                    }
                    "round(curr_y_acceleration_limit)" if scope == Scope::Layer && close == '}' => {
                        Token::RoundedLimit
                    }
                    n if close == '}'
                        || (n.starts_with(|c: char| c.is_ascii_alphabetic())
                            && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) =>
                    {
                        Token::Eval(Expr::parse(n, scope)?)
                    }
                    _ => return None,
                });
                rest = next;
            }
            tokens.push(Token::Text(format!("{rest}\n")));
        }
        if !seen_else.is_empty() || !comments.is_empty() {
            return None;
        }
        Some(Self {
            tokens: tokens.into(),
            reset,
            footprint: (layer || scope.lifecycle()) && text.contains("first_layer_print_"),
        })
    }

    fn write(&self, out: &mut String, ctx: &Context) -> Result<(), &'static str> {
        // Nesting was checked at parse time. Never evaluate an inactive arm.
        let start = out.len();
        let mut stack = [(false, false); MAX_DEPTH];
        let mut depth = 0;
        let mut active = true;
        let test = |expr: &Expr| {
            expr.eval(ctx)
                .and_then(|v| v.boolean())
                .ok_or("condizione non valida")
        };
        for token in self.tokens.iter() {
            match token {
                Token::If(expr) => {
                    let take = active && test(expr)?;
                    stack[depth] = (active, take);
                    depth += 1;
                    active = take;
                }
                Token::ElseIf(expr) => {
                    let (parent, taken) = &mut stack[depth - 1];
                    active = *parent && !*taken && test(expr)?;
                    *taken |= active;
                }
                Token::Else => {
                    let (parent, taken) = stack[depth - 1];
                    active = parent && !taken;
                }
                Token::End => {
                    depth -= 1;
                    active = stack[depth].0;
                }
                _ if !active => continue,
                Token::Report(field) => field.write(out, ctx.job),
                Token::Flag(expr) => out.push(if test(expr)? { '1' } else { '0' }),
                Token::Keyword(expr) => {
                    let Some(expr::Value::Text(word)) = expr.eval(ctx) else {
                        return Err("argomento di macro non testuale");
                    };
                    if word.len() > 128
                        || !word.bytes().all(|c| {
                            c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_' | b'+')
                        })
                    {
                        return Err("argomento di macro non valido");
                    }
                    out.push_str(word);
                }
                Token::Bounds(field, axis) => {
                    let mesh = ctx.job.bed_mesh().ok_or("limiti di stampa mancanti")?;
                    number(out, field.value(mesh, *axis)?);
                }
                Token::LegacyWidth => {
                    let (width, percent) = ctx.motion.script_width();
                    number(out, width);
                    if percent {
                        out.push('%');
                    }
                }
                Token::Axis(axis, expr, start) => {
                    let v = expr
                        .eval(ctx)
                        .and_then(|v| v.numeric())
                        .filter(|v| lifecycle::linear::valid(*axis, *v, *start))
                        .ok_or("parametro di movimento fuori intervallo")?;
                    let offset = out.len();
                    number(out, v);
                    if out[offset..].contains('e') {
                        return Err("notazione esponenziale nel movimento");
                    }
                }
                Token::Fan(expr)
                | Token::Eval(expr)
                | Token::Advance(expr)
                | Token::Heater(expr, _) => {
                    let value = expr.eval(ctx).ok_or("espressione non valida")?;
                    if let Token::Heater(_, max) = token
                        && !value
                            .numeric()
                            .is_some_and(|n| (0.0..=f64::from(*max)).contains(&n))
                    {
                        return Err("temperatura fuori intervallo");
                    }
                    if matches!(token, Token::Fan(_))
                        && !value.numeric().is_some_and(|x| (0.0..=255.).contains(&x))
                    {
                        return Err("M106 richiede una velocità tra 0 e 255");
                    }
                    if matches!(token, Token::Advance(_))
                        && !value.numeric().is_some_and(|x| (0.0..=2.).contains(&x))
                    {
                        return Err("pressure advance fuori dall’intervallo 0–2");
                    }
                    value.write(out);
                    if out.len() - start > 16_384 {
                        return Err("espansione del messaggio oltre 16 KiB");
                    }
                }
                Token::Text(s) => out.push_str(s),
                Token::Index => write!(out, "{}", ctx.index).unwrap(),
                Token::Number => write!(out, "{}", ctx.index + 1).unwrap(),
                Token::Count => write!(out, "{}", ctx.layers).unwrap(),
                Token::Z => number(out, ctx.z),
                Token::Accumulated => number(out, ctx.load.unwrap().accumulated_g),
                Token::Volume => number(out, ctx.load.unwrap().volume_mm3),
                Token::Table(t) => number(
                    out,
                    t.interpolate(ctx.z, ctx.load.unwrap().accumulated_g)
                        .ok_or("valore fuori dall’intervallo di interpolate_table")?,
                ),
                Token::Previous => number(out, ctx.load.unwrap().previous_g),
                Token::Limit => number(out, ctx.load.unwrap().acceleration_y),
                Token::RoundedLimit => {
                    write!(out, "{:.0}", ctx.load.unwrap().acceleration_y.round()).unwrap()
                }
            }
        }
        Ok(())
    }
}

// Orca's placeholder serialization uses six significant digits.
pub(super) fn number(out: &mut String, value: f64) {
    if value == 0. {
        out.push('0');
        return;
    }
    let scientific = format!("{value:.5e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap();
    let power = exponent.parse::<i32>().unwrap();
    fn compact(s: &str) -> &str {
        s.trim_end_matches('0').trim_end_matches('.')
    }
    if !(-4..6).contains(&power) {
        write!(out, "{}e{power:+03}", compact(mantissa)).unwrap();
    } else {
        let digits = (5 - power) as usize;
        let s = format!("{value:.digits$}");
        out.push_str(if digits == 0 { &s } else { compact(&s) });
    }
}
