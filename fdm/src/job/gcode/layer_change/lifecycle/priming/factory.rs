//! Startup paths that rely on a controller's initial state. Never infer
//! an extra G28, temperature wait or extrusion mode. Match the shape of
//! complete wipe and purge strokes before and after template evaluation.
use super::super::linear;

pub(super) fn nozzle(cmd: &str, prefix: &str) -> bool {
    cmd.strip_prefix(prefix).is_some_and(|s| {
        matches!(
            s,
            "[nozzle_temperature_initial_layer]"
                | "[first_layer_temperature]"
                | "{first_layer_temperature[0]}"
                | "{nozzle_temperature_initial_layer[current_extruder]}"
        ) || s.parse::<u16>().is_ok_and(|t| t > 0)
    })
}

// Each move has an ordered set of axes. Coordinates and speeds are
// independent of printer size. R denotes retraction, E positive extrusion
// and 0 a return to E0. Expressions and additional axes are excluded.
pub(super) fn movement(line: &str, command: &str, axes: &str) -> bool {
    let mut words = line.split_ascii_whitespace();
    words.next() == Some(command)
        && axes.chars().all(|kind| {
            let axis = if matches!(kind, 'R' | '0') { 'E' } else { kind };
            words
                .next()
                .and_then(|w| w.strip_prefix(axis))
                .and_then(linear::literal_number)
                .is_some_and(|n| {
                    linear::valid(axis, n, true)
                        && match kind {
                            'R' => n < 0.,
                            'E' => n > 0.,
                            '0' => n == 0.,
                            _ => true,
                        }
                })
        })
        && words.next().is_none()
}

fn stroke(lines: &[&str], layout: &[&str]) -> bool {
    lines.len() == layout.len()
        && lines
            .iter()
            .zip(layout)
            .all(|(line, axes)| movement(line, "G1", axes))
}

pub(super) fn path(commands: &[&str]) -> bool {
    // Only the MagicMaker path permits a trailing feed here.
    let commands = match commands {
        [rest @ .., feed] if rest.first() == Some(&"G0 Z3 F300") && linear::feed_only(feed) => rest,
        _ => commands,
    };
    match commands {
        // MagicMaker raises Z before the heating macro and then homes.
        // Validate both the approach and the absolute extrusion strokes.
        [
            "G0 Z3 F300",
            warmup @ ..,
            start,
            "G21",
            "G90",
            "M82",
            "M107",
            "G28",
            lift,
            approach,
            "G92 E0",
            lower,
            y,
            x,
            "G92 E0",
        ] => {
            let (bed, wait) = match warmup {
                [bed, wait] => (bed, wait),
                ["G90", bed, heat, wait] if nozzle(heat, "M104 S") => (bed, wait),
                _ => return false,
            };
            bed.starts_with("M190 S")
                && nozzle(wait, "M109 S")
                && start
                    .strip_prefix("PRINT_START EXTRUDER=")
                    .and_then(|s| s.split_once(" BED="))
                    .is_some_and(|(e, b)| {
                        wait.strip_prefix("M109 S") == Some(e)
                            && bed.strip_prefix("M190 S") == Some(b)
                    })
                && movement(lift, "G0", "ZF")
                && movement(approach, "G1", "XYF")
                && movement(lower, "G0", "ZF")
                && stroke(&[y, x], &["FYE", "FXE"])
        }
        // FlyingBear re-homes only Z after adjusting the bed tilt.
        [
            bed,
            heat,
            "G28",
            "G4 P200",
            bed_wait,
            "Z_TILT_ADJUST",
            "G90",
            center,
            "G28 Z",
            edge,
            wait,
            repeat,
            "PRINT_START",
        ] => {
            bed.starts_with("M140 S")
                && nozzle(heat, "M104 S")
                && bed_wait.starts_with("M190 S")
                && bed_wait == repeat
                && nozzle(wait, "M109 S")
                && stroke(&[center, edge], &["XYF", "XYF"])
        }

        // TiQ2 uses the brush without advancing E or resetting its origin.
        ["T[initial_extruder]" | "T0", wait, wipe @ ..] if nozzle(wait, "M109 S") => {
            stroke(wipe, &["ZF", "XYF", "XYF", "YF", "YF", "YF", "YF", "X"])
        }
        // Pragostroj purges in two strokes between explicit resets of E.
        [wait, lift, approach, lower, "G92 E0", a, b, "G92 E0"] if nozzle(wait, "M109 S") => {
            stroke(
                &[lift, approach, lower, a, b],
                &["ZF", "XYF", "ZF", "XEF", "XEF"],
            )
        }
        // Qidi sets a negative origin, not a physical retraction. The
        // X-CF Pro then advances E to zero while moving in X.
        ["G28", "G92 E0", travel, bed, wait, reset] => {
            movement(travel, "G0", "XYZF")
                && linear::negative_origin(reset)
                && bed.starts_with("M190 S")
                && nozzle(wait, "M109 S")
        }
        ["G28", preheat, bed, wait, reset, travel, purge] => {
            preheat.starts_with("M140 S")
                && bed.starts_with("M190 S")
                && nozzle(wait, "M109 S")
                && linear::negative_origin(reset)
                && movement(travel, "G0", "YZF")
                && movement(purge, "G1", "X0F")
        }
        // D7500 lifts before homing without setting its own feed.
        [
            heat,
            "G91",
            "G1 Z10",
            "G90",
            "G28",
            "G1 Z10 F500",
            wait,
            "G92 E0",
            a,
            b,
            "G92 E0",
            line,
            "G92 E0",
        ] => {
            nozzle(heat, "M104 S")
                && nozzle(wait, "M109 S")
                && stroke(&[a, b, line], &["EF", "XYZF", "XZEF"])
        }
        [bed, heat, moves @ .., "G92 E0"] if bed.starts_with("M190 S") => {
            // X1 requests heating without a blocking wait. The Adventurer
            // waits explicitly. G90 E0 sets XYZ mode only, unlike G92 E0.
            let modes = moves.strip_prefix(&["G90", "M83"]);
            if let Some(purge) = modes
                && nozzle(heat, "M104 S")
                && stroke(
                    purge,
                    &[
                        "ZF", "RF", "XYF", "EF", "YXZF", "XEF", "YF", "XEF", "YXZF", "XEF", "YF",
                        "XEF",
                    ],
                )
            {
                return true;
            }
            let (lift, purge) = match modes.unwrap_or(moves) {
                [lift, "G90 E0", "M83", purge @ ..] => (lift, purge),
                [lift, purge @ ..] if modes.is_none() => (lift, purge),
                _ => return false,
            };
            nozzle(heat, if modes.is_some() { "M109 S" } else { "M104 S" })
                && stroke(&[lift], &["ZF"])
                && stroke(purge, &["RF", "EF", "XYZF", "XEF", "YEF", "XF", "YEF"])
        }
        _ => false,
    }
}
