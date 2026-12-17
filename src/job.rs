use crate::{
    mesh::Mesh,
    slice::{Point2, contours},
};
use std::{f64::consts::PI, fmt::Write};

mod a1;
mod cad_collision;
mod clearance;
mod correction;
pub use correction::Correction;
mod non_planar;
mod slope;
pub use slope::LocalSlope;
pub mod machine_a1;
pub mod simulation;
pub mod toolpath;

pub use planar::job::Settings;
#[derive(Debug)]
pub struct Move {
    /// Advanced planner role and maximum feed in mm/s, before machine limits.
    pub process: Option<(crate::process::Role, f64)>,
    pub from: Point2,
    pub to: Point2,
    pub from_z: f64,
    pub to_z: f64,
    pub extrude: bool,
    /// Mean vertical thickness along the segment, zero for travel.
    pub thickness: f64,
}
impl Move {
    pub fn feed_rate(&self) -> u32 {
        if let Some((_, speed)) = self.process {
            (speed * 60.).floor().max(1.) as u32
        } else if self.from == self.to {
            Z_FEED
        } else if self.extrude {
            1200
        } else {
            3600
        }
    }
}
const Z_FEED: u32 = 600;

#[derive(Debug)]
struct Segment {
    from: Point2,
    to: Point2,
    extrude: bool,
}
#[derive(Debug)]
pub struct PrintLayer {
    /// Upper bound of the layer, including travel.
    pub z: f64,
    /// Maximum vertical thickness.
    pub thickness: f64,
    pub max_slope_deg: f64,
    pub moves: Vec<Move>,
}
/// Actual vertical thickness bounds over all roof vertices, including layer one.
#[derive(Clone, Copy, Debug)]
pub struct CadLayers {
    pub nominal: usize,
    pub minimum: f64,
    pub maximum: f64,
}

#[derive(Debug)]
pub struct Job {
    planar: Option<Box<planar::job::Job>>,
    process: Option<Box<crate::process::Plate>>,
    head: Option<crate::machine::Toolhead>,
    roof: Vec<crate::mesh::Triangle>,
    cad_layers: Option<CadLayers>,
    layers: Vec<PrintLayer>,
    width: f64,
    non_planar: bool,
    limits: Vec<LocalSlope>,
    correction: Option<Correction>,
}
#[derive(Clone, Copy, Debug)]
struct Rect {
    l: f64,
    b: f64,
    r: f64,
    t: f64,
    hole: bool,
}

const UNSUPPORTED: &str =
    "Questa versione esporta solo sezioni rettangolari con eventuali fori rettangolari separati.";
const TOO_THIN: &str = "Una parete è troppo sottile per la larghezza di estrusione selezionata.";
const MAX_MOVES: usize = 1_000_000;
impl Rect {
    fn from_ring(ring: &[Point2]) -> Result<Self, String> {
        if ring.len() != 5 {
            return Err(UNSUPPORTED.into());
        }
        let corners = &ring[..4];
        let l = corners.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let b = corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let r = corners
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max);
        let t = corners
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max);
        if l >= r
            || b >= t
            || corners
                .iter()
                .any(|p| ![l, r].contains(&p[0]) || ![b, t].contains(&p[1]))
            || ring
                .windows(2)
                .any(|p| (p[0][0] == p[1][0]) == (p[0][1] == p[1][1]))
        {
            return Err(UNSUPPORTED.into());
        }
        let sum = ring
            .windows(2)
            .map(|p| p[0][0] * p[1][1] - p[0][1] * p[1][0])
            .sum::<f64>();
        Ok(Self {
            l,
            b,
            r,
            t,
            hole: sum < 0.,
        })
    }
    fn shrink(self, amount: f64) -> Self {
        let d = if self.hole { -amount } else { amount };
        Self {
            l: self.l + d,
            b: self.b + d,
            r: self.r - d,
            t: self.t - d,
            ..self
        }
    }
    fn encloses(self, other: Self) -> bool {
        self.l < other.l && self.b < other.b && self.r > other.r && self.t > other.t
    }
    fn intersects(self, other: Self) -> bool {
        self.l <= other.r && self.r >= other.l && self.b <= other.t && self.t >= other.b
    }
    fn outline(self) -> [Point2; 5] {
        let p = [
            [self.l, self.b],
            [self.r, self.b],
            [self.r, self.t],
            [self.l, self.t],
            [self.l, self.b],
        ];
        if self.hole {
            [p[0], p[3], p[2], p[1], p[0]]
        } else {
            p
        }
    }
}
impl Job {
    pub fn planar(&self) -> Option<&planar::job::Job> {
        self.planar.as_deref()
    }

