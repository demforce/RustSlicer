//! Support under a wall is a property of a segment, not a whole perimeter.
//! Index offset contours once per changing layer, including the holes.
use crate::{
    job::{Move, Role, bead_pitch},
    medial::{Track, length, mix},
    slice::Point2,
    surface::Surface,
};
use geo::{
    Buffer, Line, MultiPolygon,
    line_intersection::{LineIntersection, line_intersection},
};
use rstar::{AABB, RTree, RTreeObject};
use std::f64::consts::PI;

mod direction;
pub(crate) use direction::{Contacts, free_axis, minor_axis};

pub(crate) struct Bead {
    pub width: f64,
    pub spacing: f64,
}

impl Surface {
    // Bridge flow changes the geometry first. The additional internal
    // multiplier is applied to E only, after determining line spacing.
    pub(crate) fn bridge_bead(self, internal: bool, nozzle: f64, nominal: f64, h: f64) -> Bead {
        let thick = if internal {
            self.bridge.thick
        } else {
            self.external.thick
        };
        let base = self
            .bridge
            .width
            .unwrap_or(if self.bridge.inherit_width && !thick {
                nominal
            } else {
                nozzle
            });
        let flow = self.external.flow;
        if thick {
            let width = base * flow.sqrt();
            return Bead {
                width,
                spacing: width + 0.05,
            };
        }
        let pitch = bead_pitch(base, h);
        let mut spacing = pitch * flow.min(1.);
        let mut width = spacing + h * flow.max(1.) * (1. - PI / 4.);
        if width < h {
            width = (4. * pitch * h * flow / PI).sqrt();
            spacing = pitch;
        }
        Bead { width, spacing }
    }

    pub(crate) fn bead_height(self, role: Role, width: f64, layer: f64) -> f64 {
        let thick = match role {
            Role::InternalBridge => self.bridge.thick,
            Role::Bridge | Role::Overhang => self.external.thick,
            _ => return layer,
        };
        if thick {
            width
        } else {
            width.min(layer * self.external.flow.max(1.))
        }
    }
}

pub(crate) struct Mask(RTree<Line>);
impl Mask {
    pub(crate) fn new(region: &MultiPolygon) -> Self {
        Self(RTree::bulk_load(
            region
                .iter()
                .flat_map(|poly| {
                    std::iter::once(poly.exterior())
                        .chain(poly.interiors())
                        .flat_map(|r| r.lines())
                })
                .collect(),
        ))
    }

    pub(crate) fn contains(&self, [x, y]: Point2) -> bool {
        let ray = AABB::from_corners([x, y].into(), [f64::MAX, y].into());
        self.0
            .locate_in_envelope_intersecting(&ray)
            .filter(|edge| {
                let (a, b) = (edge.start, edge.end);
                (a.y > y) != (b.y > y) && x < (b.x - a.x) * (y - a.y) / (b.y - a.y) + a.x
            })
            .count()
            % 2
            == 1
    }

    // Include points on a contour, with only a floating-point allowance
    // well below one unit on the 1e-6 mm clipping grid.
    pub(crate) fn covers(&self, point: Point2) -> bool {
        self.contains(point)
            || self
                .0
                .locate_within_distance(point.into(), 1e-9_f64.powi(2))
                .next()
                .is_some()
    }

    pub(crate) fn signed_distance(&self, p: Point2) -> f64 {
        use rstar::PointDistance;
        let q = geo::Point::from(p);
        let d = self
            .0
            .nearest_neighbor(&q)
            .map_or(f64::INFINITY, |s| s.distance_2(&q).sqrt());
        if self.contains(p) { -d } else { d }
    }

    pub(crate) fn partial_support(&self, m: &Move) -> bool {
        // The first speed band starts when a tenth of the bead extends
        // beyond the support boundary. Use the actual Arachne width.
        [m.from, m.to].into_iter().any(|point| {
            self.0
                .locate_within_distance(point.into(), (m.width * 0.4 - 1e-6).powi(2))
                .next()
                .is_some()
                || !self.contains(point)
        })
    }

    pub(crate) fn intersects(&self, line: Line) -> bool {
        self.0
            .locate_in_envelope_intersecting(&line.envelope())
            .any(|edge| line_intersection(line, *edge).is_some())
    }

