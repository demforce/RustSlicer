//! Interpolate overhang speeds with optional curl prediction. Keep predictions separate
//! from emitted moves: a seam gap or a speed split must not change the
//! curvature used to predict the next layer.
use super::{Band, Move, Paths, Point2, Role, Section, length, mix};
use crate::{bridge::Mask, job::bead_pitch, profile::Motion};
use geo::{Line, Point};
use rstar::{PointDistance, RTree, primitives::GeomWithData};
use std::rc::{Rc, Weak};

mod prediction;

type Edge = GeomWithData<Line, f64>;

#[derive(Default)]
pub(crate) struct State {
    predict_curl: bool,
    previous: RTree<Edge>,
    raised: bool,
    // Consecutive identical sections after all lift has decayed. Once
    // stable, the same index can be used again without advancing time.
    stable: usize,
    boundary: Option<(Weak<Section>, Mask)>,
}

impl State {
    pub fn new(predict_curl: bool) -> Self {
        Self {
            predict_curl,
            ..Self::default()
        }
    }

    pub fn reusable(&self, band: &Band, ramp: usize) -> bool {
        self.stable >= 3
            && band.index >= ramp + 2
            && self
                .boundary
                .as_ref()
                .is_some_and(|(section, _)| section.as_ptr() == Rc::as_ptr(&band.section))
    }

    pub fn layer(
        &mut self,
        paths: &mut Paths,
        start: usize,
        band: &Band,
        lower: Option<&Band>,
        motion: &Motion,
        local: &crate::profile::Deposition,
    ) -> Result<(), String> {
        let boundary = lower.map(|b| {
            self.boundary
                .take()
                .filter(|(s, _)| s.as_ptr() == Rc::as_ptr(&b.section))
                .unwrap_or_else(|| (Rc::downgrade(&b.section), Mask::new(&b.section.material)))
        });
        if let Some((_, mask)) = &boundary {
            let input = paths.moves.split_off(start);
            paths.remaining += input.len();
            let mut probes = Probes::default();
            let mut last_request = None;
            for mut m in input {
                if !matches!(
                    m.role,
                    Role::InnerWall | Role::OuterWall | Role::Overhang | Role::Bridge
                ) {
                    paths.charge(1)?;
                    paths.moves.push(m);
                    continue;
                }
                let local = if m.local_rate == 0 {
                    local
                } else {
                    &paths.local_fill.rates[usize::from(m.local_rate) - 1]
                };
                if crate::bridge::WallCuts::for_layer(motion, local)
                    != crate::bridge::WallCuts::Interpolate
                {
                    paths.charge(1)?;
                    paths.moves.push(m);
                    continue;
                }
                // During planning, bypass the discrete speed bands. G-code,
                // timing and pressure advance all read the resulting limit.
                m.curled_speed = u16::MAX;
                let predict = local.surface.external.curled;
                let h = local.surface.bead_height(m.role, m.width, band.thickness);
                let rates = Rates::new(motion, &m, h, band.index + paths.raft_layers, local);
                // Bridge roles already use bridge cooling. If even the
                // slowest endpoint cannot lower the commanded feed, a
                // crossing of the supporting contour needs no extra move.
                if !predict
                    && matches!(m.role, Role::Overhang | Role::Bridge)
                    && rates
                        .values
                        .iter()
                        .all(|v| v.round() >= rates.requested - 1.)
                {
                    paths.charge(1)?;
                    paths.moves.push(m);
                    continue;
                }
                let samples = probes.samples(mask, &m, &rates, paths.remaining)?;
                paths.charge(samples.len() - 1)?;
                for pair in samples.windows(2) {
                    let [a, b] = [pair[0], pair[1]];
                    let mut part = m.section(a.t, b.t);
                    let curl = if predict && self.raised {
                        self.influence(&part, h)
                    } else {
                        0.
                    };
                    let limit = rates
                        .speed(a.ratio)
                        .min(rates.speed(b.ratio))
                        .min(rates.speed(curl));
                    if limit < rates.requested - 1. {
                        part.curled_speed = limit.max(1.) as u16;
                        // The reference writer suppresses changes of at most
                        // 1 mm/s relative to the last commanded feed in this
                        // path. Returning to the nominal speed always wins.
                        if !part.seam
                            && !part.starts_path
                            && last_request == Some(rates.requested)
                            && let Some(prev) = paths.moves.last()
                            && prev.role == part.role
                            && prev.to == part.from
                            && prev.width == part.width
                            && prev.filament == part.filament
                            && prev.curled_speed.abs_diff(part.curled_speed) <= 1
                        {
                            part.curled_speed = prev.curled_speed;
                        }
                    }
                    last_request = Some(rates.requested);
                    // Fan overlap accounts for both the physical overhang
                    // and the estimated lift. Speed takes the slower limit.
                    let unsupported = a.ratio.max(b.ratio) + curl;
                    part.overhang =
                        [0.1, 0.25, 0.5, 0.75].partition_point(|&v| v <= unsupported + 1e-6) as u8;
                    part.bridge_edge = unsupported >= 0.95 - 1e-6;
                    paths.moves.push(part);
                }
            }
        }
        let repeated = lower.is_some_and(|b| Rc::ptr_eq(&b.section, &band.section));
        if !self.predict_curl {
            // No lift carries over to the next layer. Reuse starts only
            // once both the current and the replayed layer have support
            // from the same section.
            self.stable = if repeated { self.stable + 1 } else { 0 };
        } else if !repeated || self.stable == 0 {
            self.predict(
                band,
                boundary.as_ref().map(|(_, m)| m),
                paths.nominal,
                local.surface.external.detect_walls,
            )?;
            self.stable = usize::from(repeated && self.previous.iter().all(|e| e.data == 0.));
        } else {
            self.stable += 1;
        }
        self.boundary = boundary;
        Ok(())
    }

