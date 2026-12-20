//! Group model layers by the available extrusion height. The group is
//! fixed before testing for a common printable area. A shell in a group
//! cannot shift the next group's phase.
use super::{Band, Infill, Move, Paths, Pattern, Process, Region, Role, Surface, walls};
use crate::{job::bead_pitch, slice::Planes};
use geo::{Area, BooleanOps};
use std::{borrow::Cow, cell::OnceCell, collections::VecDeque};

// Each effective cap is the minimum of a nozzle, an optional configured
// height and (for fitted strokes) one or more line widths. Enumerating
// these values avoids a Cartesian product of overlapping volume settings.
pub(crate) fn local_limits(
    mesh: &crate::mesh::Mesh,
    profiles: impl Iterator<Item = Surface>,
    nozzle: f64,
    width: f64,
) -> Result<Vec<f64>, String> {
    let mut limits = vec![nozzle];
    let mut include = |s: Surface| {
        for cap in [
            s.combine_height.resolve(nozzle),
            s.internal_width.unwrap_or(width),
            s.zag.skin.line_width(nozzle),
            s.zag.skeleton.line_width(nozzle),
        ] {
            if cap > 0. && cap < nozzle {
                limits.push(cap);
            }
        }
    };
    for s in profiles {
        include(s);
    }
    for volume in mesh.infill_volumes() {
        let mut s = Surface::default();
        for key in [
            "infill_combination_max_layer_height",
            "internal_solid_infill_line_width",
            "skin_infill_line_width",
            "skeleton_infill_line_width",
        ] {
            if let Some(value) = volume.options.get(key) {
                crate::options::set_infill(&mut Process::default(), &mut s, nozzle, key, value)?;
            }
        }
        include(s);
    }
    limits.sort_unstable_by(f64::total_cmp);
    limits.dedup();
    Ok(limits)
}

pub(crate) struct Groups {
    starts: Vec<Vec<(f64, usize)>>,
    above: usize,
    below: usize,
    local: bool,
}

impl Groups {
    pub fn new(
        planes: &Planes,
        caps: &[f64],
        limits: Option<impl Fn(usize) -> (usize, f64)>,
        raised: bool,
        above: usize,
        below: usize,
    ) -> Result<Self, String> {
        let mut starts = Vec::new();
        let local = !caps.is_empty();
        if let Some(limits) = limits {
            let start = usize::from(!raised);
            let mut seen = std::collections::BTreeSet::new();
            let global = (start..planes.len())
                .filter(|_| !local)
                .map(|i| limits(i).1);
            for limit in caps.iter().copied().chain(global) {
                if limit <= 0. || !seen.insert(limit.to_bits()) {
                    continue;
                }
                if local && seen.len().saturating_mul(planes.len()) > 8_000_000 {
                    return Err(
                        "Troppi limiti di altezza del riempimento per il numero di strati.".into(),
                    );
                }
                let mut first = start;
                let mut bottom = if raised { 0. } else { planes.top(0) };
                for i in start..=planes.len() {
                    if i < planes.len() && planes.top(i) - bottom < limit + 1e-4 {
                        continue;
                    }
                    if i > first + 1
                        && (local || limits(first).1 == limit)
                        && (first + 1..i).all(|j| limits(j).0 == limits(first).0)
                    {
                        if starts.is_empty() {
                            starts.resize_with(planes.len(), Vec::new);
                        }
                        starts[first].push((limit, i - first));
                    }
                    first = i;
                    if i > 0 {
                        bottom = planes.top(i - 1);
                    }
                }
            }
        }

        Ok(Self {
            starts,
            above,
            below,
            local,
        })
    }
    pub fn enabled(&self) -> bool {
        !self.starts.is_empty()
    }
    pub fn lookahead(&self, index: usize) -> usize {
        self.above
            + self
                .starts
                .get(index)
                .and_then(|runs| runs.iter().map(|(_, n)| n - 1).max())
                .unwrap_or(0)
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
    Collect {
        sparse: Region,
        solid: Region,
    },
    Lightning(Region),
    Print(Vec<Pass>),
}

pub(crate) struct Pass {
    role: Role,
    common: Region,
    // Limit clearance to the owning region. A neighboring modifier can
    // print a single layer right up to a combined pass on the same Z.
    sections: Vec<Option<Region>>,
    clearance: OnceCell<Region>,
    margin: f64,
    last: usize,
    depth: Depth,
}

impl Stage {
    pub fn collecting(&self) -> bool {
        matches!(self, Self::Collect { .. } | Self::Lightning(_))
    }

