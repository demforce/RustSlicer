//! Reconstruct the unsupported edges of curved bridge strips. The quarter-
//! pitch coverage samples are widened into cells before simplification.
//! Their two outlines can simplify to slightly different directions.
use super::{Region, Span, clean_offset, inset};
use geo::{BooleanOps, Coord, LineString, MultiPolygon, Polygon, Simplify};

struct Scan {
    sin: f64,
    cos: f64,
    origin: f64,
    cell: f64,
    count: usize,
}

impl Scan {
    fn project(&self, p: Coord) -> Coord {
        Coord {
            x: p.x * self.sin - p.y * self.cos,
            y: p.x * self.cos + p.y * self.sin,
        }
    }

    fn restore(&self, p: Coord) -> Coord {
        Coord {
            x: p.x * self.sin + p.y * self.cos,
            y: p.y * self.sin - p.x * self.cos,
        }
    }

    fn range(&self, ring: &LineString) -> (f64, f64) {
        ring.0
            .iter()
            .map(|&p| self.project(p).x)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
                (a.min(x), b.max(x))
            })
    }

    // Sample the central half of every cell. Each convex outline has
    // just two crossings per probe. Sweep the edges once per outline.
    fn chords(&self, ring: &LineString) -> Vec<[f64; 2]> {
        let mut rows = vec![[f64::INFINITY, f64::NEG_INFINITY]; 2 * self.count];
        let first = self.origin + self.cell * 0.25;
        let step = self.cell * 0.5;
        let index = |v: f64| (((v - first) / step).ceil() as usize).min(2 * self.count);
        for edge in ring.lines() {
            let a = self.project(edge.start);
            let b = self.project(edge.end);
            let start = index(a.x.min(b.x));
            let end = index(a.x.max(b.x));
            for (i, pair) in rows[start..end].iter_mut().enumerate() {
                let x = first + (start + i) as f64 * step;
                let v = a.y + (b.y - a.y) * ((x - a.x) / (b.x - a.x));
                pair[0] = pair[0].min(v);
                pair[1] = pair[1].max(v);
            }
        }
        rows
    }
}

#[derive(Default)]
struct Strip {
    low: Vec<Coord>,
    high: Vec<Coord>,
}

impl Strip {
    fn edge(mut self, scan: &Scan, boundary: f64) -> Option<(Coord, Coord)> {
        self.low.extend(self.high.into_iter().rev());
        let points = &mut self.low;
        // Start after the low Y extremum in the original print frame.
        let first = points
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| scan.restore(**a).y.total_cmp(&scan.restore(**b).y))?
            .0;
        // A horizontal bottom edge starts at the left endpoint.
        let next = (first + 1) % points.len();
        let horizontal =
            (scan.restore(points[next]).y - scan.restore(points[first]).y).abs() < 1e-6;
        points.rotate_left(if horizontal { first } else { next });
        points.push(points[0]);
        let simple = LineString(self.low).simplify(4. * scan.cell);
        // Keep only a long free edge near the projected pilot. Reject a
        // stepped or ambiguous edge and let the parallel cut handle it.
        let edge = simple
            .lines()
            .filter(|e| {
                (e.start.x - boundary).abs() <= 2.01 * scan.cell
                    && (e.end.x - boundary).abs() <= 2.01 * scan.cell
                    && e.delta().y.abs() > 4. * scan.cell
            })
            .max_by(|a, b| a.delta().y.abs().total_cmp(&b.delta().y.abs()))?;
        Some((edge.start, edge.end))
    }
}

