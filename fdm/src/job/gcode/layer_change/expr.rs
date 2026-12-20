//! Expressions for layer and extrusion role changes. Names resolve to
//! typed, read-only accessors at import time. No evaluation of source code.
use super::{Context, Scope, number, roles};
use crate::profile::details::{self, Field, Kind};
use std::fmt::Write;

#[derive(Clone, Copy, Debug)]
pub(super) enum Value<'a> {
    Int(i32),
    Float(f64),
    Bool(bool),
    Text(&'a str),
}

use Value::*;

impl Value<'_> {
    pub fn boolean(self) -> Option<bool> {
        match self {
            Bool(b) => Some(b),
            _ => None,
        }
    }

    pub fn numeric(self) -> Option<f64> {
        match self {
            Int(i) => Some(i.into()),
            Float(x) => Some(x),
            Bool(_) | Text(_) => None,
        }
    }

    pub fn write(self, out: &mut String) {
        match self {
            Text(name) => {
                // A multiline note is still one field in the message.
                for ch in name.chars() {
                    match ch {
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        _ => out.push(ch),
                    }
                }
            }
            Float(n) => number(out, n),
            Bool(b) => out.push_str(if b { "true" } else { "false" }),
            Int(i) => write!(out, "{i}").unwrap(),
        }
    }
}

type Read = for<'a> fn(&Context<'a>) -> Value<'a>;

