use super::{Context, DETECT, Events, Job, Mesh, PHOTO, Scripts, Settings};
use crate::job::gcode::export;
use crate::job::{PrintLayer, Role};
use geo::{BooleanOps, ConvexHull, Intersects, MultiPoint, Point};

pub(in crate::job::gcode) struct Frame {
    pub stamp: time::OffsetDateTime,
    pub timestamp: String,
    pub bed: [[f64; 2]; 3],
    pub first: [[f64; 2]; 3],
    pub height: f64,
    pub in_zone: bool,
    pub farthest: bool,
    i3: bool,
}

impl Frame {
    pub(super) fn new(job: &Job, mesh: &Mesh, s: Settings) -> Self {
        let motion = &job.motion;
        let details = &motion.details;
        let bed = motion.bed.bounds(s.volume);
        let bounds = |min: [f64; 2], max: [f64; 2]| [min, max, [max[0] - min[0], max[1] - min[1]]];
        let body = mesh.xy_bounds(s.position);
        let first = &job.layers[0];
        let [mut min, mut max] = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
        let zone = motion.bed.head_zone.as_deref();
        let mut points = Vec::new();
        for m in first.moves.iter().filter(|m| m.extrude) {
            for p in [m.from, m.to] {
                for i in 0..2 {
                    min[i] = min[i].min(p[i] - m.width / 2.);
                    max[i] = max[i].max(p[i] + m.width / 2.);
                }
                if zone.is_some() {
                    points.push(Point::from(p))
                }
            }
        }
        let first = if let Some(probe) = job.bed_mesh {
            bounds(probe.first_min, probe.first_max)
        } else if min[0].is_finite() {
            bounds(min, max)
        } else {
            bounds(body.min().into(), body.max().into())
        };
        // Upstream clips the perimeter of the union, not the entire solid.
        let in_zone = zone.is_some_and(|zone| {
            let rect = body.to_polygon();
            if points.len() < 3 {
                return rect.exterior().intersects(zone);
            }
            let hull = MultiPoint(points).convex_hull();
            rect.union(&hull)
                .0
                .iter()
                .any(|poly| poly.exterior().intersects(zone))
        });
        let i3 = details.get("printer_structure") == "i3";
        let stamp = export::clock();
        Self {
            stamp,
            timestamp: export::timestamp(stamp),
            bed: bounds(bed.min().into(), bed.max().into()),
            first,
            height: s.volume.z,
            in_zone,
            i3: i3 && !motion.vase.enabled,
            farthest: !i3
                && details.get("timelapse_type") == "0"
                && details.get("farthest_point_timelapse") == "1",
        }
    }
}

// Use bed-space nozzle coordinates, before subtracting the carriage offset.
// Prefer the external perimeter, then infill and support endpoints.
fn farthest(layer: &PrintLayer) -> Option<usize> {
    let mut best = None;
    let mut rank = 0;
    let mut distance = -1.;
    for m in layer.moves.iter().filter(|m| m.extrude) {
        let priority = match m.role {
            Role::OuterWall => 2,
            Role::Sparse | Role::Solid | Role::Top | Role::Support | Role::SupportInterface => 1,
            _ => continue,
        };
        for p in [m.from, m.to] {
            let d = p[0] * p[0] + p[1] * p[1];
            if priority > rank || (priority == rank && d > distance) {
                rank = priority;
                distance = d;
                best = Some(p);
            }
        }
    }
    let [x, y] = best?;
    layer
        .moves
        .iter()
        .position(|m| m.extrude && (m.to[0] - x).hypot(m.to[1] - y) < 0.5)
}

impl Scripts {
    pub(super) fn events(&self, ctx: &Context, budget: &mut usize) -> Result<Events, String> {
        let mut result = Events::default();
        let frame = ctx.frame.unwrap();
        let details = &ctx.motion.details;
        let snapshot = |inline: bool, budget: &mut usize| {
            self.render(PHOTO, &Context { inline, ..*ctx }, budget)
        };
        let active = self.0[PHOTO].as_ref().is_some_and(|t| !t.tokens.is_empty());
        // Non-Bambu CoreXY executes the ordinary hook before layer_change
        // even when an additional in-path photo has been requested.
        if active && !frame.i3 {
            if !details.bambu() {
                result.early = snapshot(false, budget)?
            } else if !frame.farthest {
                result.before_paths = snapshot(false, budget)?
            }
        }
        if details.get("enable_wrapping_detection") == "1" {
            result
                .before_paths
                .push_str(&self.render(DETECT, ctx, budget)?);
        }
        if active && (frame.i3 || frame.farthest) {
            let layer = &ctx.job.layers[ctx.index as usize];
            let after = if frame.i3 {
                let fill = layer
                    .moves
                    .iter()
                    .position(|m| m.extrude && (m.role.is_solid() || m.role == Role::Sparse))
                    .unwrap_or(layer.moves.len());
                layer.moves[..fill].iter().rposition(|m| m.extrude)
            } else {
                farthest(layer)
            };
            let text = snapshot(frame.farthest && after.is_some(), budget)?;
            if let Some(after) = after {
                result.photo = Some((after, text))
            } else if frame.i3 {
                result.before_paths.push_str(&text)
            } else {
                result.photo = Some((usize::MAX, text))
            }
        }
        Ok(result)
    }
}

// Creality forwards a whole capture sequence through M5001. Keep the
// guard, move and resets together and never interpret the nested commands
// as independent G-code or allow arbitrary firmware payloads.
const CAPTURE: [&str; 9] = [
    r#"{if !spiral_mode && print_sequence != "by object" && layer_num != 0}"#,
    "M5001 G92 E0",
    "M5001 G17",
    "M5001 G2 Z{layer_z + 0.4} I0.86 J0.86 P1 F20000",
    "M5001 G1 X0 Y180 F24000",
    "M5001 P15",
    "M5001 M400 P300",
    "M5001 G92 E0",
    "{endif}",
];

const SPARKX: &str = "M5001 G1 X267 Y110 F24000";

pub(super) fn capture(text: &str) -> Option<()> {
    let mut ops = text
        .lines()
        .map(|line| line.split(';').next().unwrap().trim())
        .filter(|s| !s.is_empty() && !s.starts_with("M117 "));
    for expected in CAPTURE {
        let cmd = ops.next()?;
        if cmd != expected && !(expected == CAPTURE[4] && cmd == SPARKX) {
            return None;
        }
    }
    ops.next().is_none().then_some(())
}
