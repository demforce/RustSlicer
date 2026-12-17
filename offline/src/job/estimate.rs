//! Estimates use the same path and rectangular bead cross-section as the exporter.
use super::{Move, PI, PrintLayer, Profile};
use serde::Serialize;

#[derive(Debug, Default, Clone, Copy, Serialize, PartialEq)]
pub struct Statistics {
    pub filament_mm: f64,
    pub volume_mm3: f64,
    pub weight_g: f64,
    pub travel_mm: f64,
    pub motion_seconds: f64,
}

impl Statistics {
    pub fn cost_eur(&self, price_per_kg: f64) -> f64 {
        self.weight_g / 1000. * price_per_kg
    }
}

#[derive(Debug, Serialize)]
pub struct JobEstimate {
    pub total: Statistics,
    pub layers: Vec<Statistics>,
    /// Per move duration in export order, including a Z lift per layer.
    #[serde(skip)]
    pub step_seconds: Vec<f64>,
}

impl Move {
    pub fn length(&self) -> f64 {
        (self.to[0] - self.from[0]).hypot(self.to[1] - self.from[1])
    }
}

#[derive(Copy, Clone)]
struct Segment {
    length: f64,
    dir: [f64; 2],
    speed: f64,
    accel: f64,
}

impl Segment {
    fn new(m: &Move, p: &Profile) -> Self {
        let length = m.length();
        let (speed, accel) = if m.extrude {
            (p.process.extrusion_mm_s, p.estimation.extrusion_accel_mm_s2)
        } else {
            (p.process.travel_mm_s, p.estimation.travel_accel_mm_s2)
        };
        Self {
            length,
            dir: std::array::from_fn(|i| (m.to[i] - m.from[i]) / length),
            speed,
            accel,
        }
    }

    // Squared speed at the tangent of an arc with the allowed corner deviation.
    fn junction(self, next: Self, deviation: f64) -> f64 {
        let limit = self.speed.min(next.speed).powi(2);
        let dot = self.dir[0] * next.dir[0] + self.dir[1] * next.dir[1];
        if dot >= 1. - 1e-12 {
            return limit;
        }
        if dot <= -1. + 1e-12 {
            return 0.;
        }
        let cosine = ((1. + dot) / 2.).sqrt();
        limit.min(self.accel.min(next.accel) * deviation * cosine / (1. - cosine))
    }
}

// Input speeds are squared. The peak is limited either by the length
// available for acceleration and braking or by the commanded feed rate.
fn seconds(length: f64, speed: f64, accel: f64, entry: f64, exit: f64) -> f64 {
    let peak2 = (accel * length + (entry + exit) * 0.5).min(speed * speed);
    let peak = peak2.sqrt();
    let cruise = (length - (2. * peak2 - entry - exit) / (2. * accel)).max(0.);
    (2. * peak - entry.sqrt() - exit.sqrt()) / accel + cruise / peak
}

fn estimate_layer(
    layer: &PrintLayer,
    p: &Profile,
    speeds: &mut Vec<f64>,
    times: &mut Vec<f64>,
) -> Statistics {
    // Each separate Z lift starts and ends at rest, including the first lift.
    let mut result = Statistics {
        motion_seconds: seconds(
            layer.thickness,
            p.process.z_mm_s,
            p.estimation.z_accel_mm_s2,
            0.,
            0.,
        ),
        ..Statistics::default()
    };
    times.push(result.motion_seconds);
    let first = times.len();
    times.resize(first + layer.moves.len(), 0.);
    speeds.clear();
    speeds.push(0.);
    for (i, m) in layer.moves.iter().enumerate() {
        let segment = Segment::new(m, p);
        if m.extrude {
            result.volume_mm3 += segment.length * m.width * layer.thickness;
        } else {
            result.travel_mm += segment.length;
        }
        let corner = layer.moves.get(i + 1).map_or(0., |next| {
            segment.junction(Segment::new(next, p), p.estimation.junction_deviation_mm)
        });
        speeds.push(corner.min(speeds[i] + 2. * segment.accel * segment.length));
    }
    // Back-propagate braking constraints before timing each segment.
    for (i, m) in layer.moves.iter().enumerate().rev() {
        let s = Segment::new(m, p);
        speeds[i] = speeds[i].min(speeds[i + 1] + 2. * s.accel * s.length);
        times[first + i] = seconds(s.length, s.speed, s.accel, speeds[i], speeds[i + 1]);
        result.motion_seconds += times[first + i];
    }
    result.filament_mm = result.volume_mm3 / (PI * (p.printer.filament_mm / 2.).powi(2));
    result.weight_g = result.volume_mm3 * p.estimation.density_g_cm3 / 1000.;
    result
}

impl JobEstimate {
    pub(super) fn calculate(layers: &[PrintLayer], profile: &Profile) -> Self {
        let mut speeds = Vec::new();
        let mut total = Statistics::default();
        let mut step_seconds = Vec::new();
        let layers = layers
            .iter()
            .map(|layer| {
                let stats = estimate_layer(layer, profile, &mut speeds, &mut step_seconds);
                total.travel_mm += stats.travel_mm;
                total.motion_seconds += stats.motion_seconds;
                total.volume_mm3 += stats.volume_mm3;
                total.filament_mm += stats.filament_mm;
                total.weight_g += stats.weight_g;
                stats
            })
            .collect();
        Self {
            total,
            layers,
            step_seconds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn triangular_trapezoidal_and_connected_motion() {
        assert_eq!(seconds(1., 10., 4., 0., 0.), 1.);
        assert_eq!(seconds(20., 4., 4., 0., 0.), 6.);
        assert_eq!(seconds(20., 4., 4., 16., 16.), 5.);
        let a = Segment {
            length: 1.,
            dir: [1., 0.],
            speed: 20.,
            accel: 1000.,
        };
        assert_eq!(a.junction(Segment { speed: 10., ..a }, 0.), 100.);
        assert_eq!(
            a.junction(
                Segment {
                    dir: [-1., 0.],
                    ..a
                },
                0.02
            ),
            0.
        );
        let corner = Segment { dir: [0., 1.], ..a };
        assert!((a.junction(corner, 0.02) - 20. * (1. + 2f64.sqrt())).abs() < 1e-8);
        assert_eq!(a.junction(corner, 0.), 0.);
    }

    #[test]
    fn short_segments_accelerate_and_brake_across_boundaries() {
        let mut p = Profile::default();
        p.estimation.travel_accel_mm_s2 = 4.;
        p.estimation.z_accel_mm_s2 = 4.;
        let layer = PrintLayer {
            z: 1.,
            thickness: 1.,
            moves: (0..4)
                .map(|i| Move {
                    from: [i as f64, 0.],
                    to: [i as f64 + 1., 0.],
                    extrude: false,
                    width: 0.,
                    role: crate::job::MoveRole::Travel,
                })
                .collect(),
        };
        let mut speeds = Vec::new();
        let stats = estimate_layer(&layer, &p, &mut speeds, &mut vec![]);
        assert_eq!(speeds, [0., 8., 16., 8., 0.]);
        assert!((stats.motion_seconds - 3.).abs() < 1e-10);
        assert_eq!(stats.travel_mm, 4.);
        assert_eq!(stats.weight_g, 0.);
    }
}
