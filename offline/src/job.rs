mod estimate;
pub use estimate::{JobEstimate, Statistics};
mod polygon;
mod thin;

use crate::{
    mesh::Mesh,
    profile::Profile,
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallMode {
    #[default]
    Fixed,
    Variable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveRole {
    Travel,
    OuterWall,
    InnerWall,
    SolidInfill,
    SparseInfill,
}

#[derive(Debug)]
pub struct Move {
    pub role: MoveRole,
    pub from: Point2,
    pub to: Point2,
    pub extrude: bool,
    /// Effective line width in millimetres. Travel has zero width.
    pub width: f64,
}
#[derive(Debug)]
pub struct PrintLayer {
    pub z: f64,
    pub thickness: f64,
    pub moves: Vec<Move>,
}
#[derive(Debug)]
pub struct Job {
    profile: Profile,
    layers: Vec<PrintLayer>,
    warnings: Vec<String>,
    estimate: JobEstimate,
}
#[derive(Clone, Copy, Debug)]
struct Rect {
    l: f64,
    b: f64,
    r: f64,
    t: f64,
    hole: bool,
}

const TOO_THIN: &str = "Una parete è troppo sottile per la larghezza di estrusione selezionata.";
const MAX_MOVES: usize = 1_000_000;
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
        Self::prepare_with_mode(mesh, s, WallMode::Fixed)
    }

    pub fn prepare_with_mode(mesh: &Mesh, s: Settings, mode: WallMode) -> Result<Self, String> {
        Self::prepare_with_profile(mesh, &Profile::from_settings(s, mode), s.position)
    }

    pub fn prepare_with_profile(
        mesh: &Mesh,
        profile: &Profile,
        position: Point2,
    ) -> Result<Self, String> {
        profile.validate()?;
        let s = profile.settings(position);
        let process = profile.process;
        let mut geometry = contours(mesh, s.volume, s.position, s.height)?;
        let mut layers = Vec::with_capacity(geometry.len());
        let mut path = Toolpath::new(s.volume);
        let minimum = (process.wall_mode == WallMode::Variable).then_some(s.height.max(0.15));
        let legacy = process.wall_count == 1
            && process.infill_density_percent == 100
            && process.top_solid_layers == 0
            && process.bottom_solid_layers == 0;
        let mut sections = Vec::new();
        for layer in &mut geometry {
            if layer.contours.is_empty() || layer.contours.len() > 32 {
                return Err("Lo strato deve contenere da 1 a 32 contorni.".into());
            }
            if !legacy {
                sections.push(geo::MultiPolygon(polygon::regions(std::mem::take(
                    &mut layer.contours,
                ))?));
            }
        }
        let mut reduced_layers = 0;
        let mut fewest = process.wall_count;
        for (i, layer) in geometry.into_iter().enumerate() {
            if legacy {
                layer_paths(layer.contours, s.width, minimum, &mut path)?;
            } else {
                let actual = polygon::layer(&sections, i, process, minimum, &mut path)?;
                if actual < process.wall_count {
                    reduced_layers += 1;
                    fewest = fewest.min(actual);
                }
            }
            layers.push(PrintLayer {
                z: layer.top,
                thickness: layer.thickness,
                moves: std::mem::take(&mut path.moves),
            });
        }
        let mut warnings = Vec::new();
        if reduced_layers > 0 {
            warnings.push(format!(
                "Pareti ridotte in {reduced_layers} strati. Minimo locale {fewest} su {}.",
                process.wall_count
            ));
        }
        Ok(Self {
            estimate: JobEstimate::calculate(&layers, profile),
            layers,
            warnings,
            profile: profile.clone(),
        })
    }
    pub fn estimate(&self) -> &JobEstimate {
        &self.estimate
    }
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn layers(&self) -> &[PrintLayer] {
        &self.layers
    }

    pub fn simulation_gcode(&self) -> String {
        let mut code = String::from(
            "; SIMULATION ONLY - NOT FOR PRINTERS\n; No hardware profile, startup or homing sequence\nG21\nG90\nM83\n",
        );
        let process = self.profile.process;
        let feed = |speed: f64| {
            format!("{:.3}", speed * 60.)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        };
        let extrusion = feed(process.extrusion_mm_s);
        let travel = feed(process.travel_mm_s);
        let z = feed(process.z_mm_s);
        let area = PI * (self.profile.printer.filament_mm / 2.).powi(2);
        for (i, l) in self.layers.iter().enumerate() {
            writeln!(code, ";LAYER:{i}\nG1 Z{:.6} F{z}", l.z).unwrap();
            for m in &l.moves {
                write!(code, "G1 X{:.6} Y{:.6}", m.to[0], m.to[1]).unwrap();
                if m.extrude {
                    let flow = m.width * l.thickness / area;
                    let len = m.length();
                    writeln!(code, " E{:.7} F{extrusion}", len * flow).unwrap();
                } else {
                    writeln!(code, " F{travel}").unwrap();
                }
            }
        }
        code
    }
}

