//! All geometry is defined by standard 3MF transforms. Our optional hint
//! preserves the editable angles (including full turns) and XY offsets.
use super::{Document, Link, Matrix, Point, Pose, Triangle, rotation, settings::Roles};
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub pose: Pose,
    pub xy: [f64; 2],
}

impl Placement {
    pub fn parse(text: &str) -> Option<Self> {
        let mut fields = text.split_ascii_whitespace();
        let mut next = || fields.next()?.parse().ok();
        let pose = Pose {
            object: [next()?, next()?, next()?],
            instance_z: next()?,
        };
        let xy = [next()?, next()?];
        fields.next().is_none().then_some(Self { pose, xy })
    }

    pub fn matrices(self, faces: &[Triangle]) -> Option<(Matrix, Matrix)> {
        let Pose { object, instance_z } = self.pose;
        if faces.is_empty()
            || !object.into_iter().chain([instance_z]).all(f64::is_finite)
            || !self.xy.into_iter().all(|v| v.abs() <= 1e6)
        {
            return None;
        }
        let mut part = Matrix::xyz(object);
        let (s, c) = rotation(instance_z);
        let mut item = Matrix([[c, s, 0.], [-s, c, 0.], [0., 0., 1.], [0.; 3]]);
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut base = f64::INFINITY;
        for &p in faces.iter().flatten() {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
            base = base.min(part.apply(p)[2]);
        }
        let center: Point = std::array::from_fn(|i| lo[i].midpoint(hi[i]));
        let origin = part.apply(center);
        // Rotate around the source center. Drop only the body to the bed,
        // even when a modifier reaches below its lowest point.
        part.0[3] = [center[0] - origin[0], center[1] - origin[1], -base];
        let pivot = item.apply(center);
        for i in 0..2 {
            item.0[3][i] = self.xy[i] + (center[i] - pivot[i]);
        }
        Some((part, item))
    }
}

impl Document {
    /// An editor may preserve the hint but change the model. Only restore
    /// controls when every transform still agrees with the actual geometry.
    pub fn restore(&mut self, item: &Link, file: &str, roles: &Roles) -> Option<Placement> {
        let hint = self.hint?;
        if item.file != file {
            return None;
        }
        let assembly = self.objects.get(&item.object)?;
        let body = assembly.children.first()?;
        let faces = &self.objects.get(&body.object)?.faces;
        let (part, build) = hint.matrices(faces)?;
        let agrees = |a: Matrix, b: Matrix| {
            a.0.iter()
                .flatten()
                .zip(b.0.iter().flatten())
                .all(|(a, b)| (a - b).abs() <= 1e-12 * a.abs().max(1.))
        };
        if !agrees(build, item.transform)
            || assembly.children.iter().enumerate().any(|(i, link)| {
                link.file != file
                    || !agrees(part, link.transform)
                    || self
                        .objects
                        .get(&link.object)
                        .is_none_or(|p| !p.children.is_empty())
                    || roles.get(&link.object).is_some_and(Option::is_some) != (i != 0)
            })
        {
            return None;
        }
        let assembly = Rc::get_mut(self.objects.get_mut(&item.object)?)?;
        for link in &mut assembly.children {
            link.transform = Matrix::ID;
        }
        Some(hint)
    }
}

impl Matrix {
    pub fn xyz(angles: Point) -> Self {
        let [(sx, cx), (sy, cy), (sz, cz)] = angles.map(rotation);
        Matrix([
            [cy * cz, cy * sz, -sy],
            [sx * sy * cz - cx * sz, sx * sy * sz + cx * cz, sx * cy],
            [cx * sy * cz + sx * sz, cx * sy * sz - sx * cz, cx * cy],
            [0.; 3],
        ])
    }
}

impl Document {
    /// OrcaSlicer recenters each mesh on save and puts its common rigid
    /// rotation on the components. Retain the rotation in the pose so a
    /// tilted seam box stays axis-aligned in the editable source mesh.
    pub fn common_rotation(&mut self, item: &Link, file: &str) -> Option<Point> {
        if item.file != file {
            return None;
        }
        let assembly = Rc::get_mut(self.objects.get_mut(&item.object)?)?;
        let [a, b, c, _] = assembly.children.first()?.transform.0;
        let cos_y = a[0].hypot(a[1]);
        let (x, z) = if cos_y < 1e-10 {
            (0., (-b[0]).atan2(b[1]))
        } else {
            (b[2].atan2(c[2]), a[1].atan2(a[0]))
        };
        let angles = [x, (-a[2]).atan2(cos_y), z].map(f64::to_degrees);
        let frame = Matrix::xyz(angles);
        // Reject shear, different part angles, scaling or reflection. Allow
        // rounding of the 9 significant figures in Orca's component matrix.
        if frame.0 == Matrix::ID.0
            || assembly.children.iter().any(|link| {
                frame.0[..3]
                    .iter()
                    .flatten()
                    .zip(link.transform.0[..3].iter().flatten())
                    .any(|(x, y)| (x - y).abs() > 2e-8)
            })
        {
            return None;
        }
        for link in &mut assembly.children {
            let [u, v, w] = link.transform.0[3];
            link.transform = Matrix::ID;
            link.transform.0[3] = std::array::from_fn(|i| {
                let [x, y, z] = frame.0[i];
                u * x + v * y + w * z
            });
        }
        Some(angles)
    }
}