    /// Keep the validated source job for precise widths, statistics and export.
    /// The common XYZ representation drives playback in both slicing modes.
    fn from_planar(job: planar::job::Job) -> Self {
        let p = job.profile().process;
        let layers = job
            .layers()
            .iter()
            .map(|l| PrintLayer {
                z: l.z,
                thickness: l.thickness,
                max_slope_deg: 0.,
                moves: l
                    .moves
                    .iter()
                    .map(|m| Move {
                        process: None,
                        from: m.from,
                        to: m.to,
                        from_z: l.z,
                        to_z: l.z,
                        extrude: m.extrude,
                        thickness: if m.extrude { l.thickness } else { 0. },
                    })
                    .collect(),
            })
            .collect();
        Self {
            layers,
            width: p.line_width_mm,
            planar: Some(Box::new(job)),
            non_planar: false,
            head: None,
            roof: vec![],
            cad_layers: None,
            limits: vec![],
            correction: None,
            process: None,
        }
    }

    pub fn prepare(mesh: &Mesh, s: Settings) -> Result<Self, String> {
        validate_width(s)?;
        let geometry = contours(mesh, s.volume, s.position, s.height)?;
        let mut layers = Vec::new();
        let mut last = [0., 0.];
        let mut total = 0usize;
        for layer in geometry {
            let path = paths(&layer.contours, s.width, &mut last, total)?;
            let moves: Vec<_> = path
                .into_iter()
                .map(|m| Move {
                    process: None,
                    from: m.from,
                    to: m.to,
                    from_z: layer.top,
                    to_z: layer.top,
                    extrude: m.extrude,
                    thickness: if m.extrude { layer.thickness } else { 0. },
                })
                .collect();
            total += moves.len();
            layers.push(PrintLayer {
                z: layer.top,
                thickness: layer.thickness,
                max_slope_deg: 0.,
                moves,
            });
        }
        Ok(Self {
            planar: None,
            layers,
            width: s.width,
            non_planar: false,
            head: None,
            roof: Vec::new(),
            cad_layers: None,
            limits: Vec::new(),
            correction: None,
            process: None,
        })
    }
    pub fn cad_layers(&self) -> Option<CadLayers> {
        self.cad_layers
    }

    pub fn correction(&self) -> Option<Correction> {
        self.correction
    }
    pub fn local_slopes(&self) -> &[LocalSlope] {
        &self.limits
    }
    pub fn is_non_planar(&self) -> bool {
        self.non_planar
    }
    pub fn layers(&self) -> &[PrintLayer] {
        &self.layers
    }

    pub fn simulation_gcode(&self) -> String {
        if let Some(job) = self.planar() {
            return job.simulation_gcode();
        }
        let mut code = String::from(
            "; SIMULATION ONLY - NOT FOR PRINTERS\n; No hardware profile, startup or homing sequence\nG21\nG90\nM83\n",
        );
        if let Some(plan) = self.cad_layers {
            writeln!(
                code,
                "; A1 CAD | {} | layers {} -> {} | thickness {:.6}..{:.6} mm",
                crate::cad::label(),
                plan.nominal,
                self.layers.len(),
                plan.minimum,
                plan.maximum
            )
            .unwrap();
        }
        if let Some(c) = self.correction {
            writeln!(
                code,
                "; SURFACE ADJUSTED: {} faces, {} flattened, max Z reduction {:.6} mm",
                c.faces, c.flat, c.max_drop
            )
            .unwrap();
        }
        for (i, l) in self.layers.iter().enumerate() {
            writeln!(code, ";LAYER:{i}").unwrap();
            if !self.non_planar {
                writeln!(code, "G1 Z{:.6} F{Z_FEED}", l.z).unwrap();
            }
            for m in &l.moves {
                if m.from == m.to {
                    writeln!(code, "G1 Z{:.6} F{Z_FEED}", m.to_z).unwrap();
                    continue;
                }
                write!(code, "G1 X{:.6} Y{:.6}", m.to[0], m.to[1]).unwrap();
                if self.non_planar {
                    write!(code, " Z{:.6}", m.to_z).unwrap();
                }
                if m.extrude {
                    // Integrate vertical thickness over the projected XY footprint.
                    let flow = self.width * m.thickness / (PI * 0.875_f64.powi(2));
                    let len = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
                    write!(code, " E{:.7}", len * flow).unwrap();
                }
                writeln!(code, " F{}", m.feed_rate()).unwrap();
            }
        }
        code
    }
}
fn validate_width(s: Settings) -> Result<(), String> {
    if !s.width.is_finite() || !(0.15..=1.2).contains(&s.width) || s.height > s.width {
        return Err("Larghezza di estrusione non valida per questo strato.".into());
    }
    Ok(())
}