    pub fn split<'a>(
        &self,
        band: &Band,
        target: Role,
        region: &'a Region,
    ) -> impl Iterator<Item = (Cow<'a, Region>, Depth)> + use<'a> {
        let mut rest = Some(Cow::Borrowed(region));
        let mut deep: Vec<(Cow<Region>, Depth)> = Vec::new();
        if let Self::Print(passes) = self {
            for pass in passes.iter().filter(|pass| pass.role == target) {
                if pass.common == *region {
                    rest = None;
                    if band.index == pass.last {
                        deep.push((Cow::Borrowed(region), pass.depth));
                    }
                    break;
                }
                let index = pass.depth.count - 1 - (pass.last - band.index);
                let boundary = || {
                    pass.clearance
                        .get_or_init(|| walls::inset(&pass.common, -pass.margin))
                };
                let remove = match &pass.sections[index] {
                    Some(section) if section == &pass.common => Cow::Borrowed(section),
                    Some(section) => Cow::Owned(section.intersection(boundary())),
                    None => Cow::Borrowed(boundary()),
                };
                if let Some(area) = rest.take() {
                    let mut left = area.difference(remove.as_ref());
                    // The clipped outline may quantize differently from the
                    // original solid. Remove numerical slivers before overlap.
                    super::discard_roundoff(&mut left);
                    if !left.0.is_empty() {
                        rest = Some(Cow::Owned(left));
                    }
                }
                if band.index == pass.last {
                    let area = region.intersection(&pass.common);
                    if let Some((other, _)) =
                        deep.iter_mut().find(|(_, d)| d.count == pass.depth.count)
                    {
                        *other = Cow::Owned(other.union(&area));
                    } else if !area.0.is_empty() {
                        deep.push((Cow::Owned(area), pass.depth));
                    }
                }
            }
        }
        rest.map(|area| (area, Depth::single(band)))
            .into_iter()
            .chain(deep)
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

// The next layer may expose a different subset of the same region.
// Intersect only like profiles, never a solid shell with sparse infill.
struct Candidate {
    role: Role,
    process: Process,
    rate: Option<super::local_fill::Rate>,
    surface: Surface,
    count: usize,
    common: Region,
    sections: Vec<Option<Region>>,
}

impl Candidate {
    fn finish(
        mut self,
        layers: &VecDeque<Band>,
        first: usize,
        width: f64,
    ) -> Result<Option<Pass>, String> {
        let last = first + self.count - 1;
        let solid_width = self.surface.internal_width.unwrap_or(width);
        let threshold = bead_pitch(solid_width, layers[first].thickness).powi(2);
        self.common
            .0
            .retain(|poly| poly.unsigned_area() > threshold);
        if self.common.0.is_empty() {
            return Ok(None);
        }
        let wide_margin = if self.role == Role::Solid {
            matches!(
                self.surface.internal,
                Pattern::Rectilinear | Pattern::Monotonic
            )
        } else {
            matches!(
                self.process.pattern,
                Infill::Rectilinear
                    | Infill::Grid
                    | Infill::LateralLattice
                    | Infill::Line
                    | Infill::Honeycomb
                    | Infill::LateralHoneycomb
            )
        };
        let wall = layers[last].section.options.inner_width.unwrap_or(width);
        let margin = 0.5 * wall + solid_width * if wide_margin { 1.5 } else { 0.5 };
        let height = layers[last].top - layers[first].top + layers[first].thickness;
        if self.role == Role::Sparse
            && bead_pitch(self.surface.sparse_width.unwrap_or(width), height) <= 0.
        {
            return Err("Larghezza insufficiente per l’altezza combinata del riempimento.".into());
        }
        Ok(Some(Pass {
            role: self.role,
            clearance: OnceCell::new(),
            margin,
            common: self.common,
            sections: self.sections,
            last: layers[last].index,
            depth: Depth {
                count: self.count,
                height,
            },
        }))
    }
}

impl Paths {
    // Look ahead at just one group. Reuse the live partitioner so that
    // faces, bridge claims, anchor rings and ledges remain protected.
    pub fn prepare_group(
        &mut self,
        window: &VecDeque<Band>,
        groups: &Groups,
        surface_at: impl Fn(usize) -> Surface,
        index: usize,
        p: Process,
        lower: &[Move],
    ) -> Result<(), String> {
        let mut active = match std::mem::take(&mut self.combination) {
            Stage::Print(mut passes) => {
                passes.retain(|p| p.last >= index);
                passes
            }
            _ => Vec::new(),
        };
        let runs = &groups.starts[index];
        let count = runs.iter().map(|&(_, count)| count).max().unwrap_or(0);
        if count == 0 {
            if !active.is_empty() {
                self.combination = Stage::Print(active);
            }
            return Ok(());
        }
        let first = index - window[0].index;
        let last = first + count - 1;
        let n = groups.starts.len();
        let mut candidates = Vec::<Candidate>::new();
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

            self.combination = Stage::Collect {
                sparse: Region::empty(),
                solid: Region::empty(),
            };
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

            let Stage::Collect { sparse, solid } = std::mem::take(&mut self.combination) else {
                unreachable!()
            };
            let offset = j - first;
            for (role, area) in [(Role::Sparse, sparse), (Role::Solid, solid)] {
                if area.0.is_empty() {
                    continue;
                }
                let nozzle = options.nozzle;
                let mut visit = |process: Process, surface: Surface, rate, area: Region| {
                    if (process.density == 100) != (role == Role::Solid) {
                        return;
                    }
                    let limit = surface.combination_limit(process, nozzle, width);
                    let Some(&(_, count)) =
                        runs.iter().find(|&&(cap, n)| cap == limit && offset < n)
                    else {
                        return;
                    };
                    if offset == 0 {
                        candidates.push(Candidate {
                            role,
                            process,
                            rate,
                            surface,
                            count,
                            sections: vec![groups.local.then(|| area.clone())],
                            common: area,
                        });
                    } else if let Some(part) = candidates.iter_mut().find(|c| {
                        c.role == role
                            && c.rate == rate
                            && c.process == process
                            && c.surface == surface
                            && c.sections.len() == offset
                    }) {
                        if part.common != area {
                            part.common = part.common.intersection(&area);
                        }
                        part.sections.push(groups.local.then_some(area));
                    }
                };
                if groups.local
                    && let Some(parts) = self.local_fill.combination_parts(
                        layer,
                        &area,
                        p,
                        surface_at(layer.index),
                        role,
                    )?
                {
                    for part in parts {
                        visit(part.process, part.surface, Some(part.rate), part.area);
                    }
                } else {
                    visit(p, self.surface, None, area);
                }
            }
            candidates.retain(|c| {
                !c.common.0.is_empty() && c.sections.len() == (offset + 1).min(c.count)
            });
            if candidates.iter().all(|c| c.count <= offset + 1) {
                break;
            }
        }
        (
            self.last,
            self.remaining,
            self.clearance,
            self.sparse_below,
            self.second,
        ) = saved;
        for candidate in candidates {
            if let Some(pass) = candidate.finish(window, first, width)? {
                active.push(pass);
            }
        }
        if !active.is_empty() {
            self.combination = Stage::Print(active);
        }
        Ok(())
    }
}
