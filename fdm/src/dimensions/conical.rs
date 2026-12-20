//! Propagate material down from each overhang before dimensional corrections.
//! The STL and raw cross-section API remain unchanged.
use super::clean_offset;
use crate::{
    mesh::{InfillVolume, LayerRange},
    slice::{Layer, Point2},
    slicing::Slicing,
    walls::inset,
};
use geo::{
    Area, BooleanOps, BoundingRect, Contains, CoordsIter, MultiPolygon, Polygon, Validation,
    algorithm::orient::{Direction, Orient},
};
use std::rc::Rc;

// OrcaSlicer's layer merge grows contours by 0.1 microns before projection.
const MERGE: f64 = 0.0001;
const TOO_COMPLEX: &str = "Troppe coordinate per la correzione degli sbalzi.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConicalOverhang {
    pub enabled: bool,
    /// Maximum angle from vertical in degrees.
    pub angle: f64,
    /// Preserve fully roofed recesses smaller than this area in mm².
    pub hole_area: f64,
}

impl Default for ConicalOverhang {
    fn default() -> Self {
        Self {
            enabled: false,
            angle: 55.,
            hole_area: 0.,
        }
    }
}

impl ConicalOverhang {
    // None represents the whole section. An empty polygon disables it.
    // Apply the Z range first, then the masks in project order.
    pub(crate) fn selection(
        self,
        material: &MultiPolygon,
        range: Option<&LayerRange>,
        volumes: &[InfillVolume],
        masks: &[(usize, MultiPolygon)],
    ) -> Result<Option<MultiPolygon>, String> {
        const KEY: &str = "make_overhang_printable";
        let enabled = match range.and_then(|r| r.options.get(KEY)) {
            Some(value) => crate::options::parse_flag(KEY, value)?,
            None => self.enabled,
        };
        let mut active = (!enabled).then(|| MultiPolygon(vec![]));
        for (id, mask) in masks {
            let Some(value) = volumes[*id].options.get(KEY) else {
                continue;
            };
            if crate::options::parse_flag(KEY, value)? {
                if let Some(selected) = &mut active {
                    *selected = selected.union(&material.intersection(mask));
                }
            } else {
                active = Some(active.as_ref().unwrap_or(material).difference(mask));
            }
        }
        Ok(active)
    }

    pub(super) fn validate(self) -> Result<(), String> {
        if !(0.0..=90.0).contains(&self.angle) || !self.hole_area.is_finite() || self.hole_area < 0.
        {
            return Err("Angolo o area dei fori non validi per la correzione degli sbalzi.".into());
        }
        Ok(())
    }
}

pub(crate) struct Projection {
    layers: Vec<(Layer, Rc<MultiPolygon>)>,
    last: Vec<Vec<Point2>>,
    budget: usize,
    step: f64,
    hole_area: f64,
}

impl Projection {
    pub fn new(config: ConicalOverhang, height: f64) -> Option<Self> {
        (config.enabled && config.angle < 90.).then(|| Self {
            layers: Vec::new(),
            last: Vec::new(),
            budget: 2_000_000,
            // The upstream projection uses nominal height even if the
            // first or last physical layer has a different thickness.
            step: height * config.angle.to_radians().tan(),
            hole_area: config.hole_area,
        })
    }

    pub fn push(
        &mut self,
        mut layer: Layer,
        slicing: Slicing,
        cut: Option<MultiPolygon>,
    ) -> Result<(), String> {
        let shape = if let Some((_, shape)) = self.layers.last()
            && self.last == layer.contours
        {
            Rc::clone(shape)
        } else {
            let shape = match cut {
                Some(shape) => shape,
                None => slicing
                    .material(&layer.contours)
                    .map_err(|e| format!("Strato {}: {e}", self.layers.len() + 1))?,
            };
            self.budget = self
                .budget
                .checked_sub(shape.coords_count())
                .ok_or(TOO_COMPLEX)?;
            self.last = std::mem::take(&mut layer.contours);
            Rc::new(shape)
        };
        layer.contours = Vec::new();
        self.layers.push((layer, shape));
        Ok(())
    }

    pub fn finish(
        mut self,
        mut select: impl FnMut(usize, &MultiPolygon) -> Result<Option<MultiPolygon>, String>,
        mut visit: impl FnMut(Layer, usize, Option<MultiPolygon>) -> Result<(), String>,
    ) -> Result<(), String> {
        let n = self.layers.len();
        let Some((_, top)) = self.layers.last() else {
            return Ok(());
        };
        let mut selected = select(n - 1, top)?;
        for i in (1..n).rev() {
            let (bottom, top) = self.layers.split_at_mut(i);
            let lower = &mut bottom[i - 1].1;
            let upper = &top[0].1;
            let above = selected;
            selected = select(i - 1, lower)?;
            let source = above.as_ref().unwrap_or(upper);
            if source.0.is_empty()
                || selected.as_ref().unwrap_or(lower).0.is_empty()
                || Rc::ptr_eq(lower, upper)
                || **lower == **upper
            {
                continue;
            }
            if let Some(new) = project(
                lower,
                upper,
                source,
                &mut selected,
                self.step,
                self.hole_area,
            )
            .map_err(|e| format!("Strato {i}: {e}"))?
            {
                if Rc::strong_count(lower) == 1 {
                    self.budget += lower.coords_count();
                }
                if new == **upper {
                    *lower = Rc::clone(upper);
                } else {
                    self.budget = self
                        .budget
                        .checked_sub(new.coords_count())
                        .ok_or(TOO_COMPLEX)?;
                    *lower = Rc::new(new);
                }
            }
        }
        for (layer, shape) in self.layers {
            visit(layer, n, Some(Rc::unwrap_or_clone(shape)))?;
        }
        Ok(())
    }
}

