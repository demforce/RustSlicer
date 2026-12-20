//! SLA pads are evaluated directly as sections. The envelope comes from
//! the bottom of the model, before printer-specific XY corrections.
use super::{Input, Mesh, Planes, Slicing, SlicingMode, Volume, visit_layers};
use crate::walls::inset;
use geo::{
    BooleanOps, BoundingRect, Buffer, Coord, CoordsIter, LineString, MultiPolygon, Polygon,
    algorithm::{
        bool_ops::unary_union,
        buffer::{BufferStyle, LineJoin},
        orient::{Direction, Orient},
    },
};
use serde_json::{Value, json};

const LIMIT: &str = "Base SLA troppo complessa.";
const EPS: f64 = 1e-6;

pub(super) struct Config {
    enabled: bool,
    around: bool,
    everywhere: bool,
    thickness: f64,
    wall: f64,
    run: f64,
    brim: f64,
    merge: f64,
    gap: f64,
    stride: f64,
    width: f64,
    penetration: f64,
}
impl Config {
    pub fn read(p: &Input<'_>) -> Result<Self, String> {
        let slope = p.number("pad_wall_slope", 90., 45., 90.)?;
        let c = Self {
            enabled: p.flag("pad_enable", true)?,
            around: p.flag("pad_around_object", false)?,
            everywhere: p.flag("pad_around_object_everywhere", false)?,
            thickness: p.number("pad_wall_thickness", 2., 0., 30.)?,
            wall: p.number("pad_wall_height", 0., 0., 30.)?,
            run: if slope == 90. {
                0.
            } else {
                1. / slope.to_radians().tan()
            },
            brim: p.number("pad_brim_size", 1.6, 0., 30.)?,
            merge: p.number("pad_max_merge_distance", 50., 0., 1e6)?,
            gap: p.number("pad_object_gap", 1., 0., 10.)?,
            stride: p.number("pad_object_connector_stride", 10., 0., 1e6)?,
            width: p.number("pad_object_connector_width", 0.5, 0., 1000.)?,
            penetration: p.number("pad_object_connector_penetration", 0.3, 0., 1000.)?,
        };
        if c.enabled && (c.brim < 0.1 || c.brim + EPS < c.thickness * c.run) {
            return Err(
                "pad_brim_size insufficiente per lo spessore e la pendenza della base SLA.".into(),
            );
        }
        if c.enabled && c.thickness < EPS {
            return Err("La base SLA richiede uno spessore positivo.".into());
        }
        Ok(c)
    }
    pub fn lift(&self) -> f64 {
        if self.enabled && !self.around {
            self.thickness
        } else {
            0.
        }
    }
    pub fn embedded_gap(&self) -> Option<f64> {
        (self.enabled && self.around).then_some(self.gap)
    }
    fn height(&self) -> f64 {
        self.thickness + self.wall
    }
    fn connectors(&self, clearance: &MultiPolygon) -> Result<Vec<Polygon>, String> {
        let mut tabs = Vec::new();
        if self.stride <= 1e-4 || self.width <= 1e-4 || self.gap <= 1e-4 {
            return Ok(tabs);
        }
        for ring in clearance
            .iter()
            .flat_map(|p| std::iter::once(p.exterior()).chain(p.interiors()))
        {
            let mut next = 0.;
            for edge in ring.lines() {
                let d = edge.end - edge.start;
                let len = d.x.hypot(d.y);
                if len <= EPS {
                    continue;
                }
                let dir = d / len;
                let normal = Coord {
                    x: -dir.y,
                    y: dir.x,
                } * (self.penetration + self.gap);
                // Keep the cadence along the whole perimeter, skipping joints.
                if next < self.width {
                    next += ((self.width - next) / self.width).ceil() * self.width;
                }
                while next < len - self.width {
                    if tabs.len() >= 20000 {
                        return Err(LIMIT.into());
                    }
                    let a = edge.start + dir * next;
                    let b = a + dir * self.width;
                    // Overlap the outer edge slightly to keep a continuous joint
                    // after integer rounding on oblique contours.
                    let base = normal * (0.00001 / (self.gap + self.penetration));
                    tabs.push(Polygon::new(
                        LineString(vec![a - base, b - base, b + normal, a + normal, a - base]),
                        vec![],
                    ));
                    next += self.stride;
                }
                next -= len;
            }
        }
        Ok(tabs)
    }
}

// Use only the outer loops for the concave hull. Through-holes reappear
// when the model clearance is subtracted in the embedded configuration.
fn shells(region: &MultiPolygon) -> MultiPolygon {
    let polygons: Vec<_> = region
        .iter()
        .map(|p| Polygon::new(p.exterior().clone(), vec![]))
        .collect();
    unary_union(&polygons)
}

fn connect(region: MultiPolygon, max_distance: f64) -> Result<MultiPolygon, String> {
    if region.0.len() < 2 {
        return Ok(region);
    }
    if region.0.len() > 1024 {
        return Err(LIMIT.into());
    }
    let mut parts = region.0;
    let centers: Vec<_> = parts
        .iter()
        .map(|p| p.bounding_rect().unwrap().center())
        .collect();
    let center = LineString(centers.clone())
        .bounding_rect()
        .unwrap()
        .center();
    for (i, &c) in centers.iter().enumerate() {
        if !centers
            .iter()
            .enumerate()
            .any(|(j, q)| i != j && (q.x - c.x).hypot(q.y - c.y) < max_distance)
        {
            break;
        }
        let d = c - center;
        let len = d.x.hypot(d.y);
        if len < EPS {
            continue;
        }
        let side = Coord { x: d.y, y: -d.x } / len;
        parts.push(Polygon::new(
            LineString(vec![center, c + side, c - side, center]),
            vec![],
        ));
    }
    Ok(unary_union(&parts))
}

