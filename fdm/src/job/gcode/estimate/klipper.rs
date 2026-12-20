//! Klipper plans junctions in XYZ. A second acceleration envelope limits
//! the speed reached on short runs, even across many collinear segments.
use super::Block;

enum Cruise {
    Ratio(f64),
    AccelToDecel(f64),
}

struct Envelope {
    entry_sq: f64,
    delta_sq: f64,
}

pub(super) struct Queue {
    cruise: Cruise,
    deviation: f64,
    limits: Vec<Envelope>,
}

impl Queue {
    pub fn new() -> Self {
        Self {
            cruise: Cruise::Ratio(0.5),
            deviation: 0.,
            limits: Vec::new(),
        }
    }

    pub fn configure(&mut self, ratio: Option<f64>, accel_to_decel: Option<f64>) {
        if let Some(r) = ratio {
            self.cruise = Cruise::Ratio(r);
        } else if let Some(a) = accel_to_decel {
            self.cruise = Cruise::AccelToDecel(a);
        }
    }

    pub fn append(
        &mut self,
        block: &mut Block,
        previous: Option<&Block>,
        from: [f64; 4],
        to: [f64; 4],
        live_accel: f64,
        corner_speed: f64,
    ) {
        let deviation = corner_speed.powi(2) * (std::f64::consts::SQRT_2 - 1.) / live_accel;
        if let Some(prev) = previous {
            if from[..3] == [0.; 3] || to[..3] == [0.; 3] {
                block.entry = 0.;
            } else {
                // A step in extrusion per mm allows a 1 mm/s change in E speed.
                let mut limit = prev.reachable(prev.entry).min(block.entry);
                if from[3] != to[3] {
                    limit = limit.min(1. / (to[3] - from[3]).abs());
                }
                let dot = (from[0] * to[0] + from[1] * to[1] + from[2] * to[2]).clamp(-1., 1.);
                let sine = ((1. + dot) * 0.5).sqrt();
                if sine < 1. {
                    let radius = sine / (1. - sine);
                    let half_tan = 0.5 * sine / ((1. - dot) * 0.5).sqrt();
                    let turn = |b: &Block, jd: f64| {
                        (radius * jd).min(half_tan * b.length) * b.acceleration
                    };
                    limit = limit.min(
                        turn(prev, self.deviation)
                            .min(turn(block, deviation))
                            .sqrt(),
                    );
                }
                block.entry = limit;
            }
        }
        let cruise_accel = match self.cruise {
            Cruise::Ratio(r) => live_accel * (1. - r),
            Cruise::AccelToDecel(a) => live_accel.min(a),
        };
        let reachable = self.limits.last().map_or(0., |p| p.entry_sq + p.delta_sq);
        self.limits.push(Envelope {
            entry_sq: reachable.min(block.entry.powi(2)),
            delta_sq: 2. * block.length * block.acceleration.min(cruise_accel),
        });
        self.deviation = deviation;
    }

    pub fn plan(mut self, blocks: &mut [Block]) {
        let (mut next, mut next_cruise, mut peak) = (0., 0., 0.);
        let mut pending = false;
        // Work in squared speeds. Reuse the envelope for the peak to
        // propagate forward into a run of decelerating segments.
        for (b, env) in blocks.iter_mut().zip(&mut self.limits).rev() {
            let reachable = next + 2. * b.length * b.acceleration;
            next = b.entry.powi(2).min(reachable);
            let ceiling = next_cruise + env.delta_sq;
            let start = ceiling.min(env.entry_sq);
            b.entry = next.sqrt();
            if start < ceiling {
                if pending || start + env.delta_sq > next_cruise {
                    peak = b.feed.powi(2).min((start + ceiling) * 0.5);
                }
                b.feed = b.feed.min(peak.min((next + reachable) * 0.5).sqrt());
                env.entry_sq = peak;
                pending = false;
            } else {
                env.entry_sq = -1.;
                pending = true;
            }
            next_cruise = start;
        }
        for (b, env) in blocks.iter_mut().zip(self.limits) {
            if env.entry_sq < 0. {
                peak = peak.min(b.entry.powi(2));
                b.feed = peak.sqrt();
            } else {
                peak = env.entry_sq;
            }
        }
    }
}
