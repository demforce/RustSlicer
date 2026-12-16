use crate::{
    machine::Toolhead,
    mesh::{Point, Triangle},
};

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

// Half-space n · p <= d in the active nozzle's frame.
pub(super) type Plane = (Point, f64);

fn distance((n, d): Plane, p: Point) -> f64 {
    n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d
}

// In the moving frame the triangle sweeps a prism (possibly flat).
// Both obstacles extend upwards, so any intersection reaches a prism face.
// Clip all five faces, not just the two at the endpoints of the move.
pub(super) fn hit(tri: Triangle, path: [Point; 2], planes: &[Plane], contact: f64) -> bool {
    let [a, b, c] = tri.map(|p| sub(p, path[0]));
    let [d, e, f] = tri.map(|p| sub(p, path[1]));
    if planes
        .iter()
        .any(|&plane| [a, b, c, d, e, f].iter().all(|&p| distance(plane, p) > 0.))
    {
        return false;
    }
    let mut polygon = Vec::with_capacity(16);
    let mut next = Vec::with_capacity(16);
    for face in [
        &[a, b, c][..],
        &[d, e, f],
        &[a, b, e, d],
        &[b, c, f, e],
        &[c, a, d, f],
    ] {
        polygon.clear();
        polygon.extend_from_slice(face);
        for &plane in planes {
            let Some(mut start) = polygon.last().copied() else {
                break;
            };
            next.clear();
            for &end in &polygon {
                let (u, v) = (distance(plane, start), distance(plane, end));
                if (u <= 0.) != (v <= 0.) {
                    next.push(std::array::from_fn(|i| {
                        start[i] + (end[i] - start[i]) * (u / (u - v))
                    }));
                }
                if v <= 0. {
                    next.push(end);
                }
                start = end;
            }
            std::mem::swap(&mut polygon, &mut next);
        }
        if polygon
            .iter()
            .any(|p| contact == 0. || p[0].hypot(p[1]) > contact)
        {
            return true;
        }
    }
    false
}

#[derive(Debug)]
pub(crate) struct Conflict {
    pub layer: usize,
    pub segment: usize,
    pub face: usize,
    pub message: String,
}

struct Body {
    name: &'static str,
    planes: [Plane; 5],
    gap: f64,
}

pub(super) struct Envelope {
    bodies: Vec<Body>,
    cad_margin: Option<f64>,
    pub cone: Vec<Plane>,
    pub tip: f64,
    pub gap: f64,
    pub rod_gap: f64,
    flare: f64,
    body_extent: f64,
}

impl Envelope {
    // Conservative XY reach at a given height above the tip.
    pub fn reach(&self, rise: f64) -> f64 {
        let cone = self.tip + rise * self.flare;
        if rise >= self.rod_gap {
            f64::INFINITY
        } else if rise >= self.gap {
            self.body_extent.max(cone)
        } else {
            cone
        }
    }

    pub fn body_contact(
        &self,
        faces: &[Triangle],
        path: [Point; 2],
        rise: f64,
    ) -> Option<&'static str> {
        if rise < self.gap {
            return None;
        }
        if let Some(margin) = self.cad_margin {
            return super::cad_collision::contact(faces, path, margin);
        }
        self.bodies
            .iter()
            .find(|part| {
                rise >= part.gap && faces.iter().any(|&tri| hit(tri, path, &part.planes, 0.))
            })
            .map(|part| part.name)
    }

    pub fn new(head: Toolhead) -> Self {
        let mut gap = f64::INFINITY;
        let mut body_extent = 0_f64;
        let bodies = head
            .parts()
            .iter()
            .map(|p| {
                let bottom = p.min[2] - head.clearance;
                gap = gap.min(bottom);
                for j in 0..2 {
                    body_extent = body_extent.max(p.min[j].abs()).max(p.max[j].abs());
                }
                Body {
                    name: p.name,
                    gap: bottom,
                    planes: [
                        ([1., 0., 0.], p.max[0]),
                        ([-1., 0., 0.], -p.min[0]),
                        ([0., 1., 0.], p.max[1]),
                        ([0., -1., 0.], -p.min[1]),
                        ([0., 0., -1.], -bottom),
                    ],
                }
            })
            .collect();
        if head.cad {
            let (z, extent) = super::cad_collision::dimensions();
            gap = z - head.clearance;
            body_extent = extent;
        }
        // Circumscribed cone, capped at the CAD shaft radius.
        let tip = head.tip_diameter / 2.;
        let flare = (head.cone_deg / 2.).to_radians().tan();
        let mut cone = vec![([0., 0., -1.], 0.)];
        let sides = if head.cad { 32 } else { 8 };
        for i in 0..sides {
            let theta = i as f64 * std::f64::consts::TAU / sides as f64;
            if head.cad {
                cone.push((
                    [theta.cos(), theta.sin(), 0.],
                    tip + head.nozzle_height * flare,
                ));
            }
            cone.push(([theta.cos(), theta.sin(), -flare], tip));
        }

        Self {
            bodies,
            cad_margin: head.cad.then_some(head.clearance),
            cone,
            tip,
            gap,
            rod_gap: head.rod_height - head.clearance,
            flare,
            body_extent,
        }
    }
}

