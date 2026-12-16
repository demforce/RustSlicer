use crate::{
    machine::{Part, Toolhead},
    mesh::{Point, Triangle},
    slice::Point2,
};

/// Inclination of one roof triangle, and the most restrictive clearance in
/// its uphill direction. Reversing travel does not rotate a three-axis head.
#[derive(Clone, Copy, Debug)]
pub struct LocalSlope {
    pub center: Point,
    pub uphill: Point2,
    pub angle: f64,
    pub limit: f64,
    pub component: &'static str,
}

fn dot(a: Point2, b: Point2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn diff(a: Point, b: Point) -> Point2 {
    [a[0] - b[0], a[1] - b[1]]
}

// All possible displacements from a nozzle point on this triangle to
// another point on the same triangle form the convex hexagon T - T.
// Clip to the component's footprint before measuring the uphill run.
fn run(displacements: &[Point2; 6], part: &Part, uphill: Point2) -> f64 {
    let mut poly = displacements.to_vec();
    let mut next = Vec::with_capacity(10);
    for j in 0..2 {
        for (bound, sign) in [(part.min[j], -1.), (part.max[j], 1.)] {
            let Some(mut a) = poly.last().copied() else {
                return 0.;
            };
            next.clear();
            for &b in &poly {
                let inside_a = (a[j] - bound) * sign <= 0.;
                let inside_b = (b[j] - bound) * sign <= 0.;
                if inside_a != inside_b {
                    let t = (bound - a[j]) / (b[j] - a[j]);
                    next.push(std::array::from_fn(|k| a[k] + t * (b[k] - a[k])));
                }
                if inside_b {
                    next.push(b);
                }
                a = b;
            }
            std::mem::swap(&mut poly, &mut next);
        }
    }
    poly.into_iter().map(|p| dot(p, uphill)).fold(0., f64::max)
}

pub(super) fn analyze(
    [a, b, c]: Triangle,
    head: &Toolhead,
    parts: &[Part],
) -> Result<LocalSlope, String> {
    let [x, y] = diff(b, a);
    let [u, v] = diff(c, a);
    let det = x * v - y * u;
    let (h, k) = (b[2] - a[2], c[2] - a[2]);
    let grad = [(v * h - y * k) / det, (x * k - u * h) / det];
    let norm = grad[0].hypot(grad[1]);
    if det <= 0. || !norm.is_finite() {
        return Err("Triangolo superiore degenere.".into());
    }
    let mut result = LocalSlope {
        center: std::array::from_fn(|j| (a[j] + b[j] + c[j]) / 3.),
        uphill: if norm > 0. {
            grad.map(|g| g / norm)
        } else {
            [0.; 2]
        },
        angle: norm.atan().to_degrees(),
        limit: head.slope_limit(),
        component: "ugello",
    };
    if norm == 0. {
        return Ok(result);
    }
    let d = [
        diff(a, b),
        diff(a, c),
        diff(b, c),
        diff(b, a),
        diff(c, a),
        diff(c, b),
    ];
    let span = d.iter().map(|&p| dot(p, result.uphill)).fold(0., f64::max);
    let mut restrict = |gap: f64, distance: f64, name: &'static str| {
        let angle = (gap - head.clearance).atan2(distance).to_degrees();
        if angle < result.limit {
            result.limit = angle;
            result.component = name;
        }
    };
    restrict(head.rod_height, span, "traversa");
    for part in parts {
        restrict(part.min[2], run(&d, part, result.uphill), part.name);
    }
    if head.cad {
        super::cad_collision::restrict(&mut result, &d, head.clearance);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::BAMBU;
    #[test]
    fn finite_surface_and_signed_direction_change_the_limiting_part() {
        let h = BAMBU[0].head;
        let parts = h.parts();
        let limit = |span: f64, sx: f64, sy: f64| {
            analyze(
                [
                    [0., 0., 12.],
                    [span, 0., 12. + sx * span],
                    [0., span, 12. + sy * span],
                ],
                &h,
                &parts,
            )
            .unwrap()
        };
        let front = limit(50., 0., -0.1);
        let back = limit(50., 0., 0.1);
        assert!(front.component.contains("Convogliatore"));
        assert!(front.limit < back.limit);
        assert_eq!(limit(4., 0., -0.1).limit, h.slope_limit());
        assert!(limit(50., 0.1, 0.).limit < front.limit);
    }

    #[test]
    fn cad_reference_ramps_match_step_and_respect_finite_span() {
        let mut h = BAMBU[0].with_cad(true).unwrap().head;
        h.clearance = 0.2;
        h.rod_height = 100.; // isolate the head from the separate gantry estimate
        let check = |span: f64, x: f64, y: f64| {
            analyze(
                [
                    [0., 0., 20.],
                    [span, 0., 20. + span * x],
                    [0., span, 20. + span * y],
                ],
                &h,
                &[],
            )
            .unwrap()
        };
        for (x, y, expected) in [
            (0., 0.1, 4.244),
            (0., -0.1, 17.9707),
            (0.1, 0., 11.0236),
            (-0.1, 0., 11.0236),
        ] {
            let l = check(120., x, y);
            assert!((l.limit - expected).abs() < 0.02, "{l:?}");
            assert!(l.component.contains("23"));
        }
        assert_eq!(check(4., 0., 0.1).limit, h.slope_limit());
        for (azimuth, expected) in [
            (45_f64, 5.181),
            (135., 5.181),
            (225., 10.6236),
            (315., 10.6237),
        ] {
            let a = azimuth.to_radians();
            let l = check(120., 0.1 * a.cos(), 0.1 * a.sin());
            assert!((l.limit - expected).abs() < 0.02, "{l:?}");
        }
        let local = check(40., 0., 0.1);
        assert!(local.limit > 7. && local.limit < 8., "{local:?}");
    }
}
