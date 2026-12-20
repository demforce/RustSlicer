//! Compile a small set of printer macro signatures into simulation text.
//! Never resolve a macro body or pass arbitrary strings to a parameter.
use super::{Expr, Scope, Temperature, Token};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
pub(in crate::job::gcode::layer_change) enum Bounds {
    FirstMin,
    FirstMax,
    MeshMin,
    MeshMax,
    Count,
}

impl Bounds {
    pub(in crate::job::gcode::layer_change) fn parse(source: &str) -> Option<Token> {
        let (name, axis) = source.strip_suffix(']')?.split_once('[')?;
        let axis = match axis {
            "0" => 0,
            "1" => 1,
            _ => return None,
        };
        let field = match name {
            "adaptive_bed_mesh_min" => Self::MeshMin,
            "adaptive_bed_mesh_max" => Self::MeshMax,
            "bed_mesh_probe_count" => Self::Count,
            _ => return None,
        };
        Some(Token::Bounds(field, axis))
    }

    pub(in crate::job::gcode::layer_change) fn value(
        self,
        mesh: crate::bed::BedMesh,
        axis: usize,
    ) -> Result<f64, &'static str> {
        Ok(match self {
            Self::FirstMin => mesh.first_min[axis],
            Self::FirstMax => mesh.first_max[axis],
            _ if !mesh.usable() => return Err("griglia di sondaggio vuota"),
            Self::MeshMin => mesh.min[axis],
            Self::MeshMax => mesh.max[axis],
            Self::Count => f64::from(mesh.count[axis]),
        })
    }
}

pub(super) fn recognized(cmd: &str, scope: Scope) -> bool {
    matches!(
        (scope, cmd.split_ascii_whitespace().next()),
        (
            Scope::Start,
            Some(
                "START_PRINT"
                    | "PRINT_START"
                    | "start_print"
                    | "PRINT_START_LHS"
                    | "_SP_PRINT_START"
            )
        ) | (Scope::Finish, Some("END_PRINT" | "PRINT_END" | "end_print"))
    )
}

// One logical filament is loaded. Orca's vector lookup falls back to
// element zero for a missing second temperature. A guarded argument for
// an unused slot is omitted instead, including its keyword.
pub(super) fn compile(cmd: &str, scope: Scope, tokens: &mut Vec<Token>) -> Option<()> {
    let name = cmd.split_ascii_whitespace().next()?;
    tokens.push(Token::Text(name.into()));
    let mut rest = &cmd[name.len()..];
    let mut keys = BTreeSet::new();
    while !rest.is_empty() {
        let tail = rest.trim_start_matches([' ', '\t']);
        if tail.len() == rest.len() {
            return None;
        }
        tokens.push(Token::Text(rest[..rest.len() - tail.len()].into()));
        // LH uses a single conditional numeric argument. Keep its arms
        // fixed so neither can insert a different keyword or command.
        if name == "PRINT_START_LHS"
            && let Some(after) = tail.strip_prefix("QUIETMODE={if ")
        {
            let (test, tail) = after.split_once("}1{else}0{endif}")?;
            if !keys.insert("QUIETMODE") {
                return None;
            }
            tokens.extend([
                Token::Text("QUIETMODE=".into()),
                Token::Flag(Expr::parse(test, scope)?),
            ]);
            rest = tail;
            continue;
        }
        if let Some(after) = tail.strip_prefix("{if is_extruder_used[") {
            if scope != Scope::Start {
                return None;
            }
            let (id, after) = after.split_once("]}")?;
            let slot = id.parse::<u8>().ok()?;
            if slot >= 64 || id != slot.to_string() {
                return None;
            }
            let (key, after) = after.split_once('=')?;
            if key != format!("T{slot}_TEMP") || !keys.insert(key) {
                return None;
            }
            rest = after.strip_prefix(&format!("{{first_layer_temperature[{slot}]}}{{endif}}"))?;
            if slot == 0 {
                tokens.push(Token::Text("T0_TEMP=".into()));
                tokens.push(Token::Heater(
                    Expr::parse("first_layer_temperature", scope)?,
                    Temperature::MAX,
                ));
            }
            continue;
        }
        let end = tail.find([' ', '\t']).unwrap_or(tail.len());
        let (key, value) = tail[..end].split_once('=')?;
        if !keys.insert(key) || (keys.contains("COPY") && keys.contains("MIRROR")) {
            return None;
        }
        tokens.push(Token::Text(format!("{key}=")));
        match (name, key, value) {
            ("_SP_PRINT_START", "LANE", "[initial_tool]") => {
                tokens.push(Token::Eval(Expr::parse("initial_tool", scope)?))
            }
            ("_SP_PRINT_START", "TEMP", "[nozzle_temperature_initial_layer]")
            | ("PRINT_START_LHS", "HOTEND", "[nozzle_temperature_initial_layer]") => {
                tokens.push(Token::Heater(
                    Expr::parse("nozzle_temperature_initial_layer", scope)?,
                    Temperature::MAX,
                ))
            }
            ("PRINT_START_LHS", "AUTOMESH" | "AUTOPURGE" | "QUIETMODE", "0" | "1") => {
                tokens.push(Token::Text(value.into()))
            }
            ("PRINT_START", "HOTEND", "[nozzle_temperature_initial_layer]") => {
                tokens.push(Token::Heater(
                    Expr::parse("nozzle_temperature_initial_layer", scope)?,
                    Temperature::MAX,
                ))
            }
            ("PRINT_START", "CHAMBER_MIN_TEMP", "[chamber_minimal_temperature]") => {
                tokens.push(Token::Heater(
                    Expr::parse("chamber_minimal_temperature", scope)?,
                    Temperature::MAX,
                ))
            }
            ("PRINT_START", "EXTRUDER", "[initial_no_support_extruder]") => tokens.push(
                Token::Eval(Expr::parse("initial_no_support_extruder", scope)?),
            ),
            ("PRINT_START_LHS", "BED", _) => parameter(scope, key, value, tokens)?,
            ("_SP_PRINT_START" | "PRINT_START_LHS", _, _) => return None,
            _ => parameter(scope, key, value, tokens)?,
        }
        rest = &tail[end..];
    }
    Some(())
}

