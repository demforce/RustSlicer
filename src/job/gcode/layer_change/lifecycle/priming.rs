//! Single-tool priming sequences in the simulated machine start hook.
//! Check both the normalized template and the branch selected for this job.

use super::linear;
mod factory;
mod offsets;
mod qidi;
pub(super) use qidi::HEIGHT;
mod relative;
mod thermal;

pub(super) fn commands(text: &str) -> impl Iterator<Item = &str> + Clone {
    text.lines().filter_map(|line| {
        let cmd = line.split(';').next()?.trim();
        (!cmd.is_empty() && !cmd.starts_with("M117 ") && !cmd.starts_with("M118 ")).then_some(cmd)
    })
}

// Only accept these firmware-homed paths as complete sequences. Command
// arguments still pass through the typed macro, heater and movement parsers.
fn firmware(commands: &[&str]) -> Option<bool> {
    // Custom profiles wait for both temperatures and then home.
    // re3D also sets the feed without changing the nozzle position.
    // Validate the same sequence before and after template evaluation.
    if let [bed, nozzle, "G28", "G92 E0"] = commands
        && bed.starts_with("M190 S")
        && nozzle.starts_with("M109 S")
    {
        return Some(true);
    }
    if commands
        .iter()
        .any(|cmd| matches!(*cmd, "G1 F18000" | "G4 S0"))
    {
        let [
            "M83",
            "G28",
            bed,
            wait,
            "T{initial_tool}" | "T0",
            heating @ ..,
            "G1 F18000",
            "G4 S0",
            "G92 E0",
        ] = commands
        else {
            return None;
        };
        let (pre, target, preheat, hot) = match heating {
            [
                "{if is_extruder_used[initial_tool]}",
                preheat,
                hot,
                "{endif}",
            ] => (
                "M104 T{initial_tool} S",
                "M109 T{initial_tool} S",
                preheat,
                hot,
            ),
            [preheat, hot] => ("M104 T0 S", "M109 T0 S", preheat, hot),
            _ => return None,
        };
        return (bed.starts_with("M140 S")
            && wait.starts_with("M190 S")
            && preheat.starts_with(pre)
            && hot.starts_with(target))
        .then_some(true);
    }
    if let [
        "M107",
        bed,
        preheat,
        wait,
        "G28",
        "G90",
        "T[initial_tool]" | "T0",
    ] = commands
    {
        // FELIX homes without an explicit purge after the two heater waits.
        return (bed.starts_with("M190 S")
            && preheat.starts_with("M104 T0 S")
            && wait.starts_with("M109 T0 S"))
        .then_some(true);
    }
    if let [
        "G90",
        "G1 X0 Y0 F8000",
        bed,
        nozzle,
        bed_wait,
        nozzle_wait,
        "START_PRINT",
        "M400",
        "G90",
        "M83",
        moves @ ..,
    ] = commands
    {
        // Sovol common startup positions XY before enabling relative E.
        return (bed.starts_with("M140 S")
            && nozzle.starts_with("M104 S")
            && bed_wait.starts_with("M190 S")
            && nozzle_wait.starts_with("M109 S")
            && moves
                .iter()
                .all(|l| l.starts_with("G1 ") || matches!(*l, "G90" | "M83" | "M400"))
            && moves.iter().any(|l| l.starts_with("G1 E")))
        .then_some(true);
    }
    if commands.contains(&"START_GCODE") {
        // Guider4 waits for both heaters and uses relative E. Only some
        // nozzle profiles explicitly select the first tool after purging.
        let ["START_GCODE", bed, nozzle, "G90", "M83", moves @ ..] = commands else {
            return None;
        };
        let moves = match moves {
            [moves @ .., "T[initial_no_support_extruder]" | "T0"] => moves,
            moves => moves,
        };
        return (bed.starts_with("M190 S")
            && nozzle.starts_with("M109 S")
            && moves.iter().all(|cmd| cmd.starts_with("G1 "))
            && moves
                .iter()
                .any(|cmd| cmd.split_ascii_whitespace().any(|w| w.starts_with('E'))))
        .then_some(true);
    }
    if commands
        .iter()
        .any(|cmd| matches!(*cmd, "IDEX_COPY" | "IDEX_MIRROR"))
    {
        let ["G28", "IDEX_COPY" | "IDEX_MIRROR", start] = commands else {
            return None;
        };
        let mut words = start.split_ascii_whitespace();
        if words.next()? != "START_PRINT" {
            return None;
        }
        // RatRig requires the two pairs of nozzle temperatures, including
        // the fallback slot, and an unambiguous initial tool.
        for key in [
            "EXTRUDER_TEMP",
            "EXTRUDER_OTHER_LAYER_TEMP",
            "BED_TEMP",
            "INITIAL_TOOL",
            "TOTAL_LAYER_COUNT",
            "X0",
            "Y0",
            "X1",
            "Y1",
        ] {
            let (name, value) = words.next()?.split_once('=')?;
            if name != key || (key.starts_with("EXTRUDER") && !value.contains(',')) {
                return None;
            }
        }
        return words.next().is_none().then_some(true);
    }
    let commands = commands
        .strip_prefix(&["M140 S0", "M104 S0"])
        .unwrap_or(commands);
    let [
        start,
        "T[initial_no_support_extruder]" | "T0",
        a,
        b,
        "G1 Z3 F600",
        "M83",
        rest @ ..,
    ] = commands
    else {
        return Some(false);
    };
    let mut args = start.split_ascii_whitespace();
    if args.next()? != "START_PRINT" || args.clone().count() != 2 {
        return Some(false);
    }
    let target = args.next()?.strip_prefix("EXTRUDER_TEMP=")?;
    if !args.next()?.starts_with("BED_TEMP=") {
        return None;
    }
    let heater = match (*a, *b) {
        ("M204 S2000", heater) | (heater, "M204 S2000") => heater,
        _ => return Some(false),
    };
    let Some(temp) = heater
        .strip_prefix("M109 S")
        .or_else(|| heater.strip_prefix("M104 S"))
    else {
        return Some(false);
    };
    if temp != target
        || (temp != "[nozzle_temperature_initial_layer]"
            && !temp.parse::<u16>().is_ok_and(|t| t > 0))
    {
        return None;
    }
    if let [
        "G1 X20 Y-1 F30000",
        "G1 Z0.3 F1200",
        strip @ ..,
        "G91",
        qidi::RELATIVE_WIPE,
        "G1 X4",
        "G92 E0",
        "G1 Z1 F1200",
    ] = rest
    {
        return (heater.starts_with("M109 S") && qidi::strip(strip, "G1", 100, 10)).then_some(true);
    }
    // Creality K1 only resets the extruder and lowers Z. K2 and Hi
    // additionally purge with relative E before resetting it.
    let [moves @ .., "G92 E0", "G1 Z1 F600"] = rest else {
        return None;
    };
    moves
        .iter()
        .all(|cmd| cmd.starts_with("G1 "))
        .then_some(true)
}

