//! Typed, terminal parking commands for simulation. These are emitted only
//! after the last object. No parking move feeds back into the path planner.
use std::fmt::Write;

// The initial logical filament is current at layer_z=0. Creality
// parks only on a later change. Validate both branches of the guarded
// block before folding it away in single-filament jobs.
pub(super) fn later_filament(input: &mut std::str::Lines<'_>) -> Option<()> {
    for expected in [
        "{if (layer_z +0.4  < printable_height) }",
        "G2 Z{layer_z  + 0.4} I0.86 J0.86 P1 F10000",
        "G1 X205 Y345 F20000",
        "G1 Z{layer_z } F1200",
        "{else}",
        "G1 X205 Y345 F20000",
        "{endif}",
        "{endif}",
    ] {
        let actual = input.next()?.trim();
        if actual != expected
            && !(expected.starts_with("G2 ")
                && actual.strip_prefix(expected)?.trim_start()
                    == "; spiral lift a little from second lift")
        {
            return None;
        }
    }
    Some(())
}

const HOME_ENDS: &[&[&str]] = &[
    &[
        "G162 Z F1800",
        "G28 X Y",
        "M132 X Y A B",
        "M652",
        "G91",
        "M18",
    ],
    &["G162 Z F600", "G162 X Y F2000", "M84"],
    &["G28 X0 Y0", "M132 X Y Z A", "G91", "M18"],
];

const END_MACRO: &str = r#"M98 P"0:/sys/meltingplot/print_end""#;

// The Mini parks with E set to five before the move to E0. Its
// following E5 is an absolute restore or a relative prime, depending
// on the job mode. Only the complete shutdown may set this origin.
const MINI: &[&str] = &[
    "M400",
    "M104 S0",
    "M140 S0",
    "M107",
    "G92 E5",
    "G1 X5 Y5 Z158 E0 F10000",
    "G1 E5",
    "M77",
    "G1 X145 F1000",
    "G1 Y175 F1000",
    "M84",
    "G90",
];

// A positive E word is allowed only as the exact repayment of both
// relative retractions. No absolute positive targets are allowed.
const REPRIME: &[&str] = &[
    "M400",
    "M140 S0",
    "M104 S0",
    "M107",
    "G91",
    "G1 E-1 F300",
    "G1 Z20 E-5 X-20 Y-20 F3000",
    "G1 E6",
    "G90",
    "G1 Y280 F3000",
    "M77",
    "M84",
    "G90",
];

pub(super) fn fixed(cmd: &str) -> bool {
    matches!(
        cmd,
        END_MACRO
            | "G1 E6"
            | "G92 E5"
            | "G1 E5"
            | "T-1"
            | "G27 P2"
            | "M140 S0 T0"
            | "M18 S180"
            | "M18 X Y E"
            | "M18 S36000"
            | "SET_PRINT_MAIN_STATUS MAIN_STATUS=print_end"
            | "DISABLE_BOX_HEATER"
            | "DISABLE_ALL_SENSOR"
            | "BUFFER_MONITORING ENABLE=0"
            | "UNLOAD_FILAMENT T=[current_extruder]"
            | "M702"
            | "M569 S1 X Y"
            | "M107 P3"
            | "M107 P5"
            | "M200 D0"
            | "M150 P0"
            | "M85 S0"
            | "M204 S3000"
            | "M82"
            | "M84 X Y Z E"
            | "G21"
            | "SET_VELOCITY_LIMIT ACCEL_TO_DECEL=4000"
            | "SET_VELOCITY_LIMIT VELOCITY=500"
            | "SET_VELOCITY_LIMIT ACCEL=6000"
            | "SET_VELOCITY_LIMIT MINIMUM_CRUISE_RATIO=0.2"
            | "SET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY=5"
            | "G1 F12000"
            | "T0"
            | "M104 T1 S0"
            | "M907 E538"
            | "G28 X0 F3000"
            | "M300 S1318 P266"
            | "TIMELAPSE_TAKE_FRAME"
            | "G4 P10000"
    ) || HOME_ENDS.iter().any(|tail| tail.contains(&cmd))
}

