//! Closed-form offsets for regular, convex cylinder sections.
use super::{Laps, Point2, Track, beads, length};
use geo::{Area, Centroid, IsConvex, Polygon};

// An inset of a regular polygon is a scaled copy. Check every vertex
// and edge so an eccentric arc, a flat or a notch stays on the general path.
fn regular(poly: &Polygon) -> Option<(Point2, f64)> {
    let ring = poly.exterior();
    if !poly.interiors().is_empty() || ring.0.len() < 17 || !ring.is_convex() {
        return None;
    }
    let c = poly.centroid()?;
    let center = c.0;
    let n = ring.0.len() - 1;
    let r = (ring.0[0] - center).x.hypot((ring.0[0] - center).y);
    let (sin, cos) = (std::f64::consts::PI / n as f64).sin_cos();
    let side = 2. * r * sin;
    let tolerance = 0.00005_f64.min(side * 0.001);
    for edge in ring.0.windows(2) {
        if (length(edge[0].into(), center.into()) - r).abs() > tolerance
            || (length(edge[0].into(), edge[1].into()) - side).abs() > tolerance
        {
            return None;
        }
    }
    Some((center.into(), r * cos))
}

// Sample the tangent and corner on each facet. As in Arachne's
// ExtrusionLine simplifier, bound the triangle height equivalent to the
// accumulated area cut from the arc, even across consecutive removals.
fn reduce(samples: &[Point2], center: Point2, scale: f64) -> Vec<Point2> {
    let map = |i: usize| {
        let v = samples[i % samples.len()];
        [center[0] + v[0] * scale, center[1] + v[1] * scale]
    };
    let mut a = map(0);
    let mut points = vec![a];
    let mut area = 0.;
    let mut b = map(1);
    for i in 2..=samples.len() {
        let c = map(i);
        let twice = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        area += twice;
        let chord = length(a, c);
        if points.len() + samples.len() - i < 3
            || chord == 0.
            || length(a, b) >= 0.5
            || area.abs() > 0.025 * chord
        {
            points.push(b);
            a = b;
            area = 0.;
        }
        b = c;
    }
    points.push(points[0]);
    points
}

impl Laps {
    pub(super) fn radial(
        &mut self,
        poly: &Polygon,
        pitch: f64,
        width: f64,
        nozzle: f64,
        limit: usize,
    ) -> Result<bool, String> {
        let Some((center, radius)) = regular(poly) else {
            return Ok(false);
        };
        // Arachne simplifies the physical outline before constructing
        // its medial axis. When alternate vertices can be removed, the
        // new facets have a smaller apothem even at the same outer radius.
        let vertices = &poly.exterior().0;
        let n = vertices.len() - 1;
        let alpha = std::f64::consts::PI / n as f64;
        let outer = (radius + 0.5 * pitch) / alpha.cos();
        let stride = if n >= 32
            && n.is_multiple_of(2)
            && 2. * outer * alpha.sin() < 0.5
            && outer * (1. - (2. * alpha).cos()) <= 0.025
        {
            2
        } else {
            1
        };
        let apothem = outer * (stride as f64 * alpha).cos();
        let span = 2. * apothem;
        let (count, core) = beads(span, pitch, width, nozzle, limit)?;
        let mut samples = Vec::with_capacity(2 * n / stride);
        for i in (0..n).step_by(stride) {
            let a = vertices[i] - center.into();
            let b = vertices[i + stride] - center.into();
            samples.push(((a + b) * 0.5).into());
            samples.push(b.into());
        }
        if poly.signed_area() > 0. {
            samples.reverse();
            samples.rotate_right(1);
        }
        let sample_apothem = radius * apothem / (radius + 0.5 * pitch);
        for i in 0..count {
            let offset = i as f64 * pitch;
            let spacing = if i + 1 == count && core.is_none() {
                span * 0.5 - offset
            } else {
                pitch
            };
            let scale = (span * 0.5 - offset - spacing * 0.5) / sample_apothem;
            let pts = reduce(&samples, center, scale);
            self.add(Track::uniform(pts, spacing + width - pitch), limit)?;
        }
        if let Some(spacing) = core {
            let dot = super::dot(center.into(), spacing, width - pitch);
            self.add(dot, limit)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::LineString;

    #[test]
    fn only_a_full_regular_outline_can_use_scaled_offsets() {
        let ring = |r: f64| {
            LineString::from(
                (0..32)
                    .map(|i| {
                        let (sin, cos) = (std::f64::consts::TAU * i as f64 / 32.).sin_cos();
                        [5. + r * cos, 7. + r * sin]
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let mut disk = Polygon::new(ring(4.), vec![]);
        assert!(regular(&disk).is_some());
        assert!(regular(&Polygon::new(ring(4.), vec![ring(1.)])).is_none());
        disk.exterior_mut(|edge| edge.0[3].x -= 0.02);
        assert!(regular(&disk).is_none());
    }
}
