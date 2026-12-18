//! Print coordinates are machine coordinates, including on beds with a
//! negative origin. The excluded bed area is a material restriction only.
mod arrange;
mod collision;
mod probing;
mod reach;
use crate::{
    job::PrintLayer,
    mesh::Mesh,
    slice::{Point2, Volume},
};
pub use collision::Collision;
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, Coord, Distance, Euclidean, Intersects, Line,
    LineString, MultiLineString, MultiPolygon, Polygon, Rect, Relate, Triangle, Validation,
    algorithm::orient::{Direction, Orient},
};
pub use probing::{BedMesh, Probing};
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct Bed {
    collisions: Arc<[Collision]>,
    plate: Option<Arc<Plate>>,
    reach: Option<Arc<Plate>>,
    extruder_height: Option<f64>,
    exclusion: Option<Arc<Polygon>>,
}

#[derive(Debug)]
struct Plate {
    outline: Polygon,
    bounds: Rect,
    shape: Shape,
}

#[derive(Debug)]
enum Shape {
    Rectangle,
    Circle(Coord, f64),
    Polygon,
}

fn points(key: &str, value: &Value) -> Result<Option<Polygon>, String> {
    let bad = || format!("{key}: specifica un poligono semplice con punti XxY in mm.");
    let input = match value {
        Value::Array(values) => values
            .iter()
            .map(|v| v.as_str().ok_or_else(bad))
            .collect::<Result<Vec<_>, _>>()?
            .join(","),
        Value::String(s) => s.clone(),
        _ => return Err(bad()),
    };
    let number = |s: &str| {
        s.trim()
            .parse::<f64>()
            .ok()
            .filter(|x| x.abs() <= 1_000.)
            .ok_or_else(bad)
    };
    let mut vertices = Vec::new();
    if !input.trim().is_empty() {
        for token in input.split(',') {
            if vertices.len() >= 1025 {
                return Err(format!("{key}: troppi punti del piatto."));
            }
            let (x, y) = token.split_once('x').ok_or_else(bad)?;
            vertices.push(Coord {
                x: number(x)?,
                y: number(y)?,
            });
        }
    }
    if key == "extruder_printable_area" && vertices.len() < 3 {
        return Ok(None);
    }
    if key == "bed_exclude_area" && (vertices.is_empty() || vertices == [Coord { x: 0., y: 0. }]) {
        return Ok(None);
    }
    let poly = Polygon::new(LineString(vertices), vec![]);
    if poly.exterior().0.len() > 1025 || !poly.is_valid() || poly.unsigned_area() < 1e-8 {
        return Err(bad());
    }
    Ok(Some(poly.orient(Direction::Default)))
}

impl Plate {
    fn new(outline: Polygon) -> Result<Self, String> {
        let bounds = outline.bounding_rect().unwrap();
        if bounds.width().max(bounds.height()) > 1_000. {
            return Err("Piatto più grande di 1000 mm.".into());
        }
        let shape = if (bounds.unsigned_area() - outline.unsigned_area()).abs() < 1e-10 {
            Shape::Rectangle
        } else {
            // Orca's bed editor discretizes round beds. Match the radial
            // tolerance and maximum chord sagitta before restoring the disk.
            let center = bounds.center();
            let radius = (bounds.width() + bounds.height()) / 4.;
            let distance = |p: Coord| (p.x - center.x).hypot(p.y - center.y);
            if outline.exterior().0.len() > 4
                && outline.exterior().lines().all(|l| {
                    (distance(l.start) - radius).abs() <= 0.005
                        && radius - distance((l.start + l.end) * 0.5) <= 3.
                })
            {
                Shape::Circle(center, radius)
            } else {
                Shape::Polygon
            }
        };
        Ok(Self {
            outline,
            bounds,
            shape,
        })
    }

    fn covers(&self, segment: &Line) -> bool {
        match self.shape {
            Shape::Rectangle => {
                self.bounds.intersects(&segment.start) && self.bounds.intersects(&segment.end)
            }
            Shape::Circle(c, r) => [segment.start, segment.end].into_iter().all(|p| {
                let d = p - c;
                d.x * d.x + d.y * d.y <= r * r + 1e-9
            }),
            Shape::Polygon => {
                if segment.start == segment.end || !self.outline.exterior().intersects(segment) {
                    self.outline.intersects(&segment.start)
                } else {
                    self.outline.relate(segment).is_covers()
                }
            }
        }
    }
}