    fn influence(&self, m: &Move, h: f64) -> f64 {
        let center = Point::from(mix(m.from, m.to, 0.5));
        let reach = 10. * m.width;
        let len = length(m.from, m.to);
        let mut covered = 0.;
        let mut risk = 0_f64;
        for edge in self.previous.locate_within_distance(center, reach * reach) {
            if edge.data <= 0.1 {
                continue;
            }
            if len > 2. {
                covered += projection(edge.geom(), m, len, reach);
            }
            let proximity = 1. - edge.distance_2(&center).sqrt() / reach;
            risk = risk.max(proximity.powi(2) * edge.data / (10. * h));
        }
        if len > 2. && covered < 0.4 * len {
            0.
        } else {
            risk
        }
    }
}

// Length parallel to the move after clipping to its strip of influence.
fn projection(edge: &Line, m: &Move, len: f64, reach: f64) -> f64 {
    let dx = (m.to[0] - m.from[0]) / len;
    let dy = (m.to[1] - m.from[1]) / len;
    let local = |p: geo::Coord| {
        let (x, y) = (p.x - m.from[0], p.y - m.from[1]);
        (dx * x + dy * y, dx * y - dy * x)
    };
    let (a, u) = local(edge.start);
    let (b, v) = local(edge.end);
    if u.min(v) > reach || u.max(v) < -reach {
        return 0.;
    }
    let cut = |t: f64| a + (b - a) * t.clamp(0., 1.);
    let (a, b) = if u == v {
        (a, b)
    } else {
        (cut((-reach - u) / (v - u)), cut((reach - u) / (v - u)))
    };
    (a.clamp(0., len) - b.clamp(0., len)).abs()
}

#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    ratio: f64,
}

struct Rates {
    requested: f64,
    values: [f64; 6],
    fan: Option<f64>,
}