fn rounded(region: &MultiPolygon, d: f64) -> MultiPolygon {
    let step = 2. * (1. - 0.01 / d.abs()).clamp(0., 1.).acos();
    region.buffer_with_style(BufferStyle::new(d).line_join(LineJoin::Round(step)))
}

fn footprint(
    model: &Mesh,
    offset: [f64; 2],
    step: f64,
    height: f64,
) -> Result<MultiPolygon, String> {
    let grid = Planes::footprint(model, step, height)?;
    let slicing = Slicing {
        mode: SlicingMode::Regular,
        closing_radius: Some(0.),
        resolution: 0.1,
    };
    let mut pieces = vec![];
    let mut budget = 1_000_000usize;
    visit_layers(model, offset, &grid, slicing, |layer, _, cut| {
        if !layer.contours.is_empty() {
            let section = match cut {
                Some(m) => m,
                None => slicing.material(&layer.contours)?,
            };
            budget = budget.checked_sub(section.coords_count()).ok_or(LIMIT)?;
            pieces.extend(section.0);
        }
        Ok(())
    })?;
    if pieces.is_empty() {
        return Err("Impronta della base SLA vuota.".into());
    }
    Ok(unary_union(&pieces).orient(Direction::Default))
}

pub(super) struct Pad {
    cfg: Config,
    envelope: MultiPolygon,
    clearance: MultiPolygon,
    tabs: usize,
    work: usize,
}

impl Pad {
    pub fn build(
        cfg: Config,
        model: &Mesh,
        offset: [f64; 2],
        step: f64,
        volume: Volume,
        feet: Option<MultiPolygon>,
    ) -> Result<Self, String> {
        let mut pad = Self {
            cfg,
            envelope: MultiPolygon::empty(),
            clearance: MultiPolygon::empty(),
            tabs: 0,
            work: 30_000_000,
        };
        let c = &pad.cfg;
        // An embedded pad is retained only near supports, unless forced.
        let grounded = feet.as_ref().is_some_and(|s| !s.0.is_empty());
        if !c.enabled
            || (!grounded
                && if c.around {
                    !c.everywhere
                } else {
                    feet.is_some()
                })
        {
            return Ok(pad);
        }
        if c.height() > volume.z + EPS {
            return Err("Base SLA troppo alta.".into());
        }
        let mut base = if feet.is_some() && !c.around {
            MultiPolygon::empty()
        } else {
            footprint(model, offset, step, c.height())?
        };
        if c.around {
            if c.gap > 0. {
                base = inset(&base, -c.gap).orient(Direction::Default);
            }
            // Miter offsets leave collinear tangent points. Splitting a
            // straight edge there would restart the corner clearance rule.
            crate::dimensions::clean_offset(&mut base);
            let tabs = c.connectors(&base)?;
            pad.tabs = tabs.len();
            pad.clearance = if tabs.is_empty() {
                base.clone()
            } else {
                base.difference(&unary_union(&tabs))
            };
        }
        if let Some(feet) = &feet {
            base = base.union(feet);
        }
        let hull = connect(shells(&base), 3.6 * c.thickness + c.merge)?;
        let d = c.brim + c.wall * c.run;
        let mut envelope = shells(&rounded(&rounded(&hull, 2. * d), -d));
        if c.around
            && !c.everywhere
            && let Some(feet) = &feet
        {
            use geo::Intersects;
            envelope.0.retain(|p| p.intersects(feet));
        }
        let b = envelope.bounding_rect().ok_or("Base SLA vuota.")?;
        if b.min().x < -EPS
            || b.min().y < -EPS
            || b.max().x > volume.x + EPS
            || b.max().y > volume.y + EPS
        {
            return Err("La base SLA supera lo schermo.".into());
        }
        pad.envelope = envelope;
        Ok(pad)
    }
    pub fn report(&self) -> Value {
        let c = &self.cfg;
        json!({"enabled":c.enabled,"around":c.around,"generated":!self.envelope.0.is_empty(),
            "elevation_mm":c.lift(),"height_mm":if self.envelope.0.is_empty(){0.}else{c.height()},
            "connectors":self.tabs,"islands":self.envelope.0.len()})
    }
    /// Vertical walls produce identical solids up to each height change.
    pub fn phase(&self, z: f64) -> Option<(bool, f64)> {
        let c = &self.cfg;
        if self.envelope.0.is_empty() || z > c.height() + EPS {
            None
        } else {
            Some((z > c.thickness + EPS, (c.height() - z).max(0.) * c.run))
        }
    }
    pub fn section(&mut self, phase: Option<(bool, f64)>) -> Result<MultiPolygon, String> {
        let c = &self.cfg;
        let Some((rim, inset_mm)) = phase else {
            return Ok(MultiPolygon::empty());
        };
        self.work = self
            .work
            .checked_sub(self.envelope.coords_count() + self.clearance.coords_count())
            .ok_or(LIMIT)?;
        let mut shape = if inset_mm > EPS {
            inset(&self.envelope, inset_mm)
        } else {
            self.envelope.clone()
        };
        if rim {
            // The outside and inside of a raised rim have the same slope.
            let cavity = inset(&self.envelope, inset_mm + c.thickness);
            shape = shape.difference(&cavity);
        }
        if c.around {
            shape = shape.difference(&self.clearance);
        }
        Ok(shape.orient(Direction::Default))
    }
}
