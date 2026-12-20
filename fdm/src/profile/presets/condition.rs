//! Restricted boolean expressions for Orca preset compatibility.
//! Unknown inputs and unsupported syntax are reported, never executed.
use super::Values;
use regex_lite::RegexBuilder;

pub(super) fn evaluate(
    input: &str,
    values: &Values,
    nozzle: f64,
    height: f64,
    diameters: &[f64],
) -> Option<bool> {
    let mut parser = Parser {
        rest: input,
        values,
        nozzle,
        height,
        diameters,
        remaining: 96,
    };
    let result = parser.expression()?;
    parser.rest.trim().is_empty().then_some(result)
}
struct Parser<'a> {
    rest: &'a str,
    values: &'a Values,
    nozzle: f64,
    height: f64,
    diameters: &'a [f64],
    remaining: u8,
}
impl<'a> Parser<'a> {
    fn take(&mut self, token: &str) -> bool {
        self.rest = self.rest.trim_start();
        if let Some(after) = self.rest.strip_prefix(token) {
            if token.starts_with(char::is_alphabetic)
                && after.starts_with(|c: char| c.is_alphanumeric() || c == '_')
            {
                return false;
            }
            self.rest = after;
            true
        } else {
            false
        }
    }
    fn expression(&mut self) -> Option<bool> {
        let mut v = self.conjunction()?;
        while self.take("or") || self.take("||") {
            v |= self.conjunction()?;
        }
        Some(v)
    }
    fn conjunction(&mut self) -> Option<bool> {
        let mut v = self.term()?;
        while self.take("and") || self.take("&&") {
            v &= self.term()?;
        }
        Some(v)
    }
    fn delimited(&mut self, c: char) -> Option<&'a str> {
        let body = self.rest.trim_start().strip_prefix(c)?;
        let mut escaped = false;
        for (i, ch) in body.char_indices() {
            if ch == c && !escaped {
                self.rest = &body[i + 1..];
                return Some(&body[..i]);
            }
            escaped = ch == '\\' && !escaped;
        }
        None
    }
    fn term(&mut self) -> Option<bool> {
        self.remaining = self.remaining.checked_sub(1)?;
        if self.take("!") || self.take("not") {
            return Some(!self.term()?);
        }
        if self.take("(") {
            let v = self.expression()?;
            return self.take(")").then_some(v);
        }
        if self.take("true") {
            return Some(true);
        }
        if self.take("false") {
            return Some(false);
        }
        let key = self
            .rest
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()?;
        self.rest = &self.rest[key.len()..];
        let mut diameter = self.nozzle;
        if self.take("[") {
            if key != "nozzle_diameter" {
                return None;
            }
            let index = self.rest.split(|c: char| !c.is_ascii_digit()).next()?;
            diameter = *self.diameters.get(index.parse::<usize>().ok()?)?;
            self.rest = &self.rest[index.len()..];
            if !self.take("]") {
                return None;
            }
        }
        let field = |key: &str| {
            let value = self.values.get(key)?;
            let single = if let Some(items) = value.as_array() {
                if items.len() != 1 {
                    return None;
                }
                &items[0]
            } else {
                value
            };
            Some(
                single
                    .as_str()
                    .map_or_else(|| single.to_string(), str::to_owned),
            )
        };
        let left = match key {
            "printer_preset" => field("printer_settings_id")?,
            "nozzle_diameter" => diameter.to_string(),
            "layer_height" => self.height.to_string(),
            "num_extruders" => self.diameters.len().to_string(),
            "single_extruder_multi_material" => field(key).unwrap_or_else(|| "0".into()),
            "printer_notes"
            | "printer_variant"
            | "printer_model"
            | "printer_technology"
            | "printer_settings_id"
            | "print_settings_id"
            | "wall_loops"
            | "wall_generator"
            | "print_sequence"
            | "sparse_infill_density"
            | "printable_height" => field(key)?,
            _ => return None,
        };
        let Some(op) = ["=~", "!~", "==", "!=", "<=", ">=", "<", ">"]
            .into_iter()
            .find(|t| self.take(t))
        else {
            return match left.as_str() {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            };
        };
        if op.ends_with('~') {
            let pattern = self.delimited('/')?.replace("\\/", "/");
            if pattern.len() > 512 || left.len() > 16384 {
                return None;
            }
            let re = RegexBuilder::new(&format!(r"\A(?:{pattern})\z"))
                .size_limit(65536)
                .nest_limit(32)
                .build()
                .ok()?;
            return Some(re.is_match(&left) == (op == "=~"));
        }
        if self.rest.trim_start().starts_with('"') {
            let right = self.delimited('"')?;
            return match op {
                "==" => Some(left == right),
                "!=" => Some(left != right),
                _ => None,
            };
        }
        let rest = self.rest.trim_start();
        let token = rest
            .split(|c: char| c.is_whitespace() || matches!(c, ')' | '&' | '|'))
            .next()?;
        self.rest = &rest[token.len()..];
        let number = |v: &str| match v {
            "true" => Some(1.),
            "false" => Some(0.),
            _ => v.parse::<f64>().ok().filter(|n| n.is_finite()),
        };
        let (x, y) = (number(&left)?, number(token)?);
        Some(match op {
            "==" => x == y,
            "!=" => x != y,
            "<" => x < y,
            ">" => x > y,
            "<=" => x <= y,
            ">=" => x >= y,
            _ => return None,
        })
    }
}
