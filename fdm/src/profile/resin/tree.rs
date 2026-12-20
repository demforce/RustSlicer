//! Deterministic SLA support preview. Locate unsupported sections on the
//! exposure grid, then evaluate the support solids at the same midplanes.
use super::{Input, Mesh, Planes, Slicing, Volume, pad, visit_layers};
use crate::walls::inset;
use geo::{
    Area, BooleanOps, BoundingRect, Contains, Coord, CoordsIter, Distance, Euclidean,
    InteriorPoint, Line, LineString, MultiPolygon, Point, Polygon,
    algorithm::bool_ops::unary_union,
};
use serde_json::{Value, json};

const LIMIT: &str = "Supporti SLA troppo complessi.";
const EPS: f64 = 1e-6;
type XY = Coord<f64>;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Zigzag,
    Cross,
    Dynamic,
}
pub(super) struct Config {
    enabled: bool,
    pub elevation: f64,
    ground: f64,
    tip: f64,
    penetration: f64,
    width: f64,
    radius: f64,
    fallback: f64,
    base: f64,
    height: f64,
    clearance: f64,
    plate_only: bool,
    widening: f64,
    density: f64,
    spacing: f64,
    mode: Mode,
    angle: f64,
    max_link: f64,
    max_bridge: f64,
    capacity: usize,
}
impl Config {
    pub fn read(p: &Input<'_>, pad: &pad::Config) -> Result<Self, String> {
        let enabled = p.flag("supports_enable", true)?;
        let gap = pad.embedded_gap();
        let elevation = p.number("support_object_elevation", 5., 0., 150.)?;
        let radius = p.number("support_pillar_diameter", 1., EPS, 15.)? / 2.;
        let key = "support_small_pillar_diameter_percent";
        let pct = match p
            .get(key)
            .and_then(Value::as_str)
            .and_then(|s| s.trim().strip_suffix('%'))
        {
            Some(n) => n
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| (1. ..=100.).contains(v))
                .ok_or(key)?,
            None => p.number(key, 50., 1., 100.)?,
        };
        let safety = p.number("support_base_safety_distance", 1., 0., 10.)?;
        let c = Self {
            enabled,
            elevation: if enabled && gap.is_none() {
                elevation
            } else {
                0.
            },
            ground: pad.lift(),
            tip: p.number("support_head_front_diameter", 0.4, EPS, 100.)? / 2.,
            penetration: p.number("support_head_penetration", 0.2, 0., 100.)?,
            width: p.number("support_head_width", 1., 0., 20.)?,
            radius,
            fallback: radius * pct / 100.,
            base: p.number("support_base_diameter", 4., 0., 30.)? / 2.,
            height: p.number("support_base_height", 1., 0., 1e6)?,
            clearance: if safety < 0.0001 { 0.5 } else { safety },
            plate_only: p.flag("support_buildplate_only", false)?,
            widening: p.number("support_pillar_widening_factor", 0., 0., 1.)?,
            density: p.integer("support_points_density_relative", 100, 0, 1000000)? as f64 / 100.,
            spacing: p.number("support_points_minimal_distance", 1., 0., 1e6)?,
            mode: match p.text("support_pillar_connection_mode", "dynamic")? {
                "zigzag" => Mode::Zigzag,
                "cross" => Mode::Cross,
                "dynamic" => Mode::Dynamic,
                _ => {
                    return Err(
                        "support_pillar_connection_mode richiede zigzag, cross o dynamic.".into(),
                    );
                }
            },
            angle: p
                .number("support_critical_angle", 45., 0., 90.)?
                .to_radians(),
            max_link: p.number("support_max_pillar_link_distance", 10., 0., 1e6)?,
            max_bridge: p.number("support_max_bridge_length", 15., 0., 1e6)?,
            capacity: p.integer("support_max_bridges_on_pillar", 3, 0, 50)?,
        };
        if enabled {
            if c.full_height(c.radius) <= c.radius {
                return Err("support_head_penetration eccessiva.".into());
            }
            if let Some(gap) = gap {
                if c.clearance < gap {
                    return Err("support_base_safety_distance inferiore a pad_object_gap.".into());
                }
            } else if c.elevation < c.full_height(c.radius) {
                return Err("support_object_elevation insufficiente per la testa SLA.".into());
            }
        }
        Ok(c)
    }
    fn full_height(&self, r: f64) -> f64 {
        2. * (self.tip + r) + self.width - self.penetration
    }
}
struct Band {
    bottom: f64,
    top: f64,
    shape: MultiPolygon,
}
struct Post {
    xy: XY,
    bottom: f64,
    contact: f64,
    r: f64,
    foot: f64,
    grounded: bool,
}
impl Post {
    fn joint(&self, c: &Config) -> f64 {
        self.contact - c.full_height(self.r) + self.r
    }
    fn radius(&self, z: f64, c: &Config) -> f64 {
        let joint = self.joint(c);
        if z < self.bottom || z > self.contact + c.penetration {
            return 0.;
        }
        if z <= joint {
            let t = (joint - z) / (joint - self.bottom);
            let stem = self.r * (1. + c.widening * t);
            let h = c.height.min(joint - self.bottom);
            if self.grounded && z < self.bottom + h {
                let end = self.r * (1. + c.widening * (1. - h / (joint - self.bottom)));
                return stem.max(end + (self.foot - end) * (1. - (z - self.bottom) / h));
            }
            return stem;
        }
        head_radius(self.r, c.tip, c.width, z - joint)
    }
}