impl Rates {
    fn new(
        motion: &Motion,
        m: &Move,
        h: f64,
        index: usize,
        local: &crate::profile::Deposition,
    ) -> Self {
        let scarf = local.scarf;
        let area =
            bead_pitch(m.width, h) * h * m.scarf.map_or(1., |s| scarf.flow * f64::from(s.flow));
        let (flow, requested) = motion.rate(local, m, index, h, area, m.scarf.map(|_| scarf.speed));
        let mut reference = local.speed[usize::from(m.role != Role::OuterWall)];
        if motion.max_flow > 0. {
            reference = reference.min(motion.max_flow / (flow * motion.filament_area()));
        }
        if m.scarf.is_some() {
            reference = reference.min(scarf.speed.resolve(reference));
        }
        let mut values = [reference; 6];
        for (rate, slot) in local.surface.external.speeds.iter().zip(&mut values[1..]) {
            let speed = rate.resolve(reference);
            if speed >= 0.5 {
                *slot = speed;
            }
        }
        values[5] = if !local.surface.external.curled || m.role == Role::Bridge {
            local.surface.bridge.base_speed
        } else {
            values[4]
        };
        let c = motion.cooling;
        let fan = (c.enabled
            && c.bridges
            && c.threshold > 0
            && matches!(m.role, Role::InnerWall | Role::OuterWall))
        .then_some(f64::from(c.threshold) / 100.);
        Self {
            requested,
            values,
            fan,
        }
    }

    fn speed(&self, d: f64) -> f64 {
        const LEVELS: [f64; 6] = [0.10, 0.25, 0.5, 0.75, 0.87, 1.0];
        if d <= LEVELS[0] + 1e-7 {
            return self.requested;
        }
        let i = LEVELS.partition_point(|&v| v < d);
        let limit = if i == LEVELS.len() {
            self.values[5]
        } else {
            let t = (d - LEVELS[i - 1]) / (LEVELS[i] - LEVELS[i - 1]);
            self.values[i - 1] * (1. - t) + self.values[i] * t
        };
        self.requested.min(limit.round())
    }

    fn affected(&self, a: Sample, b: Sample) -> bool {
        self.speed(a.ratio) < self.speed(b.ratio) - 1.
            || self
                .fan
                .is_some_and(|v| a.ratio + 1e-6 >= v && b.ratio + 1e-6 < v)
    }

    fn changed(&self, a: Sample, b: Sample) -> bool {
        self.affected(a, b) || self.affected(b, a)
    }

    fn ends(
        &self,
        a: Sample,
        b: Sample,
        width: f64,
        len: f64,
        sample: &impl Fn(f64) -> Sample,
        out: &mut Vec<Sample>,
    ) {
        let supported = Sample { t: 0., ratio: 0. };
        if (b.t - a.t) * len >= 2. && (self.affected(a, supported) || self.affected(b, supported)) {
            let mut cuts = [
                a.t + (a.ratio + 1.5) * width / len,
                b.t - (b.ratio + 1.5) * width / len,
            ];
            cuts.sort_by(f64::total_cmp);
            let min = 0.25 * width / len;
            let [left, right] = cuts.map(|t| (t > a.t + min && t < b.t - min).then(|| sample(t)));
            if let Some(p) = left
                && (self.changed(p, a) || self.changed(p, right.unwrap_or(b)))
            {
                out.push(p);
            }
            if let Some(p) = right {
                let last = *out.last().unwrap();
                if p.t - last.t > min && (self.changed(p, last) || self.changed(p, b)) {
                    out.push(p);
                }
            }
        }
        out.push(b);
    }
}

#[derive(Default)]
struct Probes {
    cuts: Vec<f64>,
    samples: Vec<Sample>,
}

