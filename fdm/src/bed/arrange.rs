//! Center a single item as packed, including the arrangement margin.
use crate::{
    mesh::Mesh,
    profile::Motion,
    slice::{Point2, Volume},
};
use geo::{BooleanOps, BoundingRect, Coord, Intersects, LineString, Polygon, Rect, Relate};

impl Motion {
    /// Keep the chosen orientation and return a translation in bed space.
    /// For an interactive suggestion, keep the centered fallback on failure.
    pub fn arranged_position(&self, mesh: &Mesh, volume: Volume) -> Point2 {
        self.try_arranged_position(mesh, volume)
            .unwrap_or_else(|_| self.bed.centered(mesh, volume, self.material.scale()[0]))
    }

    /// Print::layered_print_cleareance_valid tests positive overlap with
    /// the projected hull. Mere edge contact is permitted.
    pub(crate) fn check_wrapping(&self, mesh: &Mesh, position: Point2) -> Result<(), String> {
        if self.wrapping_enabled()
            && let Some(area) = self.bed.wrapping_area()
            && area.intersects(&mesh.xy_bounds(position))
        {
            let hull = Polygon::new(LineString(mesh.projected_hull(position)), vec![]);
            if !area.intersection(&hull).0.is_empty() {
                return Err(
                    "Il modello occupa la zona esclusa per il rilevamento degli avvolgimenti."
                        .into(),
                );
            }
        }
        Ok(())
    }

    /// The wrapping region also acts as a virtual object during arrangement.
    pub fn try_arranged_position(&self, mesh: &Mesh, volume: Volume) -> Result<Point2, String> {
        let scale = self.material.scale()[0];
        let bare = mesh.xy_bounds([0.; 2]);
        let base = self.bed.centered(mesh, volume, scale);
        let ring = mesh.projected_hull([0.; 2]);
        if ring.len() < 4 {
            return Ok(base);
        }
        // The envelope expands linearly with the square-join offset.
        // Measure once at 1 mm and reduce the requested margin on small beds.
        let padded = envelope(&ring);
        let room = self.bed.placement_bounds(volume);
        let mut margin: f64 = if !self.support.enabled {
            1.
        } else if self.support.tree.enabled {
            12.
        } else {
            6.
        };
        for (limit, size, expanded) in [
            (room.width(), bare.width(), padded.width()),
            (room.height(), bare.height(), padded.height()),
        ] {
            if expanded > size {
                margin = margin.min(((limit - size * scale - 0.0002) / (expanded - size)).max(0.));
            }
        }
        let shift = (padded.center() - bare.center()) * margin;
        let centered = [base[0] - shift.x, base[1] - shift.y];
        let (x, y) = self.details.get("best_object_pos").split_once(',').unwrap();
        let [x, y] = [x, y].map(|s| s.parse::<f64>().unwrap());
        let centered_request = (x - 0.5).abs() <= 0.001 && (y - 0.5).abs() <= 0.001;
        // Orca measures fractions on the usable bed after the edge inset.
        // Limit the shift so the complete padded hull still fits.
        let delta = |fraction: f64, span: f64, size: f64, expanded: f64| {
            // The one-millimetre bed inset is independent of the
            // larger support clearance applied to the part.
            let usable = (span - 2.).max(0.);
            let room = ((usable - size * scale - (expanded - size) * margin) / 2.).max(0.);
            ((fraction - 0.5) * usable).clamp(-room, room)
        };
        let requested = [
            centered[0] + delta(x, room.width(), bare.width(), padded.width()),
            centered[1] + delta(y, room.height(), bare.height(), padded.height()),
        ];
        let preferred = if centered_request
            || self
                .bed
                .check_model(mesh, volume, requested, self.belt.open_y())
                .is_err()
        {
            centered
        } else {
            requested
        };
        let Some(zone) = self.bed.wrapping_area().filter(|_| self.wrapping_enabled()) else {
            return Ok(preferred);
        };
        // Include support margin and material compensation. The padded
        // envelope may be asymmetric for a rotated, non-rectangular hull.
        let lo = bare.min() * scale + (padded.min() - bare.min()) * margin;
        let hi = bare.max() * scale + (padded.max() - bare.max()) * margin;
        let footprint = |q: Point2| Rect::new(lo + Coord::from(q), hi + Coord::from(q));
        if !zone.intersects(&footprint(preferred)) {
            return Ok(preferred);
        }
        let limits = zone.bounding_rect().unwrap();
        let xs = [
            preferred[0],
            limits.min().x - hi.x - 0.001,
            limits.max().x - lo.x + 0.001,
        ];
        let ys = [
            preferred[1],
            limits.min().y - hi.y - 0.001,
            limits.max().y - lo.y + 0.001,
        ];
        let plate = self.bed.outline(volume);
        let distance = |p: Point2| (p[0] - preferred[0]).hypot(p[1] - preferred[1]);
        xs.into_iter().flat_map(|x|ys.map(|y|[x,y])).filter(|&p|{
            let area=footprint(p);
            !zone.intersects(&area) && !self.bed.exclusion().is_some_and(|e|e.intersects(&area))
                && plate.relate(&area.to_polygon()).is_covers()
                && self.bed.extruder_area().is_none_or(|a|a.relate(&area.to_polygon()).is_covers())
        }).min_by(|&a,&b|distance(a).total_cmp(&distance(b)))
            .ok_or_else(||"Disposizione non riuscita. Nessuna posizione libera trovata attorno alla zona di rilevamento.".into())
    }

    pub fn wrapping_enabled(&self) -> bool {
        self.details.get("enable_wrapping_detection") == "1"
    }
}

// For a turn through angle a, the square cut intersects each displaced
// edge tan(a/4) past the corresponding vertex, measured in offset units.
fn envelope(ring: &[Coord]) -> Rect {
    let n = ring.len() - 1;
    let unit = |v: Coord| v / v.x.hypot(v.y);
    let normal = |v: Coord| Coord { x: v.y, y: -v.x };
    let (mut lo, mut hi) = (ring[0], ring[0]);
    let mut before = unit(ring[0] - ring[n - 1]);
    for pair in ring.windows(2) {
        let after = unit(pair[1] - pair[0]);
        let cross = before.x * after.y - before.y * after.x;
        let dot = before.x * after.x + before.y * after.y;
        let extra = (cross.atan2(dot) * 0.25).tan();
        for p in [
            pair[0] + normal(before) + before * extra,
            pair[0] + normal(after) - after * extra,
        ] {
            lo.x = lo.x.min(p.x);
            lo.y = lo.y.min(p.y);
            hi.x = hi.x.max(p.x);
            hi.y = hi.y.max(p.y);
        }
        before = after;
    }
    Rect::new(lo, hi)
}