fn project(
    lower: &MultiPolygon,
    upper: &MultiPolygon,
    source: &MultiPolygon,
    selected: &mut Option<MultiPolygon>,
    step: f64,
    hole_area: f64,
) -> Result<Option<MultiPolygon>, String> {
    let Some(bounds) = upper.bounding_rect() else {
        return Ok(None);
    };
    // Avoid large offsets at angles approaching 90 degrees.
    if step >= bounds.width().min(bounds.height()) * 0.5 + MERGE {
        return Ok(None);
    }
    let projection = if hole_area > 0. && lower.iter().any(|p| !p.interiors().is_empty()) {
        let mut roof = inset(upper, -MERGE);
        // Only a completely closed recess is exempt. Subtract the opening
        // before erosion so the taper also clears the edges of the recess.
        let merged = inset(lower, -MERGE);
        let mut protected = Vec::new();
        for hole in merged.iter().flat_map(|p| p.interiors()) {
            let opening = Polygon::new(hole.clone(), vec![]);
            if opening.unsigned_area() < hole_area && roof.contains(&opening) {
                protected.push(opening);
            }
        }
        if !protected.is_empty() {
            roof = roof.difference(&MultiPolygon(protected));
        }
        if step == 0. { roof } else { inset(&roof, step) }
    } else if step <= MERGE {
        upper.clone()
    } else {
        // Combine the merge and shrink distances. Two miter passes can
        // leave very short spurs at oblique corners.
        inset(upper, step - MERGE)
    };
    // Offset the entire upper section before clipping to the selected
    // regions. Insetting each modifier would open seams along shared edges.
    let mut patch = projection.intersection(source);
    if let Some(enabled) = selected {
        // Only protruding islands transfer their status to the layer below.
        // A covered island must not reactivate an unrelated disabled region.
        patch
            .0
            .retain(|p| p.difference(lower).unsigned_area() >= MERGE * MERGE);
        if patch.0.is_empty() {
            return Ok(None);
        }
        *enabled = enabled.union(&patch);
    } else if patch.0.is_empty() || patch.difference(lower).unsigned_area() < MERGE * MERGE {
        return Ok(None);
    }
    let mut result = lower.union(&patch).orient(Direction::Default);
    clean_offset(&mut result);
    if result.0.len() > 1024 || !result.is_valid() {
        return Err("Contorni non validi dopo la correzione degli sbalzi.".into());
    }
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Rect;

    fn project(
        lower: &MultiPolygon,
        upper: &MultiPolygon,
        step: f64,
        hole_area: f64,
    ) -> Result<Option<MultiPolygon>, String> {
        super::project(lower, upper, upper, &mut None, step, hole_area)
    }

    fn square(a: f64, b: f64) -> Polygon {
        Rect::new((a, a), (b, b)).to_polygon()
    }

    #[test]
    fn only_a_fully_roofed_recess_below_the_limit_is_protected() {
        let roof = MultiPolygon(vec![square(0., 8.)]);
        let frame = roof.difference(&square(2., 6.));
        let filled = project(&frame, &roof, 0.2, 15.99).unwrap().unwrap();
        assert!((filled.unsigned_area() - 64.).abs() < 1e-6);
        assert!(project(&frame, &roof, 0.2, 16.).unwrap().is_none());
        let partial = roof.difference(&square(3., 5.));
        let narrowed = project(&frame, &partial, 0.2, 17.).unwrap().unwrap();
        assert_eq!(narrowed.0[0].interiors().len(), 1);
        assert!((narrowed.unsigned_area() - (64. - (2.4 - 2. * MERGE).powi(2))).abs() < 1e-5);
    }

    #[test]
    fn identical_sections_are_shared_and_the_budget_bounds_distinct_geometry() {
        let mut pass = Projection::new(
            ConicalOverhang {
                enabled: true,
                ..Default::default()
            },
            0.2,
        )
        .unwrap();
        pass.budget = 5;
        let layer = |w| Layer {
            z: 0.1,
            top: 0.2,
            thickness: 0.2,
            contours: vec![vec![[0., 0.], [w, 0.], [w, 8.], [0., 8.], [0., 0.]]],
        };
        for _ in 0..10 {
            pass.push(layer(8.), Slicing::default(), None).unwrap();
        }
        assert_eq!(pass.budget, 0);
        assert_eq!(
            pass.push(layer(9.), Slicing::default(), None).unwrap_err(),
            TOO_COMPLEX
        );
    }

    #[test]
    fn projection_keeps_unrelated_islands_and_never_extends_beyond_the_upper_footprint() {
        let lower = MultiPolygon(vec![square(0., 2.), square(10., 12.)]);
        let upper = MultiPolygon(vec![square(0., 6.), square(20., 24.)]);
        let added = project(&lower, &upper, 0., 0.).unwrap().unwrap();
        assert_eq!(added.0.len(), 3);
        assert!(added.difference(&lower.union(&upper)).0.is_empty());
        assert!((added.unsigned_area() - 56.).abs() < 1e-6);
    }
}