    pub(crate) fn cuts(&self, line: Line, cuts: &mut Vec<f64>) {
        let d = line.delta();
        let param = |p: geo::Coord| {
            if d.x.abs() > d.y.abs() {
                (p.x - line.start.x) / d.x
            } else {
                (p.y - line.start.y) / d.y
            }
        };
        for edge in self.0.locate_in_envelope_intersecting(&line.envelope()) {
            match line_intersection(line, *edge) {
                Some(LineIntersection::SinglePoint { intersection, .. }) => {
                    cuts.push(param(intersection))
                }
                Some(LineIntersection::Collinear { intersection }) => {
                    cuts.extend([param(intersection.start), param(intersection.end)])
                }
                None => {}
            }
        }
    }
}

impl Move {
    // Cutting a path preserves its single start and the height ramp.
    pub(crate) fn section(self, a: f64, b: f64) -> Self {
        let mut segment = Move {
            from: if a == 0. {
                self.from
            } else {
                mix(self.from, self.to, a)
            },
            to: if b == 1. {
                self.to
            } else {
                mix(self.from, self.to, b)
            },
            seam: self.seam && a == 0.,
            starts_path: self.starts_path && a == 0.,
            ..self
        };
        if let Some(mut slope) = self.scarf {
            let delta = slope.to - slope.from;
            slope.to = slope.from + delta * b as f32;
            slope.from += delta * a as f32;
            segment.scarf = Some(slope);
        }
        segment
    }
}

// Do not split at the four discrete bands before sampling the physical
// support. Those artificial endpoints would change the interpolated speeds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WallCuts {
    Bands(Option<u8>),
    Interpolate,
}

impl WallCuts {
    pub fn for_layer(motion: &crate::profile::Motion, local: &crate::profile::Deposition) -> Self {
        let c = motion.cooling;
        Self::for_rates(
            motion.vase.enabled,
            (c.enabled && c.bridges).then_some(c.threshold),
            local,
        )
    }

    pub fn for_rates(vase: bool, fan: Option<u8>, local: &crate::profile::Deposition) -> Self {
        let wall = local.surface.external;
        // A zero setting keeps the reference speed, but the last interval
        // can still slow a wall down to the bridge speed without curl.
        if !vase
            && wall.slowdown
            && (wall.curled
                || wall.speeds.iter().any(|s| s.value > 0.)
                || local.speed[..2]
                    .iter()
                    .any(|&v| v > local.surface.bridge.base_speed))
        {
            Self::Interpolate
        } else {
            Self::Bands(fan)
        }
    }
}

pub(crate) struct WallSupport {
    levels: Vec<(u8, Mask)>,
    bead: Bead,
    adaptive: bool,
}

impl WallSupport {
    pub fn new(
        lower: &MultiPolygon,
        surface: Surface,
        nozzle: f64,
        width: f64,
        h: f64,
        adaptive: bool,
        cuts: WallCuts,
    ) -> Self {
        let mut levels = Vec::new();
        // Always keep the unsupported-wall boundary for role and flow.
        if let WallCuts::Bands(fan_threshold) = cuts
            && (matches!(fan_threshold, Some(1..95))
                || surface.external.slowdown
                    && surface.external.speeds.iter().any(|s| s.value > 0.))
        {
            for (i, factor) in [-0.4, -0.25, 0., 0.25].into_iter().enumerate() {
                let mask = if factor == 0. {
                    Mask::new(lower)
                } else {
                    Mask::new(&lower.buffer(width * factor))
                };
                levels.push((i as u8, mask));
            }
        } else if matches!(cuts, WallCuts::Bands(Some(_))) {
            // Keep the crossing of the previous layer boundary. The last
            // half-bead to an unsupported wall is timed separately.
            levels.push((0, Mask::new(lower)));
        }
        // PerimeterGenerator grows the lower slices with miter joins
        // independently of the speed or fan options. Rounding this mask
        // would turn the tips of supported corners into bridge paths.
        let limit = crate::walls::inset(lower, -nozzle * 0.5);
        levels.push((4, Mask::new(&limit)));
        Self {
            levels,
            bead: surface.bridge_bead(false, nozzle, width, h),
            adaptive: adaptive && !surface.external.thick,
        }
    }

    // Prefer a nearby supported corner to starting a closed wall in air.
    // A fully floating contour keeps its normal seam.
    pub fn supported_seam(&self, track: &Track, start: usize) -> usize {
        let mask = &self.levels.last().unwrap().1;
        let seam = track.points[start];
        if mask.contains(seam) {
            return start;
        }
        let distance = |i| length(seam, track.points[i]);
        (0..track.widths.len())
            .filter(|&i| mask.contains(track.points[i]))
            .min_by(|&i, &j| distance(i).total_cmp(&distance(j)))
            .unwrap_or(start)
    }

