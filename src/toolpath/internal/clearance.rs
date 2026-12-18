//! A round internal bridge may extend through several thin layers. Keep
//! only the sparse and occupied regions in reach of the next bridge.
use super::{Band, Region, Surface};
use crate::slice::Planes;
use geo::BooleanOps;
use std::{borrow::Cow, collections::VecDeque, rc::Rc};

#[derive(Clone, Default)]
pub(crate) struct Clearance {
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
