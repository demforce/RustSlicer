//! Typed, absolute XYZ trajectories. Filament is relative in mm, distances in
//! mm, rates in mm/s. Serialization and machine commands live in the driver.
use super::{Job, PrintLayer};
use crate::mesh::Point;

impl PrintLayer {
    // Closed outlines precede open infill strokes. Count closed chains,
    // including those split into multiple segments at roof triangle edges.
    pub(super) fn wall_deposits(&self) -> usize {
        self.moves
            .split(|m| !m.extrude)
            .filter(|s| !s.is_empty())
            .take_while(|s| s[0].from == s[s.len() - 1].to)
            .map(<[_]>::len)
            .sum()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Travel,
    Deposit { height: f64 },
    Retract,
    Prime,
}

#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub from: Point,
    pub to: Point,
    pub layer: usize,
    pub motion: Motion,
}
impl Segment {
    pub fn xy(&self) -> f64 {
        (self.to[0] - self.from[0]).hypot(self.to[1] - self.from[1])
    }
    pub fn length(&self) -> f64 {
        self.xy().hypot(self.to[2] - self.from[2])
    }
}

// Only adjacent antiparallel strokes on the ±45° raster. The distance
// between centre lines is the change in (x+y)/sqrt(2). Their endpoints
// can straddle a corner, so both X and Y may increase on a short link.
pub(super) fn diagonal_link(points: [[f64; 2]; 4], width: f64, threshold: f64) -> bool {
    let [a, b, _, _] = points;
    let [a, b, c, d] = if (b[0] - a[0]) * (b[1] - a[1]) > 0. {
        points.map(|[x, y]| [-x, y])
    } else {
        points
    };
    let diagonal = |p: [f64; 2], q: [f64; 2]| {
        (q[0] - p[0] + q[1] - p[1]).abs() <= 0.000002 && (q[0] - p[0]) * (q[1] - p[1]) < 0.
    };
    let dx = c[0] - b[0];
    let dy = c[1] - b[1];
    dx >= 0.
        && dy >= 0.
        && dx + dy > 0.
        && dx + dy <= std::f64::consts::SQRT_2 * width + 0.000002
        && dx.hypot(dy) < threshold
        && diagonal(a, b)
        && diagonal(c, d)
        && (b[0] - a[0]) * (d[0] - c[0]) < 0.
}

/// A continuous polyline, including stationary extruder commands.
/// Layer changes, walls and crossings over holes always use retraction.
pub struct Trajectory {
    pub segments: Vec<Segment>,
    cursor: Point,
    layer: usize,
}
impl Trajectory {
    pub fn new(start: Point) -> Result<Self, String> {
        if !start.iter().all(|v| v.is_finite()) {
            return Err("Origine XYZ non valida.".into());
        }
        Ok(Self {
            segments: Vec::new(),
            cursor: start,
            layer: 0,
        })
    }
    pub fn push(&mut self, to: Point, motion: Motion) -> Result<(), String> {
        let line = Segment {
            from: self.cursor,
            to,
            layer: self.layer,
            motion,
        };
        let valid = match motion {
            Motion::Deposit { height } => height.is_finite() && height > 0. && line.xy() > 1e-6,
            Motion::Travel => line.length() > 1e-6,
            Motion::Retract | Motion::Prime => to == self.cursor,
        };
        if !valid || !to.iter().all(|v| v.is_finite()) || self.segments.len() >= super::MAX_MOVES {
            return Err("Percorso XYZ non valido o troppo lungo.".into());
        }
        self.segments.push(line);
        self.cursor = to;
        Ok(())
    }
    fn travel(&mut self, to: Point) -> Result<(), String> {
        if to != self.cursor {
            self.push(to, Motion::Travel)?;
        }
        Ok(())
    }
    pub(super) fn from_job(
        job: &Job,
        start: Point,
        hop: f64,
        minimum_travel: f64,
    ) -> Result<Self, String> {
        let mut path = Self::new(start)?;
        for (i, l) in job.layers.iter().enumerate() {
            path.layer = i;
            let mut first = true;
            let top = l
                .moves
                .iter()
                .filter(|m| m.extrude)
                .map(|m| m.from_z.max(m.to_z))
                .fold(0., f64::max);
            let walls = l.wall_deposits();
            for (index, m) in l.moves.iter().filter(|m| m.extrude).enumerate() {
                let a = [m.from[0], m.from[1], m.from_z];
                if first || path.cursor != a {
                    let [x, y, z] = path.cursor;
                    let dy = a[1] - y;
                    let horizontal = index > walls
                        && !first
                        && x == a[0]
                        && dy > 0.
                        && dy <= job.width + 1e-8
                        && dy < minimum_travel
                        && m.from[1] == m.to[1]
                        && path.segments.last().is_some_and(|prev| {
                            prev.from[1] == prev.to[1]
                                && (prev.to[0] - prev.from[0]) * (m.to[0] - m.from[0]) < 0.
                        });
                    let diagonal = index > walls
                        && !first
                        && path.segments.last().is_some_and(|prev| {
                            matches!(prev.motion, Motion::Deposit { .. })
                                && diagonal_link(
                                    [[prev.from[0], prev.from[1]], [x, y], m.from, m.to],
                                    job.width,
                                    minimum_travel,
                                )
                        });
                    let adjacent = horizontal || diagonal;
                    if !adjacent {
                        path.push(path.cursor, Motion::Retract)?;
                    }
                    // Direct lateral links only on a planar layer. Across
                    // slopes keep the lift even on an unretracted short link.
                    if !horizontal || l.max_slope_deg > 0. {
                        let up = (z + hop).max(l.z).max(a[2] + hop).max(top + hop);
                        path.travel([x, y, up])?;
                        path.travel([a[0], a[1], up])?;
                    }
                    path.travel(a)?;
                    if !adjacent {
                        path.push(a, Motion::Prime)?;
                    }
                }
                first = false;
                path.push(
                    [m.to[0], m.to[1], m.to_z],
                    Motion::Deposit {
                        height: m.thickness,
                    },
                )?;
            }
            if first {
                return Err("Strato senza materiale.".into());
            }
            // Keep the lift in the following layer so the departure rule in
            // the progressive collision checker is the same as for slicing.
            if i + 1 == job.layers.len() {
                path.push(path.cursor, Motion::Retract)?;
                let [x, y, z] = path.cursor;
                path.travel([x, y, z + hop])?;
            }
        }
        Ok(path)
    }
}

