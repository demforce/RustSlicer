//! Dremel and Flashforge recall the home offsets with M132. These
//! startup sequences have no preceding G92 XYZ, so the origins that
//! GCodeProcessor::process_M132 clears are already zero.
use super::{factory::movement, linear};

pub(super) fn fixed(cmd: &str) -> bool {
    matches!(
        cmd,
        "M132 X Y Z A"
            | "M132 X Y A B"
            | "M132 X Y Z A B"
            | "M907 X100 Y100 Z60 A100"
            | "M907 X100 Y100 Z50 A100"
            | "M108 T0"
            | "M6 T0"
            | "M7"
            | "M7 T0"
            | "M651 S255"
            | "G161 X Y F3300"
            | "G4 P2000"
            | "M104 S0 T1"
    )
}

pub(super) fn specific(cmd: &str) -> bool {
    fixed(cmd) || (cmd.ends_with(" T0") && (cmd.starts_with("M140 S") || cmd.starts_with("M900 K")))
}

fn heater(cmd: &str, prefix: &str, placeholder: &str) -> bool {
    cmd.strip_prefix(prefix)
        .is_some_and(|s| s == placeholder || s.parse::<u16>().is_ok())
}

pub(super) fn path(lines: &[&str]) -> bool {
    match lines {
        // Dremel 3D20 and 3D40 recall offsets before the approach. 3D45
        // does so only after the lift and the initial extrusion.
        [
            "G90",
            "G28",
            "M132 X Y Z A",
            lift,
            xy,
            "M6 T0",
            "M907 X100 Y100 Z60 A100",
            lower,
            "G4 P2000",
            "M108 T0",
        ] => movement(lift, "G1", "ZF") && movement(xy, "G1", "XYF") && movement(lower, "G1", "ZF"),
        [
            "G28",
            lift,
            prime,
            "M132 X Y Z A",
            "M907 X100 Y100 Z50 A100",
        ] => movement(lift, "G1", "ZF") && movement(prime, "G1", "FE"),
        [bed, nozzle, rest @ ..] => {
            let Some(temp) = nozzle.strip_suffix(" T0") else {
                return false;
            };
            if !heater(temp, "M104 S", "[nozzle_temperature_initial_layer]") {
                return false;
            }
            // Guider homes XY and recalls the two extruder axes. It
            // waits for the bed without specifying a tool on M7.
            if let [
                "M107",
                "G90",
                "G28",
                "M132 X Y A B",
                lift,
                "G161 X Y F3300",
                "M7",
                "M6 T0",
                "M651 S255",
                lower,
                "G92 E0",
                prime,
                slow,
                fast,
                raise,
                "G92 E0",
                retract,
            ] = rest
            {
                return heater(bed, "M140 S", "[bed_temperature_initial_layer_single]")
                    && movement(lift, "G1", "ZF")
                    && movement(lower, "G1", "ZF")
                    && movement(prime, "G1", "XYEF")
                    && movement(slow, "G1", "XYF")
                    && movement(fast, "G1", "XYF")
                    && movement(raise, "G1", "ZF")
                    && movement(retract, "G1", "RF");
            }
            if !bed
                .strip_suffix(" T0")
                .is_some_and(|s| heater(s, "M140 S", "[bed_temperature_initial_layer]"))
            {
                return false;
            }
            let (tail, prime) = match rest {
                ["M104 S0 T1", "M107", advance, tail @ ..] => {
                    let Some(k) = advance
                        .strip_prefix("M900 K")
                        .and_then(|s| s.strip_suffix(" T0"))
                    else {
                        return false;
                    };
                    if k != "[pressure_advance]"
                        && !linear::literal_number(k).is_some_and(|v| (0.0..=2.0).contains(&v))
                    {
                        return false;
                    }
                    (tail, true)
                }
                ["M107", tail @ ..] => (tail, false),
                _ => return false,
            };
            let [
                "G90",
                "G28",
                "M132 X Y Z A B",
                lift,
                "G161 X Y F3300",
                "M7 T0",
                "M6 T0",
                "M651 S255",
                end @ ..,
            ] = tail
            else {
                return false;
            };
            movement(lift, "G1", "ZF")
                && match end {
                    [] => !prime,
                    ["M108 T0", xy, "M106", lower, approach, purge] => {
                        prime
                            && movement(xy, "G1", "XYF")
                            && movement(lower, "G1", "ZF")
                            && movement(approach, "G1", "XYF")
                            && movement(purge, "G1", "XYEF")
                    }
                    _ => false,
                }
        }
        _ => false,
    }
}
