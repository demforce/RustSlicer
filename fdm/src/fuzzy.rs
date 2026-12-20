//! Resample selected walls after planning their widths, before splitting
//! overhangs, trimming seams and calculating volumetric flow.
mod gradients;
mod noise;
mod paint;
mod regions;
pub(crate) use paint::{Paint, Selection};

use crate::{
    bridge::Mask,
    medial::{Track, length, mix},
    slice::Point2,
    walls::{Generator, WallSettings},
};
use geo::{Buffer, Line, MultiPolygon};
use std::f64::consts::{FRAC_PI_4, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Off,
    /// Apply texture only on painted external walls (Orca setting `none`).
    Painted,
    External,
    Hole,
    All,
    AllWalls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Displacement,
    Extrusion,
    Combined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Noise {
    Classic,
    Perlin,
    Billow,
    RidgedMulti,
    Voronoi,
    Ripple,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fuzzy {
    pub scope: Scope,
    pub mode: Mode,
    pub first_layer: bool,
    pub noise: Noise,
    pub thickness: f64,
    pub distance: f64,
    pub scale: f64,
    pub octaves: u8,
    pub persistence: f64,
    pub ripples: u32,
    pub ripple_offset: f64,
    pub ripple_layers: u32,
}

impl Default for Fuzzy {
    fn default() -> Self {
        Self {
            scope: Scope::Off,
            mode: Mode::Displacement,
            first_layer: false,
            noise: Noise::Classic,
            thickness: 0.2,
            distance: 0.3,
            scale: 1.,
            octaves: 4,
            persistence: 0.5,
            ripples: 15,
            ripple_offset: 50.,
            ripple_layers: 1,
        }
    }
}

impl Fuzzy {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if !(0.0..=2.).contains(&self.thickness)
            || !(0.01..=5.).contains(&self.distance)
            || !(0.1..=500.).contains(&self.scale)
            || !(1..=10).contains(&self.octaves)
            || !(0.01..=1.).contains(&self.persistence)
            || !(0.0..=100.).contains(&self.ripple_offset)
            || !(1..=i32::MAX as u32).contains(&self.ripples)
            || !(1..=i32::MAX as u32).contains(&self.ripple_layers)
        {
            return Err("Parametri della superficie ruvida non validi.".into());
        }
        Ok(())
    }

    pub(crate) fn enabled(self) -> bool {
        self.scope != Scope::Off && self.thickness >= 0.001
    }
}

// Arc length of the leftmost crossing of the object's horizontal midline.
// Disconnected loops that miss it use their nearest vertex.
fn anchor(path: &Track, y: f64) -> f64 {
    let (mut x, mut nearest) = (f64::INFINITY, f64::INFINITY);
    let (mut arc, mut at) = (0., 0.);
    for pair in path.points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let d = length(a, b);
        if (a[1] - y) * (b[1] - y) <= 0. {
            let t = if a[1] == b[1] {
                0.
            } else {
                (y - a[1]) / (b[1] - a[1])
            };
            let q = mix(a, b, t)[0];
            if q < x {
                x = q;
                at = arc + d * t;
            }
        } else if x.is_infinite() && (a[1] - y).abs() < nearest {
            nearest = (a[1] - y).abs();
            at = arc;
        }
        arc += d;
    }
    at
}

pub(crate) struct Texture {
    cfg: Fuzzy,
    regions: Vec<(Fuzzy, Mask)>,
    classic: bool,
    layer: usize,
    center: Point2,
    z: f64,
    correction: f64,
    supported: Option<Mask>,
    pub paint: Option<std::rc::Rc<Selection>>,
}

impl Texture {
    pub fn new(
        w: WallSettings,
        layer: usize,
        center: Point2,
        z: f64,
        height: f64,
        width: f64,
        lower: Option<&MultiPolygon>,
    ) -> Option<Self> {
        let cfg = w.fuzzy;
        if !cfg.enabled() || layer == 0 && !cfg.first_layer {
            return None;
        }
        Some(Self {
            cfg,
            regions: Vec::new(),
            classic: w.generator == Generator::Classic,
            layer,
            center,
            z,
            correction: height * (1. - FRAC_PI_4),
            paint: None,
            supported: lower.map(|p| Mask::new(&p.buffer(width + cfg.thickness))),
        })
    }

