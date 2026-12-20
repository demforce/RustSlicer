//! Two parallel purge passes in the before-layer hook. Read the entire
//! guarded path before allowing any of its moves, including the feed-only
//! command. The source is not executed and no machine macro is resolved.
use super::linear;
use std::fmt::Write;

struct Purge<'a, 'b> {
    lines: &'a mut std::str::Lines<'b>,
    text: String,
    feed: Option<u32>,
}

impl Purge<'_, '_> {
    // All supported moves are literal. Keeping the original words
    // preserves forms such as Z.25 and E.0252 in the simulation.
    fn movement<const N: usize>(&mut self, axes: &[u8; N]) -> Option<[f64; N]> {
        let line = self.lines.next()?.trim();
        if line.contains(['{', '}']) || line.chars().any(|c| c.is_control() && c != '\t') {
            return None;
        }
        let cmd = line.split(';').next()?.trim_end();
        let mut words = cmd.split_ascii_whitespace();
        if words.next()? != "G1" {
            return None;
        }
        let mut result = [0.; N];
        let mut repeated = false;
        for (i, &axis) in axes.iter().enumerate() {
            let axis = char::from(axis);
            let word = words.next()?.strip_prefix(axis)?;
            let n = linear::literal_number(word)?;
            if !linear::valid(axis, n, true) || (matches!(axis, 'E' | 'Z') && n <= 0.) {
                return None;
            }
            if axis == 'F' {
                // CoolingBuffer compares integer feedrates. In this block F
                // is always the last word. A redundant feed-only line vanishes.
                let f = word.parse::<u32>().ok()?;
                repeated = self.feed.replace(f) == Some(f);
            }
            result[i] = n;
        }
        if words.next().is_some() {
            return None;
        }
        if !repeated {
            writeln!(self.text, "{line}").ok()?;
        } else if N > 1 {
            let (prefix, _) = cmd.rsplit_once('F')?;
            writeln!(self.text, "{}{}", prefix.trim_end(), &line[cmd.len()..]).ok()?;
        }
        Some(result)
    }
}

pub(in crate::job::gcode::layer_change) fn compile(
    guard: &str,
    lines: &mut std::str::Lines<'_>,
) -> Option<String> {
    let mut path = Purge {
        lines,
        text: String::new(),
        feed: None,
    };
    if let Some((_, comment)) = guard.split_once(';') {
        if comment.contains(['{', '}']) {
            return None;
        }
        writeln!(path.text, ";{comment}").ok()?;
    }
    for expected in ["M204 P500", "SET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY=9"] {
        if path.lines.next()?.trim() != expected {
            return None;
        }
        writeln!(path.text, "{expected}").ok()?;
    }
    let [clearance, _] = path.movement(b"ZF")?;
    let [x, y, _] = path.movement(b"XYF")?;
    let [z, _] = path.movement(b"ZF")?;
    path.movement(b"EF")?;
    path.movement(b"EF")?;
    path.movement(b"F")?;
    let [end, first_y, _] = path.movement(b"XYE")?;
    let [turn, second_y, _] = path.movement(b"XYE")?;
    let [back, return_y, _] = path.movement(b"XYE")?;
    let [last, exit_y, _] = path.movement(b"XYE")?;
    let [lift, _] = path.movement(b"ZF")?;
    if path.lines.next()?.trim() != "{endif}"
        || clearance <= z
        || lift <= z
        || end <= x
        || first_y != y
        || turn != end
        || second_y <= y
        || back != x
        || return_y != second_y
        || last != x
        || !(y..second_y).contains(&exit_y)
    {
        return None;
    }
    Some(path.text)
}
