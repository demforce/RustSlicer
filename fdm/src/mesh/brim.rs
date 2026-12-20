use super::{Mesh, Point, Pose, rotation};

pub(super) const LIMIT: usize = 4096;
pub(super) const INVALID: &str = "Dischi di adesione non validi o troppo numerosi.";

/// Manual mouse ear in source geometry coordinates, with physical radius in mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrimPoint {
    pub position: Point,
    pub radius: f64,
}

impl Mesh {
    pub fn brim_points(&self) -> &[BrimPoint] {
        &self.brim_points
    }

    pub fn set_brim_points(&mut self, points: Vec<BrimPoint>) -> Result<(), String> {
        Self::validate_brim_points(&points)?;
        self.brim_points = points;
        Ok(())
    }

    pub fn validate_brim_points(points: &[BrimPoint]) -> Result<(), String> {
        if points.len() > LIMIT
            || points.iter().any(|p| {
                !(0. < p.radius && p.radius <= 100. && p.position.iter().all(|v| v.abs() <= 1e6))
            })
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    pub(super) fn transform_brim(&self, transform: impl Fn(Point) -> Point) -> Vec<BrimPoint> {
        self.brim_points
            .iter()
            .map(|p| BrimPoint {
                position: transform(p.position),
                ..*p
            })
            .collect()
    }

    /// Convert edits in the oriented mesh back to the original object frame.
    /// Reverse the three rotations in Mesh::oriented about the same pivot.
    pub fn unpose_brim(&self, pose: Pose, points: &mut [BrimPoint]) {
        let [x, y, z] = pose.object;
        let (sx, cx) = rotation(x);
        let (sy, cy) = rotation(y);
        let (sz, cz) = rotation(z % 360. + pose.instance_z % 360.);
        let center = self.bounds.center();
        let mid = if x == 0. && y == 0. {
            0.
        } else {
            self.base + 0.5 * self.height()
        };
        for point in points {
            let [x, y, z] = point.position;
            let (x, y, z) = (x - center.x, y - center.y, z - mid);
            let (x, y) = (cz * x + sz * y, cz * y - sz * x);
            let (x, z) = (cy * x - sy * z, cy * z + sy * x);
            point.position = [
                x + center.x,
                cx * y + sx * z + center.y,
                cx * z - sx * y + mid,
            ];
        }
    }
}