// SupportTreeMesher uses 45 vertices per ring by default. Its sphere
// sampler divides *height* uniformly and skips the penultimate ring.
// Interpolate adjacent rings, including the frustum joining the two caps.
const SIDES: usize = 45;
fn head_radius(back: f64, front: f64, width: f64, z: f64) -> f64 {
    let n = SIDES as f64;
    let h = back + front + width;
    let split = ((0.5 + ((back - front) / h).asin() / std::f64::consts::PI) * n).floor();
    let ring = |r: f64, i: f64, offset: f64| {
        let v = r * (2. * i / n - 1.);
        (offset + v, (r * r - v * v).max(0.).sqrt())
    };
    let a = ring(back, (split - 2.).max(1.), 0.);
    let b = ring(front, (split + 1.).min(n), h);
    let (lo, hi) = if z < a.0 {
        let i = ((z / back + 1.) * n / 2.).floor();
        (ring(back, i, 0.), ring(back, i + 1., 0.))
    } else if z >= b.0 {
        let i = (((z - h) / front + 1.) * n / 2.).floor().min(n - 2.);
        (
            ring(front, i, h),
            ring(front, if i >= n - 2. { n } else { i + 1. }, h),
        )
    } else {
        (a, b)
    };
    lo.1 + (hi.1 - lo.1) * (z - lo.0) / (hi.0 - lo.0)
}
fn ring(mut sample: impl FnMut(f64, f64) -> XY) -> Polygon {
    let points = (0..SIDES)
        .map(|i| {
            let (sin, cos) = (std::f64::consts::TAU * i as f64 / SIDES as f64).sin_cos();
            sample(cos, sin)
        })
        .collect();
    Polygon::new(LineString(points), vec![])
}
fn disk(center: XY, r: f64) -> Polygon {
    ring(|x, y| center + Coord { x, y } * r)
}