// These vibration tests and the lift before homing are one factory
// sequence. Neither the individual M codes nor an arbitrary pre-home
// travel are valid in isolation.
const CALIBRATION: [&str; 12] = [
    "G0 Z20 F9000",
    "G92 E0",
    "G28",
    "M970 Q1 A10 B10 C130 K0",
    "M970 Q1 A10 B131 C250 K1",
    "M974 Q1 S1 P0",
    "M970 Q0 A10 B10 C130 H20 K0",
    "M970 Q0 A10 B131 C250 K1",
    "M974 Q0 S1 P0",
    "M220 S100",
    "M221 S100",
    "G29",
];

// Wanhao's power-loss state is a fixed prelude. The simulator preserves
// these lines without reading a file or persisting any firmware variable.
const RECOVERY: [&str; 3] = [
    "G31",
    "save_last_file",
    "SAVE_VARIABLE VARIABLE=was_interrupted VALUE=True",
];
const ADAPTIVE: &str = "BED_MESH_CALIBRATE ADAPTIVE=1 ADAPTIVE_MARGIN=5";

// These descents require a preceding 5 mm lift in the relative path.
pub(super) fn descent(line: &str) -> bool {
    matches!(
        line,
        thermal::DESCENT | "G1 Z-5 F600" | "G1 Z-5.000 F600" | "G1 Z-4.800 F600"
    )
}

