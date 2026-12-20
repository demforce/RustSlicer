//! Wipe paths from single-filament jobs. Admit the entire stroke pattern
//! before parsing individual axes. Neither an isolated move nor a tool
//! switch in an active branch is a valid filament hook.
use super::{Scope, priming};

const RETURN: [&str; 9] = [
    "{if layer_z==0}",
    "G1 Z{first_layer_height + 2.0}",
    "{endif}",
    "{if layer_z==0}",
    "G1 X[first_layer_print_min_0] Y[first_layer_print_min_1]",
    "{endif}",
    "{if layer_z==0}",
    "G1 Z{layer_z}",
    "{endif}",
];

const SECOND: [&str; 4] = [
    "G1 X-23 Y3 F9000",
    "G1 Y45 F9000",
    "G1 Y3 F9000",
    "G1 Y45 F9000",
];

pub(super) fn sequence(text: &str, scope: Scope) -> Option<()> {
    let commands = priming::commands(text).collect::<Vec<_>>();
    if !commands.iter().any(|cmd| {
        matches!(
            cmd.split_ascii_whitespace().next(),
            Some("G1" | "T1" | "G4")
        )
    }) {
        return Some(());
    }
    let cmds = commands.as_slice();
    if scope == Scope::First
        && let Some(wipe) = cmds.strip_suffix(&RETURN)
    {
        // TiQ8 uses two identical strokes and a 400 ms dwell.
        let wipe = wipe.strip_prefix(&[
            "M109 S{nozzle_temperature_initial_layer[current_extruder]}",
            "G1 x-12 Y-13 Z44 F4000",
            "G4 P400",
        ])?;
        let stroke = ["G1 X-55", "G1 X-13 Y-4", "G1 X-51 Y-26", "G1 X-12 Y-13"];
        return (wipe.strip_prefix(&stroke)?.strip_prefix(&stroke)? == ["G1 x-12 Y-13 F4000"])
            .then_some(());
    }
    // TiQ2 describes both tools. The nested T1 instruction requires
    // mutually exclusive tool IDs and can never be executed.
    let first = cmds.strip_prefix(&["{if current_extruder==0}"])?;
    let rest = if scope == Scope::First {
        first
            .strip_prefix(&[
                "G1 X-17 Y1 F9000",
                "G1 Y45 F9000",
                "G1 Y1 F9000",
                "G1 Y45 F9000",
            ])?
            .strip_prefix(&RETURN)?
    } else {
        first.strip_prefix(&[
            "G1 Z{layer_z+2} F900",
            "G1 X-17 Y1 F9000",
            "G1 X-17 Y45 F9000",
            "G1 Y1 F9000",
            "G1 Y45 F9000",
        ])?
    };
    let second = rest.strip_prefix(&["{endif}", "{if current_extruder==1}"])?;
    let second = if scope == Scope::Last {
        second.strip_prefix(&["{if current_extruder==0}", "T1", "{endif}"])?
    } else {
        second
    };
    (second.strip_prefix(&SECOND)? == ["{endif}"]).then_some(())
}
