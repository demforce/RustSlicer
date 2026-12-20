//! Closed vertical prisms in model coordinates. A material keep-out remains
//! separate: it excludes deposition but is legal to cross on a travel move.
use super::{Bed, points};
use crate::job::gcode::RadiusArc;
use crate::mesh::{Mesh, Point};
use geo::{
    BooleanOps, BoundingRect, Coord, Distance, Euclidean, InteriorPoint, Intersects, Line,
    MultiPolygon, Polygon, Rect, Triangle, algorithm::bool_ops::unary_union,
};
use serde_json::Value;
use std::f64::consts::TAU;

const EPS: f64 = 1e-6;
#[derive(Clone, Debug)]
pub struct Collision {
    pub footprint: Polygon,
    pub bottom: f64,
    pub top: f64,
    pub(crate) bounds: Rect,
}

impl Collision {
    pub fn active(&self, lo: f64, hi: f64) -> bool {
        self.bottom <= hi.max(lo) + EPS && self.top >= lo.min(hi) - EPS
    }

    fn parse(spec: &str, height: f64) -> Result<Self, String> {
        let invalid = "Volume di collisione non valido. Usa Zmin..Zmax;XxY,XxY,XxY,…";
        let mut range = None;
        let mut area = None;
        for field in spec.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            if let Some((a, b)) = field.split_once("..") {
                if range.is_some() {
                    return Err(invalid.into());
                }
                let bound = |s: &str, default: f64| {
                    if s.trim().is_empty() {
                        Ok(default)
                    } else {
                        s.trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|v| v.is_finite())
                            .map(|v| v.clamp(0., height))
                            .ok_or(invalid)
                    }
                };
                range = Some((bound(a, 0.)?, bound(b, height)?));
            } else {
                if area.is_some() {
                    return Err(invalid.into());
                }
                let coords = match field.split_once('=') {
                    Some((name, rest))
                        if name.eq_ignore_ascii_case("points")
                            || name.eq_ignore_ascii_case("polygon") =>
                    {
                        rest
                    }
                    _ => field,
                };
                area = points("bed_exclude_volumes", &Value::String(coords.into()))?;
            }
        }
        let (bottom, top) = range.unwrap_or((0., height));
        if bottom >= top {
            return Err("Intervallo Z del volume di collisione vuoto o fuori dal piatto.".into());
        }
        let footprint = area.ok_or(invalid)?;
        let bounds = footprint.bounding_rect().unwrap();
        Ok(Self {
            footprint,
            bounds,
            bottom,
            top,
        })
    }

    pub(crate) fn hits(&self, line: &Line, radius: f64) -> bool {
        let margin = Coord {
            x: radius,
            y: radius,
        };
        Rect::new(self.bounds.min() - margin, self.bounds.max() + margin)
            .intersects(&line.bounding_rect())
            && (self.footprint.intersects(line)
                || radius > 0. && Euclidean.distance(line, &self.footprint) < radius)
    }

    // Both linear moves and helices interpolate Z uniformly.
    fn active_span(&self, from: Point, to: Point) -> Option<(f64, f64)> {
        if !self.active(from[2], to[2]) {
            return None;
        }
        let dz = to[2] - from[2];
        Some(if dz.abs() < EPS {
            (0., 1.)
        } else {
            let enter = (self.bottom - from[2]) / dz;
            let exit = (self.top - from[2]) / dz;
            (enter.min(exit).clamp(0., 1.), enter.max(exit).clamp(0., 1.))
        })
    }

    fn motion(&self, from: Point, to: Point) -> bool {
        let Some((a, b)) = self.active_span(from, to) else {
            return false;
        };
        let at = |t: f64| {
            [
                from[0] + t * (to[0] - from[0]),
                from[1] + t * (to[1] - from[1]),
            ]
        };
        self.hits(&Line::new(at(a), at(b)), 0.)
    }

    // A helix may clear the prism before reaching an edge. Clip its
    // angular interval first, including contacts at the two height caps.
    fn arc_motion(&self, from: Point, to: Point, arc: RadiusArc) -> bool {
        let Some((a, b)) = self.active_span(from, to) else {
            return false;
        };
        let [i, j] = arc.center;
        let radius = i.hypot(j);
        let initial = (-j).atan2(-i);
        let start = initial + a * arc.sweep;
        let sweep = (b - a) * arc.sweep.abs();
        for t in [a, b] {
            let p = if t == 0. {
                [from[0], from[1]]
            } else if t == 1. {
                [to[0], to[1]]
            } else {
                let (sin, cos) = (initial + t * arc.sweep).sin_cos();
                [from[0] + i + radius * cos, from[1] + j + radius * sin]
            };
            if self.hits(&Line::new(p, p), EPS) {
                return true;
            }
        }
        self.footprint.exterior().lines().any(|edge| {
            let dx = edge.dx();
            let dy = edge.dy();
            let len = dx.hypot(dy);
            if len == 0. {
                return false;
            }
            let (ux, uy) = (dx / len, dy / len);
            let x = edge.start.x - from[0] - i;
            let y = edge.start.y - from[1] - j;
            let along = -x * ux - y * uy;
            let distance = (x * uy - y * ux).abs();
            if distance > radius + EPS {
                return false;
            }
            let half = ((radius - distance).max(0.) * (radius + distance)).sqrt();
            [along - half, along + half].into_iter().any(|t| {
                if t < -EPS || t > len + EPS {
                    return false;
                }
                let angle = (y + uy * t).atan2(x + ux * t);
                let turn = ((angle - start) * arc.sweep.signum()).rem_euclid(TAU);
                turn <= sweep + EPS / radius
            })
        })
    }

    fn intersects(&self, mesh: &Mesh, offset: [f64; 2], lift: f64) -> bool {
        if !self.bounds.intersects(&mesh.xy_bounds(offset)) {
            return false;
        }
        let bottom = self.bottom - lift + mesh.base();
        let top = self.top - lift + mesh.base();
        let mut clipped = Vec::with_capacity(5);
        let mut scratch = Vec::with_capacity(5);
        for face in mesh.triangles() {
            if face.iter().all(|v| v[2] < bottom) || face.iter().all(|v| v[2] > top) {
                continue;
            }
            clipped.clear();
            clipped.extend(face.map(|[x, y, z]| [x + offset[0], y + offset[1], z]));
            for (height, lower) in [(bottom, true), (top, false)] {
                let inside = |p: Point| {
                    if lower {
                        p[2] >= height
                    } else {
                        p[2] <= height
                    }
                };
                let Some(mut a) = clipped.last().copied() else {
                    break;
                };
                scratch.clear();
                for &b in &clipped {
                    if inside(a) != inside(b) {
                        let t = (height - a[2]) / (b[2] - a[2]);
                        scratch.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), height]);
                    }
                    if inside(b) {
                        scratch.push(b);
                    }
                    a = b;
                }
                std::mem::swap(&mut clipped, &mut scratch);
            }
            // Vertical faces project to line segments. Test the edges
            // explicitly for zero-area projections.
            let xy = |p: Point| Coord { x: p[0], y: p[1] };
            for edge in clipped.get(1..).unwrap_or_default().windows(2) {
                let tri = Triangle::new(xy(clipped[0]), xy(edge[0]), xy(edge[1]));
                if self.bounds.intersects(&tri.bounding_rect()) {
                    let hit = if geo::Area::unsigned_area(&tri) < 1e-14 {
                        tri.to_lines().iter().any(|e| self.footprint.intersects(e))
                    } else {
                        self.footprint.intersects(&tri)
                    };
                    if hit {
                        return true;
                    }
                }
            }
        }
        // No face crosses the connected prism. Its interior can still lie
        // entirely in solid material. A single interior probe suffices.
        let Some(p) = self.footprint.interior_point() else {
            return false;
        };
        let probe = [p.x() - offset[0], p.y() - offset[1], bottom.midpoint(top)];
        inside_mesh(mesh, probe)
    }
}

