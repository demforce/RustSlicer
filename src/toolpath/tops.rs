//! Top surfaces between layers. Keep the cached section independent of
//! its neighbours: only the layer at a ledge needs a different wall plan.
use super::{Band, EPS, Region, Section, Surface};
use crate::{
    bridge::Mask,
    medial::{Track, length, mix},
    surface::Order,
    walls::{self, Generator, Sequence, inset},
};
use geo::{
    BooleanOps, Buffer, Line, LineString, MultiPolygon, Polygon, algorithm::bool_ops::unary_union,
};
use std::rc::Rc;

impl Band {
    pub fn ledge(
        &self,
        lower: Option<&Band>,
        upper: &Band,
        nominal: f64,
        surface: Surface,
    ) -> Result<Option<Self>, String> {
        let s = &self.section;
        let opts = s.options;
        if !s.spans.is_empty()
            || s.walls.len() < 2
            || Rc::ptr_eq(s, &upper.section)
            || s.material == *upper.section.outline()
        {
            return Ok(None);
        }
        let outer = opts.outer_width.unwrap_or(nominal);
        let inner = opts.inner_width.unwrap_or(nominal);
        let correction = nominal - s.pitch;
        let pitch = outer - correction;
        let adaptive = opts.generator == Generator::Arachne;
        let precise = opts.precise_outer_wall && opts.sequence == Sequence::InnerOuter;
        let spacing = pitch + correction / 2.;
        let contour = inset(&s.material, spacing);
        let threshold = opts.min_width_top_surface.resolve(inner);
        let above = upper.section.outline();
        // Classic measures from the outer wall centre, Arachne from its
        // inside edge. Both leave unsupported spans fully walled.
        let mut exposed = if adaptive {
            contour.difference(above)
        } else {
            inset(&s.material, outer / 2.)
                .difference(&inset(above, -threshold.max(pitch / 2. + 1e-5)))
        };
        if let Some(below) = lower {
            let bridge = exposed.difference(below.section.outline());
            if !bridge.0.is_empty() {
                let margin = if adaptive {
                    inner.max(pitch)
                } else {
                    1.5 * inner.max(pitch) + (opts.nozzle / 0.4).min(1.) + (inner - correction) / 2.
                };
                exposed = exposed.difference(&inset(&bridge, -margin));
            }
        }
        if exposed.0.is_empty() {
            return Ok(None);
        }
        let top = if adaptive {
            let r = (threshold / 4.).max(pitch / 4. + 1e-5);
            inset(&inset(&exposed, r), -r - 0.85 * inner)
        } else {
            inset(&exposed, -threshold.max(pitch / 2. + 1e-5) - 0.9 * outer)
        }
        .intersection(&contour);
        if top.0.is_empty() {
            return Ok(None);
        }
        let mut walls = vec![s.walls[0].clone()];
        let (fill, gaps) = if surface.top_expansion > 0. && surface.top.density > 0. {
            // With a real expanded top fill, retain the original wall
            // positions along the parts of the model that keep rising.
            let mut clip = Clip::new(&top, inner, correction);
            for depth in &s.walls[1..] {
                let mut kept = Vec::new();
                for track in depth {
                    clip.trim(track, adaptive, &mut kept);
                }
                walls.push(kept);
            }
            let mut gaps = Vec::new();
            for track in &s.gaps {
                clip.trim(track, true, &mut gaps);
            }
            let released = if adaptive {
                top
            } else {
                top.union(&clip.dropped.intersection(&contour))
            };
            (s.fill.union(&released.difference(&clip.kept)), gaps)
        } else {
            // Without expansion the raised feature needs its own closed
            // inner loops, including the side facing the ledge.
            let mut rest = contour.difference(&top);
            // Classic places the first inner centre a full width away
            // from the outer one in precise mode.
            if !precise {
                rest = inset(&rest, -correction / 2.);
            } else if !adaptive {
                rest = inset(&rest, correction / 2.);
            }
            crate::dimensions::clean_offset(&mut rest);
            let mut inside = opts;
            inside.outer_width = Some(inner);
            inside.precise_outer_wall = false;
            if rest.0.is_empty()
                || inset(
                    &rest,
                    if adaptive {
                        opts.min_feature_size * opts.nozzle / 200.
                    } else {
                        inner / 2.
                    },
                )
                .0
                .is_empty()
            {
                (contour, Vec::new())
            } else {
                let plan = walls::plan(
                    &rest,
                    None,
                    walls::Spacing {
                        width: inner,
                        wall: inner - correction,
                        solid: s.plan.2.unwrap_or(s.plan.0) - correction,
                    },
                    (s.walls.len() - 1) as u8,
                    inside,
                    None,
                    s.hollow,
                )?;
                walls.extend(plan.walls);
                (top.union(&plan.fill), plan.gaps)
            }
        };
        Ok(Some(Self {
            shells: self.shells.clone(),
            local_insert: self.local_insert.clone(),
            extra_solid: self.extra_solid,
            index: self.index,
            top: self.top,
            thickness: self.thickness,
            section: Rc::new(Section {
                physical: s.physical.clone(),
                hollow: s.hollow,
                closing_radius: s.closing_radius,
                plan: s.plan,
                rings: Vec::new(),
                spans: Vec::new(),
                ledge: true,
                frame_layout: walls::frame::Layout::Separate,
                fill_bores: Default::default(),
                nominal_tangent: None,
                paired: Default::default(),
                junction: None,
                material: s.material.clone(),
                before_foot: s.before_foot.clone(),
                layout: super::islands::Layout::new(&s.material),
                guide: Default::default(),
                sparse_area: Default::default(),
                clipped_face: Default::default(),
                raster_fill: None,
                split_taper: false,
                clipped_forks: Vec::new(),
                sparse_contours: Default::default(),
                pitch: s.pitch,
                overlap_pitch: s.overlap_pitch,
                reduced: s.reduced,
                walls,
                gaps,
                fill,
                options: opts,
            }),
        }))
    }
}

