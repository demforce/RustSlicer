//! Single-filament, pre-slice estimates from WipeTowerEstimate.cpp.
//! There is no purge volume in this mode. This is a placement diagnostic
//! only, never a set of extrusion paths.
use crate::{job::Settings, mesh::Mesh, profile::Motion};
use geo::{
    BooleanOps, BoundingRect, Buffer, Coord, Distance, Euclidean, Intersects, LineString,
    MapCoords, Polygon, Rect, Relate,
};
use std::f64::consts::{FRAC_PI_4, PI, SQRT_2};

#[derive(Debug)]
pub struct TowerPreview {
    pub width: f64,
    pub depth: f64,
    pub brim: f64,
    pub outline: Polygon,
    pub footprint: Polygon,
    /// Relative height limit if the head descends to a compacted tower.
    /// Timelapse and wrapping normally keep the tower at the current layer.
    pub allowed_rise: f64,
    pub conflicts: Vec<&'static str>,
}

pub(crate) fn min_depth(height: f64) -> f64 {
    let mut previous = (5., 5.);
    for (z, d) in [(100., 20.), (250., 40.), (350., 60.)] {
        if height <= z {
            return previous.1
                + (height - previous.0).max(0.) * (d - previous.1) / (z - previous.0);
        }
        previous = (z, d);
    }
    previous.1
}

// WipeTower::rib_footprint_side, including the second sizing pass
// where the purge stack can be taller than the chosen body width.
pub(crate) fn rib_side(width: f64, depth: f64, minimum: f64, rib: f64, extra: f64) -> f64 {
    let diagonal = width.hypot(depth);
    let extension = if depth < minimum {
        (minimum * SQRT_2 - diagonal).max(0.)
    } else {
        0.
    };
    let thickness = rib.min(width.min(depth) * 0.5);
    width.max(depth) + ((extension + extra).max(0.) + thickness) / SQRT_2
}

pub(crate) fn brim_width(
    mut brim: f64,
    height: f64,
    nozzle: f64,
    first_height: f64,
    type1: bool,
) -> f64 {
    if brim < 0. {
        brim = (height * 0.08).min(8.);
    }
    let pitch = nozzle * 1.25 - first_height * (1. - FRAC_PI_4);
    if brim > 0. && pitch > 1e-6 {
        brim = ((brim / pitch).round() + if type1 { 0.5 } else { 0. }) * pitch;
    }
    brim
}

fn base(width: f64, depth: f64, height: f64, angle: f64) -> Polygon {
    let rect = Rect::new((0., 0.), (width, depth)).to_polygon();
    let radius = (angle.to_radians() / 2.).tan() * height;
    if radius <= depth.min(width) * 0.5 {
        return rect;
    }
    let w = 0.66 * width;
    let diagonal = (w * 0.5).hypot(depth * 0.5);
    let tangent = depth / w;
    let extension = (radius - diagonal).max(0.) * 0.5 * depth / diagonal;
    let stretch = 1. + 2. * extension * (1. / tangent + tangent) / w;
    let ellipse = Polygon::new(
        LineString(
            (0..40)
                .map(|i| {
                    let (sin, cos) = (f64::from(i) * PI / 20.).sin_cos();
                    Coord {
                        x: width * 0.5 + radius * cos / stretch,
                        y: depth * 0.5 + radius * sin,
                    }
                })
                .collect(),
        ),
        vec![],
    );
    rect.union(&ellipse).0.remove(0)
}