fn inside_mesh(mesh: &Mesh, probe: Point) -> bool {
    // Winding by signed solid angle also handles nested shells and
    // projections through an edge or vertex. Each shell contributes 4π.
    let mut total = 0.;
    let dot = |a: Point, b: Point| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let norm = |a| dot(a, a).sqrt();
    for face in mesh.triangles() {
        let [a, b, c] = face.map(|p| std::array::from_fn(|i| p[i] - probe[i]));
        let triple = dot(
            a,
            [
                b[1] * c[2] - b[2] * c[1],
                b[2] * c[0] - b[0] * c[2],
                b[0] * c[1] - b[1] * c[0],
            ],
        );
        let (u, v, w) = (norm(a), norm(b), norm(c));
        total += triple.atan2(u * v * w + dot(a, b) * w + dot(b, c) * u + dot(c, a) * v);
    }
    ((total / TAU).round() as i64) & 1 != 0
}

impl Bed {
    pub fn collisions(&self) -> &[Collision] {
        &self.collisions
    }

    pub(crate) fn translate_collisions(&mut self, [x, y]: [f64; 2]) {
        use geo::Translate;
        if x != 0. || y != 0. {
            for prism in std::sync::Arc::make_mut(&mut self.collisions) {
                prism.footprint.translate_mut(x, y);
                prism.bounds = prism.footprint.bounding_rect().unwrap();
            }
        }
    }