// Keep offset recall and homing together. Check the original template
// as well as the actual branch so a guard cannot split a firmware sequence.
pub(super) fn sequence(text: &str) -> Option<Vec<&str>> {
    let cmds = super::priming::commands(text).collect::<Vec<_>>();
    // Vyper keeps a bare G1 when there is no vertical clearance. Require
    // both branches on input and the complete shutdown after rendering.
    if cmds.contains(&"G1")
        && !matches!(cmds.as_slice(),
        ["G4", "G92 E0", lift @ .., "M104 S0", "M140 S0", "M107", "G1 X0 Y200 F3000", "M84"]
        if matches!(lift, ["G1"] | ["{if max_layer_z < printable_height}",
            "G1 Z{z_offset+min(max_layer_z+30, printable_height)}", "{else}", "G1", "{endif}"]))
    {
        return None;
    }
    if (cmds.contains(&"G92 E5") || cmds.contains(&"G1 E5")) && cmds != MINI {
        return None;
    }
    if cmds.contains(&"G1 E6") && cmds != REPRIME {
        return None;
    }
    // RepRap deselects the tool only after the final move, immediately
    // before shutting down the heaters, fan and motors.
    if cmds.contains(&"T-1")
        && cmds
            != [
                "G92 E1",
                "G1 E-5 F900",
                "G1 X5 Y369 F15000",
                "G1 Z400 F6000",
                "T-1",
                "M104 S0",
                "M104 S0",
                "M140 S0",
                "M107",
                "M84",
            ]
    {
        return None;
    }
    if cmds.contains(&END_MACRO) {
        let ["G90", lift, END_MACRO] = cmds.as_slice() else {
            return None;
        };
        let z = lift.strip_prefix("G1 Z")?.strip_suffix(" F600")?;
        if z != "{min(max_layer_z + 5, printable_height)}"
            && !super::linear::literal_number(z)
                .is_some_and(|n| super::linear::valid('Z', n, false))
        {
            return None;
        }
    }
    let prefix = HOME_ENDS
        .iter()
        .find_map(|tail| cmds.strip_suffix(*tail))
        .unwrap_or(&cmds);
    let mut box_off = false;
    let mut sensors_off = false;
    let mut unloaded = false;
    for (i, &cmd) in prefix.iter().enumerate() {
        match cmd {
            "M132 X Y A B" | "M132 X Y Z A" | "M652" | "G162 Z F1800" | "G162 Z F600"
            | "G162 X Y F2000" => return None,
            "M82" if !(i > 0 && cmds[i - 1] == "M84" && i + 1 == cmds.len()) => return None,
            "TIMELAPSE_TAKE_FRAME" if i == 0 || cmds[i - 1] != "M400" => return None,
            "G28 X0 F3000" if cmds[i + 1..] != ["M84"] => return None,
            "G1 F12000" if !cmds[i + 1..].starts_with(&["G1 X44", "G1 Y270"]) => return None,
            "SET_PRINT_MAIN_STATUS MAIN_STATUS=print_end" if i != 0 => return None,
            "DISABLE_BOX_HEATER" if !box_off => box_off = true,
            "BUFFER_MONITORING ENABLE=0" if box_off && !sensors_off => (),
            "DISABLE_ALL_SENSOR" if box_off && !sensors_off => sensors_off = true,
            "UNLOAD_FILAMENT T=[current_extruder]" | "UNLOAD_FILAMENT T=0"
                if sensors_off && !unloaded =>
            {
                unloaded = true
            }
            "DISABLE_BOX_HEATER"
            | "DISABLE_ALL_SENSOR"
            | "BUFFER_MONITORING ENABLE=0"
            | "UNLOAD_FILAMENT T=[current_extruder]"
            | "UNLOAD_FILAMENT T=0" => return None,
            _ => (),
        }
    }
    (box_off == unloaded).then_some(cmds)
}

// Expand an optional Z word into two commands. Both arms must pass the
// normal movement parser, even when the condition is constant.
pub(super) fn expand(line: &str, out: &mut String) -> Option<bool> {
    if let Some((prefix, after)) = line.split_once("{if ")
        && matches!(prefix, "G1" | "G1 X0")
    {
        let (condition, after) = after.split_once('}')?;
        let (z, tail) = after.split_once("{endif}")?;
        if !z.starts_with(" Z") || z.contains(';') || !tail.starts_with(' ') {
            return None;
        }
        writeln!(
            out,
            "{{if {condition}}}\n{prefix}{z}{tail}\n{{else}}\n{prefix}{tail}\n{{endif}}"
        )
        .ok()?;
        return Some(true);
    }
    // Vendor files put the end of the guard either before or after a
    // comment. A suffix outside the guard must survive both branches.
    if let Some(after) = line.strip_prefix("{if ") {
        let (test, body) = after.split_once('}')?;
        if matches!(
            body.split_ascii_whitespace().next(),
            Some("G0" | "G1" | "M907")
        ) && let Some((movement, tail)) = body.split_once("{endif}")
        {
            if let Some((yes, no)) = movement.split_once("{else}") {
                if !(tail.is_empty() || tail.trim_start().starts_with(';'))
                    || movement.contains(';')
                    || !matches!(no.split_ascii_whitespace().next(), Some("G0" | "G1"))
                {
                    return None;
                }
                writeln!(
                    out,
                    "{{if {test}}}\n{yes}{tail}\n{{else}}\n{no}{tail}\n{{endif}}"
                )
                .ok()?;
            } else if tail.is_empty() {
                writeln!(out, "{{if {test}}}\n{movement}\n{{endif}}").ok()?;
            } else if tail.trim_start().starts_with(';') && !movement.contains(';') {
                writeln!(
                    out,
                    "{{if {test}}}\n{movement}{tail}\n{{else}}\n{tail}\n{{endif}}"
                )
                .ok()?;
            } else {
                return None;
            }
            return Some(true);
        }
    }
    Some(false)
}