/// Vertical thickness integrates the volume between two height fields.
/// Spatial length assumes the same section normal to the 3D tangent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Extrusion {
    #[default]
    Projected,
    Spatial,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Volumes {
    pub projected: f64,
    pub spatial: f64,
}
impl Volumes {
    pub fn selected(self, mode: Extrusion) -> f64 {
        match mode {
            Extrusion::Projected => self.projected,
            Extrusion::Spatial => self.spatial,
        }
    }
}
impl Segment {
    pub fn volumes(&self, width: f64, ratio: f64) -> Volumes {
        let Motion::Deposit { height } = self.motion else {
            return Volumes::default();
        };
        let area = width * height * ratio;
        Volumes {
            projected: self.xy() * area,
            spatial: self.length() * area,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub speed: [f64; 4],
    pub accel: [f64; 4],
    pub volumetric: f64,
    pub filament_area: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct Timed {
    pub line: Segment,
    pub e: f64,
    pub feed: u32,
    pub acceleration: u32,
}
impl Timed {
    pub fn seconds(&self) -> f64 {
        let length = self.line.length();
        (if length > 0. { length } else { self.e.abs() }) * 60. / self.feed as f64
    }
}
impl Limits {
    pub fn plan(&self, line: Segment, e: f64, requested: f64, accel: f64) -> Result<Timed, String> {
        let d = line.length();
        let length = if d > 0. { d } else { e.abs() };
        if !length.is_finite()
            || length <= 0.
            || !e.is_finite()
            || self
                .speed
                .into_iter()
                .chain(self.accel)
                .chain([requested, accel, self.volumetric, self.filament_area])
                .any(|v| !v.is_finite() || v <= 0.)
        {
            return Err("Limiti di movimento non validi.".into());
        }
        let mut speed = requested;
        let mut acceleration = accel;
        for axis in 0..4 {
            let component = if axis == 3 {
                e.abs()
            } else {
                (line.to[axis] - line.from[axis]).abs()
            };
            if component > 0. {
                speed = speed.min(self.speed[axis] * (length / component));
                acceleration = acceleration.min(self.accel[axis] * (length / component));
            }
        }
        if d > 0. && e > 0. {
            speed = speed.min(self.volumetric * d / (e * self.filament_area));
        }
        let feed = (speed * 60.).floor() as u32;
        let acceleration = acceleration.floor() as u32;
        if feed == 0 || acceleration == 0 {
            return Err("Avanzamento o accelerazione nulli.".into());
        }
        Ok(Timed {
            line,
            e,
            feed,
            acceleration,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_diagonal_links_must_be_adjacent_and_opposite() {
        let ok = |c, d| diagonal_link([[1., 2.], [2., 1.], c, d], 0.4, 1.);
        assert!(ok([2., 1.56], [1., 2.56]));
        assert!(ok([2.28, 1.28], [1.28, 2.28]));
        assert!(!ok([2., 1.57], [1., 2.57]));
        assert!(!ok([2., 1.56], [3., 0.56]));
        assert!(!ok([2., 1.56], [1., 2.5]));
        assert!(!ok([2., 0.99], [1., 1.99]));
    }

    #[test]
    fn diagonal_flow_and_limits() {
        let mut t = Trajectory::new([1., 2., 3.]).unwrap();
        t.push([4., 6., 15.], Motion::Deposit { height: 0.2 })
            .unwrap();
        let line = t.segments[0];
        let v = line.volumes(0.4, 1.);
        assert!((v.projected - 0.4).abs() < 1e-10 && (v.spatial - 1.04).abs() < 1e-10);
        let mut limits = Limits {
            speed: [500., 500., 12., 30.],
            accel: [6000., 6000., 120., 5000.],
            volumetric: 20.,
            filament_area: 2.,
        };
        let m = limits.plan(line, 1., 200., 2000.).unwrap();
        assert_eq!((m.feed, m.acceleration), (780, 130));
        limits.volumetric = 1.;
        assert_eq!(limits.plan(line, 1., 200., 2000.).unwrap().feed, 390);
        assert!(
            t.push([4., 6., 16.], Motion::Deposit { height: 0.2 })
                .is_err()
        );
    }
}
