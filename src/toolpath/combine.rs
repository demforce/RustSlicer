//! Group model layers by the available extrusion height. The group is
//! fixed before testing for a common printable area. A shell in a group
//! cannot shift the next group's phase.
use super::{Band, Infill, Move, Paths, Pattern, Process, Region, Role, Surface, walls};
use crate::{job::bead_pitch, slice::Planes};
use geo::{Area, BooleanOps, MultiPolygon};
use std::{borrow::Cow, cell::OnceCell, collections::VecDeque};

pub(crate) struct Groups {
    starts: Vec<usize>,
    above: usize,
    below: usize,
}

impl Groups {
    pub fn new(planes: &Planes, limit: f64, raised: bool, above: usize, below: usize) -> Self {
        let mut starts = Vec::new();
        if limit > 0. {
            let start = usize::from(!raised);
            let mut first = start;
            let mut bottom = if raised { 0. } else { planes.top(0) };
            for i in start..=planes.len() {
                if i == planes.len() || planes.top(i) - bottom >= limit + 1e-4 {
                    if i > first + 1 {
                        if starts.is_empty() {
                            starts.resize(planes.len(), 0);
                        }
                        starts[first] = i - first;
                    }
                    first = i;
                    if i > 0 {
                        bottom = planes.top(i - 1);
                    }
                }
            }
        }
        Self {
            starts,
            above,
            below,
        }
    }
    pub fn enabled(&self) -> bool {
        !self.starts.is_empty()
    }
    pub fn lookahead(&self, index: usize) -> usize {
        self.above
            + self
                .starts
                .get(index)
                .copied()
                .unwrap_or(0)
                .saturating_sub(1)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Depth {
    pub count: usize,
    pub height: f64,
}
impl Depth {
    pub fn single(layer: &Band) -> Self {
        Self {
            count: 1,
            height: layer.thickness,
        }
    }
    pub fn mark(self, moves: &mut [Move], thickness: f64) {
        if self.count > 1 {
            for m in moves.iter_mut().filter(|m| m.extrude) {
                m.extra_height = (self.height - thickness) as f32;
            }
        }
    }
}

#[derive(Default)]
pub(crate) enum Stage {
    #[default]
    Off,
    Collect(Region),
    Lightning(Region),
    Print {
        role: Role,
        common: Region,
        clearance: OnceCell<Region>,
        margin: f64,
        last: usize,
        depth: Depth,
    },
}

impl Stage {
    pub fn collecting(&self) -> bool {
        matches!(self, Self::Collect(_) | Self::Lightning(_))
    }
    // Return a normal pass and optionally a deeper pass. Keep the two
    // disjoint even if clipping changed the order of polygon vertices.
    pub fn split<'a>(
        &self,
        band: &Band,
        target: Role,
        region: &'a Region,
    ) -> impl Iterator<Item = (Cow<'a, Region>, Depth)> + use<'a> {
        let normal = Depth::single(band);
        let mut passes = [Some((Cow::Borrowed(region), normal)), None];
        if let Self::Print {
            role,
            common,
            clearance,
            margin,
            last,
            depth,
        } = self
            && *role == target
        {
            if common == region {
                passes[0] = (band.index == *last).then_some((Cow::Borrowed(region), *depth));
            } else {
                // Constant sections never need a clearance offset.
                let boundary = clearance.get_or_init(|| walls::inset(common, -*margin));
                let rest = region.difference(boundary);
                passes[0] = (!rest.0.is_empty()).then_some((Cow::Owned(rest), normal));
                if band.index == *last {
                    passes[1] = Some((Cow::Owned(region.intersection(common)), *depth));
                }
            }
        }
        passes.into_iter().flatten()
    }
}

impl Surface {
    pub(crate) fn combination_limit(self, p: Process, nozzle: f64, line_width: f64) -> f64 {
        if !self.combine || p.density == 0 {
            return 0.;
        }
        let limit = self.combine_height.resolve(nozzle);
        // A solid pass adjusts its row pitch to fill the area. Keep
        // that pitch printable even with a custom narrow solid line.
        let max = if p.density == 100 {
            nozzle.min(self.internal_width.unwrap_or(line_width))
        } else if p.pattern == Infill::LockedZag {
            nozzle
                .min(self.zag.skin.line_width(nozzle))
                .min(self.zag.skeleton.line_width(nozzle))
        } else {
            nozzle
        };
        if limit > 0. { limit.min(max) } else { max }
    }
}

impl Paths {
    // Look ahead at just one group. Reuse the live partitioner so that
    // faces, bridge claims, anchor rings and ledges remain protected.
    pub fn prepare_group(
        &mut self,
        window: &VecDeque<Band>,
        groups: &Groups,
        index: usize,
        p: Process,
        lower: &[Move],
    ) -> Result<(), String> {
        if matches!(self.combination, Stage::Print {last,..} if last < index) {
            self.combination = Stage::Off;
        }
        let count = groups.starts[index];
        if count == 0 {
            return Ok(());
        }
        let first = index - window[0].index;
        let last = first + count - 1;
        let n = groups.starts.len();
        let mut common = None;
        let width = self.nominal;
        let saved = (
            self.last,
            self.remaining,
            self.clearance.clone(),
            self.sparse_below.clone(),
            self.second.clone(),
        );
        debug_assert!(self.moves.is_empty());
        for j in first..=last {
            let layer = &window[j];
            let options = layer.section.options;
            let ledge = if options.only_one_wall_top && p.top > 0 && layer.index + 1 < n {
                layer.ledge(
                    j.checked_sub(1).map(|k| &window[k]),
                    &window[j + 1],
                    width,
                    self.surface,
                )?
            } else {
                None
            };
            self.combination = Stage::Collect(MultiPolygon(vec![]));
            let start = j.saturating_sub(groups.below);
            let end = (j + groups.above + 1).min(window.len());
            self.model(
                ledge.as_ref().unwrap_or(layer),
                window.range(start..end),
                n,
                p,
                if j == first { lower } else { &[] },
            )?;
            self.moves.clear();
            self.nominal = width;
            let Stage::Collect(mask) = std::mem::take(&mut self.combination) else {
                unreachable!()
            };
            let area = match common {
                Some(previous) if previous != mask => mask.intersection(&previous),
                _ => mask,
            };
            if area.0.is_empty() {
                common = None;
                break;
            }
            common = Some(area);
        }
        (
            self.last,
            self.remaining,
            self.clearance,
            self.sparse_below,
            self.second,
        ) = saved;
        let Some(mut common) = common else {
            return Ok(());
        };
        let solid_width = self.surface.internal_width.unwrap_or(width);
        let threshold = bead_pitch(solid_width, window[first].thickness).powi(2);
        common.0.retain(|poly| poly.unsigned_area() > threshold);
        if common.0.is_empty() {
            return Ok(());
        }
        let (role, wide_margin) = if p.density == 100 {
            (
                Role::Solid,
                matches!(
                    self.surface.internal,
                    Pattern::Rectilinear | Pattern::Monotonic
                ),
            )
        } else {
            (
                Role::Sparse,
                matches!(p.pattern, Infill::Rectilinear | Infill::Grid),
            )
        };
        let wall = window[last].section.options.inner_width.unwrap_or(width);
        let margin = 0.5 * wall + solid_width * if wide_margin { 1.5 } else { 0.5 };
        let height = window[last].top - window[first].top + window[first].thickness;
        if role == Role::Sparse
            && bead_pitch(self.surface.sparse_width.unwrap_or(width), height) <= 0.
        {
            return Err("Larghezza insufficiente per l’altezza combinata del riempimento.".into());
        }
        self.combination = Stage::Print {
            role,
            clearance: OnceCell::new(),
            margin,
            common,
            last: window[last].index,
            depth: Depth { count, height },
        };
        Ok(())
    }
}