    pub fn supported_ends(&self, track: &Track) -> (bool, bool) {
        let mask = &self.levels.last().unwrap().1;
        (
            mask.contains(track.points[0]),
            mask.contains(*track.points.last().unwrap()),
        )
    }

    pub fn floating(&self, track: &Track) -> bool {
        let mask = &self.levels.last().unwrap().1;
        if !track.closed() || mask.contains(track.points[0]) {
            return false;
        }
        let mut cuts = Vec::new();
        !track.points.windows(2).any(|p| {
            mask.cuts(Line::new(p[0], p[1]), &mut cuts);
            !cuts.is_empty()
        })
    }

    pub fn split(
        &self,
        m: Move,
        mut emit: impl FnMut(Move) -> Result<(), String>,
    ) -> Result<(), String> {
        if !matches!(m.role, Role::InnerWall | Role::OuterWall) {
            return emit(m);
        }
        let distance = length(m.from, m.to);
        let mut cuts = vec![0., 1.];
        for (_, level) in &self.levels {
            level.cuts(Line::new(m.from, m.to), &mut cuts);
        }
        cuts.sort_unstable_by(f64::total_cmp);
        cuts.retain(|t| (0.0..=1.).contains(t));
        cuts.dedup_by(|a, b| (*a - *b) * distance < 1e-6);
        *cuts.last_mut().unwrap() = 1.;
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let p = mix(m.from, m.to, (a + b) * 0.5);
            let level = self
                .levels
                .iter()
                .find(|(_, mask)| mask.contains(p))
                .map(|(i, _)| *i);
            let mut segment = m.section(a, b);
            if let Some(value) = level {
                if self.levels.len() > 2 {
                    segment.overhang = value;
                }
            } else {
                segment.role = Role::Overhang;
                segment.width = if self.adaptive {
                    m.width.max(self.bead.width)
                } else {
                    self.bead.width
                };
            }
            emit(segment)?;
        }
        Ok(())
    }
}

