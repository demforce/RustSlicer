//! Qidi starts use either a purge around the first-layer bounds, or
//! two feed-rate calibration strips. Check the template and its expansion.
use super::{factory, linear};

pub(in crate::job::gcode::layer_change::lifecycle) const HEIGHT: &str =
    "G0 Z[initial_layer_print_height] F600";
pub(super) const RELATIVE_WIPE: &str = "G1 X1 Z-0.300";
pub(super) const ABSOLUTE_WIPE: &str = "G1 X154 Z-0.1";

fn height(line: &str) -> bool {
    line == HEIGHT
        || line
            .strip_prefix("G0 Z")
            .and_then(|v| v.strip_suffix(" F600"))
            .and_then(linear::literal_number)
            .is_some_and(|n| n > 0. && linear::valid('Z', n, true))
}

// Expressions may contain spaces. While checking the template, consume
// each expression as a single word. The typed axis parser compiles its
// contents. On the rendered pass also check signs and numeric ranges.
pub(super) fn shape(line: &str, command: &str, axes: &str) -> bool {
    if !line.contains('{') {
        return factory::movement(line, command, axes);
    }
    let Some(mut tail) = line.strip_prefix(command) else {
        return false;
    };
    for kind in axes.chars() {
        let axis = if kind == 'R' { 'E' } else { kind };
        let Some(value) = tail
            .strip_prefix(' ')
            .and_then(|s| s.trim_start().strip_prefix(axis))
        else {
            return false;
        };
        tail = if let Some(source) = value.strip_prefix('{') {
            let Some((_, rest)) = source.split_once('}') else {
                return false;
            };
            rest
        } else {
            &value[value.find(' ').unwrap_or(value.len())..]
        };
    }
    tail.is_empty()
}

fn perimeter(lines: &[&str], retract: bool, stats: bool) -> bool {
    let [xy, z, "G1 E3 F1800", moves @ ..] = lines else {
        return false;
    };
    let Some((strokes, finish)) = moves.split_at_checked(6) else {
        return false;
    };
    if !height(z)
        || !shape(xy, "G0", "XYZF")
        || !strokes
            .iter()
            .zip(["XEF", "YEF"].into_iter().cycle())
            .all(|(line, axes)| shape(line, "G1", axes))
    {
        return false;
    }
    if retract {
        let [wipe, restore] = finish else {
            return false;
        };
        if !shape(wipe, "G1", "XRF") || !shape(restore, "G1", "EF") {
            return false;
        }
        if wipe.contains('{') || restore.contains('{') {
            return true;
        }
        let e = |line: &str| {
            line.split_ascii_whitespace()
                .find_map(|s| s.strip_prefix('E').and_then(linear::literal_number))
        };
        return e(wipe).zip(e(restore)).is_some_and(|(a, b)| a == -b);
    }
    let [wipe, exit, "G1 Z1 F600", end @ ..] = finish else {
        return false;
    };
    shape(wipe, "G1", "XZ")
        && wipe.ends_with(" Z0")
        && shape(exit, "G1", "X")
        && if stats {
            end == ["SET_PRINT_STATS_INFO CURRENT_LAYER=1"]
        } else {
            end.is_empty()
        }
}

// Q2, Q2C and Ender-3 V4 use a long extrusion followed by five
// alternating flow samples at a spacing of five millimetres.
pub(super) fn strip(lines: &[&str], command: &str, start: usize, prime: usize) -> bool {
    lines.len() == 6
        && lines.iter().enumerate().all(|(i, line)| {
            let x = start + 5 * i;
            let e = if i > 0 {
                ".3742"
            } else if prime == 8 {
                "8"
            } else {
                "10"
            };
            let Some(rate) = line
                .strip_prefix(&format!("{command} X{x} E{e} "))
                .and_then(|s| s.trim_start().strip_prefix('F'))
            else {
                return false;
            };
            if rate.starts_with('{') {
                let expected = match i {
                    0 if command == "G1" => {
                        "{filament_max_volumetric_speed[initial_extruder]/0.3*60}"
                    }
                    0 => "{outer_wall_volumetric_speed/(24/20)*60}",
                    1 | 3 | 5 => "{outer_wall_volumetric_speed/(0.3*0.5)/4*60}",
                    _ => "{outer_wall_volumetric_speed/(0.3*0.5)*60}",
                };
                rate.replace(' ', "") == expected
            } else {
                linear::literal_number(rate).is_some_and(|n| linear::valid('F', n, true))
            }
        })
}