pub(super) fn wipe(cmd: &str) -> bool {
    matches!(cmd, qidi::ABSOLUTE_WIPE | qidi::RELATIVE_WIPE)
}

// FELIX Food Twin enables the second head in firmware. Both targets
// must match, even in a branch that is skipped for this print.
fn twin(lines: &[&str]) -> bool {
    let [
        "M280 S1",
        warm @ ..,
        "G28",
        "G90",
        "M82",
        "M107",
        "G1 X10 Y10 Z10 F6000",
        "M400",
        "G92 E0",
        prime,
        "G92 E0",
        approach,
        extrude,
        "G92 E0",
    ] = lines
    else {
        return false;
    };
    if !qidi::shape(prime, "G1", "EF")
        || !qidi::shape(approach, "G1", "XYZF")
        || !qidi::shape(extrude, "G1", "XYEF")
    {
        return false;
    }
    let warm = match warm {
        [
            "{if bed_temperature_initial_layer_single>0}",
            "M190 S[bed_temperature_initial_layer_single]",
            "{endif}",
            tail @ ..,
        ] => tail,
        [bed, tail @ ..] if bed.starts_with("M190 S") => tail,
        other => other,
    };
    match warm {
        [] => true,
        [
            "{if nozzle_temperature[0]>0}",
            "M104 S{nozzle_temperature[0]} T0",
            "M104 S{nozzle_temperature[0]} T1",
            "{endif}",
        ] => true,
        [a, b] => a.strip_suffix(" T0").is_some_and(|target| {
            b.strip_suffix(" T1") == Some(target) && factory::nozzle(target, "M104 S")
        }),
        _ => false,
    }
}