impl Bed {
    pub(crate) fn set(
        &mut self,
        key: &str,
        value: &Value,
        volume: &mut Volume,
    ) -> Result<(), String> {
        let polygon = points(key, value)?;
        if key == "printable_area" {
            let plate = Plate::new(polygon.unwrap())?;
            volume.x = plate.bounds.width();
            volume.y = plate.bounds.height();
            self.plate = Some(Arc::new(plate));
        } else {
            self.exclusion = polygon.map(Arc::new);
        }
        Ok(())
    }

    pub fn bounds(&self, volume: Volume) -> Rect {
        self.plate
            .as_ref()
            .map_or_else(|| Rect::new((0., 0.), (volume.x, volume.y)), |p| p.bounds)
    }

    pub fn outline(&self, volume: Volume) -> Polygon {
        self.plate
            .as_ref()
            .map_or_else(|| self.bounds(volume).to_polygon(), |p| p.outline.clone())
    }

    pub fn exclusion(&self) -> Option<&Polygon> {
        self.exclusion.as_deref()
    }

    pub fn centered(&self, mesh: &Mesh, volume: Volume, scale: f64) -> Point2 {
        let center = self.reach.as_ref().map_or_else(
            || self.bounds(volume).center(),
            |plate| plate.bounds.center(),
        );
        (center - mesh.xy_bounds([0.; 2]).center() * scale).into()
    }

    pub(crate) fn check_model(
        &self,
        mesh: &Mesh,
        volume: Volume,
        offset: Point2,
    ) -> Result<(), String> {
        let part = mesh.xy_bounds(offset);
        let bounds = self.bounds(volume);
        let outside = "Il modello esce dalla superficie del piatto.";
        if !bounds.intersects(&part.min()) || !bounds.intersects(&part.max()) {
            return Err(outside.into());
        }
        let outline = self.plate.as_deref().filter(|plate| match plate.shape {
            Shape::Rectangle => false,
            Shape::Circle(..) => !part
                .to_polygon()
                .exterior()
                .lines()
                .all(|l| plate.covers(&l)),
            Shape::Polygon => !plate.outline.relate(&part.to_polygon()).is_covers(),
        });
        let excluded = self.exclusion().filter(|poly| poly.intersects(&part));
        if outline.is_none() && excluded.is_none() {
            return Ok(());
        }
        // A projected face can cover a whole excluded polygon even if
        // none of its vertices or edges touches the polygon. Conversely
        // a through hole in a part may enclose the entire exclusion.
        for triangle in mesh.triangles() {
            let [a, b, c] = triangle.map(|[x, y, _]| Coord {
                x: x + offset[0],
                y: y + offset[1],
            });
            let face = Triangle::new(a, b, c);
            if let Some(plate) = outline
                && !face.to_lines().iter().all(|l| plate.covers(l))
            {
                return Err(outside.into());
            }
            if let Some(poly) = excluded
                && poly.intersects(&face)
            {
                return Err("Il modello interseca la zona esclusa del piatto.".into());
            }
        }
        Ok(())
    }