struct Clip {
    top: Mask,
    extended: Mask,
    width: f64,
    correction: f64,
    dropped: Region,
    kept: Region,
}

impl Clip {
    fn new(top: &Region, width: f64, correction: f64) -> Self {
        Self {
            top: Mask::new(top),
            extended: Mask::new(&inset(top, -width / 2.)),
            width,
            correction,
            dropped: MultiPolygon(vec![]),
            kept: MultiPolygon(vec![]),
        }
    }

    fn trim(&mut self, track: &Track, adaptive: bool, kept: &mut Vec<Track>) {
        let (over, _) = clip_wall(track, &self.top, false, false);
        if over <= EPS {
            kept.push(track.clone());
            return;
        }
        let footprint = || {
            LineString::from(track.points.clone())
                .buffer((track.widths.iter().copied().fold(0., f64::max) - self.correction) / 2.)
        };
        let (removed, pieces) = if adaptive {
            clip_wall(track, &self.extended, true, false)
        } else {
            (over, Vec::new())
        };
        if over + EPS < track.length() && removed < 2. * self.width {
            self.kept = self.kept.union(&footprint());
            kept.push(track.clone());
        } else if adaptive {
            kept.extend(pieces.into_iter().filter(|p| p.length() >= self.width));
        } else {
            // Classic can only keep or remove entire closed loops.
            self.dropped = self.dropped.union(&footprint());
        }
    }
}

// Split at all intersections, not just vertices. Preserve each segment's
// local width and join the two parts spanning the old start of a loop.
pub(super) fn clip_wall(
    track: &Track,
    mask: &Mask,
    collect: bool,
    keep_inside: bool,
) -> (f64, Vec<Track>) {
    let mut over = 0.;
    let mut pieces: Vec<Track> = Vec::new();
    let mut cuts = Vec::new();
    for (edge, &width) in track.points.windows(2).zip(&track.widths) {
        let (a, b) = (edge[0], edge[1]);
        if length(a, b) < EPS {
            continue;
        }
        cuts.clear();
        mask.cuts(Line::new(a, b), &mut cuts);
        cuts.retain(|t| *t > 0. && *t < 1.);
        cuts.extend([0., 1.]);
        cuts.sort_unstable_by(f64::total_cmp);
        for ts in cuts.windows(2) {
            let point = |t| {
                if t == 0. {
                    a
                } else if t == 1. {
                    b
                } else {
                    mix(a, b, t)
                }
            };
            let (p, q) = (point(ts[0]), point(ts[1]));
            let d = length(p, q);
            if d < EPS {
                continue;
            }
            if mask.contains(mix(p, q, 0.5)) != keep_inside {
                over += d;
            } else if collect {
                if let Some(last) = pieces.last_mut()
                    && last.points.last() == Some(&p)
                {
                    last.points.push(q);
                    last.widths.push(width);
                } else {
                    pieces.push(Track::uniform(vec![p, q], width));
                }
            }
        }
    }
    if track.closed()
        && pieces.len() > 1
        && pieces.last().unwrap().points.last() == pieces[0].points.first()
    {
        let mut end = pieces.pop().unwrap();
        end.points.extend_from_slice(&pieces[0].points[1..]);
        end.widths.extend_from_slice(&pieces[0].widths);
        pieces[0] = end;
    }
    (over, pieces)
}

