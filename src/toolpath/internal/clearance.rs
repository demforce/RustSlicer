//! A round internal bridge may extend through several thin layers. Keep
//! only the sparse and occupied regions in reach of the next bridge.
use super::{Band, Process, Region, Surface};
use crate::slice::Planes;
use geo::BooleanOps;
use std::{borrow::Cow, collections::VecDeque, rc::Rc};

#[derive(Clone, Default)]
pub(crate) struct Clearance {
    pub(crate) shared: Option<Region>,
    // The full upper outline still defines the shell. Only its actual
    // post-perimeter interiors can receive an internal bridge.
    pub(crate) painted_roof: Vec<Rc<super::Section>>,
    // Footprint of the bridge ends on the physical perimeter below.
    pub(crate) painted_landing: Option<Region>,
    // The island and both ends must follow the same set of anchors.
    pub(crate) painted_angle: Option<f64>,
    depth: f64,
    layers: VecDeque<(f64, Rc<Masks>)>,
}

struct Masks {
    sparse: Region,
    solid: Region,
    bridge: Region,
}

const EPSILON: f64 = 1e-4;

impl Clearance {
    pub fn new(planes: &Planes, mut surface: Surface, nozzle: f64, density: u8) -> Self {
        // The reference checks clearance with the round flow even when
        // the exported bridge itself will use a flat cross section.
        surface.bridge.thick = true;
        let depth = 0.9 * surface.bridge_bead(true, nozzle, nozzle, 0.).width;
        let mut result = Self::default();
        if density < 100
            && (2..planes.len()).any(|i| planes.top(i) - planes.top(i - 2) <= depth + EPSILON)
        {
            result.depth = depth;
        }
        result
    }

    pub fn active(&self) -> bool {
        self.depth > 0.
    }

    // A material boundary may split a sparse layer into islands too
    // small for sparse infill. Reserve a landing on the lower layer
    // using the upper material's own post-perimeter area.
    pub(in crate::toolpath) fn small_roof(
        &self,
        next: &Band,
        count: usize,
        p: Process,
        surface: Surface,
    ) -> Option<Region> {
        let last = next.index + 1 == count;
        if surface.min_sparse_area <= 0.
            || p.density == 0
            || p.density == 100
            || next.index < p.bottom
            || (p.top > 0 && last)
        {
            return None;
        }
        let mut small = Region::empty();
        for section in &self.painted_roof {
            let selected = section.small_fill(&section.fill, surface, last);
            if !selected.0.is_empty() {
                small.0.extend(section.fill.intersection(&selected).0);
            }
        }
        (!small.0.is_empty()).then_some(small)
    }

    pub fn record(
        &mut self,
        layer: &Band,
        sparse: Option<&Region>,
        solid: Option<&Region>,
        bridge: Option<Region>,
    ) {
        if !self.active() {
            return;
        }
        while self
            .layers
            .front()
            .is_some_and(|(z, _)| layer.top - z > self.depth + EPSILON)
        {
            self.layers.pop_front();
        }
        let same = |mask: &Region, input: Option<&Region>| {
            input.map_or(mask.0.is_empty(), |input| input == mask)
        };
        let masks = if let Some((_, last)) = self.layers.back()
            && same(&last.sparse, sparse)
            && same(&last.solid, solid)
            && same(&last.bridge, bridge.as_ref())
        {
            Rc::clone(last)
        } else {
            Rc::new(Masks {
                sparse: sparse.cloned().unwrap_or_else(Region::empty),
                solid: solid.cloned().unwrap_or_else(Region::empty),
                bridge: bridge.unwrap_or_else(Region::empty),
            })
        };
        self.layers.push_back((layer.top, masks));
    }

    pub(super) fn available<'a>(&self, next: &Band, lower: &'a Region) -> Cow<'a, Region> {
        let mut open = Cow::Borrowed(lower);
        // PrintObject::bridge_over_infill uses 90% of bridge height for
        // previous bridges and 90% of that depth for ordinary solids.
        let layers = self
            .layers
            .iter()
            .rev()
            .take_while(|(z, _)| next.top - z <= self.depth + EPSILON);
        let in_reach = |z: f64| next.top - z <= 0.9 * self.depth + EPSILON;
        for (z, masks) in layers.clone().skip(1) {
            if in_reach(*z) && !masks.sparse.0.is_empty() && *open != masks.sparse {
                open = Cow::Owned(open.union(&masks.sparse));
            }
        }
        for (z, masks) in layers {
            let exclude = if in_reach(*z) {
                &masks.solid
            } else {
                &masks.bridge
            };
            if !exclude.0.is_empty() {
                open = Cow::Owned(open.difference(exclude));
                if open.0.is_empty() {
                    break;
                }
            }
        }
        open
    }
}
