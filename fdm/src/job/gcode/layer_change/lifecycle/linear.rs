//! Numeric motion words for priming, first-layer clearance and parking.
use super::{Expr, Scope, Token};

pub(in crate::job::gcode::layer_change) fn valid(axis: char, value: f64, start: bool) -> bool {
    match axis {
        'X' | 'Y' => (-10000.0..=10000.0).contains(&value),
        'Z' => (0.0..=10000.0).contains(&value),
        'E' if start => (-200.0..=200.0).contains(&value),
        'E' => (-200.0..=0.0).contains(&value),
        'F' => (1.0..=120000.0).contains(&value),
        _ => false,
    }
}

// A single leading sign is permitted. Rust's float parser also accepts
// exponents and infinities, which are not G-code words in these hooks.
pub(super) fn literal_number(word: &str) -> Option<f64> {
    let magnitude = word.strip_prefix(['+', '-']).unwrap_or(word);
    if !magnitude.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    word.parse().ok()
}

pub(super) fn negative_origin(cmd: &str) -> bool {
    cmd.strip_prefix("G92 E")
        .and_then(literal_number)
        .is_some_and(|n| n < 0. && valid('E', n, false))
}

pub(super) fn feed_only(cmd: &str) -> bool {
    cmd.strip_prefix("G1 F")
        .and_then(literal_number)
        .is_some_and(|n| valid('F', n, true))
}

// Keep only literal absolute XY coordinates as possible starts of a
// purge arc. An expression can contain spaces and joins another word only
// after rendering, so require a fresh numeric approach in that case.
pub(super) fn approach(cmd: &str, position: &mut [Option<f64>; 2]) {
    if cmd.contains('{') {
        *position = [None; 2];
        return;
    }
    for word in cmd.split_whitespace().skip(1) {
        if let Some(axis) = "XY".find(word.as_bytes()[0] as char) {
            position[axis] = literal_number(&word[1..]);
        }
    }
}

/// A complete planar extrusion arc. Every word is mandatory and literal.
/// In particular no P repeats, extra axes or mixed R and I/J forms.
pub(super) fn purge_arc(cmd: &str) -> Option<([f64; 2], f64)> {
    let mut args = [None; 5];
    for word in cmd.split_ascii_whitespace().skip(1) {
        let axis = word.as_bytes()[0] as char;
        let slot = "XYREF".find(axis)?;
        let value = literal_number(&word[1..])?;
        let allowed = match axis {
            'R' => (0.0001..=10000.).contains(&value.abs()),
            'E' => value > 0. && valid(axis, value, true),
            _ => valid(axis, value, true),
        };
        if !allowed || args[slot].replace(value).is_some() {
            return None;
        }
    }
    let [Some(x), Some(y), Some(r), Some(_), Some(_)] = args else {
        return None;
    };
    Some(([x, y], r))
}

// A single complete turn with no XY endpoint or extrusion. I/J are
// literal offsets from the starting point. Only Z may be an expression.
pub(super) fn helix(cmd: &str, tokens: &mut Vec<Token>) -> Option<()> {
    let (prefix, rest) = cmd.split_once(" Z{")?;
    let (height, tail) = rest.split_once('}')?;
    if !tail.is_empty() && !tail.starts_with(' ') {
        return None;
    }
    let mut args = [None; 4];
    for word in prefix
        .split_ascii_whitespace()
        .skip(1)
        .chain(tail.split_ascii_whitespace())
    {
        let axis = word.chars().next()?;
        let slot = "IJFP".find(axis)?;
        let value = literal_number(&word[1..])?;
        if args[slot].replace(value).is_some() || (axis == 'P' && word != "P1") {
            return None;
        }
    }
    let [Some(i), Some(j), Some(feed), _] = args else {
        return None;
    };
    if !(0.0001..=10000.).contains(&i.hypot(j)) || !valid('F', feed, false) {
        return None;
    }
    tokens.push(Token::Text(format!("{prefix} Z")));
    tokens.push(Token::Axis('Z', Expr::parse(height, Scope::Finish)?, false));
    if !tail.is_empty() {
        tokens.push(Token::Text(tail.into()));
    }
    Some(())
}

// One self-contained relative Z lift before layer zero. No XY or E
// movement, no branch inside the mode pair, no feed inherited from a job.
pub(in crate::job::gcode::layer_change) fn first_lift(cmd: &str) -> Option<()> {
    let (z, feed) = cmd.strip_prefix("G1 Z")?.split_once(" F")?;
    let z = literal_number(z)?;
    (z > 0. && valid('Z', z, false) && valid('F', literal_number(feed)?, false)).then_some(())
}

// Preserve literal formatting (including trailing zeroes) as Orca does.
// Expressions can supply one number, never a new word or command.
pub(super) fn compile(cmd: &str, scope: Scope, tokens: &mut Vec<Token>) -> Option<()> {
    let start = scope == Scope::Start;
    let mut rest = &cmd[2..];
    let mut seen = [false; 5];
    let mut literal = cmd;
    while !rest.is_empty() {
        let word = rest.trim_start_matches([' ', '\t']);
        if word.len() == rest.len() {
            return None;
        }
        let axis = word.chars().next()?;
        let axis = if scope == Scope::First {
            axis.to_ascii_uppercase()
        } else {
            axis
        };
        let index = "XYZEF".find(axis)?;
        if std::mem::replace(&mut seen[index], true) {
            return None;
        }
        // An ACE return stroke has a literal minus outside the placeholder.
        // Keep the sign in the text and validate the resulting signed stroke again.
        let value = if start && word.starts_with("X-{print_bed_max[1] / 6}") {
            &word[2..]
        } else {
            &word[1..]
        };
        if let Some(after) = value.strip_prefix('{') {
            let (source, tail) = after.split_once('}')?;
            // Sovol chooses one X coordinate using the first-layer bounds.
            // Both arms are expressions for the same word, never commands.
            let (expr, tail) = if start && let Some(test) = source.strip_prefix("if ") {
                let (yes, tail) = tail.strip_prefix('{')?.split_once("}{else}{")?;
                let (no, tail) = tail.split_once("}{endif}")?;
                (
                    Expr::Select(
                        Box::new(Expr::parse(test, scope)?),
                        Box::new(Expr::parse(yes, scope)?),
                        Box::new(Expr::parse(no, scope)?),
                    ),
                    tail,
                )
            } else {
                (Expr::parse(source, scope)?, tail)
            };
            tokens.push(Token::Text(literal[..literal.len() - value.len()].into()));
            tokens.push(Token::Axis(axis, expr, start));
            literal = tail;
            rest = tail;
        } else {
            let n = value.find([' ', '\t']).unwrap_or(value.len());
            let (number, tail) = value.split_at(n);
            if !valid(axis, literal_number(number)?, start) {
                return None;
            }
            rest = tail;
        }
    }
    if !seen[..4].contains(&true) {
        return None;
    }
    if !literal.is_empty() {
        tokens.push(Token::Text(literal.into()));
    }
    Some(())
}
