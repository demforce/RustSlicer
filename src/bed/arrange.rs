//! Center a single item as packed, including the arrangement margin.
use crate::{
    mesh::Mesh,
    profile::Motion,
    slice::{Point2, Volume},
};
use geo::{Coord, Rect};

impl Motion {
    /// Keep the chosen orientation and return a translation in bed space.
    /// No search for alternate rotations or around exclusion zones.
    pub fn arranged_position(&self, mesh: &Mesh, volume: Volume) -> Point2 {
        let scale = self.material.scale()[0];
        let bare = mesh.xy_bounds([0.; 2]);
        let base = self.bed.centered(mesh, volume, scale);
        let ring = mesh.projected_hull([0.; 2]);
        if ring.len() < 4 {
            return base;
        }
        // The envelope expands linearly with the square-join offset.
        // Measure once at 1 mm and reduce the requested margin on small beds.
        let padded = envelope(&ring);
        let room = self
            .bed
            .reach
            .as_ref()
            .map_or_else(|| self.bed.bounds(volume), |p| p.bounds);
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
        [base[0] - shift.x, base[1] - shift.y]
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
