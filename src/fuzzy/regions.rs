//! Clip the designed centerline once. Keep the two sides of a region
//! boundary joined at the original point even when the noise modes differ.
use super::{Fuzzy, Mask, Scope, Texture, Track, length, mix};
use geo::{Line, MultiPolygon};

impl Texture {
    pub fn set_regions(&mut self, regions: Vec<(Fuzzy, MultiPolygon)>) {
        let mut iter = regions.into_iter();
        if let Some((base, _)) = iter.next() {
            self.cfg = base;
            self.regions = iter
                .filter(|(cfg, _)| *cfg != base)
                .map(|(cfg, area)| (cfg, Mask::new(&area)))
                .collect();
        }
    }

    pub(super) fn configs(&self) -> impl Iterator<Item = Fuzzy> + '_ {
        std::iter::once(self.cfg)
            .chain(self.regions.iter().map(|r| r.0))
            .filter(|cfg| cfg.enabled() && (self.layer > 0 || cfg.first_layer))
    }

    pub fn has_hole_texture(&self) -> bool {
        self.configs().any(|cfg| cfg.scope == Scope::Hole)
    }

    // Scope and first-layer flags select a loop. Once selected they are
    // irrelevant to the waveform and must not interrupt the sampling grid.
    fn effect(&self, mut cfg: Fuzzy, depth: usize, hole: bool) -> Option<Fuzzy> {
        if !cfg.enabled() || self.layer == 0 && !cfg.first_layer {
            return None;
        }
        let selected = match cfg.scope {
            Scope::Off | Scope::Painted => false,
            Scope::External => depth == 0 && !hole,
            Scope::Hole => depth == 0 && hole,
            Scope::All => depth == 0,
            Scope::AllWalls => true,
        };
        cfg.scope = if selected {
            Scope::AllWalls
        } else if depth == 0 && self.paint.is_some() {
            Scope::Painted
        } else {
            return None;
        };
        cfg.first_layer = false;
        Some(cfg)
    }

    pub fn apply(&self, path: &mut Track, depth: usize, remaining: usize) -> Result<(), String> {
        let closed = path.closed();
        let hole = path.is_hole();
        let base = self.effect(self.cfg, depth, hole);
        let masks: Vec<_> = self
            .regions
            .iter()
            .filter_map(|(cfg, mask)| {
                let effect = self.effect(*cfg, depth, hole);
                (effect != base).then_some((effect, mask))
            })
            .collect();
        if masks.is_empty() {
            if let Some(cfg) = base {
                self.sample(path, cfg, depth, remaining, closed)?;
            }
            return Ok(());
        }
        let mut runs = Vec::<(Option<Fuzzy>, Track)>::new();
        let mut cuts = Vec::new();
        let mut segments = 0;
        for (pair, &width) in path.points.windows(2).zip(&path.widths) {
            let (a, b) = (pair[0], pair[1]);
            if length(a, b) < 1e-9 {
                continue;
            }
            cuts.clear();
            cuts.extend([0., 1.]);
            for (_, mask) in &masks {
                mask.cuts(Line::new(a, b), &mut cuts);
            }
            cuts.sort_unstable_by(f64::total_cmp);
            let mut first = true;
            for ends in cuts.windows(2) {
                let (lo, hi) = (ends[0].max(0.), ends[1].min(1.));
                if hi - lo < 1e-10 {
                    continue;
                }
                let mid = mix(a, b, (lo + hi) * 0.5);
                let effect = masks
                    .iter()
                    .rev()
                    .find(|(_, m)| m.covers(mid))
                    .map_or(base, |r| r.0);
                if runs.last().is_none_or(|r| r.0 != effect) {
                    let start = if first { a } else { mix(a, b, lo) };
                    runs.push((
                        effect,
                        Track {
                            points: vec![start],
                            widths: vec![],
                        },
                    ));
                } else if !first {
                    // Same material on both sides of this intersection.
                    let run = &mut runs.last_mut().unwrap().1;
                    *run.points.last_mut().unwrap() = if hi == 1. { b } else { mix(a, b, hi) };
                    continue;
                }
                let run = &mut runs.last_mut().unwrap().1;
                run.points.push(if hi == 1. { b } else { mix(a, b, hi) });
                run.widths.push(width);
                segments += 1;
                if segments > remaining {
                    return Err(crate::toolpath::LIMIT.into());
                }
                first = false;
            }
        }
        if runs.len() <= 1 {
            if let Some((Some(cfg), _)) = runs.first() {
                self.sample(path, *cfg, depth, remaining, closed)?;
            }
            return Ok(());
        }
        // A selected interval can wrap across the arbitrary start vertex.
        if closed && runs[0].0 == runs.last().unwrap().0 {
            let (_, mut tail) = runs.pop().unwrap();
            append(&mut tail, &runs[0].1);
            runs[0].1 = tail;
        }
        let mut out = Track {
            points: vec![runs[0].1.points[0]],
            widths: Vec::new(),
        };
        for (effect, mut run) in runs {
            let budget = remaining - out.widths.len();
            if let Some(cfg) = effect {
                self.sample(&mut run, cfg, depth, budget, closed)?;
            }
            if run.widths.len() > budget {
                return Err(crate::toolpath::LIMIT.into());
            }
            append(&mut out, &run);
        }
        *path = out;
        Ok(())
    }
}

fn append(out: &mut Track, run: &Track) {
    out.points.extend_from_slice(&run.points[1..]);
    out.widths.extend_from_slice(&run.widths);
}