struct Link {
    low: XY,
    high: XY,
    z: f64,
    rise: f64,
    r: f64,
}
impl Link {
    // Section of a cylinder between the two pillar axes. Clip the
    // infinite ellipse to the vertical end planes inside the pillars.
    fn section(&self, z: f64) -> Option<Polygon> {
        let d = self.high - self.low;
        let len = d.x.hypot(d.y);
        let unit = d / len;
        let normal = Coord {
            x: -unit.y,
            y: unit.x,
        };
        let t = (z - self.z) / self.rise;
        let a = self.r * len.hypot(self.rise) / self.rise;
        if t * len <= -a || (t - 1.) * len >= a {
            return None;
        }
        let left = (-t * len / a).max(-1.).acos();
        let right = ((1. - t) * len / a).min(1.).acos();
        let points = (0..64)
            .map(|i| {
                let (frac, sign) = if i <= 32 { (i, 1.) } else { (64 - i, -1.) };
                let (s, c) = (right + (left - right) * frac as f64 / 32.).sin_cos();
                self.low + unit * (t * len + a * c) + normal * (sign * self.r * s)
            })
            .collect();
        Some(Polygon::new(LineString(points), vec![]))
    }
}
#[derive(Default)]
struct Budget(usize);
impl Budget {
    fn take(&mut self, n: usize) -> Result<(), String> {
        self.0 = self.0.checked_sub(n).ok_or(LIMIT)?;
        Ok(())
    }
}
pub(super) struct Tree {
    c: Config,
    posts: Vec<Post>,
    links: Vec<Link>,
    rejected: usize,
    work: Budget,
    top: f64,
}
impl Tree {
    pub fn build(
        c: Config,
        model: &Mesh,
        offset: [f64; 2],
        planes: &Planes,
        slicing: Slicing,
        volume: Volume,
        cavity: &super::hollow::Cavity,
    ) -> Result<Self, String> {
        let mut tree = Self {
            c,
            posts: vec![],
            links: vec![],
            rejected: 0,
            work: Budget(80_000_000),
            top: 0.,
        };
        if !tree.c.enabled {
            return Ok(tree);
        }
        let lift = tree.c.ground + tree.c.elevation;
        let mut bands: Vec<Band> = vec![];
        let mut previous = None;
        let mut coords = 0;
        let mut i = 0;
        visit_layers(model, offset, planes, slicing, |layer, _, cut| {
            let index = cavity.index(i);
            let void = cavity.section(i);
            i += 1;
            if let Some((contours, last)) = &previous
                && *last == index
                && *contours == layer.contours
            {
                bands.last_mut().unwrap().top = layer.top;
                return Ok(());
            }
            let shape = if layer.contours.is_empty() {
                MultiPolygon::empty()
            } else {
                let region = match cut {
                    Some(m) => m,
                    None => slicing.material(&layer.contours)?,
                };
                if let Some(void) = void {
                    super::hollow::subtract(&region, void)
                } else {
                    region
                }
            };
            coords += shape.coords_count();
            if coords > 2_000_000 {
                return Err(LIMIT.into());
            }
            let bottom = (layer.top - layer.thickness).max(lift);
            if bottom > tree.c.ground + EPS && !shape.0.is_empty() {
                let new = match bands.last() {
                    Some(b) if !b.shape.0.is_empty() => {
                        shape.difference(&inset(&b.shape, -layer.thickness))
                    }
                    _ => shape.clone(),
                };
                for part in new.iter() {
                    tree.populate(part, bottom, &bands, volume)?;
                }
            }
            previous = Some((layer.contours, index));
            bands.push(Band {
                bottom,
                top: layer.top,
                shape,
            });
            Ok(())
        })?;
        if tree.c.elevation > 0. && !tree.posts.iter().any(|p| p.grounded) {
            return Err("Nessun supporto SLA raggiunge il piatto.".into());
        }
        tree.brace(&bands)?;
        Ok(tree)
    }
    fn populate(
        &mut self,
        p: &Polygon,
        z: f64,
        bands: &[Band],
        volume: Volume,
    ) -> Result<(), String> {
        let c = &self.c;
        let Some(rect) = p.bounding_rect() else {
            return Ok(());
        };
        let area = p.unsigned_area();
        if area < EPS {
            return Ok(());
        }
        // One point per 11.1 mm² at 100%, with at least one per island.
        // Stratification keeps broad contact patches evenly loaded.
        let count = (area * c.density / 11.1).ceil().max(1.);
        let pitch = (area / count).sqrt().max(c.spacing).max(2. * c.tip);
        let nx = (rect.width() / pitch).round().max(1.) as usize;
        let ny = (rect.height() / pitch).round().max(1.) as usize;
        if nx.saturating_mul(ny) > 100_000 {
            return Err(LIMIT.into());
        }
        let mut candidates = vec![];
        self.work.take(nx * ny * p.coords_count())?;
        for y in 0..ny {
            for x in 0..nx {
                let xy = rect.min()
                    + Coord {
                        x: (x as f64 + 0.5) * rect.width() / nx as f64,
                        y: (y as f64 + 0.5) * rect.height() / ny as f64,
                    };
                if p.contains(&Point(xy)) {
                    candidates.push(xy);
                }
            }
        }
        if candidates.is_empty()
            && let Some(pt) = p.interior_point()
        {
            candidates.push(pt.0)
        }
        for xy in candidates {
            self.work.take(self.posts.len() + bands.len())?;
            if self.posts.iter().any(|a| {
                (a.contact - z)
                    .abs()
                    .hypot((a.xy.x - xy.x).hypot(a.xy.y - xy.y))
                    < c.spacing.max(2. * c.tip) - EPS
            }) {
                continue;
            }
            let mut bottom = c.ground;
            let mut room = f64::INFINITY;
            let mut floor_room = f64::INFINITY;
            for b in bands.iter().rev().filter(|b| !b.shape.0.is_empty()) {
                self.work.take(b.shape.coords_count())?;
                let distance = Euclidean.distance(&Point(xy), &b.shape);
                if distance < EPS {
                    bottom = b.top;
                    break;
                }
                room = room.min(distance);
                if b.bottom < c.ground + c.height + EPS {
                    floor_room = floor_room.min(distance)
                }
            }
            let grounded = bottom <= c.ground + EPS;
            let space = xy.x.min(xy.y).min(volume.x - xy.x).min(volume.y - xy.y);
            let post = [c.radius, c.fallback].into_iter().find_map(|r| {
                let stem = r * (1. + c.widening);
                if (!grounded && c.plate_only)
                    || z - bottom < c.full_height(r)
                    || c.full_height(r) <= r
                    || room < stem
                    || space < stem.max(c.tip)
                {
                    return None;
                }
                let foot = if grounded && c.height > 0. && floor_room >= c.base + c.clearance {
                    c.base.max(stem)
                } else {
                    stem
                };
                if foot > space || (grounded && floor_room < foot + c.clearance) {
                    return None;
                }
                Some(Post {
                    xy,
                    bottom,
                    contact: z,
                    r,
                    foot,
                    grounded,
                })
            });
            if let Some(post) = post {
                if self.posts.len() >= 4096 {
                    return Err(LIMIT.into());
                }
                self.posts.push(post);
                self.top = self.top.max(z + c.penetration);
            } else {
                self.rejected += 1
            }
        }
        Ok(())
    }
    fn brace(&mut self, bands: &[Band]) -> Result<(), String> {
        let c = &self.c;
        if c.capacity == 0
            || c.max_link == 0.
            || c.max_bridge == 0.
            || c.angle.sin() < EPS
            || c.angle.cos() < EPS
        {
            return Ok(());
        }
        let mut degree = vec![0; self.posts.len()];
        for (i, a) in self.posts.iter().enumerate() {
            let mut neighbors = Vec::new();
            for (j, b) in self.posts[..i].iter().enumerate() {
                let d = a.xy - b.xy;
                let len = d.x.hypot(d.y);
                if degree[j] < c.capacity
                    && len >= a.r + b.r
                    && len <= c.max_link
                    && len <= c.max_bridge * c.angle.cos()
                {
                    neighbors.push((len, j));
                }
            }
            neighbors.sort_by(|x, y| x.0.total_cmp(&y.0));
            for (len, j) in neighbors {
                if degree[i] >= c.capacity {
                    break;
                }
                let b = &self.posts[j];
                let r = a.r.min(b.r);
                let rise = len * c.angle.tan();
                // Interconnect from the upper joint down to the top of
                // the pedestal. With unequal posts the first diagonal
                // may start one full step above the lower joint.
                let bottom = a.bottom.max(b.bottom).max(c.ground + c.height);
                let (upper, lower) = if a.joint(c) >= b.joint(c) {
                    (a, b)
                } else {
                    (b, a)
                };
                let short = lower.joint(c);
                if short < bottom {
                    continue;
                }
                let top = if short + rise < upper.joint(c) || short - bottom < rise {
                    (short + rise).min(upper.joint(c))
                } else {
                    short
                };
                let rows = ((top - bottom) / rise + EPS).floor() as usize;
                if rows == 0 {
                    continue;
                }
                if rows > 4096 {
                    return Err(LIMIT.into());
                }
                let cross = c.mode == Mode::Cross || c.mode == Mode::Dynamic && len > 2. * c.base;
                let mut z = top - rise;
                let mut low = lower.xy;
                let mut high = upper.xy;
                let initial = self.links.len();
                for _ in 0..rows {
                    self.work.take(bands.len())?;
                    let mut clear = true;
                    for band in bands.iter().filter(|v| {
                        v.top > z - r && v.bottom < z + rise + r && !v.shape.0.is_empty()
                    }) {
                        self.work.take(band.shape.coords_count())?;
                        if Euclidean.distance(&Line::new(low, high), &band.shape) <= r {
                            clear = false;
                            break;
                        }
                    }
                    if clear {
                        self.links.push(Link {
                            low,
                            high,
                            z,
                            rise,
                            r,
                        });
                        if cross && z + rise <= short + EPS {
                            self.links.push(Link {
                                low: high,
                                high: low,
                                z,
                                rise,
                                r,
                            })
                        }
                        if self.links.len() > 20000 {
                            return Err(LIMIT.into());
                        }
                    }
                    z -= rise;
                    std::mem::swap(&mut low, &mut high);
                }
                if self.links.len() > initial {
                    degree[i] += 1;
                    degree[j] += 1
                }
            }
        }
        Ok(())
    }
    pub fn report(&self) -> Value {
        let c = &self.c;
        json!({"enabled":c.enabled,"elevation_mm":c.elevation,"contacts":self.posts.len(),
            "grounded":self.posts.iter().filter(|p|p.grounded).count(),
            "reduced":self.posts.iter().filter(|p|p.r<c.radius).count(),
            "links":self.links.len(),"rejected":self.rejected,
            "front_radius_mm":c.tip,"back_radius_mm":c.radius,"fallback_radius_mm":c.fallback,
            "head_height_mm":c.full_height(c.radius),"base_radius_mm":c.base,"clearance_mm":c.clearance,
            "bridge_slope_rad":c.angle})
    }
    pub fn feet(&self) -> Option<MultiPolygon> {
        self.c.enabled.then(|| {
            unary_union(
                &self
                    .posts
                    .iter()
                    .filter(|p| p.grounded)
                    .map(|p| disk(p.xy, p.foot))
                    .collect::<Vec<_>>(),
            )
        })
    }
    pub fn phase(&self, z: f64) -> Option<f64> {
        (z >= self.c.ground && z < self.top).then_some(z)
    }
    pub fn section(&mut self, z: f64) -> Result<MultiPolygon, String> {
        if self.phase(z).is_none() {
            return Ok(MultiPolygon::empty());
        }
        self.work.take(self.posts.len() + self.links.len())?;
        let parts: Vec<_> = self
            .posts
            .iter()
            .filter_map(|post| {
                let r = post.radius(z, &self.c);
                (r > EPS).then(|| {
                    if z > post.joint(&self.c) {
                        ring(|x, y| post.xy + Coord { x: -y, y: x } * r)
                    } else {
                        disk(post.xy, r)
                    }
                })
            })
            .chain(self.links.iter().filter_map(|link| link.section(z)))
            .collect();
        self.work.take(64 * parts.len())?;
        Ok(unary_union(&parts))
    }
}
