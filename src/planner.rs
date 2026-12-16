use crate::{
    adaptive,
    geometry::{self as geo, Path, Shapes},
    infill::{self, Pattern},
    job::{Move, PrintLayer, Role, Section, Settings},
    profile::Process,
    slice::Point2,
};
use std::sync::atomic::{AtomicUsize, Ordering};

const MAX_MOVES: usize = 2_000_000;
const THIN: &str = "Una parete è troppo sottile per la larghezza di estrusione selezionata.";

struct Writer<'a> {
    moves: Vec<Move>,
    budget: &'a AtomicUsize,
    last: Point2,
}
impl Writer<'_> {
    fn path(
        &mut self,
        path: &Path,
        role: Role,
        width: f64,
        unsupported: &Shapes,
    ) -> Result<(), String> {
        if path.len() < 2 {
            return Ok(());
        }
        if self.budget.fetch_add(path.len(), Ordering::Relaxed) + path.len() > MAX_MOVES {
            return Err("Troppi movimenti per questa versione.".into());
        }
        let start = path[0];
        let before = self.moves.len();
        self.moves.push(Move {
            from: self.last,
            to: start,
            extrude: false,
            role: Role::Travel,
            contour: false,
            width: 0.,
        });
        let mut a = start;
        for &b in &path[1..] {
            if geo::distance(a, b) < 1e-5 {
                continue;
            }
            let mid = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
            let kind = if !unsupported.is_empty()
                && [a, mid, b]
                    .into_iter()
                    .any(|pt| geo::contains(unsupported, pt))
            {
                Role::Overhang
            } else {
                role
            };
            self.moves.push(Move {
                from: a,
                to: b,
                extrude: true,
                role: kind,
                contour: matches!(role, Role::Outer | Role::Thin),
                width,
            });
            a = b;
        }
        if self.moves.len() == before + 1 {
            self.moves.pop();
        } else {
            self.last = a;
        }
        Ok(())
    }
    fn beads(&mut self, paths: Vec<adaptive::Beads>, unsupported: &Shapes) -> Result<(), String> {
        for track in paths {
            let start = self.moves.len();
            self.path(&track.line, Role::Thin, track.widths[0], unsupported)?;
            let moves = &mut self.moves[start..];
            if moves.len() != track.widths.len() + 1 {
                return Err("Percorso adattivo degenere.".into());
            }
            for (m, width) in moves.iter_mut().skip(1).zip(track.widths) {
                m.width = width;
            }
        }
        Ok(())
    }
    fn fill(&mut self, lines: Vec<Path>, role: Role, width: f64) -> Result<(), String> {
        for line in lines {
            self.path(&line, role, width, &vec![])?
        }
        Ok(())
    }
}

// Interior shared by all neighbouring slices up to the requested skin depth.
fn covered(data: &[Section], i: usize, area: &Shapes, depth: u8, above: bool) -> Shapes {
    let mut remaining = area.clone();
    for step in 1..=depth as usize {
        let j = if above {
            i + step
        } else {
            i.wrapping_sub(step)
        };
        let Some(other) = data.get(j) else {
            return vec![];
        };
        remaining = geo::intersection(&remaining, &other.area);
        if remaining.is_empty() {
            break;
        }
    }
    remaining
}

fn bridge_lines(area: &Shapes, below: &Shapes, w: f64) -> (Vec<Path>, Vec<Path>) {
    let candidates = |vertical| {
        infill::raster(area, w, vertical, true)
            .into_iter()
            .partition::<Vec<_>, _>(|line| {
                geo::contains(below, line[0]) && geo::contains(below, *line.last().unwrap())
            })
    };
    let x = candidates(false);
    let y = candidates(true);
    let span = |paths: &[Path]| {
        paths
            .iter()
            .map(|p| geo::distance(p[0], *p.last().unwrap()))
            .sum::<f64>()
    };
    if span(&y.0) > span(&x.0) { y } else { x }
}

