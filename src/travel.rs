//! Plan retractions after adhesion and support paths have been ordered.
//! Repeated layers can share their XY moves while having different lifts.
mod collision;
mod inward;
mod wipe;
use crate::{
    job::{Move, PrintLayer, Role},
    medial::{length, mix},
    profile::Motion,
    slice::{Point2, Volume},
};
use geo::{Distance, Euclidean, Line};
use rstar::{AABB, RTree};
use std::{
    collections::VecDeque,
    f64::consts::{PI, TAU},
};
pub(crate) use wipe::WallWipe;
pub use wipe::Wipe;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PrintOrder {
    Default,
    Snake,
    BestOf,
    ObjectList,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hop {
    Auto,
    Normal,
    Slope,
    Spiral,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Surfaces {
    All,
    Top,
    Bottom,
    Both,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Retraction {
    pub wipe: Wipe,
    pub length: f64,
    pub minimum: f64,
    pub restart_extra: f64,
    pub speed: f64,
    pub restart_speed: f64,
    pub layer_change: bool,
    pub firmware: bool,
    pub reduce_infill: bool,
    pub hop: f64,
    pub kind: Hop,
    pub slope: f64,
    pub above: f64,
    pub below: f64,
    pub surfaces: Surfaces,
}

impl Default for Retraction {
    fn default() -> Self {
        Self {
            wipe: Wipe::default(),
            length: 0.,
            minimum: 2.,
            restart_extra: 0.,
            speed: 30.,
            restart_speed: 0.,
            layer_change: false,
            firmware: false,
            reduce_infill: false,
            hop: 0.4,
            kind: Hop::Slope,
            slope: 3.,
            above: 0.,
            below: 0.,
            surfaces: Surfaces::All,
        }
    }
}

impl Retraction {
    pub fn enabled(self) -> bool {
        self.pulls_filament() || self.wipe.active()
    }

    pub fn pulls_filament(self) -> bool {
        self.firmware || self.length > 0.
    }

    pub(crate) fn validate(self) -> Result<(), String> {
        self.wipe.validate()?;
        if self.firmware && self.wipe.enabled {
            return Err("Pulizia ugello incompatibile con retrazione firmware.".into());
        }
        if [self.length, self.minimum, self.above, self.below]
            .iter()
            .any(|&v| !v.is_finite() || v < 0.)
            || !self.restart_extra.is_finite()
            || !(self.length + self.restart_extra).is_finite()
            || !(0.01..=5000.).contains(&self.speed)
            || self.restart_speed != 0. && !(0.01..=5000.).contains(&self.restart_speed)
            || !(0.0..=5.).contains(&self.hop)
            || !(1.0..=90.).contains(&self.slope)
        {
            return Err("Parametri di retrazione o sollevamento Z non validi.".into());
        }
        Ok(())
    }

    pub(crate) fn supports(key: &str) -> bool {
        matches!(
            key,
            "use_firmware_retraction"
                | "reduce_infill_retraction"
                | "travel_slope"
                | "role_based_wipe_speed"
                | "wipe_speed"
        ) || matches!(
            key.strip_prefix("filament_").unwrap_or(key),
            "wipe"
                | "wipe_distance"
                | "retract_before_wipe"
                | "retract_after_wipe"
                | "retraction_length"
                | "retraction_minimum_travel"
                | "retraction_speed"
                | "deretraction_speed"
                | "retract_when_changing_layer"
                | "retract_restart_extra"
                | "z_hop"
                | "z_hop_types"
                | "retract_lift_above"
                | "retract_lift_below"
                | "retract_lift_enforce"
        )
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let invalid = || format!("Valore non valido per {key}: {value}");
        let number = || {
            value
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or_else(invalid)
        };
        let flag = || match value {
            "true" | "1" => Ok(true),
            "false" | "0" => Ok(false),
            _ => Err(invalid()),
        };
        let name = key.strip_prefix("filament_").unwrap_or(key);
        if key != name && matches!(value, "nil" | "null") {
            return Ok(());
        }
        let amount = || {
            value
                .strip_suffix('%')
                .unwrap_or(value)
                .parse::<f64>()
                .map_err(|_| invalid())
        };
        match name {
            "wipe" => self.wipe.enabled = flag()?,
            "wipe_distance" => self.wipe.distance = number()?,
            "retract_before_wipe" => self.wipe.before = amount()?,
            "retract_after_wipe" => self.wipe.after = amount()?,
            "role_based_wipe_speed" => self.wipe.role_speed = flag()?,
            "wipe_speed" => {
                self.wipe.speed = crate::scarf::Amount {
                    value: amount()?,
                    percent: value.ends_with('%'),
                }
            }
            "retraction_length" => self.length = number()?,
            "retraction_minimum_travel" => self.minimum = number()?,
            "retraction_speed" => self.speed = number()?,
            "deretraction_speed" => self.restart_speed = number()?,
            "retract_when_changing_layer" => self.layer_change = flag()?,
            "retract_restart_extra" => self.restart_extra = number()?,
            "use_firmware_retraction" => self.firmware = flag()?,
            "reduce_infill_retraction" => self.reduce_infill = flag()?,
            "travel_slope" => self.slope = number()?,
            "z_hop" => self.hop = number()?,
            "retract_lift_above" => self.above = number()?,
            "retract_lift_below" => self.below = number()?,
            "retract_lift_enforce" => {
                self.surfaces = match value {
                    "All Surfaces" => Surfaces::All,
                    "Top Only" => Surfaces::Top,
                    "Bottom Only" => Surfaces::Bottom,
                    "Top and Bottom" => Surfaces::Both,
                    _ => return Err(invalid()),
                }
            }
            "z_hop_types" => {
                self.kind = match value {
                    "Auto Lift" => Hop::Auto,
                    "Normal Lift" => Hop::Normal,
                    "Slope Lift" => Hop::Slope,
                    "Spiral Lift" => Hop::Spiral,
                    _ => return Err(invalid()),
                }
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }

    fn lift_allowed(self, z: f64, first: bool, previous: Option<Role>) -> bool {
        let top = matches!(
            previous,
            Some(Role::Top | Role::Ironing | Role::SupportIroning)
        );
        self.pulls_filament()
            && self.hop > 0.
            && z + 1e-7 >= self.above
            && (self.below == 0. || z <= self.below + 1e-7)
            && match self.surfaces {
                Surfaces::All => true,
                Surfaces::Top => top,
                Surfaces::Bottom => first,
                Surfaces::Both => top || first,
            }
    }
}

/// Shape of the non-depositing approach. Spiral coordinates are absolute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lift {
    None,
    Normal,
    Slope { apex: Point2 },
    Spiral { center: Point2, steps: usize },
}
#[derive(Clone, Copy, Debug)]
pub struct Pullback {
    /// Index of the first wipe or travel, or the first deposition for a stationary layer change.
    pub before: usize,
    pub lift: Lift,
}

impl Motion {
    pub fn travel_speeds(&self, first: bool) -> (f64, f64) {
        let xy = if first {
            self.initial_travel.resolve(self.travel)
        } else {
            self.travel
        };
        (
            xy,
            if self.travel_z == 0. {
                xy
            } else {
                self.travel_z
            },
        )
    }
}

// Approximate Orca's overhang polygons by the deposited footprint of
// unsupported walls and bridges on the current and recent layers.
#[derive(Default)]
struct Overhangs(VecDeque<(f64, RTree<Line>, f64)>);
impl Overhangs {
    fn update(&mut self, layer: &PrintLayer) {
        while self
            .0
            .front()
            .is_some_and(|(z, _, _)| layer.z - z > 0.400001)
        {
            self.0.pop_front();
        }
        let mut radius = 0_f64;
        let edges: Vec<_> = layer
            .moves
            .iter()
            .filter(|m| matches!(m.role, Role::Bridge | Role::Overhang))
            .map(|m| {
                radius = radius.max(m.width * 0.5);
                Line::new(m.from, m.to)
            })
            .collect();
        if !edges.is_empty() {
            self.0.push_back((layer.z, RTree::bulk_load(edges), radius));
        }
    }
    fn on_approach(&self, path: &[Move], mut remaining: f64) -> bool {
        for m in path {
            let d = length(m.from, m.to);
            if remaining <= d {
                return self.crosses(m.from, mix(m.from, m.to, remaining / d));
            }
            if self.crosses(m.from, m.to) {
                return true;
            }
            remaining -= d;
        }
        false
    }
    fn crosses(&self, from: Point2, to: Point2) -> bool {
        let path = Line::new(from, to);
        self.0.iter().any(|(_, tree, r)| {
            let bounds = AABB::from_corners(
                [from[0].min(to[0]) - r, from[1].min(to[1]) - r].into(),
                [from[0].max(to[0]) + r, from[1].max(to[1]) + r].into(),
            );
            tree.locate_in_envelope_intersecting(&bounds)
                .any(|edge| Euclidean.distance(edge, &path) <= *r)
        })
    }
}

impl Motion {
    fn lift(&self, step: &[Move], volume: Volume, overhangs: &Overhangs, change: bool) -> Lift {
        let m = &step[0];
        let cfg = self.retraction;
        let d = length(m.from, m.to);
        if !m.role.travel() || d < 1e-6 || cfg.slope == 90. || cfg.kind == Hop::Normal {
            return Lift::Normal;
        }
        let angle = cfg.slope.to_radians();
        let run = cfg.hop / angle.tan();
        let apex = if run >= d {
            m.to
        } else {
            mix(m.from, m.to, run / d)
        };
        if cfg.kind == Hop::Slope
            || (cfg.kind == Hop::Auto && !change && !overhangs.on_approach(step, run))
        {
            return Lift::Slope { apex };
        }
        let radius = cfg.hop / (TAU * angle.atan());
        let [x, y] = m.from;
        let center = [
            x - radius * (m.to[1] - y) / d,
            y + radius * (m.to[0] - x) / d,
        ];
        if !self
            .bed
            .covers_spiral(volume, center, radius, self.gcode.extruder_offset)
        {
            return Lift::Normal;
        }
        let error = self.dimensions.slicing.resolution;
        let steps = if error == 0. {
            128
        } else {
            ((PI / (1. - error / radius).clamp(-1., 1.).acos()).ceil() as usize).clamp(8, 128)
        };
        Lift::Spiral { center, steps }
    }
}

fn is_wall_pair(a: Role, b: Role) -> bool {
    [a, b]
        .iter()
        .all(|role| matches!(role, Role::OuterWall | Role::InnerWall | Role::Overhang))
}

pub(crate) fn plan(
    layers: &mut [PrintLayer],
    motion: &Motion,
    options: crate::walls::WallSettings,
    volume: Volume,
    mut budget: usize,
    routes: &crate::toolpath::WipeRoutes,
    wall_wipe: impl Fn(usize, &Move) -> WallWipe,
) -> Result<(), String> {
    let cfg = motion.retraction;
    if !cfg.enabled() {
        return collision::plan(layers, motion, volume, options.nozzle, budget);
    }
    let mut overhangs = Overhangs::default();
    let mut last = None;
    let mut last_surface = None;
    let mut previous_z = 0.;
    let mut previous = None::<(crate::job::Moves, usize, Option<inward::Support>)>;
    let count = layers.len();
    for (i, layer) in layers.iter_mut().enumerate() {
        if cfg.kind == Hop::Auto && cfg.hop > 0. && cfg.pulls_filament() {
            overhangs.update(layer);
        }
        let support = if cfg.wipe.active() {
            inward::Support::for_layer(&layer.moves, options.nozzle, |m| wall_wipe(i, m))
        } else {
            None
        };
        let mut pulls = Vec::new();
        let mut output = Vec::new();
        let mut run = 0;
        for (j, step) in layer.steps() {
            let m = &step[0];
            let forced = j == 0 && cfg.layer_change;
            let travel = m.role.travel()
                && step.iter().map(|leg| length(leg.from, leg.to)).sum::<f64>() + 1e-8
                    >= cfg.minimum;
            let internal = cfg.reduce_infill
                && step.iter().all(|leg| leg.internal_travel)
                && !matches!(last, Some(Role::OuterWall | Role::Overhang))
                && !layer.moves.get(j + step.len()).is_some_and(|next| {
                    matches!(
                        next.role,
                        Role::OuterWall | Role::InnerWall | Role::Overhang | Role::SeamEntry
                    )
                });
            let ordinary = travel && !internal;
            // Pure wipes need a deposited path. Initial positioning has none.
            let request = (forced || ordinary) && (last.is_some() || cfg.pulls_filament());
            let before = if cfg.wipe.active() { output.len() } else { j };
            let mut approach = step;
            if cfg.wipe.active() {
                let prior = if j == 0 {
                    previous
                        .as_ref()
                        .map(|(moves, start, support)| wipe::Source {
                            moves: &moves[*start..],
                            start: *start,
                            support: support.as_ref(),
                        })
                } else {
                    Some(wipe::Source {
                        moves: &layer.moves[run..j],
                        start: run,
                        support: support.as_ref(),
                    })
                };
                if request && let Some(prior) = prior.filter(|p| !p.moves.is_empty()) {
                    let lift = wipe::append(
                        &mut output,
                        prior,
                        step,
                        cfg.wipe.distance,
                        motion
                            .avoid_crossing
                            .then_some((routes, i, motion.max_detour)),
                        &mut budget,
                    )?;
                    if !m.role.travel() {
                        output.push(*m);
                    }
                    approach = &output[lift..];
                } else {
                    output.extend_from_slice(step);
                }
                // Keep the entire loop as the source after a seam exit.
                if m.role.travel() || m.role == Role::SeamEntry {
                    run = j + step.len();
                } else if m.extrude
                    && (m.seam
                        || j > run
                            && layer.moves[j - 1].role != m.role
                            && !is_wall_pair(layer.moves[j - 1].role, m.role))
                {
                    run = j;
                }
            }
            if request {
                // A forced pull is requested before changing layer. The
                // normal XY travel can still request a lift at the new Z.
                let allowed = |z| cfg.lift_allowed(z, i == 0, last_surface);
                let change = forced && allowed(previous_z);
                let lift = if !(change || ordinary && allowed(layer.z + motion.gcode.z_offset)) {
                    Lift::None
                } else if i == 0 && j == 0 {
                    Lift::Normal
                } else {
                    motion.lift(approach, volume, &overhangs, change)
                };
                let extra = match lift {
                    Lift::None => 0,
                    Lift::Spiral { steps, .. }
                        if motion.gcode.arcs == crate::job::gcode::ArcFitting::Disabled =>
                    {
                        steps + 1
                    }
                    _ => 2,
                };
                budget = budget
                    .checked_sub(extra + 2)
                    .ok_or("Troppi movimenti di retrazione.")?;
                pulls.push(Pullback { before, lift });
            }
            if m.extrude {
                last = Some(m.role);
                if m.role != Role::Gap {
                    last_surface = last;
                }
            }
        }
        if cfg.wipe.active() {
            if i + 1 == count && run < layer.moves.len() {
                wipe::append(
                    &mut output,
                    wipe::Source {
                        moves: &layer.moves[run..],
                        start: run,
                        support: support.as_ref(),
                    },
                    &[],
                    cfg.wipe.distance,
                    None,
                    &mut budget,
                )?;
            }
            previous = Some((
                std::mem::replace(&mut layer.moves, crate::job::Moves(output.into())),
                run,
                support,
            ));
        }
        layer.retractions = pulls;
        previous_z = layer.z + motion.gcode.z_offset;
    }
    collision::plan(layers, motion, volume, options.nozzle, budget)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::Moves;

    fn segment(from: Point2, to: Point2, role: Role) -> Move {
        Move {
            from,
            to,
            role,
            extrude: role != Role::Travel,
            width: 0.4,
            seam: false,
            small_perimeter: false,
            extra_height: 0.,
            overhang: 0,
            bridge_edge: false,
            partial_support: false,
            curled_speed: 0,
            scarf: None,
            spiral: None,
            contour: [0.; 2],
            internal_travel: false,
            filament: 0,
            local_rate: 0,
            starts_path: false,
            material_right: false,
        }
    }
    const BED: Volume = Volume {
        x: 100.,
        y: 100.,
        z: 100.,
    };

    #[test]
    fn auto_checks_only_initial_travel_and_recent_unsupported_beads() {
        let motion = Motion {
            retraction: Retraction {
                kind: Hop::Auto,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut history = Overhangs::default();
        let travel = segment([10., 10.], [30., 10.], Role::Travel);
        let mut layer = PrintLayer {
            z: 0.2,
            thickness: 0.2,
            moves: Moves(vec![segment([29., 9.], [29., 11.], Role::Overhang)].into()),
            retractions: Vec::new(),
        };
        history.update(&layer);
        assert!(matches!(
            motion.lift(&[travel], BED, &history, false),
            Lift::Slope { .. }
        ));
        assert!(matches!(
            motion.lift(&[travel], BED, &history, true),
            Lift::Spiral { .. }
        ));
        layer.z = 0.4;
        layer.moves = Moves(vec![segment([11., 9.], [11., 11.], Role::Bridge)].into());
        history.update(&layer);
        assert!(matches!(
            motion.lift(&[travel], BED, &history, false),
            Lift::Spiral { .. }
        ));
        let bent = [
            segment([10., 10.], [10., 10.5], Role::Travel),
            segment([10., 10.5], [30., 10.5], Role::Travel),
        ];
        assert!(matches!(
            motion.lift(&bent, BED, &history, false),
            Lift::Spiral { .. }
        ));
        layer.moves = Moves(vec![travel].into());
        layer.z = 0.8;
        history.update(&layer);
        assert!(matches!(
            motion.lift(&[travel], BED, &history, false),
            Lift::Spiral { .. }
        ));
        layer.z = 1.;
        history.update(&layer);
        assert!(matches!(
            motion.lift(&[travel], BED, &history, false),
            Lift::Slope { .. }
        ));
        let edge = segment([0.1, 10.], [0.1, 20.], Role::Travel);
        assert_eq!(motion.lift(&[edge], BED, &history, true), Lift::Normal);
    }

    #[test]
    fn top_only_lift_follows_ironing_through_gap_fill() {
        let motion = Motion {
            retraction: Retraction {
                length: 0.8,
                kind: Hop::Normal,
                surfaces: Surfaces::Top,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut layer = PrintLayer {
            z: 0.2,
            thickness: 0.2,
            moves: Moves(
                vec![
                    segment([0., 0.], [1., 0.], Role::Bottom),
                    segment([1., 0.], [3., 0.], Role::Travel),
                    segment([3., 0.], [4., 0.], Role::Ironing),
                    segment([4., 0.], [5., 0.], Role::Gap),
                    segment([5., 0.], [7., 0.], Role::Travel),
                    segment([7., 0.], [8., 0.], Role::InnerWall),
                ]
                .into(),
            ),
            retractions: Vec::new(),
        };
        plan(
            std::slice::from_mut(&mut layer),
            &motion,
            Default::default(),
            BED,
            6,
            &Default::default(),
            |_, _| Default::default(),
        )
        .unwrap();
        assert_eq!(layer.retractions.len(), 2);
        assert_eq!(layer.retractions[0].lift, Lift::None);
        assert_eq!(layer.retractions[1].lift, Lift::Normal);
        layer.retractions.clear();
        assert!(
            plan(
                std::slice::from_mut(&mut layer),
                &motion,
                Default::default(),
                BED,
                5,
                &Default::default(),
                |_, _| Default::default(),
            )
            .is_err()
        );
    }
}