// Starting from supported walls, find the loops that can lean on them
// directly or through an intermediate loop. Only the rest need infill.
pub(crate) fn attached<'a>(
    anchored: Vec<&'a Track>,
    pending: &mut Vec<(usize, &'a Track)>,
    distance: f64,
) -> Vec<(usize, &'a Track)> {
    use rstar::PointDistance;
    let mut frontier = anchored;
    let mut result = Vec::new();
    while !frontier.is_empty() && !pending.is_empty() {
        let lines = RTree::bulk_load(
            frontier
                .iter()
                .flat_map(|t| t.points.windows(2).map(|p| Line::new(p[0], p[1])))
                .collect(),
        );
        frontier.clear();
        pending.retain(|&(depth, track)| {
            let reaches = track.points.iter().any(|&p| {
                let point = p.into();
                lines
                    .nearest_neighbor(&point)
                    .is_some_and(|l| l.distance_2(&point) < distance * distance)
            });
            if reaches {
                result.push((depth, track));
                frontier.push(track);
            }
            !reaches
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{Polygon, Rect};
    #[test]
    fn free_edges_determine_the_angle_of_an_oblique_shelf() {
        use geo::Rotate;
        let support = Rect::new((-5., -2.), (0., 10.)).to_polygon();
        let shelf = Polygon::new(
            vec![(0., 0.), (10., 4.), (10., 12.), (0., 8.), (0., 0.)].into(),
            vec![],
        );
        let lip = Rect::new((0., 0.), (2., 8.)).to_polygon();
        for rotation in [0., 32., 90., 151., 270.] {
            let rotate = |p: &Polygon| p.rotate_around_point(rotation, (0., 0.).into());
            let contacts = Contacts::new(&MultiPolygon(vec![rotate(&support)]));
            for (p, reference) in [(&shelf, 0.4f64.atan().to_degrees()), (&lip, 90.)] {
                let actual = contacts.angle(&rotate(p));
                assert!(
                    (actual - rotation - reference).to_radians().sin().abs() < 1e-6,
                    "got {actual} for {rotation} + {reference}"
                );
            }
        }
    }

    #[test]
    fn fully_enclosed_bridge_uses_the_short_axis_of_its_area() {
        use geo::Rotate;
        let pocket = Polygon::new(
            vec![(0., 0.), (10., 0.), (10., 2.), (7., 4.), (0., 4.), (0., 0.)].into(),
            vec![],
        );
        let angle = |p: &Polygon| {
            let ring = Polygon::new(
                Rect::new((-30., -30.), (30., 30.))
                    .to_polygon()
                    .exterior()
                    .clone(),
                vec![p.exterior().clone()],
            );
            Contacts::new(&MultiPolygon(vec![ring])).angle(p)
        };
        let axis = angle(&pocket);
        assert!(axis.to_radians().cos().abs() < 0.1);
        assert!((axis.to_radians().cos()).abs() > 0.01);
        let turned = angle(&pocket.rotate_around_point(33., (0., 0.).into()));
        assert!((turned - axis - 33.).to_radians().sin().abs() < 1e-6);
    }

    fn wall() -> Move {
        Move {
            role: Role::OuterWall,
            from: [0.5, 5.],
            to: [9.5, 5.],
            width: 0.4,
            extrude: true,
            internal_travel: false,
            filament: 0,
            local_rate: 0,
            starts_path: false,
            material_right: false,
            small_perimeter: false,
            extra_height: 0.,
            scarf: None,
            spiral: None,
            contour: [0.; 2],
            seam: true,
            overhang: 0,
            bridge_edge: false,
            partial_support: false,
            curled_speed: 0,
        }
    }

    #[test]
    fn splits_both_edges_of_a_hole_and_keeps_one_seam() {
        let outer = Rect::new((0., 0.), (10., 10.)).to_polygon();
        let hole = Rect::new((2., 2.), (8., 8.)).to_polygon();
        let lower = MultiPolygon(vec![Polygon::new(
            outer.exterior().clone(),
            vec![hole.exterior().clone()],
        )]);
        let mut surface = Surface::default();
        for speed in &mut surface.external.speeds {
            speed.value = 12.;
        }
        let support = WallSupport::new(&lower, surface, 0.4, 0.4, 0.2, true, WallCuts::Bands(None));
        let mut moves = Vec::new();
        let mut m = wall();
        m.scarf = Some(crate::scarf::Slope {
            from: 0.2,
            to: 1.,
            flow: 0.6,
        });
        support
            .split(m, |part| {
                moves.push(part);
                Ok(())
            })
            .unwrap();
        assert_eq!(
            moves.iter().map(|m| m.overhang).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 0, 4, 3, 2, 1, 0]
        );
        assert_eq!(moves.iter().filter(|m| m.seam).count(), 1);
        assert!(moves[0].seam);
        assert_eq!(moves[5].role, Role::Overhang);
        assert!((length(moves[5].from, moves[5].to) - 5.6).abs() < 1e-6);
        for pair in moves.windows(2) {
            assert_eq!(pair[0].to, pair[1].from);
            assert_eq!(pair[0].scarf.unwrap().to, pair[1].scarf.unwrap().from);
        }
    }

    #[test]
    fn flat_and_round_bridge_area_match_the_flow_ratio() {
        for thick in [true, false] {
            for ratio in [0.1, 0.8, 1., 1.2] {
                let mut s = Surface::default();
                s.external.thick = thick;
                s.external.flow = ratio;
                let b = s.bridge_bead(false, 0.4, 0.45, 0.2);
                let h = s.bead_height(Role::Bridge, b.width, 0.2);
                let base = if thick {
                    PI * 0.04
                } else {
                    bead_pitch(0.4, 0.2) * 0.2
                };
                assert!((bead_pitch(b.width, h) * h - base * ratio).abs() < 1e-9);
            }
        }
    }
}

#[cfg(test)]
mod anchoring {
    use super::*;
    fn ring(d: f64) -> Track {
        Track::uniform(vec![[-d, -d], [d, -d], [d, d], [-d, d], [-d, -d]], 0.4)
    }
    #[test]
    fn support_propagates_through_a_stack_but_not_across_air() {
        let (a, b, c, isolated) = (ring(4.), ring(4.35), ring(4.7), ring(6.));
        let mut waiting = vec![(2, &c), (1, &b), (0, &isolated)];
        let before = attached(vec![&a], &mut waiting, 0.54);
        assert_eq!(before.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(waiting.len(), 1);
        assert!(std::ptr::eq(waiting[0].1, &isolated));
    }
}