pub(crate) fn plan(
    data: &[Section],
    i: usize,
    s: Settings,
    p: Process,
    budget: &AtomicUsize,
    supports: &crate::supports::Layer,
) -> Result<PrintLayer, String> {
    let layer = &data[i];
    let mut out = Writer {
        moves: vec![],
        budget,
        last: [0.; 2],
    };
    let w = if i == 0 {
        p.first_width.unwrap_or(s.width)
    } else {
        s.width
    };
    let empty = vec![];
    let below = if i > 0 { &data[i - 1].area } else { &empty };
    let unsupported = if i == 0 {
        vec![]
    } else {
        geo::difference(&layer.area, &geo::inset(below, -layer.thickness))
    };
    let mut interior = vec![];
    let mut omitted_bounds = Vec::new();
    for original in &layer.area {
        let corrected;
        let region = if i == 0 && p.foot_compensation > 0. {
            corrected = geo::inset(&vec![original.clone()], p.foot_compensation);
            // Do not collapse a narrow band or disconnect two lobes.
            if corrected.len() == 1
                && corrected[0].len() == original.len()
                && !geo::inset(&corrected, w * 0.5).is_empty()
            {
                &corrected[0]
            } else {
                original
            }
        } else {
            original
        };
        let shape = vec![region.clone()];
        let first = geo::inset(&shape, w / 2.);
        let core = geo::inset(&shape, w * p.walls as f64);
        let min = (w * p.bead_min).max(s.height);
        if p.adaptive && core.is_empty() {
            if let Some((line, width)) = geo::thin_path(region, min, w * p.bead_max) {
                out.path(&line, Role::Thin, width, &unsupported)?;
                continue;
            }
            if let Some(tracks) =
                adaptive::band(region, w, min, p).or_else(|| adaptive::strip(region, w, min, p))
            {
                out.beads(tracks, &unsupported)?;
                continue;
            }
            if first.is_empty() || geo::inset(&shape, w * 0.68).is_empty() {
                let tracks = adaptive::skeleton(region, w, min, p);
                if !tracks.is_empty() {
                    out.beads(tracks, &unsupported)?;
                    continue;
                }
            }
        }
        if first.is_empty() {
            if layer.area.len() > 1 {
                omitted_bounds.push(geo::bounds(&shape));
                continue;
            }
            return Err(format!("{THIN} Z {:.3} mm.", layer.z));
        }
        if p.adaptive && region[0].len() > 4 {
            // Recover narrow branches lost during the first erosion. A
            // morphological opening isolates them from the regular walls.
            let opened = geo::inset(&first, -w * 0.5);
            for branch in geo::difference(&shape, &opened) {
                let bounds = geo::bounds(&vec![branch.clone()]);
                if geo::distance(bounds[0], bounds[1]) < w {
                    continue;
                }
                let tracks = adaptive::skeleton(&branch, w, min, p);
                out.beads(tracks, &unsupported)?;
            }
        }
        for j in 0..p.walls {
            let shell = if j == 0 {
                first.clone()
            } else {
                geo::inset(&shape, w * (j as f64 + 0.5))
            };
            if shell.is_empty() {
                break;
            }
            for (idx, mut ring) in shell.into_iter().flat_map(|v| v.into_iter().enumerate()) {
                ring = geo::simplify_ring(&ring, 0.0005);
                // Regular faceted bores need the full outer land. Avoid
                // replacing every vertex of a concentric annulus by midpoints.
                if p.adaptive && idx == 0 && (region.len() == 1 || !geo::regular_ring(&ring)) {
                    ring = geo::facet_centres(&ring, w);
                }
                ring.push(ring[0]);
                out.path(
                    &ring,
                    if j == 0 { Role::Outer } else { Role::Inner },
                    w,
                    &unsupported,
                )?;
            }
        }
        interior.extend(core);
    }
    if out.moves.is_empty() {
        return Err(THIN.into());
    }
    if !interior.is_empty() {
        // Extend unsupported fill into solid material to anchor both ends.
        let spans = geo::intersection(&interior, &geo::inset(&unsupported, -w * 2.));
        if !spans.is_empty() {
            let (bridges, overhangs) = bridge_lines(&spans, below, w);
            out.fill(bridges, Role::Bridge, w)?;
            out.fill(overhangs, Role::Overhang, w)?;
            interior = geo::difference(&interior, &spans);
        }
        let rest = covered(data, i, &interior, p.bottom, false);
        let bottom = geo::difference(&interior, &rest);
        let core = covered(data, i, &rest, p.top, true);
        let top = geo::difference(&rest, &core);
        let vertical = i % 2 == 1;
        out.fill(infill::raster(&bottom, w, vertical, true), Role::Bottom, w)?;
        out.fill(infill::raster(&top, w, vertical, true), Role::Top, w)?;
        if p.density > 0. && !core.is_empty() {
            let pitch = w / p.density;
            let lines = match p.pattern {
                Pattern::Rectilinear => infill::raster(&core, pitch, vertical, p.density == 1.),
                Pattern::Grid => {
                    let mut lines = infill::raster(&core, 2. * pitch, false, false);
                    lines.extend(infill::raster(&core, 2. * pitch, true, false));
                    lines
                }
                Pattern::Gyroid => infill::gyroid(&core, pitch, layer.z)?,
            };
            out.fill(lines, Role::Infill, w)?;
        }
    }
    for (role, path) in &supports.paths {
        out.path(path, *role, s.width, &empty)?;
    }
    Ok(PrintLayer {
        unresolved: supports.warnings.clone(),
        z: layer.z,
        thickness: layer.thickness,
        moves: out.moves,
        omitted: omitted_bounds.len(),
        omitted_bounds,
    })
}