impl Band {
    pub(super) fn expand_top(
        &self,
        above: &Section,
        below: Option<&Section>,
        surface: Surface,
        nominal: f64,
        process: super::Process,
        scope: Option<&Region>,
    ) -> Region {
        let section = &self.section;
        let opts = section.options;
        let spacing = opts.inner_width.unwrap_or(nominal) + section.pitch - nominal;
        let band = opts.outer_width.unwrap_or(nominal)
            + if opts.only_one_wall_top {
                0.
            } else {
                f64::from(process.walls - 1) * spacing
            };
        // The contour plane can expose only the overlap of a top line
        // with its adjacent wall. Test that overlap before growing the
        // anchor and clip back to the original fill for path generation.
        let overlap = if surface.contour.enabled
            && process.top == 1
            && surface.top.thickness <= self.thickness + EPS
        {
            surface.overlap
        } else {
            0.
        };
        let mut visible = section
            .expand(&section.fill, overlap, None)
            .difference(above.outline());
        if let Some(below) = below {
            visible = visible.intersection(below.outline());
        }
        if visible.0.is_empty() {
            return visible;
        }
        if surface.top_expansion > 0. {
            let mut grown = Vec::new();
            // Clip before closing the holes of a top face. The edge
            // of a boss cut by a modifier is an outer edge of that
            // region, even if it is a hole on the original top face.
            let islands = scope.unwrap_or(&section.material);
            for island in islands {
                let allowed = inset(&MultiPolygon(vec![island.clone()]), band);
                let mut seed = allowed.difference(above.outline());
                if let Some(below) = below {
                    seed = seed.intersection(below.outline());
                }
                // A strip narrower than two top lines cannot seed growth.
                if seed.0.is_empty()
                    || inset(&seed, surface.top_width.unwrap_or(nominal))
                        .0
                        .is_empty()
                {
                    continue;
                }
                let mut expanded = inset(&seed, -surface.top_expansion);
                if surface.expansion_direction != Order::Default {
                    let shells = seed
                        .iter()
                        .map(|p| Polygon::new(p.exterior().clone(), vec![]))
                        .collect::<Vec<_>>();
                    let outline = unary_union(&shells);
                    expanded = if surface.expansion_direction == Order::Inward {
                        expanded.intersection(&outline)
                    } else {
                        expanded.difference(&outline.difference(&seed))
                    };
                }
                let limit = if surface.expansion_margin > 0. {
                    inset(&allowed, surface.expansion_margin)
                } else {
                    allowed
                };
                grown.extend(expanded.intersection(&limit).0);
            }
            visible = visible.union(&MultiPolygon(grown).intersection(&section.fill));
        }
        // A single exposed shell has no projected upper shell for
        // anchoring. Include the outer pitch, the 5% projection allowance
        // and the small overlap from Orca's vertical shell regularization.
        let reach = if self.extra_solid {
            // An inserted solid gives a top face the same anchoring
            // allowance as an external bridge, instead of one sparse pitch.
            section.bridge_reach(nominal)
        } else if process.top == 1 && surface.top.thickness <= self.thickness + EPS {
            let outer_pitch = opts.outer_width.unwrap_or(nominal) + section.pitch - nominal;
            let solid_pitch = surface.internal_width.unwrap_or(nominal) + section.pitch - nominal;
            spacing.max(outer_pitch + (0.05 + 0.2 * 1.05) * solid_pitch)
        } else {
            spacing
        };
        // Anchor only into the same fill component, never across an inner wall.
        let mut anchored = Vec::new();
        for polygon in &section.fill {
            let zone = MultiPolygon(vec![polygon.clone()]);
            let patch = section.expand(&zone, overlap, None).intersection(&visible);
            if !patch.0.is_empty() {
                let anchor = inset(&patch, -reach).intersection(&zone);
                // Do not leave a second raster in a sub-bead sliver
                // between the anchor and a newly generated inner wall.
                if section.ledge
                    && inset(&zone.difference(&anchor), 0.05 * spacing)
                        .0
                        .is_empty()
                {
                    anchored.extend(zone.0);
                } else {
                    anchored.extend(anchor.0);
                }
            }
        }
        MultiPolygon(anchored)
    }
}