pub(super) fn strips(
    pocket: &Region,
    bore: &Polygon,
    seat: &Region,
    angle: f64,
    pitch: f64,
    bead: f64,
) -> Option<[Span; 2]> {
    let ring = pocket.0[0].exterior();
    if ring.0.len() <= 5 {
        return None;
    }
    let cell = (pitch * 250_000.).floor() * 1e-6;
    let (sin, cos) = angle.to_radians().sin_cos();
    let mut scan = Scan {
        sin,
        cos,
        cell,
        origin: 0.,
        count: 0,
    };
    let mut clip = inset(pocket, -cell * 0.5);
    let mut shadow = inset(&MultiPolygon(vec![bore.clone()]), cell * 0.5);
    clean_offset(&mut clip);
    clean_offset(&mut shadow);
    let ([outer], [inner]) = (clip.0.as_slice(), shadow.0.as_slice()) else {
        return None;
    };
    let (start, end) = scan.range(outer.exterior());
    scan.origin = start;
    scan.count = ((end - start) / cell).round() as usize;
    if !(2..=8192).contains(&scan.count) {
        return None;
    }
    let (lo, hi) = scan.range(inner.exterior());
    let support = scan.chords(ring);
    let edges = scan.chords(outer.exterior());
    let mut strips: [Strip; 2] = Default::default();
    for i in 0..scan.count {
        let x = start + i as f64 * cell;
        let strip = if x + 0.25 * cell < lo {
            &mut strips[0]
        } else if x + 0.75 * cell > hi {
            &mut strips[1]
        } else {
            continue;
        };
        let j = 2 * i;
        let (a, b) = (support[j], support[j + 1]);
        let (u, v) = (edges[j], edges[j + 1]);
        if a[0] >= a[1] || b[0] >= b[1] || u[0] >= u[1] || v[0] >= v[1] {
            continue;
        }
        // Clip each tip to the center of the corresponding support band.
        let low = (u[0].min(v[0]) + a[0].max(b[0])) * 0.5;
        let high = (u[1].max(v[1]) + a[1].min(b[1])) * 0.5;
        if high <= low {
            continue;
        }
        for (x, ends) in [(x, u), (x + cell, v)] {
            strip.low.push(Coord {
                x,
                y: ends[0].max(low),
            });
            strip.high.push(Coord {
                x,
                y: ends[1].min(high),
            });
        }
    }
    let [left, right] = strips;
    let (a, b) = left.edge(&scan, lo)?;
    let (c, d) = right.edge(&scan, hi)?;
    let line = |p: Coord, q: Coord| move |y: f64| p.x + (y - p.y) * (q.x - p.x) / (q.y - p.y);
    let (first, last) = (line(a, b), line(c, d));
    let (bottom, top) = seat.0[0]
        .exterior()
        .0
        .iter()
        .map(|&p| scan.project(p).y)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), y| {
            (a.min(y), b.max(y))
        });
    let (bottom, top) = (bottom - pitch, top + pitch);
    if first(bottom) >= last(bottom) || first(top) >= last(top) {
        return None;
    }
    let allowance = bead * 0.5 - super::super::EXPORT_STEP;
    if bore.exterior().0.iter().any(|&p| {
        let p = scan.project(p);
        first(p.y) - p.x > allowance || p.x - last(p.y) > allowance
    }) {
        return None;
    }
    let cut = Polygon::new(
        LineString::from(vec![
            scan.restore(Coord {
                x: first(bottom),
                y: bottom,
            }),
            scan.restore(Coord {
                x: first(top),
                y: top,
            }),
            scan.restore(Coord {
                x: last(top),
                y: top,
            }),
            scan.restore(Coord {
                x: last(bottom),
                y: bottom,
            }),
        ]),
        vec![],
    );
    let mut parts = seat.difference(&cut);
    clean_offset(&mut parts);
    let mut pair: [Polygon; 2] = parts.0.try_into().ok()?;
    let p = scan.project(pair[0].exterior().0[0]);
    if p.x > (first(p.y) + last(p.y)) * 0.5 {
        pair.swap(0, 1);
    }
    let [left, right] = pair;
    let span = |part: Polygon, p: Coord, q: Coord| Span {
        area: MultiPolygon(vec![part]),
        angle: (angle - ((q.x - p.x) / (q.y - p.y)).atan().to_degrees()).rem_euclid(180.),
    };
    Some([span(left, a, b), span(right, c, d)])
}
