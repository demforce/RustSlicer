use super::{
    Job, MAX_MOVES, Move, Point2, PrintLayer, Segment, Settings, clearance, paths, validate_width,
};
use crate::{
    machine::{BAMBU, Machine, Toolhead},
    mesh::{Mesh, Point, Triangle},
    process::{self, Plate},
    slice::{MAX_LAYERS, layout, section},
};

const SHAPE: &str = "Lo slicing non planare richiede fondo piano, pareti verticali e una sola superficie superiore senza sbalzi.";
const LIMIT: &str = "Troppi segmenti per lo slicing non planare.";
const EPS: f64 = 1e-8;

// paths() emits closed rectangular walls, then horizontal fill strokes.
// Reorder strokes before splitting at triangle edges so collision checks,
// preview and both A1 dosage models see the same directed lines.
fn serpentine(path: &mut Vec<Segment>, wall_count: usize) {
    path.retain(|m| m.extrude);
    let rows = &mut path[wall_count * 4..];
    rows.sort_by(|a, b| {
        a.from[0]
            .total_cmp(&b.from[0])
            .then(a.to[0].total_cmp(&b.to[0]))
            .then(a.from[1].total_cmp(&b.from[1]))
    });
    for strip in rows.chunk_by_mut(|a, b| a.from[0] == b.from[0] && a.to[0] == b.to[0]) {
        for row in strip.iter_mut().skip(1).step_by(2) {
            std::mem::swap(&mut row.from, &mut row.to);
        }
    }
}

// Diagnostic raster for the A1 motion regression. Lines x+y=k are
// clipped to the inner rectangle. Measure pitch perpendicular to the lines.
fn diagonal(path: &mut Vec<Segment>, rings: &[Vec<Point2>], width: f64) -> Result<(), String> {
    let [ring] = rings else {
        return Err("La prova diagonale richiede un solo rettangolo senza fori.".into());
    };
    let r = super::Rect::from_ring(ring)?.shrink(width);
    if r.l >= r.r || r.b >= r.t {
        return Err(super::TOO_THIN.into());
    }
    let span = (r.r - r.l) + (r.t - r.b);
    let count = (span / (width * std::f64::consts::SQRT_2)).ceil() as usize;
    if count > MAX_MOVES - 4 {
        return Err(LIMIT.into());
    }
    path.truncate(4);
    for i in 0..count {
        let k = r.l + r.b + span * (i as f64 + 0.5) / count as f64;
        let a = [(k - r.t).max(r.l), (k - r.l).min(r.t)];
        let b = [(k - r.b).min(r.r), (k - r.r).max(r.b)];
        let (from, to) = if i % 2 == 0 { (a, b) } else { (b, a) };
        path.push(Segment {
            from,
            to,
            extrude: true,
        });
    }
    Ok(())
}

impl Plate {
    pub fn a1_settings(&self, mesh: &Mesh) -> Settings {
        let position = std::array::from_fn(|i| {
            let (lo, hi) = mesh
                .triangles()
                .iter()
                .flatten()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                    (a.min(v[i]), b.max(v[i]))
                });
            128. + self.offset[i] - (lo + hi) * 0.5
        });
        Settings {
            position,
            volume: BAMBU[0].volume,
            height: self.height,
            width: self.width,
        }
    }
}
enum Strategy<'a> {
    Classic,
    Diagnostic,
    Advanced(&'a Plate),
}

impl Job {
    /// Slice a vertical-sided solid between a flat bed and a triangulated height field.
    pub fn prepare_non_planar(mesh: &Mesh, s: Settings) -> Result<Self, String> {
        Self::prepare_with_head(mesh, s, BAMBU[0].head)
    }

    pub fn prepare_with_head(mesh: &Mesh, s: Settings, head: Toolhead) -> Result<Self, String> {
        Self::plan(mesh, s, head, if head.cad { 0.08 } else { 0.02 }).and_then(Self::checked)
    }

    pub(crate) fn checked(
        (job, conflict): (Self, Option<clearance::Conflict>),
    ) -> Result<Self, String> {
        match conflict {
            Some(warning) => Err(warning.message),
            None => Ok(job),
        }
    }