// One cursor across layers. Both generators share the same bounds and move budget.
struct Toolpath {
    volume: Volume,
    last: Point2,
    remaining: usize,
    moves: Vec<Move>,
}

impl Toolpath {
    fn new(volume: Volume) -> Self {
        Self {
            volume,
            last: [0., 0.],
            remaining: MAX_MOVES,
            moves: vec![],
        }
    }
    fn travel(&mut self, to: Point2) -> Result<(), String> {
        self.push(to, 0., MoveRole::Travel)
    }
    fn push(&mut self, to: Point2, width: f64, role: MoveRole) -> Result<(), String> {
        debug_assert_eq!(role == MoveRole::Travel, width == 0.);
        if width != 0. && !(0.15..=1.2).contains(&width) {
            return Err(TOO_THIN.into());
        }
        if !(0.0..=self.volume.x).contains(&to[0]) || !(0.0..=self.volume.y).contains(&to[1]) {
            return Err("Movimento fuori dal piatto.".into());
        }
        if self.last != to {
            self.remaining = self
                .remaining
                .checked_sub(1)
                .ok_or("Troppi movimenti per questa versione.")?;
            self.moves.push(Move {
                role,
                from: self.last,
                to,
                extrude: width > 0.,
                width,
            });
            self.last = to;
        }
        Ok(())
    }
}

// Preserve the deterministic v1 rectangle raster and path order.
fn layer_paths(
    contours: Vec<Vec<Point2>>,
    width: f64,
    minimum: Option<f64>,
    path: &mut Toolpath,
) -> Result<(), String> {
    let Some(rects) = contours
        .iter()
        .map(|c| Rect::from_ring(c))
        .collect::<Option<Vec<_>>>()
    else {
        return polygon::paths(contours, width, minimum, path);
    };
    validate_layout(&rects).map_err(|_| polygon::INVALID)?;
    let shell = rects
        .iter()
        .map(|r| r.shrink(width / 2.))
        .collect::<Vec<_>>();
    // Account for section rounding when the gap is exactly one nominal width.
    if minimum.is_some()
        && validate_layout(&shell.iter().map(|r| r.shrink(5e-6)).collect::<Vec<_>>()).is_err()
    {
        return polygon::paths(contours, width, minimum, path);
    }
    validate_layout(&shell)?;

    for r in shell {
        let p = r.outline();
        path.travel(p[0])?;
        for dest in &p[1..] {
            path.push(*dest, width, MoveRole::OuterWall)?;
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
                    path.travel([left, y])?;
                    path.push([right, y], width, MoveRole::SolidInfill)?;
                }
                left = left.max(b);
            }
        }
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_checks_bounds_and_counts_travel_and_extrusion_across_layers() {
        let mut path = Toolpath::new(Volume {
            x: 10.,
            y: 10.,
            z: 10.,
        });
        path.remaining = 2;
        assert!(path.travel([f64::NAN, 1.]).is_err());
        assert!(path.push([1., 11.], 0.4, MoveRole::OuterWall).is_err());
        path.travel([1., 1.]).unwrap();
        path.push([2., 2.], 0.4, MoveRole::OuterWall).unwrap();
        path.moves.clear();
        assert!(path.travel([3., 3.]).is_err());
        assert!(path.moves.is_empty());
    }
}