// Only a single filament and nozzle exist. A computed index or a second
// filament would require a tool mapping which this simulator does not have.
fn accessor(name: &str, index: Option<&str>, scope: Scope) -> Option<Expr> {
    if scope == Scope::Change {
        return Some(Expr::Variable(name.into(), index.map(Into::into)));
    }
    if scope.setup() && matches!(name, "layer_num" | "layer_z" | "max_layer_z") {
        return None;
    }
    if scope.lifecycle() && name == "is_extruder_used" {
        let used = match index? {
            "initial_tool"
            | "initial_extruder"
            | "initial_no_support_extruder"
            | "current_extruder" => true,
            slot => {
                let id = slot.parse::<u8>().ok()?;
                if id >= 64 || slot != id.to_string() {
                    return None;
                }
                id == 0
            }
        };
        return Some(Expr::Constant(Bool(used)));
    }
    if scope.lifecycle() && name == "outer_wall_volumetric_speed" && index.is_none() {
        return Some(Expr::OuterFlow);
    }
    if scope.lifecycle()
        && index.is_none()
        && let Some((field, axis @ ("0" | "1"))) = name.rsplit_once('_')
        && matches!(
            field,
            "first_layer_print_min" | "first_layer_print_max" | "first_layer_print_size"
        )
    {
        return accessor(field, Some(axis), scope);
    }
    // Orca does not replay custom startup moves into the writer position.
    // Its Z coordinate at filament start and machine end includes z_offset.
    if name == "position" && matches!(scope, Scope::First | Scope::Finish) && index == Some("2") {
        return Some(Expr::Read(|c| Float(c.z + c.motion.gcode.z_offset)));
    }
    if (scope.lifecycle() || matches!(scope, Scope::Before | Scope::Layer))
        && let Some(i @ 0..=1) = index.and_then(|s| s.parse::<usize>().ok())
    {
        let field = match name {
            "print_bed_min" => Some((false, 0)),
            "print_bed_max" => Some((false, 1)),
            "print_bed_size" => Some((false, 2)),
            "first_layer_print_min" => Some((true, 0)),
            "first_layer_print_max" => Some((true, 1)),
            "first_layer_print_size" => Some((true, 2)),
            _ => None,
        };
        if let Some((first, what)) = field {
            return Some(Expr::Bounds(first, what, i));
        }
    }
    if scope.lifecycle() && name == "print_preset" && index.is_none() {
        return Some(Expr::Detail(details::field("print_settings_id")?, 0));
    }
    if let Some(field) = details::field(name)
        && field.multiple()
        && let Some(n) = index.and_then(|s| s.parse::<u8>().ok())
    {
        return Some(Expr::Detail(field, n));
    }
    if index.is_some_and(|s| {
        s != "0"
            && !(scope.lifecycle()
                && matches!(
                    s,
                    "initial_tool"
                        | "initial_extruder"
                        | "initial_no_support_extruder"
                        | "current_extruder"
                        | "filament_extruder_id"
                ))
            && (scope == Scope::Before || !matches!(s, "current_filament_id" | "current_nozzle_id"))
    }) {
        return None;
    }
    if let Some(field) = details::field(name) {
        return (field.vector || index.is_none()).then_some(Expr::Detail(field, 0));
    }
    let read: Read = match name {
        "timestamp" if scope.lifecycle() && index.is_none() => {
            |c| Text(&c.frame.unwrap().timestamp)
        }
        "year" if scope.lifecycle() && index.is_none() => |c| Int(c.frame.unwrap().stamp.year()),
        "month" if scope.lifecycle() && index.is_none() => {
            |c| Int(c.frame.unwrap().stamp.month() as i32)
        }
        "day" if scope.lifecycle() && index.is_none() => {
            |c| Int(c.frame.unwrap().stamp.day().into())
        }
        "hour" if scope.lifecycle() && index.is_none() => {
            |c| Int(c.frame.unwrap().stamp.hour().into())
        }
        "minute" if scope.lifecycle() && index.is_none() => {
            |c| Int(c.frame.unwrap().stamp.minute().into())
        }
        "second" if scope.lifecycle() && index.is_none() => {
            |c| Int(c.frame.unwrap().stamp.second().into())
        }
        "imex_mode" if index.is_none() => {
            |c| Text(c.motion.bed.head_plan().map_or("", |p| p.mode.as_str()))
        }
        "imex_mode_index" if index.is_none() => {
            |c| Int(c.motion.bed.head_plan().map_or(0, |p| p.index as i32))
        }
        "imex_mode_gcode" if index.is_none() => {
            |c| Text(c.motion.bed.head_plan().map_or("", |p| p.setup.trim()))
        }
        "current_object_idx" if index.is_none() => |c| Int(c.job.object_index as i32),
        "has_single_extruder_multi_material_priming" => |c| {
            Bool(
                c.job.tower_preview().is_some()
                    && !c.motion.details.bambu()
                    && c.motion.details.get("wipe_tower_type") == "type2"
                    && c.motion
                        .details
                        .get("single_extruder_multi_material_priming")
                        == "1",
            )
        },
        "flush_temperatures" => |c| Int(c.motion.details.flush_temperature()),
        "flush_volumetric_speeds" => |c| {
            Float(
                c.motion
                    .details
                    .flush_speed(c.motion.details.template_max_flow(c.motion.max_flow)),
            )
        },
        "filament_max_volumetric_speed" => {
            |c| Float(c.motion.details.template_max_flow(c.motion.max_flow))
        }
        "filament_vendor" => |c| Text(&c.motion.filament_vendor),
        "pressure_advance" => |c| Float(c.motion.pressure.value),
        "first_x_layer_fan_speed" => |c| Float(c.motion.cooling.auxiliary_first_speed),
        "additional_cooling_fan_speed" => |c| Int(c.motion.cooling.auxiliary_speed.into()),
        "close_additional_fan_first_x_layers" => {
            |c| Int(c.motion.cooling.auxiliary_first_layers as i32)
        }
        "additional_fan_full_speed_layer" => |c| Int(c.motion.cooling.auxiliary_full_layer as i32),
        "activate_air_filtration" => |c| Bool(c.motion.cooling.filter),
        "activate_air_filtration_during_print" => |c| Bool(c.motion.cooling.during),
        "activate_air_filtration_on_completion" => |c| Bool(c.motion.cooling.after),
        "during_print_exhaust_fan_speed_num" => {
            |c| Int((f64::from(c.motion.cooling.during_speed) / 100. * 255.) as i32)
        }
        "during_print_exhaust_fan_speed" => |c| Int(c.motion.cooling.during_speed.into()),
        "complete_print_exhaust_fan_speed" => |c| Int(c.motion.cooling.after_speed.into()),
        "close_fan_the_first_x_layers" => |c| Int(c.motion.cooling.off_layers as i32),
        "full_fan_speed_layer" => |c| Int(c.motion.cooling.full_layer as i32),
        "fan_min_speed" => |c| Float(c.motion.cooling.min),
        "fan_max_speed" => |c| Float(c.motion.cooling.max),
        "bed_temperature_initial_layer" | "first_layer_bed_temperature" => {
            |c| Int(c.motion.temperature.bed().first.into())
        }
        "bed_temperature" => |c| Int(c.motion.temperature.bed().other.into()),
        "first_layer_temperature" | "nozzle_temperature_initial_layer" => {
            |c| Int(c.motion.temperature.nozzle.first.into())
        }
        "nozzle_temperature" | "temperature" => |c| Int(c.motion.temperature.nozzle.other.into()),
        "temperature_vitrification" => |c| Int(c.motion.temperature.softening),
        "chamber_temperature" => |c| Int(c.motion.temperature.chamber.into()),
        "chamber_minimal_temperature" => |c| Int(c.motion.temperature.chamber_minimum.into()),
        "filament_diameter" if scope.lifecycle() => |c| Float(c.motion.filament_diameter),
        "nozzle_diameter_at_nozzle_id" | "nozzle_diameter" => |c| Float(c.nozzle),
        "retraction_length" if scope.lifecycle() => |c| {
            Float(
                if c.motion.layer_changes.has_retraction_length || c.motion.retraction.length > 0. {
                    c.motion.retraction.length
                } else {
                    0.8
                },
            )
        },
        "retract_restart_extra" if scope.lifecycle() => {
            |c| Float(c.motion.retraction.restart_extra)
        }
        "retraction_speed" if scope.lifecycle() => |c| Float(c.motion.retraction.speed),
        "deretraction_speed" if scope.lifecycle() => |c| Float(c.motion.retraction.restart_speed),
        "machine_max_speed_x" if scope.lifecycle() => |c| Float(c.motion.dynamics.limits.speed[0]),
        "machine_max_speed_y" if scope.lifecycle() => |c| Float(c.motion.dynamics.limits.speed[1]),
        "machine_max_speed_z" if scope.lifecycle() => |c| Float(c.motion.dynamics.limits.speed[2]),
        "machine_max_speed_e" if scope.lifecycle() => |c| Float(c.motion.dynamics.limits.speed[3]),
        "hot_plate_temp_initial_layer" if scope.lifecycle() => |c| {
            Int(
                c.motion.temperature.beds[crate::temperature::Plate::HighTemp as usize]
                    .first
                    .into(),
            )
        },
        _ if index.is_some() => return None,
        "long_retraction_when_cut" => {
            |c| Bool(c.motion.details.tool_value("long_retractions_when_cut") == "1")
        }
        "retraction_distance_when_cut" => |c| {
            Float(
                c.motion
                    .details
                    .tool_value("retraction_distances_when_cut")
                    .parse()
                    .unwrap(),
            )
        },
        "long_retraction_when_ec" => {
            |c| Bool(c.motion.details.get("long_retractions_when_ec") == "1")
        }
        "retraction_distance_when_ec" => |c| {
            Float(
                c.motion
                    .details
                    .get("retraction_distances_when_ec")
                    .parse()
                    .unwrap(),
            )
        },
        "support_air_filtration" => |c| Bool(c.motion.cooling.filtration),
        "bed_temperature_initial_layer_single" => |c| {
            Int(c
                .motion
                .details
                .bed_targets(c.motion.temperature.bed(), &[])
                .first
                .into())
        },
        "bed_temperature_initial_layer_vector" => |_| Text(""),
        "bbl_bed_temperature_gcode" => |_| Bool(false),
        "max_additional_fan" => |c| Float(c.motion.cooling.auxiliary_speed.into()),
        "min_vitrification_temperature" => |c| Int(c.motion.temperature.softening),
        "overall_chamber_temperature" => |c| Int(c.motion.temperature.chamber.into()),
        "is_all_bbl_filament" => |c| Bool(c.motion.filament_vendor.as_ref() == "Bambu Lab"),
        "layer_num" => |c| Int(c.index),
        "layer_height" => |c| Float(c.job.model_height),
        "initial_layer_print_height" | "first_layer_height" => |c| Float(c.job.layers[0].thickness),
        "printable_height" if scope.lifecycle() => |c| Float(c.frame.unwrap().height),
        // GCode.cpp registers the legacy alias as ConfigOptionInt.
        // This changes both rounding and the result of integer division.
        "max_print_height" if scope.lifecycle() => |c| Int(c.frame.unwrap().height.round() as i32),
        "in_head_wrap_detect_zone" if scope.lifecycle() => |c| Bool(c.frame.unwrap().in_zone),
        "timelapse_inline_photo" if scope == Scope::Snapshot => |c| Bool(c.inline),
        "farthest_point_timelapse_enabled" if scope == Scope::Snapshot => {
            |c| Bool(c.frame.unwrap().farthest)
        }
        "curr_physical_extruder_id" if scope.lifecycle() => {
            |c| Int(c.motion.details.tool.map_or(0, |t| t.physical as i32))
        }
        "current_extruder_id" if scope.lifecycle() => {
            |c| Int(c.motion.details.tool.map_or(0, |t| t.index as i32))
        }
        "current_extruder"
        | "initial_extruder"
        | "initial_tool"
        | "initial_no_support_extruder"
        | "filament_extruder_id"
            if scope.lifecycle() =>
        {
            |_| Int(0)
        }
        "curr_bed_type" if scope.lifecycle() => |c| Text(c.motion.temperature.plate.name()),
        "z_offset" => |c| Float(c.motion.gcode.z_offset),
        "parallel_printheads_count" if index.is_none() => {
            |c| Int(c.motion.bed.head_plan().map_or(1, |p| p.count as i32))
        }
        "initial_layer_speed" if scope.lifecycle() => {
            |c| Float(c.motion.first_speed.unwrap_or(30.))
        }
        "belt_slice_rotation_angle" if scope.lifecycle() && index.is_none() => {
            |c| Float(c.motion.belt.angle)
        }
        "machine_max_acceleration_extruding" if scope == Scope::Start => {
            |c| Float(c.motion.dynamics.limits.extruding)
        }
        "machine_max_acceleration_retracting" if scope == Scope::Start => {
            |c| Float(c.motion.dynamics.limits.retracting)
        }
        "machine_max_acceleration_travel" if scope == Scope::Start => {
            |c| Float(c.motion.dynamics.limits.travel)
        }
        "travel_speed" => |c| Float(c.motion.travel),
        "total_layer_count" => |c| Int(c.layers as i32),
        "extrusion_role" if scope == Scope::Role => |c| Text(c.role),
        "last_extrusion_role" if scope == Scope::Role => |c| Text(c.previous_role),
        "layer_z" => |c| Float(c.z),
        "max_layer_z" if scope != Scope::Role => |c| Float(c.z),
        "spiral_mode" => |c| Bool(c.motion.vase.enabled),
        "current_filament_id" | "current_nozzle_id" | "most_used_physical_extruder_id"
            if scope != Scope::Before =>
        {
            |_| Int(0)
        }
        _ => return None,
    };
    Some(Expr::Read(read))
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Min,
    Max,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
}
use Op::*;

