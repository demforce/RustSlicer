//! Add plate adhesion before the already planned object and support paths.
//! Accumulate a running hull so a tall draft shield needs no slice history.
pub(crate) mod belt;
mod brim;
mod painted;
use super::{Band, EPS, LIMIT, Paths, Region, Track, length, mix, supports, walls};
use crate::{
    adhesion::{Adhesion, Brim},
    bed::BedMesh,
    job::{Moves, PrintLayer, Role, Settings, bead_pitch},
    profile::Motion,
    slice::Point2,
    walls::WallSettings,
};
use geo::{
    BooleanOps, BoundingRect, Buffer, ConvexHull, Coord, Distance, Euclidean, LineString,
    MultiPoint, Point, Polygon,
    algorithm::buffer::{BufferStyle, LineJoin},
};

#[derive(Default)]
pub(crate) struct Footprint {
    depth: usize,
    discs: Vec<painted::Disc>,
    model: Option<Region>,
    supports: Option<Region>,
    hull: Vec<Coord>,
}

impl Footprint {
    pub fn new(motion: &Motion, mesh: &crate::mesh::Mesh, [dx, dy]: Point2) -> Self {
        let mut discs = vec![];
        if motion.adhesion.brim == Brim::Painted {
            for p in mesh.brim_points() {
                let [x, y, z] = p.position;
                if z <= mesh.base() + 1e-6 {
                    discs.push((Point::new(x + dx, y + dy), p.radius));
                }
            }
        }
        Self {
            discs,
            // Print::has_skirt uses the height even with zero actual loops.
            depth: if motion.probing.enabled {
                motion
                    .adhesion
                    .skirt_layers()
                    .max(usize::from(motion.adhesion.height))
                    .max(1)
            } else {
                motion.adhesion.skirt_layers()
            },
            ..Self::default()
        }
    }

    fn include(&mut self, points: impl Iterator<Item = Coord>) {
        let cloud: MultiPoint = self.hull.drain(..).chain(points).map(Point).collect();
        self.hull = cloud.convex_hull().into_inner().0.0;
    }

    pub fn observe(&mut self, band: &Band, a: Adhesion, raised: bool, follow_brim: bool) {
        let material = band.section.outline();
        if band.index == 0 && !raised && a.brim != Brim::Off && a.flow > 0. {
            if follow_brim && band.section.before_foot.is_some() && !self.discs.is_empty() {
                painted::project(&mut self.discs, material, &band.section.material);
            }
            self.model = Some(if follow_brim {
                band.section.material.clone()
            } else {
                material.clone()
            });
        }
        if band.index < self.depth {
            self.include(material.iter().flat_map(|p| p.exterior().0.iter().copied()));
        }
    }

    pub fn exclude_supports(&mut self, base: &supports::Layer) {
        if self.model.is_some() && !base.footprint.0.is_empty() {
            self.supports = Some(base.footprint.clone());
        }
    }

