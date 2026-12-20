//! Limit changes in volumetric flow before cooling. Forward and backward
//! passes propagate reachable rates in linear time. Use one layer of
//! storage and a short lookahead into the next layer.
use super::{Job, Role, length};
use crate::rates::Rates;

const LOOKAHEAD: usize = 128;
const MAX_GAP: f64 = 3.;

#[derive(Default)]
pub(super) struct Planner {
    lines: Vec<Line>,
    carry: Option<f64>,
}

// A non-depositing move has zero rate and contributes to the XY gap.
// A fixed extrusion can constrain either of its neighbours.
#[derive(Clone, Copy, Default)]
struct Line {
    distance: f64,
    rate: f64,
    start: f64,
    end: f64,
    volume: f64,
    adjustable: bool,
    terminal: bool,
}

impl Line {
    fn new(job: &Job, layer: usize, j: usize) -> Self {
        let l = &job.layers[layer];
        let m = &l.moves[j];
        let xy = length(m.from, m.to);
        if !m.extrude || xy == 0. {
            return Self {
                distance: xy,
                ..Self::default()
            };
        }
        if matches!(m.role, Role::Ironing | Role::SupportIroning) {
            return Self {
                distance: f64::INFINITY,
                ..Self::default()
            };
        }
        let (_, flow, speed) = job.bead(layer, m);
        let d = m.path_length();
        let filament = job.corrected(m, layer, d, d * flow);
        let volume = filament * job.motion.filament_area();
        let dz = m
            .spiral
            .map(|r| r.to - r.from)
            .or_else(|| m.scarf.map(|r| r.to - r.from))
            .unwrap_or(0.);
        // The equalizer sees the rounded coordinates sent to the
        // motion planner, while extrusion is based on the geometric path.
        let grid = 10_f64.powi(job.motion.gcode.digits(m.role).0 as i32);
        let snap = |p: [f64; 2]| p.map(|v| (v * grid).round_ties_even() / grid);
        let rounded = length(snap(m.from), snap(m.to));
        if rounded == 0. {
            return Self::default();
        }
        let distance =
            rounded.hypot(l.thickness * f64::from(dz) + f64::from(m.contour[1] - m.contour[0]));
        let rate = speed * volume / distance;
        let adjustable = m.role != Role::Bridge
            && (!job.motion.rates.external_only
                || matches!(m.role, Role::OuterWall | Role::Overhang));
        Self {
            distance,
            rate,
            start: rate,
            end: rate,
            volume,
            adjustable,
            terminal: false,
        }
    }
}

// q² changes by at most 2 * slope * deposited volume. Clamp the incoming
// endpoint first, then bound the outgoing endpoint in the same pass.
fn sweep<'a>(
    lines: impl Iterator<Item = &'a mut Line>,
    slope: f64,
    mut incoming: Option<f64>,
    reverse: bool,
) -> Option<f64> {
    let mut gap = 0.;
    for line in lines {
        if line.terminal {
            incoming = None;
            continue;
        }
        if line.rate == 0. {
            gap += line.distance;
            if gap > MAX_GAP {
                incoming = None;
            }
            continue;
        }
        gap = 0.;
        let (a, b) = if reverse {
            (&mut line.end, &mut line.start)
        } else {
            (&mut line.start, &mut line.end)
        };
        if line.adjustable
            && let Some(q) = incoming
        {
            *a = a.min(q);
            *b = b.min((*a * *a + 2. * slope * line.volume).sqrt());
        }
        incoming = Some(*b);
    }
    incoming
}

impl Planner {
    pub fn prepare(&mut self, job: &Job, layer: usize) {
        let slope = job.motion.rates.slope;
        if slope == 0. {
            return;
        }
        self.lines.clear();
        let size = job.layers[layer].moves.len();
        self.lines
            .extend((0..size).map(|j| Line::new(job, layer, j)));
        if let Some(next) = job.layers.get(layer + 1) {
            self.lines
                .extend((0..next.moves.len().min(LOOKAHEAD)).map(|j| Line::new(job, layer + 1, j)));
        }
        // The reference leaves the final extrusion of each continuous
        // group outside its smoothing window. It retains the modal feed
        // of a preceding segment in the same path.
        let mut gap = if self.lines.len() == size + LOOKAHEAD {
            0.
        } else {
            f64::INFINITY
        };
        for line in self.lines.iter_mut().rev() {
            if line.rate == 0. {
                gap += line.distance;
            } else {
                line.terminal = gap > MAX_GAP;
                gap = 0.;
            }
        }
        let incoming = self.carry;
        sweep(self.lines.iter_mut().rev(), slope, None, true);
        // The terminal move of the next group is still outside the
        // reference window when this layer is drained. In particular a
        // single isolated stroke per layer cannot inherit a ramp.
        let continues = self.lines[size..]
            .iter()
            .find(|line| line.rate > 0.)
            .is_some_and(|line| !line.terminal);
        self.lines.truncate(size);
        self.carry = sweep(self.lines.iter_mut(), slope, incoming, false);
        if !continues {
            self.carry = None;
        }
        let moves = &job.layers[layer].moves;
        for j in 1..size {
            if self.lines[j].terminal
                && self.lines[j].adjustable
                && !moves[j].starts_path
                && moves[j - 1].role == moves[j].role
                && moves[j - 1].width == moves[j].width
                && let Some(previous) =
                    self.curve(j - 1, job.motion.rates, job.bead(layer, &moves[j - 1]).2)
            {
                let mut last = 0.;
                previous.visit(|_, v| last = v);
                let speed = job.bead(layer, &moves[j]).2;
                let rate = self.lines[j].rate * (last / speed).min(1.);
                self.lines[j].start = rate;
                self.lines[j].end = rate;
            }
        }
    }