impl Op {
    fn apply<'a>(self, a: Value<'a>, b: Value<'a>) -> Option<Value<'a>> {
        if let (Text(x), Text(y)) = (a, b) {
            return match self {
                Eq => Some(Bool(x == y)),
                Ne => Some(Bool(x != y)),
                _ => None,
            };
        }
        if let (Bool(x), Bool(y)) = (a, b) {
            return Some(Bool(match self {
                Eq => x == y,
                Ne => x != y,
                And => x && y,
                Or => x || y,
                _ => return None,
            }));
        }
        if let (Int(x), Int(y)) = (a, b) {
            let value = match self {
                Add => x.checked_add(y),
                Sub => x.checked_sub(y),
                Mul => x.checked_mul(y),
                Div => x.checked_div(y),
                Rem => x.checked_rem(y),
                Min => Some(x.min(y)),
                Max => Some(x.max(y)),
                _ => return self.apply(Float(x.into()), Float(y.into())),
            };
            return value.map(Int);
        }
        let (x, y) = (a.numeric()?, b.numeric()?);
        let result = match self {
            Add => x + y,
            Sub => x - y,
            Mul => x * y,
            Div => x / y,
            Rem => x % y,
            Max => x.max(y),
            Min => x.min(y),
            Eq => return Some(Bool(x == y)),
            Ne => return Some(Bool(x != y)),
            Lt => return Some(Bool(x < y)),
            Gt => return Some(Bool(x > y)),
            Le => return Some(Bool(x <= y)),
            Ge => return Some(Bool(x >= y)),
            And | Or => return None,
        };
        result.is_finite().then_some(Float(result))
    }
}