// Check only the rendered branch. In absolute extrusion mode a negative
// target would otherwise undo all previously deposited filament.
pub(super) fn check(text: &str, relative: bool, terminal_retract: bool) -> Result<(), String> {
    let commands = sequence(text).ok_or("machine_end_gcode: sequenza firmware incompleta")?;
    if commands == MINI {
        return Ok(());
    }
    // Volumic ends with an E-only retraction in G91. Anycubic returns
    // to G90 after XY homing to present the bed. Both end with M84.
    let volumic = commands.ends_with(&[
        "G91",
        "T0",
        "G1 E-1",
        "M104 T0 S0",
        "G92 E0",
        "M140 S0",
        "M84",
        "M300",
    ]);
    let present_bed =
        commands.ends_with(&["G28 X Y", "G90", "G1 Y220 F3000", "M84", "M300 S1318 P266"]);
    let mut terminal = false;
    let mut unloaded = false;
    let mut relative_xyz = false;
    let mut changed_mode = false;
    let mut moved = false;
    let mut homed = false;
    let mut motors_off = false;
    let mut relative_e = relative;
    let mut reset_e = terminal_retract && !relative;
    let mut lines = text.lines();
    let mut after_home = false;
    while let Some(line) = lines.next() {
        let mut words = line.split(';').next().unwrap().split_ascii_whitespace();
        match words.next() {
            Some(mode @ ("G90" | "G91")) => {
                changed_mode = true;
                relative_xyz = mode == "G91";
            }
            Some("M83") => {
                changed_mode = true;
                relative_e = true;
            }
            Some("G92") => reset_e = true,
            Some("M18") if words.clone().next().is_some_and(|s| s.starts_with('S')) => {
                terminal = true;
            }
            Some("M18" | "M84") => motors_off = true,
            Some("UNLOAD_FILAMENT" | "M702") => {
                if motors_off || homed || terminal || unloaded || relative_xyz {
                    return Err("machine_end_gcode: scarico fuori sequenza".into());
                }
                unloaded = true;
            }
            Some("T0") if motors_off || homed || terminal || unloaded => {
                return Err("machine_end_gcode: selezione utensile fuori sequenza".into());
            }
            Some("M200" | "M907" | "SET_VELOCITY_LIMIT") => terminal = true,
            Some("G27" | "G162") => {
                if motors_off || homed || terminal || relative_xyz {
                    return Err("machine_end_gcode: parcheggio firmware fuori sequenza".into());
                }
                // G162 Z is followed by a mandatory XY home, either G28
                // (Flashforge) or G162 (Dremel). Only the latter ends here.
                if words.next() != Some("Z") {
                    homed = true;
                }
            }
            Some("G28") => {
                // Orca processes G28 in the active coordinate mode. It
                // does not restore G90 automatically.
                if motors_off || homed || terminal {
                    return Err(
                        "machine_end_gcode: G28 richiede motori attivi e un solo ritorno all’origine"
                            .into(),
                    );
                }
                // FELIX homes X and Y in two adjacent steps after
                // returning to absolute mode. Treat them as one operation.
                if let Some(axis @ ("X" | "Y")) = words.next()
                    && words.next().is_none()
                    && (relative_xyz
                        || axis != "X"
                        || lines
                            .next()
                            .and_then(|next| next.split(';').next())
                            .map(str::trim)
                            != Some("G28 Y"))
                {
                    return Err(
                        "machine_end_gcode: G28 X e G28 Y devono essere consecutivi in G90".into(),
                    );
                }
                homed = true;
                after_home = present_bed && relative_xyz;
            }
            Some("G2" | "G3") if relative_xyz => {
                return Err("machine_end_gcode: l’elica richiede coordinate assolute".into());
            }
            Some("G0" | "G1" | "G2" | "G3") => {
                if (homed && !after_home) || motors_off || terminal {
                    return Err(
                        "machine_end_gcode: movimento dopo homing o spegnimento motori".into(),
                    );
                }
                after_home = false;
                moved = true;
                if words.any(|w| w.starts_with('E')) {
                    if unloaded {
                        return Err("machine_end_gcode: movimento E dopo lo scarico".into());
                    }
                    if !relative_xyz && !relative_e && !reset_e {
                        return Err(
                            "machine_end_gcode: prima della retrazione assoluta serve un reset di E"
                                .into(),
                        );
                    }
                    reset_e = false;
                }
            }
            _ => {}
        }
    }
    // Some delta machines park by homing alone and then release their motors.
    if homed && !moved && !motors_off {
        return Err("machine_end_gcode: dopo il solo homing disattivare i motori".into());
    }
    if changed_mode && !moved && !homed {
        return Err("machine_end_gcode: cambio di modalità senza parcheggio".into());
    }
    // UltiMaker shuts the motors down after terminal homing. There is
    // no following motion or object in this final machine hook.
    if relative_xyz && !volumic && !(homed && motors_off) {
        return Err("machine_end_gcode: dopo G91 ripristinare G90".into());
    }
    Ok(())
}