impl TowerPreview {
    pub(crate) fn estimate(
        m: &Motion,
        mesh: &Mesh,
        s: Settings,
        nozzle: f64,
        height: f64,
    ) -> Option<Self> {
        let fields = &m.details;
        let smooth = fields.get("timelapse_type") == "1";
        if m.belt.enabled
            || fields.get("enable_prime_tower") != "1"
            || !(smooth || m.wrapping_enabled())
        {
            return None;
        }
        let number = |k| fields.get(k).parse::<f64>().unwrap();
        let type1 = fields.bambu() || fields.get("wipe_tower_type") == "type1";
        let wall = fields.get("wipe_tower_wall_type");
        let minimum = min_depth(height);
        let idle = if type1 && !smooth { 10. } else { minimum };
        let (width, depth) = if wall == "rib" {
            let side = rib_side(
                idle,
                idle,
                minimum,
                number("wipe_tower_rib_width"),
                number("wipe_tower_extra_rib_length"),
            );
            (side, side)
        } else {
            (number("prime_tower_width"), idle)
        };
        let brim = brim_width(
            number("prime_tower_brim_width"),
            height,
            nozzle,
            m.first_height.unwrap_or(s.height),
            type1,
        );
        let (sin, cos) = number("wipe_tower_rotation_angle")
            .rem_euclid(360.)
            .to_radians()
            .sin_cos();
        let (x, y) = (number("wipe_tower_x"), number("wipe_tower_y"));
        let place = |p: Coord| Coord {
            x: x + cos * p.x - sin * p.y,
            y: y + sin * p.x + cos * p.y,
        };
        let angle = if wall == "cone" && !type1 {
            number("wipe_tower_cone_angle")
        } else {
            0.
        };
        let outline = base(width, depth, height, angle).map_coords(place);
        let footprint = if brim > 0. {
            outline.buffer(brim).0.remove(0)
        } else {
            outline.clone()
        };
        let mut conflicts = vec![];
        if !m.bed.outline(s.volume).relate(&footprint).is_covers()
            || m.bed
                .extruder_area()
                .is_some_and(|p| !p.relate(&footprint).is_covers())
        {
            conflicts.push("Torre stimata fuori dall’area raggiungibile.");
        }
        if m.bed.exclusion().is_some_and(|p| p.intersects(&footprint))
            || m.bed
                .collisions()
                .iter()
                .any(|c| c.active(0., height) && c.footprint.intersects(&footprint))
        {
            conflicts.push("Torre stimata in una zona esclusa o in un volume di collisione.");
        }
        if m.wrapping_enabled()
            && m.bed
                .wrapping_area()
                .is_some_and(|p| p.intersects(&footprint))
        {
            conflicts.push("Torre stimata nella zona di rilevamento.");
        }
        let hull = Polygon::new(LineString(mesh.projected_hull(s.position)), vec![]);
        if footprint.intersects(&hull) {
            conflicts.push("Torre stimata sovrapposta all’inviluppo del modello.");
        }
        // Print.cpp uses a padded, rotated box for the compacted tower
        // preflight, independently of the visible first-layer outline.
        let pad = brim + 2. * nozzle;
        let rect = Rect::new((-pad, -pad), (width + pad, depth + pad))
            .to_polygon()
            .map_coords(place);
        let r = m.retraction;
        let spiral = if r.slope > 1e-6 && r.hop > 1e-6 {
            r.hop.min(5.) / (PI * r.slope.atan())
        } else {
            0.
        };
        let a = rect.bounding_rect()?;
        let b = hull.bounding_rect()?;
        let distance = number("extruder_clearance_dist_to_rod") + spiral;
        let rod = a.min().y - b.max().y < distance && b.min().y - a.max().y < distance;
        let far = if rod {
            number("extruder_clearance_height_to_rod")
        } else {
            number("extruder_clearance_height_to_lid")
        };
        let gap = Euclidean.distance(&rect, &hull) - spiral;
        // The reference offsets both convex hulls by half the clearance,
        // with 0.1 mm of slack on each side.
        let allowed_rise = if gap < 4. - 0.2 {
            0.
        } else if gap < number("extruder_clearance_radius") - 0.2 {
            far.min(number("nozzle_height"))
        } else {
            far
        };
        Some(Self {
            width,
            depth,
            brim,
            outline,
            footprint,
            allowed_rise,
            conflicts,
        })
    }
}
