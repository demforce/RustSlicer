//! Inclined slicing for belt printers. Paths live in the rotated slicing
//! frame until serialization. Axis remapping and gantry scaling affect
//! machine coordinates only, never the material metered along a bead.
use crate::{
    mesh::{Mesh, Point, Pose},
    slice::Point2,
};

// Metadata-only readers may resolve the plate before applying a process.
pub(crate) fn enabled(value: &serde_json::Value) -> bool {
    let v = value.as_array().and_then(|a| a.first()).unwrap_or(value);
    v == true || v == 1 || v == "1" || v == "true"
}

const EPSILON: f64 = 1e-4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    None,
    X,
    Y,
    Z,
}

impl Axis {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::X => "x",
            Self::Y => "y",
            Self::Z => "z",
        }
    }
    fn index(self) -> Option<usize> {
        match self {
            Self::None => None,
            Self::X => Some(0),
            Self::Y => Some(1),
            Self::Z => Some(2),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Remap(u8);
impl Remap {
    pub fn parse(value: &str) -> Option<Self> {
        [
            "pos_x", "pos_y", "pos_z", "neg_x", "neg_y", "neg_z", "rev_x", "rev_y", "rev_z",
        ]
        .iter()
        .position(|&s| s == value)
        .map(|i| Self(i as u8))
    }
    fn select(self, p: Point, max: Point) -> f64 {
        let i = usize::from(self.0 % 3);
        match self.0 / 3 {
            0 => p[i],
            1 => -p[i],
            _ => max[i] - p[i],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Belt {
    pub enabled: bool,
    pub infinite_y: bool,
    pub leading_brim: f64,
    pub extra_brim: f64,
    pub support_offset: f64,
    pub purge: bool,
    pub purge_width: f64,
    pub purge_object: bool,
    pub axis: Axis,
    pub angle: f64,
    pub decouple: bool,
    pub tilt: f64,
    pub remap: [Remap; 3],
}
impl Default for Belt {
    fn default() -> Self {
        Self {
            enabled: false,
            infinite_y: true,
            leading_brim: 0.,
            extra_brim: 0.,
            support_offset: 0.,
            purge: false,
            purge_width: 35.,
            purge_object: false,
            axis: Axis::X,
            angle: 45.,
            decouple: false,
            tilt: 45.,
            remap: [Remap(0), Remap(1), Remap(2)],
        }
    }
}
impl Belt {
    pub(crate) fn validate(self) -> Result<(), String> {
        if !(-180.0..=180.).contains(&self.angle) {
            return Err("belt_slice_rotation_angle fuori da −180…180°.".into());
        }
        if !(-89.9..=89.9).contains(&self.tilt) {
            return Err("belt_frame_tilt_angle fuori da −89,9…89,9°.".into());
        }
        if !(0.0..=100.).contains(&self.leading_brim) || !(0.0..=100.).contains(&self.extra_brim) {
            return Err("Estensione del brim sul nastro fuori da 0…100 mm.".into());
        }
        if !(-500.0..=500.).contains(&self.support_offset) {
            return Err("belt_support_floor_offset fuori da −500…500 mm.".into());
        }
        if !self.purge_width.is_finite() || self.purge_width < 1. {
            return Err("belt_purge_tower_width richiede almeno 1 mm.".into());
        }
        Ok(())
    }
    pub(crate) fn brim(self, a: crate::adhesion::Adhesion) -> bool {
        use crate::adhesion::Brim;
        self.enabled
            && !self.purge_object
            && matches!(self.axis, Axis::X | Axis::Y)
            && (1.0..=85.).contains(&self.angle.abs())
            && a.flow > 0.
            && a.brim != Brim::Off
            && (a.width > 0.
                || (a.brim != Brim::Inner && (self.leading_brim > 0. || self.extra_brim > 0.)))
    }
    pub fn open_y(self) -> bool {
        self.enabled && self.infinite_y
    }
    pub fn pose(self) -> Pose {
        let mut pose = Pose::default();
        if self.enabled
            && self.angle.abs() > EPSILON
            && let Some(i) = self.axis.index()
        {
            pose.object[i] = self.angle;
        }
        pose
    }
    /// Transform points expressed relative to the rotation origin.
    pub fn frame(self, max: Point) -> Frame {
        let angle = if self.decouple { self.tilt } else { self.angle };
        let (sin, cos) = angle.to_radians().sin_cos();
        let tilt = if self.enabled && angle.abs() > EPSILON && sin.abs() > EPSILON {
            match self.axis {
                Axis::X => Some((1, 1. / sin.abs(), cos / sin)),
                Axis::Y => Some((0, 1. / sin.abs(), -cos / sin)),
                _ => None,
            }
        } else {
            None
        };
        let rotation = self.axis.index().map(|k| {
            let (s, c) = crate::mesh::rotation(self.pose().object[k]);
            ((k + 1) % 3, (k + 2) % 3, s, c)
        });
        Frame {
            max,
            remap: if self.enabled {
                self.remap
            } else {
                Self::default().remap
            },
            tilt,
            rotation,
            world: [0.; 3],
            slice: [0.; 3],
            open_y: self.open_y(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Frame {
    max: Point,
    remap: [Remap; 3],
    rotation: Option<(usize, usize, f64, f64)>,
    tilt: Option<(usize, f64, f64)>,
    world: Point,
    slice: Point,
    pub(crate) open_y: bool,
}
impl Frame {
    // Mesh::oriented rotates around the 3D bounding-box center. Both
    // planners rebase their respective lowest vertex to height zero.
    pub(crate) fn placed(
        mut self,
        mesh: &Mesh,
        rotated: &Mesh,
        position: Point2,
        height: f64,
    ) -> Self {
        let center = mesh.xy_bounds(position).center();
        self.world = [center.x, center.y, height / 2.];
        self.slice = [
            center.x,
            center.y,
            height / 2. + mesh.base() - rotated.base(),
        ];
        self
    }
    pub(crate) fn model_height(&self) -> f64 {
        2. * self.world[2]
    }

    /// Intersect a rectangular purge prism with the actual cutting plane.
    /// The unscaled coordinate along the line is also its physical length.
    pub(crate) fn prism_span(&self, z: f64, axis: usize, bounds: [f64; 2], height: f64) -> f64 {
        let Some((i, j, s, c)) = self.rotation.filter(|(i, j, _, _)| *i == 2 || *j == 2) else {
            return if (0.0..=height).contains(&self.to_world([0., 0., z])[2]) {
                bounds[1] - bounds[0]
            } else {
                0.
            };
        };
        debug_assert!(i == axis || j == axis);
        let sin = if j == 2 { s } else { -s };
        let dz = z - self.slice[2];
        let mut lo = f64::NEG_INFINITY;
        let mut hi = f64::INFINITY;
        for (start, dir, min, max) in [
            (self.world[axis] + sin * dz, c, bounds[0], bounds[1]),
            (self.world[2] + c * dz, -sin, 0., height),
        ] {
            if dir.abs() < 1e-10 {
                if start < min || start > max {
                    return 0.;
                }
            } else {
                let (a, b) = ((min - start) / dir, (max - start) / dir);
                lo = lo.max(a.min(b));
                hi = hi.min(a.max(b));
            }
        }
        (hi - lo).max(0.)
    }
    /// Keep a positive preview Z when strips precede the first model layer.
    pub(crate) fn raise(&mut self, delta: f64) {
        self.slice[2] += delta;
    }

    pub(crate) fn floor(&self) -> Option<Floor> {
        let (i, j, s, c) = self.rotation?;
        if c.abs() <= EPSILON || (s / c).abs() < EPSILON {
            return None;
        }
        let (axis, shear) = if j == 2 {
            (i, s / c)
        } else if i == 2 {
            (j, -s / c)
        } else {
            return None;
        };
        Some(Floor {
            axis,
            shear,
            origin: self.slice[2] - self.world[2] / c - self.slice[axis] * shear,
        })
    }

    /// Distance from the lowest vertex to the inclined floor under the
    /// entire footprint, including Orca's 10 mm leading frame margin.
    /// The floor is affine along a single axis, so one of the opposite
    /// corners of the rotated bounds attains its minimum.
    pub(crate) fn lead(&self, mesh: &Mesh, position: Point2) -> f64 {
        let Some((i, j, s, c)) = self.rotation else {
            return 0.;
        };
        if (i != 2 && j != 2) || c.abs() <= EPSILON {
            return 0.;
        }
        let bounds = mesh.xy_bounds(position);
        let depth = [bounds.min(), bounds.max()]
            .into_iter()
            .map(|p| self.to_world([p.x, p.y, 0.])[2] / c)
            .fold(0., f64::max);
        depth + 10. * (s / c).abs()
    }

    pub fn to_world(&self, point: Point) -> Point {
        let mut p: Point = std::array::from_fn(|i| point[i] - self.slice[i]);
        if let Some((i, j, s, c)) = self.rotation {
            (p[i], p[j]) = (c * p[i] + s * p[j], c * p[j] - s * p[i]);
        }
        std::array::from_fn(|i| p[i] + self.world[i])
    }
    pub fn to_machine(&self, point: Point) -> Point {
        let world = self.to_world(point);
        let mut p = self.remap.map(|r| r.select(world, self.max));
        if let Some((i, scale, shear)) = self.tilt {
            p[2] += p[i] * shear;
            p[i] *= scale;
        }
        p
    }
}

/// Height of the belt is affine in exactly one slicer coordinate.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Floor {
    pub axis: usize,
    pub shear: f64,
    origin: f64,
}
impl Floor {
    pub fn cutoff(self, z: f64) -> f64 {
        (z - self.origin) / self.shear
    }
    pub fn z(self, u: f64) -> f64 {
        self.origin + self.shear * u
    }
    pub fn shifted(mut self, dz: f64) -> Self {
        self.origin += dz;
        self
    }
    pub fn point(self, u: f64, v: f64) -> Point2 {
        if self.axis == 0 { [u, v] } else { [v, u] }
    }
    pub fn along(self, c: geo::Coord) -> f64 {
        if self.axis == 0 { c.x } else { c.y }
    }
    // Use the region's bounds, including on beds with an open Y axis.
    pub fn clip(self, region: &geo::MultiPolygon, z_min: f64, z_max: f64) -> geo::MultiPolygon {
        use geo::{BooleanOps, BoundingRect, Rect};
        let Some(bounds) = region.bounding_rect() else {
            return geo::MultiPolygon::empty();
        };
        let lo = self.along(bounds.min());
        let hi = self.along(bounds.max());
        let (a, b) = (self.cutoff(z_min), self.cutoff(z_max));
        let (left, right) = (a.min(b).max(lo - 1.), a.max(b).min(hi + 1.));
        if left >= hi || right <= lo {
            return geo::MultiPolygon::empty();
        }
        if left <= lo && right >= hi {
            return region.clone();
        }
        let v = |p: geo::Coord| if self.axis == 0 { p.y } else { p.x };
        let mask = Rect::new(
            self.point(left, v(bounds.min()) - 1.),
            self.point(right, v(bounds.max()) + 1.),
        )
        .to_polygon();
        region.intersection(&mask)
    }
}
