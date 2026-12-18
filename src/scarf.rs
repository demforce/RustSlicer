//! A scarf replaces a butt seam with two passes over the start of a loop.
//! The first climbs from the previous layer. The second completes the bead.
use crate::{
    job::Role,
    medial::{Track, length, mix},
    slice::Point2,
};
use geo::{Intersects, MultiPolygon, Point};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    None,
    External,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Amount {
    pub value: f64,
    pub percent: bool,
}
impl Amount {
    pub fn resolve(self, base: f64) -> f64 {
        if self.percent {
            self.value * base / 100.
        } else {
            self.value
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scarf {
    pub scope: Scope,
    pub inner: bool,
    pub conditional: bool,
    pub angle: u8,
    pub overhang: f64,
    pub entire: bool,
    pub length: f64,
    pub steps: u16,
    pub start: Amount,
    pub speed: Amount,
    pub flow: f64,
}
impl Default for Scarf {
    fn default() -> Self {
        Self {
            scope: Scope::None,
            inner: false,
            conditional: false,
            angle: 155,
            overhang: 40.,
            entire: false,
            length: 20.,
            steps: 10,
            start: Amount {
                value: 0.,
                percent: true,
            },
            speed: Amount {
                value: 100.,
                percent: true,
            },
            flow: 1.,
        }
    }
}

/// Z and extrusion ratios relative to the nominal layer. The return pass
/// stays at the top of the layer and supplies the complementary flow.
#[derive(Clone, Copy, Debug)]
pub struct Slope {
    pub from: f32,
    pub to: f32,
    pub flow: f32,
}

impl Scarf {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.angle > 180
            || !(0.0..=100.).contains(&self.overhang)
            || !(0.0..=1e6).contains(&self.length)
            || self.steps == 0
            || !(0.0..=1e6).contains(&self.start.value)
            || !(1.0..=1e6).contains(&self.speed.value)
            || !(0.0..=2.).contains(&self.flow)
        {
            return Err("Parametri giunzione a sciarpa non validi.".into());
        }
        Ok(())
    }
    pub(crate) fn enabled(self) -> bool {
        self.scope != Scope::None && (self.entire || self.length > 0.)
    }
    pub(crate) fn applies(
        self,
        path: &Track,
        role: Role,
        nozzle: f64,
        below: Option<&MultiPolygon>,
    ) -> bool {
        if !self.enabled() || !(role == Role::OuterWall || role == Role::InnerWall && self.inner) {
            return false;
        }
        // Before applying clockwise overrides, holes run in reverse.
        if self.scope == Scope::External && path.is_hole() {
            return false;
        }
        if !self.conditional {
            return true;
        }
        if !smooth(path, nozzle, self.angle) {
            return false;
        }
        if self.overhang == 0. {
            return true;
        }
        // Probe toward the unsupported side of the bead at the seam.
        let (a, b) = (path.points[0], path.points[1]);
        let scale = path.widths[0] * (0.5 - self.overhang / 100.) / length(a, b).max(1e-9);
        let sample = Point::new(a[0] + (b[1] - a[1]) * scale, a[1] - (b[0] - a[0]) * scale);
        below.is_some_and(|region| region.intersects(&sample))
    }

    pub(crate) fn span(self, path: &Track) -> f64 {
        let length = path.length();
        if self.entire {
            length
        } else {
            length.min(self.length)
        }
    }
    pub(crate) fn segments(
        self,
        path: &Track,
        height: f64,
        gap: f64,
        inner: bool,
        mut emit: impl FnMut(Point2, Point2, f64, Option<Slope>) -> Result<(), String>,
    ) -> Result<(), String> {
        let span = self.span(path);
        let front = if inner && gap > 0. {
            0.4 * span
        } else {
            2. * gap
        };
        let tail = span - 2. * gap;
        let initial = (self.start.resolve(height) / height).min(0.99);
        // Avoid subdividing below the XY resolution. Otherwise a very
        // short scarf with many steps can drop both passes entirely.
        let max_step = (span / f64::from(self.steps)).max(4e-6);
        for finish in [false, true] {
            let (lo, hi) = if finish { (0., tail) } else { (front, span) };
            let ratio = |d: f64| {
                let t = ((d - lo) / (hi - lo)).clamp(0., 1.);
                if finish {
                    (1. - initial) * (1. - t * (1. - gap / span))
                } else {
                    initial + (1. - initial) * t
                }
            };
            let mut start = 0.;
            for (p, &width) in path.points.windows(2).zip(&path.widths) {
                let len = length(p[0], p[1]);
                if len < 1e-9 {
                    continue;
                }
                let end = start + len;
                let at = |d: f64| mix(p[0], p[1], ((d - start) / len).clamp(0., 1.));
                if start < span && end > lo && start < hi {
                    // Binary subdivision preserves existing corners and the
                    // same sample positions on both passes before trimming.
                    let run = len.min(span - start);
                    let count = ((run / max_step - 1e-10).ceil() as usize)
                        .max(1)
                        .next_power_of_two();
                    for i in 0..count {
                        let a = lo.max(start + run * i as f64 / count as f64);
                        let b = hi.min(start + run * (i + 1) as f64 / count as f64);
                        if b - a < 1e-6 {
                            continue;
                        }
                        let flow = ratio(b) as f32;
                        let slope = Slope {
                            from: if finish { 1. } else { ratio(a) as f32 },
                            to: if finish { 1. } else { flow },
                            flow,
                        };
                        emit(at(a), at(b), width, Some(slope))?;
                    }
                }
                if !finish && end > span + 1e-6 {
                    emit(at(start.max(span)), p[1], width, None)?;
                }
                if finish && end >= hi {
                    break;
                }
                start = end;
            }
        }
        Ok(())
    }
}

// Measure corners over at least one nozzle diameter of path on either side.
// Use cyclic prefix distances so dense triangulations stay O(n log n).
fn smooth(path: &Track, arm: f64, angle: u8) -> bool {
    let n = path.widths.len();
    let mut distances = Vec::with_capacity(n + 1);
    distances.push(0.);
    for p in path.points.windows(2) {
        distances.push(distances.last().unwrap() + length(p[0], p[1]));
    }
    let total = distances[n];
    if total <= 2. * arm {
        return false;
    }
    let cosine = f64::from(angle).to_radians().cos();
    (0..n).all(|i| {
        let prev = (distances[i] - arm).rem_euclid(total);
        let next = (distances[i] + arm).rem_euclid(total);
        let a = path.points[distances.partition_point(|&d| d <= prev) - 1];
        let b = path.points[i];
        let c = path.points[distances.partition_point(|&d| d < next)];
        let product = length(a, b) * length(c, b);
        product > 1e-12
            && (a[0] - b[0]) * (c[0] - b[0]) + (a[1] - b[1]) * (c[1] - b[1]) <= cosine * product
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Rect;

    #[test]
    fn conditional_scarf_requires_support_at_the_seam() {
        let mut settings = Scarf {
            scope: Scope::All,
            conditional: true,
            angle: 85,
            ..Scarf::default()
        };
        let path = Track::uniform(vec![[0., 0.], [8., 0.], [8., 8.], [0., 8.], [0., 0.]], 0.4);
        let supported = MultiPolygon(vec![Rect::new((-1., -0.1), (9., 9.)).to_polygon()]);
        let overhang = MultiPolygon(vec![Rect::new((-1., 0.1), (9., 9.)).to_polygon()]);
        assert!(settings.applies(&path, Role::OuterWall, 0.4, Some(&supported)));
        assert!(!settings.applies(&path, Role::OuterWall, 0.4, Some(&overhang)));
        settings.overhang = 0.;
        assert!(settings.applies(&path, Role::OuterWall, 0.4, Some(&overhang)));
    }
}