pub(super) fn check_paths(
    roof: &[Triangle],
    profile: &[[Point; 2]],
    head: Toolhead,
    count: usize,
    first: f64,
    width: f64,
) -> Result<Option<Conflict>, String> {
    if count == 1 {
        return Ok(None);
    }
    let envelope = Envelope::new(head);
    // At fixed XY every layer scales relief by i/(count-1). The largest
    // positive relative height occurs on the last layer, also for the
    // preceding surface (subtract one local step). Check that worst case.
    if profile.len().saturating_mul(roof.len()) > 30_000_000 {
        return Err("Troppi confronti per la verifica della testina.".into());
    }
    for (face, &tri) in roof.iter().enumerate() {
        let high = tri.iter().map(|p| p[2]).fold(0., f64::max);
        let previous = tri.map(|[x, y, z]| [x, y, z - (z - first) / (count - 1) as f64]);
        for (segment, &path) in profile.iter().enumerate() {
            let [a, b] = path;
            let rise = high - a[2].min(b[2]);
            if rise <= 0. {
                continue;
            }
            let conflict = if rise >= envelope.rod_gap {
                Some("traversa")
            } else if let Some(name) = envelope.body_contact(&[tri], path, rise) {
                Some(name)
            } else if hit(previous, path, &envelope.cone, 0.) {
                Some("ugello sullo strato precedente")
            } else if hit(tri, path, &envelope.cone, envelope.tip + width / 2.) {
                Some("ugello sullo strato corrente")
            } else {
                None
            };
            if let Some(part) = conflict {
                return Ok(Some(Conflict {
                    layer: count - 1,
                    segment,
                    face,
                    message: format!(
                        "Possibile collisione testina ({part}), strato {count}, da X{:.2} Y{:.2} Z{:.2} a X{:.2} Y{:.2} Z{:.2}.",
                        a[0], a[1], a[2], b[0], b[1], b[2]
                    ),
                }));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::BAMBU;

    #[test]
    fn swept_head_detects_mid_move_obstacle_and_respects_offset() {
        let roof = [[[4., 3., 3.], [6., 3., 3.], [5., 4., 3.]]];
        let path = [[[0., 0., 2.], [10., 0., 2.]]];
        let mut h = BAMBU[0].head;
        h.nozzle_height = 1.;
        h.radius = 2.;
        h.assembly = None; // exercise the generic square envelope
        assert!(
            check_paths(&roof, &path, h, 15, 0.2, 0.4)
                .unwrap()
                .is_none()
        );
        h.offset = [0., 1.5];
        let err = check_paths(&roof, &path, h, 15, 0.2, 0.4)
            .unwrap()
            .unwrap()
            .message;
        assert!(err.contains("testina"));
        h.offset = [0., -1.5];
        assert!(
            check_paths(&roof, &path, h, 15, 0.2, 0.4)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a1_duct_has_a_distinct_swept_volume() {
        let envelope = Envelope::new(BAMBU[0].head);
        let path = [[0., 0., 1.], [40., 0., 1.]];
        let obstacle = |y| [[[19., y, 7.], [21., y, 7.], [20., y + 0.5, 7.]]];
        assert_eq!(
            envelope.body_contact(&obstacle(-15.), path, 6.),
            Some("Convogliatore sinistro")
        );
        assert_eq!(envelope.body_contact(&obstacle(15.), path, 6.), None);
        assert_eq!(envelope.body_contact(&obstacle(-15.), path, 5.5), None);
    }

    #[test]
    fn previous_layer_has_no_contact_exemption() {
        let roof = [[[4., 0.1, 2.4], [6., 0.1, 2.4], [5., 0.2, 2.4]]];
        let path = [[[0., 0., 2.], [10., 0., 2.]]];
        let err = check_paths(&roof, &path, BAMBU[0].head, 12, 0.2, 0.4)
            .unwrap()
            .unwrap()
            .message;
        assert!(err.contains("precedente"));
    }

    #[test]
    fn current_layer_outside_contact_zone_is_checked() {
        let roof = [[[4., 0.55, 2.6], [6., 0.55, 2.6], [5., 0.6, 2.6]]];
        let path = [[[0., 0., 2.], [10., 0., 2.]]];
        let err = check_paths(&roof, &path, BAMBU[0].head, 13, 0.2, 0.4)
            .unwrap()
            .unwrap()
            .message;
        assert!(err.contains("corrente"), "{err}");
    }
}
