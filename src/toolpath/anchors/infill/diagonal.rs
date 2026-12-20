//! Resolve competing grid returns on a square aligned with the diagonal
//! sweeps. Only the comparison keys use integer model coordinates. Preserve
//! the original intersections for extrusion and collision checks.
use super::{Band, Hit, Paths, Point2, Return, walls};
use std::f64::consts::SQRT_2;

pub(super) struct Diagonal {
    center: Point2,
    contour: [Point2; 4],
    outer: [Point2; 4],
    step: f64,
}

// Each mitered offset snaps independently. Combining offsets before rounding
// can change the relative length of two returns by one coordinate unit.
fn miter(distance: f64) -> f64 {
    (distance * SQRT_2).round()
}

impl Diagonal {
    pub(super) fn new(
        paths: &Paths,
        layer: &Band,
        bounds: geo::Rect,
        angle: f64,
        period: f64,
    ) -> Option<Self> {
        let section = &layer.section;
        let settings = section.options;
        let (width, loops, solid) = section.plan;
        if angle != 45.
            || (bounds.width() - bounds.height()).abs() > 1e-6
            || settings.generator != walls::Generator::Classic
            || settings.detect_thin_wall
            || loops < 2
            || section.reduced
        {
            return None;
        }
        // PerimeterGenerator uses float flow spacing, truncated for ordinary
        // offsets, but does the first wall-pair conversion in single precision.
        let height = layer.thickness as f32;
        let flow = |w: f32| w - height * (1. - std::f64::consts::FRAC_PI_4) as f32;
        let units = |v: f32| (f64::from(v) * 1e6).trunc();
        let outside = settings.outer_width.unwrap_or(width) as f32;
        let inside = settings.inner_width.unwrap_or(width) as f32;
        let wall = units(flow(inside));
        let solid = units(flow(solid.unwrap_or(width) as f32));
        let first =
            if settings.precise_outer_wall && settings.sequence == walls::Sequence::InnerOuter {
                outside + inside
            } else {
                flow(outside) + flow(inside)
            };
        let first = f64::from((first * 0.5 / 1e-6).trunc());
        // The two-step inset opens narrow gaps before growing the wall back.
        let reserve = (wall * 0.6).trunc() * 0.5 - 1.;
        let inner = |d| miter(d + reserve) - miter(reserve);
        let walls = miter(units(outside) * 0.5) + inner(first) + f64::from(loops - 2) * inner(wall);
        let half = (wall * 0.5).trunc();
        let overlap = ((half + (solid * 0.5).trunc()) * paths.surface.overlap / 100.).trunc();
        let room = (solid * 0.6).trunc() * 0.5;
        let inset = miter(half - overlap + room) - miter(room);
        // Slicing snaps signed coordinates with floor(value + 0.5). At
        // half units the negative and positive vertices differ in magnitude.
        let model = f64::from((bounds.width() * 5e5) as f32);
        let diamond = |offset: f64| {
            let trim = walls + inset + offset;
            let hi = (model + 0.5).floor() - trim;
            let lo = (-model + 0.5).floor() + trim;
            [[hi, 0.], [0., hi], [lo, 0.], [0., lo]]
        };
        let bead = flow(paths.nominal as f32);
        let half = f64::from(bead * 5e5);
        let density = (paths.sparse_pitch / period) as f32;
        Some(Self {
            center: bounds.center().into(),
            contour: diamond(miter(half)),
            outer: diamond(-miter(half.trunc())),
            step: (f64::from(bead) * 1e6 / f64::from(density)).trunc(),
        })
    }

    fn chords(&self) -> [[Point2; 2]; 6] {
        use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
        let mut lines: [[Point2; 2]; 6] = [[[0.; 2]; 2]; 6];
        for (pass, group) in lines.chunks_exact_mut(3).enumerate() {
            let angle = FRAC_PI_4 + FRAC_PI_2 + pass as f32 * FRAC_PI_2;
            let (sin, cos) = f64::from(angle).sin_cos();
            let frame = self
                .outer
                .map(|[x, y]| [(x * cos + y * sin).round(), (y * cos - x * sin).round()]);
            let edge_at = |side: usize, t: f64| {
                let [x, y] = frame[side];
                let [u, v] = frame[(side + 1) % 4];
                (y + (t - x) * (v - y) / (u - x)).round()
            };
            for (line, t) in group.iter_mut().zip([-self.step, 0., self.step]) {
                let mut row = [pass, pass + 2].map(|side| {
                    let v = edge_at(side, t);
                    [(t * cos - v * sin).round(), (t * sin + v * cos).round()]
                });
                if row[0][1] < row[1][1] {
                    row.swap(0, 1);
                }
                *line = row.map(|[x, y]| {
                    let mut edge = [
                        self.contour[if y > 0. { 1 } else { 3 }],
                        self.contour[if x > 0. { 0 } else { 2 }],
                    ];
                    if y < 0. {
                        edge.swap(0, 1);
                    }
                    // The clipper interpolates on the left edge of the sweep.
                    if x * y > 0. {
                        intersect(edge, row)
                    } else {
                        intersect(row, edge)
                    }
                });
            }
        }
        lines.sort_by(|a, b| b[0][1].total_cmp(&a[0][1]));
        lines
    }

    pub(super) fn order(
        &self,
        ring: &[geo::Coord; 5],
        top: usize,
        hits: &[Hit],
        arcs: &[Return],
    ) -> Option<(Vec<usize>, [f64; 12])> {
        let relative = |[x, y]: Point2| [(x - self.center[0]) * 1e6, (y - self.center[1]) * 1e6];
        let right = (top + 3) % 4;
        let [x, y] = relative(ring[right].into());
        if (x - self.contour[0][0]).abs() > 10.
            || y.abs() > 1.
            || self.contour[0][0] <= self.step * SQRT_2
        {
            return None;
        }
        let rows = self.chords();
        let mut params = [(0., 0); 12];
        let mut total = 0.;
        let mut previous = self.contour[0];
        // Accumulate in contour order, starting at the rightmost vertex.
        // Subtracting these parameters preserves the rounding of the wrap arc.
        for i in 0..12 {
            let k = (right * 3 + i) % 12;
            let target = relative(hits[arcs[k].arc.a].point);
            let (index, &point) = rows
                .iter()
                .flatten()
                .enumerate()
                .find(|(_, p)| distance(**p, target) < 20.)?;
            total += distance(previous, point);
            params[k] = (total, index);
            previous = point;
            if i % 3 == 2 {
                let vertex = self.contour[(i / 3 + 1) % 4];
                total += distance(previous, vertex);
                previous = vertex;
            }
        }
        let mut order: Vec<_> = (0..12).collect();
        let length = |i: usize| {
            let delta = params[(i + 1) % 12].0 - params[i].0;
            if delta < 0. { delta + total } else { delta }
        };
        order.sort_unstable_by(|&a, &b| {
            length(a)
                .total_cmp(&length(b))
                .then(params[a].1.cmp(&params[b].1))
        });
        Some((order, std::array::from_fn(length)))
    }
}

fn distance([x, y]: Point2, [u, v]: Point2) -> f64 {
    ((x - u) * (x - u) + (y - v) * (y - v)).sqrt()
}

fn intersect([a, b]: [Point2; 2], [c, d]: [Point2; 2]) -> Point2 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (tx, ty) = (d[0] - c[0], d[1] - c[1]);
    let t = ((a[0] - c[0]) * ty - (a[1] - c[1]) * tx) / (dy * tx - ty * dx);
    [(a[0] + t * dx).trunc(), (a[1] + t * dy).trunc()]
}