#[derive(Debug, Clone)]
pub(super) enum IntegerMode {
    Truncate,
    Round,
    Floor,
    Ceil,
}

#[derive(Debug, Clone)]
pub(super) enum Expr {
    Constant(Value<'static>),
    Detail(&'static Field, u8),
    Variable(Box<str>, Option<Box<str>>),
    Bounds(bool, usize, usize),
    Literal(Box<str>),
    Read(Read),
    OuterFlow,
    Select(Box<Self>, Box<Self>, Box<Self>),
    Matches(Box<Self>, regex_lite::Regex, bool),
    Binary(Op, Box<Self>, Box<Self>),
    Not(Box<Self>),
    Integer(Box<Self>, IntegerMode),
}

impl Expr {
    pub fn parse(source: &str, scope: Scope) -> Option<Self> {
        let mut parser = Parser {
            rest: source,
            scope,
            remaining: 96,
        };
        let expr = parser.expression(0)?;
        parser.rest.trim().is_empty().then_some(expr)
    }

    pub fn eval<'a>(&'a self, c: &Context<'a>) -> Option<Value<'a>> {
        self.evaluate(Some(c), None)
    }

    pub(super) fn evaluate<'a>(
        &'a self,
        c: Option<&Context<'a>>,
        vars: Option<&'a serde_json::Value>,
    ) -> Option<Value<'a>> {
        match self {
            Self::Variable(key, index) => {
                // Only the explicit change context is visible. Never look
                // up an arbitrary project or machine profile entry.
                let vars = vars?;
                let mut value = vars.get(key.as_ref())?;
                if let Some(items) = value.as_array() {
                    let i = match index.as_deref() {
                        None => vars.get("next_extruder")?.as_u64()? as usize,
                        Some(name) => name
                            .parse()
                            .ok()
                            .or_else(|| vars.get(name)?.as_u64().map(|n| n as usize))?,
                    };
                    value = items.get(i).or_else(|| items.first())?;
                } else if index.is_some() {
                    return None;
                }
                if let Some(v) = value.as_bool() {
                    Some(Bool(v))
                } else if let Some(v) = value.as_i64() {
                    Some(Int(v.try_into().ok()?))
                } else if let Some(v) = value.as_f64() {
                    Some(Float(v))
                } else {
                    Some(Text(value.as_str()?))
                }
            }
            Self::Constant(v) => Some(*v),
            Self::Bounds(first, which, axis) => {
                let ctx = c?;
                if let Some(frame) = ctx.frame {
                    let values = if *first { &frame.first } else { &frame.bed };
                    return Some(Float(values[*which][*axis]));
                }
                // Layer hooks use the same print bounds as startup, without
                // rebuilding the camera and detection geometry per layer.
                let (min, max) = if *first {
                    let grid = ctx.job.bed_mesh()?;
                    (grid.first_min, grid.first_max)
                } else {
                    let bed = ctx.motion.bed.bounds(ctx.job.build_volume);
                    (bed.min().into(), bed.max().into())
                };
                Some(Float(
                    [min[*axis], max[*axis], max[*axis] - min[*axis]][*which],
                ))
            }
            Self::OuterFlow => Some(Float(c?.motion.script_outer_flow(c?.job.model_height)?)),
            Self::Select(test, yes, no) => {
                let branch = if test.evaluate(c, vars)?.boolean()? {
                    yes
                } else {
                    no
                };
                branch.evaluate(c, vars)
            }
            Self::Read(read) => Some(read(c?)),
            Self::Literal(s) => Some(Text(s)),
            Self::Detail(field, index) => {
                let s = field.effective(&c?.motion.details, usize::from(*index))?;
                if s == "nil" && matches!(field.kind, Kind::Real | Kind::Flag) {
                    return None;
                }
                Some(match field.kind {
                    Kind::Integer(_) => Int(s.parse().ok()?),
                    Kind::Flag => Bool(s == "1"),
                    Kind::Real | Kind::Percent => Float(s.parse().ok()?),
                    Kind::Choice(options) if field.vector => {
                        let i = options.iter().position(|&x| x == s)? as i32;
                        // NozzleVolumeType reserves value 4 in Orca 2.5.4.
                        Int(
                            if matches!(
                                field.name,
                                "nozzle_volume_type"
                                    | "default_nozzle_volume_type"
                                    | "extruder_nozzle_volume_type"
                            ) && i >= 4
                            {
                                i + 1
                            } else {
                                i
                            },
                        )
                    }
                    _ => Text(s),
                })
            }
            Self::Matches(subject, regex, inverted) => {
                let Text(value) = subject.evaluate(c, vars)? else {
                    return None;
                };
                (value.len() <= 16_384).then(|| Bool(regex.is_match(value) != *inverted))
            }
            Self::Binary(op, left, right) => {
                let a = left.evaluate(c, vars)?;
                if matches!((op, a), (And, Bool(false)) | (Or, Bool(true))) {
                    return Some(a);
                }
                op.apply(a, right.evaluate(c, vars)?)
            }
            Self::Not(arg) => Some(Bool(!arg.evaluate(c, vars)?.boolean()?)),
            Self::Integer(arg, mode) => {
                let x = arg.evaluate(c, vars)?.numeric()?;
                let x = match mode {
                    IntegerMode::Truncate => x.trunc(),
                    IntegerMode::Round => x.round(),
                    IntegerMode::Floor => x.floor(),
                    IntegerMode::Ceil => x.ceil(),
                };
                (f64::from(i32::MIN)..=f64::from(i32::MAX))
                    .contains(&x)
                    .then_some(Int(x as i32))
            }
        }
    }
}