    pub fn curve(&self, j: usize, cfg: Rates, speed: f64) -> Option<Curve> {
        let line = self.lines.get(j)?;
        if line.start == line.rate && line.end == line.rate {
            return None;
        }
        let curve = Curve::new(*line, cfg, speed);
        // Keep sub-grid transitions from producing empty G1 fragments.
        if (curve.up > 0. && curve.up * line.distance < 0.0015)
            || (curve.down > 0. && curve.down * line.distance < 0.0015)
        {
            return None;
        }
        Some(curve)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Curve {
    entry: f64,
    peak: f64,
    exit: f64,
    up: f64,
    down: f64,
    steps: f64,
}

impl Curve {
    fn new(line: Line, cfg: Rates, speed: f64) -> Self {
        let v = speed / line.rate;
        let a = line.start;
        let b = line.end;
        let steps = line.distance / cfg.segment;
        let steady = |q: f64| Self {
            entry: q,
            peak: q,
            exit: q,
            up: 0.,
            down: 0.,
            steps,
        };
        // The reference quantizes changes to whole mm³/min and suppresses
        // segmentation below 10 mm³/min.
        let small = |delta: f64| (60. * delta).round() < 10.;
        if line.terminal || steps <= 1. || small(line.rate - a.min(b)) {
            return steady((a.midpoint(b) * v).max(0.05 * speed));
        }
        let budget = 2. * cfg.slope * line.volume;
        if a.max(b) < line.rate {
            // Reserve at least one segment of steady extrusion at the peak.
            // Keep the square for the distance calculation. Squaring a
            // rounded square root can add an extra segment at an exact tie.
            let peak_sq =
                (line.rate * line.rate).min((budget * (1. - 1. / steps) + a * a + b * b) * 0.5);
            let peak = peak_sq.sqrt();
            if !small(peak - a.max(b)) {
                return Self {
                    entry: a * v,
                    peak: peak * v,
                    exit: b * v,
                    up: (peak_sq - a * a) / budget,
                    down: (peak_sq - b * b) / budget,
                    steps,
                };
            }
        }
        if a == b {
            return steady(a * v);
        }
        let mut ramp = ((a * a - b * b).abs() / budget).min(1.);
        if (1. - ramp) * steps < 0.5 {
            ramp = 1.;
        }
        Self {
            entry: a * v,
            peak: a.max(b) * v,
            exit: b * v,
            up: if a < b { ramp } else { 0. },
            down: if a > b { ramp } else { 0. },
            steps,
        }
    }

    // Fractions are cumulative, with the original endpoint emitted exactly
    // once. The last sample of a single ramp uses its endpoint feed.
    pub fn visit(self, mut part: impl FnMut(f64, f64)) {
        let emit = |part: &mut dyn FnMut(f64, f64), t: f64, s: f64| part(t, s.round().max(1.));
        let ramp = |part: &mut dyn FnMut(f64, f64),
                    start: f64,
                    span: f64,
                    from: f64,
                    to: f64,
                    ends: bool| {
            let count = (span * self.steps).ceil() as usize;
            for k in 1..=count {
                // On an accelerating ramp followed by a plateau the last
                // slope sample and the plateau have the same feed.
                if k == count && !ends && self.down == 0. {
                    break;
                }
                let t = if ends && k == count {
                    1.
                } else {
                    start + span * k as f64 / count as f64
                };
                let s = if k == count && (self.up == 0. || self.down == 0.) {
                    to
                } else {
                    from + (to - from) * (k as f64 - 0.5) / count as f64
                };
                emit(part, t, s);
            }
        };
        if self.up > 0. {
            ramp(&mut part, 0., self.up, self.entry, self.peak, self.up == 1.);
        }
        if self.up + self.down < 1. {
            emit(&mut part, 1. - self.down, self.peak);
        }
        if self.down > 0. {
            ramp(
                &mut part,
                1. - self.down,
                self.down,
                self.peak,
                self.exit,
                true,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stroke(rate: f64) -> Line {
        Line {
            rate,
            start: rate,
            end: rate,
            distance: 5.,
            volume: 0.5,
            adjustable: true,
            terminal: false,
        }
    }
    #[test]
    fn short_gaps_preserve_the_slope_in_both_directions() {
        for gap in [3., 3.01] {
            let mut rows = [
                stroke(2.),
                Line {
                    distance: gap,
                    ..Default::default()
                },
                stroke(7.),
                stroke(2.),
            ];
            sweep(rows.iter_mut().rev(), 5., None, true);
            sweep(rows.iter_mut(), 5., None, false);
            assert_eq!(rows[2].end, 2.);
            assert_eq!(rows[2].start, if gap == 3. { 2. } else { 3. });
        }
    }

    #[test]
    fn peak_and_plateau_have_one_original_endpoint() {
        let cfg = Rates {
            slope: 10.,
            segment: 1.,
            ..Default::default()
        };
        let ramp = Curve::new(
            Line {
                start: 2.,
                end: 2.,
                ..stroke(8.)
            },
            cfg,
            80.,
        );
        let mut points = vec![];
        ramp.visit(|t, v| points.push((t, v)));
        assert_eq!(points.len(), 5);
        assert!(points.windows(2).all(|p| p[0].0 < p[1].0));
        assert_eq!(points[4].0, 1.);
        assert!(points[1].1 < points[2].1 && points[3].1 < points[2].1);
        assert_eq!(points[0].1, points[4].1);
    }
}