    pub fn prepend(
        mut self,
        paths: &mut Paths,
        layers: &mut [PrintLayer],
        s: Settings,
        motion: &Motion,
        options: WallSettings,
        owners: &[Polygon],
    ) -> Result<Option<BedMesh>, String> {
        let a = motion.adhesion;
        let height = a.skirt_layers().min(layers.len());
        if self.depth == 0 && self.model.is_none() {
            return Ok(None);
        }
        let width = motion.first_width.unwrap_or(s.width);
        let first = layers[0].thickness;
        let pitch = bead_pitch(width, first);
        let gap = options.nozzle * options.seam_gap / 100.;
        let mut brim = vec![];
        let individual = height > 0 && a.per_object && !owners.is_empty();
        let mut envelopes = if individual { owners.to_vec() } else { vec![] };
        if let Some(model) = self.model.take() {
            let separate =
                !owners.is_empty() && (individual || motion.details.get("combine_brims") != "1");
            // Each first-layer island belongs to one disjoint projection.
            // Reserve all models before claiming overlaps in input order.
            let mut claimed = if separate {
                model.buffer(a.gap)
            } else {
                Region::empty()
            };
            let groups = if separate {
                let mut groups = vec![Region::empty(); owners.len()];
                for p in model {
                    let point = Point(p.exterior().0[0]);
                    let id = owners
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| {
                            Euclidean
                                .distance(&point, *a)
                                .total_cmp(&Euclidean.distance(&point, *b))
                        })
                        .unwrap()
                        .0;
                    groups[id].0.push(p);
                }
                groups
            } else {
                vec![model]
            };
            let mut discs = vec![vec![]; groups.len()];
            for disc in self.discs.drain(..) {
                let id = if separate {
                    owners
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| {
                            Euclidean
                                .distance(&disc.0, *a)
                                .total_cmp(&Euclidean.distance(&disc.0, *b))
                        })
                        .unwrap()
                        .0
                } else {
                    0
                };
                discs[id].push(disc);
            }
            let mut budget = paths.remaining;
            for (id, group) in groups.iter().enumerate() {
                let mut mask = brim::area(
                    group,
                    &discs[id],
                    self.supports.as_ref(),
                    s,
                    motion,
                    layers.last().unwrap().z,
                    pitch,
                );
                if separate {
                    mask.claim(&mut claimed);
                }
                let area = &mask.region;
                if individual {
                    envelopes[id] = area.union(&owners[id]).convex_hull();
                }
                if self.depth > 0 {
                    self.include(area.iter().flat_map(|p| p.exterior().0.iter().copied()));
                }
                let loops = brim::loops(mask, pitch, budget)?;
                budget = budget
                    .checked_sub(loops.iter().map(|l| l.0.len()).sum())
                    .ok_or(LIMIT)?;
                brim.extend(loops);
            }
        }
        if self.depth > 0 {
            self.include(
                layers[..self.depth.min(layers.len())]
                    .iter()
                    .flat_map(|l| &l.moves)
                    .filter(|m| matches!(m.role, Role::Support | Role::SupportInterface))
                    .flat_map(|m| [m.from.into(), m.to.into()]),
            );
        }
        let hull = Polygon::new(LineString(self.hull), vec![]);
        if motion.probing.enabled && hull.exterior().0.len() < 4 {
            return Err("Impronta del sondaggio vuota.".into());
        }
        let mut skirts = vec![];
        let mut max_loops = 0;
        if height > 0 {
            let targets = if individual {
                &envelopes[..]
            } else {
                std::slice::from_ref(&hull)
            };
            let mut budget = paths.remaining;
            let mut prior = Vec::<Polygon>::new();
            for target in targets {
                let rings = Self::skirts(target, s, motion, first, pitch, budget)?;
                if individual && let Some(last) = rings.last() {
                    let shape = Polygon::new(last.clone(), vec![]);
                    if prior
                        .iter()
                        .any(|old| Euclidean.distance(old, &shape) < pitch - EPS)
                    {
                        return Err("Skirt individuali sovrapposti.".into());
                    }
                    prior.push(shape);
                }
                budget = budget
                    .checked_sub(rings.iter().map(|l| l.0.len()).sum())
                    .ok_or(LIMIT)?;
                max_loops = max_loops.max(rings.len());
                skirts.push(rings);
            }
        }
        paths.nominal = width;
        for (i, layer) in layers.iter_mut().take(height.max(1)).enumerate() {
            paths.last = layer.moves[0].from;
            if i < height {
                if layer.thickness > width + EPS {
                    return Err(
                        "Larghezza dello skirt inferiore allo spessore dello strato.".into(),
                    );
                }
                for skirts in &skirts {
                    let count = if i > 0 && a.single { 1 } else { skirts.len() };
                    for (j, ring) in skirts[..count].iter().rev().enumerate() {
                        let target = if i == 0 && j == 0 {
                            angle_target(ring, a.angle)
                        } else {
                            paths.last
                        };
                        paths.adhesion_loop(ring, target, Role::Skirt, gap)?;
                    }
                }
            }
            if i == 0 {
                for ring in &brim {
                    paths.adhesion_loop(ring, paths.last, Role::Brim, gap)?;
                }
            }
            if !paths.moves.is_empty() {
                let old = &layer.moves;
                let travel = old[0].role == Role::Travel;
                paths.remaining += usize::from(travel);
                paths.push(if travel { old[0].to } else { old[0].from }, Role::Travel)?;
                paths.moves.extend_from_slice(&old[usize::from(travel)..]);
                layer.moves = Moves(std::mem::take(&mut paths.moves).into());
            }
        }
        Ok(motion.probing.enabled.then(|| {
            BedMesh::plan(
                &hull,
                motion,
                s.volume,
                &layers[0],
                max_loops as f64 * pitch,
            )
        }))
    }

    fn skirts(
        hull: &Polygon,
        s: Settings,
        motion: &Motion,
        first: f64,
        pitch: f64,
        mut budget: usize,
    ) -> Result<Vec<LineString>, String> {
        let a = motion.adhesion;
        let mut rings = vec![];
        let mut filament = 0.;
        let bounds = motion.bed.bounds(s.volume);
        let e_per_mm = first * pitch * motion.filament_flow / motion.filament_area();
        while rings.len() < usize::from(a.loops) || filament < a.min_length {
            let radius = a.distance + pitch * (rings.len() as f64 + 0.5);
            let step = 2. * (1. - 0.1 / radius).clamp(0., 1.).acos();
            let expanded =
                hull.buffer_with_style(BufferStyle::new(radius).line_join(LineJoin::Round(step)));
            let ring = expanded
                .0
                .into_iter()
                .next()
                .ok_or("Skirt senza contorno.")?
                .into_inner()
                .0;
            if ring.0.iter().any(|p| {
                p.x < bounds.min().x
                    || p.y < bounds.min().y
                    || p.x > bounds.max().x
                    || p.y > bounds.max().y
            }) {
                return Err("Lo skirt esce dal piatto. Riduci distanza o lunghezza minima, oppure sposta il modello.".into());
            }
            budget = budget.checked_sub(ring.0.len()).ok_or(LIMIT)?;
            filament += perimeter(&ring) * e_per_mm;
            rings.push(ring);
        }
        Ok(rings)
    }
}

