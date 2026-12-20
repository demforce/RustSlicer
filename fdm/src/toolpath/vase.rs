//! Turn the untrimmed outer loop into one continuous helix. The XY
//! projection always uses the previous *unsmoothed* contour, so deviations
//! don't accumulate when the wall slopes for many consecutive layers.
use super::{Band, Paths, Process, Region, Role, Track, length, mix, seams};
use crate::{
    adhesion::Brim,
    job::PrintLayer,
    profile::Motion,
    slice::{Planes, Point2},
    vase::{Ramp, Vase},
};
use geo::{Area, MultiPolygon, Polygon};
use rstar::{RTree, primitives::Line};

pub(crate) fn largest(region: Region) -> Result<Region, String> {
    let exterior = region
        .0
        .into_iter()
        .map(|p| Polygon::new(p.into_inner().0, vec![]))
        .max_by(|a, b| a.unsigned_area().total_cmp(&b.unsigned_area()))
        .ok_or("Vaso senza contorno.")?;
    Ok(MultiPolygon(vec![exterior]))
}

pub(crate) struct Plan {
    pub first: usize,
    pub rim: Option<PrintLayer>,
    options: Vase,
    relative: bool,
    minimum: f64,
    previous: RTree<Line<Point2>>,
}

impl Plan {
    pub fn new(planes: &Planes, p: Process, motion: &Motion) -> Self {
        let adhesion = motion.adhesion;
        let mut first = usize::MAX;
        if motion.vase.enabled {
            first = p
                .bottom
                .max(usize::from(adhesion.height))
                .max(adhesion.skirt_layers())
                .max(usize::from(adhesion.brim != Brim::Off));
            while first < planes.len() && planes.top(first) + 1e-6 < motion.surface.bottom.thickness
            {
                first += 1;
            }
        }
        Self {
            first,
            rim: None,
            options: motion.vase,
            relative: motion.gcode.relative,
            minimum: (2. * motion.dimensions.slicing.resolution).max(1e-6),
            previous: RTree::new(),
        }
    }

    fn interpolate(&self, p: Point2, progress: f64, radius: f64) -> Option<Point2> {
        if let Some(line) = self.previous.nearest_neighbor(&p) {
            let near = line.nearest_point(&p);
            if length(p, near) < radius {
                return Some(if progress == 1. {
                    p
                } else {
                    mix(near, p, progress)
                });
            }
        }
        None
    }

    pub fn turn(&mut self, paths: &mut Paths, band: &Band, last: bool) -> Result<(), String> {
        let opts = band.section.options;
        let start = band.index == self.first;
        let area = |ring: &Track| {
            ring.points
                .windows(2)
                .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
                .sum::<f64>()
                .abs()
        };
        let mut path = band
            .section
            .walls
            .first()
            .into_iter()
            .flatten()
            .filter(|t| t.closed() && !t.is_hole())
            .max_by(|a, b| area(a).total_cmp(&area(b)))
            .cloned()
            .ok_or_else(|| {
                format!(
                    "Strato {} senza un anello chiuso per il vaso.",
                    band.index + 1
                )
            })?;
        // Classic miter offsets may include redundant tangent points.
        // They would otherwise add artificial steps to the flow ramp.
        if path.widths.iter().all(|w| *w == path.widths[0]) {
            let mut contour = geo::LineString::from(path.points);
            crate::dimensions::clean_ring(&mut contour);
            path = Track::uniform(
                contour.0.into_iter().map(Into::into).collect(),
                path.widths[0],
            );
        }
        if opts.clockwise {
            path.reverse();
        }
        let seam = seams::project(&path, paths.last);
        let index = seam.insert(&mut path);
        path.points.pop();
        path.points.rotate_left(index);
        path.points.push(path.points[0]);
        path.widths.rotate_left(index);

        // A base can finish in its centre or on a separate island. Position
        // once before the ramp rather than extruding a chord across the void.
        if start && (band.index == 0 || length(paths.last, seam.point) > opts.nozzle) {
            paths.push(seam.point, Role::Travel)?;
        }
        let total = path.length();
        let radius = if self.options.smooth {
            self.options.distance.resolve(opts.nozzle)
        } else {
            0.
        };
        let mut previous = 0.;
        let mut distance = 0.;
        let mut source = path.points[0];
        let mut endpoints = Vec::new();
        let finishing = last && !start && self.relative;
        for (i, pair) in path.points.windows(2).enumerate() {
            let p = pair[1];
            distance += length(pair[0], p);
            let final_point = i + 1 == path.widths.len();
            if !final_point && (length(source, p) < self.minimum || total - distance < self.minimum)
            {
                continue;
            }
            let fraction = if final_point {
                1.
            } else {
                (distance / total).min(1.)
            };
            let smoothed = self.interpolate(p, fraction, radius);
            let target = smoothed.unwrap_or(p);
            let actual = length(paths.last, target);
            if !final_point && actual < self.minimum {
                continue;
            }
            let flow = if start && self.relative {
                self.options.start + (1. - self.options.start) * fraction
            } else {
                1.
            };
            let count = paths.moves.len();
            paths.push(target, Role::OuterWall)?;
            if let Some(m) = paths.moves.get_mut(count) {
                m.width = path.widths[i];
                m.material_right = opts.clockwise;
                // The first point may blend in from the base. Keep its E
                // tied to the designed wall just as on unsmoothed turns.
                let correction = if smoothed.is_some() {
                    1.
                } else {
                    length(source, p) / actual
                };
                m.spiral = Some(Ramp {
                    from: previous as f32,
                    to: fraction as f32,
                    flow: (flow * correction) as f32,
                });
                previous = fraction;
                if finishing || radius > 0. {
                    endpoints.push((p, m.width, fraction));
                }
                source = p;
            }
        }
        if previous != 1. || paths.moves.iter().filter(|m| m.extrude).count() < 3 {
            return Err(format!(
                "Strato {} troppo corto per il vaso.",
                band.index + 1
            ));
        }
        if finishing {
            // The final transition repeats the designed loop at constant Z.
            let turn = std::mem::take(&mut paths.moves);
            for (p, width, fraction) in endpoints {
                let count = paths.moves.len();
                paths.push(p, Role::OuterWall)?;
                if let Some(m) = paths.moves.get_mut(count) {
                    m.width = width;
                    m.material_right = opts.clockwise;
                    m.spiral = Some(Ramp {
                        from: 1.,
                        to: 1.,
                        flow: (1. - fraction * (1. - self.options.finish)) as f32,
                    });
                }
            }
            self.rim = Some(PrintLayer::from_paths(band.top, band.thickness, paths)?);
            paths.moves = turn;
        } else if radius > 0. && !last {
            self.previous = RTree::bulk_load(
                endpoints
                    .windows(2)
                    .map(|w| Line::new(w[0].0, w[1].0))
                    .collect(),
            );
        }
        Ok(())
    }
}
