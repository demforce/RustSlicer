use super::*;
use geo::{
    Area, BooleanOps, Buffer, Coord, LineString, MultiPolygon, Polygon, Rect,
    algorithm::buffer::{BufferStyle, LineJoin},
};
use std::f64::consts::TAU;
type Shape = MultiPolygon<f64>;
fn empty() -> Shape {
    MultiPolygon(vec![])
}
fn rect([x, y, a, b]: [f64; 4]) -> Shape {
    MultiPolygon(vec![Rect::new((x, y), (a, b)).to_polygon()])
}
fn offset(shape: &Shape, d: f64) -> Shape {
    if shape.0.is_empty() || d.abs() < 1e-8 {
        return shape.clone();
    }
    shape.buffer_with_style(BufferStyle::new(d).line_join(LineJoin::Miter(0.35)))
}
fn xy(c: Coord) -> Point2 {
    [c.x, c.y]
}
fn dist(a: Point2, b: Point2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn circle(c: Point2, r: f64, n: usize, phase: f64) -> Vec<Point2> {
    let mut ring: Vec<_> = (0..n)
        .map(|i| {
            let a = phase - TAU * i as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect();
    ring.push(ring[0]);
    ring
}
/// Clockwise circumscribed regular polygon. Only convert circular inner rings.
pub fn polyhole(ring: &[Point2], nozzle: f64, phase: usize) -> Option<Vec<Point2>> {
    if ring.len() < 9 || ring.first() != ring.last() || !(0.2..=1.2).contains(&nozzle) {
        return None;
    }
    let pts = &ring[..ring.len() - 1];
    let c = std::array::from_fn(|i| pts.iter().map(|p| p[i]).sum::<f64>() / pts.len() as f64);
    let r = pts.iter().map(|p| dist(c, *p)).sum::<f64>() / pts.len() as f64;
    if !r.is_finite()
        || r < nozzle
        || pts
            .iter()
            .any(|p| (dist(c, *p) - r).abs() > 0.025_f64.min(r * 0.015))
        || ring.windows(2).any(|p| dist(p[0], p[1]) > r * 0.8)
    {
        return None;
    }
    let n = (4. * r * 0.4 / nozzle).round().clamp(3., 120.) as usize;
    Some(circle(
        c,
        r / (PI / n as f64).cos(),
        n,
        TAU * [0., 2., 4., 1., 3.][phase % 5] / (5 * n) as f64,
    ))
}
fn shape(
    paths: Vec<Vec<Point2>>,
    p: &Plate,
    index: usize,
    holes: &mut usize,
) -> Result<Shape, String> {
    let mut polygons = vec![];
    for mut path in paths {
        let area = path
            .windows(2)
            .map(|v| v[0][0] * v[1][1] - v[1][0] * v[0][1])
            .sum::<f64>();
        if p.polyholes
            && area < 0.
            && let Some(h) = polyhole(&path, p.printer.nozzle, if p.twist { index } else { 0 })
        {
            path = h;
            *holes += 1;
        }
        polygons.push(Polygon::new(LineString::from(path), vec![]));
    }
    // Even-odd reconstruction handles nested islands and holes regardless of winding.
    let shape = MultiPolygon(polygons).union(&empty());
    check(shape.0.len() < 5000, "Troppi contorni")?;
    Ok(shape)
}
fn coupon(t: &Plate, c: Point2, band: usize, layer: usize, band_layers: usize) -> Shape {
    let [x, y] = c;
    if layer < 2 {
        return rect([x - 17., y - 8., x + 17., y + 8.]);
    }
    let bridge = layer % band_layers >= band_layers.saturating_sub(3);
    match t.sweep.kind {
        Calibration::Temperature if bridge => rect([x - 15., y - 5., x + 15., y + 5.]),
        Calibration::Temperature | Calibration::Retraction => {
            let w = if t.sweep.kind == Calibration::Temperature {
                5.
            } else {
                3.
            };
            rect([x - 15., y - w, x - 7., y + w]).union(&rect([x + 7., y - w, x + 15., y + w]))
        }
        Calibration::Flow => rect([
            x - 14. + band as f64 * (22. / (t.sweep.count - 1) as f64).min(5.),
            y - 7.,
            x + 14.,
            y + 7.,
        ]),
        _ => rect([x - 16., y - 6., x + 16., y + 6.]),
    }
}
struct Cross {
    z: f64,
    h: f64,
    shape: Shape,
    overhang: Shape,
    support: Shape,
    interface: Shape,
    band: usize,
}
fn sections(p: &Plate, mesh: Option<&Mesh>, plan: &mut Plan) -> Result<Vec<Cross>, String> {
    let [xl, _, xr, len] = plan.zones[0];
    let center = [(xl + xr) * 0.5 + p.offset[0], len * 0.5 + p.offset[1]];
    let mut crosses = Vec::new();
    let mut append = |z, h, band, shape| {
        crosses.push(Cross {
            z,
            h,
            shape,
            overhang: empty(),
            support: empty(),
            interface: empty(),
            band,
        })
    };
    if p.sweep.kind != Calibration::Off {
        let per = (p.sweep.height / p.height).round().max(1.) as usize;
        let n = per * p.sweep.count;
        check(
            n <= 5000 && n as f64 * p.height <= p.printer.size[2] && per >= 4,
            "Servono almeno 4 strati per sezione e una torre entro il volume",
        )?;
        for i in 0..n {
            append(
                (i + 1) as f64 * p.height,
                p.height,
                i / per,
                coupon(p, center, i / per, i, per),
            )
        }
        return Ok(crosses);
    }
    let mesh = mesh.ok_or("Trascina un modello STL nella finestra")?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for q in mesh.triangles().iter().flatten() {
        for j in 0..3 {
            lo[j] = lo[j].min(q[j]);
            hi[j] = hi[j].max(q[j]);
        }
    }
    let a = p.printer.tilt.to_radians();
    let belt = a != 0.;
    let dy = hi[1] - lo[1];
    let dz = hi[2] - lo[2];
    check(
        hi[0] - lo[0] + 2. * p.offset[0].abs() <= xr - xl
            && dz <= p.printer.size[2]
            && if belt {
                p.offset[1] >= 0.
            } else {
                dy + 2. * p.offset[1].abs() <= len
            },
        "Modello fuori dall’area utile del carrello",
    )?;
    let extent = dy * a.sin() + dz * a.cos();
    let n = ((extent / p.height - 1e-9).ceil() as usize).max(1);
    check(
        n <= 100_000 && mesh.face_count().saturating_mul(n) <= 30_000_000,
        "Superato il limite di lavoro delle sezioni",
    )?;
    let transformed;
    let (source, base, offset) = if belt {
        let faces = mesh
            .triangles()
            .iter()
            .map(|tri| {
                tri.map(|[x, y, z]| {
                    let y = y - lo[1] + p.offset[1];
                    let z = z - lo[2];
                    [x, y * a.cos() - z * a.sin(), y * a.sin() + z * a.cos()]
                })
            })
            .collect();
        transformed = Mesh::validate(faces)?;
        (
            &transformed,
            p.offset[1] * a.sin(),
            [center[0] - (lo[0] + hi[0]) * 0.5, 0.],
        )
    } else {
        (
            mesh,
            lo[2],
            [
                center[0] - (lo[0] + hi[0]) * 0.5,
                center[1] - (lo[1] + hi[1]) * 0.5,
            ],
        )
    };
    for i in 0..n {
        let start = i as f64 * p.height;
        let top = ((i + 1) as f64 * p.height).min(extent);
        let paths = slice::section(source, base + (start + top) * 0.5, offset)?;
        let s = shape(paths, p, i, &mut plan.holes)?;
        append(if belt { base + top } else { top }, top - start, 0, s)
    }
    Ok(crosses)
}
fn support(p: &Plate, layers: &mut [Cross], plan: &mut Plan) -> Result<(), String> {
    let a = p.printer.tilt.to_radians();
    let belt = a > 0.;
    let mut blocked = empty();
    let mut forced = empty();
    for zone in &p.zones {
        let dst = if zone.kind == ZoneKind::Block {
            &mut blocked
        } else {
            &mut forced
        };
        *dst = dst.union(&rect(zone.bounds))
    }
    let mut contact = vec![empty(); layers.len()];
    let mut loads = vec![empty(); layers.len()];
    let gap = (p.support_gap / p.height - 1e-8).ceil().max(0.) as usize;
    for i in 1..layers.len() {
        let z = layers[i].z;
        let reach = layers[i].h * p.angle.to_radians().tan();
        let mut allowed = offset(&layers[i - 1].shape, reach);
        // With an inclined gantry the leading edge can land directly on the belt.
        if belt {
            let floor = layers[i - 1].z / a.tan() - p.width;
            allowed = allowed.union(&rect([0., floor, p.printer.size[0], z / a.tan() + 1.]));
        }
        let unsupported = layers[i].shape.difference(&allowed);
        if p.optimize && !unsupported.0.is_empty() {
            plan.modified_area += unsupported.unsigned_area();
            layers[i].shape = layers[i].shape.intersection(&allowed);
        } else {
            layers[i].overhang = unsupported;
        }
        if p.supports && i > gap {
            let j = i - gap - 1;
            let add = layers[i]
                .shape
                .intersection(&forced)
                .difference(&layers[i - 1].shape);
            // An inclined cut can first touch a cantilever in a strip much
            // narrower than a bead. Grow the contact before clipping blockers.
            let mut region = layers[i].overhang.union(&add);
            if belt && !region.0.is_empty() {
                let w = p.printer.size[0];
                region = offset(&region, p.width).intersection(&rect([0., -1e6, w, 1e6]));
            }
            let region = region.difference(&blocked);
            loads[j] = loads[j].union(&region);
            contact[j] = contact[j].union(&region);
            if j > 0 {
                contact[j - 1] = contact[j - 1].union(&region)
            }
        }
    }
    if !p.supports {
        return Ok(());
    }
    let mut columns = empty();
    for i in (0..layers.len()).rev() {
        let l = &mut layers[i];
        columns = columns
            .union(&loads[i])
            .difference(&offset(&l.shape, p.support_xy))
            .difference(&blocked);
        if belt {
            let floor = (l.z - 0.5 * l.h) / a.tan();
            columns = columns.intersection(&rect([
                0.,
                floor - p.printer.size[2] / a.cos(),
                p.printer.size[0],
                floor,
            ]));
        }
        l.interface = columns.intersection(&contact[i]);
        l.support = columns.difference(&l.interface);
    }
    Ok(())
}

fn ears(s: &Shape, r: f64, w: f64) -> (Shape, usize) {
    let mut disks = empty();
    let mut count = 0;
    for poly in &s.0 {
        let ring = poly.exterior();
        let v = &ring.0[..ring.0.len() - 1];
        let sign = poly.signed_area().signum();
        for i in 0..v.len() {
            let (a, b, c) = (v[(i + v.len() - 1) % v.len()], v[i], v[(i + 1) % v.len()]);
            let (u, t) = (b - a, c - b);
            let cross = u.x * t.y - u.y * t.x;
            let dot = u.x * t.x + u.y * t.y;
            if cross * sign > 0. && cross.abs().atan2(dot) > PI / 3. && count < 128 {
                disks = disks.union(&MultiPolygon(vec![Polygon::new(
                    LineString::from(circle(xy(b), r, 48, 0.)),
                    vec![],
                )]));
                count += 1
            }
        }
    }
    (disks.difference(&offset(s, w * 0.05)), count)
}
struct Writer<'a> {
    p: &'a Plate,
    layer: Layer,
    previous: Point2,
    index: usize,
    budget: &'a mut usize,
}
impl Writer<'_> {
    fn deposit(
        &mut self,
        a: Point2,
        b: Point2,
        role: Role,
        ramp: [f64; 2],
        flow: f64,
    ) -> Result<(), String> {
        let len = dist(a, b);
        if len < 1e-5 {
            return Ok(());
        }
        check(*self.budget > 0, "Superato il limite di segmenti")?;
        *self.budget -= 1;
        let l = &mut self.layer;
        let h = l.height;
        let p = self.p;
        let area = (p.width - h * (1. - PI / 4.)) * h * l.tune.flow;
        let mut speed = match role {
            Role::Wall(0) | Role::Scarf => p.outer_speed,
            _ => l.tune.speed,
        };
        if matches!(p.sweep.kind, Calibration::Speed | Calibration::Volumetric) {
            speed = l.tune.speed
        }
        if self.index == 0 {
            speed = speed.min(p.first_speed)
        }
        speed = speed.min(p.max_flow / area);
        let point = |q: Point2, f: f64| [q[0], q[1], l.z - h * (1. - f)];
        l.lines.push(Line {
            a: point(a, ramp[0]),
            b: point(b, ramp[1]),
            role,
            filament: area * len * flow / (PI * 0.875_f64.powi(2)),
            speed,
        });
        self.previous = b;
        Ok(())
    }
    fn flat(&mut self, a: Point2, b: Point2, r: Role) -> Result<(), String> {
        self.deposit(a, b, r, [1.; 2], 1.)
    }
    fn perimeter(&mut self, ring: &LineString, role: Role) -> Result<(), String> {
        let mut v: Vec<_> = ring.0.iter().copied().map(xy).collect();
        v.pop();
        if v.len() < 3 {
            return Ok(());
        }
        if matches!(role, Role::Wall(_)) {
            let score = |q: Point2| match self.p.seam {
                Seam::Rear => -q[1],
                Seam::Front => q[1],
                Seam::Nearest => dist(q, self.previous),
                Seam::Staggered => 0.,
            };
            let k = if self.p.seam == Seam::Staggered {
                (self.index * 7) % v.len()
            } else {
                (0..v.len())
                    .min_by(|&a, &b| score(v[a]).total_cmp(&score(v[b])))
                    .unwrap()
            };
            v.rotate_left(k);
        }
        v.push(v[0]);
        let scarf = if role == Role::Wall(0) && self.index > 0 {
            self.p
                .scarf
                .min(v.windows(2).map(|e| dist(e[0], e[1])).sum::<f64>() * 0.45)
        } else {
            0.
        };
        let mut at = 0.;
        let mut tail = Vec::new();
        for edge in v.windows(2) {
            let [a, b] = [edge[0], edge[1]];
            let d = dist(a, b);
            if d < 1e-6 {
                continue;
            }
            let cut = (scarf - at).clamp(0., d);
            let point = |u: f64| [a[0] + (b[0] - a[0]) * u / d, a[1] + (b[1] - a[1]) * u / d];
            if cut > 0. {
                let n = (cut / 0.35).ceil() as usize;
                for j in 0..n {
                    let x = cut * j as f64 / n as f64;
                    let y = cut * (j + 1) as f64 / n as f64;
                    let rise = |s: f64| 0.1 + 0.9 * (at + s) / scarf;
                    let part = (rise(x) + rise(y)) / 2.;
                    self.deposit(point(x), point(y), Role::Scarf, [rise(x), rise(y)], part)?;
                    tail.push((point(x), point(y), 1. - part));
                }
            }
            if cut < d {
                self.flat(point(cut), b, role)?
            }
            at += d;
        }
        for (a, b, part) in tail {
            self.deposit(a, b, Role::Scarf, [1.; 2], part)?
        }
        Ok(())
    }
    fn outline(&mut self, s: &Shape, r: Role) -> Result<(), String> {
        for poly in &s.0 {
            for line in poly.interiors().iter().chain([poly.exterior()]) {
                self.perimeter(line, r)?
            }
        }
        Ok(())
    }
    fn fill(&mut self, s: &Shape, role: Role, kind: Fill, density: f64) -> Result<(), String> {
        if density <= 0. || s.0.is_empty() {
            return Ok(());
        }
        let pitch = self.p.width * 100. / density;
        if kind == Fill::Concentric {
            let mut shell = offset(s, -self.p.width / 2.);
            for _ in 0..5000 {
                if shell.0.is_empty() {
                    return Ok(());
                }
                self.outline(&shell, role)?;
                shell = offset(&shell, -pitch);
            }
            return Err("Troppi anelli concentrici".into());
        }
        let angles: &[f64] = match kind {
            Fill::Grid => &[0., 90.],
            Fill::Raster => &[0.],
            Fill::Diagonal => &[-45.],
            Fill::Triangles => &[0., 60., 120.],
            _ if self.index.is_multiple_of(2) => &[45.],
            _ => &[-45.],
        };
        let raster = matches!(kind, Fill::Raster | Fill::Diagonal)
            || (self.p.non_planar_a1 && kind == Fill::Lines && density == 100.);
        let inner = if raster {
            s.clone()
        } else {
            offset(s, -self.p.width * 0.47)
        };
        for deg in angles {
            let (sn, cs) = deg.to_radians().sin_cos();
            let rotate = |c: Coord| [c.x * cs + c.y * sn, c.y * cs - c.x * sn];
            let point = |x: f64, y: f64| [x * cs - y * sn, x * sn + y * cs];
            let mut edges = Vec::new();
            let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
            for poly in &inner.0 {
                for line in poly.interiors().iter().chain([poly.exterior()]) {
                    for e in line.0.windows(2) {
                        let a = rotate(e[0]);
                        let b = rotate(e[1]);
                        low = low.min(a[1]);
                        high = high.max(a[1]);
                        edges.push((a, b));
                    }
                }
            }
            if edges.is_empty() {
                continue;
            }
            let rows = (high - low) / (pitch * angles.len() as f64);
            let n = if raster {
                ((rows - 1e-6).ceil() as usize).max(1)
            } else {
                rows.floor() as usize + 1
            };
            check(
                n.saturating_mul(edges.len()) < 10_000_000,
                "Riempimento troppo complesso",
            )?;
            let step = if raster {
                (high - low) / n as f64
            } else {
                pitch * angles.len() as f64
            };
            let mut strokes = Vec::new();
            for i in 0..n {
                let y = (low + high) * 0.5 + (i as f64 - (n - 1) as f64 * 0.5) * step;
                let mut xs = Vec::new();
                for &(a, b) in &edges {
                    if (a[1] > y) != (b[1] > y) {
                        xs.push(a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]));
                    }
                }
                xs.sort_by(f64::total_cmp);
                check(xs.len() % 2 == 0, "Intersezioni di riempimento dispari")?;
                if !raster && i % 2 == 1 {
                    xs.reverse()
                }
                for pair in xs.as_chunks::<2>().0 {
                    let ends = [point(pair[0], y), point(pair[1], y)];
                    if raster {
                        check(strokes.len() < *self.budget, "Troppi tratti raster")?;
                        strokes.push(ends);
                    } else {
                        self.flat(ends[0], ends[1], role)?
                    }
                }
            }
            // Finish each uninterrupted strip before jumping across a hole.
            if kind == Fill::Raster {
                strokes.sort_by(|a, b| {
                    a[0][0]
                        .total_cmp(&b[0][0])
                        .then(a[1][0].total_cmp(&b[1][0]))
                        .then(a[0][1].total_cmp(&b[0][1]))
                });
            }
            for strip in strokes.chunk_by_mut(|a, b| {
                kind != Fill::Raster || a[0][0] == b[0][0] && a[1][0] == b[1][0]
            }) {
                for (i, pair) in strip.iter_mut().enumerate() {
                    if i % 2 == 1 {
                        pair.swap(0, 1)
                    }
                    self.flat(pair[0], pair[1], role)?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn slice(p: &Plate, mesh: Option<&Mesh>) -> Result<Plan, String> {
    let mut plan = blank(p);
    let mut crosses = sections(p, mesh, &mut plan)?;
    support(p, &mut crosses, &mut plan)?;
    generate(p, crosses, plan)
}

// The CAD planner has already chosen the layer count. Use nominal height
// only for XY spacing. Projection computes each fragment's actual thickness.
pub(crate) fn footprint(
    p: &Plate,
    rings: &[Vec<Point2>],
    count: usize,
) -> Result<Vec<Layer>, String> {
    let mut plan = blank(p);
    check(
        rings
            .iter()
            .map(Vec::len)
            .sum::<usize>()
            .saturating_mul(count)
            <= 1_000_000,
        "Troppi contorni CAD",
    )?;
    let mut crosses = Vec::with_capacity(count);
    for i in 0..count {
        crosses.push(Cross {
            z: (i + 1) as f64 * p.height,
            h: p.height,
            shape: shape(rings.to_vec(), p, i, &mut plan.holes)?,
            overhang: empty(),
            support: empty(),
            interface: empty(),
            band: 0,
        });
    }
    let layers = generate(p, crosses, plan)?.layers;
    check(
        layers
            .iter()
            .all(|l| l.lines.iter().any(|m| m.role == Role::Wall(0))),
        "Parete esterna A1 mancante o troppo sottile",
    )?;
    Ok(layers)
}
fn blank(p: &Plate) -> Plan {
    Plan {
        plate: p.clone(),
        layers: vec![],
        zones: p.zones(),
        probe: None,
        bounds: [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        holes: 0,
        ears: 0,
        modified_area: 0.,
    }
}
fn generate(p: &Plate, crosses: Vec<Cross>, mut plan: Plan) -> Result<Plan, String> {
    let mut budget = 1_000_000;
    let mut previous = [0., 0.];
    let [x0, _, x1, y1] = plan.zones[0];
    for (i, c) in crosses.iter().enumerate() {
        let mut writer = Writer {
            p,
            index: i,
            budget: &mut budget,
            previous,
            layer: Layer {
                lines: vec![],
                z: c.z,
                height: c.h,
                tune: p.tune(c.band)?,
                unsupported: c.overhang.unsigned_area(),
            },
        };
        if i == 0 && p.ears > 0. {
            let (brim, count) = ears(&c.shape, p.ears, p.width);
            writer.fill(&brim, Role::Ear, Fill::Concentric, 100.)?;
            if writer.layer.lines.iter().any(|l| l.role == Role::Ear) {
                plan.ears = count;
            }
        }
        writer.fill(&c.support, Role::Support, Fill::Lines, 22.)?;
        writer.fill(&c.interface, Role::Interface, Fill::Lines, 80.)?;
        for id in p.wall_order(i) {
            writer.outline(&offset(&c.shape, -p.inset(id, c.h)), Role::Wall(id))?;
        }
        let core = offset(&c.shape, -(p.inset(p.walls - 1, c.h) + p.width / 2.));
        let mut inside = core.clone();
        if p.skins > 0
            && (i < p.skins || i + p.skins >= crosses.len() || p.sweep.kind == Calibration::Flow)
        {
            inside = empty();
        } else if p.skins > 0 {
            for k in 1..=p.skins {
                inside = inside
                    .intersection(&crosses[i - k].shape)
                    .intersection(&crosses[i + k].shape);
            }
        }
        let skin = match p.fill {
            Fill::Raster | Fill::Diagonal => p.fill,
            _ => Fill::Lines,
        };
        writer.fill(&core.difference(&inside), Role::Skin, skin, 100.)?;
        writer.fill(&inside, Role::Fill, p.fill, p.density)?;
        let half = p.width / 2.;
        for line in &writer.layer.lines {
            for q in [line.a, line.b] {
                let [x, y, _] = q;
                let m = plan.machine_point(q);
                check(
                    x - half >= x0 - 1e-5
                        && x + half <= x1 + 1e-5
                        && if p.printer.tilt == 0. {
                            y - half >= -1e-5 && y + half <= y1 + 1e-5
                        } else {
                            m[1] >= -1e-5
                                && m[1] * p.printer.tilt.to_radians().cos()
                                    <= p.printer.size[2] + p.width
                        },
                    "Percorso fuori dall’area utile o sul nastro",
                )?;
                for (j, value) in q.iter().take(2).enumerate() {
                    plan.bounds[j] = plan.bounds[j].min(value - half);
                    plan.bounds[j + 2] = plan.bounds[j + 2].max(value + half);
                }
            }
        }
        previous = writer.previous;
        plan.layers.push(writer.layer);
    }
    check(
        budget < 1_000_000,
        "Nessun percorso, controlla scala e larghezza",
    )?;
    let mut total = plan.bounds;
    for i in 1..plan.zones.len() {
        for x in [plan.bounds[0], plan.bounds[2]] {
            let at = plan.instance([x, 0., 0.], i)[0];
            total[0] = total[0].min(at);
            total[2] = total[2].max(at);
        }
    }
    plan.bounds = total;
    if p.adaptive {
        let [a, b, c, d] = total;
        let [left, front, right, back] = p.probe_insets;
        let area = [
            (a - p.margin).max(left),
            (b - p.margin).max(front),
            (c + p.margin).min(p.printer.size[0] - right),
            (d + p.margin).min(p.printer.size[1] - back),
        ];
        check(
            area[0] + 0.01 < area[2] && area[1] + 0.01 < area[3],
            "Area di stampa esterna alla corsa della sonda",
        )?;
        plan.probe = Some(area);
    }
    Ok(plan)
}
