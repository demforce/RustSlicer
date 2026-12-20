//! Compile Orca infill rotations once per model. The same angles drive
//! solid fill, ironing, sparse lines and the bridge above those lines.
use crate::{job::Process, slice::Planes};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Inline text preserves the user's expression
/// for the editor. Only validated ASCII is stored.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Template {
    bytes: [u8; 512],
    len: u16,
}
impl Default for Template {
    fn default() -> Self {
        Self {
            bytes: [0; 512],
            len: 0,
        }
    }
}
impl std::fmt::Debug for Template {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}
impl std::str::FromStr for Template {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let mut result = Self::default();
        if text.len() > result.bytes.len() || !text.is_ascii() {
            return Err("Usa al massimo 512 caratteri ASCII per la sequenza.".into());
        }
        let text = text.trim();
        parse(text)?;
        result.len = text.len() as u16;
        result.bytes[..text.len()].copy_from_slice(text.as_bytes());
        Ok(result)
    }
}
impl Template {
    pub(crate) fn angles(&self, planes: &Planes, p: Process) -> Result<Vec<f64>, String> {
        Ok(evaluate(&parse(self.as_str())?, planes, p))
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len as usize]).expect("ASCII")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Templates {
    pub sparse: Template,
    pub solid: Template,
}

/// Preserve input angles before placement. A modifier may turn alignment
/// off or switch between relative and absolute directions at any height.
#[derive(Clone, Copy, Default)]
pub(crate) struct Directions {
    pub sparse: f64,
    pub solid: Option<f64>,
    pub top: Option<f64>,
    pub bottom: Option<f64>,
    pub iron: f64,
    pub external: f64,
    pub internal: f64,
}