fn parameter(scope: Scope, key: &str, value: &str, tokens: &mut Vec<Token>) -> Option<()> {
    if scope == Scope::Finish && !matches!(key, "T_BED" | "T_CHAMBER" | "COOLDOWN_TIME") {
        return None;
    }
    let heater = |field, limit| Some(Token::Heater(Expr::parse(field, scope)?, limit));
    let nozzle = |field| heater(field, Temperature::MAX);
    let token = match (key, value) {
        ("COOLDOWN_TIME", n)
            if scope == Scope::Finish
                && n.bytes().all(|b| b.is_ascii_digit())
                && n.parse::<u16>().ok()? <= 3600 =>
        {
            Token::Text(n.into())
        }
        ("BED_TEMPERATURE", "[bed_temperature_initial_layer]") => {
            heater("bed_temperature_initial_layer", 300)?
        }
        ("EXTRUDER_TEMPERATURE", "[nozzle_temperature]") => nozzle("nozzle_temperature")?,
        ("EXTRUDER_TEMPERATURE_INITIAL_LAYER", "[nozzle_temperature_initial_layer]") => {
            nozzle("nozzle_temperature_initial_layer")?
        }
        ("KAMP_LEVELING", "0" | "1") => Token::Text(value.into()),
        // Preserve the vendor's misspelled PURGE_LENGHT parameter.
        (
            "PURGE_LAYER_HEIGHT"
            | "PURGE_PARKING_SPEED"
            | "PURGE_LENGHT"
            | "PURGE_SPEED"
            | "PURGE_MATERIAL_QUANTITY",
            n,
        ) if n.bytes().all(|b| b.is_ascii_digit()) && n.parse::<u16>().is_ok() => {
            Token::Text(n.into())
        }
        ("PRESSURE_ADVANCE" | "PRESSURE_ADVANCE_SMOOTH_TIME", n)
            if n.bytes().all(|b| b.is_ascii_digit() || b == b'.') =>
        {
            let limit = if key == "PRESSURE_ADVANCE" { 2. } else { 1. };
            if !(0.0..=limit).contains(&n.parse::<f64>().ok()?) {
                return None;
            }
            Token::Text(n.into())
        }
        ("MATERIAL", "[filament_type]") => Token::Keyword(Expr::parse("filament_type", scope)?),
        ("PROFILE", "[notes]") => Token::Keyword(Expr::parse("notes", scope)?),
        ("SPEED_WALL", "[initial_layer_speed]") => {
            Token::Eval(Expr::parse("initial_layer_speed", scope)?)
        }
        ("ANGLE", "[belt_slice_rotation_angle]") => {
            Token::Eval(Expr::parse("belt_slice_rotation_angle", scope)?)
        }
        ("BED", "[hot_plate_temp_initial_layer]") => heater("hot_plate_temp_initial_layer", 300)?,
        ("COPY" | "MIRROR", "0" | "1") => Token::Text(value.into()),
        (
            "INITIAL_TOOL" | "TOOL_NR",
            "[initial_tool]" | "{initial_tool}" | "[initial_extruder]" | "{initial_extruder}",
        ) => Token::Eval(Expr::parse("initial_tool", scope)?),
        ("EXTRUDER", "[initial_extruder]") => Token::Eval(Expr::parse("initial_extruder", scope)?),
        ("EXTRUDER_OTHER_LAYER_TEMP", "[nozzle_temperature]" | "{nozzle_temperature}") => {
            nozzle("nozzle_temperature")?
        }
        ("TOTAL_LAYER_COUNT", "{total_layer_count}" | "[total_layer_count]") => Token::Count,
        ("CHAMBER" | "T_CHAMBER", "[chamber_temperature]" | "{chamber_temperature}") => {
            heater("chamber_temperature", Temperature::MAX)?
        }
        ("T_BED", "[bed_temperature]" | "{bed_temperature}") => heater("bed_temperature", 300)?,
        (
            "BED" | "BED_TEMP" | "T_BED",
            "[first_layer_bed_temperature]"
            | "[bed_temperature_initial_layer]"
            | "{bed_temperature_initial_layer}"
            | "{first_layer_bed_temperature}",
        ) => heater("bed_temperature_initial_layer", 300)?,
        (
            "BED" | "BED_TEMP" | "T_BED",
            "[bed_temperature_initial_layer_single]" | "{bed_temperature_initial_layer_single}",
        ) => heater("bed_temperature_initial_layer_single", 300)?,
        (
            "EXTRUDER" | "EXTRUDER1" | "T_EXTRUDER" | "TOOL_TEMP" | "EXTRUDER_TEMP",
            "[nozzle_temperature_initial_layer]"
            | "{nozzle_temperature_initial_layer}"
            | "[first_layer_temperature]"
            | "{first_layer_temperature[0]}"
            | "{first_layer_temperature[initial_tool]}"
            | "[first_layer_temperature[initial_tool]]",
        )
        | ("EXTRUDER1", "{first_layer_temperature[1]}") => nozzle("first_layer_temperature")?,
        ("EXTRUDER_TEMP", "{first_layer_temperature[0]},{first_layer_temperature[1]}")
        | ("EXTRUDER_OTHER_LAYER_TEMP", "{temperature[0]},{temperature[1]}") => {
            let field = if key == "EXTRUDER_TEMP" {
                "first_layer_temperature"
            } else {
                "temperature"
            };
            tokens.push(nozzle(field)?);
            tokens.push(Token::Text(",".into()));
            nozzle(field)?
        }
        ("X0", "{first_layer_print_min[0]}") => Token::Bounds(Bounds::FirstMin, 0),
        ("Y0", "{first_layer_print_min[1]}") => Token::Bounds(Bounds::FirstMin, 1),
        ("X1", "{first_layer_print_max[0]}") => Token::Bounds(Bounds::FirstMax, 0),
        ("Y1", "{first_layer_print_max[1]}") => Token::Bounds(Bounds::FirstMax, 1),
        ("MESH_MIN_X", "{adaptive_bed_mesh_min[0]}")
        | ("MESH_MIN_Y", "{adaptive_bed_mesh_min[1]}")
        | ("MESH_MAX_X", "{adaptive_bed_mesh_max[0]}")
        | ("MESH_MAX_Y", "{adaptive_bed_mesh_max[1]}")
        | ("PROBE_COUNT_X", "{bed_mesh_probe_count[0]}")
        | ("PROBE_COUNT_Y", "{bed_mesh_probe_count[1]}") => {
            Bounds::parse(&value[1..value.len() - 1])?
        }
        _ => return None,
    };
    tokens.push(token);
    Some(())
}
