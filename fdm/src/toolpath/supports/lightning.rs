//! Generate branches under the roofs of non-organic tree supports.
use super::{LIMIT, Layer, Settings, Support, Surface, bead_pitch, walls};
use crate::toolpath::lightning::Branches;
use geo::{BooleanOps, Euclidean, Length};

pub(super) fn plan(
    layers: &mut [Layer],
    s: Settings,
    opt: Support,
    surface: Surface,
) -> Result<(), String> {
    let width = opt.width.unwrap_or(s.width);
    let pitch = bead_pitch(width, s.height);
    let density = (2. * pitch / (pitch + opt.spacing)).clamp(0.15, 1.);
    let radius = surface.sparse_width.unwrap_or(s.width) / density;
    let mut budget = crate::job::MAX_MOVES;
    let mut forest = Branches::default();
    let mut upper = None;
    // The topmost support has no supported layer above it. A layer made
    // entirely of interface can still cap a wide hollow trunk below.
    for layer in layers.iter_mut().skip(1).rev() {
        if layer.footprint.0.is_empty() {
            continue;
        }
        let body = layer
            .footprint
            .difference(&layer.roof)
            .difference(&layer.floor);
        if body.0.is_empty() {
            forest = Branches::default();
        } else if let Some(above) = &upper {
            let roof = walls::inset(&body, 2. * width).difference(above);
            let lines =
                forest.project(&body, &roof, layer.origin, radius, s.height, &mut budget)?;
            if !lines.0.is_empty() {
                let mut lines = walls::inset(&body, pitch).clip(&lines, false);
                lines.0.retain(|line| Euclidean.length(line) >= 1.);
                for line in &lines {
                    budget = budget.checked_sub(line.0.len()).ok_or(LIMIT)?;
                }
                layer.lightning = lines.0;
            }
        }
        upper = Some(body);
    }
    Ok(())
}