fn calibration(mut lines: &[&str], relative: bool) -> bool {
    for (i, y) in ["1", "2.5"].into_iter().enumerate() {
        let [approach, z, rest @ ..] = lines else {
            return false;
        };
        let x = if relative { "108.000" } else { "108" };
        if **approach != format!("G1 X{x} Y{y} F30000") || !height(z) {
            return false;
        }
        let remaining = if relative {
            let modes: &[&str] = if i == 0 { &["G90", "M83"] } else { &["M83"] };
            let Some(tail) = rest.strip_prefix(modes) else {
                return false;
            };
            tail
        } else {
            rest
        };
        let Some((pass, tail)) = remaining.split_at_checked(6) else {
            return false;
        };
        if !strip(pass, "G0", 128, if i == 0 { 8 } else { 10 }) {
            return false;
        }
        // Preserve the factory wipe, including its negative Z. These
        // literal exceptions are never accepted as isolated moves.
        let end: &[&str] = if relative {
            &["G91", RELATIVE_WIPE, "G1 X4", "G1 Z1 F1200", "G90", "M400"]
        } else {
            &[ABSOLUTE_WIPE, "G1 X158", "G1 Z1 F600"]
        };
        let Some(tail) = tail.strip_prefix(end) else {
            return false;
        };
        lines = tail;
    }
    if relative {
        lines == ["G1 Z1 F600"]
    } else {
        lines.is_empty()
    }
}

pub(super) fn path(lines: &[&str]) -> bool {
    let Some(i) = lines.iter().position(|s| *s == "G4 P3000") else {
        return false;
    };
    let (prefix, rest) = lines.split_at(i);
    let moves = &rest[1..];
    if let [
        "PRINT_START",
        "G28",
        "M141 S0",
        "G0 Z50 F600",
        bed,
        "G28 Z",
        "G29",
        "G0 X0 Y0 Z50 F6000",
        chamber @ ..,
        hot,
        "M106 P3 S255",
        "M83",
    ] = prefix
    {
        return bed.starts_with("M190 S")
            && factory::nozzle(hot, "M109 S")
            && (chamber.is_empty() || matches!(chamber,[s] if s.starts_with("M141 S")))
            && perimeter(moves, true, false);
    }
    let [start, settings @ ..] = prefix else {
        return false;
    };
    let (stats, settings) = match settings {
        [total, "M83", tail @ ..] if total.starts_with("SET_PRINT_STATS_INFO TOTAL_LAYER=") => {
            (true, tail)
        }
        ["M83", tail @ ..] => (false, tail),
        _ => return false,
    };
    let tool = ["T[initial_tool]", "T0"];
    let (early, settings) = match settings {
        [t, tail @ ..] if tool.contains(t) => (true, tail),
        _ => (false, settings),
    };
    let [bed, heat, chamber @ ..] = settings else {
        return false;
    };
    let (Some(b), Some(t)) = (bed.strip_prefix("M140 S"), heat.strip_prefix("M104 S")) else {
        return false;
    };
    let Some(args) = start.strip_prefix(&format!("PRINT_START BED={b} HOTEND={t}")) else {
        return false;
    };
    if !factory::nozzle(heat, "M104 S") || !args.starts_with(' ') {
        return false;
    }
    let args = args.split_ascii_whitespace().collect::<Vec<_>>();
    if !stats {
        return !early
            && chamber.is_empty()
            && matches!(args.as_slice(), [c] if c.starts_with("CHAMBER="))
            && perimeter(moves, false, false);
    }
    let (late, moves) = match moves {
        [t, tail @ ..] if tool.contains(t) => (true, tail),
        _ => (false, moves),
    };
    if early == late {
        return false;
    }
    let extruder = |s: &str| matches!(s, "EXTRUDER=[initial_no_support_extruder]" | "EXTRUDER=0");
    match (chamber, args.as_slice()) {
        ([], [tool]) => late && extruder(tool) && calibration(moves, true),
        ([set], [target, rest @ ..]) => {
            let Some(temp) = set.strip_prefix("M141 S") else {
                return false;
            };
            if target.strip_prefix("CHAMBER=") != Some(temp) {
                return false;
            }
            match rest {
                [min, tool] => {
                    early
                        && min.starts_with("CHAMBER_MIN_TEMP=")
                        && extruder(tool)
                        && calibration(moves, false)
                }
                [tool] => late && extruder(tool) && perimeter(moves, false, true),
                [] => early && perimeter(moves, false, true),
                _ => false,
            }
        }
        _ => false,
    }
}