    // Overhang reversal applies to the whole stack. Orca only forces
    // this when contour texturing is on, including for selected holes.
    pub fn reverse_stack(&self, path: &Track) -> bool {
        let hole = path.is_hole();
        self.configs().any(|cfg| match cfg.scope {
            Scope::External => !hole,
            Scope::All | Scope::AllWalls => true,
            Scope::Off | Scope::Painted | Scope::Hole => false,
        })
    }

    fn sample(
        &self,
        path: &mut Track,
        cfg: Fuzzy,
        depth: usize,
        remaining: usize,
        loop_closed: bool,
    ) -> Result<(), String> {
        let paint = if cfg.scope == Scope::Painted {
            self.paint.as_deref()
        } else {
            None
        };
        let closed = path.closed();
        let ripple = cfg.noise == Noise::Ripple;
        let mode = if ripple || self.classic && loop_closed {
            Mode::Displacement
        } else {
            cfg.mode
        };
        let perimeter = path.length();
        if perimeter < cfg.distance * if closed { 3. } else { 1. } {
            return Ok(());
        }
        let origin = if ripple {
            anchor(path, self.center[1])
        } else {
            0.
        };
        let phase =
            ((self.layer / cfg.ripple_layers as usize) as f64 * cfg.ripple_offset / 100.).fract();
        let key = |k: usize| ((path.points[0][k] - self.center[k]) * 1e6).round() as i64 as u64;
        let mut rng = noise::Sequence(
            key(0).rotate_left(17)
                ^ key(1).rotate_left(41)
                ^ (depth as u64) << 32
                ^ self.layer as u64,
        );
        let mut next = if ripple {
            0.
        } else {
            cfg.distance * 0.375 * rng.next()
        };
        // Arachne evaluates its junctions before reorienting loops for
        // printing. Our closed tracks already have material on the left.
        let direction = if loop_closed && !self.classic {
            -1.
        } else {
            1.
        };
        let mut samples = Samples {
            out: Track {
                points: Vec::new(),
                widths: Vec::new(),
            },
            first_width: 0.,
            last_width: 0.,
            remaining,
            mode,
        };
        let mut arc = 0.;
        let mut cuts = Vec::new();
        let mut spans = Vec::new();
        let mut textured = false;
        for (pair, &w) in path.points.windows(2).zip(&path.widths) {
            let (a, b) = (pair[0], pair[1]);
            let d = length(a, b);
            if d < 1e-9 {
                continue;
            }
            let normal = [(a[1] - b[1]) / d, (b[0] - a[0]) / d];
            cuts.clear();
            cuts.extend([0., 1.]);
            if let Some(selection) = paint {
                selection.spans(a, b, d, w, &mut spans);
                for &(lo, hi) in &spans {
                    cuts.extend([lo, hi]);
                }
            }
            if let Some(mask) = &self.supported {
                mask.cuts(Line::new(a, b), &mut cuts);
            }
            if cuts.len() > 2 {
                cuts.sort_unstable_by(f64::total_cmp);
            }
            let mut painted = spans.iter().peekable();
            for cut in cuts.windows(2) {
                let (lo, hi) = (cut[0].max(0.), cut[1].min(1.));
                if hi - lo < 1e-10 {
                    continue;
                }
                let end = arc + d * hi;
                let mid = (lo + hi) * 0.5;
                while painted.next_if(|span| span.1 < mid).is_some() {}
                let smooth = paint.is_some() && painted.peek().is_none_or(|span| span.0 > mid);
                // Keep unpainted and unsupported intervals on the original
                // contour, including the endpoints of each interval.
                if smooth
                    || self
                        .supported
                        .as_ref()
                        .is_some_and(|mask| !mask.contains(mix(a, b, mid)))
                {
                    samples.append(mix(a, b, lo), w)?;
                    samples.append(mix(a, b, hi), w)?;
                    next += ((end - next) / cfg.distance).ceil().max(0.) * cfg.distance;
                    continue;
                }
                if !closed && arc == 0. && lo == 0. {
                    samples.append(a, w)?;
                }
                while next < end - 1e-9 {
                    let p = mix(a, b, ((next - arc) / d).clamp(lo, hi));
                    let signal = match cfg.noise {
                        Noise::Classic => 2. * rng.next() - 1.,
                        Noise::Ripple => (TAU
                            * (direction * f64::from(cfg.ripples) * (next - origin) / perimeter
                                + phase))
                            .sin(),
                        _ => cfg.coherent([p[0] - self.center[0], p[1] - self.center[1], self.z]),
                    };
                    let r = cfg.thickness * signal;
                    // Orca's width floor is specified on junction pitches.
                    // Track widths include the rounded bead correction.
                    let floor = 1.05 * self.correction;
                    let varied = (w + r + floor).max(floor + self.correction);
                    let (offset, width) = match mode {
                        Mode::Displacement => (r, w),
                        Mode::Extrusion => (0., varied),
                        Mode::Combined => ((varied - w) * 0.5, varied),
                    };
                    samples.append(
                        [
                            p[0] + direction * normal[0] * offset,
                            p[1] + direction * normal[1] * offset,
                        ],
                        width,
                    )?;
                    textured = true;
                    next += cfg.distance * if ripple { 1. } else { 0.75 + 0.5 * rng.next() };
                }
            }
            arc += d;
        }
        if !textured {
            return Ok(());
        }
        if closed {
            samples.append(samples.out.points[0], samples.first_width)?;
        } else {
            samples.append(*path.points.last().unwrap(), *path.widths.last().unwrap())?;
        }
        if !closed || samples.out.widths.len() >= 3 && samples.out.closed() {
            *path = samples.out;
        }
        Ok(())
    }
}