// A row nearly tangent to a straight inner perimeter must break at
// that perimeter rather than rubbing along its entire length. Apply
// the same 5% pitch clearance used for the ends of the raster lines.
pub(super) fn clear_parallel_edges(region: &mut Region, angle: f64, pitch: f64) {
    for poly in &mut region.0 {
        let [ring] = poly.interiors() else { continue };
        let Some(hole) = walls::box_bounds(ring) else {
            continue;
        };
        let Some(outer) = walls::box_bounds(poly.exterior()) else {
            continue;
        };
        let clearance = 0.05 * pitch;
        if hole.min().x - outer.min().x < pitch
            || outer.max().x - hole.max().x < pitch
            || hole.min().y - outer.min().y < pitch
            || outer.max().y - hole.max().y < pitch
        {
            continue;
        }
        let center = hole.center();
        let vertical = (angle / 90.).round() as i32 % 2 != 0;
        poly.interiors_mut(|rings| {
            for c in &mut rings[0].0 {
                if vertical {
                    c.x += clearance * (c.x - center.x).signum();
                } else {
                    c.y += clearance * (c.y - center.y).signum();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walls::WallSettings;
    use geo::Rect;

    fn rect(lo: [f64; 2], hi: [f64; 2]) -> Vec<[f64; 2]> {
        Rect::new(lo, hi)
            .to_polygon()
            .exterior()
            .0
            .iter()
            .copied()
            .map(Into::into)
            .collect()
    }
    fn band(i: usize, rings: Vec<Vec<[f64; 2]>>) -> Band {
        let options = WallSettings {
            only_one_wall_top: true,
            ..WallSettings::default()
        };
        Band {
            shells: None,
            local_insert: None,
            extra_solid: false,
            index: i,
            top: (i + 1) as f64 * 0.2,
            thickness: 0.2,
            section: Rc::new(Section::test_section(rings, 0.4, 0.357, 2, options).unwrap()),
        }
    }

    #[test]
    fn clipped_loop_reconnects_across_its_original_start_and_keeps_widths() {
        let original = Track {
            points: vec![[0., 0.], [8., 0.], [8., 8.], [0., 8.], [0., 0.]],
            widths: vec![0.4, 0.41, 0.42, 0.43],
        };
        let patch = MultiPolygon(vec![Rect::new([2., -1.], [6., 1.]).to_polygon()]);
        let mut kept = Vec::new();
        Clip::new(&patch, 0.4, 0.043).trim(&original, true, &mut kept);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].widths, [0.4, 0.41, 0.42, 0.43, 0.4]);
        assert!((kept[0].length() - 27.6).abs() < EPS);
        assert!(!kept[0].closed());
        let mut classic = Vec::new();
        Clip::new(&patch, 0.4, 0.043).trim(&original, false, &mut classic);
        assert!(classic.is_empty());
    }
    #[test]
    fn an_unsupported_ledge_keeps_all_walls() {
        let ledge = band(1, vec![rect([0., 0.], [20., 8.])]);
        let base = band(0, vec![rect([0., 0.], [4., 8.])]);
        let upper = band(2, vec![rect([0., 0.], [4., 8.])]);
        assert!(
            ledge
                .ledge(Some(&base), &upper, 0.4, Surface::default())
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn expansion_never_floods_a_nearby_covered_island() {
        let a = rect([0., 0.], [8., 8.]);
        let b = rect([8.1, 0.], [16.1, 8.]);
        let current = band(1, vec![a, b.clone()]);
        let upper = band(2, vec![b]);
        let surface = Surface {
            top_expansion: 20.,
            ..Surface::default()
        };
        let layer = current
            .ledge(Some(&current), &upper, 0.4, surface)
            .unwrap()
            .unwrap();
        let top = layer.expand_top(
            &upper.section,
            Some(&current.section),
            surface,
            0.4,
            super::super::Process::default(),
            None,
        );
        assert!(!top.0.is_empty());
        assert!(
            top.iter()
                .flat_map(|p| p.exterior().points())
                .all(|p| p.x() < 8.)
        );
        assert_eq!(layer.section.walls[1].len(), 1);
        assert!(layer.section.walls[1][0].closed());
        assert!(layer.section.walls[1][0].points.iter().all(|p| p[0] > 8.1));
    }
}
