//! Short machine starts which delegate heating or wiping to firmware.
//! Only known literal templates can introduce the extra commands. Check
//! the rendered arguments again before handing control to the first layer.
use super::linear;
use crate::temperature::Temperature;

pub(super) const DESCENT: &str = "G1 Z-40 F4000";
const CALL: &str = r#"M98 P"0:/sys/meltingplot/print_start""#;
const BED: &str = "M140 P0 S{first_layer_bed_temperature[0]}";
const ACTIVE: &str = "G10 P0 S{first_layer_temperature[0]}";
const IDLE: &str = "G10 P0 R{first_layer_temperature[0] + standby_temperature_delta} S{first_layer_temperature[0]}";
const SELECT: &str = "M568 P0 R{first_layer_temperature[0] + standby_temperature_delta} S{first_layer_temperature[0]} A2";
const LONGER: [&str; 5] = [
    "START_PRINT_PREPARE BED_TEMP=[bed_temperature_initial_layer_single]",
    "START_PURGE_WIPE TRAVEL_SPEED=[travel_speed]",
    "START_PRINT_COOL_PURGE",
    "START_PRINT_FINAL_HEAT BED_TEMP=[bed_temperature_initial_layer_single] NOZZLE_TEMP=[nozzle_temperature_initial_layer] TRAVEL_SPEED=[travel_speed]",
    "START_PRIME_LINES TRAVEL_SPEED=[travel_speed]",
];

pub(super) fn fixed(cmd: &str) -> bool {
    matches!(
        cmd,
        CALL | BED | ACTIVE | IDLE | SELECT | "NOZZLE_WIPE" | "DRAW_LINE_ONLY"
    ) || LONGER.contains(&cmd)
}

pub(super) fn specific(cmd: &str) -> bool {
    matches!(cmd, DESCENT | CALL | "NOZZLE_WIPE" | "DRAW_LINE_ONLY")
        || matches!(
            cmd.split_ascii_whitespace().next(),
            Some(
                "START_PRINT_PREPARE"
                    | "START_PURGE_WIPE"
                    | "START_PRINT_COOL_PURGE"
                    | "START_PRINT_FINAL_HEAT"
                    | "START_PRIME_LINES"
                    | "M568"
            )
        )
        || cmd.starts_with("M140 P0 ")
        || cmd.starts_with("G10 P0 ")
}

fn degrees(value: &str, max: u16) -> bool {
    value.parse::<u16>().is_ok_and(|n| n <= max)
}

fn longer(lines: &[&str]) -> Option<bool> {
    let [bed, wipe, "START_PRINT_COOL_PURGE", heat, prime] = lines else {
        return None;
    };
    let bed = bed.strip_prefix("START_PRINT_PREPARE BED_TEMP=")?;
    let travel = wipe.strip_prefix("START_PURGE_WIPE TRAVEL_SPEED=")?;
    let nozzle = heat
        .strip_prefix("START_PRINT_FINAL_HEAT BED_TEMP=")?
        .strip_prefix(bed)?
        .strip_prefix(" NOZZLE_TEMP=")?
        .strip_suffix(travel)?
        .strip_suffix(" TRAVEL_SPEED=")?;
    Some(
        degrees(bed, 300)
            && degrees(nozzle, Temperature::MAX)
            && linear::literal_number(travel).is_some_and(|n| n.is_finite() && n > 0.)
            && prime.strip_prefix("START_PRIME_LINES TRAVEL_SPEED=") == Some(travel),
    )
}

// R is a signed standby target. A negative value turns the heater off
// on RepRapFirmware. The active target S must remain nonnegative.
fn meltingplot(bed: &str, tools: &[&str]) -> Option<bool> {
    let bed = bed.strip_prefix("M140 P0 S")?;
    let (targets, active) = match tools {
        [g10] => (g10.strip_prefix("G10 P0 R")?, None),
        [g10, select] => (
            select.strip_prefix("M568 P0 R")?.strip_suffix(" A2")?,
            Some(g10.strip_prefix("G10 P0 S")?),
        ),
        _ => return None,
    };
    let (idle, hot) = targets.split_once(" S")?;
    Some(
        degrees(bed, 300)
            && degrees(hot, Temperature::MAX)
            && active.is_none_or(|t| t == hot)
            && idle.parse::<i32>().ok()?.unsigned_abs() <= u32::from(Temperature::MAX),
    )
}

pub(super) fn path(lines: &[&str]) -> bool {
    match lines {
        [bed, tools @ .., "M83", "G90", CALL] => {
            (*bed == BED && matches!(tools, [IDLE] | [ACTIVE, SELECT]))
                || meltingplot(bed, tools) == Some(true)
        }
        [
            "M140 S60",
            "M104 S140",
            wait,
            soft,
            "G28",
            "NOZZLE_WIPE",
            bed,
            hot,
            "DRAW_LINE_ONLY",
        ] => {
            let (Some(b), Some(t), Some(h)) = (
                wait.strip_prefix("M190 S"),
                soft.strip_prefix("M109 S"),
                hot.strip_prefix("M109 S"),
            ) else {
                return false;
            };
            bed.strip_prefix("M140 S") == Some(b)
                && (matches!(
                    (b, t, h),
                    (
                        "[first_layer_bed_temperature]",
                        "{temperature_vitrification[0]}",
                        "[first_layer_temperature]"
                    )
                ) || degrees(b, 300)
                    && degrees(t, Temperature::MAX)
                    && degrees(h, Temperature::MAX))
        }
        [heat, "G28", wait, "G28", "G91", DESCENT, "G90"] => {
            let Some(t) = heat.strip_prefix("M104 S") else {
                return false;
            };
            wait.strip_prefix("M109 S") == Some(t)
                && (t == "[nozzle_temperature_initial_layer]" || degrees(t, Temperature::MAX))
        }
        _ => lines == LONGER || longer(lines) == Some(true),
    }
}
