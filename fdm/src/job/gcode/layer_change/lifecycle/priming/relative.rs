//! Sovol purges in three relative passes. The generated job preamble
//! restores G90 and the selected extrusion mode after the final M400.
use super::{
    factory::{movement, nozzle},
    linear,
};

fn axis(line: &str, name: char) -> Option<f64> {
    line.split_ascii_whitespace()
        .find_map(|s| s.strip_prefix(name))
        .and_then(linear::literal_number)
}

fn approach(lines: &[&str]) -> bool {
    let ["G90", x, y, z, end @ ..] = lines else {
        return false;
    };
    movement(x, "G1", "XF")
        && (movement(y, "G1", "Y") || movement(y, "G1", "YF"))
        && movement(z, "G1", "ZF")
        && axis(z, 'Z') > Some(0.)
        && (end.is_empty() || matches!(end, [last] if movement(last,"G1","YF")))
}

fn prefix(lines: &[&str]) -> bool {
    match lines {
        // SV07 / SV08 warm up after positioning. SV08 repeats the
        // approach after START_PRINT, which may have moved the nozzle.
        [
            "G28",
            before @ ..,
            "G91",
            "M83",
            bed,
            heat,
            wait,
            hot,
            "G1 E25 F300" | "G1 E25 F480",
            "G4 P1000",
        ] => {
            let positioned = if let Some(i) = before.iter().position(|c| *c == "START_PRINT") {
                before[i + 1..].strip_suffix(&["M400"]) == Some(&before[..i])
                    && approach(&before[..i])
            } else {
                approach(before)
            };
            positioned
                && bed.starts_with("M140 S")
                && wait.starts_with("M190 S")
                && nozzle(heat, "M104 S")
                && nozzle(hot, "M109 S")
        }
        // SV06 High Speed dwells after priming E. ACE goes straight to
        // the raised traverse and derives stroke length from the bed.
        [bed, wait, rest @ ..] if bed.starts_with("M140 S") && wait.starts_with("M190 S") => {
            let (before, heat, hot) = match rest {
                [
                    "G28",
                    before @ ..,
                    "M400",
                    heat,
                    hot,
                    "G91",
                    "M83",
                    "G1 E25 F300",
                    "G4 P1000",
                ] => (before, heat, hot),
                ["START_PRINT", before @ .., "M400", heat, hot, "G91", "M83"] => {
                    (before.strip_prefix(&["G28"]).unwrap_or(before), heat, hot)
                }
                _ => return false,
            };
            approach(before) && nozzle(heat, "M104 S") && nozzle(hot, "M109 S")
        }
        _ => false,
    }
}

fn passes(travel: &str, strokes: [&str; 6]) -> bool {
    if travel == "G1 X{print_bed_max[1] / 3} F6000" {
        // Check the template before evaluation, then validate concrete
        // values below when the same path is checked after rendering.
        let high = "G1 X{print_bed_max[1] / 6} E{print_bed_max[1] / 6 * 0.24} F3000";
        let low = "G1 X{print_bed_max[1] / 6} E{print_bed_max[1] / 6 * 0.16} F3000";
        let back_low = "G1 X-{print_bed_max[1] / 6} E{print_bed_max[1] / 6 * 0.16} F3000";
        let back_high = "G1 X-{print_bed_max[1] / 6} E{print_bed_max[1] / 6 * 0.24} F3000";
        return strokes == [high, low, back_low, back_high, high, low];
    }
    let Some(distance) = axis(strokes[0], 'X') else {
        return false;
    };
    distance > 0.
        && axis(travel, 'X') > Some(0.)
        && (movement(travel, "G1", "XF")
            || (movement(travel, "G1", "XYF") && axis(travel, 'Y') == Some(0.)))
        && strokes.iter().enumerate().all(|(i, line)| {
            movement(line, "G1", "XEF")
                && axis(line, 'X')
                    == Some(if matches!(i, 2 | 3) {
                        -distance
                    } else {
                        distance
                    })
        })
}

pub(super) fn path(lines: &[&str]) -> bool {
    let [
        before @ ..,
        lift,
        travel,
        lower,
        a,
        b,
        step,
        c,
        d,
        next,
        e,
        f,
        finish,
        "M400",
    ] = lines
    else {
        return false;
    };
    prefix(before)
        && movement(lift, "G1", "RZF")
        && movement(finish, "G1", "RZF")
        && axis(finish, 'Z') > Some(0.)
        && axis(lift, 'Z') == Some(5.)
        && super::descent(lower)
        && [step, next]
            .into_iter()
            .all(|s| movement(s, "G1", "YEF") && axis(s, 'Y') == Some(1.))
        && passes(travel, [a, b, c, d, e, f])
}
