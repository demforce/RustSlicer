use crate::{
    convex::{ConvexSection, horizontal_span},
    mesh::Mesh,
    polygon::{RASTER_BUDGET, moves_for_layer},
    slice::{Point2, Volume, contours},
};
use std::{f64::consts::PI, fmt::Write};

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub volume: Volume,
    pub position: Point2,
    pub height: f64,
    pub width: f64,
}
#[derive(Debug)]
pub struct Move {
    pub from: Point2,
    pub to: Point2,
    pub extrude: bool,
}
#[derive(Debug)]
pub struct PrintLayer {
    pub z: f64,
    pub thickness: f64,
    pub moves: Vec<Move>,
}
#[derive(Debug)]
pub struct Job {
    layers: Vec<PrintLayer>,
    width: f64,
}
#[derive(Clone, Copy, Debug)]
struct Rect {
    l: f64,
    b: f64,
    r: f64,
    t: f64,
    hole: bool,
}

pub(crate) const TOO_THIN: &str =
    "Una parete è troppo sottile per la larghezza di estrusione selezionata.";
const MAX_MOVES: usize = 1_000_000;
pub(crate) const TOO_MANY_MOVES: &str = "Troppi movimenti per questa versione.";
impl Rect {
    fn from_ring(ring: &[Point2]) -> Option<Self> {
        if ring.len() != 5 {
            return None;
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
            return None;
        }
        let sum = ring
            .windows(2)
            .map(|p| p[0][0] * p[1][1] - p[0][1] * p[1][0])
            .sum::<f64>();
        Some(Self {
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
    pub fn prepare(mesh: &Mesh, s: Settings) -> Result<Self, String> {
        if !s.width.is_finite() || !(0.15..=1.2).contains(&s.width) || s.height > s.width {
            return Err("Larghezza di estrusione non valida per questo strato.".into());
        }
        let geometry = contours(mesh, s.volume, s.position, s.height)?;
        let mut layers = Vec::new();
        let mut last = [0., 0.];
        let mut total = 0usize;
        let mut raster_budget = RASTER_BUDGET;
        for layer in geometry {
            let rects = layer
                .contours
                .iter()
                .map(|c| Rect::from_ring(c))
                .collect::<Option<Vec<_>>>();
            let rectangular = rects.and_then(|rects| {
                if rects.is_empty() || rects.len() > 32 {
                    return None;
                }
                let shell = rects
                    .iter()
                    .map(|r| r.shrink(s.width / 2.))
                    .collect::<Vec<_>>();
                validate_layout(&shell).ok().map(|()| (rects, shell))
            });
            let Some((rects, shell)) = rectangular else {
                let moves = if let [ring] = layer.contours.as_slice()
                    && let Some(section) = ConvexSection::from_ring(ring)
                {
                    convex_moves(&section, s.width, &mut last, MAX_MOVES - total)?
                } else {
                    if layer.contours.is_empty() {
                        return Err("Lo strato non contiene una sezione stampabile.".into());
                    }
                    moves_for_layer(
                        &layer.contours,
                        s.width,
                        &mut last,
                        MAX_MOVES - total,
                        &mut raster_budget,
                    )?
                };
                total += moves.len();
                layers.push(PrintLayer {
                    z: layer.top,
                    thickness: layer.thickness,
                    moves,
                });
                continue;
            };
            let mut moves = Vec::new();
            for r in shell {
                let p = r.outline();
                append(&mut moves, &mut last, p[0], false);
                for dest in &p[1..] {
                    append(&mut moves, &mut last, *dest, true);
                }
            }
            // In the first engine every layer uses a solid raster.  The 1.0-width
            // inset puts infill adjacent to the wall's nominal inner edge.
            for outer in rects.iter().copied().filter(|r| !r.hole) {
                let fill = outer.shrink(s.width);
                let holes = rects
                    .iter()
                    .copied()
                    .filter(|r| r.hole && outer.encloses(*r))
                    .map(|r| r.shrink(s.width))
                    .collect::<Vec<_>>();
                let rows = ((fill.t - fill.b) / s.width).ceil().max(0.) as usize;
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
                            append(&mut moves, &mut last, [left, y], false);
                            append(&mut moves, &mut last, [right, y], true);
                        }
                        left = left.max(b);
                    }
                    if total + moves.len() > MAX_MOVES {
                        return Err(TOO_MANY_MOVES.into());
                    }
                }
            }
            if total + moves.len() > MAX_MOVES {
                return Err(TOO_MANY_MOVES.into());
            }
            total += moves.len();
            layers.push(PrintLayer {
                z: layer.top,
                thickness: layer.thickness,
                moves,
            });
        }
        Ok(Self {
            layers,
            width: s.width,
        })
    }
    pub fn layers(&self) -> &[PrintLayer] {
        &self.layers
    }

    pub fn simulation_gcode(&self) -> String {
        let mut code = String::from(
            "; SIMULATION ONLY - NOT FOR PRINTERS\n; No hardware profile, startup or homing sequence\nG21\nG90\nM83\n",
        );
        for (i, l) in self.layers.iter().enumerate() {
            let flow = self.width * l.thickness / (PI * 0.875_f64.powi(2));
            writeln!(code, ";LAYER:{i}\nG1 Z{:.6} F600", l.z).unwrap();
            for m in &l.moves {
                write!(code, "G1 X{:.6} Y{:.6}", m.to[0], m.to[1]).unwrap();
                if m.extrude {
                    let len = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
                    writeln!(code, " E{:.7} F1200", len * flow).unwrap();
                } else {
                    code.push_str(" F3600\n");
                }
            }
        }
        code
    }
}
fn convex_moves(
    section: &ConvexSection<'_>,
    width: f64,
    last: &mut Point2,
    budget: usize,
) -> Result<Vec<Move>, String> {
    let shell = section.inset(width / 2.).ok_or(TOO_THIN)?;
    let mut moves = Vec::new();
    append(&mut moves, last, shell[0], false);
    for dest in shell.iter().skip(1).chain(&shell[..1]) {
        append(&mut moves, last, *dest, true);
    }
    if moves.len() > budget {
        return Err(TOO_MANY_MOVES.into());
    }
    if let Some(fill) = section.inset(width) {
        let bottom = fill.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let top = fill.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        let rows = ((top - bottom) / width).ceil() as usize;
        let pitch = (top - bottom) / rows as f64;
        for i in 0..rows {
            let y = bottom + (i as f64 + 0.5) * pitch;
            if let Some((x0, x1)) = horizontal_span(&fill, y) {
                append(&mut moves, last, [x0, y], false);
                append(&mut moves, last, [x1, y], true);
                if moves.len() > budget {
                    return Err(TOO_MANY_MOVES.into());
                }
            }
        }
    }
    Ok(moves)
}

pub(crate) fn append(out: &mut Vec<Move>, last: &mut Point2, to: Point2, extrude: bool) {
    if *last != to {
        out.push(Move {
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