// None is an incomplete sequence. Some(false) is an ordinary non-motion hook.
pub(super) fn sequence(text: &str) -> Option<bool> {
    let lines = commands(text).collect::<Vec<_>>();
    if lines.iter().any(|cmd| thermal::specific(cmd)) {
        return thermal::path(&lines).then_some(true);
    }
    if lines.iter().any(|cmd| {
        matches!(
            *cmd,
            "G4 P3000" | HEIGHT | "SET_PRINT_STATS_INFO CURRENT_LAYER=1"
        ) || cmd.starts_with("PRINT_START ")
            && (cmd.contains(" HOTEND=")
                || cmd.contains(" CHAMBER_MIN_TEMP=")
                || cmd.contains(" EXTRUDER=[initial_no_support_extruder]"))
    }) {
        return qidi::path(&lines).then_some(true);
    }
    if lines.iter().any(|cmd| wipe(cmd)) {
        // The only non-Qidi wipe is the Ender-3 V4 calibration strip.
        let [
            "M140 S0",
            "M104 S0",
            start,
            ..,
            "G91",
            qidi::RELATIVE_WIPE,
            "G1 X4",
            "G92 E0",
            "G1 Z1 F1200",
        ] = lines.as_slice()
        else {
            return None;
        };
        return (start.starts_with("START_PRINT EXTRUDER_TEMP=") && firmware(&lines)?)
            .then_some(true);
    }
    if lines.contains(&"M280 S1")
        || lines
            .iter()
            .any(|cmd| cmd.starts_with("M104 S") && cmd.ends_with(" T1") && *cmd != "M104 S0 T1")
    {
        return twin(&lines).then_some(true);
    }
    if lines.contains(&"M4899 T3") {
        return matches!(lines.as_slice(),["M4899 T3","M104 S150",bed,wait,"G28"] if bed.starts_with("M190 S") && factory::nozzle(wait,"M109 S")).then_some(true);
    }
    if lines.iter().any(|cmd| offsets::specific(cmd)) {
        return offsets::path(&lines).then_some(true);
    }
    if lines.iter().any(|cmd| cmd.starts_with("M98 ")) {
        return matches!(lines.as_slice(),["M104 S0","M190 S0",call] if call.starts_with("M98 P\"start_print.g\" A")).then_some(true);
    }
    if factory::path(&lines) || relative::path(&lines) {
        return Some(true);
    }
    if lines.iter().any(|cmd| {
        matches!(*cmd, "G90 E0" | "G4 P200" | "G4 P1000" | "Z_TILT_ADJUST")
            || cmd.starts_with("G1 Z-")
            || cmd.contains("X-{")
            || linear::negative_origin(cmd)
    }) {
        return None;
    }
    if !lines
        .iter()
        .any(|cmd| *cmd != "G1 F18000" && linear::feed_only(cmd))
        && firmware(&lines)?
    {
        return Some(true);
    }
    let mut commands = lines.iter().copied().peekable();
    let load_mesh = commands.peek() == Some(&"BED_MESH_PROFILE LOAD=default");
    if load_mesh && !matches!(lines.as_slice(), [_, bed, "G28", ..] if bed.starts_with("M190 S")) {
        return None;
    }
    // MK3S checks the model, nozzle and firmware version before homing.
    // The diameter is interpolated from the selected nozzle, never a
    // free-form string. Require the same prefix after rendering.
    let mk3 = matches!(lines.as_slice(), ["M862.3 P \"MK3S\"", nozzle, "M115 U3.13.0", "G90", "M83", ..]
        if nozzle.strip_prefix("M862.1 P").is_some_and(|s| s=="[nozzle_diameter]" ||
            s.parse::<f64>().is_ok_and(|n| n.is_finite() && n>0.)));
    if mk3 {
        commands.nth(2);
    }
    let calibration = commands.clone().take(CALIBRATION.len()).eq(CALIBRATION);
    if calibration {
        commands.nth(CALIBRATION.len() - 1);
    }
    let recovery = commands.clone().take(RECOVERY.len()).eq(RECOVERY);
    if recovery {
        if calibration {
            return None;
        }
        commands.nth(RECOVERY.len() - 1);
    }
    let mut custom_leveling = false;
    let mut fan_check = false;
    let mut adaptive = false;
    let mut homed = calibration;
    let mut rehomed = false;
    let mut previous = ["", ""];
    let mut position = [None; 2];
    let mut moved = false;
    let mut absolute = false;
    let mut relative_e = false;
    let mut hot = false;
    let mut lamp = false;
    let mut mesh_limits = false;
    let mut primed = false;
    while let Some(cmd) = commands.next() {
        let mut words = cmd.split_whitespace();
        match words.next() {
            Some("M355") if cmd == "M355 S1" => {
                if lamp
                    || !homed
                    || moved
                    || !previous[1].starts_with("M190 S")
                    || !commands.peek()?.starts_with("M109 S")
                {
                    return None;
                }
                lamp = true;
            }
            Some("M557") => {
                if mesh_limits
                    || homed
                    || moved
                    || !hot
                    || !absolute
                    || !relative_e
                    || commands.peek() != Some(&"G28")
                {
                    return None;
                }
                mesh_limits = true;
            }
            Some("G5") => {
                if !homed || !hot || !primed || previous[1] != "G92 E0" || commands.peek().is_some()
                {
                    return None;
                }
            }
            Some("M280") => return None,
            Some("M900") if cmd.starts_with("M900 W") => {
                if homed || moved || !absolute || !relative_e || commands.next()? != "M200 D0" {
                    return None;
                }
            }
            Some("M200") => return None,
            Some("@BEDLEVELVISUALIZER")
                if !homed || !hot || primed || commands.peek() != Some(&"G29") =>
            {
                return None;
            }
            Some("BED_MESH_PROFILE") if load_mesh && previous == ["", ""] => (),
            Some("M107") if cmd == "M107 P0" => {
                if fan_check
                    || !homed
                    || !hot
                    || moved
                    || commands.next()? != "M107 P1"
                    || commands.next()? != "M2012 P8 S1 F100"
                {
                    return None;
                }
                fan_check = true;
            }
            Some("M107") if cmd == "M107 P1" => return None,
            Some("M2012" | "BED_MESH_PROFILE" | "M862.1" | "M115" | "G80") => return None,
            Some("M862.3") if cmd != "M862.3 P \"MINI\"" => return None,
            Some("G28") if cmd == "G28 W" => {
                if !mk3 || !hot || homed || moved || commands.next()? != "G80" {
                    return None;
                }
                homed = true;
                custom_leveling = true;
            }
            Some("G1") if linear::feed_only(cmd) => {
                if !homed || !hot || !primed || previous[1] != "G92 E0" || commands.peek().is_some()
                {
                    return None;
                }
            }
            Some("G90") => absolute = true,
            Some("M83") => relative_e = true,
            Some("M82") => relative_e = false,
            Some("M109") => hot = true,
            Some("M970" | "M974" | "G31" | "save_last_file" | "SAVE_VARIABLE") => return None,
            Some("G91") if recovery && !homed && !moved => {
                if commands.next()? != "G28" || commands.next()? != "G90" {
                    return None;
                }
                homed = true;
                absolute = true;
            }
            Some("BED_MESH_CALIBRATE") if cmd == ADAPTIVE => {
                if !homed || !absolute || !hot || !moved || primed || adaptive {
                    return None;
                }
                adaptive = true;
            }
            Some("G91") => {
                // A relative lift is only permitted in a balanced pair just
                // before homing. Never leave XYZ relative for the first layer.
                if moved
                    || homed
                    || super::linear::first_lift(commands.next()?).is_none()
                    || commands.next()? != "G90"
                {
                    return None;
                }
                // Wanhao deploys the probe between the initial lift and homing.
                if commands.peek() == Some(&"M280 P0 S160") {
                    commands.next();
                    if !relative_e
                        || !previous[1].starts_with("M104 S")
                        || !commands.clone().take(2).eq(["G28", "M420 S1"])
                    {
                        return None;
                    }
                }
                if commands.peek()? != &"G28" {
                    return None;
                }
                absolute = true;
            }
            Some("G29" | "M420" | "BED_MESH_CALIBRATE") if !homed || primed => return None,
            Some("G34") if !homed || primed || commands.peek()? != &"G29" => return None,
            Some("QUAD_GANTRY_LEVEL") => {
                if !homed
                    || moved
                    || rehomed
                    || commands.next()? != "G28"
                    || commands.next()? != "BED_MESH_CALIBRATE"
                {
                    return None;
                }
                rehomed = true;
            }
            Some("G28") if cmd == "G28 Z" => {
                if !homed || primed || rehomed || commands.peek()? != &"G29" {
                    return None;
                }
                rehomed = true;
            }
            // Sovol Zero rehomes once immediately after the firmware macro.
            Some("G28") if !moved && !rehomed && previous == ["G28", "START_PRINT"] => {
                rehomed = true
            }
            Some("G28") if homed || moved || recovery => return None,
            Some("G28") => homed = true,
            Some(kind @ ("G2" | "G3")) => {
                if !homed || !hot || !absolute {
                    return None;
                }
                let ([x, y], r) = super::linear::purge_arc(cmd)?;
                crate::job::gcode::RadiusArc::new(
                    [x - position[0]?, y - position[1]?],
                    r,
                    kind == "G3",
                )?;
                position = [Some(x), Some(y)];
                moved = true;
                primed = true;
            }
            // Sidewinder lifts Z in absolute mode immediately before homing.
            Some("G1")
                if cmd == "G1 Z3 F3000"
                    && !moved
                    && !homed
                    && absolute
                    && relative_e
                    && previous[0].starts_with("M190 S")
                    && previous[1].starts_with("M104 S")
                    && commands.peek() == Some(&"G28") => {}
            Some("G0" | "G1") => {
                if absolute {
                    super::linear::approach(cmd, &mut position);
                }
                // Some printers home in firmware. Without an explicit G28,
                // accept only an absolute sequence with a warmed, relative
                // purge, never an isolated travel command.
                if !(homed || absolute && relative_e) {
                    return None;
                }
                if words.any(|w| w.starts_with('E')) {
                    if (!homed || load_mesh || mk3) && !hot {
                        return None;
                    }
                    primed = true;
                }
                moved = true;
            }
            _ => {}
        }
        previous = [previous[1], cmd];
    }
    if (lamp || mesh_limits) && !(primed && hot) {
        return None;
    }
    if (mk3 && !custom_leveling) || ((load_mesh || fan_check || mk3) && !(primed && hot)) {
        return None;
    }
    if (recovery && (!adaptive || !primed)) || homed && !moved || moved && !homed && !primed {
        return None;
    }
    Some(moved)
}

