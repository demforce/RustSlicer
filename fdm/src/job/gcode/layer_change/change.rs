//! Text-only preview of filament change hooks. The output is JSON data,
//! never a source of moves for the single-tool simulation.
use super::{Expr, MAX_DEPTH, Scope};
use serde_json::Value;

enum Part {
    Literal(String),
    Output(Expr),
    If(Expr),
    ElseIf(Expr),
    Else,
    End,
}

pub(in crate::job::gcode) struct ChangeTemplate(Vec<Part>);

impl ChangeTemplate {
    pub(in crate::job::gcode) fn parse(text: &str) -> Result<Self, String> {
        let mut parts = Vec::new();
        let mut stack = Vec::new();
        let mut rest = text;
        while let Some(i) = rest.find(['{', '[']) {
            let invalid = || {
                format!(
                    "change_filament_gcode: sintassi non supportata al byte {}.",
                    text.len() - rest.len() + i
                )
            };
            if i > 0 {
                parts.push(Part::Literal(rest[..i].into()));
            }
            let tail = &rest[i + 1..];
            let curly = rest.as_bytes()[i] == b'{';
            let mut quoted = false;
            let mut depth = 0;
            let end = tail
                .find(|c| {
                    if c == '"' {
                        quoted = !quoted;
                    }
                    if quoted {
                        return false;
                    }
                    match c {
                        '}' if curly => true,
                        '[' if !curly => {
                            depth += 1;
                            false
                        }
                        ']' if !curly && depth == 0 => true,
                        ']' if !curly => {
                            depth -= 1;
                            false
                        }
                        _ => false,
                    }
                })
                .ok_or_else(invalid)?;
            let token = tail[..end].trim();
            let expr = |s: &str| Expr::parse(s, Scope::Change).ok_or_else(invalid);
            let part = match token {
                "endif" if curly => {
                    stack.pop().ok_or_else(invalid)?;
                    Part::End
                }
                "else" if curly => {
                    let flag = stack.last_mut().ok_or_else(invalid)?;
                    if *flag {
                        return Err(invalid());
                    }
                    *flag = true;
                    Part::Else
                }
                s if curly && s.starts_with("if ") => {
                    if stack.len() >= MAX_DEPTH {
                        return Err(invalid());
                    }
                    stack.push(false);
                    Part::If(expr(&s[3..])?)
                }
                s if curly && s.starts_with("elsif ") => {
                    if stack.last() != Some(&false) {
                        return Err(invalid());
                    }
                    Part::ElseIf(expr(&s[6..])?)
                }
                _ => Part::Output(expr(token)?),
            };
            parts.push(part);
            rest = &tail[end + 1..];
        }
        if !stack.is_empty() {
            return Err("change_filament_gcode: manca endif.".into());
        }
        if !rest.is_empty() {
            parts.push(Part::Literal(rest.into()));
        }
        Ok(Self(parts))
    }

    pub(in crate::job::gcode) fn render(&self, vars: &Value) -> Result<String, String> {
        let mut stack = Vec::new();
        let mut active = true;
        let mut out = String::new();
        let missing = "change_filament_gcode: espressione non valida o variabile non disponibile.";
        for part in &self.0 {
            match part {
                Part::If(expr) => {
                    let taken = active
                        && expr
                            .evaluate(None, Some(vars))
                            .and_then(|v| v.boolean())
                            .ok_or(missing)?;
                    stack.push((active, taken));
                    active = taken;
                }
                Part::ElseIf(expr) => {
                    let (parent, taken) = stack.last_mut().unwrap();
                    active = *parent
                        && !*taken
                        && expr
                            .evaluate(None, Some(vars))
                            .and_then(|v| v.boolean())
                            .ok_or(missing)?;
                    *taken |= active;
                }
                Part::Else => {
                    let (parent, taken) = stack.last().unwrap();
                    active = *parent && !*taken;
                }
                Part::End => active = stack.pop().unwrap().0,
                Part::Literal(s) if active => out.push_str(s),
                Part::Output(expr) if active => expr
                    .evaluate(None, Some(vars))
                    .ok_or(missing)?
                    .write(&mut out),
                _ => (),
            }
            if out.len() > 65536 {
                return Err("change_filament_gcode: espansione troppo lunga.".into());
            }
        }
        Ok(out)
    }
}