fn perimeter(ring: &LineString) -> f64 {
    ring.lines()
        .map(|l| length(l.start.into(), l.end.into()))
        .sum()
}

fn angle_target(ring: &LineString, angle: f64) -> Point2 {
    let bbox = ring.bounding_rect().unwrap();
    let center = bbox.center();
    let radius = 0.5 * bbox.width().hypot(bbox.height());
    let (sin, cos) = angle.to_radians().sin_cos();
    [center.x + radius * cos, center.y + radius * sin]
}

impl Paths {
    fn adhesion_loop(
        &mut self,
        ring: &LineString,
        target: Point2,
        role: Role,
        gap: f64,
    ) -> Result<(), String> {
        // Split at the closest point on an edge, not just at a mesh vertex.
        let nearest = ring
            .lines()
            .enumerate()
            .filter_map(|(i, l)| {
                let d = l.delta();
                let dd = d.x * d.x + d.y * d.y;
                if dd < EPS * EPS {
                    return None;
                }
                let t = ((target[0] - l.start.x) * d.x + (target[1] - l.start.y) * d.y) / dd;
                let p = mix(l.start.into(), l.end.into(), t.clamp(0., 1.));
                Some((i, p, length(p, target)))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((i, start, _)) = nearest else {
            return Ok(());
        };
        let mut points = vec![start];
        points.extend(
            ring.0[i + 1..]
                .iter()
                .chain(&ring.0[1..=i])
                .copied()
                .map(Point2::from),
        );
        points.push(start);
        points.dedup_by(|a, b| length(*a, *b) < EPS);
        if points.len() < 4 {
            return Ok(());
        }
        let mut path = Track::uniform(points, self.nominal);
        walls::trim_end(&mut path, gap);
        self.push(start, Role::Travel)?;
        for p in path.points.into_iter().skip(1) {
            self.push(p, role)?;
        }
        Ok(())
    }
}