    pub(crate) fn configure(
        &mut self,
        mode: &str,
        shared: &str,
        single: &str,
        height: f64,
    ) -> Result<(), String> {
        let specs = match mode {
            "shared" | "toolhead_offset" => shared, // one nozzle is its own reference
            "per_extruder" => single,
            _ => return Err("Modalità dei volumi di collisione non valida.".into()),
        };
        if specs.is_empty() {
            return Ok(());
        }
        if !height.is_finite() || height <= 0. {
            return Err("Altezza del piatto non valida per i volumi di collisione.".into());
        }
        let mut parts = vec![];
        let mut vertices = 0;
        for spec in specs
            .split(['|', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let prism = Collision::parse(spec, height)?;
            vertices += prism.footprint.exterior().0.len() - 1;
            if parts.len() >= 64 || vertices > 1024 {
                return Err("Troppi volumi o vertici di collisione.".into());
            }
            parts.push(prism);
        }
        if parts.is_empty() {
            return Err("Definizione dei volumi di collisione vuota.".into());
        }
        self.collisions = parts.into();
        Ok(())
    }

    pub(crate) fn check_collision_model(
        &self,
        mesh: &Mesh,
        offset: [f64; 2],
        lift: f64,
        extent: f64,
    ) -> Result<(), String> {
        for (i, c) in self.collisions.iter().enumerate() {
            if c.active(lift, lift + extent) && c.intersects(mesh, offset, lift) {
                return Err(format!(
                    "Il modello interseca il volume di collisione {}.",
                    i + 1
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn mask(&self, lo: f64, hi: f64) -> u64 {
        self.collisions
            .iter()
            .enumerate()
            .fold(0, |bits, (i, p)| bits | (u64::from(p.active(lo, hi)) << i))
    }

    pub(crate) fn obstacles(&self, mask: u64, clearance: f64) -> MultiPolygon {
        let union = unary_union(
            self.collisions
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, c)| &c.footprint),
        );
        crate::walls::inset(&union, -clearance)
    }

    pub(crate) fn clip<'a>(
        &self,
        area: &'a MultiPolygon,
        mask: u64,
        clearance: f64,
    ) -> std::borrow::Cow<'a, MultiPolygon> {
        if mask == 0 {
            std::borrow::Cow::Borrowed(area)
        } else {
            std::borrow::Cow::Owned(area.difference(&self.obstacles(mask, clearance)))
        }
    }

    // Check the actual rounded coordinates, including wipes, Z changes and
    // moves split by fan control. Arcs are admitted only when their entire
    // error envelope is clear of every collision footprint.
    pub(crate) fn verify(&self, offset: [f64; 2], code: &str) -> Result<(), String> {
        let mut pos = [0.; 3];
        let mut known = false;
        let mut relative = false;
        for (index, line) in code.lines().enumerate() {
            let mut words = line.split(';').next().unwrap().split_whitespace();
            let kind = match words.next() {
                Some(mode @ ("G90" | "G91")) => {
                    relative = mode == "G91";
                    continue;
                }
                Some(movement @ ("G0" | "G1" | "G2" | "G3")) => movement,
                _ => continue,
            };
            let mut radius = None;
            let mut center = [0.; 2];
            let mut end = pos;
            let mut xy = false;
            for word in words {
                if matches!(kind, "G2" | "G3")
                    && let Some(axis) = "IJ".find(word.as_bytes()[0] as char)
                {
                    center[axis] = word[1..]
                        .parse::<f64>()
                        .map_err(|_| "Centro non valido nel G-code.")?;
                    continue;
                }
                if matches!(kind, "G2" | "G3")
                    && let Some(r) = word.strip_prefix('R')
                {
                    radius = Some(
                        r.parse::<f64>()
                            .map_err(|_| "Raggio non valido nel G-code.")?,
                    );
                    continue;
                }
                let Some(axis) = "XYZ".find((word.as_bytes()[0] as char).to_ascii_uppercase())
                else {
                    continue;
                };
                xy |= axis != 2;
                end[axis] = word[1..]
                    .parse::<f64>()
                    .map_err(|_| "Posizione non valida nel G-code.")?;
                if relative {
                    end[axis] += pos[axis];
                } else if axis < 2 {
                    end[axis] += offset[axis];
                }
            }
            let start = if known { pos } else { end };
            let arc = if let Some(r) = radius {
                Some(
                    RadiusArc::new([end[0] - start[0], end[1] - start[1]], r, kind == "G3")
                        .ok_or("Arco di avvio non valido nel G-code.")?,
                )
            } else if !xy && center != [0.; 2] {
                if !known {
                    return Err("Posizione di partenza dell’elica sconosciuta.".into());
                }
                Some(RadiusArc {
                    center,
                    sweep: if kind == "G3" { TAU } else { -TAU },
                })
            } else {
                None
            };
            let conflict = if let Some(arc) = arc {
                self.collisions
                    .iter()
                    .position(|c| c.arc_motion(start, end, arc))
            } else if known && pos != end || !known && xy {
                self.collisions.iter().position(|c| c.motion(start, end))
            } else {
                None
            };
            if let Some(i) = conflict {
                return Err(format!(
                    "Movimento nella riga {} del G-code dentro il volume di collisione {}.",
                    index + 1,
                    i + 1
                ));
            }
            known |= xy;
            pos = end;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_turn_helix_clips_angle_to_collision_height() {
        let mut bed = Bed::default();
        let lift = "G1 X90 Y90 Z1\nG2 I10 J0 Z5 F600";
        // Clockwise from the left: Y=100 at Z=2, Y=80 at Z=4.
        for band in ["1.9..2.1", "1.99..2.01"] {
            bed.configure(
                "shared",
                &format!("{band};99x99,101x99,101x101,99x101"),
                "",
                100.,
            )
            .unwrap();
            assert!(bed.verify([0.; 2], lift).is_err());
            assert!(bed.verify([0.; 2], &lift.replace("G2", "G3")).is_ok());
            assert!(bed.verify([3., 0.], lift).is_ok());
            assert!(
                bed.verify([0.; 2], &lift.replace("G2", "G91\nG1 X3\nG90\nG2"))
                    .is_ok()
            );
            assert!(
                bed.verify([0.; 2], &lift.replace("G2 I10 J0", "G1"))
                    .is_ok()
            );
        }
        bed.configure("shared", "3..5;99x100,101x100,101x101,99x101", "", 100.)
            .unwrap();
        assert!(bed.verify([0.; 2], lift).is_ok());
        assert!(bed.verify([0.; 2], &lift.replace("G2", "G3")).is_err());
    }

    #[test]
    fn radius_purge_checks_the_sweep_not_its_chord() {
        let mut bed = Bed::default();
        bed.configure("shared", "0.5..1.1;99x89,101x89,101x90,99x90", "", 100.)
            .unwrap();
        let lower = "G0 X90 Y100 Z1\nG3 X110 Y100 R10 E3 F600";
        assert!(bed.verify([0.; 2], lower).is_err()); // tangent contact
        assert!(bed.verify([0.; 2], &lower.replace("G3", "G2")).is_ok());
        assert!(bed.verify([0.; 2], &lower.replace("Z1", "Z2")).is_ok());
        assert!(bed.verify([0., 1.], lower).is_ok());
        bed.configure("shared", "0..2;99x99,101x99,101x101,99x101", "", 100.)
            .unwrap();
        assert!(bed.verify([0.; 2], lower).is_ok());
        assert!(bed.verify([0.; 2], "G1 X90 Y100 Z1\nG1 X110").is_err());
    }

    #[test]
    fn formatted_moves_include_diagonals_vertical_transits_and_collinear_contacts() {
        let mut bed = Bed::default();
        bed.configure("shared", "0.5..1.1;97x90,103x90,103x110,97x110", "", 100.)
            .unwrap();
        let start = "G1 X94.8 Y94.8 Z1\n";
        // Same destination, but one raises the nozzle above the obstacle first.
        assert!(
            bed.verify([0.; 2], &format!("{start}G1 X105.2 Y105.2 Z1.2"))
                .is_err()
        );
        assert!(
            bed.verify([0.; 2], &format!("{start}G1 Z1.2\nG1 X105.2 Y105.2"))
                .is_ok()
        );
        assert!(bed.verify([0.; 2], "G1 X97 Y70 Z1\nG1 Y130").is_err());
        assert!(bed.verify([0.; 2], "G1 X100 Y100 Z0.2\nG1 Z1.5").is_err());
        assert!(bed.verify([0.; 2], "G1 X97 Y90 Z1.1").is_err());
        assert!(bed.verify([0.; 2], "G1 X96.999 Y70 Z1\nG1 Y130").is_ok());
    }
}