    pub(crate) fn check_paths(
        &self,
        volume: Volume,
        layers: &[PrintLayer],
        fuzzy: bool,
    ) -> Result<(), String> {
        if !fuzzy && self.plate.is_none() && self.exclusion.is_none() {
            return Ok(());
        }
        let bounds = self.bounds(volume);
        let excluded = self.exclusion().map(|p| (p, p.bounding_rect().unwrap()));
        // Constant cross sections can share a move buffer, including
        // nonconsecutive layers with alternating raster directions.
        let mut checked = std::collections::HashSet::new();
        for (i, layer) in layers.iter().enumerate() {
            if !checked.insert(Arc::as_ptr(&layer.moves.0)) {
                continue;
            }
            let paths = layer.moves.iter().filter(|m| m.extrude);
            if let Some(plate) = &self.plate
                && matches!(plate.shape, Shape::Polygon)
            {
                // Assemble one envelope first to keep topology checks
                // out of the hot loop for jobs away from a custom edge.
                let mut lo = [f64::INFINITY; 2];
                let mut hi = [f64::NEG_INFINITY; 2];
                let mut radius = 0_f64;
                for m in paths.clone() {
                    radius = radius.max(m.width * 0.5);
                    for k in 0..2 {
                        lo[k] = lo[k].min(m.from[k]).min(m.to[k]);
                        hi[k] = hi[k].max(m.from[k]).max(m.to[k]);
                    }
                }
                if !lo[0].is_finite() {
                    continue;
                }
                let envelope = Rect::new(lo.map(|x| x - radius), hi.map(|x| x + radius));
                if excluded.is_none_or(|(_, b)| !b.intersects(&envelope))
                    && plate.outline.relate(&envelope.to_polygon()).is_covers()
                {
                    continue;
                }
            }
            for m in paths {
                let line = Line::new(m.from, m.to);
                let inside = match &self.plate {
                    Some(p) => p.covers(&line),
                    None => bounds.intersects(&line.start) && bounds.intersects(&line.end),
                };
                if !inside {
                    return Err(format!(
                        "{} fuori volume sullo strato {}.",
                        m.role.label(),
                        i + 1
                    ));
                }
                if let Some((poly, b)) = excluded {
                    let r = m.width * 0.5;
                    let delta = Coord { x: r, y: r };
                    if Rect::new(b.min() - delta, b.max() + delta).intersects(&line.bounding_rect())
                        && Euclidean.distance(&line, poly) < r - 1e-6
                    {
                        return Err(format!(
                            "{} nella zona esclusa sullo strato {}.",
                            m.role.label(),
                            i + 1
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    // A fitted arc is within tolerance of its original chords. Use the
    // polyline near a boundary unless the entire error band is printable.
    pub(crate) fn allows_arc(&self, moves: &[crate::job::Move], tolerance: f64) -> bool {
        if self.collisions.is_empty() && self.plate.is_none() && self.exclusion.is_none() {
            return true;
        }
        let mut lo = moves[0].from;
        let mut hi = lo;
        for m in moves {
            for axis in 0..2 {
                lo[axis] = lo[axis].min(m.to[axis]);
                hi[axis] = hi[axis].max(m.to[axis]);
            }
        }
        let envelope = |d: f64| Rect::new(lo.map(|x| x - d), hi.map(|x| x + d));
        if self
            .collisions
            .iter()
            .any(|c| c.bounds.intersects(&envelope(tolerance + 0.002)))
        {
            return false;
        }
        self.plate.as_ref().is_none_or(|p| {
            envelope(tolerance)
                .to_polygon()
                .exterior()
                .lines()
                .all(|l| p.covers(&l))
        }) && self
            .exclusion()
            .is_none_or(|p| !p.intersects(&envelope(tolerance + moves[0].width * 0.5)))
    }

    pub(crate) fn printable(&self, volume: Volume, clearance: f64) -> MultiPolygon {
        let outline = self.outline(volume);
        match self.exclusion() {
            Some(p) => outline.difference(&p.buffer(clearance)),
            None => MultiPolygon(vec![outline]),
        }
    }

    /// Ten millimetre machine grid clipped for the preparation and layer views.
    pub fn grid(&self, volume: Volume) -> MultiLineString {
        let b = self.bounds(volume);
        let mut lines = vec![];
        for (start, end, vertical) in [(b.min().x, b.max().x, true), (b.min().y, b.max().y, false)]
        {
            for i in (start / 10.).ceil() as i32..=(end / 10.).floor() as i32 {
                let d = f64::from(i) * 10.;
                let pair = if vertical {
                    [(d, b.min().y), (d, b.max().y)]
                } else {
                    [(b.min().x, d), (b.max().x, d)]
                };
                lines.push(LineString::from(pair.to_vec()));
            }
        }
        self.printable(volume, 0.)
            .clip(&MultiLineString(lines), false)
    }
}