impl Probes {
    fn samples(
        &mut self,
        mask: &Mask,
        m: &Move,
        rates: &Rates,
        budget: usize,
    ) -> Result<&[Sample], String> {
        let sample = |t| Sample {
            t,
            ratio: 0.5 + mask.signed_distance(mix(m.from, m.to, t)) / m.width,
        };
        let (a, b) = (sample(0.), sample(1.));
        let out = &mut self.samples;
        out.clear();
        out.push(a);
        let len = length(m.from, m.to);
        self.cuts.clear();
        if (a.ratio > 0.5 + 1e-6) != (b.ratio > 0.5 + 1e-6) {
            mask.cuts(Line::new(m.from, m.to), &mut self.cuts);
            self.cuts.sort_by(f64::total_cmp);
        }
        let min = 0.25 * m.width / len;
        let mut start = a;
        for t in self.cuts.iter().copied().chain([1.]) {
            if t != 1. && (t <= start.t + min || t >= 1. - min) {
                continue;
            }
            if start.t == 1. {
                break;
            }
            let end = if t == 1. { b } else { Sample { t, ratio: 0.5 } };
            // Uniform midpoint subdivision discovers pockets between supported
            // ends. Keep the samples bracketing each speed or fan transition.
            // A slower endpoint alone is handled by the finer end cuts.
            let mut count = 1;
            while count < 1024 && len * (t - start.t) >= f64::from(count) * m.width.max(2.) {
                count *= 2;
            }
            let mut prev = start;
            let next = |i| {
                if i == count {
                    end
                } else {
                    sample(start.t + (t - start.t) * f64::from(i) / f64::from(count))
                }
            };
            let mut at = next(1);
            for i in 1..count {
                let after = next(i + 1);
                if rates.affected(at, prev)
                    || (prev.t != start.t && rates.affected(prev, at))
                    || rates.affected(at, after)
                    || (after.t != end.t && rates.affected(after, at))
                {
                    rates.ends(prev, at, m.width, len, &sample, out);
                    prev = at;
                }
                at = after;
            }
            rates.ends(prev, end, m.width, len, &sample, out);
            if out.len() - 1 > budget {
                return Err(super::LIMIT.into());
            }
            start = end;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::polygon;

    fn wall() -> Move {
        Move {
            width: 0.4,
            extrude: true,
            ..Move::transit([0., 0.], [16., 0.], Role::OuterWall)
        }
    }

    #[test]
    fn crossing_a_cavity_with_supported_ends_changes_speed_and_fan() {
        let region = polygon!(
            exterior: [(x:-1.,y:-2.),(x:17.,y:-2.),(x:17.,y:2.),(x:-1.,y:2.)],
            interiors: [[(x:6.,y:-1.),(x:6.,y:1.),(x:10.,y:1.),(x:10.,y:-1.)]]
        );
        let mask = Mask::new(&geo::MultiPolygon(vec![region]));
        let mut probes = Probes::default();
        for rates in [
            Rates {
                requested: 100.,
                values: [100., 80., 60., 40., 20., 20.],
                fan: None,
            },
            Rates {
                requested: 100.,
                values: [100.; 6],
                fan: Some(0.95),
            },
        ] {
            let samples = probes.samples(&mask, &wall(), &rates, 100).unwrap();
            assert!(samples.len() > 3);
            assert!(samples.windows(2).all(|p| p[0].t < p[1].t));
            assert!(samples.first().unwrap().ratio < 0.);
            assert!(samples.last().unwrap().ratio < 0.);
            assert!(samples.iter().any(|s| s.ratio >= 1.));
            assert!(probes.samples(&mask, &wall(), &rates, 1).is_err());
        }
    }

    #[test]
    fn a_short_or_transverse_curl_cannot_slow_an_entire_long_wall() {
        let risk = |line: Line| {
            State {
                previous: RTree::bulk_load(vec![Edge::new(line, 2.)]),
                raised: true,
                ..State::default()
            }
            .influence(&wall(), 0.2)
        };
        assert_eq!(risk(Line::new([8., -6.], [8., 6.])), 0.);
        assert_eq!(risk(Line::new([5., 0.], [11., 0.])), 0.);
        assert_eq!(risk(Line::new([4., 0.], [12., 0.])), 1.);
    }
}