    pub(crate) fn plan(
        mesh: &Mesh,
        s: Settings,
        head: Toolhead,
        minimum: f64,
    ) -> Result<(Self, Option<clearance::Conflict>), String> {
        validate_width(s)?;
        head.validate()?;
        let (bottom, _, _) = layout(mesh, s.volume, s.position, s.height)?;
        let roof = surface(mesh, bottom, s.position)?;
        Self::plan_roof(mesh, s, head, minimum, bottom, &roof)
    }

    pub(super) fn plan_roof(
        mesh: &Mesh,
        s: Settings,
        head: Toolhead,
        minimum: f64,
        bottom: f64,
        roof: &[Triangle],
    ) -> Result<(Self, Option<clearance::Conflict>), String> {
        Self::raster(mesh, s, head, minimum, bottom, roof, Strategy::Classic)
    }

    fn raster(
        mesh: &Mesh,
        s: Settings,
        head: Toolhead,
        minimum: f64,
        bottom: f64,
        roof: &[Triangle],
        strategy: Strategy,
    ) -> Result<(Self, Option<clearance::Conflict>), String> {
        let extent = roof.iter().flatten().map(|p| p[2]).fold(0., f64::max);
        let count = ((extent / s.height - 1e-10).ceil() as usize).max(1);
        let first = s.height.min(extent);
        let parts = head.parts();
        let limits = roof
            .iter()
            .map(|&t| super::slope::analyze(t, &head, &parts))
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(l) = limits.iter().find(|l| l.angle >= head.slope_limit()) {
            return Err(format!(
                "Pendenza {:.2}° presso X{:.2} Y{:.2}. Limite ugello {:.2}°.",
                l.angle,
                l.center[0],
                l.center[1],
                head.slope_limit()
            ));
        }
        let angle = limits.iter().map(|l| l.angle).fold(0., f64::max);
        // atan(f * tan(angle)) is concave in f >= 0. The first step
        // changes the normal the most, so bounding it bounds every step.
        let gradient = angle.to_radians().tan();
        let steps = (gradient / head.step_deg.to_radians().tan() - 1e-10).ceil() as usize;
        let nominal = count;
        let low = roof.iter().flatten().map(|p| p[2]).fold(extent, f64::min);
        let count = if head.cad && (angle > 0. || count > 1) {
            // Keep the first layer planar and the final surface unchanged.
            // Every intermediate height is affine on each triangle, so the
            // minimum and maximum step occur at roof vertices.
            let min_steps = (((extent - first - EPS) / s.width.min(0.28)).ceil() as usize)
                .max(steps)
                .max(if angle > 0. { 2 } else { 1 });
            let max_steps = ((low - first + EPS) / minimum).floor() as usize;
            if min_steps > max_steps || first > 0.28 + EPS {
                return Err("Progressione CAD impossibile con lo spessore locale e il passo angolare richiesti.".into());
            }
            // Estimate how far the uphill edge of a previous ribbon can
            // rise under the flat tip. At step n its gradient is scaled by
            // (n-1)/n. Exact swept checks still decide exportability.
            let reach = (head.tip_diameter + s.width) / 2.;
            let preferred = roof
                .iter()
                .zip(&limits)
                .filter(|(_, l)| l.angle > 0.)
                .map(|(face, l)| {
                    let rise = l.angle.to_radians().tan() * reach;
                    let gap = face
                        .iter()
                        .map(|v| v[2] - first)
                        .fold(f64::INFINITY, f64::min);
                    ((gap / rise).floor() as usize).saturating_add(1)
                })
                .min()
                .unwrap_or(max_steps);
            1 + (nominal - 1).min(preferred).clamp(min_steps, max_steps)
        } else if angle > 0. {
            count.max(steps.saturating_add(1)).max(3)
        } else {
            count
        };
        if count > MAX_LAYERS {
            return Err("Troppi strati per la progressione angolare richiesta.".into());
        }
        let required = first + minimum * (count - 1) as f64;
        if first + EPS < minimum || roof.iter().flatten().any(|p| p[2] + EPS < required) {
            let mm = format!("{minimum:.2}").replace('.', ",");
            return Err(format!(
                "Altezza insufficiente per {count} strati con primo strato piano e spessore locale minimo di {mm} mm."
            ));
        }
        if extent + head.clearance > s.volume.z {
            return Err("Spazio Z insufficiente per sollevare l’ugello.".into());
        }
        let rings = section(mesh, bottom + first / 2., s.position)?;
        let mut profile = Vec::new();
        let mut warning = None;
        let advanced = if let Strategy::Advanced(p) = strategy {
            Some((p, process::footprint(p, &rings, count)?))
        } else {
            let mut path = paths(&rings, s.width, &mut [0., 0.], 0)?;
            if head.cad {
                serpentine(&mut path, rings.len());
                if matches!(strategy, Strategy::Diagnostic) {
                    diagonal(&mut path, &rings, s.width)?;
                }
            }
            if path.len().saturating_mul(roof.len()) > 30_000_000 {
                return Err(LIMIT.into());
            }

            // Every layer shares the same XY footprint. Intersect each extrusion
            // just once, preserving the breakpoints at all changes of slope.

            for segment in path.iter().filter(|m| m.extrude) {
                project(segment, roof, &mut profile)?;
                if profile.len() > MAX_MOVES / count {
                    return Err(LIMIT.into());
                }
            }

            warning = clearance::check_paths(roof, &profile, head, count, first, s.width)?;
            None
        };
        let mut work = 0usize;
        let mut layers = Vec::with_capacity(count);
        let mut cursor = [0.; 3];
        let mut total = 0;
        for i in 0..count {
            let mut tuning = Vec::new();
            if let Some((p, plan)) = &advanced {
                profile.clear();
                let lines = &plan[i].lines;
                if lines.len().saturating_mul(roof.len()) > 30_000_000 {
                    return Err(LIMIT.into());
                }
                let xy = |[x, y, _]: Point| [x, y].map(|v| (v * 1e6).round() / 1e6);
                for line in lines {
                    let segment = Segment {
                        from: xy(line.a),
                        to: xy(line.b),
                        extrude: true,
                    };
                    let begin = profile.len();
                    project(&segment, roof, &mut profile)
                        .map_err(|e| format!("{e} {:?} → {:?}", segment.from, segment.to))?;
                    // Intersections within one output unit of a vertex would
                    // serialize to a zero-length G1. Keep both line endpoints
                    // and merge the sub-micron sliver into its neighbour.
                    let mut j = begin;
                    while j < profile.len() && profile.len() > begin + 1 {
                        let [a, b] = profile[j];
                        if (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-6 {
                            if j + 1 < profile.len() {
                                profile[j + 1][0] = a;
                            } else {
                                profile[j - 1][1] = b;
                            }
                            profile.remove(j);
                        } else {
                            j += 1
                        }
                    }
                    if profile.len() + total > MAX_MOVES {
                        return Err(LIMIT.into());
                    }
                    tuning.resize(profile.len(), (line.role, line.speed.min(40.), p.max_flow));
                }
                work = work.saturating_add(profile.len().saturating_mul(roof.len()));
                if work > 30_000_000 {
                    return Err(LIMIT.into());
                }
                // Variable infill cannot use the last layer as a proxy for earlier paths.
                if i > 0 && warning.is_none() {
                    let at_layer = |[x, y, z]: Point| [x, y, layer_z(z, first, i, count)];
                    let faces: Vec<_> = roof.iter().map(|t| t.map(at_layer)).collect();
                    let paths: Vec<_> = profile.iter().map(|line| line.map(at_layer)).collect();
                    warning = clearance::check_paths(&faces, &paths, head, i + 1, first, s.width)?;
                }
            }
            if i + 1 == count
                && warning.is_none()
                && let Some((face, l)) = limits.iter().enumerate().find(|(_, l)| l.angle >= l.limit)
            {
                // A face can extend past the last line centre. Highlight its
                // nearest path as a preventive warning, not a measured contact.
                let distance = |p: Point| (p[0] - l.center[0]).hypot(p[1] - l.center[1]);
                let segment = (0..profile.len())
                    .min_by(|&i, &j| distance(profile[i][0]).total_cmp(&distance(profile[j][0])))
                    .unwrap();
                warning = Some(clearance::Conflict {
                    layer: count - 1,
                    segment,
                    face,
                    message: format!(
                        "Pendenza {:.2}° presso X{:.2} Y{:.2}. Limite testina {:.2}° ({})",
                        l.angle, l.center[0], l.center[1], l.limit, l.component
                    ),
                });
            }
            let z = layer_z(extent, first, i, count) + head.clearance;
            let mut moves = Vec::new();
            for (index, &[a, b]) in profile.iter().enumerate() {
                let start = [a[0], a[1], layer_z(a[2], first, i, count)];
                let end = [b[0], b[1], layer_z(b[2], first, i, count)];
                if cursor[..2] != start[..2] {
                    // Travel above the highest Z of this layer, including across holes.
                    let lift = [cursor[0], cursor[1], z];
                    push(&mut moves, &mut cursor, lift, 0.);
                    push(&mut moves, &mut cursor, [a[0], a[1], z], 0.);
                }
                push(&mut moves, &mut cursor, start, 0.);
                let thickness = if i == 0 {
                    first
                } else {
                    ((a[2] + b[2]) / 2. - first) / (count - 1) as f64
                };
                if !tuning.is_empty() && (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-6 {
                    return Err("Frammento CAD sotto la risoluzione XYZ.".into());
                }
                push(&mut moves, &mut cursor, end, thickness);
                if let Some(&(role, speed, max_flow)) = tuning.get(index) {
                    moves.last_mut().unwrap().process =
                        Some((role, speed.min(max_flow / (s.width * thickness * 0.98))));
                }
                if total + moves.len() > MAX_MOVES {
                    return Err(LIMIT.into());
                }
            }
            total += moves.len();
            layers.push(PrintLayer {
                z,
                max_slope_deg: (gradient * i as f64 / (count - 1).max(1) as f64)
                    .atan()
                    .to_degrees(),
                thickness: if i == 0 {
                    first
                } else {
                    (extent - first) / (count - 1) as f64
                },
                moves,
            });
        }
        Ok((
            Self {
                planar: None,
                layers,
                width: s.width,
                non_planar: true,
                head: Some(head),
                roof: if head.cad { roof.to_vec() } else { Vec::new() },
                cad_layers: head.cad.then(|| {
                    let n = (count - 1).max(1) as f64;
                    super::CadLayers {
                        nominal,
                        minimum: if count == 1 {
                            first
                        } else {
                            first.min((low - first) / n)
                        },
                        maximum: first.max((extent - first) / n),
                    }
                }),
                limits,
                correction: None,
                process: advanced.map(|(p, _)| Box::new(p.clone())),
            },
            warning,
        ))
    }
}

// G1 coordinates are rounded to six decimal places. Each deposit must
// stay on a single affine face, including both endpoints. Recompute the
// local progression without assuming any correspondence between XY paths.
pub(super) fn check_replay(
    roof: &[Triangle],
    layers: &[PrintLayer],
    head: Toolhead,
    deposits: usize,
) -> Result<(), String> {
    let n = layers.len();
    let err = "Superficie o progressione A1 incoerente.";
    if roof.len().saturating_mul(deposits) > 30_000_000 {
        return Err(LIMIT.into());
    }
    let parts = head.parts();
    for &face in roof {
        let l = super::slope::analyze(face, &head, &parts)?;
        if l.angle >= l.limit
            || l.angle >= head.slope_limit()
            || (n > 1
                && (l.angle.to_radians().tan() / (n - 1) as f64)
                    .atan()
                    .to_degrees()
                    > head.step_deg + 1e-8)
        {
            return Err(err.into());
        }
        for [x, y, z] in face {
            if !(0.0..=256.).contains(&x)
                || !(0.0..=256.).contains(&y)
                || !(0.2..=256.).contains(&z)
                || (n == 1 && (z - 0.2).abs() > 1e-8)
                || (n > 1 && !(0.079999..=0.280001).contains(&((z - 0.2) / (n - 1) as f64)))
            {
                return Err(err.into());
            }
        }
    }
    for (i, l) in layers.iter().enumerate() {
        for m in l.moves.iter().filter(|m| m.extrude) {
            if !roof.iter().any(|&[a, b, c]| {
                let on_face = |p: Point2, z: f64| {
                    let area = side(a, b, [c[0], c[1]]);
                    let top = a[2]
                        + ((b[2] - a[2]) * side(c, a, p) + (c[2] - a[2]) * side(a, b, p)) / area;
                    (layer_z(top, 0.2, i, n) - z).abs() <= 0.000002
                        && [(a, b), (b, c), (c, a)]
                            .into_iter()
                            .all(|(u, v)| side(u, v, p) >= -1e-6 * (u[0] - v[0]).hypot(u[1] - v[1]))
                };
                on_face(m.from, m.from_z) && on_face(m.to, m.to_z)
            }) {
                return Err(err.into());
            }
        }
    }
    Ok(())
}

fn layer_z(top: f64, first: f64, i: usize, count: usize) -> f64 {
    if i == 0 {
        first
    } else if i == count - 1 {
        top
    } else {
        first + (top - first) * (i as f64 / (count - 1) as f64)
    }
}

fn push(moves: &mut Vec<Move>, cursor: &mut Point, end: Point, thickness: f64) {
    if *cursor != end {
        moves.push(Move {
            process: None,
            from: [cursor[0], cursor[1]],
            to: [end[0], end[1]],
            from_z: cursor[2],
            to_z: end[2],
            extrude: thickness > 0.,
            thickness,
        });
        *cursor = end;
    }
}

fn side(a: Point, b: Point, p: Point2) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

pub(super) fn surface(mesh: &Mesh, bottom: f64, offset: Point2) -> Result<Vec<Triangle>, String> {
    let mut roof = Vec::new();
    for &[a, b, c] in mesh.triangles() {
        let area = side(a, b, [c[0], c[1]]);
        let face = [a, b, c];
        if area < 0. {
            if face.iter().any(|p| p[2] != bottom) {
                return Err(SHAPE.into());
            }
        } else if area == 0. {
            // Require ordinary triangulated vertical walls spanning from the
            // bed to the roof. An internal vertical step is not a height field.
            if !face.iter().any(|p| p[2] == bottom)
                || !((a[..2] == b[..2]) || (b[..2] == c[..2]) || (c[..2] == a[..2]))
            {
                return Err(SHAPE.into());
            }
        } else {
            let tri = face.map(|[x, y, z]| [x + offset[0], y + offset[1], z - bottom]);
            roof.push(tri);
        }
    }
    if roof.is_empty() {
        return Err(SHAPE.into());
    }
    Ok(roof)
}

// Clip the segment's parameter interval against the three oriented half-planes.
// The triangle plane then gives an affine Z on the entire remaining interval.
fn clip(s: &Segment, [a, b, c]: Triangle) -> Option<(f64, f64, f64, f64)> {
    let (mut lo, mut hi) = (0_f64, 1_f64);
    for (p, q) in [(a, b), (b, c), (c, a)] {
        // The same collinear edge evaluated in reverse can otherwise
        // produce two different intersections from round-off alone.
        let tol = 1e-11 * (p[0] - q[0]).hypot(p[1] - q[1]);
        let signed = |point| {
            let v = side(p, q, point);
            if v.abs() <= tol { 0. } else { v }
        };
        let u = signed(s.from);
        let v = signed(s.to);
        if u < 0. && v < 0. {
            return None;
        }
        if u < 0. {
            lo = lo.max(u / (u - v));
        } else if v < 0. {
            hi = hi.min(u / (u - v));
        }
    }
    // Snap intersections at endpoints to avoid round-off creating tiny
    // extra segments where a perimeter corner lands on a shared edge.
    if lo < 1e-12 {
        lo = 0.;
    }
    if hi > 1. - 1e-12 {
        hi = 1.;
    }
    if hi - lo <= 1e-12 {
        return None;
    }
    let area = side(a, b, [c[0], c[1]]);
    let height = |t| {
        let p = xy(s, t);
        let z = a[2] + ((b[2] - a[2]) * side(c, a, p) + (c[2] - a[2]) * side(a, b, p)) / area;
        z.clamp(a[2].min(b[2]).min(c[2]), a[2].max(b[2]).max(c[2]))
    };
    Some((lo, hi, height(lo), height(hi)))
}

fn xy(s: &Segment, t: f64) -> Point2 {
    if t == 1. {
        return s.to;
    }
    std::array::from_fn(|j| s.from[j] + t * (s.to[j] - s.from[j]))
}

fn project(s: &Segment, roof: &[Triangle], out: &mut Vec<[Point; 2]>) -> Result<(), String> {
    let mut pieces: Vec<_> = roof.iter().filter_map(|&t| clip(s, t)).collect();
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    // A segment exactly on a shared edge belongs to both triangles.
    pieces.dedup_by(|a, b| {
        (a.0 - b.0).abs() < 1e-12
            && (a.1 - b.1).abs() < 1e-12
            && (a.2 - b.2).abs() < EPS
            && (a.3 - b.3).abs() < EPS
    });
    let mut t = 0.;
    let mut prev = out
        .last()
        .map(|pair| pair[1])
        .filter(|p| [p[0], p[1]] == s.from);
    for (lo, hi, z0, z1) in pieces {
        if !z0.is_finite() || !z1.is_finite() || (lo - t).abs() > 1e-12 {
            return Err(SHAPE.into());
        }
        let start = prev.unwrap_or([s.from[0], s.from[1], z0]);
        if (start[2] - z0).abs() > EPS {
            return Err(SHAPE.into());
        }
        let [x, y] = xy(s, hi);
        let end = [x, y, z1];
        out.push([start, end]);
        prev = Some(end);
        t = hi;
    }
    if t != 1. {
        return Err(SHAPE.into());
    }
    Ok(())
}

impl super::simulation::Simulation {
    /// Plan in the advanced plate's centered coordinate system. Never fall
    /// back to the rectangular raster or to an unverified toolhead.
    pub fn prepare_a1_process(
        mesh: &Mesh,
        plate: &Plate,
        machine: Machine,
    ) -> Result<Self, String> {
        plate.validate_a1()?;
        if machine.name != "A1" || !machine.head.cad || machine.max_drop != 0. {
            return Err("Seleziona A1 CAD senza correzione della superficie.".into());
        }
        let s = machine.settings_for(mesh, plate.a1_settings(mesh))?;
        machine.head.validate()?;
        let (bottom, _, _) = layout(mesh, s.volume, s.position, s.height)?;
        let roof = surface(mesh, bottom, s.position)?;
        let (job, warning) = Job::raster(
            mesh,
            s,
            machine.head,
            0.08,
            bottom,
            &roof,
            Strategy::Advanced(plate),
        )?;
        Ok(Self::verify(
            job,
            warning,
            &clearance::Envelope::new(machine.head),
        ))
    }

    /// Offline coverage of simultaneous XYZ deposition. Does not change the default slicer.
    pub fn a1_diagonal_test(mesh: &Mesh, settings: Settings) -> Result<Self, String> {
        let machine = BAMBU[0].with_cad(true)?;
        let s = machine.settings_for(mesh, settings)?;
        validate_width(s)?;
        machine.head.validate()?;
        let (bottom, _, _) = layout(mesh, s.volume, s.position, s.height)?;
        let roof = surface(mesh, bottom, s.position)?;
        let (job, warning) = Job::raster(
            mesh,
            s,
            machine.head,
            0.08,
            bottom,
            &roof,
            Strategy::Diagnostic,
        )?;
        Ok(Self::verify(
            job,
            warning,
            &clearance::Envelope::new(machine.head),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_edge_is_extruded_once_and_gaps_are_rejected() {
        let a = [0., 0., 1.];
        let b = [2., 0., 2.];
        let c = [2., 2., 2.];
        let d = [0., 2., 1.];
        let segment = Segment {
            from: [0., 0.],
            to: [2., 2.],
            extrude: true,
        };
        let mut profile = Vec::new();
        project(&segment, &[[a, b, c], [a, c, d]], &mut profile).unwrap();
        assert_eq!(profile, vec![[a, c]]);
        let crossing = Segment {
            from: [0., 1.],
            to: [2., 1.],
            extrude: true,
        };
        assert!(project(&crossing, &[[a, b, c]], &mut Vec::new()).is_err());
    }
}