struct Parser<'a> {
    rest: &'a str,
    scope: Scope,
    remaining: usize,
}

impl<'a> Parser<'a> {
    fn take(&mut self, s: &str) -> bool {
        if let Some(tail) = self.rest.trim_start().strip_prefix(s) {
            self.rest = tail;
            true
        } else {
            false
        }
    }

    fn word(&mut self) -> Option<&'a str> {
        self.rest = self.rest.trim_start();
        let n = self
            .rest
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
            .count();
        let (word, rest) = self.rest.split_at(n);
        self.rest = rest;
        (!word.is_empty()).then_some(word)
    }

    fn primary(&mut self) -> Option<Expr> {
        self.remaining = self.remaining.checked_sub(1)?;
        if self.scope == Scope::Change && self.take("\"") {
            let (literal, rest) = self.rest.split_once('"')?;
            self.rest = rest;
            return Some(Expr::Literal(literal.into()));
        }
        if self.scope == Scope::Role && self.take("\"") {
            let (literal, rest) = self.rest.split_once('"')?;
            self.rest = rest;
            return Some(Expr::Constant(Text(roles::literal(literal)?)));
        }
        if self.take("(") {
            let expr = self.expression(0)?;
            return self.take(")").then_some(expr);
        }
        if self.take("!") || (self.scope == Scope::Change && self.take("not ")) {
            return Some(Expr::Not(Box::new(self.primary()?)));
        }
        if self.take("-") {
            return Some(Expr::Binary(
                Sub,
                Box::new(Expr::Constant(Int(0))),
                Box::new(self.primary()?),
            ));
        }
        self.rest = self.rest.trim_start();
        let n = self
            .rest
            .bytes()
            .take_while(|c| c.is_ascii_digit() || *c == b'.')
            .count();
        if n > 0 {
            let (literal, tail) = self.rest.split_at(n);
            self.rest = tail;
            let value = if literal.contains('.') {
                let n = literal.parse::<f64>().ok()?;
                if !n.is_finite() {
                    return None;
                }
                Float(n)
            } else {
                Int(literal.parse().ok()?)
            };
            return Some(Expr::Constant(value));
        }
        let name = self.word()?;
        if self.take("(") {
            let a = Box::new(self.expression(0)?);
            let result = match name {
                "max" | "min" if self.take(",") => Expr::Binary(
                    if name == "max" { Max } else { Min },
                    a,
                    Box::new(self.expression(0)?),
                ),
                "round" => Expr::Integer(a, IntegerMode::Round),
                "int" => Expr::Integer(a, IntegerMode::Truncate),
                "floor" => Expr::Integer(a, IntegerMode::Floor),
                "ceil" => Expr::Integer(a, IntegerMode::Ceil),
                _ => return None,
            };
            return self.take(")").then_some(result);
        }
        if matches!(name, "true" | "false") {
            return Some(Expr::Constant(Bool(name == "true")));
        }
        let index = if self.take("[") {
            let id = self.word()?;
            if !self.take("]") {
                return None;
            }
            Some(id)
        } else {
            None
        };
        accessor(name, index, self.scope)
    }

    // Orca's regex_match consumes the entire subject. Keep the pattern
    // literal and compile it once. Match model tags across lines of notes.
    fn pattern(&mut self) -> Option<regex_lite::Regex> {
        if !self.take("/") {
            return None;
        }
        let mut escaped = false;
        for (i, ch) in self.rest.char_indices() {
            if i > 512 {
                return None;
            }
            if ch == '/' && !escaped {
                let pattern = self.rest[..i].replace("\\/", "/");
                self.rest = &self.rest[i + 1..];
                return regex_lite::RegexBuilder::new(&format!(r"\A(?:{pattern})\z"))
                    .dot_matches_new_line(true)
                    .size_limit(65_536)
                    .nest_limit(32)
                    .build()
                    .ok();
            }
            escaped = ch == '\\' && !escaped;
        }
        None
    }

    fn expression(&mut self, minimum: u8) -> Option<Expr> {
        const OPS: &[(&str, u8, Op)] = &[
            ("||", 1, Or),
            ("&&", 2, And),
            ("==", 3, Eq),
            ("!=", 3, Ne),
            ("<=", 4, Le),
            (">=", 4, Ge),
            ("<", 4, Lt),
            (">", 4, Gt),
            ("+", 5, Add),
            ("-", 5, Sub),
            ("*", 6, Mul),
            ("/", 6, Div),
            ("%", 6, Rem),
        ];
        let mut value = self.primary()?;
        loop {
            self.rest = self.rest.trim_start();
            if minimum <= 3
                && self.scope.lifecycle()
                && let Expr::Detail(field, _) = &value
                && matches!(
                    field.name,
                    "printer_notes"
                        | "printer_model"
                        | "filament_type"
                        | "print_settings_id"
                        | "filament_settings_id"
                )
            {
                let inverted = self.take("!~");
                if inverted || self.take("=~") {
                    value = Expr::Matches(Box::new(value), self.pattern()?, inverted);
                    continue;
                }
            }
            let words = [("and ", 2, And), ("or ", 1, Or)];
            let Some(&(prefix, power, op)) = OPS
                .iter()
                .chain(
                    words
                        .iter()
                        .filter(|_| self.scope != Scope::Role && self.scope != Scope::Event),
                )
                .find(|(prefix, _, _)| self.rest.starts_with(prefix))
            else {
                break;
            };
            if power < minimum {
                break;
            }
            self.rest = &self.rest[prefix.len()..];
            // Preserve the whitelist for role literals. Free text is only
            // allowed as a comparison operand for a profile field.
            let right =
                if matches!(op, Eq | Ne) && matches!(value, Expr::Detail(..)) && self.take("\"") {
                    let (literal, rest) = self.rest.split_once('"')?;
                    self.rest = rest;
                    Expr::Literal(literal.into())
                } else {
                    self.expression(power + 1)?
                };
            value = Expr::Binary(op, Box::new(value), Box::new(right));
        }
        Some(value)
    }
}