fn paths(
    rings: &[Vec<Point2>],
    width: f64,
    last: &mut Point2,
    total: usize,
) -> Result<Vec<Segment>, String> {
    let rects = rings
        .iter()
        .map(|c| Rect::from_ring(c))
        .collect::<Result<Vec<_>, _>>()?;
    if rects.is_empty() || rects.len() > 32 {
        return Err(UNSUPPORTED.into());
    }
    let shell = rects
        .iter()
        .map(|r| r.shrink(width / 2.))
        .collect::<Vec<_>>();
    validate_layout(&shell)?;
    let mut moves = Vec::new();
    for r in shell {
        let p = r.outline();
        append(&mut moves, last, p[0], false);
        for dest in &p[1..] {
            append(&mut moves, last, *dest, true);
        }
    }
    // In the first engine every layer uses a solid raster.  The 1.0-width
    // inset puts infill adjacent to the wall's nominal inner edge.
    for outer in rects.iter().copied().filter(|r| !r.hole) {
        let fill = outer.shrink(width);
        let holes = rects
            .iter()
            .copied()
            .filter(|r| r.hole && outer.encloses(*r))
            .map(|r| r.shrink(width))
            .collect::<Vec<_>>();
        let rows = ((fill.t - fill.b) / width).ceil().max(0.) as usize;
        if rows == 0 || fill.l >= fill.r {
            continue;
        }
        let pitch = (fill.t - fill.b) / rows as f64;
        for i in 0..rows {
            let y = fill.b + (i as f64 + 0.5) * pitch;
            let mut gaps = holes
                .iter()
                .filter(|h| h.b <= y && y <= h.t)
                .map(|h| (h.l, h.r))
                .collect::<Vec<_>>();
            gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut left = fill.l;
            for (a, b) in gaps.into_iter().chain([(fill.r, fill.r)]) {
                let right = a.min(fill.r);
                if right - left > 1e-6 {
                    append(&mut moves, last, [left, y], false);
                    append(&mut moves, last, [right, y], true);
                }
                left = left.max(b);
            }
            if total + moves.len() > MAX_MOVES {
                return Err("Troppi movimenti per questa versione.".into());
            }
        }
    }
    if total + moves.len() > MAX_MOVES {
        return Err("Troppi movimenti per questa versione.".into());
    }
    Ok(moves)
}

fn append(out: &mut Vec<Segment>, last: &mut Point2, to: Point2, extrude: bool) {
    if *last != to {
        out.push(Segment {
            from: *last,
            to,
            extrude,
        });
        *last = to;
    }
}
fn validate_layout(shell: &[Rect]) -> Result<(), String> {
    for (i, &r) in shell.iter().enumerate() {
        if r.l >= r.r || r.b >= r.t {
            return Err(TOO_THIN.into());
        }
        if r.hole && shell.iter().filter(|s| !s.hole && s.encloses(r)).count() != 1 {
            return Err(TOO_THIN.into());
        }
        for &s in &shell[..i] {
            if r.intersects(s)
                && !((r.hole && !s.hole && s.encloses(r)) || (s.hole && !r.hole && r.encloses(s)))
            {
                return Err(TOO_THIN.into());
            }
        }
    }
    Ok(())
}