struct Samples {
    out: Track,
    first_width: f64,
    last_width: f64,
    remaining: usize,
    mode: Mode,
}

impl Samples {
    fn append(&mut self, point: Point2, width: f64) -> Result<(), String> {
        if let Some(&last) = self.out.points.last() {
            if length(last, point) < 1e-6 {
                return Ok(());
            }
            if self.mode == Mode::Displacement {
                self.out.points.push(point);
                self.out.widths.push(width);
            } else {
                self.out.ramp(point, self.last_width, width);
            }
            if self.out.widths.len() > self.remaining {
                return Err(crate::toolpath::LIMIT.into());
            }
        } else {
            self.first_width = width;
            self.out.points.push(point);
        }
        self.last_width = width;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Rect;
    #[test]
    fn preserve_open_ends_and_smooth_unsupported_spans_even_without_overhang_detection() {
        let p = MultiPolygon(vec![
            Rect::new((0., -1.), (3., 1.)).to_polygon(),
            Rect::new((7., -1.), (10., 1.)).to_polygon(),
        ]);
        let w = WallSettings {
            fuzzy: Fuzzy {
                scope: Scope::External,
                ..Fuzzy::default()
            },
            ..WallSettings::default()
        };
        let texture = Texture::new(w, 1, [5., 0.], 0.3, 0.2, 0.4, Some(&p)).unwrap();
        let mut path = Track::uniform(vec![[0., 0.], [10., 0.]], 0.3);
        assert!(texture.apply(&mut path, 0, 5).is_err());
        texture.apply(&mut path, 0, 100).unwrap();
        assert_eq!(path.points[0], [0., 0.]);
        assert_eq!(*path.points.last().unwrap(), [10., 0.]);
        assert!(path.widths.iter().all(|&w| w == 0.3));
        assert!(path.points.iter().any(|p| p[1].abs() > 0.1));
        assert!(path.points.windows(2).any(|p| p[0][1] == 0.
            && p[1][1] == 0.
            && (p[0][0] - 3.6).abs() < 1e-6
            && (p[1][0] - 6.4).abs() < 1e-6));
    }
}