impl Directions {
    pub(crate) fn new(p: Process, s: crate::surface::Surface) -> Self {
        Self {
            sparse: p.angle,
            solid: s.solid_angle,
            top: s.top_angle,
            bottom: s.bottom_angle,
            iron: s.angle,
            external: s.external.angle,
            internal: s.bridge.angle,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Schedule {
    pub sparse: Vec<f64>,
    pub solid: Vec<f64>,
    // A negative absolute override still controls bridge support geometry,
    // but FillBase prints it with the regular solid or bottom direction.
    pub internal_fallback: Option<f64>,
    pub external_fallback: Option<f64>,
}
impl Schedule {
    /// Resolve placement once after evaluating templates. Relative ironing
    /// inherits the top angle. Automatic bridges already see rotated supports.
    pub(crate) fn align(&mut self, p: &mut Process, s: &mut crate::surface::Surface, offset: f64) {
        if !s.align_to_model || offset == 0. {
            return;
        }
        p.angle += offset;
        for angle in self.sparse.iter_mut().chain(&mut self.solid) {
            *angle += offset;
        }
        for angle in [&mut s.top_angle, &mut s.bottom_angle, &mut s.solid_angle]
            .into_iter()
            .flatten()
        {
            *angle += offset;
        }
        if s.fixed {
            s.angle += offset;
        }
        if !s.bridge.relative {
            let base = s.solid_angle.unwrap_or(p.angle);
            for (angle, fallback) in [
                (&mut s.external.angle, &mut self.external_fallback),
                (&mut s.bridge.angle, &mut self.internal_fallback),
            ] {
                if *angle > 0. {
                    if *angle + offset < 0. {
                        *fallback = Some(base);
                    }
                    // Zero selects automatic detection. Use 180 for a horizontal override.
                    *angle = (*angle + offset).rem_euclid(180.);
                    if *angle == 0. {
                        *angle = 180.;
                    }
                }
            }
        }
    }
}

impl Templates {
    pub(crate) fn schedule(&self, planes: &Planes, p: Process) -> Result<Schedule, String> {
        Ok(Schedule {
            sparse: self.sparse.angles(planes, p)?,
            solid: self.solid.angles(planes, p)?,
            ..Default::default()
        })
    }
}

#[derive(Debug, Clone, Copy)]
enum Span {
    Layers(usize),
    Bottom,
    Top,
    Height(f64),
    Nominal(f64),
    Fraction(f64),
}
#[derive(Debug)]
struct Step {
    angle: f64,
    absolute: bool,
    curve: char,
    reverse: bool,
    span: Span,
    cycles: usize,
    once: bool,
}

// Angles and lengths are plain decimal numbers. Reject trailing garbage
// rather than silently printing a different sequence.
fn decimal(s: &mut &str) -> Option<f64> {
    let n = s
        .bytes()
        .take_while(|c| c.is_ascii_digit() || *c == b'.')
        .count();
    let value = s[..n].parse::<f64>().ok()?;
    *s = &s[n..];
    (value.is_finite() && value <= 1e9).then_some(value)
}
fn step(raw: &str) -> Option<Step> {
    let once = raw.ends_with('!');
    let mut s = raw.strip_suffix('!').unwrap_or(raw);
    let absolute = !s.starts_with(['+', '-']);
    let sign = if s.starts_with('-') { -1. } else { 1. };
    if !absolute {
        s = &s[1..];
    }
    let mut angle = sign * decimal(&mut s)?;
    if let Some(t) = s.strip_prefix('%') {
        s = t;
        angle *= 3.6;
    }
    let mut cycles = 1;
    let mut suffix_repeat = false;
    if let Some((before, after)) = s.split_once('*') {
        // A leading repeat precedes the joint. On a trailing repeat
        // Orca restarts from the repeat count, using one layer per cycle.
        suffix_repeat = !before.is_empty();
        let n = after.bytes().take_while(u8::is_ascii_digit).count();
        cycles = if n == 0 { 0 } else { after[..n].parse().ok()? };
        s = if suffix_repeat {
            if n != after.len() {
                return None;
            }
            before
        } else {
            &after[n..]
        };
        if cycles == 0 && !s.is_empty() {
            return None;
        }
    }
    let mut curve = ' ';
    if let Some(c) = s.chars().next().filter(|c| "/NnZz$LlUuQq~^|#".contains(*c)) {
        curve = c;
        s = &s[1..];
    }
    let reverse = s.starts_with('-');
    if reverse {
        s = &s[1..];
    }
    let mut span = match s {
        "B" => Span::Bottom,
        "T" => Span::Top,
        "" if !reverse => Span::Layers(1),
        _ => {
            let value = decimal(&mut s)?;
            if value < 1e-9 {
                return None;
            }
            match s {
                "" if value.fract() == 0. => Span::Layers(value as usize),
                "#" => Span::Nominal(value),
                "%" => Span::Fraction(value / 100.),
                "mm" => Span::Height(value),
                "cm" => Span::Height(value * 10.),
                "m" => Span::Height(value * 1000.),
                "\"" => Span::Height(value * 25.4),
                "'" => Span::Height(value * 304.8),
                _ => return None,
            }
        }
    };
    if suffix_repeat {
        span = Span::Layers(1);
        curve = ' ';
    }
    Some(Step {
        absolute,
        angle,
        curve,
        span,
        reverse,
        cycles,
        once,
    })
}

fn parse(s: &str) -> Result<Vec<Step>, String> {
    if s.is_empty() {
        return Ok(Vec::new());
    }
    // Orca treats unsigned comma lists as a separate format. B and
    // T only acquire shell-count semantics with an advanced operator.
    let simple = s
        .bytes()
        .all(|c| c.is_ascii_digit() || c.is_ascii_whitespace() || b".,BT".contains(&c));
    let mut steps = Vec::new();
    for field in s.split(',') {
        if field.trim().is_empty() {
            return Err("Angolo mancante nella sequenza.".into());
        }
        for (i, token) in field.split_ascii_whitespace().enumerate() {
            let mut item = step(token).ok_or_else(|| format!("Rotazione non valida «{token}»."))?;
            if simple {
                if i > 0 {
                    continue;
                }
                item.span = Span::Layers(1);
            }
            steps.push(item);
        }
    }
    if steps.iter().all(|s| s.cycles == 0) {
        return Err("La sequenza deve includere almeno uno strato.".into());
    }
    Ok(steps)
}

fn weight(curve: char, reverse: bool, fraction: f64, layer: usize) -> f64 {
    let t = if reverse { 1. - fraction } else { fraction };
    let d = 1. - t;
    match curve {
        'N' | 'n' | 'Z' | 'z' => {
            let sign = if matches!(curve, 'N' | 'n') { -1. } else { 1. };
            let scale = if curve.is_uppercase() { 1. } else { 0.5 };
            t + sign * scale * (t * TAU).sin() / TAU
        }
        '$' => (2. * t - 1.).clamp(-1., 1.).asin() / PI + 0.5,
        'L' => (t * FRAC_PI_2).sin(),
        'l' => 1. - (t * FRAC_PI_2).cos(),
        'U' => 1. - d * d,
        'u' => d * d,
        'Q' => 1. - d * d * d,
        'q' => d * d * d,
        '|' => 0.5,
        '#' => {
            if reverse {
                0.
            } else {
                1.
            }
        }
        '~' | '^' => {
            // Stable per model layer, independent of parallelism and
            // how many disjoint regions request the same direction.
            let mut x = (layer as u32 + 1).wrapping_mul(0x9e3779b9);
            x = (x ^ (x >> 16)).wrapping_mul(0x85ebca6b);
            x = (x ^ (x >> 13)).wrapping_mul(0xc2b2ae35);
            let unit = f64::from(x ^ (x >> 16)) / f64::from(u32::MAX);
            if curve == '~' { unit } else { t + unit - 0.5 }
        }
        _ => t,
    }
}

fn evaluate(steps: &[Step], planes: &Planes, p: Process) -> Vec<f64> {
    if steps.is_empty() {
        return Vec::new();
    }
    let n = planes.len();
    let mut output = Vec::with_capacity(n);
    let mut used = vec![false; steps.len()];
    let mut cursor = 0;
    let mut start_angle = 0.;
    let mut change = 0.;
    let mut start_z = 0.;
    let mut end_z = 0.;
    let mut repeat = 0;
    let mut active = &steps[0];
    for i in 0..n {
        let bottom = if i == 0 { 0. } else { planes.top(i - 1) };
        let top = planes.top(i);
        if end_z < (top + bottom) * 0.5 {
            if repeat > 0 {
                repeat -= 1;
                end_z += end_z - start_z;
                start_z = bottom;
            } else {
                // Consume initializers without advancing the layer. Bound
                // the search even if all printable steps have run once.
                let mut found = false;
                for _ in 0..steps.len() {
                    let k = cursor;
                    cursor = (cursor + 1) % steps.len();
                    if used[k] {
                        continue;
                    }
                    active = &steps[k];
                    used[k] = active.once;
                    start_angle += change;
                    change = 0.;
                    if active.absolute {
                        start_angle = active.angle;
                    } else {
                        change = active.angle;
                    }
                    if active.cycles > 0 {
                        found = true;
                        break;
                    }
                }
                if !found {
                    output.resize(n, (start_angle + change).rem_euclid(180.));
                    break;
                }
                repeat = active.cycles - 1;
                start_z = bottom;
                end_z = match active.span {
                    Span::Height(mm) => bottom + mm,
                    Span::Nominal(count) => bottom + count * planes.nominal,
                    Span::Fraction(f) => bottom + f * planes.extent,
                    span => {
                        let count = match span {
                            Span::Layers(count) => count,
                            Span::Bottom => p.bottom,
                            Span::Top => p.top,
                            _ => unreachable!(),
                        }
                        .max(1);
                        if active.curve == ' ' {
                            change *= count as f64;
                        }
                        // Ranges extending beyond the physical model use
                        // the reference's last-layer clamp and nominal tail.
                        let last = i + count - 1;
                        planes.top(last.min(n - 1)) + last.saturating_sub(n) as f64 * planes.nominal
                    }
                };
            }
            // Repeating a physical range shorter than one layer can
            // place its end at or behind the new layer's bottom.
            if end_z <= start_z {
                end_z = top;
            }
        }
        let t = (top - start_z) / (end_z - start_z);
        output.push(
            (start_angle + change * weight(active.curve, active.reverse, t, i)).rem_euclid(180.),
        );
    }
    output
}