pub(super) fn fixed(cmd: &str) -> bool {
    // G0/G1 are handled by the typed axis parser before this check.
    thermal::fixed(cmd)
        || offsets::fixed(cmd)
        || CALIBRATION.contains(&cmd)
        || RECOVERY.contains(&cmd)
        || cmd == ADAPTIVE
        || matches!(
            cmd,
            "SET_PRINT_STATS_INFO TOTAL_LAYER=[total_layer_count]"
                | "START_GCODE"
                | "IDEX_COPY"
                | "IDEX_MIRROR"
                | "G21"
                | "G28 Z"
                | "G28 W"
                | "G80"
                | "M862.3 P \"MK3S\""
                | "M862.1 P[nozzle_diameter]"
                | "M115 U3.13.0"
                | "G4 P200"
                | "G4 P1000"
                | "Z_TILT_ADJUST"
                | "G29 S12000"
                | "G29   bed leveling"
                | "G5"
                | "M280 P0 S160"
                | "M280 S1"
                | "M4899 T3"
                | "G4 P3000"
                | "SET_PRINT_STATS_INFO CURRENT_LAYER=1"
                | "M355 S1"
                | "M557 P5 X{adaptive_bed_mesh_min[0]}:{adaptive_bed_mesh_max[0]} Y{adaptive_bed_mesh_min[1]}:{adaptive_bed_mesh_max[1]}"
                | "M200 D0"
                | "@BEDLEVELVISUALIZER"
                | "M900 W[line_width] H[layer_height] D[filament_diameter]"
                | "M107 P0"
                | "M107 P1"
                | "M2012 P8 S1 F100"
                | "BED_MESH_PROFILE LOAD=default"
                | "G90 E0"
                | "G91"
                | "G34"
                | "M862.3 P \"MINI\""
                | "M109 R170"
                | "M204 T1250"
                | "M204 T[machine_max_acceleration_travel]"
                | "M221 S95"
                | "M420 S0"
                | "M420 S1"
                | "M420 S1 Z3"
                | "QUAD_GANTRY_LEVEL"
                | "BED_MESH_CALIBRATE"
                | "M300 S1318 P266"
                | "G4 S0.1"
                | "G4 S0.5"
                | "G92 E0.0"
                | "G4 S10"
                | "G4 S30"
                | "M107 T0"
                | "M106 P101 S0"
                | "M300 P350"
                | "M300 S2500 P1000"
                | "M204 S2000"
                | "M204 S[machine_max_acceleration_extruding] T[machine_max_acceleration_retracting]"
                | "M204 P[machine_max_acceleration_extruding] R[machine_max_acceleration_retracting] T[machine_max_acceleration_travel]"
        )
}

// Ordinary startup hooks run after the generated modes. Priming scripts
// instead select their own modes before the job preamble.
pub(super) fn check(text: &str, relative: bool) -> Result<bool, String> {
    let moves = sequence(text).ok_or("machine_start_gcode: sequenza di avvio incompleta")?;
    let conflict = if relative { "M82" } else { "M83" };
    if !moves
        && text
            .lines()
            .any(|line| line.split(';').next().is_some_and(|s| s.trim() == conflict))
    {
        return Err(format!(
            "machine_start_gcode: {conflict} incompatibile con la modalità di estrusione"
        ));
    }
    Ok(moves)
}
